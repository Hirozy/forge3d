//! Read the former single-file inventory without changing it. The first
//! successful edit replaces these temporary group keys with product UUIDs.
use super::{Label, Product, Products, Spool, invalid_metadata, sample};
use crate::Result;
use serde::Deserialize;
use serde_yaml::Mapping;
use std::collections::HashMap;

#[derive(Deserialize)]
struct Document {
    schema_version: u32,
    spools: Vec<Row>,
    #[serde(flatten)]
    extra: Mapping,
}

#[derive(Deserialize)]
struct Row {
    image: Option<String>,
    // Claim the label fields before collecting the spool's custom keys.
    #[serde(flatten)]
    label: Label,
    #[serde(flatten)]
    spool: Spool,
}

pub(super) fn parse(bytes: &[u8]) -> Result<Products> {
    let mut doc: Document = serde_yaml::from_value(serde_yaml::from_slice(bytes)?)?;
    if doc.schema_version != 1 {
        return Err(invalid_metadata());
    }
    // Retain inventory-wide custom data once, on the first product. Avoid
    // shadowing any fields that now belong to the product itself.
    if [
        "brand",
        "material",
        "color",
        "code",
        "image",
        "additional_images",
    ]
    .iter()
    .any(|key| doc.extra.contains_key(*key))
    {
        let original = std::mem::take(&mut doc.extra);
        doc.extra.insert("legacy_metadata".into(), original.into());
    }
    let mut groups = HashMap::new();
    let mut products = Products::new();
    for row in doc.spools {
        let key = groups
            .entry(row.label.key())
            .or_insert_with(|| format!("legacy-{}", row.spool.id));
        let product = products.entry(key.clone()).or_insert_with(|| Product {
            label: row.label,
            image: None,
            additional_images: Vec::new(),
            spools: Vec::new(),
            extra: std::mem::take(&mut doc.extra),
        });
        if let Some(path) = row.image {
            if !sample::valid_legacy_path(&path)
                || product.image.as_ref().is_some_and(|old| old != &path)
            {
                return Err(invalid_metadata());
            }
            product.image = Some(path);
        }
        product.spools.push(row.spool);
    }
    Ok(products)
}

#[cfg(test)]
mod tests {
    use super::parse;
    use crate::filaments::{Target, add, image, list, update};
    use serde_json::{from_value, json, to_value};
    use sha2::{Digest, Sha256};
    use std::{fs, io::Cursor};

    #[test]
    fn first_write_groups_legacy_spools_and_copies_the_sample() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let mut bytes = Cursor::new(Vec::new());
        ::image::DynamicImage::new_rgb8(1, 1)
            .write_to(&mut bytes, ::image::ImageFormat::Png)
            .unwrap();
        let bytes = bytes.into_inner();
        let path = format!("filament-images/{:x}.png", Sha256::digest(&bytes));
        fs::create_dir(root.join("filament-images")).unwrap();
        fs::write(root.join(&path), &bytes).unwrap();
        let old = format!(
            "schema_version: 1
custom: [keep]
spools:
- {{id: 1, brand: Demo, material: PLA, color: Red, code: '001', status: in_use, image: {path}, lot: '0008'}}
- {{id: 2, brand: demo, material: pla, color: red, code: '001', status: unopened, image: {path}}}
- {{id: 3, brand: Demo, material: PLA, color: Red, code: '002', status: empty}}
"
        );
        let file = root.join("filaments.yaml");
        fs::write(&file, &old).unwrap();
        let before = to_value(list(root).unwrap()).unwrap();
        assert_eq!(to_value(list(root).unwrap()).unwrap(), before);
        assert_eq!(image(root, Target::Spool(2), 0).unwrap().0, bytes);
        assert!(!root.join("Filaments").exists());
        let edit = from_value(json!({"revision":before["revision"],"status":"empty"})).unwrap();
        let saved = to_value(update(root, Target::Spool(1), edit, None).unwrap()).unwrap();
        let rows = &saved["products"];
        assert_eq!(rows.as_array().unwrap().len(), 2);
        assert_eq!(rows[0]["spools"][0]["status"], "empty");
        assert_eq!(rows[0]["spools"][1]["status"], "unopened");
        assert_ne!(rows[0]["product_id"], rows[1]["product_id"]);
        let id = rows[0]["product_id"].as_str().unwrap();
        assert_eq!(uuid::Uuid::parse_str(id).unwrap().get_version_num(), 7);
        assert_eq!(rows[0]["image"], format!("Filaments/{id}/sample.png"));
        let yaml = root.join("Filaments").join(id).join("filament.yaml");
        let doc: serde_yaml::Value = serde_yaml::from_slice(&fs::read(yaml).unwrap()).unwrap();
        assert_eq!(doc["code"], "001");
        assert_eq!(doc["custom"][0], "keep");
        assert_eq!(doc["spools"][0]["lot"], "0008");
        assert!(doc["spools"][0].get("brand").is_none());
        assert_eq!(to_value(list(root).unwrap()).unwrap(), saved);
        assert_eq!(image(root, Target::Spool(1), 0).unwrap().0, bytes);
        assert_eq!(fs::read(root.join(path)).unwrap(), bytes);
        assert_eq!(fs::read_to_string(file).unwrap(), old);
    }

    #[test]
    fn missing_legacy_sample_aborts_migration_without_partial_stock() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let old = format!(
            "schema_version: 1
spools:
- {{id: 1, brand: Demo, material: PLA, color: Red, status: empty}}
- {{id: 2, brand: Demo, material: PLA, color: Blue, status: in_use, image: filament-images/{}.png}}
",
            "0".repeat(64)
        );
        fs::write(root.join("filaments.yaml"), &old).unwrap();
        let before = to_value(list(root).unwrap()).unwrap();
        let req = from_value(json!({
            "revision":before["revision"],"brand":"Demo","material":"PLA","color":"Red","quantity":1
        }))
        .unwrap();
        assert!(add(root, req, None).is_err());
        assert!(!root.join("Filaments").exists());
        assert_eq!(to_value(list(root).unwrap()).unwrap(), before);
    }

    #[test]
    fn legacy_groups_reject_conflicting_or_unsafe_images() {
        for (prior, path) in [
            ("null".into(), "../outside.png".into()),
            (
                format!("filament-images/{}.png", "0".repeat(64)),
                format!("filament-images/{}.png", "1".repeat(64)),
            ),
        ] {
            let yaml = format!(
                "schema_version: 1
spools:
- {{id: 1, brand: Demo, material: PLA, color: Blue, status: in_use, image: {prior}}}
- {{id: 2, brand: Demo, material: PLA, color: Blue, status: unopened, image: {path}}}
"
            );
            assert!(parse(yaml.as_bytes()).is_err());
        }
    }
}
