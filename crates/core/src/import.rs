use crate::actions::{Document, check_url, refresh_model};
use crate::lock::{copy_checked, lock_directory, publish_new};
use crate::metadata::{child_dir, open_dir, open_relative, yaml_revision};
use crate::platform::fs::{Directory, valid_component, valid_windows_name};
use crate::{AppError, Model, Result};
use std::fs;
use std::io::Seek;
use std::path::{Path, PathBuf};
use uuid::Uuid;
use zip::ZipArchive;

fn import_source(dir: &Directory, path: &Path) -> Result<()> {
    let invalid = || {
        AppError::new(
            "INVALID_PATH",
            "Choose an original 3MF file.",
            "请选择 3MF 原件",
        )
    };
    let parent = path
        .parent()
        .filter(|p| p.is_absolute())
        .ok_or_else(invalid)?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| valid_component(name) && name.to_ascii_lowercase().ends_with(".3mf"))
        .ok_or_else(invalid)?;
    // Recheck the same absolute picker path after copying to detect replacements.
    let open = || open_relative(parent, name);
    let mut src = open().map_err(|err| {
        if err.kind() == std::io::ErrorKind::InvalidInput {
            AppError::new(
                "INVALID_PATH",
                format!("The original must be a regular file. {name}"),
                format!("原件必须是普通文件 {name}"),
            )
        } else {
            err.into()
        }
    })?;
    validate_original(&mut src, name)?;
    src.rewind()?;
    copy_checked(&mut src, dir, name, open)
}

