use crate::metadata::{self, scalar};
use crate::platform::fs::{Directory, Kind, Stat, list, stat, valid_component};
use crate::{AppError, FileEntry, Library, Model, Result, image, index};
use chrono::{DateTime, Local, SecondsFormat, TimeZone};
use serde_yaml::{Mapping, Value};
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

pub fn model_name(dir: &str) -> Option<(&str, &str)> {
    let (number, display) = dir.split_once('.')?;
    (metadata::valid_number(number) && !display.is_empty() && !display.contains('\n'))
        .then_some((number, display.trim()))
}

pub fn file_group(path: &str) -> &'static str {
    let ext = Path::new(path)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match ext.as_str() {
        "3mf" => match path.split_once('/') {
            None => "original",
            Some((dir, _)) if dir.eq_ignore_ascii_case("originals") => "original",
            Some((dir, _))
                if dir.eq_ignore_ascii_case("working") || dir.eq_ignore_ascii_case("X2D") =>
            {
                "working"
            }
            _ => "other",
        },
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" => "image",
        "mp4" | "mov" | "m4v" | "webm" => "video",
        "avi" | "mkv" | "heic" | "heif" | "pdf" | "txt" | "md" | "zip" | "stl" | "step" | "stp"
        | "obj" | "dxf" | "iges" | "igs" | "ply" | "f3d" | "scad" | "gcode"
            if path.split_once('/').is_some_and(|(dir, rest)| {
                dir.eq_ignore_ascii_case("assets") && rest.split('/').all(valid_component)
            }) =>
        {
            "asset"
        }
        _ => "",
    }
}

#[derive(Default)]
struct Cached {
    last: FileEntry,
    identity: Option<(u64, u64)>,
    failed_at: Option<Instant>,
}

type Cache = HashMap<String, Cached>;
// CLI, MCP and desktop scans share the same path-based rules. Only project header
// data is cached; filesystem identity and user metadata are checked every time.
static CACHES: LazyLock<Mutex<HashMap<PathBuf, Cache>>> = LazyLock::new(Mutex::default);

// Existing index keys and library snapshots use Go's RFC3339Nano, which trims
// all trailing fractional zeroes rather than grouping them in threes.
fn timestamp<T: TimeZone>(time: DateTime<T>) -> String {
    let mut out = time.to_rfc3339_opts(SecondsFormat::AutoSi, true);
    if out.contains('.') {
        let end = out.len() - if out.ends_with('Z') { 1 } else { 6 };
        let keep = out[..end].trim_end_matches('0').len();
        out.replace_range(keep..end, "");
    }
    out
}

fn inspect(dir: &Directory, name: &str, st: &Stat, f: &mut FileEntry, cached: &mut Cached) {
    let identity = st.id;
    let last = &cached.last;
    let unchanged = last.modified == f.modified
        && last.size == f.size
        && cached.identity.is_none_or(|id| id == identity);
    let reuse = |f: &mut FileEntry| {
        f.title.clone_from(&last.title);
        f.author.clone_from(&last.author);
        f.plates.clone_from(&last.plates);
        f.has_cover = last.has_cover;
        f.pictures = last.pictures;
    };
    if unchanged && cached.failed_at.is_none() {
        cached.identity = Some(identity);
        reuse(f);
        return;
    }
    let mut parse = || -> Result<()> {
        image::inspect_project(metadata::child_file(dir, name)?, f)?;
        if *st != stat(dir, name)? {
            return Err(AppError::new(
                "IO_ERROR",
                "The file is being written.",
                "文件正在写入",
            ));
        }
        Ok(())
    };
    match parse() {
        Ok(()) => {
            *cached = Cached {
                last: f.clone(),
                identity: Some(identity),
                failed_at: None,
            }
        }
        Err(err) => {
            reuse(f);
            let since = cached.failed_at.get_or_insert_with(Instant::now);
            if since.elapsed() < Duration::from_secs(4)
                && (!last.path.is_empty() || Local::now().timestamp() - st.seconds < 4)
            {
                f.warning = "Updating".into();
                f.zh_warning = "正在更新".into();
            } else {
                f.warning = format!("Could not read file. {err}");
                f.zh_warning = format!("读取失败，{}", err.zh_message);
            }
        }
    }
}

