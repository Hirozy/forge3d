//! Keep product and spool identities distinct. The serialized inventory is
//! the public core contract, the YAML representation stays private to core.
use forge3d_core::{
    AppError, Result,
    filaments::{self, Status, Target, sample},
    index,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Deserialize, Default)]
pub(super) struct Stock {
    #[serde(skip)]
    pub indexed: bool,
    pub revision: String,
    pub products: Vec<Product>,
}

#[derive(Deserialize)]
pub(super) struct Product {
    pub product_id: String,
    pub brand: String,
    pub material: String,
    pub color: String,
    #[serde(default)]
    pub code: String,
    pub images: Vec<String>,
    pub spools: Vec<Spool>,
}

#[derive(Deserialize)]
pub(super) struct Spool {
    pub id: u32,
    pub status: Status,
    pub price: Option<f64>,
    pub measurement: Option<Measurement>,
}

#[derive(Deserialize)]
pub(super) struct Measurement {
    pub grams: u32,
    pub date: String,
}

impl Product {
    pub fn counts(&self) -> [usize; 3] {
        let mut counts = [0; 3];
        for s in &self.spools {
            counts[match s.status {
                Status::Unopened => 0,
                Status::InUse => 1,
                Status::Empty => 2,
            }] += 1;
        }
        counts
    }

    pub fn matches(&self, term: &str, material: &str, sold_out: bool) -> bool {
        (material.is_empty() || self.material.to_lowercase() == material)
            && (!sold_out || self.spools.iter().all(|s| s.status == Status::Empty))
            && (term.is_empty()
                || format!(
                    "{} {} {} {}",
                    self.brand, self.material, self.color, self.code
                )
                .to_lowercase()
                .contains(term))
    }
}

impl Stock {
    fn unpack(value: filaments::Inventory) -> Result<Self> {
        let mut stock: Self = serde_json::from_value(serde_json::to_value(value)?)?;
        for product in &mut stock.products {
            product.spools.sort_by_key(|s| s.status == Status::Empty);
        }
        Ok(stock)
    }

    pub fn load(root: &Path) -> Result<Self> {
        let mut stock = Self::unpack(filaments::list(root)?)?;
        stock.indexed = index::indexed(root);
        Ok(stock)
    }

    pub fn product(&self, id: &str) -> Option<&Product> {
        self.products.iter().find(|p| p.product_id == id)
    }

    pub fn last_spool(&self) -> Option<u32> {
        self.products
            .iter()
            .flat_map(|p| &p.spools)
            .map(|s| s.id)
            .max()
    }
}

pub(super) enum Change {
    Add(Value, Vec<PathBuf>),
    Edit(Target, Value, Vec<PathBuf>),
    Delete(Target),
}

pub(super) fn check_index(root: &Path) -> Result<()> {
    if !index::indexed(root) {
        return Err(AppError::new(
            "INDEX_REQUIRED",
            "Build the index in the model library before editing.",
            "请先在模型库中建立索引，再编辑耗材。",
        ));
    }
    Ok(())
}

impl Change {
    pub fn apply(self, root: &Path, revision: &str) -> Result<Stock> {
        check_index(root)?;
        let images = |paths| {
            sample::batch(paths, false, |path: PathBuf| {
                sample::from_local(root, &path)
            })
        };
        let value = match self {
            Change::Add(mut data, paths) => {
                data["revision"] = json!(revision);
                filaments::add(root, serde_json::from_value(data)?, images(paths)?)?
            }
            Change::Edit(target, mut data, paths) => {
                data["revision"] = json!(revision);
                filaments::update(root, target, serde_json::from_value(data)?, images(paths)?)?
            }
            Change::Delete(target) => filaments::delete(root, target, revision)?,
        };
        let mut stock = Stock::unpack(value)?;
        stock.indexed = true;
        Ok(stock)
    }
}

pub(super) fn price(text: &str) -> Result<Option<f64>> {
    if text.is_empty() {
        return Ok(None);
    }
    text.parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n >= 0.)
        .map(Some)
        .ok_or_else(|| {
            AppError::new(
                "INVALID_ARGUMENT",
                "Enter a nonnegative price.",
                "请输入非负单价。",
            )
        })
}

