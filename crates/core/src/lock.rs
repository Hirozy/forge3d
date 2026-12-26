//! Pin the destination and its ancestors through publication. A work folder
//! replaced by a link must never redirect a write outside the selected model.
use crate::metadata::{child_dir, open_dir};
use crate::platform::fs::{Directory, file_info, valid_component};
use crate::{AppError, Result};
use std::fs::File;
use std::io::{self, Read, Seek};
use std::ops::Deref;
use std::path::Path;
use uuid::Uuid;

#[cfg(unix)]
#[path = "lock/unix.rs"]
mod os;
#[cfg(windows)]
#[path = "lock/windows.rs"]
mod os;

pub struct LibraryLock {
    #[cfg(windows)]
    _lease: File,
    root: Directory,
}

impl Deref for LibraryLock {
    type Target = Directory;

    fn deref(&self) -> &Directory {
        &self.root
    }
}

/// All writers acquire the same lock even before an index exists. Closing the
/// descriptor releases the lock on every return path.
pub fn lock_library(root: &Path) -> Result<LibraryLock> {
    lock_directory(open_dir(root, "")?)
}

pub fn lock_directory(root: Directory) -> Result<LibraryLock> {
    #[cfg(unix)]
    root.lock()?;
    Ok(LibraryLock {
        #[cfg(windows)]
        _lease: os::lock_file(&root)?,
        root,
    })
}

pub fn valid_relative(path: &str) -> bool {
    path.split('/').all(valid_component)
}

pub fn work_dir(model: &Directory, sub: &str) -> Result<Directory> {
    if !valid_relative(sub) || !matches!(sub.split('/').next(), Some("working" | "X2D")) {
        return Err(AppError::new(
            "INVALID_PATH",
            "Choose a working folder.",
            "请选择工作目录",
        ));
    }
    let mut parent = model.try_clone()?;
    for part in sub.split('/') {
        parent = ensure_folder(&parent, part)?;
    }
    Ok(parent)
}

/// Create one checked child if needed, then open it without following links.
pub fn ensure_folder(parent: &Directory, name: &str) -> Result<Directory> {
    let child = match child_dir(parent, name) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if let Err(e) = os::create_dir(parent, name)
                && e.kind() != io::ErrorKind::AlreadyExists
            {
                return Err(e.into());
            }
            child_dir(parent, name)
        }
        result => result,
    };
    child.map_err(|_| {
        AppError::new(
            "INVALID_PATH",
            format!("The folder is unavailable or is a symbolic link. {name}"),
            format!("目录不可用或为符号链接 {name}"),
        )
    })
}

pub fn settings_folder(home: &Directory) -> Result<Directory> {
    if let Err(err) = os::create_dir(home, ".config")
        && err.kind() != io::ErrorKind::AlreadyExists
    {
        return Err(err.into());
    }
    ensure_folder(&crate::platform::fs::config_dir(home)?, "forge3d")
}

pub fn create_codex_dir(parent: &Directory) -> Result<Directory> {
    os::create_dir(parent, ".codex")?;
    Ok(crate::platform::fs::codex_dir(parent)?)
}

pub fn exists(dir: &Directory, name: &str) -> io::Result<bool> {
    if !valid_component(name) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    os::exists(dir, name)
}

/// Atomically expose a complete file (or a staged model directory), never
/// replacing an existing destination. Staging names are private to this module.
pub fn publish_new(dir: &Directory, stage: &str, name: &str) -> Result<()> {
    if !valid_component(name)
        || !stage.starts_with(".forge3d-")
        || stage.contains(['/', '\\', '\0'])
    {
        return Err(AppError::new(
            "INVALID_PATH",
            "Invalid file name.",
            "文件名无效",
        ));
    }
    rename_new(dir, stage, name)
}

fn rename_new(dir: &Directory, stage: &str, name: &str) -> Result<()> {
    match os::rename(dir, stage, name, false) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(AppError::new(
            "TARGET_EXISTS",
            format!("A file or folder already exists at {name}."),
            format!("文件或目录已存在 {name}"),
        )),
        Err(e) => Err(e.into()),
    }
}

/// Retain a handle to the original inode while the caller streams through a
/// duplicate. Cancellation can then clean up even with a write in flight.
pub struct PendingFile {
    pub dir: Directory,
    temp: String,
    file: File,
}

impl PendingFile {
    pub fn create(dir: Directory) -> io::Result<(Self, File)> {
        let temp = format!(".forge3d-{}.tmp", Uuid::new_v4());
        let file = os::create_upload(&dir, &temp)?;
        let pending = Self { dir, temp, file };
        let writer = pending.file.try_clone()?;
        Ok((pending, writer))
    }

    pub fn size(&self) -> io::Result<u64> {
        Ok(self.file.metadata()?.len())
    }

    /// Call only after closing the writer. The duplicate shares its offset
    /// with the pinned upload and never reopens the temporary path.
    pub fn reader(&self) -> io::Result<File> {
        let mut reader = self.file.try_clone()?;
        reader.rewind()?;
        Ok(reader)
    }

    pub fn publish(mut self, name: &str) -> Result<()> {
        let info = file_info(&self.file)?;
        if info.links != 1 || !os::matches_temp(&self.dir, &self.temp, info.id)? {
            return Err(AppError::new(
                "INVALID_FILE",
                "The temporary upload changed. Upload the file again.",
                "上传期间临时文件发生了变化，请重新上传",
            ));
        }
        #[cfg(windows)]
        os::unhide(&self.file)?;
        publish_new(&self.dir, &self.temp, name)?;
        self.temp.clear();
        Ok(())
    }
}