fn walk(
    dir: &Directory,
    prefix: &str,
    m: &mut Model,
    cache: &mut Cache,
    complete: &mut bool,
) -> io::Result<()> {
    for name in list(dir)? {
        let rel = format!("{prefix}{name}");
        let mut visit = || -> io::Result<()> {
            let st = stat(dir, &name)?;
            match st.kind {
                Kind::Directory => {
                    return walk(
                        &metadata::child_dir(dir, &name)?,
                        &format!("{rel}/"),
                        m,
                        cache,
                        complete,
                    );
                }
                Kind::RegularFile => (),
                _ => return Ok(()),
            }
            let group = file_group(&rel);
            if group.is_empty() {
                return Ok(());
            }
            let time = DateTime::from_timestamp(st.seconds, st.nanos).ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidData, "Invalid file timestamp")
            })?;
            let mut file = FileEntry {
                path: rel.clone(),
                group: group.into(),
                size: st.size,
                modified: timestamp(time.with_timezone(&Local)),
                ..Default::default()
            };
            if file.project() {
                let entry = cache.entry(format!("{}/{rel}", m.dir)).or_default();
                inspect(dir, &name, &st, &mut file, entry);
            }
            m.files.push(file);
            Ok(())
        };
        if let Err(e) = visit() {
            let path = format!("{}/{rel}", m.dir);
            m.warn(
                format!("Could not access {path}. {e}"),
                format!("{path} 无法访问，{e}"),
            );
            *complete = false;
        }
    }
    Ok(())
}

fn read_doc(dir: &Directory, m: &mut Model) -> Mapping {
    let result = metadata::read_metadata(dir, "model.yaml", 1 << 20).and_then(|bytes| {
        m.revision = metadata::yaml_revision(bytes.as_deref());
        bytes
            .as_deref()
            .map(metadata::parse_model_metadata)
            .transpose()
    });
    match result {
        Ok(doc) => doc.unwrap_or_default(),
        Err(err) => {
            m.read_only = true;
            m.warn(
                format!("Could not read {}/model.yaml. {err}", m.dir),
                format!("{}/model.yaml 无法读取，{}", m.dir, err.zh_message),
            );
            Mapping::new()
        }
    }
}

fn merge_metadata(m: &mut Model, doc: &Mapping) {
    if let Some(id) = doc.get("id").map(scalar).filter(|s| !s.is_empty()) {
        m.id = id
    }
    if let Some(number) = doc.get("number") {
        m.number = scalar(number)
    }
    if let Some(name) = doc.get("name") {
        m.name = scalar(name)
    }
    if let Some(url) = doc.get("url") {
        m.url = scalar(url)
    }
    m.author = doc.get("author").map(scalar).unwrap_or_else(|| {
        m.files
            .iter()
            .filter(|f| !f.author.is_empty())
            .min_by_key(|f| f.group != "original")
            .map(|f| f.author.clone())
            .unwrap_or_default()
    });
    m.category = doc.get("category").map(scalar).unwrap_or_default();
    m.notes = doc.get("notes").map(scalar).unwrap_or_default();
    m.cover = doc.get("cover").map(scalar).unwrap_or_default();
    m.preferred = doc.get("preferred").map(scalar).unwrap_or_default();
    m.favorite = doc
        .get("favorite")
        .and_then(Value::as_bool)
        .unwrap_or_default();
    if let Some(tags) = doc.get("tags").and_then(Value::as_sequence) {
        m.tags = tags.iter().map(scalar).collect();
    }
    if let Some(files) = doc.get("files").and_then(Value::as_sequence) {
        let by_path: HashMap<_, _> = files
            .iter()
            .filter_map(|row| Some((row.get("path")?.as_str()?, row)))
            .collect();
        for file in &mut m.files {
            if file.project()
                && let Some(row) = by_path.get(file.path.as_str())
            {
                file.forked_from = row.get("forked_from").map(scalar).unwrap_or_default();
                if file.group == "working" {
                    file.notes = row.get("notes").map(scalar).unwrap_or_default();
                }
            }
        }
    }
    if !m.cover.is_empty()
        && !m
            .find(&m.cover)
            .is_ok_and(|f| f.group == "image" || f.project())
    {
        m.warn(
            format!("Missing cover file {}. Choose another cover.", m.cover),
            format!("封面文件缺失，请重新选择 {}", m.cover),
        );
    }
    if !m.preferred.is_empty() && !m.find(&m.preferred).is_ok_and(|f| f.group == "working") {
        m.warn(
            format!(
                "Missing preferred file {}. Choose another working file.",
                m.preferred
            ),
            format!("推荐工作文件缺失，请重新选择 {}", m.preferred),
        );
    }
}

