use crate::platform::fs::{Directory, open_root};
pub use crate::platform::fs::{child_dir, child_file};
use crate::{AppError, Result};
use serde_yaml::{Mapping, Value};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

// Each step is relative to a pinned parent. Never follow links or resolve an
// entire untrusted relative path in one operation.
pub fn open_dir(root: &Path, rel: &str) -> io::Result<Directory> {
    let mut current = open_root(root)?;
    if !rel.is_empty() {
        for name in rel.split('/') {
            current = child_dir(&current, name)?;
        }
    }
    Ok(current)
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

pub fn read_metadata(dir: &Directory, name: &str, limit: u64) -> Result<Option<Vec<u8>>> {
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
                || ["path", "forked_from", "notes"]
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
    #[cfg(unix)]
    use std::os::unix::fs::{symlink as symlink_file, symlink as symlink_dir};
    #[cfg(windows)]
    use std::os::windows::fs::{symlink_dir, symlink_file};

    #[test]
    fn protected_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let path = dir.path().join("model.yaml");
        let handle = open_dir(dir.path(), "").unwrap();
        assert_eq!(yaml_revision(None), "missing");
        assert_ne!(yaml_revision(Some(&[])), yaml_revision(None));
        assert!(read_metadata(&handle, "model.yaml", 100).unwrap().is_none());
        std::fs::write(other.path().join("source"), "name: test").unwrap();
        // Windows may restrict creation of symbolic links. Exercise ordinary
        // invalid directory/file paths even on those installations.
        let link = symlink_file(other.path().join("source"), &path);
        if cfg!(windows) && link.as_ref().is_err_and(|e| e.raw_os_error() == Some(1314)) {
            std::fs::create_dir(&path).unwrap();
        } else {
            link.unwrap();
            symlink_dir(other.path(), dir.path().join("linked")).unwrap();
        }
        assert!(read_metadata(&handle, "model.yaml", 100).is_err());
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
