mod gallery;

use super::*;
use crate::library::Layout as GalleryLayout;
use gallery::Nav;
use gpui_kit::component::{Icon, input::Input, tooltip::Tooltip};
use std::collections::BTreeMap;

const SIDE: f32 = 204.;
pub(crate) const PANEL: f32 = 358.;
pub(crate) const BRAND: u32 = 0x3767db;

#[derive(Clone, Copy)]
pub(crate) struct Palette {
    pub(crate) ink: Rgba,
    pub(crate) muted: Rgba,
    pub(crate) border: Rgba,
    pub(crate) sidebar: Rgba,
    pub(crate) canvas: Rgba,
    pub(crate) surface: Rgba,
    pub(crate) tint: Rgba,
    pub(crate) accent: Rgba,
    pub(crate) warning: Rgba,
}

impl Palette {
    pub(crate) fn new(cx: &App) -> Self {
        if Theme::global(cx).is_dark() {
            Self {
                ink: rgb(0xeeeef3),
                muted: rgb(0xaaaebc),
                border: rgb(0x383b44),
                sidebar: rgb(0x21232a),
                canvas: rgb(0x181a1f),
                surface: rgb(0x24272e),
                tint: rgb(0x2c4063),
                accent: rgb(0x8db8ff),
                warning: rgb(0x583e27),
            }
        } else {
            Self {
                ink: rgb(0x212630),
                muted: rgb(0x667181),
                border: rgb(0xe1e4e9),
                sidebar: rgb(0xeef1f6),
                canvas: rgb(0xf6f7f9),
                surface: white().into(),
                tint: rgb(0xdce7fd),
                accent: rgb(0x255bc9),
                warning: rgb(0xffefdf),
            }
        }
    }

    pub(crate) fn muted(self) -> Div {
        div().text_color(self.muted).text_size(px(12.))
    }

    pub(crate) fn line(self) -> Div {
        div().w_full().h(px(1.)).bg(self.border).flex_shrink_0()
    }

    pub(crate) fn button(self, id: &'static str) -> Stateful<Div> {
        button_base(id)
            .border_1()
            .border_color(self.border)
            .bg(self.surface)
            .hover(move |s| s.bg(self.tint).text_color(self.accent))
    }

    pub(crate) fn tool(
        self,
        id: &'static str,
        symbol: &'static str,
        label: &'static str,
        active: bool,
    ) -> Stateful<Div> {
        row()
            .id(id)
            .size(px(32.))
            .flex_shrink_0()
            .justify_center()
            .rounded_md()
            .cursor_pointer()
            .text_color(if active { self.accent } else { self.muted })
            .hover(move |s| s.bg(self.tint).text_color(self.accent))
            .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
            .child(icon(symbol, 18.))
    }
}

pub fn icon(name: &'static str, side: f32) -> Icon {
    // Icon resolves the surrounding text color before drawing the SVG.
    Icon::default()
        .path(format!("icons/{name}.svg"))
        .size(px(side))
}

pub(crate) fn row() -> Div {
    div().flex().items_center()
}
pub(crate) fn stack() -> Div {
    div().flex().flex_col().min_w_0()
}
pub(crate) fn button_base(id: &'static str) -> Stateful<Div> {
    row()
        .id(id)
        .h(px(32.))
        .px_3()
        .gap_2()
        .rounded_md()
        .cursor_pointer()
        .text_size(px(13.))
        .justify_center()
}
pub(crate) fn primary(id: &'static str) -> Stateful<Div> {
    button_base(id)
        .bg(rgb(BRAND))
        .text_color(white())
        .hover(|s| s.bg(rgb(0x244fc8)))
}

#[derive(Clone, Copy)]
struct Grid {
    columns: usize,
    width: f32,
    height: f32,
}

impl Grid {
    fn new(available: f32, layout: GalleryLayout) -> Self {
        if layout == GalleryLayout::List {
            return Self {
                columns: 1,
                width: (available - 40.).floor(),
                height: 84.,
            };
        }
        let expanded = layout == GalleryLayout::Large;
        let columns = ((available - 26.) / if expanded { 298. } else { 195. })
            .floor()
            .max(if expanded { 1. } else { 2. }) as usize;
        let width = ((available - 40. - (columns - 1) as f32 * 14.) / columns as f32).floor();
        Self {
            columns,
            width,
            height: (width * 0.76).clamp(134., 302.).round() + 64.,
        }
    }
}

