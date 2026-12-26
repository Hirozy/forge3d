//! The gallery inspector and the detail page share media and file selection.
//! Only the detail page mounts editing controls.
use super::*;
use crate::ui::{PANEL, Palette, icon, primary, row, stack};
use forge3d_core::FileEntry;
use gpui_kit::component::{input::Textarea, tooltip::Tooltip};
use std::collections::BTreeMap;

// Declaration order controls the detail page, never the underlying model.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Section {
    Originals,
    Working,
    Videos,
    Images,
    OtherProjects,
    Attachments,
}

impl Section {
    fn for_file(f: &FileEntry) -> Self {
        match f.group.as_str() {
            "original" => Self::Originals,
            "working" => Self::Working,
            "video" => Self::Videos,
            "image" => Self::Images,
            "other" => Self::OtherProjects,
            _ => Self::Attachments,
        }
    }

    fn label(self, view: &Gallery) -> &'static str {
        match self {
            Self::Originals => view.t("原始模型", "Original models"),
            Self::Working => view.t("工作副本", "Working copies"),
            Self::Videos => view.t("视频", "Videos"),
            Self::Images => view.t("图片", "Images"),
            Self::OtherProjects => view.t("其他工程", "Other projects"),
            Self::Attachments => view.t("其他附件", "Other attachments"),
        }
    }

    fn style(self, p: Palette) -> (&'static str, Rgba) {
        match self {
            Self::Originals => ("file-box", p.accent),
            Self::Working => ("file-pen", rgb(0x129b81)),
            Self::Videos => ("film", rgb(0x9361dc)),
            Self::Images => ("image", rgb(0xd98a24)),
            Self::OtherProjects => ("file", p.muted),
            Self::Attachments => ("paperclip", p.muted),
        }
    }
}

// Keep the scanner's indices, including when two folders contain the same name.
fn file_sections(files: &[FileEntry]) -> BTreeMap<Section, Vec<usize>> {
    let mut sections = BTreeMap::new();
    for (j, file) in files.iter().enumerate() {
        sections
            .entry(Section::for_file(file))
            .or_insert_with(Vec::new)
            .push(j);
    }
    sections
}

pub(super) fn file_size(f: &FileEntry) -> String {
    if f.size < 1_048_576 {
        format!("{:.1} KiB", f.size as f64 / 1024.)
    } else {
        format!("{:.1} MiB", f.size as f64 / 1_048_576.)
    }
}

