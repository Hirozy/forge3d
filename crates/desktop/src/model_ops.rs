//! Model detail operations. Each confirmation owns the snapshot the user saw.
mod task;

use super::*;
use crate::ui::{Palette, button_base, icon, primary, row, stack};
use forge3d_core::{AppError, Model, Patch, Slicer, actions::TrashRequest};
use gpui_kit::component::input::Input;
pub(crate) use task::After;
use task::{Done, Operation, destination, metadata_patch, stem, suggested_name};

type Field = Entity<InputState>;

pub(crate) struct ModelDialog {
    model: Model,
    form: Form,
    error: Option<AppError>,
}

enum Form {
    Edit([Field; 5]),
    Fork {
        source: usize,
        name: Field,
        after: After,
    },
    Trash(usize),
}

impl ModelDialog {
    fn operation(&self, cx: &App) -> forge3d_core::Result<Operation> {
        let m = &self.model;
        Ok(match &self.form {
            Form::Edit(fields) => Operation::Update(metadata_patch(
                m,
                fields
                    .each_ref()
                    .map(|field| field.read(cx).value().to_string()),
            )?),
            Form::Fork {
                source,
                name,
                after,
            } => Operation::Fork {
                revision: m.revision.clone(),
                source: m.files[*source].clone(),
                target: destination(&name.read(cx).value())?,
                after: *after,
            },
            Form::Trash(i) => {
                let file = &m.files[*i];
                Operation::Trash(TrashRequest {
                    path: file.path.clone(),
                    revision: m.revision.clone(),
                    modified: file.modified.clone(),
                    size: file.size,
                })
            }
        })
    }
}

fn trash_label(zh: bool) -> &'static str {
    match (cfg!(windows), zh) {
        (true, true) => "移到回收站",
        (true, false) => "Move to Recycle Bin",
        (false, true) => "移到废纸篓",
        (false, false) => "Move to Trash",
    }
}

pub(crate) fn reveal_label(zh: bool) -> &'static str {
    match (cfg!(windows), zh) {
        (true, true) => "在资源管理器中显示",
        (true, false) => "Show in Explorer",
        (false, true) => "在访达中显示",
        (false, false) => "Show in Finder",
    }
}

impl Gallery {
    fn ready_to_edit(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.in_detail || self.busy || !self.can_leave(cx) {
            return false;
        }
        let Some(i) = self.selected else { return false };
        if self.library.models[i].read_only {
            self.notice = Some(self.t("此模型只读。", "This model is read-only.").into());
            cx.notify();
            return false;
        }
        true
    }

    fn open_model_dialog(
        &mut self,
        i: usize,
        build: impl FnOnce(&Model, &mut Window, &mut Context<Self>) -> Form + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected != Some(i) || !self.ready_to_edit(cx) {
            return;
        }
        if !self.library.indexed {
            self.defer_edit(Some(i), cx, move |v, w, cx| {
                if let Some(index) = v.selected {
                    v.open_model_dialog(index, build, w, cx);
                }
            });
            return;
        }
        let model = self.library.models[i].clone();
        let form = build(&model, window, cx);
        self.notice = None;
        match &form {
            Form::Edit(fields) => fields[0].read(cx).focus_handle(cx).focus(window, cx),
            Form::Fork { name, .. } => name.update(cx, |state, cx| {
                state.focus(window, cx);
                state.select_all(window, cx);
            }),
            Form::Trash(_) => self.focus.focus(window, cx),
        }
        self.model_dialog = Some(ModelDialog {
            model,
            form,
            error: None,
        });
        cx.notify();
    }

    fn open_fork(&mut self, i: usize, source: usize, window: &mut Window, cx: &mut Context<Self>) {
        let after = self.preferences.after;
        self.open_model_dialog(
            i,
            move |m, w, cx| {
                let initial = suggested_name(m, &m.files[source].path);
                let name = cx.new(|cx| InputState::new(w, cx).default_value(initial));
                Form::Fork {
                    source,
                    name,
                    after,
                }
            },
            window,
            cx,
        );
    }

    #[cfg(feature = "smoke")]
    pub(crate) fn smoke_fork(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let i = self.selected.expect("select a fixture model");
        let files = &self.library.models[i].files;
        let source = self
            .file
            .filter(|&f| files[f].group == "original")
            .or_else(|| files.iter().position(|f| f.group == "original"))
            .expect("fixture with an original");
        self.open_fork(i, source, window, cx);
        let Some(ModelDialog {
            form: Form::Fork { name, .. },
            ..
        }) = &self.model_dialog
        else {
            panic!("fork dialog did not open");
        };
        name.update(cx, |state, cx| state.set_value("Smoke", window, cx));
    }

