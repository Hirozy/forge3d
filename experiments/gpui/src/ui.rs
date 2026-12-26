use super::*;
use gpui_kit::component::{
    Icon,
    input::{Input, Textarea},
    tooltip::Tooltip,
};
use std::collections::BTreeMap;

const SIDE: f32 = 204.;
const PANEL: f32 = 358.;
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
    fn new(available: f32, expanded: bool) -> Self {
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
        filter: Filter,
        label: String,
        count: usize,
        symbol: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = Palette::new(cx);
        let active = self.inventory.is_none() && self.filter == filter;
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
                view.focus.focus(window, cx);
                view.filter = filter.clone();
                view.refilter(window, cx);
            }))
            .child(icon(symbol, 16.))
            .child(div().flex_1().truncate().child(label))
            .child(p.muted().child(count.to_string()))
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = Palette::new(cx);
        let mut categories = BTreeMap::<String, usize>::new();
        let mut favorites = 0;
        let mut videos = 0;
        for m in &self.library.models {
            if !m.category.is_empty() {
                *categories.entry(m.category.clone()).or_default() += 1;
            }
            favorites += usize::from(m.favorite);
            videos += usize::from(Filter::Videos.accepts(m));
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
                        Filter::All,
                        self.t("全部模型", "All models").into(),
                        self.library.models.len(),
                        "layout-grid",
                        cx,
                    ))
                    .child(self.nav(
                        Filter::Favorites,
                        self.t("收藏", "Favorites").into(),
                        favorites,
                        "star",
                        cx,
                    ))
                    .child(self.nav(
                        Filter::Videos,
                        self.t("含视频", "With video").into(),
                        videos,
                        "film",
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
                    .py_4()
                    .gap_4()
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
                        self.nav(Filter::Category(label.clone()), label, count, "folder", cx)
                            .flex_shrink_0()
                    })),
            )
            .child(
                stack()
                    .p_4()
                    .gap_3()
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
                                .on_click(cx.listener(|v, _, w, cx| v.cycle_theme(w, cx))),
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
                                        if let Some(inv) = &v.inventory {
                                            inv.update(cx, |inv, cx| inv.set_language(v.zh, cx));
                                        }
                                        let label =
                                            v.t("搜索名称、编号、标签", "Number, name or tag");
                                        v.search
                                            .update(cx, |s, cx| s.set_placeholder(label, w, cx));
                                        if let Some(p) = v.player.as_ref() {
                                            p.update(cx, |p, cx| {
                                                p.zh = v.zh;
                                                cx.notify();
                                            });
                                        }
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
    }

    fn toolbar(&self, width: f32, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = Palette::new(cx);
        let title = match &self.filter {
            Filter::All => self.t("模型库", "Model library").to_owned(),
            Filter::Favorites => self.t("收藏", "Favorites").to_owned(),
            Filter::Videos => self.t("含视频", "With video").to_owned(),
            Filter::Category(name) => name.clone(),
        };
        let compact = width < 575.;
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
            .child(
                p.tool(
                    "density",
                    if self.expanded {
                        "grid-3x3"
                    } else {
                        "grid-2x2"
                    },
                    if self.expanded {
                        self.t("标准缩略图", "Standard thumbnails")
                    } else {
                        self.t("大缩略图", "Large thumbnails")
                    },
                    false,
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    v.expanded = !v.expanded;
                    cx.notify();
                })),
            )
            .when(self.selected.is_some(), |el| {
                el.child(
                    p.tool(
                        "details",
                        "panel-right",
                        self.t("切换详情", "Toggle details"),
                        self.show_details,
                    )
                    .on_click(cx.listener(|v, _, w, cx| v.toggle_details(w, cx))),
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
        let label = if m.category.is_empty() {
            self.t("未分类", "Uncategorized").to_owned()
        } else {
            m.category.clone()
        };
        stack()
            .id(("model", i))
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
            .on_click(cx.listener(move |v, _, w, cx| {
                if v.can_leave(cx) {
                    v.focus.focus(w, cx);
                    v.show_details = true;
                    v.select(Some(i), None, w, cx);
                }
            }))
            .child(
                row()
                    .relative()
                    .w_full()
                    .flex_1()
                    .min_h_0()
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
                    .flex_shrink_0()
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
                            .when(Filter::Videos.accepts(m), |el| el.child(icon("film", 13.))),
                    ),
            )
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

    fn inspector(&mut self, i: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = Palette::new(cx);
        let album = if self.player.is_none() {
            Some(self.album(i, false, cx))
        } else {
            None
        };
        let m = &self.library.models[i];
        let zh = self.zh;
        let current = self.file.and_then(|j| m.files.get(j));
        let working = current.is_some_and(|f| f.group == "working");
        let dirty = self.dirty(cx);
        let editable = self.library.indexed && !m.read_only;
        let notes_title = if working {
            self.t("工作文件备注", "Working file notes")
        } else {
            self.t("模型备注", "Model notes")
        };
        let file_rows = m
            .files
            .iter()
            .enumerate()
            .map(|(j, f)| {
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
                    .h(px(35.))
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
            })
            .collect::<Vec<_>>();
        stack()
            .w(px(PANEL))
            .h_full()
            .flex_shrink_0()
            .border_l_1()
            .border_color(p.border)
            .bg(p.surface)
            .child(
                stack()
                    .id(("inspector", i))
                    .p_5()
                    .size_full()
                    .overflow_y_scroll()
                    .child(
                        stack()
                            .flex_shrink_0()
                            .gap_3()
                            .child(
                                row()
                                    .justify_between()
                                    .gap_1()
                                    .child(p.muted().truncate().child(format!("#{}", m.number)))
                                    .when(self.file.is_some(), |el| {
                                        el.child(
                                            p.tool(
                                                "back-cover",
                                                "undo-2",
                                                self.t("返回封面", "Show cover"),
                                                false,
                                            )
                                            .on_click(
                                                cx.listener(move |v, _, w, cx| {
                                                    if v.can_leave(cx) {
                                                        v.select(Some(i), None, w, cx);
                                                    }
                                                }),
                                            ),
                                        )
                                    })
                                    .child(self.model_actions(i, cx)),
                            )
                            .child(
                                div()
                                    .text_size(px(18.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(m.name.clone()),
                            )
                            .when_some(self.player.clone(), |el, player| {
                                el.child(player).child(p.muted().child(if zh {
                                    "视频预览 · 无声"
                                } else {
                                    "Video preview · muted"
                                }))
                            })
                            .when_some(album, |el, album| el.child(album))
                            .when(!m.author.is_empty(), |el| {
                                el.child(p.muted().truncate().child(m.author.clone()))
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
                                el.child(row().gap_1().flex_wrap().children(m.tags.iter().map(
                                    |tag| {
                                        p.muted()
                                            .max_w_full()
                                            .truncate()
                                            .px_2()
                                            .py_1()
                                            .rounded_md()
                                            .bg(p.canvas)
                                            .child(tag.clone())
                                    },
                                )))
                            })
                            .child(p.line())
                            .child(
                                row()
                                    .justify_between()
                                    .child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(self.t("模型文件", "Files")),
                                    )
                                    .child(self.attachment_actions(i, cx)),
                            )
                            .child(stack().children(file_rows))
                            .child(self.file_actions(i, cx))
                            .when_some(current, |el, f| {
                                let bytes = if f.size < 1_048_576 {
                                    format!("{:.1} KiB", f.size as f64 / 1024.)
                                } else {
                                    format!("{:.1} MiB", f.size as f64 / 1_048_576.)
                                };
                                let warning = if zh && !f.zh_warning.is_empty() {
                                    &f.zh_warning
                                } else {
                                    &f.warning
                                };
                                el.child(
                                    p.muted()
                                        .truncate()
                                        .child(format!("{}  ·  {}", bytes, f.modified)),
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
                            })
                            .when_some(self.file.filter(|&j| !m.files[j].project()), |e, j| {
                                e.child(
                                    p.button("save-as")
                                        .child(icon("download", 15.))
                                        .child(self.t("另存为…", "Save as…"))
                                        .on_click(cx.listener(move |v, _, w, cx| {
                                            v.export_asset(i, j, w, cx)
                                        })),
                                )
                            })
                            .child(p.line())
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(notes_title))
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
                            }),
                    ),
            )
    }
}

