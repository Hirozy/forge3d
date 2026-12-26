//! Read the product YAML files directly. A normal edit publishes just one
//! file, while the first write of a legacy inventory publishes a whole tree.
use super::{
    FILE, FOLDER, Inventory, Product, Products, Target, invalid_metadata, legacy, sample, validate,
    workspace,
};
use crate::lock::{ensure_folder, lock_library, publish, publish_new};
use crate::metadata::{child_dir, child_file, open_dir, yaml_revision};
use crate::platform::fs::{self, Directory, file_info};
use crate::{AppError, Result};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{self, Read};
use std::path::Path;
use uuid::Uuid;

const LIMIT: u64 = 4 << 20;
const LEGACY: &str = "filaments.yaml";

fn conflict() -> AppError {
    AppError::new(
        "METADATA_CONFLICT",
        "The filament inventory changed. Reload it and try again.",
        "耗材库存已变化，请刷新后重试。",
    )
}

fn check_size(size: usize) -> Result<()> {
    if size as u64 > LIMIT {
        return Err(AppError::new(
            "INVALID_METADATA",
            "The filament metadata file exceeds 4 MiB.",
            "耗材信息文件超过 4 MiB。",
        ));
    }
    Ok(())
}

fn read(dir: &Directory, name: &str) -> Result<Option<Vec<u8>>> {
    let file = match child_file(dir, name) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    if file_info(&file)?.links != 1 {
        return Err(AppError::new(
            "INVALID_PATH",
            "Filament metadata must not be a hard link.",
            "耗材信息文件不能是硬链接。",
        ));
    }
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    check_size(bytes.len())?;
    Ok(Some(bytes))
}

// Keep raw bytes for revision checks. Hashing parsed YAML would miss external
// edits to comments and formatting. File names are always ordered by UUID.
#[derive(PartialEq)]
enum Snapshot {
    Legacy(Vec<u8>),
    Current(BTreeMap<String, Vec<u8>>),
}

