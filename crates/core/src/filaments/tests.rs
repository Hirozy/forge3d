use super::*;
use serde_json::{from_value, json, to_value};
use std::fs;

fn product_path(root: &Path, id: &str) -> PathBuf {
    root.join(FOLDER).join(id).join(FILE)
}

fn batch(revision: &str) -> Add {
    Add {
        revision: revision.into(),
        brand: " Demo ".into(),
        material: " PLA ".into(),
        color: "黑色".into(),
        code: None,
        quantity: 2,
        price: Some(88.99),
    }
}

fn change(revision: &str) -> Update {
    from_value(json!({
        "revision": revision, "brand": "Demo", "material": "PLA", "color": "白色",
        "status": "in_use", "measurement": {"grams": 205, "date": "2024-02-29"}
    }))
    .unwrap()
}

#[test]
fn stock_and_weigh_individual_spools_across_rebuilds() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let empty = list(root).unwrap();
    assert_eq!(empty.revision, "missing");
    assert_eq!(fs::read_dir(root).unwrap().count(), 0);
    let pair = add(root, batch(&empty.revision), None).unwrap();
    assert_eq!(pair.products[0].label.brand, "Demo");
    assert_eq!(pair.products[0].label.material, "PLA");
    let product = &pair.products[0].product_id;
    assert_eq!(Uuid::parse_str(product).unwrap().get_version_num(), 7);
    let path = product_path(root, product);
    let yaml: serde_yaml::Value = serde_yaml::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(yaml["brand"], "Demo");
    assert!(yaml["spools"][1].get("brand").is_none());
    assert!(!root.join("filaments.yaml").exists());
    let inventory = update(root, Target::Spool(2), change(&pair.revision), None).unwrap();
    crate::scan::rebuild(root).unwrap();
    let actual = to_value(list(root).unwrap()).unwrap();
    assert_eq!(actual, to_value(&inventory).unwrap());
    assert!(actual.get("spools").is_none());
    assert_eq!(
        actual["products"],
        json!([{
            "product_id":product, "brand":"Demo", "material":"PLA", "color":"白色", "images":[],
            "spools":[
                {"id":1,"status":"unopened","price":88.99},
                {"id":2,"status":"in_use","price":88.99,"measurement":{"grams":205,"date":"2024-02-29"}}
            ]
        }])
    );
    let finish = from_value(json!({"revision":inventory.revision, "status":"empty"})).unwrap();
    let done = update(root, Target::Spool(2), finish, None).unwrap();
    assert_eq!(
        done.products[0].spools[1]
            .measurement
            .as_ref()
            .unwrap()
            .grams,
        205
    );
    assert_eq!(done.products[0].spools[1].price, Some(88.99));
    let clear = from_value(json!({
        "revision": done.revision, "status":"in_use", "price":null, "measurement":null
    }))
    .unwrap();
    let cleared = update(root, Target::Spool(2), clear, None).unwrap();
    assert!(cleared.products[0].spools[1].measurement.is_none());
    assert!(cleared.products[0].spools[1].price.is_none());
    let more = add(root, batch(&cleared.revision), None).unwrap();
    assert_eq!(more.products[1].spools[1].id, 4);
}