impl Gallery {
    pub(crate) fn modal_open(&self) -> bool {
        self.model_dialog.is_some()
            || self.import_dialog.is_some()
            || self.setup.is_some()
            || self.lightbox
    }

    pub(crate) fn open_inventory(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.inventory.is_some() || self.busy || !self.can_leave(cx) {
            return;
        }
        if self.player.is_some() {
            self.select(self.selected, None, w, cx);
        }
        self.focus.focus(w, cx);
        self.notice = None;
        self.inventory =
            Some(cx.new(|cx| inventory::InventoryView::new(self.root.clone(), self.zh, w, cx)));
        cx.notify();
    }

    pub(crate) fn dismiss(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        if self.import_dialog.is_some() {
            self.cancel_import(w, cx);
        } else {
            self.model_dialog = None;
            self.lightbox = false;
            self.setup = None;
        }
        self.focus.focus(w, cx);
        cx.notify();
    }

    fn overlay(&mut self, cx: &mut Context<Self>) -> Div {
        let p = Palette::new(cx);
        let content = if self.import_dialog.is_some() {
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
                .child(self.album(self.selected.expect("preview selection"), true, cx))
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
            return;
        }
        match key.keystroke.key.as_str() {
            "escape" => self.dismiss(w, cx),
            "left" if self.lightbox => self.step_photo(-1, cx),
            "right" if self.lightbox => self.step_photo(1, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::new(cx);
        let modal = self.modal_open();
        if modal && !self.dialog_visible && self.model_dialog.is_none() {
            self.focus.focus(window, cx);
        }
        self.dialog_visible = modal;
        let detail = self
            .selected
            .filter(|_| self.show_details && self.inventory.is_none());
        let width = f32::from(window.viewport_size().width)
            - if self.show_sidebar { SIDE } else { 0. }
            - if detail.is_some() { PANEL } else { 0. };
        let grid = Grid::new(width, self.expanded);
        self.cache.capacity = grid.columns
            * ((f32::from(window.viewport_size().height) / grid.height).ceil() as usize + 2)
            + 8;
        if self.columns != grid.columns {
            let first = self.scroll.0.borrow().base_handle.logical_scroll_top().0 * self.columns;
            self.scroll
                .scroll_to_item_strict(first / grid.columns, ScrollStrategy::Top);
            self.columns = grid.columns;
        }
        let toolbar = self.toolbar(width, cx);
        let notice = self.notice.clone();
        row()
            .relative()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::navigate))
            .capture_key_down(cx.listener(Self::modal_key))
            .when(
                self.inventory.is_none() && (!modal || self.import_dialog.is_some()),
                |el| {
                    el.on_drop(cx.listener(|v, paths: &ExternalPaths, w, cx| {
                        v.drop_files(paths.paths().to_vec(), w, cx)
                    }))
                },
            )
            .when(!modal && self.inventory.is_none(), |el| {
                el.on_action(
                    cx.listener(|v, _: &Find, w, cx| {
                        v.search.read(cx).focus_handle(cx).focus(w, cx)
                    }),
                )
                .on_action(cx.listener(|v, _: &SaveNotes, w, cx| v.save(w, cx)))
                .on_action(cx.listener(|v, _: &ToggleSidebar, _, cx| {
                    v.show_sidebar = !v.show_sidebar;
                    cx.notify();
                }))
                .on_action(cx.listener(|v, _: &ToggleDetails, w, cx| v.toggle_details(w, cx)))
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
                        .child(toolbar)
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
                        .when(!self.visible.is_empty(), |el| {
                            el.child(div().flex_1().min_h_0().child(self.grid(grid, cx)))
                        })
                        .when(self.visible.is_empty(), |el| {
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
                                    } else {
                                        self.t("没有符合条件的模型", "No matching models")
                                    }),
                            )
                        }),
                )
            })
            .when_some(detail, |el, i| el.child(self.inspector(i, cx)))
            .when(modal, |e| e.child(self.overlay(cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::{Grid, PANEL, SIDE};

    #[test]
    fn grid_keeps_caption_space_and_accounts_for_both_panels() {
        for (window, normal, large) in [(940., 2, 1), (1260., 3, 2), (1536., 4, 3)] {
            let available = window - SIDE - PANEL;
            for (expanded, expected) in [(false, normal), (true, large)] {
                let grid = Grid::new(available, expanded);
                assert_eq!(grid.columns, expected);
                let used = 40. + grid.width * expected as f32 + (expected - 1) as f32 * 14.;
                assert!(used <= available && used > available - expected as f32);
                assert!(grid.height >= 134. + 64.);
            }
        }
    }
}
