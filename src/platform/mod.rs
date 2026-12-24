pub(crate) mod fs;

#[cfg(unix)]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
pub(crate) use macos::launch;
#[cfg(windows)]
pub(crate) use windows::launch;
