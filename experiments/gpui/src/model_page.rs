//! The gallery inspector and the detail page share media and file selection.
//! Only the detail page mounts editing controls.
use super::*;
use crate::ui::{PANEL, Palette, icon, primary, row, stack};
use gpui_kit::component::{input::Textarea, tooltip::Tooltip};

fn heading(text: &'static str) -> Div {
    div().font_weight(FontWeight::SEMIBOLD).child(text)
}

fn card(p: Palette) -> Div {
    stack()
        .flex_shrink_0()
        .p_4()
        .gap_3()
        .rounded_xl()
        .border_1()
        .border_color(p.border)
        .bg(p.surface)
}

impl Gallery {
    pub(crate) fn open_detail(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.inventory.is_some() || self.selected.is_none() || !self.can_leave(cx) {
            return;
        }
        self.in_detail = true;
        self.focus.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn back_to_gallery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.in_detail || !self.can_leave(cx) {
            return;
        }
        self.in_detail = false;
        if !self.show_preview && self.player.is_some() {
            self.select(self.selected, None, window, cx);
        }
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn media(&mut self, i: usize, cx: &mut Context<Self>) -> Div {
        if let Some(player) = &self.player {
            return stack().gap_2().child(player.clone()).child(
                Palette::new(cx)
                    .muted()
                    .child(self.t("视频预览 · 无声", "Video preview · muted")),
            );
        }
        self.album(i, false, cx)
    }

    fn metadata(&self, i: usize, cx: &App) -> Div {
        let p = Palette::new(cx);
        let m = &self.library.models[i];
        let zh = self.zh;
        stack()
            .gap_2()
            .when(!m.author.is_empty(), |e| {
                e.child(
                    row()
                        .gap_2()
                        .text_color(p.muted)
                        .child(icon("user", 14.))
                        .child(p.muted().flex_1().truncate().child(m.author.clone())),
                )
            })
            .when(!m.category.is_empty(), |e| {
                e.child(
                    row()
                        .gap_2()
                        .text_color(p.muted)
                        .child(icon("folder", 14.))
                        .child(p.muted().flex_1().truncate().child(m.category.clone())),
                )
            })
            .when(!m.warnings.is_empty(), |el| {
                el.child(p.muted().bg(p.warning).p_2().rounded_md().child(
                    if zh && !m.zh_warnings.is_empty() {
                        m.zh_warnings.join("\n")
                    } else {
                        m.warnings.join("\n")
                    },
                ))
            })
            .when(!m.tags.is_empty(), |el| {
                el.child(row().gap_1().flex_wrap().children(m.tags.iter().map(|tag| {
                    p.muted()
                        .max_w_full()
                        .truncate()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(p.canvas)
                        .child(tag.clone())
                })))
            })
    }

    fn file_list(&self, i: usize, cx: &mut Context<Self>) -> Div {
        let m = &self.library.models[i];
        let p = Palette::new(cx);
        let mut files = m.files.iter().enumerate().collect::<Vec<_>>();
        files.sort_by_key(|(_, f)| !f.project());
        let file_rows = files.into_iter().map(|(j, f)| {
            let (symbol, kind) = match f.group.as_str() {
                "working" => ("file-pen", self.t("工作文件", "Working")),
                "original" => ("file-box", self.t("原件", "Original")),
                "image" => ("image", self.t("图片", "Image")),
                "video" => ("film", self.t("视频", "Video")),
                "asset" => ("paperclip", self.t("附件", "Asset")),
                _ => ("file", self.t("工程", "Project")),
            };
            let active = self.file == Some(j);
            row()
                .id(("file", j))
                .w_full()
                .h(px(if self.in_detail { 40. } else { 34. }))
                .flex_shrink_0()
                .px_2()
                .gap_2()
                .rounded_md()
                .cursor_pointer()
                .text_size(px(13.))
                .when(active, |el| el.bg(p.tint).text_color(p.accent))
                .when(!active, |el| el.hover(move |s| s.bg(p.canvas)))
                .child(icon(
                    if m.preferred == f.path { "pin" } else { symbol },
                    15.,
                ))
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .child(f.path.rsplit('/').next().unwrap_or("").to_owned()),
                )
                .child(p.muted().child(kind))
                .tooltip({
                    let path = f.path.clone();
                    move |window, cx| Tooltip::new(path.clone()).build(window, cx)
                })
                .on_click(cx.listener(move |v, _, w, cx| {
                    if v.can_leave(cx) {
                        v.focus.focus(w, cx);
                        v.select(Some(i), Some(j), w, cx);
                    }
                }))
        });
        stack().children(file_rows)
    }