#[test]
fn restocks_and_label_corrections_keep_the_same_product_directory() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut req = batch("missing");
    req.code = Some(" 00123 ".into());
    add(root, req, None).unwrap();
    let saved = list(root).unwrap();
    assert!(
        saved
            .products
            .iter()
            .all(|s| s.label.code.as_deref() == Some("00123"))
    );
    let mut edit = change(&saved.revision);
    edit.code = Some(Some("Ab-007".into()));
    let changed = update(root, Target::Spool(1), edit, None).unwrap();
    let id = &saved.products[0].product_id;
    assert!(
        changed
            .products
            .iter()
            .all(|s| s.label.code.as_deref() == Some("Ab-007") && &s.product_id == id)
    );
    let clear = from_value(json!({
        "revision":changed.revision, "status":"in_use", "code":null
    }))
    .unwrap();
    update(root, Target::Spool(1), clear, None).unwrap();
    let actual = to_value(list(root).unwrap()).unwrap();
    assert!(actual["products"][0].get("code").is_none());
    assert_eq!(actual["products"][0]["spools"].as_array().unwrap().len(), 2);
    let mut req = batch(actual["revision"].as_str().unwrap());
    req.color = "白色".into();
    req.material = "pla".into();
    let more = add(root, req, None).unwrap();
    assert_eq!(more.products.len(), 1);
    assert_eq!(&more.products[0].product_id, id);
    assert_eq!(more.products[0].spools.len(), 4);
    assert_eq!(fs::read_dir(root.join(FOLDER)).unwrap().count(), 1);
}

#[test]
fn sample_is_scoped_to_the_product_and_cannot_overwrite_an_existing_file() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let photo = |width| {
        let mut bytes = std::io::Cursor::new(Vec::new());
        ::image::DynamicImage::new_rgb8(width, 1)
            .write_to(&mut bytes, ::image::ImageFormat::Png)
            .unwrap();
        sample::Upload {
            replace_cover: true,
            photos: vec![sample::from_bytes(bytes.into_inner()).unwrap()],
        }
    };
    let a = add(root, batch("missing"), Some(photo(1))).unwrap();
    let mut next = batch(&a.revision);
    next.code = Some("002".into());
    let b = add(root, next, Some(photo(2))).unwrap();
    assert_ne!(b.products[0].image, b.products[1].image);
    let edit = from_value(json!({"revision":b.revision,"status":"unopened","code":"002"})).unwrap();
    assert_eq!(
        update(root, Target::Spool(1), edit, None).unwrap_err().code,
        "TARGET_EXISTS"
    );
    assert_eq!(list(root).unwrap().revision, b.revision);
    let other = product_path(root, &b.products[1].product_id);
    let content = fs::read(&other).unwrap();
    let original = root.join(a.products[0].image.as_ref().unwrap());
    let bytes = fs::read(&original).unwrap();
    let moved = update(root, Target::Spool(1), change(&b.revision), Some(photo(3))).unwrap();
    assert_eq!(
        image(root, Target::Spool(1), 0).unwrap(),
        image(root, Target::Spool(2), 0).unwrap()
    );
    assert_ne!(moved.products[0].image, b.products[0].image);
    assert_eq!(moved.products[1].image, b.products[1].image);
    assert_eq!(fs::read(original).unwrap(), bytes);
    assert_eq!(fs::read(&other).unwrap(), content);
    assert_ne!(
        image(root, Target::Spool(1), 0).unwrap().0,
        image(root, Target::Spool(3), 0).unwrap().0
    );
    let remove =
        from_value(json!({"revision":moved.revision,"status":"unopened","remove_image":true}))
            .unwrap();
    assert_eq!(
        update(root, Target::Spool(2), remove, Some(photo(4)))
            .unwrap_err()
            .code,
        "INVALID_ARGUMENT"
    );
    assert_eq!(list(root).unwrap().revision, moved.revision);
}

