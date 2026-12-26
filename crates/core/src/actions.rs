use crate::index::indexed;
use crate::lock::{copy_checked, exists, lock_library, publish, valid_relative, work_dir};
use crate::metadata::{
    child_dir, child_file, model_uuid, open_below, open_dir, parse_model_metadata, read_metadata,
    yaml_revision,
};
use crate::platform::fs::{Directory, file_info};
use crate::scan::scan;
use crate::{AppError, FileEntry, ForkRequest, ForkResult, Model, Patch, Result, Slicer, details};
use serde_yaml::{Mapping, Value};
use std::fs::File;
use std::io;
use std::path::Path;

mod trash;
pub use trash::{TrashRequest, trash};

pub(crate) fn check_url(value: &str) -> Result<()> {
    if value.is_empty()
        || (value.contains("://")
            && url::Url::parse(value)
                .is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host()))
    {
        Ok(())
    } else {
        Err(AppError::new(
            "INVALID_URL",
            "Enter a complete HTTP or HTTPS source URL.",
            "请输入完整的 http 或 https 来源链接",
        ))
    }
}

fn model_dir(root: &Path, m: &Model) -> Result<Directory> {
    let dir = open_dir(root, &m.dir).map_err(|_| {
        AppError::new(
            "INVALID_PATH",
            format!("Invalid model folder {}.", m.dir),
            format!("模型目录无效 {}", m.dir),
        )
    })?;
    // The scan may have read this UUID before another model took its place.
    check_revision(&dir, m)?;
    Ok(dir)
}

pub(crate) fn refresh_model(root: &Path, id: &str) -> Result<Model> {
    match scan(root, indexed(root)) {
        Ok(lib) => {
            let mut m = lib.find(id)?.clone();
            m.warnings.extend(lib.warnings);
            m.zh_warnings.extend(lib.zh_warnings);
            Ok(m)
        }
        Err(err) => {
            // A database failure must not make an already committed change look retryable.
            let mut m = details(root, id).map_err(|e| {
                AppError::new(
                    "REFRESH_FAILED",
                    format!("Changes saved. Reload failed. Refresh to retry. {e}"),
                    format!("已保存，重新加载失败，请刷新。{}", e.zh_message),
                )
            })?;
            m.warn(
                format!("Changes saved. Refresh the index. {err}"),
                format!("已保存，索引待刷新。{}", err.zh_message),
            );
            Ok(m)
        }
    }
}

struct ActionFile<'a> {
    entry: &'a FileEntry,
    file: File,
    // Keep the checked parent pinned until the copy or handoff is complete.
    parent: Directory,
}

fn action_file<'a>(dir: &Directory, m: &'a Model, path: &str) -> Result<ActionFile<'a>> {
    let invalid = || {
        AppError::new(
            "INVALID_PATH",
            format!("Choose a regular file within the model folder. {path}"),
            format!("请选择模型目录内的普通文件 {path}"),
        )
    };
    if !valid_relative(path) {
        return Err(invalid());
    }
    let open = || -> io::Result<(Directory, File)> {
        let mut parts = path.split('/');
        let name = parts.next_back().ok_or(io::ErrorKind::InvalidInput)?;
        let mut parent = dir.try_clone()?;
        for part in parts {
            parent = child_dir(&parent, part)?;
        }
        let file = child_file(&parent, name)?;
        Ok((parent, file))
    };
    let (parent, file) = open().map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            AppError::new(
                "NOT_FOUND",
                format!("Could not find {path}."),
                format!("找不到文件 {path}"),
            )
        } else {
            invalid()
        }
    })?;
    if !file.metadata()?.is_file() {
        return Err(invalid());
    }
    Ok(ActionFile {
        entry: m.find(path)?,
        file,
        parent,
    })
}

fn target_conflict(dir: &Directory, target: &str) -> AppError {
    let mut e = AppError::new(
        "TARGET_EXISTS",
        format!("A file already exists at {target}."),
        format!("文件已存在 {target}"),
    );
    let (sub, name) = target
        .rsplit_once('/')
        .expect("validated working file path");
    let stem = &name[..name.len() - 4];
    for n in 2..=10000 {
        let alternative = format!("{stem} ({n}).3mf");
        match exists(dir, &alternative) {
            Ok(true) => continue,
            Ok(false) => e.suggestion = format!("{sub}/{alternative}"),
            Err(_) => (),
        }
        break;
    }
    e
}

fn publish_fork(root: &Path, dir: &Directory, m: &Model, r: &ForkRequest) -> Result<()> {
    let mut source = action_file(dir, m, &r.source)?;
    if !source.entry.project() {
        return Err(AppError::new(
            "INVALID_PATH",
            "Choose a 3MF project.",
            "请选择一个 3MF 工程",
        ));
    }
    let (sub, name) = r
        .target
        .rsplit_once('/')
        .expect("validated working file path");
    let dest = work_dir(dir, sub)?;
    if exists(&dest, name)? {
        return Err(target_conflict(&dest, &r.target));
    }
    copy_checked(&mut source.file, &dest, name, || {
        // Resolve both the model and source again before publishing a large copy.
        let current = model_dir(root, m).map_err(io::Error::other)?;
        open_below(current, &r.source)
    })
    .map_err(|err| {
        if err.code == "TARGET_EXISTS" {
            target_conflict(&dest, &r.target)
        } else {
            err
        }
    })
}

