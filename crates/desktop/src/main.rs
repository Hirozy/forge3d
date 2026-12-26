#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use forge3d_core::config;
use forge3d_desktop::{builder, ipc::Session};
use tauri::Manager;

fn main() {
    let mut args = std::env::args_os().skip(1);
    let root = if args.next().as_deref() == Some("--root".as_ref()) {
        Some(
            args.next()
                .expect("--root requires a library folder")
                .into(),
        )
    } else {
        None
    };
    // Never resolve MCP via the shell, PATH, or the GUI executable.
    let cli = std::env::current_exe()
        .expect("Application path")
        .with_file_name(if cfg!(windows) {
            "forge3d.exe"
        } else {
            "forge3d"
        });
    builder(Session::new(config::resolve_root(root), cli))
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .run(tauri::generate_context!())
        .expect("Failed to start Forge3D");
}