    #[cfg(feature = "smoke")]
    pub(crate) fn smoke_submit_model(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        assert!(matches!(
            self.model_dialog.as_ref().map(|d| &d.form),
            Some(Form::Fork {
                after: After::Copy,
                ..
            })
        ));
        self.submit_model_dialog(window, cx);
    }

    fn submit_model_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.model_dialog.as_mut() else {
            return;
        };
        match dialog.operation(cx) {
            Ok(operation) => self.run_model_operation(operation, window, cx),
            Err(error) => {
                dialog.error = Some(error);
                cx.notify();
            }
        }
    }

    pub(crate) fn patch_model(
        &mut self,
        mut patch: Patch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.ready_to_edit(cx)
            && let Some(index) = self.selected
        {
            if !self.library.indexed {
                self.defer_edit(Some(index), cx, move |v, w, cx| v.patch_model(patch, w, cx));
                return;
            }
            patch
                .revision
                .clone_from(&self.library.models[index].revision);
            self.run_model_operation(Operation::Update(patch), window, cx);
        }
    }

    pub(crate) fn open_preferred(
        &mut self,
        i: usize,
        slicer: Slicer,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy
            || self.in_detail
            || self.inventory.is_some()
            || !self.can_leave(cx)
            || !self
                .library
                .models
                .get(i)
                .is_some_and(library::has_preferred)
        {
            return;
        }
        self.select(Some(i), None, w, cx);
        // The core resolves the preferred working path again at launch time.
        self.launch_project(String::new(), After::Open(slicer), w, cx);
    }

    pub(crate) fn reveal_file(
        &mut self,
        path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.launch_project(path, After::Reveal, window, cx);
    }

    fn launch_project(
        &mut self,
        path: String,
        after: After,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.busy && self.can_leave(cx) {
            self.run_model_operation(Operation::Launch(path, after), window, cx);
        }
    }

    fn run_model_operation(
        &mut self,
        operation: Operation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(i) = self.selected else { return };
        if (!self.in_detail && !matches!(operation, Operation::Launch(_, After::Open(_))))
            || self.busy
            || self.saving
        {
            return;
        }
        let m = &self.library.models[i];
        if m.id.is_empty() {
            self.notice = Some(self.t("此模型只读。", "This model is read-only.").into());
            cx.notify();
            return;
        }
        if let Some(dialog) = &mut self.model_dialog {
            if dialog.model.id != m.id
                || dialog.model.dir != m.dir
                || dialog.model.revision != m.revision
            {
                dialog.error = Some(AppError::new(
                    "METADATA_CONFLICT",
                    "The selection changed. Reopen the dialog.",
                    "所选模型已变化，请重新打开对话框。",
                ));
                cx.notify();
                return;
            }
            dialog.error = None;
        }
        let patch = match &operation {
            Operation::Update(patch) if self.model_dialog.is_none() => Some(patch.clone()),
            _ => None,
        };
        let fork_action = match &operation {
            Operation::Fork { after, .. } => Some(*after),
            _ => None,
        };
        self.generation += 1;
        self.saving = true;
        self.notice = None;
        let root = self.root.clone();
        let id = m.id.clone();
        let zh = self.zh;
        let job = cx.background_spawn(async move {
            let result = operation.execute(&root, &id, zh);
            (id, result)
        });
        cx.spawn_in(window, async move |this, cx| {
            let (id, result) = job.await;
            let _ = this.update_in(cx, |view, window, cx| {
                view.saving = false;
                let done = match result {
                    Ok(done) => done,
                    Err(err) if err.code == "INDEX_REQUIRED" => {
                        view.request_index(Some(i), cx, move |v, w, cx| {
                            if let Some(patch) = patch {
                                v.patch_model(patch, w, cx);
                            } else {
                                v.submit_model_dialog(w, cx);
                            }
                        });
                        return;
                    }
                    Err(err) if err.code == "REFRESH_FAILED" => {
                        // Core reports this *after* publishing the metadata.
                        Done::Reload {
                            opened: false,
                            file: None,
                            notice: Some(err.localized(view.zh).message),
                        }
                    }
                    Err(err) => {
                        if let Some(dialog) = &mut view.model_dialog {
                            dialog.error = Some(err.localized(view.zh));
                        } else {
                            view.notice = Some(err.localized(view.zh).message);
                        }
                        cx.notify();
                        return;
                    }
                };
                if view.model_dialog.take().is_some() {
                    view.focus.focus(window, cx);
                }
                if let Some(after) = fork_action {
                    view.preferences.after = after;
                    view.save_preferences(cx);
                }
                if matches!(
                    done,
                    Done::Launched { opened: true } | Done::Reload { opened: true, .. }
                ) {
                    view.record_open(&id, cx);
                }
                match done {
                    Done::Launched { .. } => {}
                    Done::Reload { file, notice, .. } => {
                        view.rescan_after(id, file, notice, window, cx)
                    }
                    Done::Updated(model) => {
                        let current = view.file.and_then(|j| view.library.models[i].files.get(j));
                        let file = current
                            .and_then(|old| model.files.iter().position(|f| f.path == old.path));
                        let warnings = if view.zh && !model.zh_warnings.is_empty() {
                            &model.zh_warnings
                        } else {
                            &model.warnings
                        };
                        view.notice = (!warnings.is_empty()).then(|| warnings.join(" · "));
                        view.library.models[i] = *model;
                        view.visible = view.matching_models(cx);
                        if view.visible.contains(&i) {
                            view.select(Some(i), file, window, cx);
                        } else {
                            view.in_detail = false;
                            view.select(view.visible.first().copied(), None, window, cx);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn model_actions(&self, i: usize, cx: &mut Context<Self>) -> Div {
        let m = &self.library.models[i];
        let p = Palette::new(cx);
        let favorite = m.favorite;
        let source = url::Url::parse(&m.url)
            .ok()
            .filter(|url| matches!(url.scheme(), "https" | "http") && url.has_host());
        row()
            .child(
                p.button("edit-model")
                    .mr_2()
                    .child(icon("pencil", 15.))
                    .child(self.t("编辑信息", "Edit details"))
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.open_model_dialog(
                            i,
                            |m, w, cx| {
                                let fields = [
                                    m.name.clone(),
                                    m.author.clone(),
                                    m.category.clone(),
                                    m.tags.join(", "),
                                    m.url.clone(),
                                ];
                                Form::Edit(fields.map(|value| {
                                    cx.new(|cx| InputState::new(w, cx).default_value(value))
                                }))
                            },
                            w,
                            cx,
                        );
                    })),
            )
            .child(
                p.tool(
                    "favorite-model",
                    "star",
                    if favorite {
                        self.t("取消收藏", "Remove from favorites")
                    } else {
                        self.t("收藏", "Add to favorites")
                    },
                    favorite,
                )
                .when(favorite, |e| e.text_color(rgb(0xd89217)))
                .on_click(cx.listener(move |v, _, w, cx| {
                    v.patch_model(
                        Patch {
                            favorite: Some(!favorite),
                            ..Default::default()
                        },
                        w,
                        cx,
                    );
                })),
            )
            .when_some(source, |e, url| {
                e.child(
                    p.tool(
                        "source-url",
                        "external-link",
                        self.t("打开来源网页", "Open source page"),
                        false,
                    )
                    .on_click(move |_, _, cx| cx.open_url(url.as_str())),
                )
            })
            .child(
                p.tool(
                    "reveal-model",
                    "folder-open",
                    self.t("打开模型目录", "Show model folder"),
                    false,
                )
                .on_click(
                    cx.listener(|v, _, w, cx| {
                        v.launch_project(String::new(), After::Reveal, w, cx)
                    }),
                ),
            )
    }

    pub(crate) fn file_actions(&self, i: usize, j: usize, cx: &mut Context<Self>) -> Div {
        let m = &self.library.models[i];
        let f = &m.files[j];
        let p = Palette::new(cx);
        let preferred = m.preferred == f.path;
        // Deleting, pinning or launching requires an explicit working-file selection.
        let working = self.file == Some(j) && f.group == "working";
        let path = f.path.clone();
        let pin_path = f.path.clone();
        let actions = row()
            .gap_1()
            .child(p.muted().flex_1().truncate().child(f.path.clone()))
            .when(f.project(), |el| {
                let source = f.path.clone();
                el.child(
                    p.button("fork-file")
                        .px_2()
                        .gap_1()
                        .child(icon("git-fork", 15.))
                        .child("Fork")
                        .on_click(cx.listener(move |v, _, w, cx| {
                            if let Some(current) = v.library.models.get(i).and_then(|m| {
                                m.files.iter().position(|f| f.path == source && f.project())
                            }) {
                                v.open_fork(i, current, w, cx);
                            }
                        })),
                )
            })
            .when(working, |el| {
                el.child(
                    p.tool(
                        "prefer-file",
                        if preferred { "pin-off" } else { "pin" },
                        if preferred {
                            self.t("取消推荐", "Clear preferred file")
                        } else {
                            self.t("设为推荐文件", "Set as preferred")
                        },
                        preferred,
                    )
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.patch_model(
                            Patch {
                                preferred: Some(if preferred {
                                    String::new()
                                } else {
                                    pin_path.clone()
                                }),
                                ..Default::default()
                            },
                            w,
                            cx,
                        );
                    })),
                )
            })
            .child(
                p.tool("reveal-file", "folder-search", reveal_label(self.zh), false)
                    .on_click(cx.listener(move |v, _, w, cx| v.reveal_file(path.clone(), w, cx))),
            )
            .when(working, |el| {
                let target = f.path.clone();
                el.child(
                    p.tool("trash-file", "trash", trash_label(self.zh), false)
                        .text_color(rgb(0xd45852))
                        .on_click(cx.listener(move |v, _, w, cx| {
                            if let Some(current) = v.file
                                && v.library
                                    .models
                                    .get(i)
                                    .and_then(|m| m.files.get(current))
                                    .is_some_and(|f| f.path == target && f.group == "working")
                            {
                                v.open_model_dialog(i, move |_, _, _| Form::Trash(current), w, cx);
                            }
                        })),
                )
            });
        stack()
            .gap_2()
            .child(actions)
            .when(working && !f.forked_from.is_empty(), |el| {
                el.child(p.muted().truncate().child(format!(
                    "{} · {}",
                    self.t("源文件", "Forked from"),
                    f.forked_from
                )))
            })
            .when(working, |el| {
                let mut buttons = row().gap_2();
                for (id, slicer) in [("bambu-open", Slicer::Bambu), ("orca-open", Slicer::Orca)] {
                    let path = f.path.clone();
                    buttons = buttons.child(
                        p.button(id)
                            .flex_1()
                            .px_1()
                            .gap_1()
                            .child(icon("external-link", 14.))
                            .child(slicer.name())
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.launch_project(path.clone(), After::Open(slicer), w, cx)
                            })),
                    );
                }
                el.child(buttons)
            })
    }

    pub(crate) fn render_model_dialog(&self, cx: &mut Context<Self>) -> Div {
        let dialog = self.model_dialog.as_ref().expect("model dialog open");
        let p = Palette::new(cx);
        let m = &dialog.model;
        let (title, submit) = match &dialog.form {
            Form::Edit(_) => (
                self.t("编辑模型信息", "Edit model details"),
                self.t("保存", "Save"),
            ),
            Form::Fork { .. } => (
                self.t("Fork 工作副本", "Fork a working copy"),
                self.t("创建副本", "Create copy"),
            ),
            Form::Trash(_) => (
                self.t("移除工作文件？", "Remove working file?"),
                trash_label(self.zh),
            ),
        };
        let mut panel = stack().flex_shrink_0().gap_3();
        match &dialog.form {
            Form::Edit(fields) => {
                let labels = [
                    self.t("模型名称", "Name"),
                    self.t("作者", "Author"),
                    self.t("分类", "Category"),
                    self.t("标签（用逗号分隔）", "Tags (comma separated)"),
                    self.t("来源链接", "Source URL"),
                ];
                for (label, field) in labels.into_iter().zip(fields) {
                    panel = panel.child(
                        stack()
                            .gap_1()
                            .child(p.muted().child(label))
                            .child(Input::new(field).aria_label(label).readonly(self.saving)),
                    );
                }
            }
            Form::Fork {
                source,
                name,
                after,
            } => {
                let label = self.t("副本名称", "Copy name");
                panel = panel
                    .child(
                        stack()
                            .gap_1()
                            .child(p.muted().child(self.t("源文件", "Source file")))
                            .child(div().truncate().child(m.files[*source].path.clone())),
                    )
                    .child(
                        stack().gap_1().child(p.muted().child(label)).child(
                            row()
                                .gap_2()
                                .child(p.muted().child("working/"))
                                .child(div().flex_1().min_w_0().child(
                                    Input::new(name).aria_label(label).readonly(self.saving),
                                ))
                                .child(p.muted().child(".3mf")),
                        ),
                    )
                    .child(p.muted().child(self.t(
                        "副本与源文件独立，后续修改互不影响。",
                        "The working copy can be edited independently.",
                    )))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.t("创建后", "After copying")),
                    );
                let mut choices = stack().gap_1();
                for (id, choice, text) in [
                    (
                        "just-copy",
                        After::Copy,
                        self.t("仅创建副本", "Create copy only"),
                    ),
                    (
                        "open-bambu",
                        After::Open(Slicer::Bambu),
                        self.t("用 Bambu Studio 打开", "Open in Bambu Studio"),
                    ),
                    (
                        "open-orca",
                        After::Open(Slicer::Orca),
                        self.t("用 OrcaSlicer 打开", "Open in OrcaSlicer"),
                    ),
                    ("reveal-copy", After::Reveal, reveal_label(self.zh)),
                ] {
                    let active = choice == *after;
                    choices = choices.child(
                        row()
                            .id(id)
                            .h(px(32.))
                            .w_full()
                            .gap_2()
                            .px_2()
                            .rounded_md()
                            .cursor_pointer()
                            .when(active, |e| e.bg(p.tint).text_color(p.accent))
                            .when(!active, |e| e.hover(move |s| s.bg(p.canvas)))
                            .child(icon(if active { "circle-check" } else { "circle" }, 16.))
                            .child(text)
                            .on_click(cx.listener(move |v, _, _, cx| {
                                if !v.saving
                                    && let Some(ModelDialog {
                                        form: Form::Fork { after, .. },
                                        ..
                                    }) = &mut v.model_dialog
                                {
                                    *after = choice;
                                    cx.notify();
                                }
                            })),
                    );
                }
                panel = panel.child(choices);
            }
            Form::Trash(j) => {
                let path = &m.files[*j].path;
                let warning = self.t(
                    "只会移走这个工作副本，原件与其他版本保持不变。",
                    "Only this working copy will be moved. The original and other versions will stay in place.",
                );
                panel = panel
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(path.clone()))
                    .child(warning)
                    .when(m.preferred == *path || m.cover == *path, |el| {
                        el.child(p.muted().child(self.t(
                            "此文件的推荐或封面设置也会清除。",
                            "Its preferred or cover setting will also be cleared.",
                        )))
                    });
            }
        }
        if let Some(err) = &dialog.error {
            panel = panel.child(
                stack()
                    .id("model-dialog-error")
                    .overflow_y_scroll()
                    .max_h(px(60.))
                    .p_2()
                    .rounded_md()
                    .bg(p.warning)
                    .text_size(px(13.))
                    .child(err.message.clone()),
            );
            if !err.suggestion.is_empty() {
                let suggestion = stem(&err.suggestion).to_owned();
                let label = format!("{} {suggestion}.3mf", self.t("建议使用", "Use"));
                panel = panel.child(
                    p.button("fork-suggestion")
                        .child(div().truncate().child(label))
                        .on_click(cx.listener(move |v, _, w, cx| {
                            if !v.saving
                                && let Some(ModelDialog {
                                    form: Form::Fork { name, .. },
                                    error,
                                    ..
                                }) = &mut v.model_dialog
                            {
                                name.update(cx, |state, cx| {
                                    state.set_value(suggestion.clone(), w, cx)
                                });
                                *error = None;
                                cx.notify();
                            }
                        })),
                );
            }
        }
        let submit_button = if matches!(dialog.form, Form::Trash(_)) {
            button_base("model-submit")
                .text_color(white())
                .bg(rgb(0xc83b38))
                .hover(|s| s.bg(rgb(0xaf2826)))
        } else {
            primary("model-submit")
        };
        stack()
            .w(px(460.))
            .p_5()
            .gap_3()
            .rounded_xl()
            .shadow_lg()
            .bg(p.surface)
            .text_color(p.ink)
            .text_size(px(14.))
            .child(
                div()
                    .text_size(px(18.))
                    .font_weight(FontWeight::BOLD)
                    .child(title),
            )
            .child(
                stack()
                    .id("model-dialog-body")
                    .min_h_0()
                    .max_h(px(416.))
                    .overflow_y_scroll()
                    .child(panel),
            )
            .child(
                row()
                    .justify_end()
                    .gap_2()
                    .child(
                        p.button("model-cancel")
                            .child(self.t("取消", "Cancel"))
                            .on_click(cx.listener(|v, _, w, cx| {
                                if !v.saving {
                                    v.model_dialog = None;
                                    v.focus.focus(w, cx);
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        submit_button
                            .when(self.saving, |e| e.opacity(0.6).cursor_default())
                            .child(if self.saving {
                                self.t("处理中…", "Working…")
                            } else {
                                submit
                            })
                            .on_click(cx.listener(|v, _, w, cx| v.submit_model_dialog(w, cx))),
                    ),
            )
    }
}