fn commit_fork(root: &Path, id: &str, r: ForkRequest) -> Result<ForkResult> {
    let _lock = lock_library(root)?;
    let m = details(root, id)?;
    let model = model_dir(root, &m)?;
    ensure_writable(&m)?;
    publish_fork(root, &model, &m, &r)?;

    // From here on, the file exists. Always return its path, even when the
    // index, origin record or external app fails. Never repeat the copy.
    let mut result = ForkResult {
        created: true,
        path: r.target,
        forked_from: r.source,
        after_status: r.after,
        ..Default::default()
    };
    if let Err(e) = record_fork(&model, &m, &result) {
        result.warn(
            format!("Copy created. Could not save the source. {e}"),
            format!("副本已创建，未能保存来源。{}", e.zh_message),
        );
    }
    match scan(root, indexed(root)) {
        Ok(lib) => {
            result.warnings.extend(lib.warnings);
            result.zh_warnings.extend(lib.zh_warnings);
        }
        Err(e) => result.warn(
            format!("Copy created. Refresh the index. {e}"),
            format!("副本已创建，索引待刷新。{}", e.zh_message),
        ),
    }
    Ok(result)
}

pub fn fork(root: &Path, id: &str, r: ForkRequest) -> Result<ForkResult> {
    fork_with(root, id, r, crate::platform::launch)
}

fn fork_with(
    root: &Path,
    id: &str,
    mut r: ForkRequest,
    open: impl FnOnce(&Path, Launch) -> Result<()>,
) -> Result<ForkResult> {
    if r.after.is_empty() {
        r.after = "none".into();
    }
    if !matches!(r.after.as_str(), "none" | "open" | "reveal") {
        return Err(AppError::new(
            "INVALID_ACTION",
            "Choose open, reveal, or none.",
            "请选择 open、reveal 或 none",
        ));
    }
    if !valid_relative(&r.target)
        || !(r.target.starts_with("working/") || r.target.starts_with("X2D/"))
        || !Path::new(&r.target)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("3mf"))
        || r.source == r.target
    {
        return Err(AppError::new(
            "INVALID_PATH",
            "Choose a new 3MF filename in working/.",
            "请在 working/ 目录中为副本指定新的 3MF 文件名。",
        ));
    }
    let slicer = r.slicer;
    let mut result = commit_fork(root, id, r)?;
    if result.after_status != "none"
        && let Err(e) = launch_with(root, id, &result.path, &result.after_status, slicer, open)
    {
        result.after_status = "failed".into();
        result.warn(
            format!("Copy created. {e}"),
            format!("副本已创建。{}", e.zh_message),
        );
    }
    Ok(result)
}

