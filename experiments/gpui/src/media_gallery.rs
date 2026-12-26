//! Images and videos share a responsive grid but have independent pages and viewers.
use super::*;
use crate::{
    model_ops::reveal_label,
    model_page::{file_size, modified},
    player::{Player, timestamp},
    preview::Thumbnail,
    ui::{Palette, icon, row, stack},
};
use gpui_kit::component::tooltip::Tooltip;

pub(crate) struct VideoPopup {
    pub(crate) file: usize,
    pub(crate) player: Entity<Player>,
}

const GAP: f32 = 12.;

struct Layout {
    columns: usize,
    start: usize,
    per_page: usize,
    poster_width: f32,
}

impl Layout {
    fn new(width: f32, count: usize, offset: usize) -> Self {
        let columns = count.min(if width >= 504. { 3 } else { 2 }).max(1);
        let per_page = columns * 2;
        let start = offset.min(count.saturating_sub(1)) / per_page * per_page;
        let poster_width = if count == 1 {
            (width * 0.4).clamp(128., 172.)
        } else {
            ((width + GAP) / columns as f32 - GAP).floor()
        };
        Self {
            columns,
            start,
            per_page,
            poster_width,
        }
    }
}

impl Gallery {
    pub(crate) fn play_video(
        &mut self,
        i: usize,
        j: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.saving || self.modal_open() || self.selected != Some(i) || self.inventory.is_some()
        {
            return;
        }
        let model = &self.library.models[i];
        let Some(file) = model.files.get(j).filter(|f| f.group == "video") else {
            return;
        };
        let player = cx.new(|cx| {
            Player::new(
                self.root.clone(),
                model.clone(),
                file.clone(),
                self.zh,
                w,
                cx,
            )
        });
        self.video_popup = Some(VideoPopup { file: j, player });
        self.focus.focus(w, cx);
        cx.notify();
    }

