use super::{FileInfo, Kind, Stat, check_name, invalid_path, valid_windows_name};
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::{AsRawHandle, RawHandle};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::Arc;
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    FILE_SHARE_READ, FILE_SHARE_WRITE, GetFileInformationByHandle,
};

// Windows has no std equivalent of openat. A directory handle without delete
// sharing prevents renames for its lifetime. Keep every checked parent alive,
// so a later path-based operation cannot be redirected by swapping a folder.
#[derive(Clone)]
pub struct Directory(Arc<Pinned>);

struct Pinned {
    path: PathBuf,
    handle: File,
    _parent: Option<Directory>,
}

impl Directory {
    fn open(path: PathBuf, parent: Option<Directory>) -> io::Result<Self> {
        let handle = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&path)?;
        let meta = handle.metadata()?;
        if !meta.is_dir() || is_reparse_point(&meta) {
            return Err(invalid_path());
        }
        Ok(Self(Arc::new(Pinned {
            path,
            handle,
            _parent: parent,
        })))
    }

    pub fn path(&self) -> &Path {
        &self.0.path
    }

    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(self.clone())
    }
}

impl AsRawHandle for Directory {
    fn as_raw_handle(&self) -> RawHandle {
        self.0.handle.as_raw_handle()
    }
}

pub fn is_reparse_point(meta: &fs::Metadata) -> bool {
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

pub fn open_root(root: &Path) -> io::Result<Directory> {
    // Normalize relative paths without canonicalize(), which follows links.
    // Retain a verbatim drive/UNC path for long names and reject device paths.
    let absolute = std::path::absolute(root)?;
    let mut components = absolute.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return Err(invalid_path());
    };
    let base = match prefix.kind() {
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
            OsString::from(format!(r"\\?\{}:\", char::from(letter)))
        }
        Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
            let mut path = OsString::from(r"\\?\UNC\");
            path.push(server);
            path.push(r"\");
            path.push(share);
            path.push(r"\");
            path
        }
        _ => return Err(invalid_path()),
    };
    if components.next() != Some(Component::RootDir) {
        return Err(invalid_path());
    }
    let mut current = Directory::open(PathBuf::from(base), None)?;
    for component in components {
        let Component::Normal(name) = component else {
            return Err(invalid_path());
        };
        // An explicit root may be inside a hidden temporary staging folder.
        if let Some(text) = name.to_str()
            && (!valid_windows_name(text) || text.contains(['/', '\\']))
        {
            return Err(invalid_path());
        }
        current = Directory::open(current.path().join(name), Some(current))?;
    }
    Ok(current)
}

pub(super) fn open_child_dir(parent: &Directory, name: &str) -> io::Result<Directory> {
    Directory::open(parent.path().join(name), Some(parent.clone()))
}

pub(super) fn open_child_file(parent: &Directory, name: &str) -> io::Result<File> {
    // Keep normal read/write/delete sharing so Bambu Studio can save a
    // replacement while a preview is being read from the previous handle.
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(parent.path().join(name))?;
    let meta = file.metadata()?;
    if !meta.is_file() || is_reparse_point(&meta) {
        return Err(invalid_path());
    }
    Ok(file)
}

fn handle_info(file: &File) -> io::Result<BY_HANDLE_FILE_INFORMATION> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file owns a valid handle throughout this call and info is
    // writable for exactly the output structure the Win32 function expects.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(info)
}

fn identity(info: &BY_HANDLE_FILE_INFORMATION) -> (u64, u64) {
    (
        u64::from(info.dwVolumeSerialNumber),
        (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
    )
}

pub fn file_info(file: &File) -> io::Result<FileInfo> {
    let info = handle_info(file)?;
    Ok(FileInfo {
        id: identity(&info),
        links: u64::from(info.nNumberOfLinks),
    })
}

pub(super) fn read_names(dir: &Directory) -> io::Result<Vec<String>> {
    fs::read_dir(dir.path())?
        .map(|entry| {
            entry?
                .file_name()
                .into_string()
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "Invalid Unicode filename"))
        })
        .collect()
}

pub fn stat(dir: &Directory, name: &str) -> io::Result<Stat> {
    check_name(name)?;
    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(dir.path().join(name))?;
    let info = handle_info(&file)?;
    let kind = if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        Kind::Other
    } else if info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0 {
        Kind::Directory
    } else {
        Kind::RegularFile
    };
    // FILETIME stores 100 ns ticks since 1601-01-01, not the Unix epoch.
    let mtime = info.ftLastWriteTime;
    let ticks = (u64::from(mtime.dwHighDateTime) << 32) | u64::from(mtime.dwLowDateTime);
    Ok(Stat {
        kind,
        id: identity(&info),
        size: (u64::from(info.nFileSizeHigh) << 32) | u64::from(info.nFileSizeLow),
        seconds: (ticks / 10_000_000) as i64 - 11_644_473_600,
        nanos: (ticks % 10_000_000) as u32 * 100,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloned_child_pins_ancestors_until_drop() {
        let tmp = tempfile::tempdir().unwrap();
        let parent = tmp.path().join("模型");
        let moved = tmp.path().join("moved");
        fs::create_dir_all(parent.join("working")).unwrap();
        let dir = open_root(&parent).unwrap();
        let child = super::super::child_dir(&dir, "working")
            .unwrap()
            .try_clone()
            .unwrap();
        drop(dir);
        assert!(fs::rename(&parent, &moved).is_err());
        drop(child);
        fs::rename(&parent, &moved).unwrap();
    }
}
