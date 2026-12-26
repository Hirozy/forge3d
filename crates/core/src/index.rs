//! The index is an expendable snapshot. Authoritative names, tags and fork
//! relationships always come from files on disk. Rebuild it when the model layout changes.
#[cfg(windows)]
use crate::platform::fs::{file_info, is_reparse_point, open_root};
use crate::{AppError, FileEntry, Library, Result};
use rusqlite::{Connection, OpenFlags, params};
use sha2::{Digest, Sha256};
use std::fs;
use std::io;
#[cfg(unix)]
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;

const DIR: &str = ".forge3d";
const DB: &str = "library.db";

#[cfg(unix)]
pub fn indexed(root: &Path) -> bool {
    let dir = root.join(DIR);
    dir.symlink_metadata().is_ok_and(|st| st.is_dir())
        && dir.join(DB).symlink_metadata().is_ok_and(|st| st.is_file())
}

#[cfg(windows)]
pub fn indexed(root: &Path) -> bool {
    open_root(&root.join(DIR))
        .and_then(|dir| crate::metadata::child_file(&dir, DB))
        .is_ok()
}

fn connect(path: &Path, flags: OpenFlags) -> rusqlite::Result<Connection> {
    #[cfg(windows)]
    {
        Connection::open_with_flags_and_vfs(path, flags, "win32-longpath")
    }
    #[cfg(unix)]
    {
        Connection::open_with_flags(path, flags)
    }
}

// SQLite opens a path independently. On Windows keep the checked file and all
// ancestors pinned until that open completes, including for temporary writes.
#[cfg(windows)]
fn pin_file(path: &Path) -> io::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    let file = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let st = file.metadata()?;
    if is_reparse_point(&st) || !st.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid index file",
        ));
    }
    Ok(file)
}

fn open_snapshot(path: &Path) -> Result<Connection> {
    let invalid = || AppError::new("INVALID_PATH", "Invalid index path.", "索引路径无效");
    #[cfg(unix)]
    let uri = {
        let mut uri = url::Url::from_file_path(path).map_err(|_| invalid())?;
        uri.set_query(Some("mode=ro&immutable=1"));
        String::from(uri)
    };
    #[cfg(windows)]
    let _dir = open_root(path.parent().ok_or_else(invalid)?)?;
    #[cfg(windows)]
    let _file = pin_file(path)?;
    #[cfg(windows)]
    let uri = {
        // Preserve verbatim drive and UNC prefixes. Normal file URLs lose
        // the extended prefix and SQLite rejects remote URL authorities.
        let encoded = path
            .to_str()
            .ok_or_else(invalid)?
            .replace('%', "%25")
            .replace('?', "%3F")
            .replace('#', "%23");
        format!("file:{encoded}?mode=ro&immutable=1")
    };
    let conn = connect(
        Path::new(&uri),
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    conn.pragma_update(None, "trusted_schema", false)?;
    Ok(conn)
}

pub fn cached_projects(root: &Path) -> Result<Vec<(String, FileEntry)>> {
    let db = open_snapshot(&root.canonicalize()?.join(DIR).join(DB))?;
    let mut statement = db.prepare("SELECT dir, data FROM files WHERE length(data) <= 1048576")?;
    let mut rows = statement.query([])?;
    let mut entries = vec![];
    while let Some(row) = rows.next()? {
        let dir: String = row.get(0)?;
        let data: Vec<u8> = row.get(1)?;
        if let Ok(f) = serde_json::from_slice::<FileEntry>(&data)
            && f.project()
            && f.warning.is_empty()
        {
            entries.push((format!("{dir}/{}", f.path), f));
        }
    }
    Ok(entries)
}

fn matches_snapshot(path: &Path, digest: &str) -> bool {
    let Ok(db) = open_snapshot(path) else {
        return false;
    };
    db.query_row("SELECT digest FROM snapshot", [], |r| r.get::<_, String>(0))
        .is_ok_and(|saved| saved == digest)
}

// Keep the previous encoding/json fingerprint, including HTML escapes. The
// existing index stays untouched on the first unchanged scan after an upgrade.
fn snapshot_digest(lib: &Library) -> Result<String> {
    let json = serde_json::to_string(&lib.models)?;
    let mut hash = Sha256::new();
    let mut start = 0;
    for (i, c) in json.match_indices(['&', '<', '>', '\u{2028}', '\u{2029}']) {
        hash.update(&json.as_bytes()[start..i]);
        hash.update(match c {
            "&" => "\\u0026",
            "<" => "\\u003c",
            ">" => "\\u003e",
            "\u{2028}" => "\\u2028",
            _ => "\\u2029",
        });
        start = i + c.len();
    }
    hash.update(&json.as_bytes()[start..]);
    Ok(format!("{:x}", hash.finalize()))
}

fn index_file(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    if is_reparse_point(meta) {
        return false;
    }
    meta.is_file()
}

pub fn write_index(root: &Path, lib: &Library, rebuild: bool) -> Result<()> {
    let dir = root.canonicalize()?.join(DIR);
    #[cfg(unix)]
    let create = fs::DirBuilder::new().mode(0o700).create(&dir);
    #[cfg(windows)]
    let create = fs::create_dir(&dir);
    match create {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e.into()),
        _ => (),
    }
    let is_dir = dir.symlink_metadata()?.is_dir();
    #[cfg(windows)]
    let pinned = open_root(&dir);
    #[cfg(windows)]
    let is_dir = is_dir && pinned.is_ok();
    if !is_dir {
        return Err(AppError::new(
            "INVALID_PATH",
            format!("Invalid index folder {}.", dir.display()),
            format!("索引目录无效 {}", dir.display()),
        ));
    }
    let digest = snapshot_digest(lib)?;
    let dest = dir.join(DB);
    match dest.symlink_metadata() {
        Ok(st) if !index_file(&st) => {
            return Err(AppError::new(
                "INVALID_PATH",
                format!("Invalid index file {}.", dest.display()),
                format!("索引文件无效 {}", dest.display()),
            ));
        }
        Ok(_) if !rebuild && matches_snapshot(&dest, &digest) => return Ok(()),
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
        _ => (),
    }
    // Build a separate SQLite file so failed writes do not affect readers.
    let stage = tempfile::Builder::new()
        .prefix(".index-")
        .suffix(".db")
        .tempfile_in(&dir)?;
    #[cfg(windows)]
    let pinned_stage = pin_file(stage.path())?;
    #[cfg(windows)]
    if file_info(&pinned_stage)?.id != file_info(stage.as_file())?.id {
        return Err(AppError::new(
            "INVALID_PATH",
            "The index file changed.",
            "索引文件已变化",
        ));
    }
    build(stage.path(), lib, &digest)?;
    #[cfg(windows)]
    drop(pinned_stage);
    stage.persist(&dest).map_err(|e| e.error)?;
    Ok(())
}

