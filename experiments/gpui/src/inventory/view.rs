use super::*;
use std::collections::BTreeMap;

fn swatch(label: &str) -> Option<Rgba> {
    let name = label.trim().trim_end_matches('色').to_lowercase();
    let hex = match name.as_str() {
        "black" | "黑" | "墨黑" => 0x17191d,
        "white" | "白" => 0xfdfdfd,
        "gray" | "grey" | "灰" => 0x91959a,
        "silver" | "银" => 0xc0c0c0,
        "gold" | "金" => 0xd5ae60,
        "blue" | "蓝" => 0x395eda,
        "red" | "红" => 0xd4353e,
        "purple" | "紫" => 0x7652ab,
        "orange" | "橙" => 0xf49032,
        "pink" | "粉" => 0xf8b7cc,
        "green" | "绿" => 0x399763,
        "brown" | "棕" => 0x88512f,
        "yellow" | "黄" => 0xf5d641,
        _ => u32::from_str_radix(name.strip_prefix('#').filter(|s| s.len() == 6)?, 16).ok()?,
    };
    Some(rgb(hex))
}

impl InventoryView {
    fn filters(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut materials = BTreeMap::new();
        for item in &self.stock.products {
            materials
                .entry(item.material.to_lowercase())
                .or_insert_with(|| item.material.clone());
        }
        let options =
            std::iter::once((String::new(), self.t("全部", "All").to_string())).chain(materials);
        row()
            .flex_wrap()
            .gap_1()
            .children(options.enumerate().map(|(i, (key, name))| {
                let active = key == self.material;
                row()
                    .id(("material", i))
                    .h(px(28.))
                    .px_2()
                    .rounded_md()
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(if active { p.accent } else { p.muted })
                    .when(active, |el| el.bg(p.tint))
                    .hover(move |s| s.text_color(p.accent))
                    .child(name)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if v.can_leave(cx) {
                            v.material = key.clone();
                            v.reselect(cx);
                        }
                    }))
            }))
            .child(
                row()
                    .id("sold-out")
                    .h(px(28.))
                    .px_2()
                    .rounded_md()
                    .cursor_pointer()
                    .gap_1()
                    .text_size(px(12.))
                    .text_color(p.muted)
                    .hover(move |s| s.text_color(p.accent))
                    .when(self.sold_out, |el| el.bg(p.tint).text_color(p.accent))
                    .child(icon("circle-minus", 13.))
                    .child(self.t("仅缺货", "Out of stock"))
                    .on_click(cx.listener(|v, _, _, cx| {
                        if v.can_leave(cx) {
                            v.sold_out = !v.sold_out;
                            v.reselect(cx);
                        }
                    })),
            )
    }

    fn product_row(&self, item: &Product, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = item.product_id.clone();
        let active = id == self.selected;
        let counts = item.counts();
        let mut label = item.brand.clone();
        if !item.code.is_empty() {
            label.push_str("  ·  ");
            label.push_str(&item.code);
        }
        let swatch = swatch(&item.color);
        row()
            .id(SharedString::from(format!("product-{id}")))
            .gap_2()
            .h(px(72.))
            .flex_shrink_0()
            .px_3()
            .rounded_lg()
            .border_1()
            .cursor_pointer()
            .bg(p.surface)
            .border_color(if active { p.accent } else { p.border })
            .hover(move |s| s.border_color(p.accent))
            .child(
                row()
                    .size(px(32.))
                    .flex_shrink_0()
                    .justify_center()
                    .rounded_full()
                    .border_1()
                    .border_color(p.border)
                    .text_color(p.muted)
                    .bg(swatch.unwrap_or(p.canvas))
                    .when(swatch.is_none(), |el| el.child(icon("spool", 18.))),
            )
            .child(
                stack()
                    .gap_1()
                    .flex_1()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("{}  ·  {}", item.material, item.color)),
                    )
                    .child(p.muted().truncate().child(label)),
            )
            .children(counts.into_iter().map(|n| {
                div()
                    .w(px(42.))
                    .text_center()
                    .text_size(px(13.))
                    .text_color(if n == 0 { p.muted } else { p.ink })
                    .child(n.to_string())
            }))
            .on_click(cx.listener(move |v, _, _, cx| {
                if v.can_leave(cx) {
                    v.selected = id.clone();
                    v.show_photo(0, cx);
                    v.notice = None;
                    cx.notify();
                }
            }))
    }

    fn spool_row(&self, spool: &Spool, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = spool.id;
        let mut details = vec![];
        if let Some(price) = spool.price {
            details.push(format!("{price:.2}"));
        }
        if let Some(m) = &spool.measurement {
            details.push(format!("{} g  ·  {}", m.grams, m.date));
        }
        let next = match spool.status {
            Status::Unopened => Some((Status::InUse, self.t("启用", "Open"))),
            Status::InUse => Some((Status::Empty, self.t("用完", "Empty"))),
            Status::Empty => None,
        };
        row()
            .id(("spool", id as usize))
            .w_full()
            .gap_1()
            .py_2()
            .border_b_1()
            .border_color(p.border)
            .when(next.is_none(), |el| el.opacity(0.53))
            .child(
                stack()
                    .flex_1()
                    .gap_1()
                    .child(
                        row()
                            .gap_2()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(format!("#{id}")),
                            )
                            .child(p.muted().child(self.status(spool.status))),
                    )
                    .when(!details.is_empty(), |el| {
                        el.child(p.muted().child(details.join("  ·  ")))
                    }),
            )
            .when_some(next, |el, (status, action)| {
                el.child(
                    p.button("advance")
                        .text_size(px(12.))
                        .px_2()
                        .child(action)
                        .on_click(cx.listener(move |v, _, w, cx| {
                            if v.can_leave(cx) {
                                v.apply(
                                    Change::Edit(
                                        Target::Spool(id),
                                        json!({"status":status}),
                                        vec![],
                                    ),
                                    w,
                                    cx,
                                );
                            }
                        })),
                )
            })
            .child(
                p.tool("edit", "pencil", self.t("编辑料卷", "Edit spool"), false)
                    .on_click(cx.listener(move |v, _, w, cx| v.start(Mode::Spool(id), w, cx))),
            )
            .child(
                p.tool("delete", "trash", self.t("删除料卷", "Delete spool"), false)
                    .on_click(
                        cx.listener(move |v, _, w, cx| v.start(Mode::DeleteSpool(id), w, cx)),
                    ),
            )
    }

    fn album(&self, count: usize, p: Palette, cx: &mut Context<Self>) -> Div {
        let hint = if count == 0 {
            self.t("暂无示例图", "No samples yet")
        } else if self.photo_error {
            self.t("无法显示这张图片", "This image is unavailable")
        } else {
            self.t("正在读取…", "Loading…")
        };
        let index = self.photo;
        stack()
            .gap_2()
            .child(
                row()
                    .justify_center()
                    .bg(p.canvas)
                    .h(px(if count == 0 { 96. } else { 200. }))
                    .rounded_lg()
                    .overflow_hidden()
                    .when_some(self.frame.clone(), |el, img_data| {
                        el.child(img(img_data).size_full().object_fit(ObjectFit::Contain))
                    })
                    .when(self.frame.is_none(), |el| {
                        el.child(
                            row()
                                .gap_2()
                                .text_color(p.muted)
                                .child(icon("image", 19.))
                                .child(p.muted().child(hint)),
                        )
                    }),
            )
            .child(
                row()
                    .gap_1()
                    .child(
                        p.button("add-sample")
                            .px_2()
                            .child(icon("image-plus", 15.))
                            .child(self.t("添加图片", "Add photos"))
                            .on_click(cx.listener(|v, _, w, cx| v.choose_images(w, cx))),
                    )
                    .child(div().flex_1())
                    .when(count > 1, |el| {
                        el.child(
                            p.tool(
                                "previous",
                                "chevron-left",
                                self.t("上一张", "Previous"),
                                false,
                            )
                            .on_click(cx.listener(
                                move |v, _, _, cx| v.show_photo((index + count - 1) % count, cx),
                            )),
                        )
                        .child(p.muted().child(format!("{} / {count}", index + 1)))
                        .child(
                            p.tool("next", "chevron-right", self.t("下一张", "Next"), false)
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    v.show_photo((index + 1) % count, cx)
                                })),
                        )
                    })
                    .when(count > 0, |el| {
                        el.child(
                            p.tool(
                                "remove-sample",
                                "trash",
                                self.t("移除此图", "Remove sample"),
                                false,
                            )
                            .on_click(cx.listener(
                                move |v, _, w, cx| v.start(Mode::RemovePhoto(index), w, cx),
                            )),
                        )
                    }),
            )
    }

    fn details(&self, item: &Product, p: Palette, cx: &mut Context<Self>) -> Div {
        stack()
            .gap_3()
            .flex_shrink_0()
            .child(
                row()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(18.))
                            .font_weight(FontWeight::BOLD)
                            .child(format!("{} · {}", item.material, item.color)),
                    )
                    .child(
                        p.tool(
                            "edit-product",
                            "pencil",
                            self.t("编辑耗材", "Edit filament"),
                            false,
                        )
                        .on_click(cx.listener(|v, _, w, cx| v.start(Mode::Product, w, cx))),
                    ),
            )
            .child(p.muted().child(format!(
                "{}  ·  {}  {}",
                item.brand,
                self.t("耗材编码", "Product code"),
                if item.code.is_empty() {
                    "—"
                } else {
                    &item.code
                }
            )))
            .child(self.album(item.images.len(), p, cx))
            .child(p.line())
            .child(
                row()
                    .justify_between()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(format!(
                        "{}  {}",
                        self.t("料卷", "Spools"),
                        item.spools.len()
                    )))
                    .child(
                        p.button("restock")
                            .child(icon("plus", 15.))
                            .child(self.t("补货", "Restock"))
                            .on_click(cx.listener(|v, _, w, cx| v.start(Mode::Restock, w, cx))),
                    ),
            )
            .child(stack().children(item.spools.iter().map(|s| self.spool_row(s, p, cx))))
            .child(
                row()
                    .id("delete-product")
                    .justify_center()
                    .gap_2()
                    .py_2()
                    .cursor_pointer()
                    .text_color(rgb(0xd84b58))
                    .text_size(px(13.))
                    .child(icon("trash", 14.))
                    .child(self.t("删除整款耗材", "Delete filament"))
                    .on_click(cx.listener(|v, _, w, cx| v.start(Mode::DeleteProduct, w, cx))),
            )
    }
}

