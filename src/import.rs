use crate::actions::{Document, check_url, model_dir, refresh_model};
use crate::index::indexed;
use crate::lock::{copy_checked, lock_library, publish_new, valid_relative};
use crate::metadata::{child_dir, open_dir, read_org, yaml_revision};
use crate::scan::scan;
use crate::{AppError, Library, Model, OrgEntry, OrgReport, Result};
use std::fs::{self, File};
use std::io::Seek;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use zip::ZipArchive;

fn import_source(dir: &File, path: &Path) -> Result<()> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| valid_relative(name) && name.to_ascii_lowercase().ends_with(".3mf"))
        .ok_or_else(|| {
            AppError::new(
                "INVALID_PATH",
                "Choose an original 3MF file.",
                "请选择 3MF 原件",
            )
        })?;
    if !path.symlink_metadata()?.is_file() {
        return Err(AppError::new(
            "INVALID_PATH",
            format!("The original must be a regular file. {name}"),
            format!("原件必须是普通文件 {name}"),
        ));
    }
    let mut src = File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    {
        let archive = ZipArchive::new(&mut src).map_err(|_| {
            AppError::new(
                "INVALID_FILE",
                format!("Could not read {name}. Check that the 3MF download is complete."),
                format!("无法读取 3MF 文件 {name}，请确认下载已完成"),
            )
        })?;
        if !archive
            .file_names()
            .any(|entry| entry.to_ascii_lowercase().ends_with(".model"))
        {
            return Err(AppError::new(
                "INVALID_FILE",
                format!("The file {name} contains no 3MF model data."),
                format!("文件 {name} 缺少 3MF 模型数据"),
            ));
        }
    }
    src.rewind()?;
    copy_checked(&mut src, dir, name, || path.symlink_metadata())
}

fn next_number(lib: &Library) -> Result<String> {
    let mut highest = 0u64;
    for m in &lib.models {
        let prefix = m.dir.split_once('.').map_or("", |(prefix, _)| prefix);
        for n in [prefix, &m.number] {
            let value = n.parse::<u64>().map_err(|_| {
                AppError::new(
                    "INVALID_METADATA",
                    format!("Could not assign a model number. Check {}.", m.dir),
                    format!("无法分配编号，请检查 {}", m.dir),
                )
            })?;
            highest = highest.max(value);
        }
    }
    let next = highest.checked_add(1).ok_or_else(|| {
        AppError::new(
            "INVALID_METADATA",
            "No model number available.",
            "模型编号已耗尽",
        )
    })?;
    Ok(format!("{next:03}"))
}

pub fn import_model(root: &Path, name: &str, link: &str, paths: &[PathBuf]) -> Result<Model> {
    let name = name.trim();
    if name.contains('/') || !valid_relative(name) || paths.is_empty() {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            "Enter a valid model name and select at least one original 3MF file.",
            "请填写有效的模型名称并选择至少一个 3MF 原件",
        ));
    }
    check_url(link)?;
    // Stage privately, without holding the library lock during large uploads.
    // Only a complete model can become visible to a concurrent scan.
    let stage = tempfile::Builder::new()
        .prefix(".forge3d-import-")
        .tempdir_in(root)?;
    let dir = open_dir(stage.path(), "")?;
    fs::create_dir(stage.path().join("originals"))?;
    let originals = child_dir(&dir, "originals")?;
    for path in paths {
        import_source(&originals, path)?;
    }
    let lock = lock_library(root)?;
    let number = next_number(&scan(root, false)?)?;
    let m = Model {
        dir: format!("{number}.{name}"),
        number,
        revision: yaml_revision(None),
        ..Default::default()
    };
    let mut doc = Document::default();
    doc.fields.insert("name".into(), name.into());
    doc.fields.insert("url".into(), link.into());
    doc.save(&dir, &m)?;
    let staging_name = stage
        .path()
        .file_name()
        .and_then(|n| n.to_str())
        .expect("ASCII temporary name");
    publish_new(&lock, staging_name, &m.dir)?;
    // After the rename, the old name is no longer ours to remove.
    let _ = stage.keep();
    refresh_model(root, &m.number)
}

pub fn import_org(root: &Path, dry_run: bool) -> Result<OrgReport> {
    let _lock = if dry_run {
        None
    } else {
        Some(lock_library(root)?)
    };
    let rows = read_org(root)?;
    let lib = scan(root, false)?;
    let mut report = OrgReport::default();
    for (number, row) in rows {
        if row.conflict {
            report.conflicts.push(number);
            continue;
        }
        let result = match lib.find(&number) {
            Ok(m) => apply_org(root, m, row, dry_run),
            Err(e) if e.code == "NOT_FOUND" => Ok(false),
            Err(e) => Err(e),
        };
        match result {
            Ok(true) => report.added.push(number),
            Ok(false) => report.skipped.push(number),
            Err(_) => report.conflicts.push(number),
        }
    }
    if !dry_run && !report.added.is_empty() {
        scan(root, indexed(root)).map_err(|e| {
            AppError::new(
                "REFRESH_FAILED",
                format!("The Org list was merged. Refresh the index. {e}"),
                format!("清单已合并，索引待刷新。{}", e.zh_message),
            )
        })?;
    }
    Ok(report)
}

