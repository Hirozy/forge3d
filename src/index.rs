//! The index is an expendable snapshot. Authoritative names, tags and fork
//! relationships always come from files on disk. Keep the original Go schema.
use crate::{AppError, FileEntry, Library, Result};
use rusqlite::{Connection, OpenFlags, params};
use sha2::{Digest, Sha256};
use std::fs;
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;

const DIR: &str = ".forge3d";
const DB: &str = "library.db";

pub fn indexed(root: &Path) -> bool {
    let dir = root.join(DIR);
    dir.symlink_metadata().is_ok_and(|st| st.is_dir())
        && dir.join(DB).symlink_metadata().is_ok_and(|st| st.is_file())
}

fn open_snapshot(path: &Path) -> Result<Connection> {
    let mut uri = url::Url::from_file_path(path)
        .map_err(|_| AppError::new("INVALID_PATH", "Invalid index path.", "索引路径无效"))?;
    uri.set_query(Some("mode=ro&immutable=1"));
    let conn = Connection::open_with_flags(
        uri.as_str(),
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

pub fn write_index(root: &Path, lib: &Library, rebuild: bool) -> Result<()> {
    let dir = root.canonicalize()?.join(DIR);
    match fs::DirBuilder::new().mode(0o700).create(&dir) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e.into()),
        _ => (),
    }
    if !dir.symlink_metadata()?.is_dir() {
        return Err(AppError::new(
            "INVALID_PATH",
            format!("Invalid index folder {}.", dir.display()),
            format!("索引目录无效 {}", dir.display()),
        ));
    }
    let digest = snapshot_digest(lib)?;
    let dest = dir.join(DB);
    match dest.symlink_metadata() {
        Ok(st) if !st.is_file() => {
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
    build(stage.path(), lib, &digest)?;
    stage.persist(&dest).map_err(|e| e.error)?;
    Ok(())
}

fn build(path: &Path, lib: &Library, digest: &str) -> Result<()> {
    let mut db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    let tx = db.transaction()?;
    tx.execute_batch(
        "
        CREATE TABLE models(dir TEXT PRIMARY KEY, number TEXT, name TEXT, data BLOB);
        CREATE INDEX model_number ON models(number);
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
                model.number,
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
    fn digest_keeps_legacy_json_encoding() {
        let model = Model {
            name: "A&B<中文>\u{2028}\u{2029}".into(),
            ..Default::default()
        };
        let lib = Library {
            models: vec![model],
            ..Default::default()
        };
        let legacy = r#"[{"id":"","number":"","dir":"","name":"A\u0026B\u003c中文\u003e\u2028\u2029","url":"","author":"","category":"","tags":[],"favorite":false,"notes":"","cover":"","preferred":"","files":[],"revision":""}]"#;
        assert_eq!(
            snapshot_digest(&lib).unwrap(),
            format!("{:x}", Sha256::digest(legacy))
        );
    }
}
