//! Forge3D operations shared by the desktop app and its MCP server.
pub mod actions;
pub mod agent;
pub mod config;
pub mod filaments;
pub mod image;
pub mod import;
pub mod index;
mod lock;
mod metadata;
mod platform;
pub mod scan;
pub mod transfer;
mod types;
pub mod uploads;

pub use metadata::model_uuid;
use std::path::Path;
pub use types::*;

pub fn search(root: &Path, filter: SearchInput) -> Result<Library> {
    Ok(filter.filter(scan::scan(root, false)?))
}

pub fn details(root: &Path, id: &str) -> Result<Model> {
    scan::scan(root, false)?.find(id).cloned()
}
