pub(crate) mod fs;

#[cfg(unix)]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
pub(crate) use macos::{launch, trash};
#[cfg(windows)]
pub(crate) use windows::launch;

#[cfg(windows)]
pub(crate) fn trash(path: &std::path::Path, _parent: &fs::Directory) -> crate::Result<()> {
    // The caller holds the parent and its ancestors against renames.
    windows::trash(path)
}