pub fn scan(root: &Path, persist: bool) -> Result<Library> {
    scan_library(root, persist, false)
}
pub fn rebuild(root: &Path) -> Result<Library> {
    scan_library(root, true, true)
}

fn scan_library(root: &Path, persist: bool, rebuild: bool) -> Result<Library> {
    let root = std::path::absolute(root)?;
    let dir = metadata::open_dir(&root, "")?;
    let mut state = CACHES.lock().unwrap_or_else(|e| e.into_inner());
    let mut lib = Library {
        root: root.to_string_lossy().into_owned(),
        indexed: index::indexed(&root),
        ..Default::default()
    };
    let cache = state.entry(root.clone()).or_default();
    if rebuild {
        cache.clear()
    } else if cache.is_empty()
        && lib.indexed
        && let Ok(records) = index::cached_projects(&root)
    {
        for (key, last) in records {
            cache.insert(
                key,
                Cached {
                    last,
                    ..Default::default()
                },
            );
        }
    }
    let mut complete = true;
    let (mut ids, mut numbers) = (HashMap::new(), HashMap::new());
    for name in list(&dir)? {
        let Some((number, display)) = model_name(&name) else {
            continue;
        };
        if stat(&dir, &name)?.kind != Kind::Directory {
            continue;
        }
        let mut m = Model {
            dir: name.clone(),
            number: number.into(),
            name: display.into(),
            id: format!("dir:{name}"),
            revision: metadata::yaml_revision(None),
            ..Default::default()
        };
        let mut load = || -> io::Result<()> {
            let model = metadata::child_dir(&dir, &name)?;
            let doc = read_doc(&model, &mut m);
            let files = walk(&model, "", &mut m, cache, &mut complete);
            merge_metadata(&mut m, &doc);
            files
        };
        if let Err(err) = load() {
            complete = false;
            m.read_only = true;
            m.warn(
                format!("Could not access the model folder. {err}"),
                format!("模型目录无法访问，{err}"),
            );
        }
        *ids.entry(m.id.to_lowercase()).or_insert(0) += 1;
        *numbers.entry(m.number.clone()).or_insert(0) += 1;
        lib.models.push(m);
    }
    let mut seen = HashSet::new();
    for m in &mut lib.models {
        if numbers[&m.number] > 1 {
            m.read_only = true;
            m.warn(
                format!("Duplicate model number {}.", m.number),
                format!("模型编号冲突 {}", m.number),
            );
        }
        if ids[&m.id.to_lowercase()] > 1 {
            m.read_only = true;
            m.warn(
                format!("Duplicate model ID {}.", m.id),
                format!("模型 ID 冲突 {}", m.id),
            );
        }
        for file in m.files.iter().filter(|f| f.project()) {
            seen.insert(format!("{}/{}", m.dir, file.path));
        }
    }
    if complete {
        cache.retain(|k, _| seen.contains(k))
    }
    if persist {
        if complete {
            index::write_index(&root, &lib, rebuild).map_err(|err| {
                AppError::new(
                    &err.code,
                    format!("The index needs a refresh. {err}"),
                    format!("索引待刷新，{}", err.zh_message),
                )
            })?;
            lib.indexed = true;
        } else {
            lib.warn(
                "The scan was incomplete. The previous index was left unchanged.",
                "扫描不完整，原有索引未更新",
            );
        }
    }
    Ok(lib)
}

