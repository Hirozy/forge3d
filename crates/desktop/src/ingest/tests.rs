use super::{Mode, Selection, append, create, details, scan, transfer};
use std::{fs, io::Write, path::Path, sync::Arc};
use zip::{ZipWriter, write::SimpleFileOptions};

fn source(directory: &Path, name: &str) -> Arc<Selection> {
    let path = directory.join(name);
    let mut zip = ZipWriter::new(fs::File::create(&path).unwrap());
    zip.start_file("3D/3dmodel.model", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"<model><resources/></model>").unwrap();
    drop(zip.finish().unwrap());
    Arc::new(Selection::new(path).unwrap())
}

#[test]
fn import_and_append_keep_source_and_confirm_each_copy() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().canonicalize().unwrap();
    let root = home.join("library");
    fs::create_dir(&root).unwrap();
    let files = [source(&home, "a.3mf"), source(&home, "b.3MF")];
    let original = fs::read(home.join("a.3mf")).unwrap();
    assert_eq!(
        create(&root, "花盆", "", &files).unwrap_err().code,
        "INDEX_REQUIRED"
    );
    scan::scan(&root, true).unwrap();
    let model = create(&root, "花盆", "https://example.org/", &files).unwrap();
    assert_eq!(model.dir, "花盆");
    assert!(forge3d_core::model_uuid(&model.id).is_some());
    assert_eq!(model.files.len(), 2);
    assert_eq!(model.url, "https://example.org/");
    let add = source(&home, "more.3mf");
    let result = append(&root, &model, Mode::Originals, &add, "more.3mf", |_| {}).unwrap();
    assert_eq!(result, "originals/more.3mf");
    assert_eq!(
        append(&root, &model, Mode::Originals, &add, "more.3mf", |_| {})
            .unwrap_err()
            .code,
        "TARGET_EXISTS"
    );
    assert_eq!(
        append(&root, &model, Mode::Assets, &add, "bad.txt", |_| {})
            .unwrap_err()
            .code,
        "INVALID_PATH"
    );
    let video = home.join("sample.mp4");
    let payload = vec![1; 583_212];
    fs::write(&video, &payload).unwrap();
    let file = Selection::new(video).unwrap();
    let mut progress = vec![];
    let asset = append(&root, &model, Mode::Assets, &file, "sample.mp4", |p| {
        progress.push(p)
    })
    .unwrap();
    assert!(progress.len() > 1);
    assert_eq!(progress.last(), Some(&100));
    assert_eq!(asset, "assets/sample.mp4");
    assert_eq!(
        append(&root, &model, Mode::Assets, &file, "sample.pdf", |_| {})
            .unwrap_err()
            .code,
        "INVALID_PATH"
    );
    let model = details(&root, &model.id).unwrap();
    let out = home.join("export.mp4");
    transfer::save_as(&root, &model, &asset, &out).unwrap();
    assert_eq!(fs::read(&out).unwrap(), payload);
    assert!(transfer::save_as(&root, &model, &asset, &out).is_err());
    assert_eq!(fs::read(home.join("a.3mf")).unwrap(), original);
    assert_eq!(
        fs::read(root.join(&model.dir).join("originals/a.3mf")).unwrap(),
        original
    );
}

#[test]
fn reject_replaced_inputs_stale_destination_and_incomplete_import() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().canonicalize().unwrap();
    let root = home.join("library");
    fs::create_dir(&root).unwrap();
    scan::scan(&root, true).unwrap();
    let invalid = home.join("invalid.3mf");
    fs::write(&invalid, b"invalid").unwrap();
    let files = [
        source(&home, "one.3mf"),
        Arc::new(Selection::new(invalid).unwrap()),
    ];
    assert_eq!(
        create(&root, "test", "", &files).unwrap_err().code,
        "INVALID_FILE"
    );
    assert!(scan::scan(&root, false).unwrap().models.is_empty());
    let model = create(&root, "test", "", &files[..1]).unwrap();
    fs::write(home.join("one.3mf"), b"replacement").unwrap();
    assert_eq!(
        create(&root, "replaced", "", &files[..1]).unwrap_err().code,
        "SOURCE_CHANGED"
    );
    let add = source(&home, "latest.3mf");
    fs::write(
        root.join(&model.dir).join("model.yaml"),
        format!("id: {}\nname: changed\n", model.id),
    )
    .unwrap();
    assert_eq!(
        append(&root, &model, Mode::Originals, &add, "latest.3mf", |_| {})
            .unwrap_err()
            .code,
        "METADATA_CONFLICT"
    );
    assert!(!root.join(&model.dir).join("originals/latest.3mf").exists());
}
