//! Native picker and drag/drop share a confirmation dialog. Selections retain
//! the core's fingerprint so retries cannot silently copy a replacement file.
use super::*;
use crate::ui::{Palette, icon, primary, row, stack};
use forge3d_core::{
    AppError, Model, Result as CoreResult, details, import, index,
    transfer::{self, Selection},
    uploads::Destination,
};
use gpui_kit::component::input::Input;
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    New,
    Originals,
    Assets,
}

struct Pending {
    source: Arc<Selection>,
    error: Option<String>,
    rename: Option<Entity<InputState>>,
}

pub(crate) struct ImportDialog {
    mode: Mode,
    target: Option<Model>,
    name: Entity<InputState>,
    url: Entity<InputState>,
    queue: Vec<Pending>,
    error: Option<String>,
    progress: Option<Arc<AtomicUsize>>,
    added: usize,
    last_path: Option<String>,
}

fn require_index(root: &Path) -> CoreResult<()> {
    if index::indexed(root) {
        Ok(())
    } else {
        Err(AppError::new(
            "INDEX_REQUIRED",
            "Build the index before adding files.",
            "添加文件前请先建立索引。",
        ))
    }
}

fn validate_source(file: &Selection, mode: Mode) -> CoreResult<()> {
    if file.size() == 0 {
        return Err(AppError::new(
            "INVALID_FILE",
            "The file is empty.",
            "文件为空。",
        ));
    }
    let destination = if mode == Mode::Assets {
        if !matches!(
            scan::file_group(&format!("assets/{}", file.name())),
            "image" | "video" | "asset"
        ) {
            return Err(AppError::new(
                "INVALID_PATH",
                "Choose a supported attachment. Add 3MF files separately as originals.",
                "请选用支持的附件格式。3MF 请单独作为原件添加。",
            ));
        }
        Destination::Assets
    } else {
        if scan::file_group(file.name()) != "original" {
            return Err(AppError::new(
                "INVALID_PATH",
                "Choose a 3MF file.",
                "请选择 3MF 文件。",
            ));
        }
        Destination::Originals
    };
    if file.size() > destination.limit() {
        return Err(destination.too_large());
    }
    Ok(())
}

// Import is atomic for all originals belonging to a new model.
fn create(root: &Path, name: &str, url: &str, sources: &[Arc<Selection>]) -> CoreResult<Model> {
    require_index(root)?;
    let mut total = 0u64;
    let mut paths = Vec::with_capacity(sources.len());
    for source in sources {
        validate_source(source, Mode::New)?;
        total = total.saturating_add(source.size());
        if total > 1 << 30 {
            return Err(AppError::new(
                "FILE_TOO_LARGE",
                "Choose up to 1 GiB of 3MF files.",
                "3MF 文件合计不能超过 1 GiB。",
            ));
        }
        paths.push(source.checked_path()?.to_path_buf());
    }
    import::import_model(root, name, url.trim(), &paths)
}

// Adding files to an existing model commits one file at a time. Recheck both
// the model and the source before each copy, even on a partially failed retry.
fn append(
    root: &Path,
    target: &Model,
    mode: Mode,
    source: &Selection,
    name: &str,
    progress: impl FnMut(u8),
) -> CoreResult<String> {
    require_index(root)?;
    validate_source(source, mode)?;
    let current = details(root, &target.number)?;
    if current.dir != target.dir || current.revision != target.revision || current.read_only {
        return Err(AppError::new(
            "METADATA_CONFLICT",
            "The model changed. Refresh and choose the files again.",
            "模型已变化，请刷新后重新选择文件。",
        ));
    }
    if Path::new(source.name()).extension() != Path::new(name).extension() {
        return Err(AppError::new(
            "INVALID_PATH",
            "Keep the original extension.",
            "请保留原扩展名。",
        ));
    }
    let (destination, folder) = if mode == Mode::Assets {
        (Destination::Assets, "assets")
    } else {
        (Destination::Originals, "originals")
    };
    source.copy_into(root, &target.number, destination, name, progress)?;
    Ok(format!("{folder}/{name}"))
}

fn stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

