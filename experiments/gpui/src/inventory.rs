//! The inventory lives in the same workspace as the selected model library.
mod editor;
mod stock;
mod view;

use crate::{
    preview::render_image,
    ui::{Palette, icon, primary, row, stack},
};
use editor::{Draft, Mode};
use forge3d_core::{
    AppError, Result as CoreResult,
    filaments::{self, Status, Target},
};
use gpui_kit::{
    component::input::{Input, InputEvent, InputState},
    prelude::*,
    *,
};
use serde_json::json;
use std::{path::PathBuf, sync::Arc, time::Duration};
use stock::{Change, Product, Spool, Stock};

pub struct InventoryView {
    root: PathBuf,
    zh: bool,
    stock: Stock,
    selected: String,
    search: Entity<InputState>,
    material: String,
    sold_out: bool,
    draft: Option<Draft>,
    notice: Option<AppError>,
    saving: bool,
    loading: bool,
    photo: usize,
    photo_serial: usize,
    frame: Option<Arc<RenderImage>>,
    photo_error: bool,
}

impl InventoryView {
    pub fn new(root: PathBuf, zh: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe(&search, |v, _, event, cx| {
            if matches!(event, InputEvent::Change) && v.draft.is_none() && !v.saving {
                v.reselect(cx);
            }
        })
        .detach();
        cx.on_release(|v, cx| {
            if let Some(frame) = v.frame.take() {
                cx.drop_image(frame, None);
            }
        })
        .detach();
        let mut view = Self {
            root,
            zh,
            search,
            stock: Stock::default(),
            selected: String::new(),
            material: String::new(),
            sold_out: false,
            draft: None,
            notice: None,
            saving: false,
            loading: false,
            photo: 0,
            photo_serial: 0,
            frame: None,
            photo_error: false,
        };
        view.refresh(cx);
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(4)).await;
                if this
                    .update_in(cx, |view, window, cx| {
                        if window.is_window_active()
                            && view.notice.is_none()
                            && view.draft.is_none()
                        {
                            view.refresh(cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        view
    }

    pub fn set_language(&mut self, zh: bool, cx: &mut Context<Self>) {
        self.zh = zh;
        cx.notify();
    }

    fn t(&self, zh: &'static str, en: &'static str) -> &'static str {
        if self.zh { zh } else { en }
    }

    fn status(&self, status: Status) -> &'static str {
        match status {
            Status::Unopened => self.t("未开封", "Sealed"),
            Status::InUse => self.t("使用中", "In use"),
            Status::Empty => self.t("已用完", "Empty"),
        }
    }

    pub fn can_leave(&mut self, cx: &mut Context<Self>) -> bool {
        if self.saving {
            return false;
        }
        if self.draft.is_some() {
            self.notice = Some(AppError::new(
                "UNSAVED",
                "Save or cancel the current form first.",
                "请先保存或取消当前的耗材编辑。",
            ));
            cx.notify();
            return false;
        }
        true
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.loading || !self.can_leave(cx) {
            return;
        }
        self.loading = true;
        self.notice = None;
        let root = self.root.clone();
        let revision = self.stock.revision.clone();
        let job = cx.background_spawn(async move { Stock::load(&root) });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |v, cx| {
                v.loading = false;
                // Never replace a form's source data or revision with a poll.
                if v.draft.is_some() || v.saving || v.stock.revision != revision {
                    return;
                }
                match result {
                    Ok(stock) if stock.revision != v.stock.revision => v.replace_stock(stock, cx),
                    Ok(_) => {
                        if v.photo_error {
                            v.show_photo(v.photo, cx);
                        }
                    }
                    Err(e) => v.notice = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn query(&self, cx: &App) -> String {
        self.search.read(cx).value().trim().to_lowercase()
    }

    fn replace_stock(&mut self, stock: Stock, cx: &mut Context<Self>) {
        self.stock = stock;
        if !self
            .stock
            .products
            .iter()
            .any(|p| p.material.to_lowercase() == self.material)
        {
            self.material.clear();
        }
        self.reselect(cx);
    }

    fn reselect(&mut self, cx: &mut Context<Self>) {
        let term = self.query(cx);
        let mut choices = self
            .stock
            .products
            .iter()
            .filter(|p| p.matches(&term, &self.material, self.sold_out));
        let first = choices
            .next()
            .map(|p| p.product_id.clone())
            .unwrap_or_default();
        if first != self.selected && !choices.any(|p| p.product_id == self.selected) {
            self.selected = first;
            self.photo = 0;
        }
        self.show_photo(self.photo, cx);
        cx.notify();
    }

    fn show_photo(&mut self, index: usize, cx: &mut Context<Self>) {
        self.photo_serial += 1;
        self.photo_error = false;
        if let Some(old) = self.frame.take() {
            cx.drop_image(old, None);
        }
        let count = self
            .stock
            .product(&self.selected)
            .map_or(0, |p| p.images.len());
        self.photo = index.min(count.saturating_sub(1));
        if count == 0 {
            return;
        }
        let (root, id, index, serial) = (
            self.root.clone(),
            self.selected.clone(),
            self.photo,
            self.photo_serial,
        );
        let job = cx.background_spawn(async move {
            let (bytes, _) = filaments::image(&root, Target::Product(id), index).ok()?;
            let pixels = image::load_from_memory(&bytes)
                .ok()?
                .thumbnail(850, 850)
                .into_rgba8();
            Some(render_image(pixels))
        });
        cx.spawn(async move |this, cx| {
            let frame = job.await;
            let _ = this.update(cx, |v, cx| {
                if serial == v.photo_serial {
                    v.photo_error = frame.is_none();
                    v.frame = frame;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn apply(&mut self, change: Change, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let add = matches!(&change, Change::Add(..));
        let new_photos = matches!(&change,Change::Edit(_,_,photos) if !photos.is_empty());
        let root = self.root.clone();
        let revision = self.stock.revision.clone();
        self.saving = true;
        self.notice = None;
        let job = cx.background_spawn(async move { change.apply(&root, &revision) });
        cx.spawn_in(window, async move |this, cx| {
            let result = job.await;
            let _ = this.update_in(cx, |v, w, cx| {
                v.saving = false;
                match result {
                    Ok(stock) => {
                        v.draft = None;
                        let spool_id = if add {
                            v.material.clear();
                            v.sold_out = false;
                            v.search.update(cx, |s, cx| s.set_value("", w, cx));
                            stock.last_spool()
                        } else {
                            // Legacy inventory acquires UUIDs on its first edit.
                            v.stock
                                .product(&v.selected)
                                .and_then(|p| {
                                    p.spools.iter().find(|s| {
                                        stock
                                            .products
                                            .iter()
                                            .any(|p| p.spools.iter().any(|n| n.id == s.id))
                                    })
                                })
                                .map(|s| s.id)
                        };
                        if let Some(spool_id) = spool_id
                            && let Some(product) = stock
                                .products
                                .iter()
                                .find(|p| p.spools.iter().any(|s| s.id == spool_id))
                        {
                            v.selected = product.product_id.clone();
                            if add {
                                v.photo = 0;
                            }
                            if new_photos {
                                v.photo = product.images.len().saturating_sub(1);
                            }
                        }
                        v.replace_stock(stock, cx);
                    }
                    Err(e) => v.notice = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

#[cfg(feature = "smoke")]
pub(crate) fn seed_smoke(root: &std::path::Path) {
    assert!(
        root.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("forge3d-gpui-")
    );
    let mut stock = Stock::load(root).unwrap();
    assert!(stock.products.is_empty());
    for (material, color, code, quantity, price) in [
        ("PLA Matte", "#65B7A3", "001", 3, 19.90),
        ("PETG", "Silver", "017", 2, 16.50),
        ("PLA Matte", "Pink", "006", 1, 19.90),
        ("TPU", "Black", "028", 1, 28.00),
        ("PLA", "Orange", "013", 2, 15.50),
    ] {
        let paths = if code == "001" {
            [
                "001.Spiral Vase/assets/Detail.png",
                "006.Ripple Bowl/assets/Detail.png",
            ]
            .map(|s| root.join(s))
            .to_vec()
        } else {
            Vec::new()
        };
        stock = Change::Add(
            json!({
                "brand":"Studio","color":color,"material":material,"code":code,
                "quantity":quantity,"price":price
            }),
            paths,
        )
        .apply(root, &stock.revision)
        .unwrap();
    }
    for (id, data) in [
        (1, json!({"status":"empty"})),
        (
            2,
            json!({"status":"in_use","measurement":{"grams":420,"date":"2025-01-02"}}),
        ),
        (4, json!({"status":"in_use"})),
        (6, json!({"status":"empty"})),
    ] {
        stock = Change::Edit(Target::Spool(id), data, vec![])
            .apply(root, &stock.revision)
            .unwrap();
    }
}

#[cfg(feature = "smoke")]
impl InventoryView {
    pub(crate) fn smoke_ready(&self) -> bool {
        assert!(self.notice.is_none(), "{:?}", self.notice);
        assert!(!self.photo_error, "sample failed to decode");
        !self.loading && !self.stock.products.is_empty() && self.frame.is_some()
    }

    pub(crate) fn smoke_detail(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let first = &self.stock.products[0];
        assert_eq!(first.counts(), [1, 1, 1]);
        assert_eq!(first.spools.last().unwrap().status, Status::Empty);
        assert_eq!(first.images.len(), 2);
        self.selected = first.product_id.clone();
        self.show_photo(1, cx);
        cx.notify();
    }
}
