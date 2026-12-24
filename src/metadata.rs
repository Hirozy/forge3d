use crate::{AppError, OrgEntry, Result};
use rustix::fs::{self, AtFlags, FileType, Mode, OFlags};
use serde_yaml::{Mapping, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

const DIR_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

fn check_name(name: &str) -> io::Result<()> {
    if name.trim().is_empty()
        || name.starts_with(['.', '~'])
        || name.contains(['/', '\\', '\0', '\n', '\r'])
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid path component",
        ));
    }
    Ok(())
}

// A directory handle pins each parent while opening the next component. Never
// follow links or pass the whole user-supplied relative path to openat.
pub fn open_dir(root: &Path, rel: &str) -> io::Result<File> {
    let mut current = File::from(fs::open(root, DIR_FLAGS, Mode::empty())?);
    if !rel.is_empty() {
        for name in rel.split('/') {
            current = child_dir(&current, name)?;
        }
    }
    Ok(current)
}

pub fn child_dir(parent: &File, name: &str) -> io::Result<File> {
    check_name(name)?;
    Ok(fs::openat(parent, name, DIR_FLAGS, Mode::empty())?.into())
}

pub fn child_file(parent: &File, name: &str) -> io::Result<File> {
    check_name(name)?;
    let stat = fs::statat(parent, name, AtFlags::SYMLINK_NOFOLLOW)?;
    if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected a regular file",
        ));
    }
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
    let file = File::from(fs::openat(parent, name, flags, Mode::empty())?);
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected a regular file",
        ));
    }
    Ok(file)
}

pub fn open_relative(root: &Path, rel: &str) -> io::Result<File> {
    if rel.starts_with('/') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected a relative path",
        ));
    }
    let (parents, file) = rel.rsplit_once('/').unwrap_or(("", rel));
    child_file(&open_dir(root, parents)?, file)
}

pub fn metadata_bytes(dir: &Path, name: &str, limit: u64) -> Result<Option<Vec<u8>>> {
    read_metadata(&open_dir(dir, "")?, name, limit)
}

pub fn read_metadata(dir: &File, name: &str, limit: u64) -> Result<Option<Vec<u8>>> {
    let file = match child_file(dir, name) {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) if err.kind() == io::ErrorKind::InvalidInput => {
            return Err(AppError::new(
                "IO_ERROR",
                format!("{name} is not a regular file."),
                format!("{name} 不是普通文件"),
            ));
        }
        Err(err) => return Err(err.into()),
    };
    let mut data = Vec::new();
    file.take(limit + 1).read_to_end(&mut data)?;
    if data.len() as u64 > limit {
        let mib = limit >> 20;
        return Err(AppError::new(
            "IO_ERROR",
            format!("{name} exceeds {mib} MiB."),
            format!("{name} 超过 {mib} MiB"),
        ));
    }
    Ok(Some(data))
}

pub fn yaml_revision(data: Option<&[u8]>) -> String {
    data.map_or_else(
        || "missing".to_owned(),
        |b| format!("{:x}", Sha256::digest(b)),
    )
}

pub fn valid_number(number: &str) -> bool {
    number.len() >= 3 && number.bytes().all(|v| v.is_ascii_digit())
}

pub fn read_org(root: &Path) -> Result<BTreeMap<String, OrgEntry>> {
    let mut rows = BTreeMap::new();
    let Some(data) = metadata_bytes(root, "3D打印模型列表.org", 16 << 20)? else {
        return Ok(rows);
    };
    let text = std::str::from_utf8(&data).map_err(|_| {
        AppError::new(
            "IO_ERROR",
            "The Org list is not UTF-8.",
            "Org 清单不是 UTF-8 编码",
        )
    })?;
    for line in text.lines() {
        let Some(columns) = line.trim().strip_prefix('|') else {
            continue;
        };
        let mut columns = columns.split('|').map(str::trim);
        let (Some(number), Some(name), Some(link)) =
            (columns.next(), columns.next(), columns.next())
        else {
            continue;
        };
        if !valid_number(number) {
            continue;
        }
        let url = link
            .strip_prefix("[[")
            .and_then(|v| v.strip_suffix("]]"))
            .and_then(|v| v.split("][").next())
            .unwrap_or(link);
        let conflict = rows.contains_key(number);
        rows.insert(
            number.to_owned(),
            OrgEntry {
                name: name.to_owned(),
                url: url.to_owned(),
                conflict,
            },
        );
    }
    Ok(rows)
}

