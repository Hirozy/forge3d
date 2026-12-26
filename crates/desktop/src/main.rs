#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod mcp;

use forge3d::{builder, ipc::Session};
use forge3d_core::config;
use std::{env, ffi::OsString, io, path::PathBuf, process::ExitCode};
use tauri::Manager;

#[derive(Debug, PartialEq)]
enum Launch {
    Desktop,
    Mcp,
}

// Keep the invocation used by existing Codex and Claude Code workspaces.
// Reject obsolete command lines before opening a window or accessing a library.
fn launch(args: &[OsString]) -> Option<(Launch, Option<PathBuf>)> {
    let (root, rest) = match args {
        [flag, path, rest @ ..] if flag == "--root" && !path.is_empty() => {
            (Some(PathBuf::from(path)), rest)
        }
        _ => (None, args),
    };
    match rest {
        [] => Some((Launch::Desktop, root)),
        [arg] if arg == "mcp" => Some((Launch::Mcp, root)),
        _ => None,
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let (mode, root) = launch(&args).ok_or("Unsupported Forge3D launch arguments.")?;
    let root = config::resolve_root(root);
    // MCP must use the client's pipes even when a desktop window is already open.
    // Resolve relative roots before entering the default workspace.
    if mode == Launch::Mcp {
        let root = root?;
        if let Err(err) = env::set_current_dir(config::home()?.join("Forge3D"))
            && err.kind() != io::ErrorKind::NotFound
        {
            return Err(err.into());
        }
        tokio::runtime::Runtime::new()?.block_on(mcp::serve(root))?;
        return Ok(());
    }
    builder(Session::new(root, env::current_exe()?))
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .run(tauri::generate_context!())?;
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_and_existing_mcp_configs_share_an_executable() {
        assert_eq!(launch(&[]), Some((Launch::Desktop, None)));
        let root = PathBuf::from("My Models");
        let mut args = vec!["--root".into(), root.clone().into_os_string()];
        assert_eq!(launch(&args), Some((Launch::Desktop, Some(root.clone()))));
        args.push("mcp".into());
        assert_eq!(launch(&args), Some((Launch::Mcp, Some(root))));
        assert_eq!(launch(&["mcp".into()]), Some((Launch::Mcp, None)));
        assert_eq!(launch(&["--root".into()]), None);
        assert_eq!(launch(&["model".into(), "list".into()]), None);
        args.push("extra".into());
        assert_eq!(launch(&args), None);
    }
}