    pub(crate) fn media_gallery(
        &mut self,
        i: usize,
        files: &[usize],
        width: f32,
        title: Div,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = Palette::new(cx);
        let images = self.library.models[i].files[files[0]].group == "image";
        let offset = if images {
            self.image_offset
        } else {
            self.video_offset
        };
        let layout = Layout::new(width, files.len(), offset);
        let mut header = row().justify_between().child(title);
        let end = (layout.start + layout.per_page).min(files.len());
        if files.len() > layout.per_page {
            let prev = layout.start.saturating_sub(layout.per_page);
            let page = layout.start / layout.per_page + 1;
            let pages = files.len().div_ceil(layout.per_page);
            header = header.child(
                row()
                    .gap_1()
                    .child(
                        p.tool(
                            if images { "prev-images" } else { "prev-videos" },
                            "chevron-left",
                            self.t("上一页", "Previous page"),
                            false,
                        )
                        .when(page == 1, |e| e.opacity(0.3).cursor_default())
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if images {
                                v.image_offset = prev;
                            } else {
                                v.video_offset = prev;
                            }
                            cx.notify();
                        })),
                    )
                    .child(p.muted().child(format!("{page} / {pages}")))
                    .child(
                        p.tool(
                            if images { "next-images" } else { "next-videos" },
                            "chevron-right",
                            self.t("下一页", "Next page"),
                            false,
                        )
                        .when(page == pages, |e| e.opacity(0.3).cursor_default())
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if page < pages {
                                if images {
                                    v.image_offset = end;
                                } else {
                                    v.video_offset = end;
                                }
                                cx.notify();
                            }
                        })),
                    ),
            );
        }
        let mut grid = stack().gap_3().child(header);
        for chunk in files[layout.start..end].chunks(layout.columns) {
            let mut line = row().gap(px(GAP));
            for &j in chunk {
                line = line.child(self.media_tile(i, j, &layout, cx));
            }
            grid = grid.child(line);
        }
        grid
    }

    fn media_tile(
        &mut self,
        i: usize,
        j: usize,
        layout: &Layout,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = Palette::new(cx);
        let m = &self.library.models[i];
        let f = &m.files[j];
        let photo = f.group == "image";
        let poster = self.cache.thumbnail(&self.root, m, f, cx);
        let width = layout.poster_width;
        let single = layout.columns == 1;
        let name = f.path.rsplit('/').next().unwrap_or_default().to_owned();
        let frame = row()
            .relative()
            .flex_shrink_0()
            .w(px(width))
            .h(px((width * 9. / 16.).round()))
            .overflow_hidden()
            .rounded_lg()
            .justify_center()
            .bg(if photo { p.canvas } else { rgb(0x212b3a) })
            .text_color(if photo { p.muted } else { white().into() });
        let frame = match poster {
            Thumbnail::Pending => frame.child(icon(if photo { "image" } else { "film" }, 22.)),
            Thumbnail::Unavailable => frame.child(
                stack()
                    .items_center()
                    .gap_1()
                    .text_size(px(12.))
                    .child(icon(if photo { "image-off" } else { "video-off" }, 18.))
                    .child(self.t("无法预览", "No preview")),
            ),
            Thumbnail::Ready(image, None) => frame
                .child(
                    img(image)
                        .size_full()
                        .rounded_lg()
                        .object_fit(ObjectFit::Contain),
                )
                .when(f.path == m.cover, |e| {
                    e.child(
                        row()
                            .absolute()
                            .bottom_1()
                            .right_1()
                            .px_1()
                            .rounded_sm()
                            .text_size(px(11.))
                            .bg(rgba(0x080b12c4))
                            .text_color(white())
                            .child(self.t("封面", "Cover")),
                    )
                }),
            Thumbnail::Ready(image, Some(duration)) => frame
                .child(
                    img(image)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .rounded_lg()
                        .object_fit(ObjectFit::Cover),
                )
                .child(
                    div()
                        .absolute()
                        .right_1()
                        .bottom_1()
                        .text_size(px(11.))
                        .rounded_sm()
                        .px_1()
                        .bg(rgba(0x080b12c4))
                        .child(timestamp(duration)),
                )
                .child(
                    row()
                        .relative()
                        .size(px(34.))
                        .rounded_full()
                        .justify_center()
                        .bg(rgba(0x101826aa))
                        .border_1()
                        .border_color(rgba(0xffffff88))
                        .child(icon("play", 16.)),
                ),
        };
        let caption = div().w_full().truncate().text_size(px(13.)).child(name);
        let tile = if single {
            row().w_full().gap_3().child(frame).child(
                stack()
                    .flex_1()
                    .gap_1()
                    .child(caption.font_weight(FontWeight::SEMIBOLD))
                    .child(p.muted().child(file_size(f)))
                    .child(p.muted().truncate().child(modified(f))),
            )
        } else {
            stack().w(px(width)).gap_1().child(frame).child(caption)
        };
        tile.id(("media-tile", j))
            .cursor_pointer()
            .hover(move |el| el.text_color(p.accent))
            .tooltip({
                let path = f.path.clone();
                move |window, cx| Tooltip::new(path.clone()).build(window, cx)
            })
            .on_click(cx.listener(move |v, _, w, cx| {
                if photo {
                    v.open_attachment(i, j, w, cx);
                } else {
                    v.play_video(i, j, w, cx);
                }
            }))
    }

    pub(crate) fn media_file_tools(&self, i: usize, j: usize, cx: &mut Context<Self>) -> Div {
        let p = Palette::new(cx);
        let f = &self.library.models[i].files[j];
        let path = f.path.clone();
        row()
            .gap_2()
            .child(p.muted().child(file_size(f)))
            .when(self.in_detail, |e| {
                e.child(
                    p.tool(
                        "reveal-media",
                        "folder-search",
                        reveal_label(self.zh),
                        false,
                    )
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.dismiss(w, cx);
                        v.reveal_file(path.clone(), w, cx);
                    })),
                )
                .child(
                    p.tool(
                        "save-media",
                        "download",
                        self.t("另存为…", "Save as…"),
                        false,
                    )
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.dismiss(w, cx);
                        v.export_asset(i, j, w, cx);
                    })),
                )
            })
    }

    pub(crate) fn video_dialog(&self, popup: &VideoPopup, cx: &mut Context<Self>) -> Div {
        let p = Palette::new(cx);
        let i = self.selected.expect("video belongs to the current model");
        let j = popup.file;
        let f = &self.library.models[i].files[j];
        let name = f.path.rsplit('/').next().unwrap_or_default().to_owned();
        let controls = row()
            .h(px(48.))
            .flex_shrink_0()
            .gap_2()
            .px_2()
            .child(icon("film", 17.))
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name),
            )
            .child(self.media_file_tools(i, j, cx))
            .child(
                p.tool("close-video", "x", self.t("关闭视频", "Close video"), false)
                    .on_click(cx.listener(|v, _, w, cx| v.dismiss(w, cx))),
            );
        stack()
            .size_full()
            .max_w(px(1024.))
            .max_h(px(688.))
            .rounded_xl()
            .shadow_lg()
            .bg(p.surface)
            .overflow_hidden()
            .px_2()
            .pb_1()
            .child(controls)
            .child(div().flex_1().min_h_0().child(popup.player.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::{GAP, Layout};

    #[test]
    fn single_video_leaves_room_for_text_and_grids_are_bounded() {
        let single = Layout::new(345., 1, 0);
        assert_eq!(single.columns, 1);
        assert!(single.poster_width < 160.);
        for (width, columns) in [(343., 2), (540., 3)] {
            for count in 2..32 {
                for offset in 0..40 {
                    let page = Layout::new(width, count, offset);
                    assert_eq!(page.columns, count.min(columns));
                    let used = (page.poster_width + GAP) * page.columns as f32 - GAP;
                    assert!(used <= width);
                    assert!(page.per_page <= 6);
                    assert!(page.start < count);
                    assert!(
                        (page.start..page.start + page.per_page).contains(&offset.min(count - 1))
                    );
                }
            }
        }
    }
}