impl Drop for PendingFile {
    fn drop(&mut self) {
        if !self.temp.is_empty()
            && let Ok(info) = file_info(&self.file)
            && os::matches_temp(&self.dir, &self.temp, info.id).unwrap_or(false)
        {
            os::remove_temp(&self.dir, &self.temp);
        }
    }
}

/// Content and YAML are both written to an independent, same-directory
/// temporary file. Only existing metadata may be replaced, after rechecking
/// its revision. No hard link is ever created to a project.
pub fn publish(
    dir: &Directory,
    name: &str,
    src: impl Read,
    replace: bool,
    validate: impl FnOnce(u64) -> Result<()>,
) -> Result<()> {
    if !valid_component(name) || (replace && !matches!(name, "model.yaml" | "filament.yaml")) {
        return Err(AppError::new(
            "INVALID_PATH",
            "Invalid destination.",
            "目标文件无效",
        ));
    }
    write_atomic(dir, name, src, replace, validate)
}

pub fn publish_agent_file(
    dir: &Directory,
    name: &str,
    data: &[u8],
    replace: bool,
    validate: impl FnOnce() -> Result<()>,
) -> Result<()> {
    if !matches!(
        name,
        "AGENTS.md" | "CLAUDE.md" | "config.toml" | ".mcp.json"
    ) {
        return Err(AppError::new(
            "INVALID_PATH",
            "Invalid agent file.",
            "Agent 配置文件名无效。",
        ));
    }
    write_atomic(dir, name, data, replace, |_| validate())
}

pub fn publish_config(
    dir: &Directory,
    data: &[u8],
    replace: bool,
    validate: impl FnOnce() -> Result<()>,
) -> Result<()> {
    write_atomic(dir, "config.yaml", data, replace, |_| validate())
}

pub(crate) fn write_atomic(
    dir: &Directory,
    name: &str,
    mut src: impl Read,
    replace: bool,
    validate: impl FnOnce(u64) -> Result<()>,
) -> Result<()> {
    let tmp = format!(".forge3d-{}.tmp", Uuid::new_v4());
    let mut file = os::create_temp(dir, &tmp)?;
    let result = (|| {
        let written = io::copy(&mut src, &mut file)?;
        file.sync_all()?;
        drop(file);
        validate(written)?;
        if replace {
            os::rename(dir, &tmp, name, true)?;
            Ok(())
        } else {
            rename_new(dir, &tmp, name)
        }
    })();
    if result.is_err() {
        os::remove_temp(dir, &tmp);
    }
    result
}

#[derive(PartialEq)]
pub(crate) struct Fingerprint {
    id: (u64, u64),
    size: u64,
    modified: std::time::SystemTime,
    #[cfg(unix)]
    changed: (i64, i64),
}

pub(crate) fn fingerprint(file: &File) -> io::Result<Fingerprint> {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata()?;
    Ok(Fingerprint {
        id: file_info(file)?.id,
        size: meta.len(),
        modified: meta.modified()?,
        #[cfg(unix)]
        changed: (meta.ctime(), meta.ctime_nsec()),
    })
}

pub fn copy_checked(
    src: &mut File,
    dir: &Directory,
    name: &str,
    check: impl FnOnce() -> io::Result<File>,
) -> Result<()> {
    if !src.metadata()?.is_file() {
        return Err(AppError::new(
            "INVALID_PATH",
            "The source must be a regular file.",
            "来源必须为普通文件",
        ));
    }
    #[cfg(windows)]
    let _pin = os::pin_source(src)?;
    let before = fingerprint(src)?;
    publish(dir, name, src, false, |written| {
        if written == before.size
            && check()
                .and_then(|file| fingerprint(&file))
                .is_ok_and(|now| now == before)
        {
            Ok(())
        } else {
            Err(AppError::new(
                "SOURCE_CHANGED",
                "The source changed during copying. Save it and try again.",
                "复制期间原文件发生了变化，请保存后重试",
            ))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn same_size_and_timestamp_do_not_hide_source_replacement() {
        let root = tempfile::tempdir().unwrap();
        let first = root.path().join("first.3mf");
        let second = root.path().join("second.3mf");
        fs::write(&first, "same").unwrap();
        fs::write(&second, "size").unwrap();
        let mut source = File::open(&first).unwrap();
        let modified = source.metadata().unwrap().modified().unwrap();
        File::options()
            .write(true)
            .open(&second)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        let dir = open_dir(root.path(), "").unwrap();
        let error =
            copy_checked(&mut source, &dir, "copy.3mf", || File::open(&second)).unwrap_err();
        assert_eq!(error.code, "SOURCE_CHANGED");
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 2);
    }

    #[test]
    fn no_clobber_for_complete_model_directories() {
        let root = tempfile::tempdir().unwrap();
        let stage = root.path().join(".forge3d-import-staging");
        let target = root.path().join("001.模型");
        fs::create_dir(&stage).unwrap();
        fs::create_dir(&target).unwrap();
        fs::write(target.join("original.3mf"), "existing").unwrap();
        let dir = open_dir(root.path(), "").unwrap();
        let err = publish_new(&dir, ".forge3d-import-staging", "001.模型").unwrap_err();
        assert_eq!(err.code, "TARGET_EXISTS");
        assert_eq!(fs::read(target.join("original.3mf")).unwrap(), b"existing");
        assert!(stage.exists());
    }
}