impl Gallery {
    pub(crate) fn begin_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_import(Mode::New, self.selected, window, cx);
    }

    fn open_import(
        &mut self,
        mode: Mode,
        selected: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || !self.can_leave(cx) {
            return;
        }
        let target = selected
            .filter(|&i| self.in_detail && self.selected == Some(i))
            .and_then(|i| self.library.models.get(i))
            .filter(|m| !m.read_only)
            .cloned();
        if mode != Mode::New && target.is_none() {
            self.notice = Some(
                self.t(
                    "请先打开可编辑模型的详情。",
                    "Open the details of an editable model first.",
                )
                .into(),
            );
            cx.notify();
            return;
        }
        if !self.library.indexed {
            self.defer_edit(
                if mode == Mode::New { None } else { selected },
                cx,
                move |v, w, cx| v.open_import(mode, v.selected, w, cx),
            );
            return;
        }
        self.notice = None;
        let name =
            cx.new(|cx| InputState::new(window, cx).placeholder(self.t("模型名称", "Model name")));
        let url = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(self.t("来源链接（可选）", "Source URL (optional)"))
        });
        self.import_dialog = Some(ImportDialog {
            mode,
            target,
            name,
            url,
            queue: vec![],
            error: None,
            progress: None,
            added: 0,
            last_path: None,
        });
        self.focus.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn drop_files(
        &mut self,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.saving || self.busy || paths.is_empty() {
            return;
        }
        let is_3mf = |p: &PathBuf| p.extension().is_some_and(|s| s.eq_ignore_ascii_case("3mf"));
        if !self.in_detail && !paths.iter().all(is_3mf) {
            let message = self.t(
                "请先打开模型详情，再拖入图片等附件。",
                "Open model details before dropping images or other attachments.",
            );
            if let Some(d) = &mut self.import_dialog {
                d.error = Some(message.into());
            } else {
                self.notice = Some(message.into());
            }
            cx.notify();
            return;
        }
        if self.import_dialog.is_none() {
            let mode = if paths.iter().any(is_3mf) {
                Mode::New
            } else {
                Mode::Assets
            };
            if !self.library.indexed {
                let target = if mode == Mode::New {
                    None
                } else {
                    self.selected
                };
                self.defer_edit(target, cx, move |v, w, cx| v.drop_files(paths, w, cx));
                return;
            }
            self.open_import(mode, self.selected, window, cx);
        }
        if self.import_dialog.is_some() {
            self.read_selection(paths, window, cx);
        }
    }

    fn pick_sources(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        self.saving = true;
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(self.t("选择文件", "Choose files").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = prompt.await;
            let _ = this.update_in(cx, |v, window, cx| {
                v.saving = false;
                match result {
                    Ok(Ok(Some(paths))) => v.read_selection(paths, window, cx),
                    Ok(Ok(None)) => (),
                    _ => {
                        let message =
                            v.t("无法打开文件选择器。", "Could not open the file picker.");
                        if let Some(d) = &mut v.import_dialog {
                            d.error = Some(message.into());
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn read_selection(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        self.saving = true;
        let job = cx.background_spawn(async move {
            paths
                .into_iter()
                .map(Selection::new)
                .collect::<CoreResult<Vec<_>>>()
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = job.await;
            let _ = this.update_in(cx, |v, window, cx| {
                v.saving = false;
                let Some(d) = &mut v.import_dialog else {
                    return;
                };
                d.error = None;
                match result {
                    Err(e) => d.error = Some(e.localized(v.zh).message),
                    Ok(sources) => {
                        if d.name.read(cx).value().is_empty()
                            && let Some(first) = sources.first()
                        {
                            d.name.update(cx, |input, cx| {
                                input.set_value(stem(first.name()).to_owned(), window, cx)
                            });
                        }
                        d.queue.extend(sources.into_iter().map(|file| {
                            Pending {
                                error: validate_source(&file, d.mode)
                                    .err()
                                    .map(|e| e.localized(v.zh).message),
                                source: Arc::new(file),
                                rename: None,
                            }
                        }));
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn cancel_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let Some(d) = self.import_dialog.take() else {
            return;
        };
        self.focus.focus(window, cx);
        if d.added > 0
            && let Some(target) = d.target
        {
            self.rescan_after(target.number, d.last_path, None, window, cx);
        }
        cx.notify();
    }

    #[cfg(feature = "smoke")]
    pub(crate) fn smoke_submit_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let d = self
            .import_dialog
            .as_ref()
            .expect("drop opened the import dialog");
        assert!(d.mode == Mode::New && !d.queue.is_empty() && d.error.is_none());
        d.name
            .update(cx, |s, cx| s.set_value("GPUI Import", window, cx));
        self.submit_import(window, cx);
    }

    fn submit_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving || self.busy {
            return;
        }
        let Some(d) = self.import_dialog.as_mut() else {
            return;
        };
        if d.queue.is_empty() || (d.mode != Mode::New && !self.in_detail) {
            return;
        }
        self.saving = true;
        d.error = None;
        let root = self.root.clone();
        let mode = d.mode;
        if mode == Mode::New {
            let name = d.name.read(cx).value().to_string();
            let url = d.url.read(cx).value().to_string();
            let sources = d.queue.iter().map(|q| q.source.clone()).collect::<Vec<_>>();
            let job = cx.background_spawn(async move { create(&root, &name, &url, &sources) });
            cx.spawn_in(window, async move |this, cx| {
                let result = job.await;
                let _ = this.update_in(cx, |v, window, cx| {
                    v.saving = false;
                    match result {
                        Ok(model) => {
                            v.import_dialog = None;
                            v.focus.focus(window, cx);
                            v.rescan_after(model.number, None, None, window, cx);
                        }
                        Err(e) if e.code == "INDEX_REQUIRED" => {
                            v.request_index(None, cx, Self::submit_import)
                        }
                        Err(e) => {
                            if let Some(d) = &mut v.import_dialog {
                                d.error = Some(e.localized(v.zh).message);
                            }
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        } else {
            let target = d.target.clone().expect("append targets a selected model");
            let files = d
                .queue
                .iter()
                .map(|q| {
                    let original = q.source.name();
                    let name = match q.rename.as_ref() {
                        None => original.to_owned(),
                        Some(input) => format!(
                            "{}{}",
                            input.read(cx).value().trim(),
                            &original[stem(original).len()..]
                        ),
                    };
                    (q.source.clone(), name)
                })
                .collect::<Vec<_>>();
            let progress = Arc::new(AtomicUsize::new(0));
            d.progress = Some(progress.clone());
            let active_batch = Arc::downgrade(&progress);
            cx.spawn_in(window, async move |this, cx| {
                while active_batch.strong_count() != 0 {
                    cx.background_executor()
                        .timer(Duration::from_millis(100))
                        .await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            })
            .detach();
            let job = cx.background_spawn(async move {
                files
                    .into_iter()
                    .enumerate()
                    .map(|(i, (source, name))| {
                        progress.store(i * 100, Ordering::Relaxed);
                        append(&root, &target, mode, &source, &name, |percent| {
                            progress.store(i * 100 + percent as usize, Ordering::Relaxed)
                        })
                    })
                    .collect::<Vec<_>>()
            });
            cx.spawn_in(window, async move |this, cx| {
                let results = job.await;
                let _ = this.update_in(cx, |v, window, cx| {
                    v.saving = false;
                    let Some(d) = &mut v.import_dialog else {
                        return;
                    };
                    d.progress = None;
                    let missing = results
                        .iter()
                        .any(|r| r.as_ref().is_err_and(|e| e.code == "INDEX_REQUIRED"));
                    let pending = std::mem::take(&mut d.queue);
                    for (mut item, result) in pending.into_iter().zip(results) {
                        match result {
                            Ok(path) => {
                                d.added += 1;
                                d.last_path = Some(path);
                            }
                            Err(e) => {
                                if e.code == "TARGET_EXISTS" && item.rename.is_none() {
                                    let base = stem(item.source.name()).to_owned();
                                    item.rename =
                                        Some(cx.new(|cx| {
                                            InputState::new(window, cx).default_value(base)
                                        }));
                                }
                                item.error = Some(e.localized(v.zh).message);
                                d.queue.push(item);
                            }
                        }
                    }
                    if d.queue.is_empty() {
                        v.cancel_import(window, cx);
                    } else if missing {
                        // append() rechecks the destination revision for each remaining file.
                        v.request_index(None, cx, Self::submit_import);
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    pub(crate) fn export_asset(
        &mut self,
        i: usize,
        file_index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || !self.can_leave(cx) {
            return;
        }
        let model = self.library.models[i].clone();
        let path = model.files[file_index].path.clone();
        let home = config::home().unwrap_or_else(|_| self.root.clone());
        let picker = cx.prompt_for_new_path(&home, path.rsplit('/').next());
        let root = self.root.clone();
        self.saving = true;
        self.notice = None;
        cx.spawn_in(window, async move |this, cx| {
            let result = match picker.await {
                Ok(Ok(Some(target))) => {
                    cx.background_spawn(
                        async move { transfer::save_as(&root, &model, &path, &target) },
                    )
                    .await
                }
                Ok(Ok(None)) => Ok(()),
                _ => Err(AppError::new(
                    "PICKER",
                    "Could not open the save dialog.",
                    "无法打开保存窗口。",
                )),
            };
            let _ = this.update(cx, |v, cx| {
                v.saving = false;
                v.notice = result.err().map(|e| e.localized(v.zh).message);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    pub(crate) fn attachment_actions(&self, i: usize, cx: &mut Context<Self>) -> Div {
        let p = Palette::new(cx);
        let mut controls = row().gap_1();
        for (id, mode, symbol, label) in [
            (
                "originals",
                Mode::Originals,
                "file-plus",
                self.t("追加原件", "Originals"),
            ),
            (
                "assets",
                Mode::Assets,
                "paperclip",
                self.t("附件", "Assets"),
            ),
        ] {
            controls = controls.child(
                p.button(id)
                    .px_2()
                    .gap_1()
                    .h(px(28.))
                    .text_size(px(12.))
                    .child(icon(symbol, 14.))
                    .child(label)
                    .on_click(cx.listener(move |v, _, window, cx| {
                        v.open_import(mode, Some(i), window, cx)
                    })),
            );
        }
        controls
    }

    fn queue_row(&self, i: usize, item: &Pending, cx: &mut Context<Self>) -> Div {
        let p = Palette::new(cx);
        let name = item.source.name();
        let bytes = item.source.size();
        let size = if bytes >= 1024 * 1024 {
            format!("{:.1} MiB", bytes as f64 / 1048576.)
        } else {
            format!("{} KiB", bytes.div_ceil(1024))
        };
        stack()
            .gap_1()
            .flex_shrink_0()
            .child(
                row()
                    .gap_2()
                    .child(div().flex_1().truncate().child(name.to_owned()))
                    .child(p.muted().child(size))
                    .child(
                        row()
                            .id(("remove-source", i))
                            .size(px(24.))
                            .justify_center()
                            .rounded_md()
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.tint))
                            .child(icon("x", 14.))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                if !v.saving
                                    && let Some(d) = &mut v.import_dialog
                                {
                                    d.queue.remove(i);
                                    d.error = None;
                                    cx.notify();
                                }
                            })),
                    ),
            )
            .when_some(item.error.clone(), |el, error| {
                el.child(div().bg(p.warning).rounded_md().p_2().child(error))
            })
            .when_some(item.rename.as_ref(), |el, input| {
                el.child(
                    row()
                        .gap_1()
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(input).disabled(self.saving)),
                        )
                        .child(name[stem(name).len()..].to_owned()),
                )
            })
    }

    pub(crate) fn render_import_dialog(&self, cx: &mut Context<Self>) -> Div {
        let d = self.import_dialog.as_ref().unwrap();
        let p = Palette::new(cx);
        let (title, hint, submit) = match d.mode {
            Mode::New => (
                self.t("导入模型", "Import model"),
                self.t(
                    "多份 3MF 将归入同一模型，合计最多 1 GiB。",
                    "3MF files go into one model, up to 1 GiB in total.",
                ),
                self.t("导入", "Import"),
            ),
            Mode::Originals => (
                self.t("追加原始文件", "Add originals"),
                self.t(
                    "3MF 将复制到 originals/，每份最多 1 GiB。",
                    "3MF files go into originals/, up to 1 GiB each.",
                ),
                self.t("追加原件", "Add originals"),
            ),
            Mode::Assets => (
                self.t("添加附件", "Add attachments"),
                self.t(
                    "图片、视频和文档等将复制到 assets/，每份最多 4 GiB。",
                    "Images, videos and documents go into assets/, up to 4 GiB each.",
                ),
                self.t("添加附件", "Add files"),
            ),
        };
        let mut panel = stack()
            .w(px(460.))
            .p_5()
            .gap_3()
            .text_size(px(13.))
            .bg(p.surface)
            .text_color(p.ink)
            .rounded_xl()
            .shadow_lg()
            // The modal blocks mouse hits on the gallery's drop target.
            .on_drop(cx.listener(|v, paths: &ExternalPaths, w, cx| {
                v.drop_files(paths.paths().to_vec(), w, cx);
            }))
            .child(
                div()
                    .text_size(px(18.))
                    .font_weight(FontWeight::BOLD)
                    .child(title),
            );
        if self.in_detail && d.mode != Mode::Assets && d.target.is_some() && d.added == 0 {
            let mut modes = row().gap_2();
            for (id, mode, label) in [
                ("new-model", Mode::New, self.t("新建模型", "New model")),
                (
                    "append-original",
                    Mode::Originals,
                    self.t("追加至当前模型", "Add to selected model"),
                ),
            ] {
                modes = modes.child(
                    p.button(id)
                        .flex_1()
                        .when(mode == d.mode, |e| e.bg(p.tint).text_color(p.accent))
                        .child(label)
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if v.in_detail
                                && !v.saving
                                && let Some(d) = &mut v.import_dialog
                                && d.target.is_some()
                            {
                                d.mode = mode;
                                d.error = None;
                                for item in &mut d.queue {
                                    item.rename = None;
                                    item.error = validate_source(&item.source, mode)
                                        .err()
                                        .map(|e| e.localized(v.zh).message);
                                }
                                cx.notify();
                            }
                        })),
                );
            }
            panel = panel.child(modes);
        }
        if d.mode == Mode::New {
            panel = panel
                .child(Input::new(&d.name).disabled(self.saving))
                .child(Input::new(&d.url).disabled(self.saving));
        } else if let Some(m) = &d.target {
            panel = panel.child(
                div()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("#{}  {}", m.number, m.name)),
            );
        }
        let disabled = self.saving || d.queue.is_empty();
        let label = if let Some(progress) = &d.progress {
            format!(
                "{}  {}%",
                self.t("复制中", "Copying"),
                progress.load(Ordering::Relaxed) / d.queue.len().max(1)
            )
        } else if self.saving {
            self.t("处理中…", "Working…").into()
        } else {
            submit.to_owned()
        };
        panel
            .child(
                p.button("choose-files")
                    .h(px(52.))
                    .bg(p.canvas)
                    .text_color(p.accent)
                    .child(icon("upload", 18.))
                    .child(self.t("选择或拖入文件", "Choose or drop files"))
                    .on_click(cx.listener(|v, _, window, cx| v.pick_sources(window, cx))),
            )
            .child(p.muted().child(hint))
            .when(!d.queue.is_empty(), |el| {
                el.child(
                    stack()
                        .id("pending-files")
                        .max_h(px(124.))
                        .overflow_y_scroll()
                        .gap_2()
                        .children(
                            d.queue
                                .iter()
                                .enumerate()
                                .map(|(i, q)| self.queue_row(i, q, cx)),
                        ),
                )
            })
            .when_some(d.error.clone(), |el, msg| {
                el.child(
                    stack()
                        .id("import-error")
                        .max_h(px(52.))
                        .overflow_y_scroll()
                        .p_2()
                        .rounded_md()
                        .bg(p.warning)
                        .child(msg),
                )
            })
            .child(
                row()
                    .gap_2()
                    .child(p.muted().flex_1().child(if d.added == 0 {
                        format!("{}  {}", self.t("已选", "Selected"), d.queue.len())
                    } else {
                        format!("{}  {}", self.t("已添加", "Added"), d.added)
                    }))
                    .child(
                        p.button("cancel-import")
                            .child(if d.added == 0 {
                                self.t("取消", "Cancel")
                            } else {
                                self.t("关闭", "Close")
                            })
                            .on_click(cx.listener(|v, _, w, cx| v.cancel_import(w, cx))),
                    )
                    .child(
                        primary("confirm-import")
                            .when(disabled, |e| e.opacity(0.5).cursor_default())
                            .child(label)
                            .on_click(cx.listener(|v, _, w, cx| v.submit_import(w, cx))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests;
