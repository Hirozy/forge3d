//! Navigation within a model never retargets the file notes or the fork source.
use super::*;
use crate::{
    preview::Source,
    ui::{Palette, icon, row, stack},
};
use forge3d_core::{Model, Patch};

#[derive(Clone, Copy, Debug, PartialEq)]
struct Slide {
    file: usize,
    kind: &'static str,
    number: usize,
}

fn slides(model: &Model, selected: Option<usize>) -> Vec<Slide> {
    let mut slides = Vec::new();
    let cover = selected.or_else(|| library::cover(model));
    let mut add = |file, kind, number| slides.push(Slide { file, kind, number });
    if let Some(file) = cover.filter(|i| model.files[*i].group == "image") {
        add(file, "asset", 0);
    }
    // Each working copy may include the entire original photo album. Show a
    // single project's pictures at a time and switch projects via Files.
    let project = cover.filter(|i| model.files[*i].project()).or_else(|| {
        selected
            .is_none()
            .then(|| {
                model
                    .files
                    .iter()
                    .position(|f| f.project() && (f.pictures > 0 || !f.plates.is_empty()))
            })
            .flatten()
    });
    if let Some(file) = project {
        let f = &model.files[file];
        if f.has_cover && cover == Some(file) {
            add(file, "cover", 0);
        }
        for n in 1..=f.pictures {
            add(file, "picture", n);
        }
        for &n in &f.plates {
            add(file, "plate", n);
        }
    }
    for (i, f) in model.files.iter().enumerate() {
        if f.group == "image" && Some(i) != cover {
            add(i, "asset", 0);
        }
    }
    slides
}

impl Gallery {
    pub(crate) fn step_photo(&mut self, step: isize, cx: &mut Context<Self>) {
        let Some(i) = self.selected else { return };
        let count = slides(&self.library.models[i], self.file).len();
        if count > 0 {
            self.slide = (self.slide as isize + step).rem_euclid(count as isize) as usize;
            cx.notify();
        }
    }