pub(super) fn modified(f: &FileEntry) -> String {
    // The scanner already writes timestamps in the local time zone.
    f.modified
        .get(..16)
        .unwrap_or(&f.modified)
        .replace('T', " ")
}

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
        self.overview_scroll = ScrollHandle::new();
        self.in_detail = true;
        self.focus.focus(window, cx);
        cx.notify();
    }

    pub(crate) fn back_to_gallery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.in_detail || !self.can_leave(cx) {
            return;
        }
        self.in_detail = false;
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn metadata(&self, i: usize, cx: &App) -> Div {
        let p = Palette::new(cx);
        let m = &self.library.models[i];
        let zh = self.zh;
        let project_author = self.in_detail
            && self
                .file
                .or_else(|| library::cover(m))
                .is_some_and(|j| m.files[j].project() && m.files[j].author == m.author);
        stack()
            .gap_2()
            .when(m.dir != m.name, |e| {
                e.child(
                    row()
                        .gap_2()
                        .text_color(p.muted)
                        .child(icon("folder-open", 14.))
                        .child(p.muted().flex_1().child(m.dir.clone())),
                )
            })
            .when(!project_author && !m.author.is_empty(), |e| {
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

    fn file_row(&self, i: usize, j: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let m = &self.library.models[i];
        let f = &m.files[j];
        let p = Palette::new(cx);
        let section = Section::for_file(f);
        let active = self.file == Some(j);
        let summary = if section == Section::Working {
            f.notes.lines().map(str::trim).find(|line| !line.is_empty())
        } else {
            None
        };
        let symbol = if m.preferred == f.path {
            "pin"
        } else if section == Section::Videos {
            "play"
        } else {
            section.style(p).0
        };
        let caption = if self.in_detail {
            file_size(f)
        } else {
            match section {
                Section::Originals => self.t("原件", "Original"),
                Section::Working => self.t("工作文件", "Working"),
                Section::Videos => self.t("视频", "Video"),
                Section::Images => self.t("图片", "Image"),
                Section::Attachments => self.t("附件", "Asset"),
                Section::OtherProjects => self.t("工程", "Project"),
            }
            .to_owned()
        };
        row()
            .id(("file", j))
            .w_full()
            .h(px(if summary.is_some() {
                52.
            } else if self.in_detail {
                36.
            } else {
                34.
            }))
            .flex_shrink_0()
            .px_2()
            .gap_2()
            .rounded_md()
            .cursor_pointer()
            .text_size(px(13.))
            .when(active, |el| el.bg(p.tint).text_color(p.accent))
            .when(!active, |el| el.hover(move |s| s.bg(p.canvas)))
            .child(icon(symbol, 15.))
            .child(
                stack()
                    .flex_1()
                    .child(
                        div()
                            .truncate()
                            .child(f.path.rsplit('/').next().unwrap_or("").to_owned()),
                    )
                    .when_some(summary, |el, text| {
                        el.child(p.muted().truncate().child(text.to_owned()))
                    }),
            )
            .child(p.muted().child(caption))
            .tooltip({
                let path = if summary.is_some() {
                    format!("{}\n{}", f.path, f.notes)
                } else {
                    f.path.clone()
                };
                move |window, cx| Tooltip::new(path.clone()).build(window, cx)
            })
            .on_click(cx.listener(move |v, _, w, cx| {
                if section == Section::Videos {
                    v.play_video(i, j, w, cx);
                } else if v.can_leave(cx) {
                    v.focus.focus(w, cx);
                    v.select(Some(i), Some(j), w, cx);
                }
            }))
    }

    fn working_row(&self, i: usize, j: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let m = &self.library.models[i];
        let f = &m.files[j];
        let id = m.id.clone();
        let dir = m.dir.clone();
        let path = f.path.clone();
        let label = if !self.library.indexed || m.read_only {
            self.t("查看备注", "View notes")
        } else if f.notes.is_empty() {
            self.t("添加备注", "Add notes")
        } else {
            self.t("编辑备注", "Edit notes")
        };
        row()
            .id(("working-row", j))
            .gap_2()
            .child(self.file_row(i, j, cx).flex_1().min_w_0())
            .child(
                Palette::new(cx)
                    .button("working-notes")
                    .flex_shrink_0()
                    .px_2()
                    .gap_1()
                    .child(icon("message-square-text", 15.))
                    .child(label)
                    .on_click(cx.listener(move |v, _, window, cx| {
                        if !v.in_detail
                            || v.selected != Some(i)
                            || v.saving
                            || v.modal_open()
                            || v.library.models[i].id != id
                            || v.library.models[i].dir != dir
                        {
                            return;
                        }
                        // A refresh can reorder files between rendering and clicking.
                        let Some(file) = v.library.models[i]
                            .files
                            .iter()
                            .position(|entry| entry.group == "working" && entry.path == path)
                        else {
                            return;
                        };
                        if v.file != Some(file) {
                            if !v.can_leave(cx) {
                                return;
                            }
                            v.select(Some(i), Some(file), window, cx);
                        }
                        // The editor follows the preview in the independently scrolling column.
                        v.overview_scroll.scroll_to_item(1);
                        v.notes.read(cx).focus_handle(cx).focus(window, cx);
                        cx.notify();
                    })),
            )
    }

    fn preview_files(&self, i: usize, cx: &mut Context<Self>) -> Div {
        let files = &self.library.models[i].files;
        let mut indices = (0..files.len()).collect::<Vec<_>>();
        indices.sort_by_key(|&j| !files[j].project());
        stack().children(indices.into_iter().map(|j| self.file_row(i, j, cx)))
    }

    fn file_info(&self, f: &FileEntry, cx: &App) -> Div {
        let p = Palette::new(cx);
        let warning = if self.zh && !f.zh_warning.is_empty() {
            &f.zh_warning
        } else {
            &f.warning
        };
        let summary = if self.in_detail {
            format!("{} {}", self.t("修改于", "Modified"), modified(f))
        } else {
            format!("{}  ·  {}", file_size(f), modified(f))
        };
        stack()
            .gap_2()
            .child(p.muted().truncate().child(summary))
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

    fn detail_files(&mut self, i: usize, width: f32, cx: &mut Context<Self>) -> Div {
        let p = Palette::new(cx);
        let files = &self.library.models[i].files;
        let active = self
            .file
            .or_else(|| files.iter().position(|f| f.group == "original"))
            .or_else(|| {
                files
                    .iter()
                    .position(|f| f.project() && f.group != "working")
            });
        let header = row()
            .flex_shrink_0()
            .justify_between()
            .child(
                row()
                    .gap_2()
                    .child(heading(self.t("模型文件", "Files")))
                    .child(p.muted().child(files.len().to_string())),
            )
            .child(self.attachment_actions(i, cx));
        let mut column = stack().gap_3().flex_shrink_0().child(header);
        for (section, indices) in file_sections(files) {
            let (symbol, color) = section.style(p);
            let title = row()
                .gap_2()
                .child(
                    row()
                        .size(px(26.))
                        .rounded_md()
                        .justify_center()
                        .bg(Rgba { a: 0.12, ..color })
                        .text_color(color)
                        .child(icon(symbol, 16.)),
                )
                .child(heading(section.label(self)))
                .child(p.muted().child(indices.len().to_string()));
            let mut group = card(p).p_3().gap_2();
            if matches!(section, Section::Videos | Section::Images) {
                group = group.child(self.media_gallery(i, &indices, width - 26., title, cx));
            } else {
                group = group.child(title);
                for j in indices {
                    group = group.child(if section == Section::Working {
                        self.working_row(i, j, cx)
                    } else {
                        self.file_row(i, j, cx)
                    });
                    if Some(j) == active {
                        group = group.child(self.file_controls(i, j, cx));
                    }
                }
            }
            column = column.child(group);
        }
        column
    }

    fn file_controls(&self, i: usize, j: usize, cx: &mut Context<Self>) -> Div {
        let f = &self.library.models[i].files[j];
        let p = Palette::new(cx);
        stack()
            .gap_2()
            .px_2()
            .pb_1()
            .child(self.file_actions(i, j, cx))
            .when_some(self.file, |e, _| e.child(self.file_info(f, cx)))
            .when(!f.project(), |e| {
                e.child(
                    p.button("save-as")
                        .child(icon("download", 15.))
                        .child(self.t("另存为…", "Save as…"))
                        .on_click(cx.listener(move |v, _, w, cx| v.export_asset(i, j, w, cx))),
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
                v.overview_scroll.scroll_to_top_of_item(0);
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
        let media = self.album(i, Some(204.), cx);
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
                    .child(p.muted().child(self.t("预览", "Preview")))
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
                            .child(self.preview_files(i, cx))
                            .when_some(self.file, |e, j| e.child(self.file_info(&m.files[j], cx)))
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

    fn project_info(&self, i: usize, file: usize, cx: &mut Context<Self>) -> Div {
        let f = &self.library.models[i].files[file];
        let p = Palette::new(cx);
        let count = f.plates.len();
        let path = f.path.clone();
        let plates = if self.zh {
            format!("{count} 个打印盘")
        } else if count == 1 {
            "1 plate".into()
        } else {
            format!("{count} plates")
        };
        row()
            .gap_2()
            .child(
                stack()
                    .min_w_0()
                    .flex_1()
                    .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(
                        if f.title.is_empty() {
                            path.clone()
                        } else {
                            f.title.clone()
                        },
                    ))
                    .when(!f.author.is_empty(), |e| {
                        e.child(p.muted().truncate().child(format!(
                            "{} · {}",
                            self.t("作者", "Author"),
                            f.author
                        )))
                    }),
            )
            .when(count == 0, |e| e.child(p.muted().child(plates.clone())))
            .when(count > 0, |e| {
                e.child(
                    p.button("file-plates")
                        .flex_shrink_0()
                        .child(icon("layers", 14.))
                        .child(plates)
                        .on_click(cx.listener(move |v, _, w, cx| {
                            if let Some(j) = v
                                .library
                                .models
                                .get(i)
                                .and_then(|m| m.files.iter().position(|f| f.path == path))
                            {
                                v.open_plates(i, j, w, cx);
                            }
                        })),
                )
            })
    }

    pub(crate) fn reset_cover(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.patch_model(
            forge3d_core::Patch {
                cover: Some(String::new()),
                ..Default::default()
            },
            w,
            cx,
        );
    }

    pub(crate) fn detail_page(&mut self, i: usize, width: f32, cx: &mut Context<Self>) -> Div {
        let p = Palette::new(cx);
        let media = self.album(i, Some(if width < 820. { 204. } else { 276. }), cx);
        let preview_width = (width * 0.41).clamp(286., 540.);
        let files_width = width - preview_width - 56.; // Outer margins and column gap.
        let m = &self.library.models[i];
        let project = self
            .file
            .or_else(|| library::cover(m))
            .filter(|&j| m.files[j].project());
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
            .when_some(project, |e, j| e.child(self.project_info(i, j, cx)))
            .when(!m.cover.is_empty() && !m.read_only, |e| {
                e.child(
                    row()
                        .gap_2()
                        .child(p.muted().truncate().flex_1().child(m.cover.clone()))
                        .child(
                            p.button("reset-cover")
                                .flex_shrink_0()
                                .child(icon("undo-2", 14.))
                                .child(self.t("恢复自动封面", "Automatic cover"))
                                .on_click(cx.listener(|v, _, w, cx| v.reset_cover(w, cx))),
                        ),
                )
            })
            .child(self.metadata(i, cx));
        row()
            .flex_1()
            .min_h_0()
            .items_start()
            .px_5()
            .gap_4()
            .child(
                stack()
                    .id(("overview", i))
                    .track_scroll(&self.overview_scroll)
                    .w(px(preview_width))
                    .h_full()
                    .pb_5()
                    .gap_4()
                    .overflow_y_scroll()
                    .child(overview)
                    .child(self.notes_editor(i, cx)),
            )
            .child(
                stack()
                    .id(("projects", i))
                    .flex_1()
                    .h_full()
                    .gap_4()
                    .pb_5()
                    .overflow_y_scroll()
                    .child(self.detail_files(i, files_width, cx)),
            )
    }

    fn notes_editor(&self, i: usize, cx: &mut Context<Self>) -> Div {
        let m = &self.library.models[i];
        let p = Palette::new(cx);
        let working = self.draft.as_ref().and_then(|d| d.file.as_deref());
        let dirty = self.dirty(cx);
        let editable = (self.library.indexed || dirty) && !m.read_only;
        let notes_title = if working.is_some() {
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
            .when_some(working, |el, path| {
                el.child(p.muted().truncate().child(path.to_owned()))
            })
            .child(
                Textarea::new(&self.notes)
                    .h(px(94.))
                    .aria_label(notes_title)
                    .readonly(!editable || self.saving),
            )
            .when(!editable && !m.read_only, |el| {
                el.child(
                    p.button("index-notes")
                        .child(self.t("建立索引以编辑备注", "Build index to edit notes"))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.defer_edit(Some(i), cx, |v, w, cx| {
                                v.overview_scroll.scroll_to_item(1);
                                v.notes.read(cx).focus_handle(cx).focus(w, cx);
                            });
                        })),
                )
            })
            .when(m.read_only, |el| {
                el.child(p.muted().child(self.t("此模型只读", "Read-only model")))
            })
            .when(working.is_some() && !m.notes.is_empty(), |e| {
                e.child(p.line()).child(self.note_text(
                    self.t("模型备注", "Model notes"),
                    &m.notes,
                    p,
                ))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{FileEntry, Section, file_sections};
    use forge3d_core::scan::file_group;

    #[test]
    fn detail_sections_keep_same_named_projects_and_media_distinct() {
        let files = [
            "assets/print.mp4",
            "working/Part.3mf",
            "assets/photos/part.png",
            "originals/Part.3mf",
            "assets/part.pdf",
            "working/v2/Part.3mf",
            "Part.3mf",
            "assets/Part.3mf",
            "assets/second.mov",
        ]
        .map(|path| FileEntry {
            path: path.into(),
            group: file_group(path).into(),
            ..Default::default()
        });
        assert_eq!(
            file_sections(&files).into_iter().collect::<Vec<_>>(),
            [
                (Section::Originals, vec![3, 6]),
                (Section::Working, vec![1, 5]),
                (Section::Videos, vec![0, 8]),
                (Section::Images, vec![2]),
                (Section::OtherProjects, vec![7]),
                (Section::Attachments, vec![4]),
            ]
        );
        assert_eq!(file_sections(&files[3..4]).len(), 1);
        assert!(file_sections(&[]).is_empty());
    }
}
