mod pictures;

use super::*;
use chrono::Local;
use std::collections::{BTreeMap, BTreeSet};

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

impl Field {
    fn suggestion(self, product: &Product) -> Option<&str> {
        match self {
            Self::Brand => Some(&product.brand),
            Self::Material => Some(&product.material),
            Self::Color => Some(&product.color),
            Self::Code => Some(&product.code),
            _ => None,
        }
    }

    fn suggestions(self, products: &[Product], term: &str) -> Vec<String> {
        let term = term.trim().to_lowercase();
        let mut options = BTreeMap::new();
        for value in products.iter().filter_map(|p| self.suggestion(p)) {
            let folded = value.to_lowercase();
            if !value.is_empty() && folded.contains(&term) {
                // Core treats product codes as case sensitive, including leading zeroes.
                let key = if self == Self::Code {
                    value.to_owned()
                } else {
                    folded
                };
                options.entry(key).or_insert(value);
            }
        }
        options.into_values().take(5).map(str::to_owned).collect()
    }
}

pub(super) struct Draft {
    mode: Mode,
    fields: Vec<(Field, Entity<InputState>)>,
    status: Status,
    images: Vec<PathBuf>,
    removed: BTreeSet<usize>,
    page: usize,
    pub(super) stale: bool,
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
            cx.subscribe_in(&input, window, move |view, input, event, w, cx| {
                let Some(draft) = &view.draft else { return };
                if draft.input(field) != Some(input) {
                    return;
                }
                if field == Field::Grams
                    && matches!(event, InputEvent::Change)
                    && let Some(date) = draft.input(Field::Date)
                {
                    let value = if input.read(cx).value().trim().is_empty() {
                        String::new()
                    } else {
                        Local::now().date_naive().to_string()
                    };
                    date.update(cx, |s, cx| s.set_value(value, w, cx));
                }
                cx.notify();
            })
            .detach();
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
            removed: BTreeSet::new(),
            page: 0,
            stale: false,
        }
    }

    fn input(&self, field: Field) -> Option<&Entity<InputState>> {
        self.fields
            .iter()
            .find(|(k, _)| *k == field)
            .map(|(_, input)| input)
    }

    fn text(&self, field: Field, cx: &App) -> String {
        self.input(field)
            .map(|input| input.read(cx).value().trim().to_owned())
            .unwrap_or_default()
    }

    fn shared_product<'a>(
        &self,
        stock: &'a Stock,
        selected: &str,
        cx: &App,
    ) -> Option<&'a Product> {
        if !matches!(self.mode, Mode::Add) {
            return stock.product(selected);
        }
        let brand = self.text(Field::Brand, cx).to_lowercase();
        let material = self.text(Field::Material, cx).to_lowercase();
        let color = self.text(Field::Color, cx).to_lowercase();
        let code = self.text(Field::Code, cx);
        stock.products.iter().find(|p| {
            p.brand.to_lowercase() == brand
                && p.material.to_lowercase() == material
                && p.color.to_lowercase() == color
                && p.code == code
        })
    }

    fn request(&self, product: Option<&Product>, cx: &App) -> CoreResult<Change> {
        let get = |field| self.text(field, cx);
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
            Mode::Product => {
                let mut data = label();
                data["remove_image_indices"] = json!(self.removed);
                Change::Edit(target()?, data, self.images.clone())
            }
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
        if !self.stock.indexed {
            self.pending = Some(Pending::Edit(mode));
            cx.notify();
            return;
        }
        let product = self.stock.product(&self.selected);
        let exists = match mode {
            Mode::Add => true,
            Mode::Spool(id) | Mode::DeleteSpool(id) => {
                product.is_some_and(|p| p.spools.iter().any(|s| s.id == id))
            }
            Mode::RemovePhoto(i) => product.is_some_and(|p| i < p.images.len()),
            _ => product.is_some(),
        };
        if !exists {
            self.notice = Some(AppError::new(
                "NOT_FOUND",
                "This selection is no longer in inventory.",
                "所选项目已不在库存中，请重新选择。",
            ));
            cx.notify();
            return;
        }
        self.notice = None;
        self.draft = Some(Draft::new(mode, product, window, cx));
        if let Some((_, input)) = self.draft.as_ref().and_then(|d| d.fields.first()) {
            input.read(cx).focus_handle(cx).focus(window, cx);
        } else {
            self.focus.focus(window, cx);
        }
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() || self.stale() {
            return;
        }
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

    fn suggestions(
        &self,
        field: Field,
        input: &Entity<InputState>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let values = field.suggestions(&self.stock.products, &input.read(cx).value());
        if values.is_empty() {
            return None;
        }
        Some(
            row()
                .id(("suggestions", field as usize))
                .gap_1()
                .overflow_x_scroll()
                .children(values.into_iter().enumerate().map(|(i, value)| {
                    let input = input.clone();
                    row()
                        .id(("suggestion", i))
                        .rounded_md()
                        .px_2()
                        .h(px(24.))
                        .bg(p.canvas)
                        .text_color(p.accent)
                        .text_size(px(12.))
                        .flex_shrink_0()
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.tint))
                        .child(div().max_w(px(156.)).truncate().child(value.clone()))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |v, _, w, cx| {
                                w.prevent_default();
                                if !v.busy() {
                                    input.update(cx, |s, cx| s.replace_all(value.clone(), w, cx));
                                    cx.notify();
                                }
                            }),
                        )
                })),
        )
    }

    pub(super) fn editor(
        &self,
        draft: &Draft,
        p: Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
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
                "修改净重后日期默认为今天，可手动调整。清空净重可移除记录。",
                "Changing the weight sets today’s date. Adjust it as needed, or clear the weight to remove the reading.",
            ),
            _ => t("新入库的料卷默认为未开封。", "New spools start sealed."),
        };
        form = form.child(p.muted().child(hint));
        if let Mode::RemovePhoto(i) = draft.mode
            && self.photo == i
            && let Some(frame) = &self.frame
        {
            form = form.child(
                img(frame.clone())
                    .w_full()
                    .h(px(160.))
                    .object_fit(ObjectFit::Contain),
            );
        }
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
                                    if !v.busy()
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
            let readonly =
                self.busy() || (*field == Field::Date && draft.text(Field::Grams, cx).is_empty());
            let suggestions = (!readonly && input.read(cx).focus_handle(cx).is_focused(window))
                .then(|| self.suggestions(*field, input, p, cx))
                .flatten();
            form = form.child(
                stack()
                    .gap_1()
                    .child(p.muted().child(label))
                    .child(Input::new(input).aria_label(label).readonly(readonly))
                    .when_some(suggestions, |el, options| el.child(options)),
            );
        }
        if matches!(draft.mode, Mode::Add | Mode::Product) {
            form = form.child(self.image_editor(draft, p, cx));
        }
        form.child(p.line()).child(
            row()
                .justify_end()
                .gap_2()
                .child(
                    p.button("stock-cancel")
                        .child(t("取消", "Cancel"))
                        .on_click(cx.listener(|v, _, w, cx| {
                            if !v.busy() {
                                v.focus.focus(w, cx);
                                v.draft = None;
                                v.thumbnails.get_mut().forget_picked(cx);
                                v.notice = None;
                                v.refresh(cx);
                                cx.notify();
                            }
                        })),
                )
                .child(
                    primary("stock-submit")
                        .when(delete, |b| b.bg(rgb(0xbe3947)))
                        .when(self.busy() || draft.stale, |b| b.opacity(0.5))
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

#[cfg(feature = "smoke")]
impl InventoryView {
    pub(crate) fn smoke_edit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        assert_eq!(self.photo, 1);
        self.start(Mode::Spool(2), w, cx);
        let draft = self.draft.as_ref().unwrap();
        assert_eq!(draft.text(Field::Date, cx), "2025-01-02");
        let grams = draft.input(Field::Grams).unwrap().clone();
        w.defer(cx, move |w, cx| {
            grams.update(cx, |s, cx| s.replace_all("390", w, cx));
        });
    }

    pub(crate) fn smoke_edited(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let draft = self.draft.as_ref().unwrap();
        assert_eq!(
            draft.text(Field::Date, cx),
            Local::now().date_naive().to_string()
        );
        draft.input(Field::Date).unwrap().update(cx, |s, cx| {
            s.set_value("2025-01-03", w, cx);
        });
        let Change::Edit(Target::Spool(2), data, _) = draft.request(None, cx).unwrap() else {
            panic!("missing spool edit")
        };
        assert_eq!(
            data["measurement"],
            json!({"grams":390,"date":"2025-01-03"})
        );
        self.draft = None;
        self.start(Mode::Product, w, cx);
        let draft = self.draft.as_mut().unwrap();
        draft.removed.extend([1, 0]);
        draft
            .images
            .push(self.root.join(crate::smoke::VASE).join("assets/Detail.png"));
        let Change::Edit(Target::Product(_), data, photos) = draft
            .request(self.stock.product(&self.selected), cx)
            .unwrap()
        else {
            panic!("missing product edit")
        };
        assert_eq!(data["remove_image_indices"], json!([0, 1]));
        assert_eq!(photos.len(), 1);
        draft.stale = true;
        self.submit(w, cx);
        assert!(!self.saving && self.draft.is_some());
        self.draft = None;
        self.focus.focus(w, cx);
        cx.notify();
        println!("PASS filament weighing date, shared photo edits and stale draft protection");
    }
}

#[cfg(test)]
mod tests {
    use super::{Field, Product};

    #[test]
    fn suggestions_filter_deduplicate_and_preserve_case_sensitive_codes() {
        let products = [
            ("Maker", "PLA", "007A"),
            ("maker", "PLA Silk", "007a"),
            ("Studio", "PETG", ""),
        ]
        .map(|(brand, material, code)| Product {
            product_id: String::new(),
            brand: brand.into(),
            material: material.into(),
            code: code.into(),
            color: "浅绿色".into(),
            images: vec![],
            spools: vec![],
        });
        assert_eq!(Field::Brand.suggestions(&products, "mAK"), ["Maker"]);
        assert_eq!(Field::Color.suggestions(&products, "绿"), ["浅绿色"]);
        assert_eq!(
            Field::Material.suggestions(&products, "pla"),
            ["PLA", "PLA Silk"]
        );
        assert_eq!(
            Field::Code.suggestions(&products, " 007 "),
            ["007A", "007a"]
        );
        assert!(Field::Price.suggestions(&products, "").is_empty());
    }
}
