pub mod ipc;
pub mod media;

use forge3d_core::{AppError, Result};
use ipc::{Command, Host, Picker, Session};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Mutex};
use tauri::{DragDropEvent, Emitter, Manager, WebviewWindow, WindowEvent};
use tauri_plugin_dialog::{DialogExt, FilePath};

struct Native(WebviewWindow);

fn local_path(file: FilePath) -> Result<PathBuf> {
    file.into_path().map_err(|_| {
        AppError::new(
            "INVALID_PATH",
            "Select a local file or folder.",
            "请选择本地文件或文件夹。",
        )
    })
}

impl Host for Native {
    fn choose_root(&self) -> Result<Option<PathBuf>> {
        self.0
            .dialog()
            .file()
            .set_parent(&self.0)
            .blocking_pick_folder()
            .map(local_path)
            .transpose()
    }

    fn pick(&self, kind: Picker) -> Result<Vec<PathBuf>> {
        let picker = self.0.dialog().file().set_parent(&self.0);
        let picker = match kind {
            Picker::Originals => picker.add_filter("3MF", &["3mf"]),
            Picker::Samples => {
                picker.add_filter("JPEG, PNG, WebP", &["jpg", "jpeg", "png", "webp"])
            }
            Picker::Assets => picker,
        };
        picker
            .blocking_pick_files()
            .unwrap_or_default()
            .into_iter()
            .map(local_path)
            .collect()
    }

    fn save(&self, name: &str) -> Result<Option<PathBuf>> {
        self.0
            .dialog()
            .file()
            .set_parent(&self.0)
            .set_file_name(name)
            .blocking_save_file()
            .map(local_path)
            .transpose()
    }

    fn progress(&self, id: &str, percent: u8) {
        let _ = self
            .0
            .emit("upload-progress", json!({"id":id, "percent":percent}));
    }

    fn open_url(&self, url: &str) -> Result<()> {
        open::that_detached(url)?;
        Ok(())
    }
}

#[tauri::command]
async fn dispatch(window: WebviewWindow, request: Command, locale: String) -> Result<Value> {
    let zh = locale == "zh-CN";
    tauri::async_runtime::spawn_blocking(move || {
        let state = window.state::<Mutex<Session>>();
        let mut session = state.lock().unwrap();
        session.run(&Native(window.clone()), request, zh)
    })
    .await
    .map_err(|_| {
        AppError::new("IO_ERROR", "Desktop operation failed.", "桌面操作失败。").localized(zh)
    })?
}

/// Only native events can introduce local paths. Run disk access off the
/// window event loop and release the session lock before decoding media.
pub fn builder(session: Session) -> tauri::Builder<tauri::Wry> {
    tauri::Builder::default()
        .manage(Mutex::new(session))
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![dispatch])
        .register_asynchronous_uri_scheme_protocol("forge-media", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                let resources = app
                    .state::<Mutex<Session>>()
                    .lock()
                    .unwrap()
                    .resources
                    .clone();
                responder.respond(media::respond(&resources, request));
            });
        })
        .on_window_event(|window, event| {
            if let WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) = event {
                let window = window.clone();
                let paths = paths.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    let files = window
                        .state::<Mutex<Session>>()
                        .lock()
                        .unwrap()
                        .handle_drop(paths);
                    if let Some(files) = files {
                        let _ = window.emit("files-dropped", files);
                    }
                });
            }
        })
}