// Keep the whole mapping for roundtripping unknown fields. Presence is
// significant: a null or empty string intentionally masks inherited values.
pub fn parse_model_metadata(data: &[u8]) -> Result<Mapping> {
    let value: Value = serde_yaml::from_slice(data)?;
    let Value::Mapping(doc) = value else {
        return Err(AppError::new(
            "INVALID_METADATA",
            "The top level of the YAML document must be a mapping.",
            "顶层必须是对象",
        ));
    };
    if let Some(v) = doc.get("schema_version")
        && v.as_u64() != Some(1)
    {
        let version = v
            .as_i64()
            .map(|n| n.to_string())
            .unwrap_or_else(|| v.as_str().unwrap_or("?").to_owned());
        return Err(AppError::new(
            "INVALID_METADATA",
            format!("Unsupported schema_version {version}."),
            format!("不支持的 schema_version {version}"),
        ));
    }
    if let Some(number) = doc.get("number")
        && !valid_number(&scalar(number))
    {
        return Err(AppError::new(
            "INVALID_METADATA",
            "The model number must contain at least three digits.",
            "编号应为至少三位数字",
        ));
    }
    for key in [
        "id",
        "name",
        "url",
        "author",
        "category",
        "notes",
        "cover",
        "preferred",
    ] {
        if doc.get(key).is_some_and(|v| !is_scalar(v)) {
            return Err(invalid_field(key));
        }
    }
    if doc
        .get("favorite")
        .is_some_and(|v| !v.is_null() && !v.is_bool())
    {
        return Err(invalid_field("favorite"));
    }
    if let Some(tags) = doc.get("tags").filter(|v| !v.is_null())
        && !tags
            .as_sequence()
            .is_some_and(|values| values.iter().all(is_scalar))
    {
        return Err(invalid_field("tags"));
    }
    if let Some(files) = doc.get("files").filter(|v| !v.is_null()) {
        for file in files.as_sequence().ok_or_else(|| invalid_field("files"))? {
            if !file.is_mapping()
                || ["path", "forked_from"]
                    .iter()
                    .any(|key| file.get(*key).is_some_and(|v| !is_scalar(v)))
            {
                return Err(invalid_field("files"));
            }
        }
    }
    Ok(doc)
}

fn invalid_field(key: &str) -> AppError {
    AppError::new(
        "INVALID_METADATA",
        format!("Invalid value for {key}."),
        format!("{key} 的值无效"),
    )
}

fn is_scalar(value: &Value) -> bool {
    matches!(
        value,
        Value::String(_) | Value::Null | Value::Bool(_) | Value::Number(_)
    )
}

pub fn scalar(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn protected_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let path = dir.path().join("model.yaml");
        assert_eq!(yaml_revision(None), "missing");
        assert_ne!(yaml_revision(Some(&[])), yaml_revision(None));
        assert!(
            metadata_bytes(dir.path(), "model.yaml", 100)
                .unwrap()
                .is_none()
        );
        std::fs::write(other.path().join("source"), "name: test").unwrap();
        symlink(other.path().join("source"), &path).unwrap();
        assert!(metadata_bytes(dir.path(), "model.yaml", 100).is_err());
        symlink(other.path(), dir.path().join("linked")).unwrap();
        for bad in [
            "../x",
            "/source",
            "linked/source",
            "model.yaml",
            ".secret",
            "~/x",
            "test//file",
        ] {
            assert!(open_relative(dir.path(), bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn reject_bad_metadata() {
        for input in [
            "",
            "name: [x]",
            "name: invalid\n---\nname: ignore",
            "number: '03'",
            "files: {a: b}",
            "favorite: [false]",
            "schema_version: 12",
        ] {
            assert!(parse_model_metadata(input.as_bytes()).is_err(), "{input}");
        }
        let yaml = parse_model_metadata(b"number: '034'\nunknown: [a, b]\nurl: null").unwrap();
        assert_eq!(yaml["number"], "034");
        assert!(yaml.contains_key("url"));
    }
}