pub fn launch(root: &Path, id: &str, path: &str, action: &str, slicer: Slicer) -> Result<()> {
    launch_with(root, id, path, action, slicer, crate::platform::launch)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Launch {
    Open(Slicer),
    RevealFile,
    RevealFolder,
}

fn launch_with(
    root: &Path,
    id: &str,
    path: &str,
    action: &str,
    slicer: Slicer,
    open: impl FnOnce(&Path, Launch) -> Result<()>,
) -> Result<()> {
    if !matches!(action, "open" | "reveal") {
        return Err(AppError::new(
            "INVALID_ACTION",
            "Choose open or reveal.",
            "请选择 open 或 reveal",
        ));
    }
    let m = details(root, id)?;
    let dir = model_dir(root, &m)?;
    let preferred = action == "open" && path.is_empty();
    let path = if preferred {
        m.preferred.as_str()
    } else {
        path
    };
    let mut full = std::path::absolute(root)?.join(&m.dir);
    if path.is_empty() && !preferred {
        return open(&full, Launch::RevealFolder);
    }
    let target = action_file(&dir, &m, path);
    if preferred && !matches!(&target, Ok(f) if f.entry.group == "working") {
        return Err(AppError::new(
            "NO_PREFERRED_FILE",
            "Choose a valid preferred working file first.",
            "请先选择一个有效的推荐工作文件",
        ));
    }
    let target = target?;
    full.extend(path.split('/'));
    if action == "reveal" {
        return open(&full, Launch::RevealFile);
    }
    if target.entry.group != "working" {
        return Err(AppError::new(
            "INVALID_PATH",
            "Only working files can be edited. Create a copy first.",
            "只能编辑工作文件，请先创建副本",
        ));
    }
    if file_info(&target.file)?.links > 1 {
        return Err(AppError::new(
            "INVALID_PATH",
            "The file has hard links. Create an independent copy first.",
            "文件有硬链接，请先创建独立副本",
        ));
    }
    open(&full, Launch::Open(slicer))
}

pub(crate) fn ensure_writable(m: &Model) -> Result<()> {
    if m.read_only || model_uuid(&m.id).is_none() {
        return Err(AppError::new(
            "METADATA_CONFLICT",
            format!(
                "Fix invalid metadata or conflicting identifiers in {}/model.yaml and try again.",
                m.dir
            ),
            format!("{}/model.yaml 存在错误或标识冲突，请修复后重试", m.dir),
        ));
    }
    Ok(())
}

fn revision_conflict(m: &Model) -> AppError {
    AppError::new(
        "METADATA_CONFLICT",
        format!("The file {}/model.yaml changed. Reload it first.", m.dir),
        format!("{}/model.yaml 已变化，请重新加载", m.dir),
    )
}

pub(crate) fn check_revision(dir: &Directory, m: &Model) -> Result<Option<Vec<u8>>> {
    let bytes = read_metadata(dir, "model.yaml", 1 << 20)?;
    if yaml_revision(bytes.as_deref()) != m.revision {
        return Err(revision_conflict(m));
    }
    Ok(bytes)
}

#[derive(Default)]
pub(crate) struct Document {
    original: Option<Vec<u8>>,
    pub fields: Mapping,
}

fn invalid_yaml() -> AppError {
    AppError::new(
        "INVALID_METADATA",
        "Could not safely update model.yaml. The original is intact.",
        "无法安全更新 model.yaml，已保留原文。",
    )
}

fn edit_value(value: &Value) -> Result<yaml_edit::YamlNode> {
    format!("value: {}\n", serde_json::to_string(value)?)
        .parse::<yaml_edit::Document>()
        .map_err(|_| invalid_yaml())?
        .get("value")
        .ok_or_else(invalid_yaml)
}

impl Document {
    fn read(dir: &Directory, m: &Model) -> Result<Self> {
        ensure_writable(m)?;
        let original = check_revision(dir, m)?;
        let fields = original
            .as_deref()
            .map(parse_model_metadata)
            .transpose()?
            .unwrap_or_default();
        Ok(Self { original, fields })
    }

    // A working file has one metadata row, whether it came from Fork or Save As.
    fn file_mut(&mut self, path: &str) -> Result<&mut Mapping> {
        let value = self.fields.entry("files".into()).or_insert(Value::Null);
        if value.is_null() {
            *value = Value::Sequence(Vec::new());
        }
        let files = value.as_sequence_mut().ok_or_else(invalid_yaml)?;
        let index = files
            .iter()
            .rposition(|row| row["path"].as_str() == Some(path));
        let index = index.unwrap_or_else(|| {
            let mut entry = Mapping::new();
            entry.insert("path".into(), path.into());
            files.push(entry.into());
            files.len() - 1
        });
        files[index].as_mapping_mut().ok_or_else(invalid_yaml)
    }

    // Editing the syntax tree keeps comments, order and unknown fields. Reparse
    // the result with the scanner and verify every field before publishing.
    fn render(&self) -> Result<String> {
        let old = self
            .original
            .as_deref()
            .map(parse_model_metadata)
            .transpose()?
            .unwrap_or_default();
        let text = std::str::from_utf8(self.original.as_deref().unwrap_or_default())
            .map_err(|_| invalid_yaml())?;
        let yaml = text
            .parse::<yaml_edit::YamlFile>()
            .map_err(|_| invalid_yaml())?;
        let doc = yaml.ensure_document();
        let mut additions = Vec::new();
        for (key, value) in &self.fields {
            if old.get(key) == Some(value) {
                continue;
            }
            let key = key.as_str().ok_or_else(invalid_yaml)?;
            // Update only the changed fields of handwritten block lists,
            // preserving custom fields and annotations on other lines.
            if let Some(list) = doc.get_sequence(key).filter(|seq| !seq.is_flow_style()) {
                if key == "files" {
                    let rows = value.as_sequence().ok_or_else(invalid_yaml)?;
                    for (index, row) in rows.iter().enumerate() {
                        if old[key].get(index) == Some(row) {
                            continue;
                        }
                        if let Some(item) = list.get(index) {
                            let entry = item.as_mapping().ok_or_else(invalid_yaml)?;
                            for field in ["forked_from", "notes"] {
                                let Some(value) = row.get(field) else {
                                    continue;
                                };
                                match old[key][index].get(field) {
                                    Some(before) if before == value => (),
                                    Some(_) => entry.set(field, edit_value(value)?),
                                    None => {
                                        let pair =
                                            format!("{field}: {}", serde_json::to_string(value)?);
                                        additions.push((entry.clone(), pair));
                                    }
                                }
                            }
                        } else {
                            list.push(edit_value(row)?);
                        }
                    }
                    continue;
                }
                // A block-style list owns its surrounding newlines. Replace
                // the entire pair when switching between block and flow style.
                doc.remove(key);
            }
            // Use flow syntax for arrays and quote strings explicitly so
            // "034", "null", filenames, and multiline notes remain strings.
            doc.set(key, edit_value(value)?);
        }
        // yaml-edit includes the next list item's indentation in a block
        // mapping. Appending there would shift its dash to column zero.
        // Insert new fields inside the row, in reverse source order.
        let mut rendered = yaml.to_string();
        for (entry, pair) in additions.into_iter().rev() {
            let range = entry.byte_range();
            if entry.is_flow_style() {
                rendered.insert_str(range.start as usize + 1, &format!("{pair}, "));
            } else {
                let end = rendered[..range.end as usize].trim_end().len();
                let indent = " ".repeat(entry.start_position(&rendered).column - 1);
                rendered.insert_str(end, &format!("\n{indent}{pair}"));
            }
        }
        Ok(rendered)
    }

    pub fn save(mut self, dir: &Directory, m: &Model) -> Result<()> {
        self.fields
            .entry("schema_version".into())
            .or_insert(1.into());
        ensure_writable(m)?;
        if self.original.is_none() {
            self.fields.insert("id".into(), m.id.clone().into());
        } else if self
            .fields
            .get("id")
            .and_then(Value::as_str)
            .and_then(model_uuid)
            != model_uuid(&m.id)
        {
            return Err(revision_conflict(m));
        }
        let content = self.render()?;
        if content.len() > 1 << 20 {
            return Err(AppError::new(
                "INVALID_METADATA",
                "The size of model.yaml exceeds 1 MiB. Changes were not saved.",
                "model.yaml 超过 1 MiB，未写入",
            ));
        }
        if parse_model_metadata(content.as_bytes())? != self.fields {
            return Err(invalid_yaml());
        }
        publish(
            dir,
            "model.yaml",
            content.as_bytes(),
            self.original.is_some(),
            |_| check_revision(dir, m).map(|_| ()),
        )
        .map_err(|e| {
            if e.code == "TARGET_EXISTS" {
                revision_conflict(m)
            } else {
                e
            }
        })
    }
}

fn record_fork(dir: &Directory, m: &Model, result: &ForkResult) -> Result<()> {
    let mut doc = Document::read(dir, m)?;
    let row = doc.file_mut(&result.path)?;
    row.insert("forked_from".into(), result.forked_from.clone().into());
    // An external deletion may have left metadata at the new copy's path.
    if let Some(notes) = row.get_mut("notes") {
        *notes = "".into();
    }
    doc.save(dir, m)
}

pub fn set_file_notes(
    root: &Path,
    id: &str,
    path: &str,
    revision: &str,
    notes: &str,
) -> Result<Model> {
    let _lock = lock_library(root)?;
    let m = details(root, id)?;
    if revision != m.revision {
        return Err(revision_conflict(&m));
    }
    let dir = model_dir(root, &m)?;
    let mut doc = Document::read(&dir, &m)?;
    let target = action_file(&dir, &m, path)?;
    if target.entry.group != "working" {
        return Err(AppError::new(
            "INVALID_PATH",
            "File notes are only available for working 3MF files.",
            "只能为 3MF 工作文件添加修改备注。",
        ));
    }
    if notes == target.entry.notes {
        return Ok(m);
    }
    doc.file_mut(path)?.insert("notes".into(), notes.into());
    doc.save(&dir, &m)?;
    refresh_model(root, id)
}

pub fn update(root: &Path, id: &str, p: Patch) -> Result<Model> {
    let _lock = lock_library(root)?;
    let m = details(root, id)?;
    if p.revision != m.revision {
        return Err(revision_conflict(&m));
    }
    let dir = model_dir(root, &m)?;
    let mut doc = Document::read(&dir, &m)?;
    if let Some(link) = &p.url {
        check_url(link)?;
    }
    if let Some(path) = p.preferred.as_deref().filter(|p| !p.is_empty()) {
        let file = action_file(&dir, &m, path)?;
        if file.entry.group != "working" {
            return Err(AppError::new(
                "INVALID_PATH",
                "The preferred file must be a working file.",
                "只能推荐工作文件",
            ));
        }
    }
    if let Some(path) = p.cover.as_deref().filter(|p| !p.is_empty()) {
        let file = action_file(&dir, &m, path)?;
        if file.entry.group != "image" && !file.entry.project() {
            return Err(AppError::new(
                "INVALID_PATH",
                "Choose an image or a project for the cover.",
                "封面应选择图片或工程",
            ));
        }
    }
    let changes = serde_yaml::to_value(p)?;
    let mut changed = false;
    for (key, value) in changes.as_mapping().ok_or_else(invalid_yaml)? {
        if key != "revision" && !value.is_null() && doc.fields.get(key) != Some(value) {
            doc.fields.insert(key.clone(), value.clone());
            changed = true;
        }
    }
    if !changed {
        return Ok(m);
    }
    doc.save(&dir, &m)?;
    refresh_model(root, id)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;
    #[cfg(unix)]
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::path::PathBuf;
    use tempfile::{TempDir, tempdir};
    use zip::{ZipWriter, write::SimpleFileOptions};

    pub const ID: &str = "772fad1a-9398-4a2d-8ad7-46eb6d394274";
    pub fn model_yaml(fields: &str) -> String {
        format!("id: {ID}\n{fields}")
    }

    pub const ORIGINAL: &str = "Stormbreaker + V2.3MF";
    pub fn fixture() -> (TempDir, PathBuf) {
        let tmp = tempdir().unwrap();
        let dir = tmp.path().join(if cfg!(windows) {
            "暴风战斧"
        } else {
            "暴风战斧 "
        });
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("model.yaml"), model_yaml("")).unwrap();
        let mut zip = ZipWriter::new(File::create(dir.join(ORIGINAL)).unwrap());
        zip.start_file("3D/3dmodel.model", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"<model><resources/></model>").unwrap();
        zip.finish().unwrap();
        (tmp, dir)
    }

    fn request(target: &str) -> ForkRequest {
        ForkRequest {
            source: ORIGINAL.into(),
            target: target.into(),
            ..Default::default()
        }
    }

    #[test]
    fn fork_follows_the_uuid_after_a_directory_rename() {
        let (tmp, dir) = fixture();
        let root = tmp.path();
        let renamed = root.join("2025.模型 v2");
        fs::rename(&dir, &renamed).unwrap();
        let yaml = renamed.join("model.yaml");
        let id = ID.to_uppercase();
        fs::write(&yaml, format!("id: {id}\n")).unwrap();
        let target = "working/copy.3mf";
        for key in ["034", "2025.模型 v2"] {
            assert_eq!(
                fork(root, key, request(target)).unwrap_err().code,
                "INVALID_ARGUMENT"
            );
        }
        fork(root, ID, request(target)).unwrap();
        let saved = parse_model_metadata(&fs::read(yaml).unwrap()).unwrap();
        assert_eq!(saved["id"], id);
        assert!(!saved.contains_key("number"));
        assert_eq!(
            fs::read(renamed.join(target)).unwrap(),
            fs::read(renamed.join(ORIGINAL)).unwrap()
        );
    }

    #[test]
    fn stale_model_is_rejected_on_open_and_before_publishing_a_fork() {
        let (tmp, dir) = fixture();
        let root = tmp.path();
        let scanned = details(root, ID).unwrap();
        let opened = model_dir(root, &scanned).unwrap();
        let yaml = format!("id: {}\n", uuid::Uuid::new_v4());
        fs::write(dir.join("model.yaml"), &yaml).unwrap();

        assert!(matches!(model_dir(root, &scanned), Err(e) if e.code == "METADATA_CONFLICT"));
        // Even a matching source file and an already checked handle are insufficient.
        let req = request("working/copy.3mf");
        assert_eq!(
            publish_fork(root, &opened, &scanned, &req)
                .unwrap_err()
                .code,
            "SOURCE_CHANGED"
        );
        assert_eq!(fs::read_dir(dir.join("working")).unwrap().count(), 0);
        assert_eq!(fs::read_to_string(dir.join("model.yaml")).unwrap(), yaml);
    }

    #[test]
    fn a_missing_or_invalid_uuid_cannot_be_replaced_by_editing() {
        let (tmp, dir) = fixture();
        let yaml = dir.join("model.yaml");
        for contents in [
            "name: Old\n",
            "id: broken\n",
            "id: 00000000-0000-0000-0000-000000000000\n",
        ] {
            fs::write(&yaml, contents).unwrap();
            let patch = Patch {
                revision: yaml_revision(Some(contents.as_bytes())),
                favorite: Some(true),
                ..Default::default()
            };
            assert_eq!(update(tmp.path(), ID, patch).unwrap_err().code, "NOT_FOUND");
            assert_eq!(fs::read_to_string(&yaml).unwrap(), contents);
        }
    }

    fn deny_open(_: &Path, _: Launch) -> Result<()> {
        panic!("unexpected GUI invocation")
    }

    #[test]
    fn workflow() {
        let (tmp, dir) = fixture();
        let root = tmp.path();
        for slicer in [Slicer::Bambu, Slicer::Orca] {
            for (path, code) in [(ORIGINAL, "INVALID_PATH"), ("", "NO_PREFERRED_FILE")] {
                assert_eq!(
                    launch_with(root, ID, path, "open", slicer, deny_open)
                        .unwrap_err()
                        .code,
                    code
                );
            }
        }
        let mut req = request("working/50% 圆钝 + PETG.3mf");
        req.after = "reveal".into();
        let target = dir.join(&req.target);
        let before = fs::read(dir.join(ORIGINAL)).unwrap();
        let mut calls = Vec::new();
        let mut capture = |path: &Path, action: Launch| {
            calls.push((action, path.to_path_buf()));
            Ok(())
        };
        let res = fork_with(root, ID, req.clone(), &mut capture).unwrap();
        assert!(res.created && res.warnings.is_empty(), "{res:?}");
        assert_eq!(res.forked_from, ORIGINAL);
        assert_eq!(res.path, req.target);
        assert_eq!(res.after_status, "reveal");
        assert_eq!(fs::read(&target).unwrap(), before);
        let m = details(root, ID).unwrap();
        assert_eq!(m.find(&req.target).unwrap().forked_from, ORIGINAL);
        assert!(m.preferred.is_empty() && !indexed(root));
        assert_ne!(m.revision, "missing");
        assert_eq!(m.id, ID);
        let mut patch = Patch {
            revision: m.revision,
            preferred: Some(ORIGINAL.to_owned()),
            ..Default::default()
        };
        assert_eq!(
            update(root, ID, patch.clone()).unwrap_err().code,
            "INVALID_PATH"
        );
        patch.preferred = Some(req.target.clone());
        update(root, ID, patch.clone()).unwrap();
        launch_with(root, ID, "", "open", Slicer::Bambu, &mut capture).unwrap();
        launch_with(root, ID, "", "open", Slicer::Orca, &mut capture).unwrap();
        assert_eq!(
            update(root, ID, patch).unwrap_err().code,
            "METADATA_CONFLICT"
        );
        let second = ForkRequest {
            source: req.target.clone(),
            ..request("X2D/配色试验.3mf")
        };
        let res = fork_with(root, ID, second.clone(), deny_open).unwrap();
        assert!(res.warnings.is_empty(), "{res:?}");
        let m = details(root, ID).unwrap();
        assert_eq!(m.preferred, req.target);
        assert_eq!(m.find(&second.target).unwrap().forked_from, req.target);
        fs::write(&target, "edited").unwrap();
        assert_eq!(fs::read(dir.join(ORIGINAL)).unwrap(), before);
        assert_eq!(fs::read(dir.join(&second.target)).unwrap(), before);
        fs::rename(&target, dir.join("working/另存.3mf")).unwrap();
        assert_eq!(
            launch_with(root, ID, "", "open", Slicer::Orca, deny_open)
                .unwrap_err()
                .code,
            "NO_PREFERRED_FILE"
        );
        launch_with(root, ID, "", "reveal", Slicer::Bambu, &mut capture).unwrap();
        assert_eq!(
            calls,
            vec![
                (Launch::RevealFile, target.clone()),
                (Launch::Open(Slicer::Bambu), target.clone()),
                (Launch::Open(Slicer::Orca), target),
                (Launch::RevealFolder, dir)
            ]
        );
    }

    #[test]
    fn explicit_clears_preserve_unrelated_model_and_file_metadata() {
        let (tmp, _dir) = fixture();
        let root = tmp.path();
        let path = "working/副本.3mf";
        fork(root, ID, request(path)).unwrap();
        let revision = details(root, ID).unwrap().revision;
        let model = update(
            root,
            ID,
            Patch {
                revision,
                name: Some("别名".into()),
                preferred: Some(path.into()),
                favorite: Some(true),
                tags: Some(vec!["PLA".into()]),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(model.preferred, path);
        assert!(model.favorite);
        assert_eq!(model.tags, ["PLA"]);
        let cleared = update(
            root,
            ID,
            Patch {
                revision: model.revision,
                preferred: Some(String::new()),
                favorite: Some(false),
                tags: Some(Vec::new()),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(cleared.preferred.is_empty() && !cleared.favorite && cleared.tags.is_empty());
        assert_eq!(cleared.name, "别名");
        assert_eq!(cleared.find(path).unwrap().forked_from, ORIGINAL);
    }

    #[test]
    fn attachments_can_be_revealed_but_cannot_be_used_as_projects_or_covers() {
        let (tmp, dir) = fixture();
        let root = tmp.path();
        let path = "assets/装配图.step";
        fs::create_dir(dir.join("assets")).unwrap();
        fs::write(dir.join(path), b"design").unwrap();
        launch_with(root, ID, path, "reveal", Slicer::Bambu, |target, action| {
            assert_eq!(action, Launch::RevealFile);
            assert_eq!(target, dir.join(path));
            Ok(())
        })
        .unwrap();
        for slicer in [Slicer::Bambu, Slicer::Orca] {
            assert_eq!(
                launch_with(root, ID, path, "open", slicer, deny_open)
                    .unwrap_err()
                    .code,
                "INVALID_PATH"
            );
        }
        for req in [
            ForkRequest {
                source: path.into(),
                ..request("working/copied.3mf")
            },
            request(path),
            request("assets/copied.3mf"),
        ] {
            assert_eq!(
                fork_with(root, ID, req, deny_open).unwrap_err().code,
                "INVALID_PATH"
            );
        }
        let revision = details(root, ID).unwrap().revision;
        for (cover, preferred) in [(Some(path.into()), None), (None, Some(path.into()))] {
            let patch = Patch {
                revision: revision.clone(),
                cover,
                preferred,
                ..Default::default()
            };
            assert_eq!(update(root, ID, patch).unwrap_err().code, "INVALID_PATH");
        }
        assert_eq!(fs::read(dir.join(path)).unwrap(), b"design");
        assert_eq!(
            fs::read_to_string(dir.join("model.yaml")).unwrap(),
            model_yaml("")
        );
        assert!(!dir.join("working").exists());
    }

    #[test]
    fn fork_opens_only_the_new_copy_in_the_selected_slicer() {
        let (tmp, dir) = fixture();
        let original = fs::read(dir.join(ORIGINAL)).unwrap();
        let mut r = request("working/双色 + 50%.3mf");
        r.after = "open".into();
        r.slicer = Slicer::Orca;
        let target = dir.join(&r.target);
        let mut opened = None;
        let result = fork_with(tmp.path(), ID, r, |path, action| {
            opened = Some((action, path.to_path_buf()));
            fs::write(path, "edited in OrcaSlicer")?;
            Ok(())
        })
        .unwrap();
        assert_eq!(opened, Some((Launch::Open(Slicer::Orca), target)));
        assert_eq!(result.after_status, "open");
        assert!(result.created && result.warnings.is_empty());
        assert_eq!(fs::read(dir.join(ORIGINAL)).unwrap(), original);
    }

    #[test]
    fn failure_after_publish() {
        let (tmp, dir) = fixture();
        let mut r = request("working/副本.3mf");
        r.after = "open".into();
        let res = fork_with(tmp.path(), ID, r.clone(), |_, action| {
            assert_eq!(action, Launch::Open(Slicer::Bambu));
            Err(AppError::new(
                "LAUNCH_FAILED",
                "Could not start Bambu Studio.",
                "无法启动 Bambu Studio",
            ))
        })
        .unwrap();
        assert!(res.created);
        assert_eq!(res.after_status, "failed");
        assert_eq!(res.warnings.len(), 1);
        assert!(res.localized(true).warnings[0].contains("无法启动"));
        let written = fs::read(dir.join(&r.target)).unwrap();
        let conflict = fork_with(tmp.path(), ID, r.clone(), deny_open).unwrap_err();
        assert_eq!(conflict.code, "TARGET_EXISTS");
        assert_eq!(conflict.suggestion, "working/副本 (2).3mf");
        assert_eq!(fs::read(dir.join(&r.target)).unwrap(), written);
    }

    #[test]
    fn confinement() {
        let (tmp, dir) = fixture();
        for bad in [
            "foo.3mf",
            "originals/test.3mf",
            "/tmp/blocked.3mf",
            "working/../x.3mf",
            "working/a.txt",
            "working/.hidden.3mf",
            "working//a.3mf",
            ORIGINAL,
        ] {
            assert_eq!(
                fork(tmp.path(), ID, request(bad)).unwrap_err().code,
                "INVALID_PATH",
                "{bad}"
            );
        }
        assert_eq!(
            fs::read_to_string(dir.join("model.yaml")).unwrap(),
            model_yaml("")
        );
        fs::create_dir(dir.join("working")).unwrap();
        fs::hard_link(dir.join(ORIGINAL), dir.join("working/linked.3mf")).unwrap();
        for slicer in [Slicer::Bambu, Slicer::Orca] {
            assert_eq!(
                launch_with(
                    tmp.path(),
                    ID,
                    "working/linked.3mf",
                    "open",
                    slicer,
                    deny_open
                )
                .unwrap_err()
                .code,
                "INVALID_PATH"
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn reject_windows_paths_before_copy() {
        let (tmp, dir) = fixture();
        for path in [
            "working/C:/escape.3mf",
            "working/file:stream.3mf",
            "working/bad. /test.3mf",
            "working/NUL.3mf",
            "working/Con.3mf",
            r"working/..\outside.3mf",
        ] {
            assert_eq!(
                fork(tmp.path(), ID, request(path)).unwrap_err().code,
                "INVALID_PATH",
                "{path}"
            );
        }
        assert!(!dir.join("working").exists());
        assert_eq!(
            fs::read_to_string(dir.join("model.yaml")).unwrap(),
            model_yaml("")
        );
    }

    #[test]
    fn reject_symlinked_targets_and_sources() {
        #[cfg(unix)]
        use std::os::unix::fs::{symlink as symlink_dir, symlink as symlink_file};
        #[cfg(windows)]
        use std::os::windows::fs::{symlink_dir, symlink_file};

        let (tmp, dir) = fixture();
        let outside = tempdir().unwrap();
        let link = symlink_dir(outside.path(), dir.join("X2D"));
        // Windows only grants symbolic-link creation to elevated processes
        // or users who opted into Developer Mode.
        #[cfg(windows)]
        if link.as_ref().is_err_and(|e| e.raw_os_error() == Some(1314)) {
            return;
        }
        link.unwrap();
        symlink_file(ORIGINAL, dir.join("alias.3mf")).unwrap();
        let mut alias = request("working/a.3mf");
        alias.source = "alias.3mf".into();
        for req in [request("X2D/escape.3mf"), alias] {
            assert_eq!(fork(tmp.path(), ID, req).unwrap_err().code, "INVALID_PATH");
        }
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
        assert_eq!(
            fs::read_to_string(dir.join("model.yaml")).unwrap(),
            model_yaml("")
        );
    }

    #[test]
    fn concurrent_forks() {
        let (tmp, dir) = fixture();
        scan(tmp.path(), true).unwrap();
        let r = request("working/test.3mf");
        std::thread::scope(|s| {
            let jobs = [0, 1].map(|_| s.spawn(|| fork(tmp.path(), ID, r.clone())));
            let results = jobs.map(|job| job.join().unwrap());
            assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
            assert_eq!(
                results.into_iter().find_map(Result::err).unwrap().code,
                "TARGET_EXISTS"
            );
        });
        let doc = fs::read_to_string(dir.join("model.yaml")).unwrap();
        assert_eq!(doc.matches("forked_from").count(), 1);
        assert_eq!(
            fs::read(dir.join(ORIGINAL)).unwrap(),
            fs::read(dir.join(r.target)).unwrap()
        );
    }

    #[test]
    fn failed_copy_and_target_created_during_publish() {
        let (_tmp, dir) = fixture();
        let mut src = File::open(dir.join(ORIGINAL)).unwrap();
        let out = tempdir().unwrap();
        let dst = open_dir(out.path(), "").unwrap();
        let err = copy_checked(&mut src, &dst, ORIGINAL, || {
            Err(io::ErrorKind::NotFound.into())
        })
        .unwrap_err();
        assert_eq!(err.code, "SOURCE_CHANGED");
        assert_eq!(fs::read_dir(out.path()).unwrap().count(), 0);
        let unexpected = out.path().join(ORIGINAL);
        let err = publish(&dst, ORIGINAL, "new".as_bytes(), false, |_| {
            fs::write(&unexpected, "original")?;
            Ok(())
        })
        .unwrap_err();
        assert_eq!(err.code, "TARGET_EXISTS");
        assert_eq!(fs::read_to_string(unexpected).unwrap(), "original");
        assert_eq!(fs::read_dir(out.path()).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn read_only_and_partial_success() {
        let (tmp, dir) = fixture();
        if dir.metadata().unwrap().uid() == 0 {
            return;
        }
        let work = dir.join("working");
        fs::create_dir(&work).unwrap();
        let r = request("working/copy.3mf");
        fs::set_permissions(&work, fs::Permissions::from_mode(0o555)).unwrap();
        let err = fork(tmp.path(), ID, r.clone()).unwrap_err();
        fs::set_permissions(&work, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(err.code, "IO_ERROR");
        assert_eq!(
            fs::read_to_string(dir.join("model.yaml")).unwrap(),
            model_yaml("")
        );
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
        let result = fork(tmp.path(), ID, r.clone());
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        let result = result.unwrap();
        assert!(result.created && result.path == r.target && result.warnings.len() == 1);
        assert!(result.warnings[0].contains("source"));
        assert_eq!(
            fs::read(dir.join(ORIGINAL)).unwrap(),
            fs::read(dir.join(r.target)).unwrap()
        );
    }

    #[cfg(windows)]
    #[test]
    fn metadata_held_by_an_editor_does_not_undo_a_copy() {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};

        let (tmp, dir) = fixture();
        let yaml = dir.join("model.yaml");
        let original = model_yaml("schema_version: 1\nname: Example\n");
        fs::write(&yaml, &original).unwrap();
        // Reading is allowed, but the editor denies replacement of its file.
        let _held = File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .open(&yaml)
            .unwrap();
        let req = request("working/副本.3mf");
        let result = fork(tmp.path(), ID, req.clone()).unwrap();
        assert!(result.created && result.path == req.target);
        assert!(result.warnings.iter().any(|w| w.contains("source")));
        assert_eq!(fs::read_to_string(&yaml).unwrap(), original);
        assert_eq!(
            fs::read(dir.join(result.path)).unwrap(),
            fs::read(dir.join(ORIGINAL)).unwrap()
        );
        assert_eq!(fork(tmp.path(), ID, req).unwrap_err().code, "TARGET_EXISTS");
    }

    #[test]
    fn working_notes_survive_rebuild_and_stay_with_each_copy() {
        let (tmp, dir) = fixture();
        let root = tmp.path();
        let path = "X2D/versions/test.3mf";
        fs::create_dir_all(dir.join("X2D/versions")).unwrap();
        fs::copy(dir.join(ORIGINAL), dir.join(path)).unwrap();
        let revision = details(root, ID).unwrap().revision;
        set_file_notes(root, ID, path, &revision, "").unwrap();
        assert_eq!(
            fs::read_to_string(dir.join("model.yaml")).unwrap(),
            model_yaml("")
        );
        let note = "孔径 +0.3 mm\n# PETG: \"蓝色\"";
        let first = set_file_notes(root, ID, path, &revision, note).unwrap();
        let same = set_file_notes(root, ID, path, &first.revision, note).unwrap();
        assert_eq!(same.revision, first.revision);
        let mut copy = request("working/test.3mf");
        copy.source = path.into();
        fork(root, ID, copy.clone()).unwrap();
        let lib = crate::scan::rebuild(root).unwrap();
        let model = lib.find(ID).unwrap();
        let source = model.find(path).unwrap();
        assert_eq!(source.notes, note);
        assert!(source.forked_from.is_empty());
        let target = model.find(&copy.target).unwrap();
        assert!(target.notes.is_empty());
        assert_eq!(target.forked_from, path);
        let updated = set_file_notes(root, ID, &copy.target, &model.revision, "new").unwrap();
        assert_eq!(updated.find(path).unwrap().notes, note);
        assert_eq!(updated.find(&copy.target).unwrap().notes, "new");
        // A new Fork reusing an externally vacated name starts clean.
        fs::rename(dir.join(&copy.target), dir.join("moved.3mf")).unwrap();
        fork(root, ID, copy.clone()).unwrap();
        let updated = details(root, ID).unwrap();
        assert!(updated.find(&copy.target).unwrap().notes.is_empty());
        assert!(updated.find("moved.3mf").unwrap().notes.is_empty());
        assert_eq!(updated.find(path).unwrap().notes, note);
    }

    #[test]
    fn file_notes_preserve_handwritten_metadata_and_ignore_nonworking_files() {
        let (tmp, dir) = fixture();
        let path = "working/first.3mf";
        fs::create_dir(dir.join("working")).unwrap();
        fs::copy(dir.join(ORIGINAL), dir.join(path)).unwrap();
        fs::write(dir.join("working/print.mp4"), b"movie").unwrap();
        let yaml = dir.join("model.yaml");
        let initial = format!(
            "id: {ID}\nnotes: global\nfiles:\n  - path: {path} # keep\n    forked_from: {ORIGINAL}\n    custom: [one, two]\n  - path: {ORIGINAL}\n    notes: ignored\nextra: true\n"
        );
        fs::write(&yaml, &initial).unwrap();
        let root = tmp.path();
        let mut model = details(root, ID).unwrap();
        assert!(model.find(ORIGINAL).unwrap().notes.is_empty());
        for invalid in [
            ORIGINAL,
            "working/print.mp4",
            "working/../other.3mf",
            "working/missing.3mf",
        ] {
            assert!(set_file_notes(root, ID, invalid, &model.revision, "x").is_err());
        }
        assert_eq!(fs::read_to_string(&yaml).unwrap(), initial);
        for notes in ["配色 #1\n第二行", "updated", ""] {
            model = set_file_notes(root, ID, path, &model.revision, notes).unwrap();
            assert_eq!(model.notes, "global");
            assert_eq!(model.find(path).unwrap().forked_from, ORIGINAL);
            assert_eq!(model.find(path).unwrap().notes, notes);
        }
        let text = fs::read_to_string(&yaml).unwrap();
        assert!(text.contains("# keep") && text.contains("custom: [one, two]"));
        assert!(text.contains("notes: ignored") && text.contains("extra: true"));
        // Appending to a block list creates a flow mapping inside that list.
        let target = "working/appended.3mf";
        let copy = fork(root, ID, request(target)).unwrap();
        assert!(copy.warnings.is_empty(), "{copy:?}");
        let revision = details(root, ID).unwrap().revision;
        let saved = set_file_notes(root, ID, target, &revision, "separate").unwrap();
        let file = saved.find(target).unwrap();
        assert_eq!(file.notes, "separate");
        assert_eq!(file.forked_from, ORIGINAL);
        assert!(fs::read_to_string(yaml).unwrap().contains("# keep"));
    }

    #[test]
    fn preserve_hand_edited_yaml() {
        let (tmp, dir) = fixture();
        let root = tmp.path();
        let yaml = dir.join("model.yaml");
        let text = model_yaml(
            "# custom metadata\nname: Old # keep here\ntags:\n  - first\n  - second\nfiles:\n  - path: working/old.3mf # precious note\n    custom: [one, two]\n    forked_from: original.3mf\nextra: {task: test}\n",
        );
        fs::write(&yaml, text).unwrap();
        let r = fork(root, ID, request("working/again.3mf")).unwrap();
        assert!(r.warnings.is_empty(), "{r:?}");
        let m = details(root, ID).unwrap();
        let notes = "line 1\nline 2 # test\nurl: https://example.org".to_string();
        let m = update(
            root,
            ID,
            Patch {
                revision: m.revision,
                name: Some("name: # 2".into()),
                tags: Some(vec!["red".to_owned(), "蓝色".to_owned()]),
                notes: Some(notes.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(m.notes, notes);
        assert_eq!(m.tags, ["red", "蓝色"]);
        let raw = fs::read_to_string(&yaml).unwrap();
        for fragment in [
            "# custom metadata",
            "# keep here",
            "# precious note",
            "custom: [one, two]",
            "extra: {task: test}",
        ] {
            assert!(raw.contains(fragment), "{fragment}: {raw}");
        }
    }
}
