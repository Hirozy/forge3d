use crate::platform::fs::Directory;
use rustix::fs::{self, AtFlags, Mode, OFlags, RenameFlags};
use rustix::io::Errno;
use std::{fs::File, io};

pub(super) fn create_dir(parent: &Directory, name: &str) -> io::Result<()> {
    Ok(fs::mkdirat(parent, name, Mode::from_raw_mode(0o755))?)
}

pub(super) fn exists(dir: &Directory, name: &str) -> io::Result<bool> {
    match fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(_) => Ok(true),
        Err(Errno::NOENT) => Ok(false),
        Err(e) => Err(e.into()),
    }
}

pub(super) fn create_temp(dir: &Directory, name: &str) -> io::Result<File> {
    create_exclusive(dir, name, OFlags::WRONLY)
}

pub(super) fn create_upload(dir: &Directory, name: &str) -> io::Result<File> {
    create_exclusive(dir, name, OFlags::RDWR)
}

fn create_exclusive(dir: &Directory, name: &str, access: OFlags) -> io::Result<File> {
    Ok(fs::openat(
        dir,
        name,
        access | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC,
        Mode::from_raw_mode(0o600),
    )?
    .into())
}

pub(super) fn matches_temp(dir: &Directory, name: &str, id: (u64, u64)) -> io::Result<bool> {
    let st = fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW)?;
    Ok((st.st_dev as u64, st.st_ino) == id)
}

pub(super) fn remove_temp(dir: &Directory, name: &str) {
    let _ = fs::unlinkat(dir, name, AtFlags::empty());
}

pub(super) fn rename(dir: &Directory, stage: &str, name: &str, replace: bool) -> io::Result<()> {
    if replace {
        fs::renameat(dir, stage, dir, name)?;
    } else {
        // On macOS rustix maps NOREPLACE to RENAME_EXCL.
        fs::renameat_with(dir, stage, dir, name, RenameFlags::NOREPLACE)?;
    }
    Ok(())
}
