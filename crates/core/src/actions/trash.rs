//! Only a working project explicitly selected in the desktop app can be recycled.
use super::{Document, action_file, check_revision, ensure_writable, model_dir, revision_conflict};
use crate::index::indexed;
use crate::lock::{lock_library, valid_relative};
use crate::platform::fs::{Directory, Kind, file_info, stat};
use crate::scan::{file_group, scan};
use crate::{AppError, Model, Result, details};
use serde::Deserialize;
use serde_yaml::Value;
use std::{io, path::Path};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrashRequest {
    pub path: String,
    pub revision: String,
    pub modified: String,
    pub size: u64,
}

fn changed() -> AppError {
    AppError::new(
        "FILE_CHANGED",
        "The working file changed. Reopen its details and check the file before trying again.",
        "工作文件已变化，请重新打开文件详情，核对后再操作。",
    )
}

fn clear_references(dir: &Directory, model: &Model, path: &str) -> Result<()> {
    let mut doc = Document::read(dir, model)?;
    let mut changed = false;
    for key in ["preferred", "cover"] {
        if doc.fields.get(key).and_then(Value::as_str) == Some(path) {
            doc.fields.insert(key.into(), "".into());
            changed = true;
        }
    }
    if let Some(rows) = doc.fields.get_mut("files").and_then(Value::as_sequence_mut) {
        // Forge3D writes flow lists. Preserve the structure and annotations
        // of handwritten block lists, as well as any custom per-file fields.
        let flow = doc
            .original
            .as_deref()
            .and_then(|b| std::str::from_utf8(b).ok())
            .and_then(|s| s.parse::<yaml_edit::YamlFile>().ok())
            .and_then(|yaml| yaml.ensure_document().get_sequence("files"))
            .is_some_and(|list| list.is_flow_style());
        rows.retain_mut(|row| {
            if row["path"].as_str() != Some(path) {
                return true;
            }
            if flow
                && row.as_mapping().is_some_and(|m| {
                    m.keys()
                        .all(|k| matches!(k.as_str(), Some("path" | "forked_from" | "notes")))
                })
            {
                changed = true;
                return false;
            }
            for key in ["forked_from", "notes"] {
                if let Some(value) = row.get_mut(key) {
                    changed = true;
                    *value = "".into();
                }
            }
            true
        });
    }
    if changed {
        doc.save(dir, model)?;
    }
    Ok(())
}

pub fn trash(root: &Path, id: &str, request: TrashRequest) -> Result<Vec<AppError>> {
    trash_with(root, id, request, crate::platform::trash)
}

