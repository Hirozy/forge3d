use super::*;

#[derive(Clone, Copy)]
pub(super) enum Mode {
    Add,
    Restock,
    Product,
    Spool(u32),
    DeleteSpool(u32),
    DeleteProduct,
    RemovePhoto(usize),
}

#[derive(Clone, Copy, PartialEq)]
enum Field {
    Brand,
    Material,
    Color,
    Code,
    Quantity,
    Price,
    Grams,
    Date,
}

pub(super) struct Draft {
    mode: Mode,
    fields: Vec<(Field, Entity<InputState>)>,
    status: Status,
    images: Vec<PathBuf>,
}

impl Draft {
    fn new(
        mode: Mode,
        product: Option<&Product>,
        window: &mut Window,
        cx: &mut Context<InventoryView>,
    ) -> Self {
        let mut fields = Vec::new();
        let mut add = |field, value: String| {
            let input = cx.new(|cx| InputState::new(window, cx).default_value(value));
            fields.push((field, input));
        };
        let mut status = Status::Unopened;
        if matches!(mode, Mode::Add | Mode::Product) {
            let product = product.filter(|_| matches!(mode, Mode::Product));
            add(
                Field::Brand,
                product.map(|p| p.brand.clone()).unwrap_or_default(),
            );
            add(
                Field::Material,
                product.map(|p| p.material.clone()).unwrap_or_default(),
            );
            add(
                Field::Color,
                product.map(|p| p.color.clone()).unwrap_or_default(),
            );
            add(
                Field::Code,
                product.map(|p| p.code.clone()).unwrap_or_default(),
            );
        }
        if matches!(mode, Mode::Add | Mode::Restock) {
            add(Field::Quantity, "1".into());
            add(Field::Price, String::new());
        }
        if let Mode::Spool(id) = mode
            && let Some(s) = product.and_then(|p| p.spools.iter().find(|s| s.id == id))
        {
            status = s.status;
            add(
                Field::Price,
                s.price.map(|n| n.to_string()).unwrap_or_default(),
            );
            add(
                Field::Grams,
                s.measurement
                    .as_ref()
                    .map(|m| m.grams.to_string())
                    .unwrap_or_default(),
            );
            add(
                Field::Date,
                s.measurement
                    .as_ref()
                    .map(|m| m.date.clone())
                    .unwrap_or_default(),
            );
        }
        Self {
            mode,
            fields,
            status,
            images: Vec::new(),
        }
    }

    fn request(&self, product: Option<&Product>, cx: &App) -> CoreResult<Change> {
        let get = |field| {
            self.fields
                .iter()
                .find(|(k, _)| *k == field)
                .map(|(_, input)| input.read(cx).value().trim().to_owned())
                .unwrap_or_default()
        };
        let label = || {
            json!({
                "brand":get(Field::Brand), "material":get(Field::Material),
                "color":get(Field::Color), "code":get(Field::Code)
            })
        };
        let current = || {
            product.ok_or_else(|| {
                AppError::new("NOT_FOUND", "Select a filament first.", "请先选择耗材。")
            })
        };
        let target = || current().map(|p| Target::Product(p.product_id.clone()));
        Ok(match self.mode {
            Mode::Add | Mode::Restock => {
                let mut data = if matches!(self.mode, Mode::Add) {
                    label()
                } else {
                    let p = current()?;
                    json!({"brand":p.brand,"material":p.material,"color":p.color,"code":p.code})
                };
                let quantity = get(Field::Quantity).parse::<u32>().map_err(|_| {
                    AppError::new(
                        "INVALID_ARGUMENT",
                        "Enter a quantity from 1 to 100.",
                        "请输入 1 至 100 的整数卷数。",
                    )
                })?;
                data["quantity"] = json!(quantity);
                data["price"] = json!(stock::price(&get(Field::Price))?);
                Change::Add(data, self.images.clone())
            }
            Mode::Product => Change::Edit(target()?, label(), self.images.clone()),
            Mode::Spool(id) => Change::Edit(
                Target::Spool(id),
                json!({
                    "price":stock::price(&get(Field::Price))?,
                    "status":self.status,
                    "measurement":stock::weighing(&get(Field::Grams), &get(Field::Date))?,
                }),
                vec![],
            ),
            Mode::DeleteSpool(id) => Change::Delete(Target::Spool(id)),
            Mode::DeleteProduct => Change::Delete(target()?),
            Mode::RemovePhoto(i) => {
                Change::Edit(target()?, json!({"remove_image_indices":[i]}), vec![])
            }
        })
    }
}

