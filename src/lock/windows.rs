use crate::platform::fs::{Directory, file_info};
use std::fs::{self, File};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use windows_sys::Win32::Foundation::{GENERIC_READ, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_REPARSE_POINT, FILE_BASIC_INFO,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, FileBasicInfo, MOVEFILE_REPLACE_EXISTING, MoveFileExW, ReOpenFile,
    SetFileInformationByHandle,
};

/// LockFileEx only works on files. All writers open the same non-truncated
/// file; no handle shares DELETE, so the lock cannot be swapped or unlinked
/// while another process is waiting. Scans never open or create this file.
pub(super) fn lock_file(dir: &Directory) -> io::Result<File> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .attributes(FILE_ATTRIBUTE_HIDDEN)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(dir.path().join(".forge3d-write.lock"))?;
    let meta = file.metadata()?;
    if !meta.is_file()
        || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || file_info(&file)?.links != 1
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid library lock file",
        ));
    }
    file.lock()?;
    Ok(file)
}

/// Windows may defer timestamp changes until a writer closes its handle.
/// Keep a non-writing, non-deleting lease on the exact source while copying.
pub(super) fn pin_source(file: &File) -> io::Result<File> {
    // SAFETY: file remains open for the call. ReOpenFile returns a distinct
    // owned disk handle, consumed once by File on success.
    let handle = unsafe { ReOpenFile(file.as_raw_handle(), GENERIC_READ, FILE_SHARE_READ, 0) };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: ownership of the valid handle is transferred to File.
    Ok(unsafe { File::from_raw_handle(handle) })
}

pub(super) fn create_dir(parent: &Directory, name: &str) -> io::Result<()> {
    fs::create_dir(parent.path().join(name))
}

pub(super) fn exists(dir: &Directory, name: &str) -> io::Result<bool> {
    match dir.path().join(name).symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

pub(super) fn create_temp(dir: &Directory, name: &str) -> io::Result<File> {
    File::options()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(dir.path().join(name))
}

pub(super) fn create_upload(dir: &Directory, name: &str) -> io::Result<File> {
    // Allow the guard to request deletion before Tokio closes its handle.
    File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
        .attributes(FILE_ATTRIBUTE_HIDDEN)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(dir.path().join(name))
}

pub(super) fn matches_temp(dir: &Directory, name: &str, id: (u64, u64)) -> io::Result<bool> {
    let file = File::options()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(dir.path().join(name))?;
    Ok(file_info(&file)?.id == id)
}

pub(super) fn unhide(file: &File) -> io::Result<()> {
    let info = FILE_BASIC_INFO {
        FileAttributes: FILE_ATTRIBUTE_NORMAL,
        ..Default::default()
    };
    // SAFETY: the owned handle remains open and the input structure is
    // valid for the call. Zero time fields preserve the file's timestamps.
    let ok = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileBasicInfo,
            std::ptr::from_ref(&info).cast(),
            size_of::<FILE_BASIC_INFO>() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub(super) fn remove_temp(dir: &Directory, name: &str) {
    let _ = fs::remove_file(dir.path().join(name));
}

pub(super) fn rename(dir: &Directory, stage: &str, name: &str, replace: bool) -> io::Result<()> {
    let wide = |part: &str| {
        dir.path()
            .join(part)
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect::<Vec<u16>>()
    };
    let old = wide(stage);
    let new = wide(name);
    // The pinned parents keep these absolute, verbatim paths stable. Never
    // permit cross-volume copy/delete or replacing an existing project.
    let flags = if replace {
        MOVEFILE_REPLACE_EXISTING
    } else {
        0
    };
    // SAFETY: both buffers are valid, NUL-terminated UTF-16 strings and live
    // through the call. Names have already been restricted to one component.
    let ok = unsafe { MoveFileExW(old.as_ptr(), new.as_ptr(), flags) };
    if ok == 0 {
        let err = io::Error::last_os_error();
        // A preexisting destination directory may produce ACCESS_DENIED.
        if !replace && exists(dir, name).unwrap_or(false) {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        return Err(err);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lock::lock_library;

    #[test]
    fn exclusive_lock_survives_contenders_and_is_reusable() {
        let root = tempfile::tempdir().unwrap();
        let name = root.path().join(".forge3d-write.lock");
        let held = lock_library(root.path()).unwrap();
        assert_ne!(
            name.metadata().unwrap().file_attributes() & FILE_ATTRIBUTE_HIDDEN,
            0
        );
        let other = File::open(&name).unwrap();
        assert!(matches!(
            other.try_lock(),
            Err(std::fs::TryLockError::WouldBlock)
        ));
        assert!(fs::remove_file(&name).is_err());
        drop(held);
        other.try_lock().unwrap();
        drop(other);
        drop(lock_library(root.path()).unwrap());
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }

    #[test]
    fn never_lock_or_truncate_a_project_alias() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("original.3mf");
        fs::write(&source, b"preserve").unwrap();
        fs::hard_link(&source, root.path().join(".forge3d-write.lock")).unwrap();
        assert!(lock_library(root.path()).is_err());
        assert_eq!(fs::read(source).unwrap(), b"preserve");
    }

    #[test]
    fn source_lease_only_blocks_writes_while_copying() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("模型 + A.3mf");
        fs::write(&source, b"saved").unwrap();
        let file = File::open(&source).unwrap();
        let pin = pin_source(&file).unwrap();
        assert!(File::options().write(true).open(&source).is_err());
        assert_eq!(fs::read(&source).unwrap(), b"saved");
        drop(pin);
        fs::write(&source, b"next").unwrap();
    }
}