    fn file_info(&self, i: usize, j: usize, cx: &App) -> Div {
        let p = Palette::new(cx);
        let f = &self.library.models[i].files[j];
        let zh = self.zh;
        let bytes = if f.size < 1_048_576 {
            format!("{:.1} KiB", f.size as f64 / 1024.)
        } else {
            format!("{:.1} MiB", f.size as f64 / 1_048_576.)
        };
        // The scanner already writes timestamps in the local time zone.
        let modified = f
            .modified
            .get(..16)
            .unwrap_or(&f.modified)
            .replace('T', " ");
        let warning = if zh && !f.zh_warning.is_empty() {
            &f.zh_warning
        } else {
            &f.warning
        };
        stack()
            .gap_2()
            .child(
                p.muted()
                    .truncate()
                    .child(format!("{bytes}  ·  {modified}")),
            )
            .when(!warning.is_empty(), |e| {
                e.child(
                    p.muted()
                        .p_2()
                        .rounded_md()
                        .bg(p.warning)
                        .child(warning.clone()),
                )
            })
    }

    fn show_cover(&self, i: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = Palette::new(cx);
        let button = if self.in_detail {
            p.button("back-cover")
                .h(px(28.))
                .px_2()
                .gap_1()
                .text_size(px(12.))
                .child(icon("undo-2", 14.))
                .child(self.t("模型概览", "Overview"))
        } else {
            p.tool(
                "back-cover",
                "undo-2",
                self.t("返回模型概览", "Show model overview"),
                false,
            )
        };
        button.on_click(cx.listener(move |v, _, w, cx| {
            if v.can_leave(cx) {
                v.focus.focus(w, cx);
                v.select(Some(i), None, w, cx);
            }
        }))
    }

    fn note_text(&self, title: &'static str, text: &str, p: Palette) -> Div {
        stack().gap_1().child(heading(title)).child(
            div()
                .text_size(px(13.))
                .text_color(p.muted)
                .child(text.to_owned()),
        )
    }

    pub(crate) fn inspector(&mut self, i: usize, cx: &mut Context<Self>) -> Div {
        let p = Palette::new(cx);
        let media = self.media(i, cx);
        let m = &self.library.models[i];
        let working = self
            .file
            .map(|j| &m.files[j])
            .filter(|f| f.group == "working" && !f.notes.is_empty());
        stack()
            .w(px(PANEL))
            .h_full()
            .flex_shrink_0()
            .border_l_1()
            .border_color(p.border)
            .bg(p.surface)
            .child(
                row()
                    .px_5()
                    .h(px(72.))
                    .flex_shrink_0()
                    .gap_2()
                    .child(p.muted().truncate().child(format!("#{}", m.number)))
                    .when(m.favorite, |e| {
                        e.child(row().text_color(rgb(0xd89217)).child(icon("star", 15.)))
                    })
                    .child(div().flex_1())
                    .when(self.file.is_some(), |e| e.child(self.show_cover(i, cx)))
                    .child(
                        primary("open-detail")
                            .child(self.t("查看详情", "View details"))
                            .child(icon("arrow-up-right", 15.))
                            .on_click(cx.listener(|v, _, w, cx| v.open_detail(w, cx))),
                    ),
            )
            .child(
                stack()
                    .id(("inspector", i))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        stack()
                            .flex_shrink_0()
                            .px_5()
                            .pb_5()
                            .gap_3()
                            .child(
                                div()
                                    .text_size(px(18.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(m.name.clone()),
                            )
                            .child(media)
                            .child(self.metadata(i, cx))
                            .when(!m.notes.is_empty(), |e| {
                                e.child(self.note_text(
                                    self.t("模型备注", "Model notes"),
                                    &m.notes,
                                    p,
                                ))
                            })
                            .child(p.line())
                            .child(
                                row()
                                    .gap_2()
                                    .child(heading(self.t("模型文件", "Files")))
                                    .child(p.muted().child(m.files.len().to_string())),
                            )
                            .child(self.file_list(i, cx))
                            .when_some(self.file, |e, j| e.child(self.file_info(i, j, cx)))
                            .when_some(working, |e, f| {
                                e.child(self.note_text(
                                    self.t("工作文件备注", "Working file notes"),
                                    &f.notes,
                                    p,
                                ))
                            }),
                    ),
            )
    }

    pub(crate) fn detail_header(&self, i: usize, cx: &mut Context<Self>) -> Div {
        let p = Palette::new(cx);
        let m = &self.library.models[i];
        row()
            .h(px(72.))
            .flex_shrink_0()
            .px_5()
            .gap_3()
            .child(
                p.button("back-to-gallery")
                    .child(icon("arrow-left", 16.))
                    .child(self.t("返回模型库", "Back to library"))
                    .on_click(cx.listener(|v, _, window, cx| v.back_to_gallery(window, cx))),
            )
            .child(p.muted().child(format!("#{}", m.number)))
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .text_size(px(19.))
                    .font_weight(FontWeight::BOLD)
                    .child(m.name.clone()),
            )
            .child(self.model_actions(i, cx))
    }