    pub(crate) fn album(&mut self, i: usize, full: bool, cx: &mut Context<Self>) -> Div {
        let p = Palette::new(cx);
        let m = &self.library.models[i];
        let list = slides(m, self.file);
        let Some(slide) = list.get(self.slide).or_else(|| list.first()) else {
            return row()
                .w_full()
                .h(px(94.))
                .rounded_lg()
                .justify_center()
                .gap_2()
                .bg(p.canvas)
                .text_color(p.muted)
                .child(icon("box", 22.))
                .child(self.t("暂无预览", "No preview"));
        };
        let f = &m.files[slide.file];
        let source = Source {
            kind: slide.kind,
            number: slide.number,
            side: if full { 1600 } else { 720 },
        };
        let image = self.cache.get(&self.root, m, f, source, cx);
        let current = if self.slide < list.len() {
            self.slide
        } else {
            0
        };
        let label = match slide.kind {
            "picture" => format!("{} {}", self.t("内嵌图片", "Photo"), slide.number),
            "plate" => format!("{} {}", self.t("打印盘", "Plate"), slide.number),
            "asset" => f.path.rsplit('/').next().unwrap_or("").to_string(),
            _ => self.t("封面", "Cover").to_string(),
        };
        let can_set = self.in_detail
            && !full
            && self.library.indexed
            && !m.read_only
            && matches!(slide.kind, "cover" | "asset");
        let reset = m.cover == f.path;
        let path = if reset { String::new() } else { f.path.clone() };
        let mut panel = stack().w_full().gap_1().when(full, |e| e.h_full());
        if full {
            panel = panel.child(
                row()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(m.name.clone()),
                    )
                    .child(
                        p.tool("exit-preview", "x", self.t("关闭", "Close"), false)
                            .on_click(cx.listener(|v, _, w, cx| v.dismiss(w, cx))),
                    ),
            );
        }
        let frame = row()
            .id(if full { "photo-large" } else { "photo" })
            .w_full()
            .min_h_0()
            .when(full, |e| e.flex_1())
            .when(!full, |e| e.h(px(if self.in_detail { 276. } else { 204. })))
            .bg(p.canvas)
            .text_color(p.muted)
            .rounded_lg()
            .overflow_hidden()
            .p_2()
            .justify_center()
            .when_some(image.clone(), |el, image| {
                el.child(img(image).size_full().object_fit(ObjectFit::Contain))
            })
            .when(image.is_none(), |el| el.child(icon("image", 32.)))
            .when(!full, |e| {
                e.cursor_pointer().on_click(cx.listener(|v, _, w, cx| {
                    if !v.saving {
                        v.lightbox = true;
                        v.focus.focus(w, cx);
                        cx.notify();
                    }
                }))
            });
        panel = panel.child(frame);
        // Keep a bounded strip around the current image, even for very large
        // albums. The two arrow controls still wrap through the entire album.
        if full && list.len() > 1 {
            const STRIP: usize = 11;
            let start = current
                .saturating_sub(STRIP / 2)
                .min(list.len().saturating_sub(STRIP));
            let mut strip = row().justify_center().flex_shrink_0().h(px(72.)).gap_2();
            for (index, photo) in list.iter().enumerate().skip(start).take(STRIP) {
                let src = Source {
                    kind: photo.kind,
                    number: photo.number,
                    side: 120,
                };
                let thumbnail = self.cache.get(&self.root, m, &m.files[photo.file], src, cx);
                let tile = row()
                    .id(("album-photo", index))
                    .size(px(60.))
                    .justify_center()
                    .rounded_lg()
                    .border_1()
                    .border_color(p.border)
                    .bg(p.canvas)
                    .p_1()
                    .cursor_pointer()
                    .when(index == current, |e| e.border_2().border_color(p.accent))
                    .hover(move |s| s.border_color(p.accent))
                    .when_some(thumbnail, |e, image| {
                        e.child(img(image).size_full().object_fit(ObjectFit::Contain))
                    })
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.slide = index;
                        cx.notify();
                    }));
                strip = strip.child(tile);
            }
            panel = panel.child(strip);
        }
        panel.child(
            row()
                .h(px(32.))
                .flex_shrink_0()
                .gap_1()
                .when(list.len() > 1, |e| {
                    e.child(
                        p.tool(
                            "prev-slide",
                            "chevron-left",
                            self.t("上一张", "Previous image"),
                            false,
                        )
                        .on_click(cx.listener(|v, _, _, cx| v.step_photo(-1, cx))),
                    )
                    .child(p.muted().child(format!("{} / {}", current + 1, list.len())))
                    .child(
                        p.tool(
                            "next-slide",
                            "chevron-right",
                            self.t("下一张", "Next image"),
                            false,
                        )
                        .on_click(cx.listener(|v, _, _, cx| v.step_photo(1, cx))),
                    )
                })
                .child(p.muted().flex_1().truncate().child(label))
                .when(can_set, |e| {
                    e.child(
                        p.tool(
                            "set-cover",
                            "image",
                            if reset {
                                self.t("恢复自动封面", "Automatic cover")
                            } else {
                                self.t("设为模型封面", "Set as cover")
                            },
                            reset,
                        )
                        .on_click(cx.listener(move |v, _, w, cx| {
                            v.patch_model(
                                Patch {
                                    cover: Some(path.clone()),
                                    ..Default::default()
                                },
                                w,
                                cx,
                            );
                        })),
                    )
                })
                .when(!full, |e| {
                    e.child(
                        p.tool("zoom", "maximize-2", self.t("放大查看", "Enlarge"), false)
                            .on_click(cx.listener(|v, _, w, cx| {
                                if !v.saving {
                                    v.lightbox = true;
                                    v.focus.focus(w, cx);
                                    cx.notify();
                                }
                            })),
                    )
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Model, slides};
    use forge3d_core::FileEntry;

    #[test]
    fn photos_and_numbered_plates_do_not_repeat_across_forks() {
        let project = FileEntry {
            group: "original".into(),
            has_cover: true,
            pictures: 2,
            plates: vec![2, 7],
            ..Default::default()
        };
        let m = Model {
            files: vec![
                project.clone(),
                FileEntry {
                    group: "working".into(),
                    ..project
                },
                FileEntry {
                    group: "image".into(),
                    path: "assets/detail.png".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let result = slides(&m, None);
        assert_eq!(
            result
                .iter()
                .map(|s| (s.kind, s.number))
                .collect::<Vec<_>>(),
            [
                ("cover", 0),
                ("picture", 1),
                ("picture", 2),
                ("plate", 2),
                ("plate", 7),
                ("asset", 0)
            ]
        );
        assert_eq!(slides(&m, Some(1))[2].file, 1);
        assert_eq!(slides(&m, Some(2)).len(), 1);
    }
}
