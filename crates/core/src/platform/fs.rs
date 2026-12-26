//! Filesystem access for model scans and edits. On Unix operations are relative
//! to directory descriptors. Windows paths are used only under pinned parents.
use std::io;

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub use unix::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

pub struct FileInfo {
    pub id: (u64, u64),
    pub links: u64,
}

#[derive(PartialEq, Eq)]
pub enum Kind {
    Directory,
    RegularFile,
    Other,
}

#[derive(PartialEq, Eq)]
pub struct Stat {
    pub kind: Kind,
    pub id: (u64, u64),
    pub size: u64,
    pub seconds: i64,
    pub nanos: u32,
}

pub fn valid_component(name: &str) -> bool {
    #[cfg(windows)]
    if !valid_windows_name(name) {
        return false;
    }
    !name.trim().is_empty()
        && !name.starts_with(['.', '~'])
        && !name.contains(['/', '\\', '\0', '\n', '\r'])
}

// Win32 treats device names as special even before a file extension. Also
// reject alternate data streams, wildcards and names Win32 would silently trim.
#[cfg(any(windows, test))]
fn valid_windows_name(name: &str) -> bool {
    if name.ends_with([' ', '.'])
        || name.contains(['<', '>', ':', '"', '|', '?', '*'])
        || name.chars().any(|c| c < ' ')
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "NUL" | "AUX" | "CONIN$" | "CONOUT$"
    ) {
        return false;
    }
    !stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|n| {
            matches!(
                n,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
}

fn check_name(name: &str) -> io::Result<()> {
    valid_component(name).then_some(()).ok_or_else(invalid_path)
}

fn invalid_path() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, "Invalid path component")
}

// Keep dotfiles out of model paths. Application settings and agent setup
// need these fixed names, with the same no-follow checks as ordinary files.
pub fn config_dir(parent: &Directory) -> io::Result<Directory> {
    open_child_dir(parent, ".config")
}

pub fn codex_dir(parent: &Directory) -> io::Result<Directory> {
    open_child_dir(parent, ".codex")
}

pub fn mcp_config(parent: &Directory) -> io::Result<std::fs::File> {
    open_child_file(parent, ".mcp.json")
}

pub fn child_dir(parent: &Directory, name: &str) -> io::Result<Directory> {
    check_name(name)?;
    open_child_dir(parent, name)
}

pub fn child_file(parent: &Directory, name: &str) -> io::Result<std::fs::File> {
    check_name(name)?;
    open_child_file(parent, name)
}

/// Open an explicit local source supplied by a desktop agent. An absolute
/// path may include hidden staging directories. Pin each component just as
/// for library-relative paths, and never resolve a network share or '..'.
pub fn open_local_source(
    root: &std::path::Path,
    path: &std::path::Path,
) -> io::Result<std::fs::File> {
    use std::path::Component;
    #[cfg(windows)]
    if let Some(Component::Prefix(prefix)) = path.components().next() {
        use std::path::Prefix;
        if !path.is_absolute()
            || !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        {
            return Err(invalid_path());
        }
    }
    let parent = path.parent().ok_or_else(invalid_path)?;
    let name = path
        .file_name()
        .and_then(|v| v.to_str())
        .ok_or_else(invalid_path)?;
    let (base, relative) = if path.is_absolute() {
        let base = if parent.starts_with(root) && root.is_absolute() {
            root
        } else {
            parent.ancestors().last().ok_or_else(invalid_path)?
        };
        (base, parent.strip_prefix(base).map_err(|_| invalid_path())?)
    } else {
        (root, parent)
    };
    let mut dir = open_root(base)?;
    for part in relative.components() {
        let Component::Normal(part) = part else {
            return Err(invalid_path());
        };
        let part = part.to_str().ok_or_else(invalid_path)?;
        #[cfg(windows)]
        if !valid_windows_name(part) || part.contains(['/', '\\']) {
            return Err(invalid_path());
        }
        dir = open_child_dir(&dir, part)?;
    }
    child_file(&dir, name)
}

pub fn list(dir: &Directory) -> io::Result<Vec<String>> {
    let mut entries = read_names(dir)?;
    entries.retain(|name| valid_component(name));
    entries.sort_unstable();
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn component_validation() {
        for name in [
            "", " ", ".", "..", ".hidden", "~temp", "a/b", "a\\b", "ab\0", "ab\n",
        ] {
            assert!(!valid_component(name), "{name:?}");
        }
        for name in [
            "CON",
            "Nul.3mf",
            "prn .model",
            "AUX",
            "COM8",
            "Lpt1.3mf",
            "LPT²",
            "COM¹.3mf",
            "CONOUT$",
            "CONIN$",
            "file.3mf:stream",
            "C:folder",
            "a*b",
            "a|b",
            "a<b",
            "a>b",
            "a\"b",
            "x?",
            "a\t",
            "file.",
            "file ",
        ] {
            assert!(!valid_windows_name(name), "{name:?}");
            #[cfg(windows)]
            assert!(!valid_component(name), "{name:?}");
        }
        for name in ["034.暴风战斧", "模型 + (2).3mf", "AUXiliary", "COM10.3mf"] {
            assert!(
                valid_component(name) && valid_windows_name(name),
                "{name:?}"
            );
        }
    }

    #[test]
    fn identity_and_hard_link_count() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("original.3mf");
        let link = dir.path().join("linked.3mf");
        std::fs::write(&path, "project").unwrap();
        let file = std::fs::File::open(&path).unwrap();
        let before = file_info(&file).unwrap();
        assert_eq!(before.links, 1);
        std::fs::hard_link(&path, &link).unwrap();
        let after = file_info(&std::fs::File::open(link).unwrap()).unwrap();
        assert_eq!(after.id, before.id);
        assert_eq!(after.links, 2);
    }
}