impl Render for InventoryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::new(cx);
        let term = self.query(cx);
        let mut available = 0;
        let mut cost = None;
        for spool in self.stock.products.iter().flat_map(|p| &p.spools) {
            available += usize::from(spool.status != Status::Empty);
            if let Some(price) = spool.price {
                *cost.get_or_insert(0.) += price;
            }
        }
        let mut stats = format!(
            "{} {}  ·  {} {}",
            self.stock.products.len(),
            self.t("款", "products"),
            available,
            self.t("卷在库", "in stock")
        );
        if let Some(sum) = cost
            && f32::from(window.viewport_size().width) > 1050.
        {
            stats.push_str(&format!(
                "  ·  {} {sum:.2}",
                self.t("购入合计", "Purchases")
            ));
        }
        let detail = if let Some(draft) = &self.draft {
            self.editor(draft, p, cx)
        } else if let Some(item) = self.stock.product(&self.selected) {
            self.details(item, p, cx)
        } else {
            stack()
                .flex_1()
                .gap_3()
                .justify_center()
                .items_center()
                .text_color(p.muted)
                .child(icon("spool", 36.))
                .child(self.t("选择耗材查看详情", "Select a filament"))
        };
        let mut list = stack()
            .id("stock-list")
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .gap_2()
            .pb_4();
        for product in self
            .stock
            .products
            .iter()
            .filter(|p| p.matches(&term, &self.material, self.sold_out))
        {
            list = list.child(self.product_row(product, p, cx));
        }
        if self.selected.is_empty() {
            let label = if self.loading && self.stock.revision.is_empty() {
                self.t("正在读取库存…", "Loading inventory…")
            } else if self.stock.products.is_empty() {
                self.t("暂无耗材", "No filaments yet")
            } else {
                self.t("没有符合条件的耗材", "No matching filaments")
            };
            list = list.child(
                stack()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .child(p.muted().child(label)),
            );
        }
        stack()
            .size_full()
            .bg(p.canvas)
            .text_color(p.ink)
            .text_size(px(14.))
            .child(
                row()
                    .h(px(72.))
                    .flex_shrink_0()
                    .px_5()
                    .gap_3()
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_weight(FontWeight::BOLD)
                            .child(self.t("耗材库", "Filaments")),
                    )
                    .child(p.muted().flex_1().truncate().child(stats))
                    .child(
                        p.tool(
                            "stock-reload",
                            "refresh-cw",
                            self.t("刷新", "Refresh"),
                            false,
                        )
                        .on_click(cx.listener(|v, _, _, cx| v.refresh(cx))),
                    )
                    .child(
                        primary("stock-add")
                            .child(icon("plus", 16.))
                            .child(self.t("新增耗材", "Add filament"))
                            .on_click(cx.listener(|v, _, w, cx| v.start(Mode::Add, w, cx))),
                    ),
            )
            .when_some(self.notice.clone(), |el, error| {
                el.child(
                    row()
                        .mx_5()
                        .mb_3()
                        .px_3()
                        .py_2()
                        .bg(p.warning)
                        .rounded_md()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(13.))
                                .child(error.localized(self.zh).message),
                        )
                        .child(
                            p.tool("close-notice", "x", self.t("关闭", "Dismiss"), false)
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.notice = None;
                                    cx.notify();
                                })),
                        ),
                )
            })
            .child(
                row()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(
                        stack()
                            .h_full()
                            .flex_1()
                            .px_4()
                            .gap_3()
                            .child(
                                Input::new(&self.search)
                                    .cleanable(true)
                                    .readonly(self.draft.is_some() || self.saving)
                                    .prefix(
                                        row()
                                            .gap_1()
                                            .text_color(p.muted)
                                            .child(icon("search", 15.))
                                            .child(p.muted().child(self.t("搜索", "Search"))),
                                    ),
                            )
                            .child(self.filters(p, cx))
                            .child(
                                row()
                                    .px_3()
                                    .gap_2()
                                    .child(p.muted().flex_1().child(self.t("耗材", "Filament")))
                                    .children(
                                        [Status::Unopened, Status::InUse, Status::Empty].map(|s| {
                                            p.muted().w(px(42.)).text_center().child(self.status(s))
                                        }),
                                    ),
                            )
                            .child(list),
                    )
                    .child(
                        stack()
                            .w(px(352.))
                            .flex_shrink_0()
                            .h_full()
                            .bg(p.surface)
                            .border_l_1()
                            .border_color(p.border)
                            .child(
                                stack()
                                    .id(if self.draft.is_some() {
                                        "stock-editor"
                                    } else {
                                        "stock-detail"
                                    })
                                    .size_full()
                                    .overflow_y_scroll()
                                    .p_5()
                                    .child(detail),
                            ),
                    ),
            )
    }
}