impl Gallery {
    fn nav(
        &self,
        filter: Nav,
        label: String,
        count: usize,
        symbol: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = Palette::new(cx);
        let active = self.inventory.is_none() && filter.active(&self.filter);
        row()
            .id(SharedString::from(format!("nav-{filter:?}")))
            .w_full()
            .h(px(36.))
            .gap_2()
            .px_3()
            .rounded_md()
            .cursor_pointer()
            .text_size(px(13.))
            .text_color(p.ink)
            .when(active, |e| {
                e.bg(p.tint)
                    .text_color(p.accent)
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .when(!active, |e| e.hover(move |s| s.bg(p.canvas)))
            .on_click(cx.listener(move |view, _, window, cx| {
                if !view.can_leave(cx) {
                    return;
                }
                view.inventory = None;
                view.in_detail = false;
                view.focus.focus(window, cx);
                if matches!(filter, Nav::All) {
                    view.reset_filters(window, cx);
                } else {
                    filter.toggle(&mut view.filter);
                    view.refilter(window, cx);
                }
            }))
            .child(icon(symbol, 16.))
            .child(div().flex_1().truncate().child(label))
            .child(p.muted().child(count.to_string()))
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = Palette::new(cx);
        let mut categories = BTreeMap::<&str, usize>::new();
        let mut favorites = 0;
        let mut videos = 0;
        let mut recent = 0;
        let history: std::collections::HashSet<_> = self.recent.iter().collect();
        for m in &self.library.models {
            *categories.entry(&m.category).or_default() += 1;
            recent += usize::from(history.contains(&m.number));
            favorites += usize::from(m.favorite);
            videos += usize::from(library::has_video(m));
        }
        let root_name = self
            .root
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        stack()
            .h_full()
            .w(px(SIDE))
            .flex_shrink_0()
            .bg(Rgba {
                a: if cfg!(target_os = "macos") { 0.82 } else { 1. },
                ..p.sidebar
            })
            .border_r_1()
            .border_color(p.border)
            .child(
                row()
                    .h(px(76.))
                    .px_5()
                    .gap_3()
                    .flex_shrink_0()
                    .child(
                        row()
                            .size(px(34.))
                            .rounded_lg()
                            .bg(rgb(BRAND))
                            .text_color(white())
                            .justify_center()
                            .child(icon("box", 23.)),
                    )
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(20.))
                            .child("Forge3D"),
                    ),
            )
            .child(
                stack()
                    .px_3()
                    .gap_1()
                    .child(
                        primary("import-model")
                            .mb_2()
                            .h(px(34.))
                            .child(icon("plus", 16.))
                            .child(self.t("导入模型", "Import model"))
                            .on_click(cx.listener(|v, _, w, cx| {
                                if !v.busy && v.can_leave(cx) {
                                    v.inventory = None;
                                    v.begin_import(w, cx);
                                }
                            })),
                    )
                    .child(self.nav(
                        Nav::All,
                        self.t("全部模型", "All models").into(),
                        self.library.models.len(),
                        "layout-grid",
                        cx,
                    ))
                    .child(self.nav(
                        Nav::Favorites,
                        self.t("收藏", "Favorites").into(),
                        favorites,
                        "star",
                        cx,
                    ))
                    .child(self.nav(
                        Nav::Videos,
                        self.t("含视频", "With video").into(),
                        videos,
                        "film",
                        cx,
                    ))
                    .child(self.nav(
                        Nav::Recent,
                        self.t("最近打开", "Recently opened").into(),
                        recent,
                        "clock",
                        cx,
                    ))
                    .child(
                        row()
                            .id("filaments")
                            .h(px(36.))
                            .gap_2()
                            .px_3()
                            .rounded_md()
                            .cursor_pointer()
                            .text_size(px(13.))
                            .when(self.inventory.is_some(), |e| {
                                e.bg(p.tint)
                                    .text_color(p.accent)
                                    .font_weight(FontWeight::SEMIBOLD)
                            })
                            .when(self.inventory.is_none(), |e| {
                                e.hover(move |s| s.bg(p.canvas))
                            })
                            .child(icon("spool", 16.))
                            .child(self.t("耗材库", "Filaments"))
                            .on_click(cx.listener(|v, _, w, cx| v.open_inventory(w, cx))),
                    ),
            )
            .child(
                stack()
                    .px_5()
                    .py_3()
                    .gap_2()
                    .child(p.line())
                    .child(p.muted().child(self.t("分类", "Categories"))),
            )
            .child(
                stack()
                    .id("categories")
                    .overflow_y_scroll()
                    .flex_1()
                    .min_h_0()
                    .px_3()
                    .gap_1()
                    .children(categories.into_iter().map(|(label, count)| {
                        self.nav(
                            Nav::Category(label.to_owned()),
                            self.category_label(label),
                            count,
                            "folder",
                            cx,
                        )
                        .flex_shrink_0()
                    })),
            )
            .child(
                stack()
                    .px_4()
                    .py_3()
                    .gap_2()
                    .flex_shrink_0()
                    .child(p.line())
                    .child(
                        p.muted()
                            .id("root-name")
                            .truncate()
                            .child(root_name)
                            .tooltip({
                                let path = self.root.display().to_string();
                                move |window, cx| Tooltip::new(path.clone()).build(window, cx)
                            }),
                    )
                    .child(
                        row()
                            .gap_1()
                            .child(
                                p.button("folder")
                                    .flex_1()
                                    .px_1()
                                    .child(icon("folder-open", 16.))
                                    .child(self.t("切换模型库", "Open library"))
                                    .on_click(cx.listener(|v, _, w, cx| v.choose_root(w, cx))),
                            )
                            .child(
                                p.tool(
                                    "agents",
                                    "bot",
                                    self.t("配置 Agent", "Set up agents"),
                                    false,
                                )
                                .on_click(
                                    cx.listener(|v, _, w, cx| v.agent_setup(false, false, w, cx)),
                                ),
                            ),
                    )
                    .when(!self.library.indexed, |e| {
                        e.child(
                            p.button("build-index")
                                .child(icon("database", 15.))
                                .child(self.t("建立索引", "Build index"))
                                .on_click(cx.listener(|v, _, w, cx| {
                                    if v.can_leave(cx) {
                                        v.inventory = None;
                                        v.refresh(true, w, cx);
                                    }
                                })),
                        )
                    })
                    .child(
                        row()
                            .justify_between()
                            .when(self.library.indexed, |e| {
                                e.child(
                                    p.tool(
                                        "rebuild",
                                        "database",
                                        self.t("重建索引", "Rebuild index"),
                                        false,
                                    )
                                    .on_click(cx.listener(
                                        |v, _, w, cx| {
                                            if v.can_leave(cx) {
                                                v.inventory = None;
                                                v.cache.clear(cx);
                                                v.refresh(true, w, cx);
                                            }
                                        },
                                    )),
                                )
                            })
                            .child(
                                p.tool(
                                    "appearance",
                                    match self.theme {
                                        None => "monitor",
                                        Some(ThemeMode::Light) => "sun",
                                        Some(ThemeMode::Dark) => "moon",
                                    },
                                    self.t(
                                        "切换外观（系统、浅色、深色）",
                                        "Switch appearance (system, light, dark)",
                                    ),
                                    false,
                                )
                                .on_click(cx.listener(
                                    |v, _, w, cx| {
                                        v.cycle_theme(w, cx);
                                        v.save_preferences(cx);
                                    },
                                )),
                            )
                            .child(
                                row()
                                    .id("language")
                                    .gap_1()
                                    .cursor_pointer()
                                    .text_size(px(12.))
                                    .text_color(p.muted)
                                    .hover(move |s| s.text_color(p.accent))
                                    .child(icon("languages", 15.))
                                    .child(self.t("English", "中文"))
                                    .on_click(cx.listener(|v, _, w, cx| {
                                        v.zh = !v.zh;
                                        v.save_preferences(cx);
                                        if let Some(inv) = &v.inventory {
                                            inv.update(cx, |inv, cx| inv.set_language(v.zh, cx));
                                        }
                                        let label = v.t("搜索模型", "Search");
                                        v.search
                                            .update(cx, |s, cx| s.set_placeholder(label, w, cx));
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
    }

    fn toolbar(&self, width: f32, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = Palette::new(cx);
        let title = self.t("模型库", "Model library");
        let compact = width < 625.;
        row()
            .w_full()
            .h(px(72.))
            .flex_shrink_0()
            .px_4()
            .gap_1()
            .child(
                p.tool(
                    "sidebar",
                    "panel-left",
                    self.t("切换侧边栏", "Toggle sidebar"),
                    self.show_sidebar,
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    v.show_sidebar = !v.show_sidebar;
                    cx.notify();
                })),
            )
            .when(!compact, |el| {
                el.child(
                    row()
                        .flex_1()
                        .min_w_0()
                        .gap_2()
                        .pl_1()
                        .child(
                            div()
                                .truncate()
                                .text_size(px(20.))
                                .font_weight(FontWeight::BOLD)
                                .child(title),
                        )
                        .child(p.muted().child(self.visible.len().to_string())),
                )
            })
            .child(
                div()
                    .id("gallery-search")
                    .tooltip({
                        let hint = self.t(
                            "搜索名称、编号、作者、分类、标签或文件路径",
                            "Search by name, number, author, category, tag or file path",
                        );
                        move |window, cx| Tooltip::new(hint).build(window, cx)
                    })
                    .when(compact, |el| el.flex_1().min_w_0())
                    .when(!compact, |el| el.w(px(228.)))
                    .child(
                        Input::new(&self.search)
                            .prefix(icon("search", 15.))
                            .cleanable(true),
                    ),
            )
            .child(
                p.tool(
                    "refresh",
                    "refresh-cw",
                    self.t("重新加载", "Refresh"),
                    false,
                )
                .on_click(cx.listener(|view, _, window, cx| {
                    if view.can_leave(cx) && !view.busy {
                        view.cache.clear(cx);
                        view.refresh(false, window, cx);
                    }
                })),
            )
            .child(self.state_menu(cx))
            .when(!self.filter.recent, |el| el.child(self.sort_menu(cx)))
            .child(self.layout_menu(cx))
            .when(self.selected.is_some(), |el| {
                el.child(
                    p.tool(
                        "preview",
                        "panel-right",
                        self.t("切换预览栏", "Toggle preview"),
                        self.show_preview,
                    )
                    .on_click(cx.listener(|v, _, _, cx| v.toggle_preview(cx))),
                )
            })
    }

    fn tile(&mut self, i: usize, grid: Grid, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = Palette::new(cx);
        let m = &self.library.models[i];
        let selected = self.selected == Some(i);
        let image = library::cover(m).and_then(|ix| {
            self.cache.get(
                &self.root,
                m,
                &m.files[ix],
                preview::Source::tile(&m.files[ix]),
                cx,
            )
        });
        let list = self.layout == GalleryLayout::List;
        let label = self.category_label(&m.category);
        let preferred = library::has_preferred(m);
        stack()
            .id(("model", i))
            .relative()
            .when(list, |el| el.flex_row().items_center().px_2())
            .w(px(grid.width))
            .flex_shrink_0()
            .h(px(grid.height))
            .bg(p.surface)
            .border_1()
            .overflow_hidden()
            .cursor_pointer()
            .border_color(if selected { p.accent } else { p.border })
            .rounded(px(12.))
            .when(selected, |e| e.border_2())
            .hover(move |s| s.border_color(p.accent).shadow_sm())
            .tooltip({
                let title = m.name.clone();
                move |window, cx| Tooltip::new(title.clone()).build(window, cx)
            })
            .on_click(cx.listener(move |v, event: &ClickEvent, w, cx| {
                if v.can_leave(cx) {
                    v.focus.focus(w, cx);
                    v.select(Some(i), None, w, cx);
                    if event.click_count() == 2 {
                        v.open_detail(w, cx);
                    }
                }
            }))
            .child(
                row()
                    .relative()
                    .when(list, |el| el.size(px(68.)).flex_shrink_0())
                    .when(!list, |el| el.w_full().flex_1().min_h_0())
                    .overflow_hidden()
                    .justify_center()
                    .p_1()
                    .text_color(p.muted)
                    .when_some(image.clone(), |el, image| {
                        el.child(img(image).size_full().object_fit(ObjectFit::Contain))
                    })
                    .when(image.is_none(), |el| el.child(icon("box", 34.)))
                    .when(m.favorite, |el| {
                        el.child(
                            div()
                                .absolute()
                                .top_2()
                                .right_2()
                                .text_color(rgb(0xd89217))
                                .child(icon("star", 15.)),
                        )
                    }),
            )
            .child(
                stack()
                    .when(list, |el| el.flex_1())
                    .when(!list, |el| el.flex_shrink_0())
                    .h(px(60.))
                    .justify_center()
                    .gap_1()
                    .mx_3()
                    .pb_1()
                    .child(
                        div()
                            .w_full()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(m.name.clone()),
                    )
                    .child(
                        row()
                            .gap_2()
                            .text_size(px(12.))
                            .text_color(p.muted)
                            .child(
                                div()
                                    .text_color(if selected { p.accent } else { p.muted })
                                    .child(format!("#{}", m.number)),
                            )
                            .child(div().flex_1().truncate().child(label))
                            .when(library::needs_review(m), |el| {
                                el.child(
                                    div()
                                        .text_color(rgb(0xd89217))
                                        .child(icon("circle-alert", 14.)),
                                )
                            })
                            .when(library::has_video(m), |el| el.child(icon("film", 13.))),
                    ),
            )
            .when(list && grid.width >= 490., |el| {
                let originals = m.files.iter().filter(|f| f.group == "original").count();
                let copies = m.files.iter().filter(|f| f.group == "working").count();
                el.child(p.muted().mr_3().child(if self.zh {
                    format!("{originals} 份原件 · {copies} 份副本")
                } else {
                    format!("Originals {originals} · Working {copies}")
                }))
            })
            .when(preferred, |el| el.child(self.preferred_menu(i, list, cx)))
    }

    fn grid(&self, grid: Grid, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let columns = grid.columns;
        uniform_list(
            "model-grid",
            self.visible.len().div_ceil(columns),
            cx.processor(move |v, rows: std::ops::Range<usize>, _, cx| {
                rows.map(|r| {
                    let first = r * columns;
                    let mut line = row()
                        .w_full()
                        .h(px(grid.height + 14.))
                        .pb(px(14.))
                        .gap(px(14.))
                        .px_5();
                    for n in first..(first + columns).min(v.visible.len()) {
                        line = line.child(v.tile(v.visible[n], grid, cx));
                    }
                    line
                })
                .collect()
            }),
        )
        .size_full()
        .track_scroll(&self.scroll)
    }
}

impl Gallery {
    pub(crate) fn modal_open(&self) -> bool {
        self.switching
            || self.pending_index.is_some()
            || self.model_dialog.is_some()
            || self.import_dialog.is_some()
            || self.setup.is_some()
            || self.video_popup.is_some()
            || self.lightbox.is_some()
    }

    pub(crate) fn open_inventory(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.inventory.is_some() || self.busy || !self.can_leave(cx) {
            return;
        }
        self.focus.focus(w, cx);
        self.notice = None;
        self.in_detail = false;
        let inv = cx.new(|cx| inventory::InventoryView::new(self.root.clone(), self.zh, w, cx));
        cx.subscribe(&inv, |v, _, _: &inventory::Indexed, cx| {
            v.library.indexed = true;
            cx.notify();
        })
        .detach();
        self.inventory = Some(inv);
        cx.notify();
    }

    pub(crate) fn dismiss(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        if self.pending_index.is_some() {
            self.pending_index = None;
        } else if self.import_dialog.is_some() {
            self.cancel_import(w, cx);
        } else {
            self.model_dialog = None;
            self.lightbox = None;
            self.video_popup = None;
            self.setup = None;
        }
        self.focus.focus(w, cx);
        cx.notify();
    }

    fn overlay(&mut self, cx: &mut Context<Self>) -> Div {
        let p = Palette::new(cx);
        let content = if self.switching {
            stack()
                .rounded_xl()
                .p_5()
                .bg(p.surface)
                .child(self.t("正在打开模型库…", "Opening library…"))
        } else if self.pending_index.is_some() {
            self.index_prompt(cx)
        } else if let Some(video) = &self.video_popup {
            self.video_dialog(video, cx)
        } else if self.import_dialog.is_some() {
            self.render_import_dialog(cx)
        } else if self.model_dialog.is_some() {
            self.render_model_dialog(cx)
        } else if self.setup.is_some() {
            self.setup_dialog(cx)
        } else {
            stack()
                .size_full()
                .bg(p.surface)
                .rounded_xl()
                .p_4()
                .shadow_lg()
                .child(self.album(self.selected.expect("preview selection"), None, cx))
        };
        row()
            .absolute()
            .inset_0()
            .p_6()
            .justify_center()
            .occlude()
            .bg(rgba(0x090f1d88))
            .child(content)
    }

    fn modal_key(&mut self, key: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if !self.modal_open() {
            if self.in_detail && key.keystroke.key == "escape" {
                self.back_to_gallery(w, cx);
                cx.stop_propagation();
            }
            return;
        }
        if self.pending_index.is_some() {
            if key.keystroke.key == "escape" {
                self.dismiss(w, cx);
            }
            cx.stop_propagation();
            return;
        }
        match key.keystroke.key.as_str() {
            "escape" => self.dismiss(w, cx),
            "space" if self.video_popup.is_some() => {
                if !key.is_held {
                    self.video_popup
                        .as_ref()
                        .unwrap()
                        .player
                        .update(cx, |p, cx| {
                            p.toggle();
                            cx.notify();
                        });
                }
            }
            "left" if self.lightbox.is_some() => self.step_photo(-1, cx),
            "right" if self.lightbox.is_some() => self.step_photo(1, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.startup_error.is_some() {
            return self.startup_page(cx).into_any_element();
        }
        let p = Palette::new(cx);
        let modal = self.modal_open();
        if modal && !self.dialog_visible && self.model_dialog.is_none() {
            self.focus.focus(window, cx);
        }
        self.dialog_visible = modal;
        let detail = self.selected.filter(|_| self.in_detail);
        let preview = self
            .selected
            .filter(|_| self.show_preview && !self.in_detail && self.inventory.is_none());
        let width = f32::from(window.viewport_size().width)
            - if self.show_sidebar { SIDE } else { 0. }
            - if preview.is_some() { PANEL } else { 0. };
        let grid = Grid::new(width, self.layout);
        self.cache.capacity = grid.columns
            * ((f32::from(window.viewport_size().height) / grid.height).ceil() as usize + 2)
            + 8;
        if self.inventory.is_none() && !self.in_detail && self.columns != grid.columns {
            let first = self.scroll.0.borrow().base_handle.logical_scroll_top().0 * self.columns;
            self.scroll
                .scroll_to_item_strict(first / grid.columns, ScrollStrategy::Top);
            self.columns = grid.columns;
        }

        let notice = self.notice.clone();
        row()
            .relative()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::navigate))
            .capture_key_down(cx.listener(Self::modal_key))
            .when(
                self.inventory.is_none()
                    && self.pending_index.is_none()
                    && (!modal || self.import_dialog.is_some()),
                |el| {
                    el.on_drop(cx.listener(|v, paths: &ExternalPaths, w, cx| {
                        v.drop_files(paths.paths().to_vec(), w, cx)
                    }))
                },
            )
            .when(
                !modal && self.inventory.is_none() && !self.in_detail,
                |el| {
                    el.on_action(cx.listener(|v, _: &Find, w, cx| {
                        v.search.read(cx).focus_handle(cx).focus(w, cx)
                    }))
                    .on_action(cx.listener(|v, _: &TogglePreview, _, cx| v.toggle_preview(cx)))
                },
            )
            .when(!modal && self.in_detail, |el| {
                el.on_action(cx.listener(|v, _: &SaveNotes, w, cx| v.save(w, cx)))
            })
            .when(!modal && self.inventory.is_none(), |el| {
                el.on_action(cx.listener(|v, _: &ToggleSidebar, _, cx| {
                    v.show_sidebar = !v.show_sidebar;
                    cx.notify();
                }))
            })
            .on_action(cx.listener(|v, _: &Quit, _, cx| {
                if v.can_leave(cx) {
                    cx.quit();
                }
            }))
            .text_color(p.ink)
            .text_size(px(14.))
            .when(self.show_sidebar, |el| el.child(self.sidebar(cx)))
            .when_some(self.inventory.clone(), |e, inv| {
                e.child(stack().flex_1().h_full().bg(p.canvas).child(inv))
            })
            .when(self.inventory.is_none(), |e| {
                e.child(
                    stack()
                        .bg(p.canvas)
                        .flex_1()
                        .h_full()
                        .when_some(detail, |el, i| el.child(self.detail_header(i, cx)))
                        .when(detail.is_none(), |el| el.child(self.toolbar(width, cx)))
                        .when(detail.is_none() && self.filter != Filter::default(), |el| {
                            el.child(self.active_filters(cx))
                        })
                        .when_some(notice, |el, text| {
                            el.child(
                                row()
                                    .gap_2()
                                    .mx_5()
                                    .mb_3()
                                    .px_3()
                                    .py_1()
                                    .bg(p.warning)
                                    .rounded_md()
                                    .child(div().flex_1().text_size(px(13.)).child(text))
                                    .child(
                                        p.tool(
                                            "dismiss-notice",
                                            "x",
                                            self.t("关闭", "Dismiss"),
                                            false,
                                        )
                                        .on_click(
                                            cx.listener(|v, _, _, cx| {
                                                v.notice = None;
                                                cx.notify();
                                            }),
                                        ),
                                    ),
                            )
                        })
                        .when_some(detail, |el, i| el.child(self.detail_page(i, width, cx)))
                        .when(detail.is_none() && !self.visible.is_empty(), |el| {
                            el.child(div().flex_1().min_h_0().child(self.grid(grid, cx)))
                        })
                        .when(detail.is_none() && self.visible.is_empty(), |el| {
                            el.child(
                                stack()
                                    .flex_1()
                                    .justify_center()
                                    .items_center()
                                    .gap_3()
                                    .text_color(p.muted)
                                    .child(icon("boxes", 36.))
                                    .child(if self.busy {
                                        self.t("正在读取模型库…", "Loading library…")
                                    } else if self.filter.recent && self.recent.is_empty() {
                                        self.t(
                                            "用切片器打开模型后，它会显示在这里",
                                            "Models opened in a slicer will appear here",
                                        )
                                    } else {
                                        self.t("没有符合条件的模型", "No matching models")
                                    })
                                    .when(
                                        !self.busy
                                            && (self.filter != Filter::default()
                                                || !self.search.read(cx).value().is_empty()),
                                        |el| {
                                            el.child(
                                                p.button("clear-no-results")
                                                    .child(self.t("清空筛选", "Clear filters"))
                                                    .on_click(cx.listener(|v, _, w, cx| {
                                                        v.reset_filters(w, cx)
                                                    })),
                                            )
                                        },
                                    ),
                            )
                        }),
                )
            })
            .when_some(preview, |el, i| el.child(self.inspector(i, cx)))
            .when(modal, |e| e.child(self.overlay(cx)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{GalleryLayout, Grid, PANEL, SIDE};

    #[test]
    fn grid_keeps_caption_space_and_accounts_for_both_panels() {
        for (window, normal, large) in [(940., 2, 1), (1260., 3, 2), (1536., 4, 3)] {
            let available = window - SIDE - PANEL;
            let list = Grid::new(available, GalleryLayout::List);
            assert_eq!(list.columns, 1);
            assert_eq!(list.width, available - 40.);
            assert_eq!(list.height, 84.);
            for (layout, expected) in [(GalleryLayout::Grid, normal), (GalleryLayout::Large, large)]
            {
                let grid = Grid::new(available, layout);
                assert_eq!(grid.columns, expected);
                let used = 40. + grid.width * expected as f32 + (expected - 1) as f32 * 14.;
                assert!(used <= available && used > available - expected as f32);
                assert!(grid.height >= 134. + 64.);
            }
        }
    }
}