fn build(path: &Path, lib: &Library, digest: &str) -> Result<()> {
    let mut db = connect(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    let tx = db.transaction()?;
    tx.execute_batch(
        "
        CREATE TABLE models(dir TEXT PRIMARY KEY, id TEXT, name TEXT, data BLOB);
        CREATE INDEX model_id ON models(id);
        CREATE TABLE files(dir TEXT, path TEXT, data BLOB, PRIMARY KEY(dir,path));
        CREATE TABLE snapshot(digest TEXT);",
    )?;
    tx.execute("INSERT INTO snapshot VALUES (?)", [digest])?;
    {
        let mut model_row = tx.prepare("INSERT INTO models VALUES(?,?,?,?)")?;
        let mut file_row = tx.prepare("INSERT INTO files VALUES(?,?,?)")?;
        for model in &lib.models {
            let mut record = model.clone();
            record.files.clear();
            model_row.execute(params![
                model.dir,
                model.id,
                model.name,
                serde_json::to_vec(&record)?
            ])?;
            for file in &model.files {
                file_row.execute(params![model.dir, file.path, serde_json::to_vec(file)?])?;
            }
        }
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Model;

    #[test]
    fn index_path_round_trip() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("模型库 + 100% #1 & 2");
        fs::create_dir(&root).unwrap();
        let lib = Library::default();
        write_index(&root, &lib, false).unwrap();
        assert!(indexed(&root));
        assert!(cached_projects(&root).unwrap().is_empty());
        let db = root.canonicalize().unwrap().join(DIR).join(DB);
        assert!(matches_snapshot(&db, &snapshot_digest(&lib).unwrap()));
        write_index(&root, &lib, true).unwrap();
        assert!(cached_projects(&root).unwrap().is_empty());
        assert_eq!(fs::read_dir(root.join(DIR)).unwrap().count(), 1);
    }

    #[test]
    fn attachments_are_indexed_without_entering_the_project_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let dir = root.join("Sample/assets");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            root.join("Sample/model.yaml"),
            "id: 935bb062-4b5e-4527-b12d-60ea3ddc8b44\n",
        )
        .unwrap();
        let manual = dir.join("guide.pdf");
        fs::write(&manual, b"v1").unwrap();
        let path = root.canonicalize().unwrap().join(DIR).join(DB);
        let read_entry = || {
            let db = open_snapshot(&path).unwrap();
            db.query_row(
                "SELECT data FROM files WHERE dir = ? AND path = ?",
                ["Sample", "assets/guide.pdf"],
                |row| row.get::<_, Vec<u8>>(0),
            )
            .map(|data| serde_json::from_slice::<FileEntry>(&data).unwrap())
        };
        crate::scan::scan(root, true).unwrap();
        let entry = read_entry().unwrap();
        assert_eq!(entry.group, "asset");
        assert_eq!(entry.size, 2);
        assert!(cached_projects(root).unwrap().is_empty());
        fs::write(&manual, b"updated").unwrap();
        crate::scan::scan(root, true).unwrap();
        assert_eq!(read_entry().unwrap().size, 7);
        fs::remove_file(&manual).unwrap();
        crate::scan::rebuild(root).unwrap();
        assert!(matches!(
            read_entry(),
            Err(rusqlite::Error::QueryReturnedNoRows)
        ));
    }

    #[test]
    fn digest_keeps_legacy_json_encoding() {
        let model = Model {
            name: "A&B<中文>\u{2028}\u{2029}".into(),
            ..Default::default()
        };
        let lib = Library {
            models: vec![model],
            ..Default::default()
        };
        let legacy = r#"[{"id":"","dir":"","name":"A\u0026B\u003c中文\u003e\u2028\u2029","url":"","author":"","category":"","tags":[],"favorite":false,"notes":"","cover":"","preferred":"","files":[],"revision":""}]"#;
        assert_eq!(
            snapshot_digest(&lib).unwrap(),
            format!("{:x}", Sha256::digest(legacy))
        );
    }
}