#[test]
fn failed_or_stale_changes_do_not_replace_existing_data() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let added = add(root, batch("missing"), None).unwrap();
    let product_id = &added.products[0].product_id;
    let path = product_path(root, product_id);
    let rev = added.revision;
    let saved = fs::read(&path).unwrap();
    assert_eq!(
        add(root, batch("missing"), None).unwrap_err().code,
        "METADATA_CONFLICT"
    );
    assert_eq!(
        update(root, Target::Spool(1), change("stale"), None)
            .unwrap_err()
            .code,
        "METADATA_CONFLICT"
    );
    assert_eq!(
        update(root, Target::Spool(5), change(&rev), None)
            .unwrap_err()
            .code,
        "NOT_FOUND"
    );
    for quantity in [0, 101] {
        let mut req = batch(&rev);
        req.quantity = quantity;
        assert!(add(root, req, None).is_err());
    }
    for price in [-1.0, 1.001] {
        let mut req = batch(&rev);
        req.price = Some(price);
        assert!(add(root, req, None).is_err());
    }
    for color in [" ".into(), "黑".repeat(81)] {
        let mut req = batch(&rev);
        req.color = color;
        assert!(add(root, req, None).is_err());
    }
    for code in ["x\ny".into(), "A".repeat(81)] {
        let mut req = change(&rev);
        req.code = Some(Some(code));
        assert!(update(root, Target::Spool(1), req, None).is_err());
    }
    for date in ["2023-02-29", "2024-2-9", "9999-12-31"] {
        let mut req = change(&rev);
        req.measurement.as_mut().unwrap().as_mut().unwrap().date = date.into();
        assert!(update(root, Target::Spool(1), req, None).is_err());
    }
    assert_eq!(fs::read(&path).unwrap(), saved);
    // Simulate an external editor saving after the initial check.
    let err = store::edit(root, &rev, None, |_| {
        fs::write(&path, "edited externally")?;
        Ok(product_id.clone())
    })
    .unwrap_err();
    assert_eq!(err.code, "METADATA_CONFLICT");
    assert_eq!(fs::read_to_string(&path).unwrap(), "edited externally");
    assert!(!fs::read_dir(path.parent().unwrap()).unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".tmp")
    }));
}

#[test]
fn preserve_custom_yaml_without_exposing_it_to_clients() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let path = product_path(root, &Uuid::now_v7().to_string());
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        &path,
        "custom: [keep]
brand: Test
material: PLA
color: Black
spools:
- id: 7
  status: in_use
  lot: '0008'
  measurement: {grams: 42, date: 2024-01-20, scale: A}
",
    )
    .unwrap();
    let rev = list(root).unwrap().revision;
    let updated = update(root, Target::Spool(7), change(&rev), None).unwrap();
    let saved = add(root, batch(&updated.revision), None).unwrap();
    assert_eq!(saved.products[1].spools[0].id, 8);
    let response = to_value(&saved).unwrap();
    assert!(response["products"][0].get("custom").is_none());
    assert!(response["products"][0]["spools"][0].get("lot").is_none());
    assert!(
        response["products"][0]["spools"][0]["measurement"]
            .get("scale")
            .is_none()
    );
    let doc: serde_yaml::Value = serde_yaml::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(doc["custom"][0], "keep");
    assert_eq!(doc["spools"][0]["lot"].as_str(), Some("0008"));
    assert_eq!(doc["spools"][0]["measurement"]["scale"], "A");
}

#[test]
fn reject_bad_documents_and_linked_files_without_overwriting() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let path = product_path(root, &Uuid::now_v7().to_string());
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let row = "- {id: 1, status: empty}";
    let label = "brand: B\nmaterial: PLA\ncolor: Black";
    for data in [
        "".to_owned(),
        format!("{label}\nspools: []"),
        format!("{label}\nspools:\n{row}\n{row}"),
        format!("{label}\nspools:\n{}", row.replace("id: 1", "id: 0")),
        format!("{label}\nimage: ../unsafe.png\nspools:\n{row}"),
    ] {
        fs::write(&path, &data).unwrap();
        assert!(list(root).is_err());
        assert!(add(root, batch("missing"), None).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), data);
    }
    let other = root.join("other");
    fs::remove_file(&path).unwrap();
    fs::write(&other, "schema_version: 1\nspools: []").unwrap();
    fs::hard_link(&other, &path).unwrap();
    assert!(list(root).is_err());
    fs::remove_file(&path).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&other, &path).unwrap();
    #[cfg(windows)]
    fs::create_dir(&path).unwrap();
    assert!(list(root).is_err());
    assert!(add(root, batch("missing"), None).is_err());
    assert_eq!(
        fs::read_to_string(&other).unwrap(),
        "schema_version: 1\nspools: []"
    );
}

