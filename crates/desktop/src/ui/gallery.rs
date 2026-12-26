//! Gallery navigation and menus. All modes use the same virtualized list and selection.
use super::*;
use crate::library::{Sort, State};
use forge3d_core::Slicer;
use gpui_kit::component::{
    button::{Button, ButtonVariants},
    menu::{DropdownMenu, PopupMenuItem},
};

#[derive(Debug)]
pub(super) enum Nav {
    All,
    Favorites,
    Recent,
    Videos,
    Category(String),
}

impl Nav {
    pub(super) fn active(&self, filter: &Filter) -> bool {
        match self {
            Self::All => filter == &Filter::default(),
            Self::Favorites => filter.favorites,
            Self::Recent => filter.recent,
            Self::Videos => filter.videos,
            Self::Category(c) => filter.category.as_ref() == Some(c),
        }
    }

    pub(super) fn toggle(&self, filter: &mut Filter) {
        match self {
            Self::All => *filter = Filter::default(),
            Self::Favorites => filter.favorites = !filter.favorites,
            Self::Recent => filter.recent = !filter.recent,
            Self::Videos => filter.videos = !filter.videos,
            Self::Category(c) => filter.category = (!self.active(filter)).then(|| c.clone()),
        }
    }
}

fn menu_button(id: &'static str, image: &'static str, title: &'static str, color: Rgba) -> Button {
    Button::new(id)
        .ghost()
        .size(px(32.))
        .icon(icon(image, 18.))
        .text_color(color)
        .accessibility_label(title)
        .tooltip(title)
}

fn choices<T: Copy + PartialEq + 'static, const N: usize>(
    button: Button,
    current: Option<T>,
    options: [(T, &'static str); N],
    cx: &Context<Gallery>,
    apply: impl Fn(&mut Gallery, T, &mut Window, &mut Context<Gallery>) + Clone + 'static,
) -> AnyElement {
    let gallery = cx.weak_entity();
    button
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
            options
                .into_iter()
                .fold(menu.min_w(px(190.)), |menu, (value, name)| {
                    let gallery = gallery.clone();
                    let apply = apply.clone();
                    menu.item(
                        PopupMenuItem::new(name)
                            .checked(current == Some(value))
                            .on_click(move |_, w, cx| {
                                _ = gallery.update(cx, |v, cx| apply(v, value, w, cx));
                            }),
                    )
                })
        })
        .into_any_element()
}

impl Gallery {
    pub(crate) fn matching_models(&self, cx: &App) -> Vec<usize> {
        library::matches(
            &self.library,
            &self.filter,
            &self.search.read(cx).value(),
            self.sort,
            &self.recent,
        )
    }

    pub(super) fn category_label(&self, name: &str) -> String {
        if name.is_empty() {
            self.t("未分类", "Uncategorized").into()
        } else {
            name.into()
        }
    }