#[cfg(test)]
mod tests {
    use super::{file_group, rebuild, scan};
    use crate::platform::fs::file_info;
    use crate::{
        SearchInput,
        image::{image, open_asset},
        index,
    };
    use std::fs;
    use std::io::{Cursor, Read, Write};
    #[cfg(unix)]
    use std::os::unix::fs::symlink;
    #[cfg(windows)]
    use std::os::windows::fs::symlink_dir as symlink;
    use std::path::Path;
    use tempfile::tempdir;
    use zip::{ZipWriter, write::SimpleFileOptions};

    #[test]
    fn rfc3339_nano_compatibility() {
        for (input, expected) in [
            (
                "2026-12-24T08:01:02.049459510+08:00",
                "2026-12-24T08:01:02.04945951+08:00",
            ),
            (
                "2026-12-24T08:01:02.120-05:00",
                "2026-12-24T08:01:02.12-05:00",
            ),
            ("2026-12-24T08:01:02.900Z", "2026-12-24T08:01:02.9Z"),
            ("2026-12-24T08:01:02.000Z", "2026-12-24T08:01:02Z"),
        ] {
            assert_eq!(
                super::timestamp(chrono::DateTime::parse_from_rfc3339(input).unwrap()),
                expected
            );
        }
    }

    fn put(root: &Path, file: &str, content: impl AsRef<[u8]>) {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn project(plates: &[usize]) -> Vec<u8> {
        let mut z = ZipWriter::new(Cursor::new(Vec::new()));
        let mut add = |name: &str, payload: &[u8]| {
            z.start_file(name, SimpleFileOptions::default()).unwrap();
            z.write_all(payload).unwrap();
        };
        add("3D/3dmodel.model",br#"<model><metadata name="Designer">Florisator</metadata><metadata name="Title">A &amp; B</metadata><resources/></model>"#);
        add(
            "Auxiliaries/.thumbnails/thumbnail_middle.png",
            b"\x89PNG\r\n\x1a\ncover",
        );
        add("Auxiliaries/Model Pictures/b.webp", b"RIFF0000WEBPVPsecond");
        add(
            "Auxiliaries/Model Pictures/a.png",
            b"\x89PNG\r\n\x1a\nfirst",
        );
        add(
            "Auxiliaries/Profile Pictures/b.webp",
            b"RIFF0000WEBPVPsecond",
        );
        add("Auxiliaries/Model Pictures/readme.txt", b"readme");
        add("Metadata/plate_no_light_1.png", b"not a plate");
        add("Metadata/plate_1_small.png", b"not a plate");
        for number in plates {
            add(
                &format!("Metadata/plate_{number}.png"),
                &[&b"\x89PNG\r\n\x1a\n"[..], number.to_string().as_bytes()].concat(),
            );
        }
        z.finish().unwrap().into_inner()
    }

    #[test]
    fn preview_groups_and_media() {
        let tmp = tempdir().unwrap();
        let root = tmp.path();
        let dir = if cfg!(windows) {
            "034.暴风战斧"
        } else {
            "034.暴风战斧 "
        };
        let url = "https://makerworld.cn/zh/models/123?x=+ab&y=2#profileId-336";
        put(
            root,
            "3D打印模型列表.org",
            format!("| 编号 | 名字 | URL |\n|---+---+---|\n| 034 | 新名称 | {url} |\n"),
        );
        let original = project(&[12, 1, 3]);
        let files = [
            ("同名+A.3MF", "original"),
            ("originals/同名+A.3MF", "original"),
            ("X2D/同名+A.3MF", "working"),
            ("working/子目录/同名+A.3MF", "working"),
            ("backup/同名+A.3MF", "other"),
            ("assets/photo.JPEG", "image"),
            ("record.Mp4", "video"),
        ];
        for (file, _) in files {
            put(root, &format!("{dir}/{file}"), &original)
        }
        for ignored in [
            "3D打印材料/secret.3mf",
            "ignored/secret.3mf",
            &format!("{dir}/.hidden/a.3mf"),
            &format!("{dir}/~temp.3mf"),
        ] {
            put(root, ignored, &original);
        }
        let cycle = symlink(root, root.join(dir).join("link"));
        if !(cfg!(windows)
            && cycle
                .as_ref()
                .is_err_and(|e| e.raw_os_error() == Some(1314)))
        {
            cycle.unwrap();
        }
        let lib = scan(root, false).unwrap();
        assert!(!lib.indexed);
        assert_eq!(lib.models.len(), 1);
        let m = lib.find("034").unwrap();
        assert_eq!(m.dir, dir);
        assert_eq!(m.name, "暴风战斧");
        assert_eq!(m.author, "Florisator");
        assert!(m.url.is_empty());
        assert_eq!(m.revision, "missing");
        assert_eq!(m.files.len(), files.len());
        for (name, group) in files {
            let f = m.find(name).unwrap();
            assert_eq!(f.group, group);
            if f.project() {
                assert_eq!(f.plates, [1, 3, 12]);
                assert!(f.has_cover);
                assert_eq!(f.pictures, 2);
                assert_eq!(f.title, "A & B");
            }
        }
        let f = m.find(files[0].0).unwrap();
        for (kind, n, ending) in [
            ("cover", 0, "cover"),
            ("plate", 0, "1"),
            ("plate", 12, "12"),
            ("picture", 1, "first"),
            ("picture", 2, "second"),
        ] {
            let (bytes, mime) = image(root, m, f, kind, n).unwrap();
            assert!(bytes.ends_with(ending.as_bytes()));
            assert_eq!(
                mime,
                if ending == "second" {
                    "image/webp"
                } else {
                    "image/png"
                }
            );
        }
        for (kind, n) in [("plate", 2), ("picture", 0), ("picture", 3), ("asset", 0)] {
            assert!(image(root, m, f, kind, n).is_err());
        }
        assert!(!root.join(".forge3d").exists());
        assert!(!root.join(dir).join("model.yaml").exists());
    }

    #[test]
    fn documents_and_designs_are_downloadable_only_under_assets() {
        let tmp = tempdir().unwrap();
        let root = tmp.path();
        for ext in [
            "avi", "mkv", "heic", "heif", "pdf", "txt", "md", "zip", "stl", "step", "stp", "obj",
            "dxf", "iges", "igs", "ply", "f3d", "scad", "gcode",
        ] {
            assert_eq!(file_group(&format!("assets/part.{ext}")), "asset");
            assert_eq!(
                file_group(&format!("ASSETS/sub/part.{}", ext.to_uppercase())),
                "asset"
            );
            assert_eq!(file_group(&format!("part.{ext}")), "");
            assert_eq!(file_group(&format!("working/assets/part.{ext}")), "");
        }
        for path in [
            "assets/../secret.txt",
            "assets/.hidden.md",
            "asset/part.stl",
            "assets/part.stl.exe",
            "assets/model.yaml",
            "assets/index.html",
        ] {
            assert_eq!(file_group(path), "", "{path}");
        }
        assert_eq!(file_group("assets/print.mp4"), "video");
        assert_eq!(file_group("assets/poster.jpg"), "image");
        assert_eq!(file_group("assets/project.3mf"), "other");

        // Even a ZIP containing real 3MF metadata and thumbnails stays opaque.
        let bytes = project(&[1]);
        let path = "assets/参考/工程 + 50%.ZIP";
        put(root, &format!("003.M/{path}"), &bytes);
        put(root, "003.M/notes.txt", "outside assets");
        put(root, "003.M/assets/ignored.html", "ignored");
        put(
            root,
            "003.M/model.yaml",
            format!(
                "cover: {path}\npreferred: {path}\nfiles:\n  - path: {path}\n    forked_from: original.3mf\n"
            ),
        );
        let lib = scan(root, true).unwrap();
        let m = lib.find("003").unwrap();
        assert_eq!(m.files.len(), 1);
        let f = m.find(path).unwrap();
        assert_eq!(f.group, "asset");
        assert_eq!(f.size, bytes.len() as u64);
        assert!(!f.project() && !f.has_cover && f.plates.is_empty() && f.pictures == 0);
        assert!(m.author.is_empty() && f.title.is_empty() && f.forked_from.is_empty());
        assert!(m.warnings.iter().any(|w| w.contains("Missing cover")));
        assert!(m.warnings.iter().any(|w| w.contains("Missing preferred")));
        assert!(index::cached_projects(root).unwrap().is_empty());
        for kind in ["asset", "cover", "plate", "picture"] {
            assert_eq!(image(root, m, f, kind, 1).unwrap_err().code, "INVALID_PATH");
        }
        let mut data = Vec::new();
        open_asset(root, m, f)
            .unwrap()
            .read_to_end(&mut data)
            .unwrap();
        assert_eq!(data, bytes);
        put(root, "003.M/assets/unlisted.txt", "not in snapshot");
        let mut forged = f.clone();
        forged.path = "assets/unlisted.txt".into();
        assert_eq!(open_asset(root, m, &forged).unwrap_err().code, "NOT_FOUND");
        forged.path = "notes.txt".into();
        assert_eq!(
            open_asset(root, m, &forged).unwrap_err().code,
            "INVALID_PATH"
        );
    }

    #[test]
    fn metadata_precedence_rebuild_and_warnings() {
        let tmp = tempdir().unwrap();
        let root = tmp.path();
        let file = "018.火箭/working/A.3mf";
        let yaml = "018.火箭/model.yaml";
        put(root, "3D打印模型列表.org", [0xff, 0xfe]);
        put(root, file, project(&[2]));
        put(
            root,
            yaml,
            r#"schema_version: 1
id: fixed
name: 阿尔忒弥斯
url: "https://example.org/path?x=+ab&y=2#profileId-12"
author: ""
tags: [玩具, PETG]
favorite: true
preferred: working/A.3mf
cover: assets/失效.png
files:
  - path: working/A.3mf
    forked_from: 原始.3mf
"#,
        );
        let lib = scan(root, true).unwrap();
        assert!(lib.indexed && index::indexed(root));
        let m = lib.find("018").unwrap();
        assert_eq!(m.id, "fixed");
        assert!(lib.warnings.is_empty());
        assert!(m.author.is_empty() && m.favorite);
        assert_eq!(m.name, "阿尔忒弥斯");
        assert_eq!(m.url, "https://example.org/path?x=+ab&y=2#profileId-12");
        assert_eq!(m.files[0].forked_from, "原始.3mf");
        assert_eq!(m.warnings.len(), 1);
        assert!(m.warnings[0].contains("Missing cover file"));
        assert!(m.clone().localized(true).warnings[0].contains("封面文件缺失"));
        assert_eq!(
            SearchInput {
                query: "petg".into(),
                ..Default::default()
            }
            .filter(lib.clone())
            .models
            .len(),
            1
        );

        let db = root.join(".forge3d/library.db");
        let db_id = || file_info(&fs::File::open(&db).unwrap()).unwrap().id;
        let prev = db_id();
        scan(root, true).unwrap();
        assert_eq!(prev, db_id());
        let cache = index::cached_projects(root).unwrap();
        assert_eq!(cache[0].0, file);
        assert_eq!(cache[0].1.pictures, 2);
        assert!(cache[0].1.has_cover);
        fs::remove_file(&db).unwrap();
        let fresh = rebuild(root).unwrap();
        assert_eq!(
            serde_json::to_value(&lib).unwrap(),
            serde_json::to_value(fresh).unwrap()
        );

        put(root, yaml, "url: null\n");
        let cleared = scan(root, false).unwrap();
        let m = cleared.find("018").unwrap();
        assert_eq!(m.name, "火箭");
        assert!(m.url.is_empty());
        assert_eq!(m.author, "Florisator");

        put(root, yaml, "schema_version: 99\n");
        let invalid = scan(root, false).unwrap();
        let m = invalid.find("018").unwrap();
        assert!(m.read_only && m.warnings[0].contains("Unsupported schema_version"));
        assert_eq!(m.files.len(), 1);
        assert_eq!(m.name, "火箭");
        assert!(m.url.is_empty());
        assert_eq!(m.author, "Florisator");
        assert!(m.clone().localized(true).warnings[0].contains("不支持的 schema_version"));
    }

    #[test]
    fn external_save_and_replacement() {
        let tmp = tempdir().unwrap();
        let root = tmp.path();
        let file = "001.模型/working/作品.3mf";
        put(root, file, project(&[1]));
        scan(root, false).unwrap();
        put(root, file, "partial");
        let partial = scan(root, false).unwrap();
        let f = &partial.models[0].files[0];
        assert_eq!(f.warning, "Updating");
        assert_eq!(f.zh_warning, "正在更新");
        assert_eq!(f.pictures, 2);
        assert_eq!(f.plates, [1]);
        put(root, "001.模型/.saving", project(&[1, 2]));
        fs::rename(root.join("001.模型/.saving"), root.join(file)).unwrap();
        let current = scan(root, false).unwrap();
        let m = &current.models[0];
        assert_eq!(m.files.len(), 1);
        assert!(m.files[0].warning.is_empty());
        assert_eq!(m.files[0].plates, [1, 2]);
        put(root, "001.模型/working/副本.3mf", project(&[1, 2]));
        let saved = scan(root, false).unwrap();
        assert_eq!(saved.models[0].files.len(), 2);
        assert!(
            saved.models[0]
                .files
                .iter()
                .all(|f| f.forked_from.is_empty())
        );
    }

    #[test]
    fn conflicts_and_links() {
        let tmp = tempdir().unwrap();
        let root = tmp.path();
        let outside = tempdir().unwrap();
        for name in ["001.A", "001.B", "002.C"] {
            put(root, &format!("{name}/model.yaml"), "id: same\n")
        }
        put(root, "003.安全/assets/cover.png", b"\x89PNG\r\n\x1a\ncover");
        put(root, "003.安全/assets/manual.pdf", b"inside");
        let lib = scan(root, false).unwrap();
        assert_eq!(lib.find("001").unwrap_err().code, "AMBIGUOUS");
        assert!(lib.models[..3].iter().all(|m| m.read_only));
        let m = lib.find("003").unwrap();
        let cover = m.find("assets/cover.png").unwrap();
        let manual = m.find("assets/manual.pdf").unwrap();
        assert!(image(root, m, cover, "asset", 0).is_ok());
        assert!(open_asset(root, m, manual).is_ok());
        let assets = root.join("003.安全/assets");
        fs::rename(&assets, root.join("003.安全/renamed")).unwrap();
        put(outside.path(), "cover.png", b"\x89PNG\r\n\x1a\nescaped");
        put(outside.path(), "manual.pdf", b"outside");
        let link = symlink(outside.path(), &assets);
        if cfg!(windows) && link.as_ref().is_err_and(|e| e.raw_os_error() == Some(1314)) {
            return;
        }
        link.unwrap();
        assert!(image(root, m, cover, "asset", 0).is_err());
        assert!(open_asset(root, m, manual).is_err());
        symlink(outside.path(), root.join(".forge3d")).unwrap();
        assert_eq!(scan(root, true).unwrap_err().code, "INVALID_PATH");
        assert!(!outside.path().join("library.db").exists());
    }

    // NTFS junctions are reparse points, but are not always reported as
    // symlinks. Creating them does not require Developer Mode or admin rights.
    #[cfg(windows)]
    #[test]
    fn reject_junctions_in_models_and_index() {
        let tmp = tempdir().unwrap();
        let root = tmp.path().join("library");
        fs::create_dir_all(root.join("001.A")).unwrap();
        put(tmp.path(), "outside/source.3mf", project(&[1]));
        for link in [r"library\001.A\working", r"library\.forge3d"] {
            let output = std::process::Command::new("cmd.exe")
                .current_dir(tmp.path())
                .args(["/d", "/c", "mklink", "/J", link, "outside"])
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            assert!(tmp.path().join(link).join("source.3mf").exists());
        }
        let lib = scan(&root, false).unwrap();
        assert!(lib.models[0].files.is_empty());
        assert!(crate::metadata::open_relative(&root, "001.A/working/source.3mf").is_err());
        assert!(!index::indexed(&root));
        assert_eq!(scan(&root, true).unwrap_err().code, "INVALID_PATH");
        assert!(!tmp.path().join("outside/library.db").exists());
    }
}