#[test]
fn external_change_in_another_product_invalidates_a_pending_write() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let first = add(root, batch("missing"), None).unwrap();
    let mut req = batch(&first.revision);
    req.code = Some("AB".into());
    let both = add(root, req, None).unwrap();
    let target = product_path(root, &both.products[0].product_id);
    let original = fs::read(&target).unwrap();
    let other = product_path(root, &both.products[1].product_id);
    let data = fs::read_to_string(&other).unwrap();
    fs::write(&other, format!("{data}# external edit\n")).unwrap();
    assert_eq!(
        update(root, Target::Spool(1), change(&both.revision), None)
            .unwrap_err()
            .code,
        "METADATA_CONFLICT"
    );
    assert_eq!(fs::read(&target).unwrap(), original);
    fs::write(&other, data.replace("id: 3", "id: 1")).unwrap();
    assert_eq!(list(root).unwrap_err().code, "INVALID_METADATA");
}

#[cfg(unix)]
#[test]
fn linked_inventory_or_product_directories_cannot_redirect_writes() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let dir = root.join(FOLDER);
    symlink(outside.path(), &dir).unwrap();
    assert!(list(root).is_err());
    assert!(add(root, batch("missing"), None).is_err());
    fs::remove_file(&dir).unwrap();
    fs::create_dir(&dir).unwrap();
    symlink(outside.path(), dir.join(Uuid::now_v7().to_string())).unwrap();
    assert!(list(root).is_err());
    assert!(add(root, batch("missing"), None).is_err());
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
}

#[test]
fn do_not_mask_a_legacy_inventory_with_an_empty_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let old =
        "schema_version: 1\nspools: [{id: 1, brand: B, material: PLA, color: Blue, status: empty}]";
    fs::write(root.join("filaments.yaml"), old).unwrap();
    fs::create_dir(root.join(FOLDER)).unwrap();
    assert_eq!(list(root).unwrap_err().code, "TARGET_EXISTS");
    assert!(add(root, batch("missing"), None).is_err());
    assert_eq!(
        fs::read_to_string(root.join("filaments.yaml")).unwrap(),
        old
    );
    assert_eq!(fs::read_dir(root.join(FOLDER)).unwrap().count(), 0);
}

#[test]
fn shared_changes_never_overwrite_individual_spool_records() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let initial = add(root, batch("missing"), None).unwrap();
    let mut more = batch(&initial.revision);
    more.quantity = 1;
    more.price = Some(32.11);
    let restocked = add(root, more, None).unwrap();
    let id = &restocked.products[0].product_id;
    let target = || Target::Product(id.clone());
    let update_label =
        from_value(json!({"revision":restocked.revision,"color":"蓝色","code":"0007"})).unwrap();
    let edited = update(root, target(), update_label, None).unwrap();
    assert_eq!(edited.products.len(), 1);
    assert_eq!(&edited.products[0].product_id, id);
    assert_eq!(edited.products[0].label.color, "蓝色");
    assert_eq!(edited.products[0].label.code.as_deref(), Some("0007"));
    assert_eq!(
        to_value(&edited.products[0].spools).unwrap(),
        to_value(&restocked.products[0].spools).unwrap()
    );
    for changes in [
        json!({"status":"empty"}),
        json!({"price":null}),
        json!({"measurement":null}),
    ] {
        let mut invalid = changes;
        invalid["revision"] = json!(edited.revision);
        assert_eq!(
            update(root, target(), from_value(invalid).unwrap(), None)
                .unwrap_err()
                .code,
            "INVALID_ARGUMENT"
        );
    }
    assert_eq!(list(root).unwrap().revision, edited.revision);
}

