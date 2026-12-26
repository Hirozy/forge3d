//! Each product has a stable UUID directory. Stock, prices and actual
//! weighings are tracked separately for each physical spool.
mod legacy;
pub mod sample;
mod store;
#[cfg(test)]
mod tests;

use crate::{AppError, Result, config};
use chrono::{Local, NaiveDate};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_yaml::Mapping;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use uuid::Uuid;

const FOLDER: &str = "Filaments";
const FILE: &str = "filament.yaml";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Add {
    /// Current inventory revision from list_filaments.
    revision: String,
    brand: String,
    material: String,
    color: String,
    /// Product code as printed, including leading zeros. Shared by matching spools.
    code: Option<String>,
    /// Number of matching unopened spools to add.
    #[schemars(range(min = 1, max = 100))]
    quantity: u32,
    /// Optional purchase price of one spool.
    price: Option<f64>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Update {
    /// Current inventory revision from list_filaments.
    revision: String,
    /// Shared brand. Changing it updates every spool of this product.
    brand: Option<String>,
    /// Material shared by all spools of the product.
    material: Option<String>,
    /// Color shared by all spools of the product.
    color: Option<String>,
    /// Physical spool status. Omit to keep it unchanged.
    status: Option<Status>,
    /// Shared product code. Omit to keep it or pass null to clear it.
    #[serde(default, deserialize_with = "nullable")]
    #[schemars(with = "Option<String>")]
    code: Option<Option<String>>,
    /// Price per spool. Omit to keep it or pass null to clear it.
    #[serde(default, deserialize_with = "nullable")]
    #[schemars(with = "Option<f64>")]
    price: Option<Option<f64>>,
    /// Last actual weighing. Omit to keep it or pass null to clear it.
    #[serde(default, deserialize_with = "nullable")]
    #[schemars(with = "Option<Measurement>")]
    measurement: Option<Option<Measurement>>,
    /// Remove the current cover. The next photo becomes the cover.
    #[serde(default)]
    remove_image: bool,
    /// Zero-based positions in the current images array to detach before appending photos.
    #[serde(default)]
    remove_image_indices: Vec<usize>,
}

// Keep omitted fields intact on a status change. JSON null explicitly clears a value.
fn nullable<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<Option<T>>, D::Error> {
    Option::deserialize(deserializer).map(Some)
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, JsonSchema, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Unopened,
    InUse,
    Empty,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
struct Measurement {
    /// Net filament weight in whole grams, excluding the spool.
    grams: u32,
    /// Weighing date in YYYY-MM-DD format.
    date: String,
    #[serde(flatten)]
    #[schemars(skip)]
    extra: Mapping,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Label {
    brand: String,
    material: String,
    color: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Spool {
    id: u32,
    // Tombstones reserve the ID and keep the original record recoverable.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    deleted: bool,
    status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    price: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    measurement: Option<Measurement>,
    #[serde(flatten)]
    extra: Mapping,
}

#[derive(Deserialize, Serialize)]
struct Product {
    #[serde(flatten)]
    label: Label,
    #[serde(skip_serializing_if = "Option::is_none")]
    image: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    additional_images: Vec<String>,
    spools: Vec<Spool>,
    #[serde(flatten)]
    extra: Mapping,
}

impl Product {
    fn active(&self) -> bool {
        self.spools.iter().any(|s| !s.deleted)
    }

    fn photos(&self) -> impl Iterator<Item = &String> {
        self.image.iter().chain(&self.additional_images)
    }

    fn set_photos(&mut self, photos: Vec<String>) {
        let mut photos = photos.into_iter();
        self.image = photos.next();
        self.additional_images = photos.collect();
    }
}

type Products = BTreeMap<String, Product>;

// A product is the unit of inventory. Expose its shared fields once,
// keeping only physical measurements, price and status on the spools.
#[derive(Debug, Serialize)]
struct InventoryProduct {
    product_id: String,
    #[serde(flatten)]
    label: Label,
    #[serde(skip_serializing_if = "Option::is_none")]
    image: Option<String>,
    images: Vec<String>,
    spools: Vec<Spool>,
}

#[derive(Debug, Serialize)]
pub struct Inventory {
    root: PathBuf,
    revision: String,
    products: Vec<InventoryProduct>,
}

impl Inventory {
    fn new(root: PathBuf, revision: String, products: Products, legacy_prefix: &str) -> Self {
        let mut rows = Vec::with_capacity(products.len());
        for (product_id, mut product) in products {
            product.spools.retain(|s| !s.deleted);
            if product.spools.is_empty() {
                continue;
            }
            let images: Vec<_> = product
                .photos()
                .map(|name| {
                    if product_id.starts_with("legacy-") {
                        format!("{legacy_prefix}{name}")
                    } else {
                        format!("{FOLDER}/{product_id}/{name}")
                    }
                })
                .collect();
            let mut spools = product.spools;
            for spool in &mut spools {
                // User-defined YAML keys belong on disk only.
                spool.extra.clear();
                if let Some(reading) = &mut spool.measurement {
                    reading.extra.clear();
                }
            }
            spools.sort_unstable_by_key(|s| s.id);
            rows.push(InventoryProduct {
                product_id,
                label: product.label,
                image: images.first().cloned(),
                images,
                spools,
            });
        }
        rows.sort_unstable_by_key(|p| p.spools.first().map(|s| s.id));
        Self {
            root,
            revision,
            products: rows,
        }
    }

    pub fn filter(mut self, query: &str, material: Option<&str>, status: Option<Status>) -> Self {
        let term = query.trim().to_lowercase();
        let material = material
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty());
        self.products.retain_mut(|product| {
            if let Some(state) = status {
                product.spools.retain(|s| s.status == state);
            }
            let s = &product.label;
            !product.spools.is_empty()
                && material
                    .as_ref()
                    .is_none_or(|m| s.material.to_lowercase() == *m)
                && (term.is_empty()
                    || format!(
                        "{} {} {} {}",
                        s.brand,
                        s.material,
                        s.color,
                        s.code.as_deref().unwrap_or("")
                    )
                    .to_lowercase()
                    .contains(&term))
        });
        self
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Target {
    Spool(u32),
    Product(String),
}

impl Target {
    // Match only known inventory entries. A supplied ID is never a path.
    fn matches(&self, key: &str, product: &Product) -> bool {
        match self {
            Self::Product(id) => key == id && product.active(),
            Self::Spool(id) => product.spools.iter().any(|s| s.id == *id && !s.deleted),
        }
    }

    fn find<'a>(&self, products: &'a mut Products) -> Result<(String, &'a mut Product)> {
        products
            .iter_mut()
            .find(|(key, p)| self.matches(key, p))
            .map(|(key, p)| (key.clone(), p))
            .ok_or_else(|| {
                AppError::new(
                    "NOT_FOUND",
                    "The filament product or spool was not found.",
                    "找不到指定的耗材或料卷。",
                )
            })
    }
}

fn clean_code(code: Option<String>) -> Option<String> {
    code.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

impl Label {
    // Match restocks by label. Product codes are case sensitive.
    fn key(&self) -> (String, String, String, String) {
        (
            self.brand.to_lowercase(),
            self.material.to_lowercase(),
            self.color.to_lowercase(),
            self.code.clone().unwrap_or_default(),
        )
    }

    fn validate(&self) -> Result<()> {
        if [&self.brand, &self.material, &self.color]
            .iter()
            .any(|s| s.trim().is_empty() || s.chars().count() > 80 || s.contains(char::is_control))
        {
            return Err(AppError::new(
                "INVALID_ARGUMENT",
                "Enter a brand, material and color with 1 to 80 characters each.",
                "请填写品牌、材质和颜色，每项限 1 至 80 个字符。",
            ));
        }
        if self
            .code
            .as_ref()
            .is_some_and(|s| s.chars().count() > 80 || s.contains(char::is_control))
        {
            return Err(AppError::new(
                "INVALID_ARGUMENT",
                "Enter a single-line filament code of up to 80 characters.",
                "耗材编码须为单行文本，最多 80 个字符。",
            ));
        }
        Ok(())
    }
}

impl Spool {
    fn validate(&self) -> Result<()> {
        if self
            .price
            .is_some_and(|p| !p.is_finite() || p < 0.0 || (p * 100.0).round() / 100.0 != p)
        {
            return Err(AppError::new(
                "INVALID_ARGUMENT",
                "Enter a nonnegative price with at most two decimal places.",
                "每卷单价不能为负数，最多保留两位小数。",
            ));
        }
        if let Some(m) = &self.measurement
            && !m.date.parse::<NaiveDate>().is_ok_and(|date| {
                date.to_string() == m.date
                    && m.date.len() == 10
                    && !m.date.starts_with("0000")
                    && date <= Local::now().date_naive()
            })
        {
            return Err(AppError::new(
                "INVALID_ARGUMENT",
                "Enter a valid weighing date (YYYY-MM-DD) no later than today.",
                "请输入有效的称重日期（YYYY-MM-DD），不能晚于今天。",
            ));
        }
        Ok(())
    }
}

fn invalid_metadata() -> AppError {
    AppError::new(
        "INVALID_METADATA",
        "Check the product details, sample name and unique positive spool IDs in the filament inventory.",
        "请检查耗材信息、示例图文件名和料卷编号，编号应为不重复的正整数。",
    )
}

fn validate(products: &Products) -> Result<()> {
    let mut ids = HashSet::new();
    let mut labels = HashSet::new();
    for product in products.values() {
        if product.label.validate().is_err()
            || (product.active() && !labels.insert(product.label.key()))
            || product.spools.is_empty()
            || product
                .spools
                .iter()
                .any(|s| s.id == 0 || !ids.insert(s.id) || s.validate().is_err())
        {
            return Err(invalid_metadata());
        }
    }
    Ok(())
}

pub fn workspace(root: &Path) -> Result<PathBuf> {
    Ok(config::workspace(root, &config::home()?))
}

pub use store::{image, list};

pub fn add(root: &Path, req: Add, image: Option<sample::Upload>) -> Result<Inventory> {
    if !(1..=100).contains(&req.quantity) {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            "Add between 1 and 100 spools at a time.",
            "每次可入库 1 至 100 卷耗材。",
        ));
    }
    store::edit(root, &req.revision, image.as_ref(), |products| {
        let label = Label {
            brand: req.brand.trim().into(),
            material: req.material.trim().into(),
            color: req.color.trim().into(),
            code: clean_code(req.code),
        };
        label.validate()?;
        let mut spool = Spool {
            id: products
                .values()
                .flat_map(|p| &p.spools)
                .map(|s| s.id)
                .max()
                .unwrap_or_default(),
            status: Status::Unopened,
            deleted: false,
            price: req.price,
            measurement: None,
            extra: Mapping::new(),
        };
        spool.validate()?;
        let key = label.key();
        let id = products
            .iter()
            .find(|(_, p)| p.active() && p.label.key() == key)
            .map(|(id, _)| id.clone())
            .unwrap_or_else(|| Uuid::now_v7().to_string());
        let product = products.entry(id.clone()).or_insert_with(|| Product {
            label,
            image: None,
            additional_images: Vec::new(),
            spools: Vec::new(),
            extra: Mapping::new(),
        });
        for _ in 0..req.quantity {
            spool.id = spool.id.checked_add(1).ok_or_else(|| {
                AppError::new(
                    "INVALID_METADATA",
                    "No more spool IDs are available.",
                    "料卷编号已用尽。",
                )
            })?;
            product.spools.push(spool.clone());
        }
        Ok(id)
    })
}

pub fn update(
    root: &Path,
    target: Target,
    req: Update,
    image: Option<sample::Upload>,
) -> Result<Inventory> {
    if (req.remove_image && (image.is_some() || !req.remove_image_indices.is_empty()))
        || (image.as_ref().is_some_and(|batch| batch.replace_cover)
            && !req.remove_image_indices.is_empty())
    {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            "Remove images separately from replacing the cover. Only remove_image_indices can be combined with appending photos.",
            "请分开执行移除图片和更换封面。追加图片时可用 remove_image_indices 同时移除旧图。",
        ));
    }
    if matches!(target, Target::Product(_))
        && (req.status.is_some() || req.measurement.is_some() || req.price.is_some())
    {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            "Use a numeric spool ID to change its status, price or measurement.",
            "修改状态、购入价或称重时，请指定料卷的数字编号。",
        ));
    }
    store::edit(root, &req.revision, image.as_ref(), |products| {
        let (product_id, product) = target.find(products)?;
        let mut remove: HashSet<usize> = req.remove_image_indices.into_iter().collect();
        if req.remove_image && product.image.is_some() {
            remove.insert(0);
        }
        if !remove.is_empty() {
            let mut names: Vec<_> = product.photos().cloned().collect();
            if remove.iter().any(|&i| i >= names.len()) {
                return Err(AppError::new(
                    "INVALID_ARGUMENT",
                    "Choose images from the current product gallery.",
                    "请选择当前耗材图库中的图片。",
                ));
            }
            names = names
                .into_iter()
                .enumerate()
                .filter_map(|(i, name)| (!remove.contains(&i)).then_some(name))
                .collect();
            product.set_photos(names);
        }
        if let Target::Spool(id) = target {
            let spool = product
                .spools
                .iter_mut()
                .find(|s| s.id == id)
                .ok_or_else(invalid_metadata)?;
            if let Some(mut measurement) = req.measurement {
                if let Some(reading) = &mut measurement {
                    if !reading.extra.is_empty() {
                        return Err(AppError::new(
                            "INVALID_REQUEST",
                            "Only grams and date are accepted for a measurement.",
                            "称重记录仅支持净重和日期。",
                        ));
                    }
                    if let Some(previous) = spool.measurement.take() {
                        reading.extra = previous.extra;
                    }
                }
                spool.measurement = measurement;
            }
            if let Some(price) = req.price {
                spool.price = price;
            }
            if let Some(status) = req.status {
                spool.status = status;
            }
            spool.validate()?;
        }

        let label = &mut product.label;
        if let Some(value) = req.brand {
            label.brand = value.trim().into();
        }
        if let Some(value) = req.material {
            label.material = value.trim().into();
        }
        if let Some(code) = req.code {
            label.code = clean_code(code);
        }
        if let Some(value) = req.color {
            label.color = value.trim().into();
        }
        label.validate()?;
        let key = label.key();
        if products
            .iter()
            .any(|(other, p)| other != &product_id && p.active() && p.label.key() == key)
        {
            return Err(AppError::new(
                "TARGET_EXISTS",
                "Another product already has this brand, material, color and code. Check the product details.",
                "另一个款式已使用相同的品牌、材质、颜色和耗材编码，请核对产品信息。",
            ));
        }
        Ok(product_id)
    })
}

pub fn delete(root: &Path, target: Target, revision: &str) -> Result<Inventory> {
    store::edit(root, revision, None, |products| {
        let (id, product) = target.find(products)?;
        for spool in &mut product.spools {
            if matches!(target, Target::Product(_))
                || matches!(target, Target::Spool(n) if spool.id == n)
            {
                spool.deleted = true;
            }
        }
        Ok(id)
    })
}