impl InventoryView {
    pub(super) fn start(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_leave(cx) || self.stock.revision.is_empty() {
            return;
        }
        if let Err(error) = stock::check_index(&self.root) {
            self.notice = Some(error);
            cx.notify();
            return;
        }
        self.notice = None;
        self.draft = Some(Draft::new(
            mode,
            self.stock.product(&self.selected),
            window,
            cx,
        ));
        cx.notify();
    }

    pub(super) fn choose_images(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        if let Err(error) = stock::check_index(&self.root) {
            self.notice = Some(error);
            cx.notify();
            return;
        }
        let dialog = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(self.t("添加示例图", "Add samples").into()),
        });
        self.saving = true;
        let product = self.selected.clone();
        cx.spawn_in(window, async move |this, cx| {
            let paths = dialog.await;
            let _ = this.update_in(cx, |v, w, cx| {
                v.saving = false;
                match paths {
                    Ok(Ok(Some(paths))) if !paths.is_empty() => {
                        if let Some(draft) = &mut v.draft {
                            draft.images.extend(paths);
                        } else if v.selected == product {
                            v.apply(
                                Change::Edit(Target::Product(product), json!({}), paths),
                                w,
                                cx,
                            );
                        }
                    }
                    Ok(Ok(_)) => {}
                    _ => {
                        v.notice = Some(AppError::new(
                            "PICKER_ERROR",
                            "Could not open the file picker.",
                            "无法打开文件选择器。",
                        ))
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = &self.draft else {
            return;
        };
        match draft.request(self.stock.product(&self.selected), cx) {
            Err(e) => {
                self.notice = Some(e);
                cx.notify();
            }
            Ok(change) => self.apply(change, window, cx),
        }
    }

    pub(super) fn editor(&self, draft: &Draft, p: Palette, cx: &mut Context<Self>) -> Div {
        let t = |zh, en| self.t(zh, en);
        let delete = matches!(
            draft.mode,
            Mode::DeleteSpool(_) | Mode::DeleteProduct | Mode::RemovePhoto(_)
        );
        let title = match draft.mode {
            Mode::Add => t("新增耗材", "Add filament").to_string(),
            Mode::Restock => t("补充料卷", "Restock").to_string(),
            Mode::Product => t("编辑耗材", "Edit filament").to_string(),
            Mode::Spool(id) => format!("{}  #{id}", t("编辑料卷", "Edit spool")),
            Mode::DeleteSpool(id) => format!("{}  #{id}?", t("删除料卷", "Delete spool")),
            Mode::DeleteProduct => t("删除整款耗材？", "Delete this filament?").to_string(),
            Mode::RemovePhoto(i) => format!("{}  {}?", t("移除示例图", "Remove sample"), i + 1),
        };
        let mut form = stack().gap_3().flex_shrink_0().child(
            div()
                .text_size(px(18.))
                .font_weight(FontWeight::BOLD)
                .child(title),
        );
        if !matches!(draft.mode, Mode::Add)
            && let Some(product) = self.stock.product(&self.selected)
        {
            form = form.child(p.muted().child(format!(
                "{} · {} · {}  {}",
                product.brand, product.material, product.color, product.code
            )));
        }
        let hint = match draft.mode {
            Mode::DeleteProduct => t(
                "全部料卷将从库存中移除。",
                "All its spools will be removed from inventory.",
            ),
            Mode::DeleteSpool(_) => t(
                "最后一卷删除后，此款耗材也会从库存中移除。",
                "Removing the last spool hides this filament from inventory.",
            ),
            Mode::Product => t(
                "规格和图片由此款所有料卷共享。",
                "These details and images are shared by all spools.",
            ),
            Mode::RemovePhoto(_) => t(
                "将从所有同款料卷的图库中移除。",
                "This will be removed from the shared gallery.",
            ),
            Mode::Spool(_) => t(
                "请填写实际称重值。清空净重和日期可移除称重记录。",
                "Use the actual net weight. Clear both weight and date to remove the reading.",
            ),
            _ => t("新入库的料卷默认为未开封。", "New spools start sealed."),
        };
        form = form.child(p.muted().child(hint));
        if matches!(draft.mode, Mode::Spool(_)) {
            form = form.child(
                row().gap_1().children(
                    [Status::Unopened, Status::InUse, Status::Empty]
                        .into_iter()
                        .enumerate()
                        .map(|(i, status)| {
                            let active = draft.status == status;
                            row()
                                .id(("stock-status", i))
                                .flex_1()
                                .justify_center()
                                .h(px(32.))
                                .rounded_md()
                                .cursor_pointer()
                                .bg(if active { p.tint } else { p.canvas })
                                .text_color(if active { p.accent } else { p.muted })
                                .text_size(px(13.))
                                .child(self.status(status))
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    if !v.saving
                                        && let Some(d) = &mut v.draft
                                    {
                                        d.status = status;
                                        cx.notify();
                                    }
                                }))
                        }),
                ),
            );
        }
        for (field, input) in &draft.fields {
            let label = match field {
                Field::Brand => t("品牌", "Brand"),
                Field::Material => t("材质", "Material"),
                Field::Color => t("颜色", "Color"),
                Field::Code => t("耗材编码（选填）", "Product code (optional)"),
                Field::Price => t("每卷单价（选填）", "Price per spool (optional)"),
                Field::Quantity => t("入库卷数", "Spool quantity"),
                Field::Grams => t("实测净重（克）", "Net weight (grams)"),
                Field::Date => t("称重日期  YYYY-MM-DD", "Weighed on  YYYY-MM-DD"),
            };
            form = form.child(
                stack()
                    .gap_1()
                    .child(p.muted().child(label))
                    .child(Input::new(input).aria_label(label).readonly(self.saving)),
            );
        }
        if matches!(draft.mode, Mode::Add | Mode::Product) {
            form = form.child(
                row()
                    .gap_2()
                    .child(
                        p.button("stock-pick")
                            .child(icon("image-plus", 15.))
                            .child(t("添加示例图", "Add samples"))
                            .on_click(cx.listener(|v, _, w, cx| v.choose_images(w, cx))),
                    )
                    .when(!draft.images.is_empty(), |el| {
                        el.child(p.muted().child(format!("+{}", draft.images.len())))
                            .child(
                                p.tool(
                                    "stock-clear",
                                    "x",
                                    t("清空已选图片", "Clear selection"),
                                    false,
                                )
                                .on_click(cx.listener(
                                    |v, _, _, cx| {
                                        if !v.saving
                                            && let Some(d) = &mut v.draft
                                        {
                                            d.images.clear();
                                            cx.notify();
                                        }
                                    },
                                )),
                            )
                    }),
            );
        }
        form.child(p.line()).child(
            row()
                .justify_end()
                .gap_2()
                .child(
                    p.button("stock-cancel")
                        .child(t("取消", "Cancel"))
                        .on_click(cx.listener(|v, _, _, cx| {
                            if !v.saving {
                                v.draft = None;
                                v.notice = None;
                                v.refresh(cx);
                                cx.notify();
                            }
                        })),
                )
                .child(
                    primary("stock-submit")
                        .when(delete, |b| b.bg(rgb(0xbe3947)))
                        .when(self.saving, |b| b.opacity(0.5))
                        .child(if delete {
                            t("确认移除", "Confirm removal")
                        } else {
                            t("保存", "Save")
                        })
                        .on_click(cx.listener(|v, _, w, cx| v.submit(w, cx))),
                ),
        )
    }
}