#[test]
fn deleted_spools_leave_inventory_but_keep_their_records_and_ids() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let first = add(root, batch("missing"), None).unwrap();
    let id = first.products[0].product_id.clone();
    let target = || Target::Product(id.clone());
    let single = delete(root, Target::Spool(2), &first.revision).unwrap();
    assert_eq!(single.products[0].spools.len(), 1);
    assert_eq!(single.products[0].spools[0].id, 1);
    assert_eq!(
        delete(root, target(), &first.revision).unwrap_err().code,
        "METADATA_CONFLICT"
    );
    assert_eq!(
        update(root, Target::Spool(2), change(&single.revision), None)
            .unwrap_err()
            .code,
        "NOT_FOUND"
    );
    let restock = add(root, batch(&single.revision), None).unwrap();
    assert_eq!(restock.products[0].spools[1].id, 3);
    let gone = delete(root, target(), &restock.revision).unwrap();
    assert!(list(root).unwrap().products.is_empty());
    assert_eq!(
        delete(root, target(), &gone.revision).unwrap_err().code,
        "NOT_FOUND"
    );
    let original = fs::read(product_path(root, &id)).unwrap();
    let yaml: serde_yaml::Value = serde_yaml::from_slice(&original).unwrap();
    assert!(
        yaml["spools"]
            .as_sequence()
            .unwrap()
            .iter()
            .all(|s| s["deleted"] == true && s["price"] == 88.99)
    );
    let fresh = add(root, batch(&gone.revision), None).unwrap();
    assert_ne!(fresh.products[0].product_id, id);
    assert_eq!(fresh.products[0].spools[0].id, 5);
    assert_eq!(fs::read(product_path(root, &id)).unwrap(), original);
    assert_eq!(
        to_value(list(root).unwrap()).unwrap(),
        to_value(fresh).unwrap()
    );
}

#[test]
fn gallery_changes_preserve_order_and_reject_bad_indices_and_paths() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let photo = |width| {
        let mut bytes = std::io::Cursor::new(Vec::new());
        ::image::DynamicImage::new_rgb8(width, 1)
            .write_to(&mut bytes, ::image::ImageFormat::Png)
            .unwrap();
        sample::from_bytes(bytes.into_inner())
    };
    let upload = sample::batch(vec![1, 2, 3, 2], false, photo).unwrap();
    let first = add(root, batch("missing"), upload).unwrap();
    let product = &first.products[0];
    let target = || Target::Product(product.product_id.clone());
    assert_eq!(product.images.len(), 3);
    for (i, path) in product.images.iter().enumerate() {
        assert_eq!(
            fs::read(root.join(path)).unwrap(),
            image(root, target(), i).unwrap().0
        );
    }
    assert_eq!(image(root, target(), 3).unwrap_err().code, "NOT_FOUND");
    let edit = |indices: Vec<usize>| {
        from_value(json!({"revision":first.revision,"remove_image_indices":indices})).unwrap()
    };
    assert!(update(root, target(), edit(vec![1, 3]), None).is_err());
    assert_eq!(list(root).unwrap().revision, first.revision);
    let next = update(
        root,
        target(),
        edit(vec![0, 2]),
        sample::batch(vec![4], false, photo).unwrap(),
    )
    .unwrap();
    assert_eq!(next.products[0].images.len(), 2);
    assert_eq!(next.products[0].image.as_ref(), Some(&product.images[1]));
    assert!(update(root, target(), edit(vec![1]), None).is_err());
    assert_eq!(list(root).unwrap().revision, next.revision);
    let gone = delete(root, target(), &next.revision).unwrap();
    assert!(gone.products.is_empty());
    assert!(image(root, target(), 0).is_err());
    assert!(product.images.iter().all(|path| root.join(path).is_file()));
    let yaml = product_path(root, &product.product_id);
    let mut data: serde_yaml::Value = serde_yaml::from_slice(&fs::read(&yaml).unwrap()).unwrap();
    data["additional_images"][0] = "../sample.png".into();
    fs::write(yaml, serde_yaml::to_string(&data).unwrap()).unwrap();
    assert_eq!(list(root).unwrap_err().code, "INVALID_METADATA");
}