fn apply_org(root: &Path, m: &Model, row: OrgEntry, dry_run: bool) -> Result<bool> {
    let dir = model_dir(root, m)?;
    let mut doc = Document::read(&dir, m)?;
    let mut changed = false;
    for (field, value) in [("name", row.name), ("url", row.url)] {
        if value.is_empty() || doc.fields.contains_key(field) {
            continue;
        }
        if field == "url" {
            check_url(&value)?;
        }
        doc.fields.insert(field.into(), value.into());
        changed = true;
    }
    if changed && !dry_run {
        doc.save(&dir, m)?;
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::{
        tests::{ORIGINAL, fixture},
        update,
    };
    use crate::{Patch, details};

    #[test]
    fn merge_and_org() {
        let (tmp, dir) = fixture();
        let root = tmp.path();
        let yaml = dir.join("model.yaml");
        let before = "# 保留备注\nname: 自定名称\nfavorite: true\ncustom: [one, two]\n";
        fs::write(&yaml, before).unwrap();
        let link = "https://example.org/source?q=one+two#profileId-3";
        let table = format!(
            "| 034 | 清单名 | {link} |\n| 035 | 不在目录 |  |\n| 036 | 重复 |  |\n| 036 | 重复 2 |  |\n"
        );
        let org = root.join("3D打印模型列表.org");
        fs::write(&org, &table).unwrap();
        for preview in [true, false] {
            let report = import_org(root, preview).unwrap();
            assert_eq!(report.added, ["034"]);
            assert_eq!(report.skipped, ["035"]);
            assert_eq!(report.conflicts, ["036"]);
            if preview {
                assert_eq!(fs::read_to_string(&yaml).unwrap(), before);
            }
        }
        assert!(import_org(root, false).unwrap().added.is_empty());
        assert_eq!(fs::read_to_string(org).unwrap(), table);
        let raw = fs::read_to_string(&yaml).unwrap();
        assert!(raw.contains(link) && raw.contains(before), "{raw}");
        let m = details(root, "034").unwrap();
        let tags = vec!["影视道具".to_owned(), "PLA".to_owned()];
        let updated = update(
            root,
            "034",
            Patch {
                revision: m.revision,
                url: Some("".into()),
                tags: Some(tags.clone()),
                cover: Some(ORIGINAL.into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(updated.id, m.id);
        assert_eq!(updated.url, "");
        assert_eq!(updated.tags, tags);
        assert!(updated.favorite && updated.cover == ORIGINAL);
        assert!(import_org(root, false).unwrap().added.is_empty());
        let invalid = "schema_version: 9999\n";
        fs::write(&yaml, invalid).unwrap();
        let err = update(
            root,
            "034",
            Patch {
                revision: yaml_revision(Some(invalid.as_bytes())),
                favorite: Some(false),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(err.code, "METADATA_CONFLICT");
        assert_eq!(fs::read_to_string(yaml).unwrap(), invalid);
    }

    #[test]
    fn concurrent_imports_and_cleanup() {
        let (tmp, dir) = fixture();
        let root = tmp.path();
        let path = dir.join(ORIGINAL);
        let content = fs::read(&path).unwrap();
        let err = import_model(root, "测试", "", &[path.clone(), path.clone()]).unwrap_err();
        assert_eq!(err.code, "TARGET_EXISTS");
        assert_eq!(fs::read_dir(root).unwrap().count(), 1);
        std::thread::scope(|s| {
            let jobs = [0, 1].map(|_| {
                s.spawn(|| {
                    import_model(
                        root,
                        "测试",
                        "https://example.org/",
                        std::slice::from_ref(&path),
                    )
                })
            });
            for job in jobs {
                job.join().unwrap().unwrap();
            }
        });
        for number in ["035", "036"] {
            let m = details(root, number).unwrap();
            assert_eq!(m.dir, format!("{number}.测试"));
            assert_eq!(m.name, "测试");
            assert_eq!(m.files.len(), 1);
            assert_eq!(m.files[0].path, format!("originals/{ORIGINAL}"));
            assert_eq!(m.files[0].group, "original");
            assert_eq!(m.url, "https://example.org/");
            assert_eq!(
                fs::read(root.join(m.dir).join(&m.files[0].path)).unwrap(),
                content
            );
        }
        assert_eq!(fs::read(path).unwrap(), content);
        assert!(!indexed(root));
    }
}