pub(crate) fn validate_original(file: &mut fs::File, name: &str) -> Result<()> {
    let archive = ZipArchive::new(file).map_err(|_| {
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
    Ok(())
}

// Treat the title as text, never as a relative or absolute path. Apply the
// same rules on both platforms so a library can move between them.
fn folder_base(name: &str) -> String {
    let mut base: String = name
        .trim()
        .chars()
        .map(|c| match c {
            '/' => '／',
            '\\' => '＼',
            ':' => '：',
            '*' => '＊',
            '?' => '？',
            '"' => '＂',
            '<' => '＜',
            '>' => '＞',
            '|' => '｜',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    base.truncate(base.floor_char_boundary(255));
    base.truncate(base.trim_end_matches(['.', ' ']).len());
    // Keep dotfiles and editor backups out of the gallery, and avoid Windows
    // device names such as CON and LPT1 even when followed by an extension.
    if base.starts_with(['.', '~']) || !valid_windows_name(&base) {
        base.insert(0, '_');
    }
    base
}

fn folder_name(base: &str, ordinal: usize) -> String {
    let suffix = if ordinal == 1 {
        String::new()
    } else {
        format!(" ({ordinal})")
    };
    // Leave room for the collision suffix without splitting a UTF-8 character.
    let end = base.floor_char_boundary(255 - suffix.len());
    let stem = base[..end].trim_end_matches(['.', ' ']);
    format!("{stem}{suffix}")
}

pub fn import_model(root: &Path, name: &str, link: &str, paths: &[PathBuf]) -> Result<Model> {
    let name = name.trim();
    let base = folder_base(name);
    if !valid_component(&base) || paths.is_empty() {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            "Enter a valid model name and select at least one original 3MF file.",
            "请填写有效的模型名称并选择至少一个 3MF 原件",
        ));
    }
    check_url(link)?;
    // Stage privately, without holding the library lock during large uploads.
    // Only a complete model can become visible to a concurrent scan.
    let library = open_dir(root, "")?;
    let stage = tempfile::Builder::new()
        .prefix(".forge3d-import-")
        .tempdir_in(root)?;
    let dir = open_dir(stage.path(), "")?;
    fs::create_dir(stage.path().join("originals"))?;
    let originals = child_dir(&dir, "originals")?;
    for path in paths {
        import_source(&originals, path)?;
    }
    drop(originals);
    let lock = lock_directory(library)?;
    let m = Model {
        dir: base.clone(),
        id: Uuid::new_v4().to_string(),
        revision: yaml_revision(None),
        ..Default::default()
    };
    let mut doc = Document::default();
    doc.fields.insert("name".into(), name.into());
    doc.fields.insert("url".into(), link.into());
    doc.save(&dir, &m)?;
    // A pinned Windows directory handle deliberately disallows deletion
    // or renaming. Only the library handle is needed for publication.
    drop(dir);
    let staging_name = stage
        .path()
        .file_name()
        .and_then(|n| n.to_str())
        .expect("ASCII temporary name");
    // Leave workspace names available for inventory and agent setup. Retry
    // only a collision reported by the exclusive rename, never replace a path.
    let reserved = ["Filaments", "filaments.yaml", "AGENTS.md", "CLAUDE.md"]
        .iter()
        .any(|entry| base.eq_ignore_ascii_case(entry));
    let mut suffix = if reserved { 2 } else { 1 };
    loop {
        let folder = folder_name(&base, suffix);
        match publish_new(&lock, staging_name, &folder) {
            Err(err) if err.code == "TARGET_EXISTS" => suffix += 1,
            result => break result?,
        }
    }
    // After the rename, the old name is no longer ours to remove.
    let _ = stage.keep();
    refresh_model(root, &m.id)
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
    fn edit_imported_model_metadata() {
        let (tmp, dir) = fixture();
        let root = tmp.path();
        let link = "https://example.org/source?q=one+two#profileId-3";
        let imported = import_model(root, "自定名称", link, &[dir.join(ORIGINAL)]).unwrap();
        assert_eq!(imported.dir, "自定名称");
        assert!(Uuid::parse_str(&imported.id).is_ok());
        let yaml = root.join(&imported.dir).join("model.yaml");
        let extra = "# 保留备注\nfavorite: true\ncustom: [one, two]\n";
        let raw = fs::read_to_string(&yaml).unwrap();
        let fields: serde_yaml::Mapping = serde_yaml::from_str(&raw).unwrap();
        assert_eq!(fields["id"], imported.id);
        assert!(!fields.contains_key("number"));
        fs::write(&yaml, format!("{raw}{extra}")).unwrap();
        let m = details(root, &imported.id).unwrap();
        assert_eq!(m.url, link);
        let cover = format!("originals/{ORIGINAL}");
        let tags = vec!["影视道具".to_owned(), "PLA".to_owned()];
        let updated = update(
            root,
            &imported.id,
            Patch {
                revision: m.revision,
                url: Some("".into()),
                tags: Some(tags.clone()),
                cover: Some(cover.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(updated.id, m.id);
        assert_eq!(updated.url, "");
        assert_eq!(updated.tags, tags);
        assert!(updated.favorite && updated.cover == cover);
        assert_eq!(updated.name, "自定名称");
        assert!(fs::read_to_string(&yaml).unwrap().contains(extra));
        let invalid = "schema_version: 9999\n";
        fs::write(&yaml, invalid).unwrap();
        let err = update(
            root,
            &imported.id,
            Patch {
                revision: yaml_revision(Some(invalid.as_bytes())),
                favorite: Some(false),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(err.code, "NOT_FOUND");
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
        let mut models = std::thread::scope(|s| {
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
            jobs.map(|job| job.join().unwrap().unwrap())
        });
        models.sort_by(|a, b| a.dir.cmp(&b.dir));
        assert_ne!(models[0].id, models[1].id);
        for (imported, folder) in models.into_iter().zip(["测试", "测试 (2)"]) {
            assert_eq!(imported.dir, folder);
            let m = details(root, &imported.id).unwrap();
            assert_eq!(m.dir, folder);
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
        assert!(!crate::index::indexed(root));
    }

    #[test]
    fn name_collisions_never_change_display_names_or_overwrite_workspace_entries() {
        let (tmp, dir) = fixture();
        let root = tmp.path();
        let files = [dir.join(ORIGINAL)];
        fs::write(root.join("Vase.v2"), b"keep").unwrap();
        fs::create_dir(root.join("Vase.v2 (2)")).unwrap();
        for (name, folder) in [
            ("Vase.v2", "Vase.v2 (3)"),
            ("fILAMENTS", "fILAMENTS (2)"),
            ("2025.Vase", "2025.Vase"),
            ("汽车举升机 – 比例 1:64", "汽车举升机 – 比例 1：64"),
            ("汽车举升机 – 比例 1：64", "汽车举升机 – 比例 1：64 (2)"),
        ] {
            let imported = import_model(root, name, "", &files).unwrap();
            assert_eq!(imported.name, name);
            assert_eq!(imported.dir, folder);
            assert!(Uuid::parse_str(&imported.id).is_ok());
        }
        assert_eq!(fs::read(root.join("Vase.v2")).unwrap(), b"keep");
        assert_eq!(fs::read_dir(root.join("Vase.v2 (2)")).unwrap().count(), 0);
        assert!(!root.join("Filaments").exists());
    }

    #[test]
    fn titles_are_mapped_to_one_portable_directory_without_changing_metadata() {
        let (tmp, dir) = fixture();
        let files = [dir.join(ORIGINAL)];
        for (title, folder) in [
            (r#"A/B\C: 3" <D>|*?"#, "A／B＼C： 3＂ ＜D＞｜＊？"),
            ("A／B＼C： 3＂ ＜D＞｜＊？", "A／B＼C： 3＂ ＜D＞｜＊？ (2)"),
            ("../escape", "_..／escape"),
            (r"D:\dir", "D：＼dir"),
            (".hidden", "_.hidden"),
            ("~draft", "_~draft"),
            ("LPT1.stl", "_LPT1.stl"),
            ("con", "_con"),
            ("Vase. .", "Vase"),
            ("A\tB", "A_B"),
        ] {
            let imported = import_model(tmp.path(), title, "", &files).unwrap();
            assert_eq!(imported.name, title);
            assert_eq!(imported.dir, folder);
            assert!(valid_component(folder) && valid_windows_name(folder));
            assert!(tmp.path().join(folder).join("model.yaml").is_file());
        }
    }

    #[test]
    fn long_names_leave_space_for_collision_suffixes() {
        let base = folder_base(&"模型🚀".repeat(90));
        assert_eq!(folder_base(&format!("CON{}x", " ".repeat(255))), "_CON");
        for n in [1, 2, 1234] {
            let folder = folder_name(&base, n);
            assert!(folder.len() <= 255);
            assert!(valid_component(&folder) && valid_windows_name(&folder));
            if n > 1 {
                assert!(folder.ends_with(&format!(" ({n})")));
            }
        }
    }

    #[test]
    fn import_rejects_links_and_invalid_names() {
        let (tmp, dir) = fixture();
        let source = dir.join(ORIGINAL);
        let content = fs::read(&source).unwrap();
        let relative = source.strip_prefix(tmp.path()).unwrap().to_owned();
        assert_eq!(
            import_model(tmp.path(), "test", "", &[relative])
                .unwrap_err()
                .code,
            "INVALID_PATH"
        );
        for name in ["", "   ", ".", "..", " . . . "] {
            let err =
                import_model(tmp.path(), name, "", std::slice::from_ref(&source)).unwrap_err();
            assert_eq!(err.code, "INVALID_ARGUMENT");
        }
        #[cfg(windows)]
        for name in ["NUL.3mf", "file.3mf:stream.3mf", "COM1.3mf", "x?.3mf"] {
            let err = import_model(tmp.path(), "test", "", &[dir.join(name)]).unwrap_err();
            assert_eq!(err.code, "INVALID_PATH");
        }
        let linked = dir.join("alias.3mf");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&source, &linked).unwrap();
        #[cfg(windows)]
        if let Err(e) = std::os::windows::fs::symlink_file(&source, &linked) {
            // Some Windows hosts disable symlink creation for non-admin users.
            if e.raw_os_error() == Some(1314) {
                return;
            }
            panic!("{e}");
        }
        assert!(import_model(tmp.path(), "test", "", &[linked]).is_err());
        assert_eq!(fs::read(source).unwrap(), content);
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
    }
}