fn trash_with(
    root: &Path,
    id: &str,
    request: TrashRequest,
    recycle: impl FnOnce(&Path, &Directory) -> Result<()>,
) -> Result<Vec<AppError>> {
    let path = &request.path;
    if !valid_relative(path) || file_group(path) != "working" {
        return Err(AppError::new(
            "INVALID_PATH",
            "Only working 3MF files can be moved to the trash.",
            "只能删除工作目录中的 3MF 文件。",
        ));
    }
    let _lock = lock_library(root)?;
    let model = details(root, id)?;
    ensure_writable(&model)?;
    if request.revision != model.revision {
        return Err(revision_conflict(&model));
    }
    let dir = model_dir(root, &model)?;
    let target = action_file(&dir, &model, path)?;
    let entry = target.entry;
    if entry.group != "working" || entry.size != request.size || entry.modified != request.modified
    {
        return Err(changed());
    }
    let info = file_info(&target.file)?;
    if info.links != 1 {
        return Err(AppError::new(
            "INVALID_PATH",
            "This working file has hard links. Check it in the file manager.",
            "该工作文件有硬链接，请在文件管理器中检查。",
        ));
    }
    let mut full = std::path::absolute(root)?.join(&model.dir);
    full.extend(path.split('/'));
    let parent = &target.parent;
    let name = path.rsplit('/').next().unwrap();
    check_revision(&dir, &model)?;
    let current = stat(parent, name)?;
    if current.kind != Kind::RegularFile
        || current.id != info.id
        || current.size != request.size
        || !chrono::DateTime::parse_from_rfc3339(&request.modified).is_ok_and(|time| {
            time.timestamp() == current.seconds && time.timestamp_subsec_nanos() == current.nanos
        })
    {
        return Err(changed());
    }
    recycle(&full, parent)?;
    // Some shell operations can return success after a cancellation. Never
    // clear metadata unless the original name is actually gone.
    match stat(parent, name) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Ok(file) if file.id == info.id => {
            return Err(AppError::new(
                "TRASH_FAILED",
                "The working file is still in place. Check file permissions and try again.",
                "工作文件仍在原处，请检查文件权限后重试。",
            ));
        }
        _ => return Err(changed()),
    }

    // From here on, reporting a retryable error could put a new file at risk.
    let mut warnings = Vec::new();
    if let Err(err) = clear_references(&dir, &model, path) {
        warnings.push(AppError::new(
            "METADATA_CONFLICT",
            format!(
                "File moved. Check model.yaml because its references could not be updated. {err}"
            ),
            format!(
                "文件已移走，但关联信息更新失败，请检查 model.yaml。{}",
                err.zh_message
            ),
        ));
    }
    if let Err(err) = scan(root, indexed(root)) {
        warnings.push(AppError::new(
            "REFRESH_FAILED",
            format!("File moved. Refresh the index. {err}"),
            format!("文件已移走，请刷新索引。{}", err.zh_message),
        ));
    }
    Ok(warnings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::tests::{ID, ORIGINAL, fixture, model_yaml};
    use crate::metadata::parse_model_metadata;
    use std::fs;

    fn select(root: &Path, path: &str) -> TrashRequest {
        let model = details(root, ID).unwrap();
        let file = model.find(path).unwrap();
        TrashRequest {
            path: path.into(),
            modified: file.modified.clone(),
            size: file.size,
            revision: model.revision,
        }
    }

    fn refuse(_: &Path, _: &Directory) -> Result<()> {
        panic!("unexpected handoff to system trash");
    }

    #[test]
    fn recycle_only_the_selected_copy_and_keep_descendants() {
        for folder in ["working/versions", "X2D"] {
            let (tmp, dir) = fixture();
            let root = tmp.path();
            let path = format!("{folder}/配色 + 1.3mf");
            let sibling = format!("{folder}/next.3mf");
            fs::create_dir_all(dir.join(folder)).unwrap();
            let bytes = fs::read(dir.join(ORIGINAL)).unwrap();
            fs::write(dir.join(&path), &bytes).unwrap();
            fs::write(dir.join(&sibling), &bytes).unwrap();
            let yaml = format!(
                "# keep\nid: {ID}\nname: My model\npreferred: {path}\ncover: {path}\nfiles:\n  - path: {path} # my note\n    custom: keep\n    forked_from: {ORIGINAL}\n    notes: first version\n  - path: {sibling}\n    forked_from: {path}\n    notes: next version\nextra: true\n"
            );
            let metadata = dir.join("model.yaml");
            fs::write(&metadata, yaml).unwrap();
            scan(root, true).unwrap();
            let request = select(root, &path);
            let trash = root.join("recycled");
            let warnings = trash_with(root, ID, request, |file, _| {
                assert_eq!(file, dir.join(&path));
                fs::rename(file, &trash)?;
                Ok(())
            })
            .unwrap();
            assert!(warnings.is_empty(), "{warnings:?}");
            assert_eq!(fs::read(trash).unwrap(), bytes);
            assert_eq!(fs::read(dir.join(ORIGINAL)).unwrap(), bytes);
            assert_eq!(fs::read(dir.join(&sibling)).unwrap(), bytes);
            let m = details(root, ID).unwrap();
            assert!(m.find(&path).is_err());
            assert!(m.preferred.is_empty() && m.cover.is_empty());
            assert_eq!(m.find(&sibling).unwrap().forked_from, path);
            assert_eq!(m.find(&sibling).unwrap().notes, "next version");
            let saved = fs::read_to_string(&metadata).unwrap();
            assert!(saved.contains("# my note") && saved.contains("# keep"));
            let doc = parse_model_metadata(saved.as_bytes()).unwrap();
            assert_eq!(doc["files"][0]["custom"], "keep");
            assert_eq!(doc["files"][0]["forked_from"], "");
            assert_eq!(doc["files"][0]["notes"], "");
            assert_eq!(doc["extra"], true);
        }
    }

    #[test]
    fn clears_generated_fork_origin_without_modifying_metadata_for_external_copies() {
        let (tmp, dir) = fixture();
        let root = tmp.path();
        let path = "working/test.3mf";
        let recycle = |file: &Path, _: &Directory| {
            fs::rename(file, root.join("recycled"))?;
            Ok(())
        };
        fs::create_dir(dir.join("working")).unwrap();
        fs::copy(dir.join(ORIGINAL), dir.join(path)).unwrap();
        trash_with(root, ID, select(root, path), recycle).unwrap();
        assert_eq!(
            fs::read_to_string(dir.join("model.yaml")).unwrap(),
            model_yaml("")
        );
        fs::rename(root.join("recycled"), root.join("first")).unwrap();
        crate::actions::fork(
            root,
            ID,
            crate::ForkRequest {
                source: ORIGINAL.into(),
                target: path.into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(
            !details(root, ID)
                .unwrap()
                .find(path)
                .unwrap()
                .forked_from
                .is_empty()
        );
        let revision = details(root, ID).unwrap().revision;
        crate::actions::set_file_notes(root, ID, path, &revision, "first try").unwrap();
        let warnings = trash_with(root, ID, select(root, path), recycle).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let saved = fs::read_to_string(dir.join("model.yaml")).unwrap();
        assert!(!saved.contains(path), "{saved}");
    }

    #[test]
    fn protects_originals_links_and_external_changes() {
        let (tmp, dir) = fixture();
        let root = tmp.path();
        let path = "working/copy.3mf";
        fs::create_dir(dir.join("working")).unwrap();
        fs::copy(dir.join(ORIGINAL), dir.join(path)).unwrap();
        for invalid in [
            ORIGINAL,
            "originals/a.3mf",
            "other/a.3mf",
            "working/a.mp4",
            "working/../originals/a.3mf",
            "working/.hidden.3mf",
            "working//x.3mf",
            "/working/x.3mf",
        ] {
            let mut request = select(root, path);
            request.path = invalid.into();
            assert_eq!(
                trash_with(root, ID, request, refuse).unwrap_err().code,
                "INVALID_PATH"
            );
        }
        let stale = select(root, path);
        fs::write(dir.join(path), "saved from slicer").unwrap();
        assert_eq!(
            trash_with(root, ID, stale, refuse).unwrap_err().code,
            "FILE_CHANGED"
        );
        let stale = select(root, path);
        fs::write(dir.join("model.yaml"), model_yaml("favorite: true\n")).unwrap();
        assert_eq!(
            trash_with(root, ID, stale, refuse).unwrap_err().code,
            "METADATA_CONFLICT"
        );
        fs::hard_link(dir.join(ORIGINAL), dir.join("working/link.3mf")).unwrap();
        let linked = select(root, "working/link.3mf");
        assert_eq!(
            trash_with(root, ID, linked, refuse).unwrap_err().code,
            "INVALID_PATH"
        );
        #[cfg(unix)]
        {
            let stale = select(root, path);
            fs::rename(dir.join("working"), dir.join("elsewhere")).unwrap();
            std::os::unix::fs::symlink(dir.join("elsewhere"), dir.join("working")).unwrap();
            assert!(trash_with(root, ID, stale, refuse).is_err());
        }
        assert!(dir.join(ORIGINAL).is_file() && dir.join(path).is_file());
    }

    #[test]
    fn cancellation_and_failure_leave_the_file_and_preferences_untouched() {
        let (tmp, dir) = fixture();
        let root = tmp.path();
        let path = "working/copy.3mf";
        fs::create_dir(dir.join("working")).unwrap();
        fs::copy(dir.join(ORIGINAL), dir.join(path)).unwrap();
        let yaml = format!("id: {ID}\npreferred: {path}\n");
        fs::write(dir.join("model.yaml"), &yaml).unwrap();
        for fail in [false, true] {
            let error = trash_with(root, ID, select(root, path), |_, _| {
                if fail {
                    Err(AppError::new("TRASH_FAILED", "Failed", "失败"))
                } else {
                    Ok(())
                }
            })
            .unwrap_err();
            assert_eq!(error.code, "TRASH_FAILED");
            assert!(dir.join(path).is_file());
            assert_eq!(fs::read_to_string(dir.join("model.yaml")).unwrap(), yaml);
        }
        // If a concurrent editor updates YAML during the OS handoff, don't
        // overwrite it or ask the caller to repeat an already completed move.
        let warnings = trash_with(root, ID, select(root, path), |file, _| {
            fs::rename(file, root.join("recycled"))?;
            fs::write(dir.join("model.yaml"), model_yaml("name: External\n"))?;
            Ok(())
        })
        .unwrap();
        assert_eq!(warnings[0].code, "METADATA_CONFLICT");
        assert_eq!(
            fs::read_to_string(dir.join("model.yaml")).unwrap(),
            model_yaml("name: External\n")
        );
        assert!(!dir.join(path).exists());
    }
}