pub(super) fn weighing(grams: &str, date: &str) -> Result<Value> {
    if grams.is_empty() && date.is_empty() {
        return Ok(Value::Null);
    }
    let weight = grams
        .parse::<u32>()
        .ok()
        .filter(|_| !date.is_empty())
        .ok_or_else(|| {
            AppError::new(
                "INVALID_ARGUMENT",
                "Enter both net grams and a weighing date, or clear both.",
                "请同时填写净重（整数克）和称重日期，或同时清空。",
            )
        })?;
    Ok(json!({"grams":weight,"date":date}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use forge3d_core::scan;
    use image::{Rgb, RgbImage};

    fn add() -> Change {
        Change::Add(
            json!({"brand":"Maker","material":"PLA","color":"银色","code":"001","quantity":2}),
            vec![],
        )
    }

    #[test]
    fn weighing_can_be_cleared_without_erasing_the_spool_or_price() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let first = Stock::load(root).unwrap();
        assert!(!first.indexed);
        scan::scan(root, true).unwrap();
        let indexed = Stock::load(root).unwrap();
        assert!(indexed.indexed);
        assert_eq!(first.revision, indexed.revision);
        let added = add().apply(root, &first.revision).unwrap();
        let updated = Change::Edit(
            Target::Spool(2),
            json!({"price":8.5, "measurement":weighing("405","2024-02-29").unwrap()}),
            vec![],
        )
        .apply(root, &added.revision)
        .unwrap();
        let cleared = Change::Edit(
            Target::Spool(2),
            json!({"measurement":weighing("","").unwrap()}),
            vec![],
        )
        .apply(root, &updated.revision)
        .unwrap();
        let spool = &cleared.products[0].spools[1];
        assert_eq!(spool.id, 2);
        assert!(spool.measurement.is_none());
        assert_eq!(spool.price, Some(8.5));
    }

    #[test]
    fn remove_and_append_samples_is_one_revision_checked_edit() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        scan::scan(root, true).unwrap();
        let stock = Stock::load(root).unwrap();
        let added = add().apply(root, &stock.revision).unwrap();
        let paths = [12, 25, 57, 91].map(|v| {
            let path = root.join(format!("sample-{v}.png"));
            RgbImage::from_pixel(4, 3, Rgb([v, 0, 0]))
                .save(&path)
                .unwrap();
            path
        });
        let edit = |data, paths| {
            Change::Edit(
                Target::Product(added.products[0].product_id.clone()),
                data,
                paths,
            )
        };
        let initial = edit(json!({}), paths[..3].to_vec())
            .apply(root, &added.revision)
            .unwrap();
        let request = json!({"remove_image_indices": [0,2], "color":"Orange"});
        let failed = edit(
            request.clone(),
            vec![paths[3].clone(), root.join("missing.png")],
        )
        .apply(root, &initial.revision);
        assert!(failed.is_err());
        let after = Stock::load(root).unwrap();
        assert_eq!(after.revision, initial.revision);
        assert_eq!(after.products[0].images.len(), 3);
        let revised = edit(request, vec![paths[3].clone()])
            .apply(root, &initial.revision)
            .unwrap();
        assert_eq!(revised.products[0].images.len(), 2);
        assert_eq!(revised.products[0].color, "Orange");
        let stale = edit(json!({"remove_image_indices":[0]}), vec![paths[0].clone()])
            .apply(root, &initial.revision)
            .err()
            .unwrap();
        assert_eq!(stale.code, "METADATA_CONFLICT");
        for (i, path) in [&paths[1], &paths[3]].into_iter().enumerate() {
            assert_eq!(
                filaments::image(root, Target::Spool(2), i).unwrap().0,
                std::fs::read(path).unwrap()
            );
        }
    }

    #[test]
    fn inventory_preserves_product_code_and_guards_each_spool_write() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let first = Stock::load(root).unwrap();
        assert_eq!(
            add().apply(root, &first.revision).err().unwrap().code,
            "INDEX_REQUIRED"
        );
        scan::scan(root, true).unwrap();
        let added = add().apply(root, &first.revision).unwrap();
        let updated = Change::Edit(Target::Spool(1), json!({"status":"empty", "price":7.5, "measurement":weighing("0","2024-06-01").unwrap()}), vec![])
            .apply(root,&added.revision).unwrap();
        let product = &updated.products[0];
        assert_eq!(product.counts(), [1, 0, 1]);
        assert_eq!(product.spools[0].id, 2);
        assert_eq!(product.spools[1].measurement.as_ref().unwrap().grams, 0);
        assert!(product.matches("001", "pla", false));
        assert!(!product.matches("银", "pla", true));
        assert_eq!(
            Change::Delete(Target::Spool(2))
                .apply(root, &added.revision)
                .err()
                .unwrap()
                .code,
            "METADATA_CONFLICT"
        );
        let deleted = Change::Delete(Target::Spool(2))
            .apply(root, &updated.revision)
            .unwrap();
        assert!(deleted.products[0].matches("银", "pla", true));
        let restocked = add().apply(root, &deleted.revision).unwrap();
        assert_eq!(restocked.products.len(), 1);
        assert_eq!(restocked.products[0].counts(), [2, 0, 1]);
        assert!(price("NaN").is_err());
        assert!(weighing("10", "").is_err());
    }

    #[test]
    fn multiple_photos_follow_product_and_can_be_detached() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        scan::scan(root, true).unwrap();
        let first = Stock::load(root).unwrap();
        let added = add().apply(root, &first.revision).unwrap();
        let id = added.products[0].product_id.clone();
        let paths = [5, 90]
            .into_iter()
            .map(|v| {
                let path = root.join(format!("test-{v}.png"));
                RgbImage::from_pixel(3, 3, Rgb([v, 0, 0]))
                    .save(&path)
                    .unwrap();
                path
            })
            .collect();
        let updated = Change::Edit(Target::Product(id.clone()), json!({}), paths)
            .apply(root, &added.revision)
            .unwrap();
        assert_eq!(updated.products[0].images.len(), 2);
        let second = filaments::image(root, Target::Spool(2), 1).unwrap().0;
        let detached = Change::Edit(
            Target::Product(id.clone()),
            json!({"remove_image_indices":[0]}),
            vec![],
        )
        .apply(root, &updated.revision)
        .unwrap();
        assert_eq!(
            filaments::image(root, Target::Spool(1), 0).unwrap().0,
            second
        );
        assert!(
            Change::Delete(Target::Product(id))
                .apply(root, &detached.revision)
                .unwrap()
                .products
                .is_empty()
        );
    }
}
