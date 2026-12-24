//! Keep the directory descriptors open from validation through publication.
//! In particular, replacing a work directory with a symlink during a copy
//! must not redirect the write to the original file or outside the model.
use crate::{AppError, Result, metadata::open_dir};
use rustix::fs::{self, AtFlags, Mode, OFlags, RenameFlags};
use rustix::io::Errno;
use std::fs::{File, Metadata};
use std::io::{self, Read};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use uuid::Uuid;

/// All writers lock the library directory, even before an index exists.
/// Closing the descriptor releases the lock in every return path.
pub fn lock_library(root: &Path) -> Result<File> {
    let file = open_dir(root, "")?;
    file.lock()?;
    Ok(file)
}

pub fn valid_relative(path: &str) -> bool {
    !path.contains(['\\', '\0', '\r', '\n'])
        && path
            .split('/')
            .all(|part| !part.trim().is_empty() && !part.starts_with(['.', '~']))
}

pub fn work_dir(model: &File, sub: &str) -> Result<File> {
    if !valid_relative(sub) || !matches!(sub.split('/').next(), Some("working" | "X2D")) {
        return Err(AppError::new(
            "INVALID_PATH",
            "Choose a working folder.",
            "请选择工作目录",
        ));
    }
    let mut parent = model.try_clone()?;
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    for part in sub.split('/') {
        let open = || fs::openat(&parent, part, flags, Mode::empty());
        let child = match open() {
            Err(Errno::NOENT) => {
                match fs::mkdirat(&parent, part, Mode::from_raw_mode(0o755)) {
                    Ok(()) | Err(Errno::EXIST) => {}
                    Err(e) => return Err(io::Error::from(e).into()),
                }
                open()
            }
            result => result,
        };
        parent = child.map(File::from).map_err(|_| {
            AppError::new(
                "INVALID_PATH",
                format!("The folder is unavailable or is a symbolic link. {sub}"),
                format!("目录不可用或为符号链接 {sub}"),
            )
        })?;
    }
    Ok(parent)
}

pub fn exists(dir: &File, name: &str) -> io::Result<bool> {
    match fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(_) => Ok(true),
        Err(Errno::NOENT) => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// Atomically expose a complete file (or a staged model directory), never
/// replacing an existing destination. macOS maps NOREPLACE to RENAME_EXCL.
pub fn publish_new(dir: &File, stage: &str, name: &str) -> Result<()> {
    match fs::renameat_with(dir, stage, dir, name, RenameFlags::NOREPLACE) {
        Ok(()) => Ok(()),
        Err(Errno::EXIST) => Err(AppError::new(
            "TARGET_EXISTS",
            format!("A file or folder already exists at {name}."),
            format!("文件或目录已存在 {name}"),
        )),
        Err(e) => Err(io::Error::from(e).into()),
    }
}

/// Content and YAML are both written to an independent, same-directory
/// temporary file. Only existing metadata may be replaced, after rechecking
/// its revision. No hard link is ever created to a project.
pub fn publish(
    dir: &File,
    name: &str,
    mut src: impl Read,
    replace: bool,
    validate: impl FnOnce(u64) -> Result<()>,
) -> Result<()> {
    let tmp = format!(".forge3d-{}.tmp", Uuid::new_v4());
    let mut file = File::from(
        fs::openat(
            dir,
            tmp.as_str(),
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC,
            Mode::from_raw_mode(0o600),
        )
        .map_err(io::Error::from)?,
    );
    let result = (|| {
        let written = io::copy(&mut src, &mut file)?;
        file.sync_all()?;
        drop(file);
        validate(written)?;
        if replace {
            fs::renameat(dir, tmp.as_str(), dir, name).map_err(io::Error::from)?;
            Ok(())
        } else {
            publish_new(dir, &tmp, name)
        }
    })();
    if result.is_err() {
        let _ = fs::unlinkat(dir, tmp.as_str(), AtFlags::empty());
    }
    result
}

pub fn copy_checked(
    src: &mut File,
    dir: &File,
    name: &str,
    check: impl FnOnce() -> io::Result<Metadata>,
) -> Result<()> {
    let before = src.metadata()?;
    if !before.is_file() {
        return Err(AppError::new(
            "INVALID_PATH",
            "The source must be a regular file.",
            "来源必须为普通文件",
        ));
    }
    publish(dir, name, src, false, |written| {
        if written == before.len()
            && check().is_ok_and(|now| {
                now.dev() == before.dev()
                    && now.ino() == before.ino()
                    && now.len() == before.len()
                    && now.mtime() == before.mtime()
                    && now.mtime_nsec() == before.mtime_nsec()
                    && now.ctime() == before.ctime()
                    && now.ctime_nsec() == before.ctime_nsec()
            })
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
