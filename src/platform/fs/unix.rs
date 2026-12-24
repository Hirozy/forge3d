use super::{FileInfo, Kind, Stat, check_name};
use rustix::fs::{self, AtFlags, Dir, FileType, Mode, OFlags};
use std::fs::File;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

pub type Directory = File;

const DIR_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

pub fn open_root(root: &Path) -> io::Result<Directory> {
    Ok(fs::open(root, DIR_FLAGS, Mode::empty())?.into())
}

pub fn child_dir(parent: &Directory, name: &str) -> io::Result<Directory> {
    check_name(name)?;
    Ok(fs::openat(parent, name, DIR_FLAGS, Mode::empty())?.into())
}

pub fn child_file(parent: &Directory, name: &str) -> io::Result<File> {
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

pub fn file_info(file: &File) -> io::Result<FileInfo> {
    let meta = file.metadata()?;
    Ok(FileInfo {
        id: (meta.dev(), meta.ino()),
        links: meta.nlink(),
    })
}

pub(super) fn read_names(dir: &Directory) -> io::Result<Vec<String>> {
    let mut names = vec![];
    for entry in Dir::read_from(dir)? {
        let entry = entry?;
        let name = entry
            .file_name()
            .to_str()
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "Invalid UTF-8 filename"))?;
        names.push(name.to_owned());
    }
    Ok(names)
}

pub fn stat(dir: &Directory, name: &str) -> io::Result<Stat> {
    check_name(name)?;
    let st = fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW)?;
    Ok(Stat {
        kind: match FileType::from_raw_mode(st.st_mode) {
            FileType::Directory => Kind::Directory,
            FileType::RegularFile => Kind::RegularFile,
            _ => Kind::Other,
        },
        id: (st.st_dev as u64, st.st_ino),
        size: st.st_size as u64,
        seconds: st.st_mtime,
        nanos: st.st_mtime_nsec as u32,
    })
}
