mod actions;
mod agent;
mod cli;
mod filaments;
mod image;
mod import;
mod index;
mod lock;
mod mcp;
mod metadata;
mod platform;
mod scan;
mod server;
mod types;
mod uploads;

use std::path::Path;
pub use types::*;

fn main() -> std::process::ExitCode {
    cli::run()
}

fn search(root: &Path, filter: SearchInput) -> Result<Library> {
    Ok(filter.filter(scan::scan(root, false)?))
}

fn details(root: &Path, number: &str) -> Result<Model> {
    scan::scan(root, false)?.find(number).cloned()
}

fn launch_result(
    root: &Path,
    number: &str,
    path: &str,
    action: &str,
    slicer: Slicer,
) -> Result<serde_json::Value> {
    actions::launch(root, number, path, action, slicer)?;
    Ok(serde_json::json!({"ok": true, "action": action, "number": number, "path": path}))
}