    fn state_label(&self, state: State) -> &'static str {
        match state {
            State::Any => self.t("全部状态", "Any state"),
            State::Working => self.t("含工作副本", "With working copies"),
            State::Original => self.t("仅原件", "Originals only"),
            State::Review => self.t("需检查", "Needs review"),
        }
    }

    pub(super) fn active_filters(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = Palette::new(cx);
        let mut labels = vec![];
        if self.filter.favorites {
            labels.push(self.t("收藏", "Favorites").to_owned());
        }
        if self.filter.videos {
            labels.push(self.t("含视频", "With video").to_owned());
        }
        if self.filter.recent {
            labels.push(self.t("最近打开", "Recently opened").to_owned());
        }
        if let Some(c) = &self.filter.category {
            labels.push(self.category_label(c));
        }
        if self.filter.state != State::Any {
            labels.push(self.state_label(self.filter.state).to_owned());
        }
        let label = labels.join(" · ");
        row()
            .mx_5()
            .mb_3()
            .gap_2()
            .text_size(px(12.))
            .text_color(p.accent)
            .child(icon("list-filter", 15.))
            .child(
                div()
                    .id("active-filters")
                    .flex_1()
                    .truncate()
                    .child(label.clone())
                    .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx)),
            )
            .child(p.muted().child(self.visible.len().to_string()))
            .child(
                row()
                    .id("reset-filters")
                    .gap_1()
                    .cursor_pointer()
                    .rounded_md()
                    .px_2()
                    .py_1()
                    .hover(move |s| s.bg(p.tint))
                    .child(icon("x", 13.))
                    .child(self.t("清空筛选", "Clear filters"))
                    .on_click(cx.listener(|v, _, w, cx| v.reset_filters(w, cx))),
            )
    }

    pub(super) fn state_menu(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let p = Palette::new(cx);
        let state = self.filter.state;
        let button = menu_button(
            "filter-state",
            "list-filter",
            self.t("按状态筛选", "Filter by state"),
            if state == State::Any {
                p.muted
            } else {
                p.accent
            },
        );
        choices(
            button,
            Some(state),
            [State::Any, State::Working, State::Original, State::Review]
                .map(|s| (s, self.state_label(s))),
            cx,
            |v, state, w, cx| {
                v.filter.state = state;
                v.refilter(w, cx);
            },
        )
    }

    pub(super) fn sort_menu(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let symbol = match self.sort {
            Sort::NumberAsc => "arrow-down-0-1",
            Sort::NumberDesc => "arrow-down-1-0",
            Sort::Name => "arrow-down-a-z",
            Sort::Modified => "clock-arrow-down",
        };
        let button = menu_button(
            "sort-models",
            symbol,
            self.t("排序", "Sort models"),
            Palette::new(cx).muted,
        );
        choices(
            button,
            Some(self.sort),
            [
                (Sort::NumberAsc, self.t("编号升序", "Number, ascending")),
                (Sort::NumberDesc, self.t("编号降序", "Number, descending")),
                (Sort::Name, self.t("按名称", "Name")),
                (Sort::Modified, self.t("最近修改", "Last modified")),
            ],
            cx,
            |v, sort, w, cx| {
                v.sort = sort;
                v.refilter(w, cx);
                v.save_preferences(cx);
            },
        )
    }

    pub(super) fn layout_menu(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let symbol = match self.layout {
            GalleryLayout::Grid => "grid-3x3",
            GalleryLayout::Large => "grid-2x2",
            GalleryLayout::List => "layout-list",
        };
        let button = menu_button(
            "layout",
            symbol,
            self.t("切换视图", "Layout"),
            Palette::new(cx).muted,
        );
        choices(
            button,
            Some(self.layout),
            [
                (
                    GalleryLayout::Grid,
                    self.t("标准缩略图", "Standard thumbnails"),
                ),
                (GalleryLayout::Large, self.t("大缩略图", "Large thumbnails")),
                (GalleryLayout::List, self.t("列表", "List")),
            ],
            cx,
            |v, layout, _, cx| {
                v.layout = layout;
                v.save_preferences(cx);
                cx.notify();
            },
        )
    }

    pub(super) fn preferred_menu(&self, i: usize, list: bool, cx: &Context<Self>) -> Div {
        let m = &self.library.models[i];
        let title = self.t("打开推荐工作副本", "Open preferred working copy");
        let p = Palette::new(cx);
        let button = Button::new(("open-preferred", i))
            .ghost()
            .size(px(30.))
            .icon(icon("external-link", 16.))
            .text_color(p.accent)
            .accessibility_label(title)
            .on_click(|_, _, cx| cx.stop_propagation())
            .tooltip(format!("{title} · {}", m.preferred));
        // A background rescan may reorder models while a menu is open.
        let number = m.number.clone();
        let path = m.preferred.clone();
        let root = self.root.clone();
        div()
            .when(!list, |el| el.absolute().left_2().top_2().shadow_sm())
            .rounded_md()
            .bg(p.surface)
            .child(choices(
                button,
                None,
                [Slicer::Bambu, Slicer::Orca].map(|s| (s, s.name())),
                cx,
                move |v, slicer, w, cx| {
                    if v.root == root
                        && v.library
                            .models
                            .get(i)
                            .is_some_and(|m| m.number == number && m.preferred == path)
                    {
                        v.open_preferred(i, slicer, w, cx);
                    }
                },
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::{Filter, Nav, State};

    #[test]
    fn sidebar_toggles_combine_and_reset_independently() {
        let mut filter = Filter {
            state: State::Working,
            ..Default::default()
        };
        for nav in [
            Nav::Favorites,
            Nav::Recent,
            Nav::Videos,
            Nav::Category("Tools".into()),
        ] {
            nav.toggle(&mut filter);
            assert!(nav.active(&filter));
        }
        assert!(filter.favorites && filter.recent && filter.videos);
        assert_eq!(filter.state, State::Working);
        Nav::Category(String::new()).toggle(&mut filter);
        assert_eq!(filter.category.as_deref(), Some(""));
        Nav::Category(String::new()).toggle(&mut filter);
        assert_eq!(filter.category, None);
        assert!(filter.favorites && filter.recent && filter.videos);
        Nav::All.toggle(&mut filter);
        assert!(Nav::All.active(&filter));
    }
}
