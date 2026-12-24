use crate::index::indexed;
use crate::lock::{copy_checked, exists, lock_library, publish, valid_relative, work_dir};
use crate::metadata::{
    open_dir, open_relative, parse_model_metadata, read_metadata, yaml_revision,
};
use crate::scan::scan;
use crate::{AppError, FileEntry, ForkRequest, ForkResult, Model, Patch, Result, details};
use serde_yaml::{Mapping, Value};
use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::process::Command;
use uuid::Uuid;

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

pub(crate) fn model_dir(root: &Path, m: &Model) -> Result<File> {
    open_dir(root, &m.dir).map_err(|_| {
        AppError::new(
            "INVALID_PATH",
            format!("Invalid model folder {}.", m.dir),
            format!("模型目录无效 {}", m.dir),
        )
    })
}

pub(crate) fn refresh_model(root: &Path, number: &str) -> Result<Model> {
    match scan(root, indexed(root)) {
        Ok(lib) => {
            let mut m = lib.find(number)?.clone();
            m.warnings.extend(lib.warnings);
            m.zh_warnings.extend(lib.zh_warnings);
            Ok(m)
        }
        Err(err) => {
            // A database failure must not make an already committed change look retryable.
            let mut m = details(root, number).map_err(|e| {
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

fn action_file<'a>(root: &Path, m: &'a Model, path: &str) -> Result<(&'a FileEntry, File)> {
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
    let file = open_relative(root, &format!("{}/{path}", m.dir)).map_err(|e| {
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
    Ok((m.find(path)?, file))
}

fn target_conflict(dir: &File, target: &str) -> AppError {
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

fn commit_fork(root: &Path, number: &str, r: ForkRequest) -> Result<ForkResult> {
    let _lock = lock_library(root)?;
    let m = details(root, number)?;
    let model = model_dir(root, &m)?;
    ensure_writable(&m)?;
    let (entry, mut source) = action_file(root, &m, &r.source)?;
    if !entry.project() {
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
    let dest = work_dir(&model, sub)?;
    if exists(&dest, name)? {
        return Err(target_conflict(&dest, &r.target));
    }
    copy_checked(&mut source, &dest, name, || {
        open_relative(root, &format!("{}/{}", m.dir, r.source))?.metadata()
    })
    .map_err(|err| {
        if err.code == "TARGET_EXISTS" {
            target_conflict(&dest, &r.target)
        } else {
            err
        }
    })?;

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

pub fn fork(root: &Path, number: &str, r: ForkRequest) -> Result<ForkResult> {
    fork_with(root, number, r, open_macos)
}

fn fork_with(
    root: &Path,
    number: &str,
    mut r: ForkRequest,
    open: impl FnOnce(&[OsString]) -> io::Result<()>,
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
            "Choose a different 3MF file in working/ or X2D/.",
            "请在 working/ 或 X2D/ 中指定不同的 3MF 文件",
        ));
    }
    let mut result = commit_fork(root, number, r)?;
    if result.after_status != "none"
        && let Err(e) = launch_with(root, number, &result.path, &result.after_status, open)
    {
        result.after_status = "failed".into();
        result.warn(
            format!("Copy created. {e}"),
            format!("副本已创建。{}", e.zh_message),
        );
    }
    Ok(result)
}

pub fn launch(root: &Path, number: &str, path: &str, action: &str) -> Result<()> {
    launch_with(root, number, path, action, open_macos)
}

fn open_macos(args: &[OsString]) -> io::Result<()> {
    let result = Command::new("/usr/bin/open").args(args).output()?;
    if result.status.success() {
        Ok(())
    } else {
        Err(io::Error::other(result.status.to_string()))
    }
}

fn launch_with(
    root: &Path,
    number: &str,
    path: &str,
    action: &str,
    open: impl FnOnce(&[OsString]) -> io::Result<()>,
) -> Result<()> {
    if !matches!(action, "open" | "reveal") {
        return Err(AppError::new(
            "INVALID_ACTION",
            "Choose open or reveal.",
            "请选择 open 或 reveal",
        ));
    }
    let m = details(root, number)?;
    let _dir = model_dir(root, &m)?;
    let preferred = action == "open" && path.is_empty();
    let path = if preferred {
        m.preferred.as_str()
    } else {
        path
    };
    let mut full = std::path::absolute(root)?.join(&m.dir);
    let mut args = Vec::<OsString>::new();
    if !path.is_empty() || preferred {
        let target = action_file(root, &m, path);
        if preferred && !matches!(&target, Ok((f,_)) if f.group=="working") {
            return Err(AppError::new(
                "NO_PREFERRED_FILE",
                "Choose a valid preferred working file first.",
                "请先选择一个有效的推荐工作文件",
            ));
        }
        let (entry, file) = target?;
        full.push(path);
        if action == "open" {
            if entry.group != "working" {
                return Err(AppError::new(
                    "INVALID_PATH",
                    "Only working files can be edited. Create a copy first.",
                    "只能编辑工作文件，请先创建副本",
                ));
            }
            if file.metadata()?.nlink() > 1 {
                return Err(AppError::new(
                    "INVALID_PATH",
                    "The file has hard links. Create an independent copy first.",
                    "文件有硬链接，请先创建独立副本",
                ));
            }
            args.extend(["-a".into(), "BambuStudio".into()]);
        } else {
            args.push("-R".into());
        }
    }
    args.push(full.into_os_string());
    open(&args).map_err(|e| {
        if action == "open" {
            AppError::new(
                "LAUNCH_FAILED",
                format!("Could not start Bambu Studio. Check that it is installed. {e}"),
                format!("无法启动 Bambu Studio，请确认已安装应用。{e}"),
            )
        } else {
            AppError::new(
                "LAUNCH_FAILED",
                format!("Could not reveal the file in Finder. {e}"),
                format!("无法在 Finder 中显示。{e}"),
            )
        }
    })
}

fn ensure_writable(m: &Model) -> Result<()> {
    if m.read_only {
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

fn check_revision(dir: &File, m: &Model) -> Result<Option<Vec<u8>>> {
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
    pub fn read(dir: &File, m: &Model) -> Result<Self> {
        ensure_writable(m)?;
        let original = check_revision(dir, m)?;
        let fields = original
            .as_deref()
            .map(parse_model_metadata)
            .transpose()?
            .unwrap_or_default();
        Ok(Self { original, fields })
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
        for (key, value) in &self.fields {
            if old.get(key) == Some(value) {
                continue;
            }
            let key = key.as_str().ok_or_else(invalid_yaml)?;
            // Append a single entry to a handwritten block list without
            // reserializing earlier entries or their annotations.
            if let Some(list) = doc.get_sequence(key).filter(|seq| !seq.is_flow_style()) {
                if key == "files" {
                    let rows = value.as_sequence().ok_or_else(invalid_yaml)?;
                    for (index, row) in rows.iter().enumerate() {
                        if old[key].get(index) == Some(row) {
                            continue;
                        }
                        if let Some(item) = list.get(index) {
                            let entry = item.as_mapping().ok_or_else(invalid_yaml)?;
                            entry.set("forked_from", edit_value(&row["forked_from"])?);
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
        Ok(yaml.to_string())
    }

    pub fn save(mut self, dir: &File, m: &Model) -> Result<()> {
        self.fields
            .entry("schema_version".into())
            .or_insert(1.into());
        if self
            .fields
            .get("id")
            .and_then(Value::as_str)
            .is_none_or(str::is_empty)
        {
            self.fields
                .insert("id".into(), Uuid::new_v4().to_string().into());
        }
        self.fields
            .entry("number".into())
            .or_insert_with(|| m.number.clone().into());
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

fn record_fork(dir: &File, m: &Model, result: &ForkResult) -> Result<()> {
    let mut doc = Document::read(dir, m)?;
    let value = doc.fields.entry("files".into()).or_insert(Value::Null);
    if value.is_null() {
        *value = Value::Sequence(Vec::new());
    }
    let files = value.as_sequence_mut().ok_or_else(invalid_yaml)?;
    let i = files
        .iter()
        .position(|entry| entry["path"].as_str() == Some(&result.path));
    if let Some(i) = i {
        files[i]["forked_from"] = result.forked_from.clone().into();
    } else {
        let mut entry = Mapping::new();
        entry.insert("path".into(), result.path.clone().into());
        entry.insert("forked_from".into(), result.forked_from.clone().into());
        files.push(entry.into());
    }
    doc.save(dir, m)
}

pub fn update(root: &Path, number: &str, p: Patch) -> Result<Model> {
    let _lock = lock_library(root)?;
    let m = details(root, number)?;
    if p.revision != m.revision {
        return Err(revision_conflict(&m));
    }
    let dir = model_dir(root, &m)?;
    let mut doc = Document::read(&dir, &m)?;
    if let Some(link) = &p.url {
        check_url(link)?;
    }
    if let Some(path) = p.preferred.as_deref().filter(|p| !p.is_empty()) {
        let (file, _) = action_file(root, &m, path)?;
        if file.group != "working" {
            return Err(AppError::new(
                "INVALID_PATH",
                "The preferred file must be a working file.",
                "只能推荐工作文件",
            ));
        }
    }
    if let Some(path) = p.cover.as_deref().filter(|p| !p.is_empty()) {
        let (file, _) = action_file(root, &m, path)?;
        if file.group != "image" && !file.project() {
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
    refresh_model(root, number)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::PathBuf;
    use tempfile::{TempDir, tempdir};
    use zip::{ZipWriter, write::SimpleFileOptions};

    pub const ORIGINAL: &str = "Stormbreaker + V2.3MF";
    pub fn fixture() -> (TempDir, PathBuf) {
        let tmp = tempdir().unwrap();
        let dir = tmp.path().join("034.暴风战斧 ");
        fs::create_dir(&dir).unwrap();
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
            after: String::new(),
        }
    }

    fn deny_open(_: &[OsString]) -> io::Result<()> {
        panic!("unexpected GUI invocation")
    }

    #[test]
    fn workflow() {
        let (tmp, dir) = fixture();
        let root = tmp.path();
        for (path, code) in [(ORIGINAL, "INVALID_PATH"), ("", "NO_PREFERRED_FILE")] {
            assert_eq!(
                launch_with(root, "034", path, "open", deny_open)
                    .unwrap_err()
                    .code,
                code
            );
        }
        let mut req = request("working/50% 圆钝 + PETG.3mf");
        req.after = "reveal".into();
        let target = dir.join(&req.target);
        let before = fs::read(dir.join(ORIGINAL)).unwrap();
        let mut calls = Vec::new();
        let mut capture = |args: &[OsString]| {
            calls.push(args.to_vec());
            Ok(())
        };
        let res = fork_with(root, "034", req.clone(), &mut capture).unwrap();
        assert!(res.created && res.warnings.is_empty(), "{res:?}");
        assert_eq!(res.forked_from, ORIGINAL);
        assert_eq!(res.path, req.target);
        assert_eq!(res.after_status, "reveal");
        assert_eq!(fs::read(&target).unwrap(), before);
        let m = details(root, "034").unwrap();
        assert_eq!(m.find(&req.target).unwrap().forked_from, ORIGINAL);
        assert!(m.preferred.is_empty() && !indexed(root));
        assert_ne!(m.revision, "missing");
        assert!(Uuid::parse_str(&m.id).is_ok());
        let mut patch = Patch {
            revision: m.revision,
            preferred: Some(ORIGINAL.to_owned()),
            ..Default::default()
        };
        assert_eq!(
            update(root, "034", patch.clone()).unwrap_err().code,
            "INVALID_PATH"
        );
        patch.preferred = Some(req.target.clone());
        update(root, "034", patch.clone()).unwrap();
        launch_with(root, "034", "", "open", &mut capture).unwrap();
        assert_eq!(
            update(root, "034", patch).unwrap_err().code,
            "METADATA_CONFLICT"
        );
        let second = ForkRequest {
            source: req.target.clone(),
            ..request("X2D/配色试验.3mf")
        };
        let res = fork_with(root, "034", second.clone(), deny_open).unwrap();
        assert!(res.warnings.is_empty(), "{res:?}");
        let m = details(root, "034").unwrap();
        assert_eq!(m.preferred, req.target);
        assert_eq!(m.find(&second.target).unwrap().forked_from, req.target);
        fs::write(&target, "edited").unwrap();
        assert_eq!(fs::read(dir.join(ORIGINAL)).unwrap(), before);
        assert_eq!(fs::read(dir.join(&second.target)).unwrap(), before);
        fs::rename(&target, dir.join("working/另存.3mf")).unwrap();
        assert_eq!(
            launch_with(root, "034", "", "open", deny_open)
                .unwrap_err()
                .code,
            "NO_PREFERRED_FILE"
        );
        launch_with(root, "034", "", "reveal", &mut capture).unwrap();
        assert_eq!(
            calls,
            vec![
                vec![OsString::from("-R"), target.clone().into_os_string()],
                vec!["-a".into(), "BambuStudio".into(), target.into_os_string()],
                vec![dir.into_os_string()]
            ]
        );
    }

    #[test]
    fn failure_after_publish() {
        let (tmp, dir) = fixture();
        let mut r = request("working/副本.3mf");
        r.after = "open".into();
        let res = fork_with(tmp.path(), "034", r.clone(), |_| {
            Err(io::Error::other("unavailable"))
        })
        .unwrap();
        assert!(res.created);
        assert_eq!(res.after_status, "failed");
        assert_eq!(res.warnings.len(), 1);
        assert!(res.localized(true).warnings[0].contains("无法启动"));
        let written = fs::read(dir.join(&r.target)).unwrap();
        let conflict = fork_with(tmp.path(), "034", r.clone(), deny_open).unwrap_err();
        assert_eq!(conflict.code, "TARGET_EXISTS");
        assert_eq!(conflict.suggestion, "working/副本 (2).3mf");
        assert_eq!(fs::read(dir.join(&r.target)).unwrap(), written);
    }

    #[test]
    fn confinement() {
        let (tmp, dir) = fixture();
        let outside = tempdir().unwrap();
        symlink(outside.path(), dir.join("X2D")).unwrap();
        symlink(ORIGINAL, dir.join("alias.3mf")).unwrap();
        for bad in [
            "foo.3mf",
            "originals/test.3mf",
            "/tmp/blocked.3mf",
            "working/../x.3mf",
            "working/a.txt",
            "X2D/escape.3mf",
            "working/.hidden.3mf",
            "working//a.3mf",
            ORIGINAL,
        ] {
            assert_eq!(
                fork(tmp.path(), "034", request(bad)).unwrap_err().code,
                "INVALID_PATH",
                "{bad}"
            );
        }
        let mut r = request("working/a.3mf");
        r.source = "alias.3mf".into();
        assert_eq!(fork(tmp.path(), "034", r).unwrap_err().code, "INVALID_PATH");
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
        assert!(!dir.join("model.yaml").exists());
        fs::create_dir(dir.join("working")).unwrap();
        fs::hard_link(dir.join(ORIGINAL), dir.join("working/linked.3mf")).unwrap();
        assert_eq!(
            launch_with(tmp.path(), "034", "working/linked.3mf", "open", deny_open)
                .unwrap_err()
                .code,
            "INVALID_PATH"
        );
    }

    #[test]
    fn concurrent_forks() {
        let (tmp, dir) = fixture();
        scan(tmp.path(), true).unwrap();
        let r = request("working/test.3mf");
        std::thread::scope(|s| {
            let jobs = [0, 1].map(|_| s.spawn(|| fork(tmp.path(), "034", r.clone())));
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
        let dst = File::open(out.path()).unwrap();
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
        let err = fork(tmp.path(), "034", r.clone()).unwrap_err();
        fs::set_permissions(&work, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(err.code, "IO_ERROR");
        assert!(!dir.join("model.yaml").exists());
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
        let result = fork(tmp.path(), "034", r.clone());
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        let result = result.unwrap();
        assert!(result.created && result.path == r.target && result.warnings.len() == 1);
        assert!(result.warnings[0].contains("source"));
        assert_eq!(
            fs::read(dir.join(ORIGINAL)).unwrap(),
            fs::read(dir.join(r.target)).unwrap()
        );
    }

    #[test]
    fn preserve_hand_edited_yaml() {
        let (tmp, dir) = fixture();
        let root = tmp.path();
        let yaml = dir.join("model.yaml");
        let text = "# custom metadata\nname: Old # keep here\nnumber: '034'\ntags:\n  - first\n  - second\nfiles:\n  - path: working/old.3mf # precious note\n    custom: [one, two]\n    forked_from: original.3mf\nextra: {task: test}\n";
        fs::write(&yaml, text).unwrap();
        let r = fork(root, "034", request("working/again.3mf")).unwrap();
        assert!(r.warnings.is_empty(), "{r:?}");
        let m = details(root, "034").unwrap();
        let notes = "line 1\nline 2 # test\nurl: https://example.org".to_string();
        let m = update(
            root,
            "034",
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