    pub(crate) fn detail_page(&mut self, i: usize, width: f32, cx: &mut Context<Self>) -> Div {
        let p = Palette::new(cx);
        let media = self.media(i, cx);
        let m = &self.library.models[i];
        let working = self.file.is_some_and(|j| m.files[j].group == "working");
        let overview = card(p)
            .child(
                row()
                    .h(px(28.))
                    .justify_between()
                    .child(heading(if self.file.is_some() {
                        self.t("文件预览", "File preview")
                    } else {
                        self.t("模型概览", "Overview")
                    }))
                    .when(self.file.is_some(), |e| e.child(self.show_cover(i, cx))),
            )
            .child(media)
            .child(self.metadata(i, cx))
            .when(working && !m.notes.is_empty(), |e| {
                e.child(p.line()).child(self.note_text(
                    self.t("模型备注", "Model notes"),
                    &m.notes,
                    p,
                ))
            });
        let files = card(p)
            .child(
                row()
                    .justify_between()
                    .child(
                        row()
                            .gap_2()
                            .child(heading(self.t("模型文件", "Files")))
                            .child(p.muted().child(m.files.len().to_string())),
                    )
                    .child(self.attachment_actions(i, cx)),
            )
            .child(
                stack()
                    .id(("detail-files", i))
                    .max_h(px(280.))
                    .overflow_y_scroll()
                    .child(self.file_list(i, cx).flex_shrink_0()),
            )
            .child(p.line())
            .child(self.file_actions(i, cx))
            .when_some(self.file, |e, j| e.child(self.file_info(i, j, cx)))
            .when_some(self.file.filter(|&j| !m.files[j].project()), |e, j| {
                e.child(
                    p.button("save-as")
                        .child(icon("download", 15.))
                        .child(self.t("另存为…", "Save as…"))
                        .on_click(cx.listener(move |v, _, w, cx| v.export_asset(i, j, w, cx))),
                )
            });
        row()
            .flex_1()
            .min_h_0()
            .items_start()
            .px_5()
            .gap_4()
            .child(
                stack()
                    .id(("overview", i))
                    .w(px((width * 0.41).clamp(286., 540.)))
                    .h_full()
                    .pb_5()
                    .overflow_y_scroll()
                    .child(overview),
            )
            .child(
                stack()
                    .id(("projects", i))
                    .flex_1()
                    .h_full()
                    .gap_4()
                    .pb_5()
                    .overflow_y_scroll()
                    .child(files)
                    .child(self.notes_editor(i, cx)),
            )
    }

    fn notes_editor(&self, i: usize, cx: &mut Context<Self>) -> Div {
        let m = &self.library.models[i];
        let p = Palette::new(cx);
        let current = self.file.and_then(|j| m.files.get(j));
        let working = current.is_some_and(|f| f.group == "working");
        let dirty = self.dirty(cx);
        let editable = self.library.indexed && !m.read_only;
        let notes_title = if working {
            self.t("工作文件备注", "Working file notes")
        } else {
            self.t("模型备注", "Model notes")
        };
        let header = row()
            .justify_between()
            .gap_1()
            .flex_wrap()
            .child(heading(notes_title))
            .when(editable, |el| {
                el.child(
                    row()
                        .gap_2()
                        .justify_end()
                        .when(dirty, |el| {
                            el.child(
                                p.button("discard")
                                    .child(self.t("放弃修改", "Discard"))
                                    .on_click(cx.listener(|v, _, w, cx| {
                                        if v.saving {
                                            return;
                                        }
                                        v.notice = None;
                                        v.select(v.selected, v.file, w, cx);
                                        v.refresh(false, w, cx);
                                    })),
                            )
                        })
                        .child(
                            primary("save")
                                .when(!dirty || self.saving, |el| {
                                    el.opacity(0.45).cursor_default()
                                })
                                .child(self.t("保存备注", "Save notes"))
                                .on_click(cx.listener(|v, _, w, cx| v.save(w, cx))),
                        ),
                )
            });
        card(p)
            .child(header)
            .child(
                Textarea::new(&self.notes)
                    .h(px(94.))
                    .aria_label(notes_title)
                    .readonly(!editable || self.saving),
            )
            .when(!self.library.indexed, |el| {
                el.child(p.muted().child(self.t(
                    "当前只读，请先在侧边栏建立索引。",
                    "Build an index in the sidebar to enable editing.",
                )))
            })
            .when(m.read_only, |el| {
                el.child(p.muted().child(self.t("此模型只读", "Read-only model")))
            })
    }
}