impl Snapshot {
    fn load(dir: &Directory, root: &Path) -> Result<Self> {
        let mut files = BTreeMap::new();
        match child_dir(dir, FOLDER) {
            Ok(folder) => {
                for id in fs::list(&folder)? {
                    if !Uuid::try_parse(&id)
                        .is_ok_and(|uuid| uuid.to_string() == id && uuid.get_version_num() == 7)
                    {
                        continue;
                    }
                    let product = child_dir(&folder, &id)?;
                    let bytes = read(&product, FILE)?.ok_or_else(invalid_metadata)?;
                    files.insert(id, bytes);
                }
                if files.is_empty() && read(&open_dir(root, "")?, LEGACY)?.is_some() {
                    return Err(AppError::new(
                        "TARGET_EXISTS",
                        "Found filaments.yaml and a Filaments folder with no products. Move the folder aside to import the old inventory.",
                        "发现旧库存 filaments.yaml，但已有的 Filaments 目录中没有耗材。请先移开该目录再导入旧库存。",
                    ));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if let Some(bytes) = read(&open_dir(root, "")?, LEGACY)? {
                    return Ok(Self::Legacy(bytes));
                }
            }
            Err(e) => return Err(e.into()),
        }
        Ok(Self::Current(files))
    }

    fn products(&self) -> Result<Products> {
        let products = match self {
            Self::Legacy(bytes) => legacy::parse(bytes)?,
            Self::Current(files) => {
                let mut products = Products::new();
                for (id, bytes) in files {
                    let product: Product = serde_yaml::from_value(serde_yaml::from_slice(bytes)?)?;
                    let mut seen = std::collections::HashSet::new();
                    if (product.image.is_none() && !product.additional_images.is_empty())
                        || product
                            .photos()
                            .any(|name| !sample::valid_path(name) || !seen.insert(name))
                    {
                        return Err(invalid_metadata());
                    }
                    products.insert(id.clone(), product);
                }
                products
            }
        };
        validate(&products)?;
        Ok(products)
    }

    fn revision(&self) -> String {
        match self {
            Self::Legacy(bytes) => yaml_revision(Some(bytes)),
            Self::Current(files) if files.is_empty() => yaml_revision(None),
            Self::Current(files) => {
                let mut hash = Sha256::new();
                for (id, bytes) in files {
                    hash.update(id.as_bytes());
                    hash.update(Sha256::digest(bytes));
                }
                format!("{:x}", hash.finalize())
            }
        }
    }
}

pub fn list(root: &Path) -> Result<Inventory> {
    let base = workspace(root)?;
    let before = Snapshot::load(&open_dir(&base, "")?, root)?;
    let legacy_prefix = if base == root { "" } else { "Models/" };
    Ok(Inventory::new(
        base,
        before.revision(),
        before.products()?,
        legacy_prefix,
    ))
}

pub fn image(root: &Path, target: Target, index: usize) -> Result<(Vec<u8>, &'static str)> {
    let base = workspace(root)?;
    let dir = open_dir(&base, "")?;
    let before = Snapshot::load(&dir, root)?;
    for (key, product) in before.products()? {
        if target.matches(&key, &product)
            && let Some(name) = product.photos().nth(index)
        {
            if matches!(before, Snapshot::Legacy(_)) {
                return Ok(sample::legacy(root, name)?.into_parts());
            }
            let product = child_dir(&child_dir(&dir, FOLDER)?, &key)?;
            return sample::read(&product, name);
        }
    }
    Err(AppError::new(
        "NOT_FOUND",
        "No sample image for this product.",
        "该耗材没有示例图。",
    ))
}

fn save(
    dir: &Directory,
    product: &mut Product,
    image: Option<&sample::Upload>,
    replace: bool,
    check: impl Fn() -> Result<()>,
) -> Result<Vec<u8>> {
    if let Some(upload) = image {
        check()?;
        let mut names: Vec<_> = product.photos().cloned().collect();
        for photo in &upload.photos {
            let name = photo.store(dir)?;
            if upload.replace_cover {
                if !names.is_empty() {
                    names.remove(0);
                }
                names.retain(|n| n != &name);
                names.insert(0, name);
            } else if !names.contains(&name) {
                names.push(name);
            }
        }
        product.set_photos(names);
    }
    let content = serde_yaml::to_string(product)?;
    check_size(content.len())?;
    publish(dir, FILE, content.as_bytes(), replace, |_| check())?;
    Ok(content.into_bytes())
}

// A reader sees either the previous inventory or a fully initialized folder.
// Drop the pinned child before renaming it on Windows.
fn stage_folder<T>(
    parent: &Directory,
    path: &Path,
    name: &str,
    populate: impl FnOnce(&Directory) -> Result<T>,
    check: impl FnOnce() -> Result<()>,
) -> Result<T> {
    let stage = tempfile::Builder::new()
        .prefix(".forge3d-filaments-")
        .tempdir_in(path)?;
    let result = populate(&open_dir(stage.path(), "")?)?;
    check()?;
    let temp = stage
        .path()
        .file_name()
        .and_then(|s| s.to_str())
        .expect("ASCII temporary name");
    publish_new(parent, temp, name)?;
    let _ = stage.keep();
    Ok(result)
}

pub(super) fn edit(
    root: &Path,
    revision: &str,
    image: Option<&sample::Upload>,
    change: impl FnOnce(&mut Products) -> Result<String>,
) -> Result<Inventory> {
    let base = workspace(root)?;
    let dir = lock_library(&base)?;
    let mut before = Snapshot::load(&dir, root)?;
    if before.revision() != revision {
        return Err(conflict());
    }
    let mut products = before.products()?;
    let changed = change(&mut products)?;
    let check = || {
        if Snapshot::load(&dir, root)? != before {
            return Err(conflict());
        }
        Ok(())
    };
    // Build the result from the exact bytes we publish. A later external
    // edit or failed reread must not report a completed restock as a failure.
    let mut saved = BTreeMap::new();
    match &before {
        Snapshot::Legacy(_) => {
            // Never write through the old layout or remove it. If any sample
            // is unavailable the entire staged conversion is discarded.
            stage_folder(
                &dir,
                &base,
                FOLDER,
                |stage| {
                    for (key, mut product) in std::mem::take(&mut products) {
                        let id = Uuid::now_v7().to_string();
                        let dest = ensure_folder(stage, &id)?;
                        let replacement = image.filter(|_| key == changed);
                        if !replacement.is_some_and(|upload| upload.replace_cover)
                            && let Some(old) = &product.image
                        {
                            product.image = Some(sample::legacy(root, old)?.store(&dest)?);
                        }
                        let bytes = save(&dest, &mut product, replacement, false, || Ok(()))?;
                        saved.insert(id.clone(), bytes);
                        products.insert(id, product);
                    }
                    Ok(())
                },
                check,
            )?;
        }
        Snapshot::Current(files) => {
            let folder = ensure_folder(&dir, FOLDER)?;
            let product = products.get_mut(&changed).ok_or_else(invalid_metadata)?;
            let bytes = if files.contains_key(&changed) {
                let target = child_dir(&folder, &changed)?;
                save(&target, product, image, true, check)?
            } else {
                stage_folder(
                    &folder,
                    &base.join(FOLDER),
                    &changed,
                    |stage| save(stage, product, image, false, || Ok(())),
                    check,
                )?
            };
            if let Snapshot::Current(files) = &mut before {
                saved = std::mem::take(files);
            }
            saved.insert(changed, bytes);
        }
    }
    let revision = Snapshot::Current(saved).revision();
    Ok(Inventory::new(base, revision, products, ""))
}
