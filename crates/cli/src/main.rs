mod cli;
mod mcp;

use forge3d_core::{Result, Slicer, actions};
use std::path::Path;

fn main() -> std::process::ExitCode {
    cli::run()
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
