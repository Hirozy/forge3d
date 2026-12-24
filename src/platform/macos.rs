use crate::{AppError, Result, actions::Launch, cli::bambu_studio_path};
use std::{
    io,
    path::Path,
    process::{Command, Stdio},
};

// macOS Launch Services locates Bambu Studio by name unless the user has
// selected a specific .app bundle. No shell sees either path.
fn command(path: &Path, action: Launch, configured: Option<&Path>) -> Result<Command> {
    let mut command = Command::new("/usr/bin/open");
    match action {
        Launch::Open => {
            let app = match configured {
                Some(app)
                    if app.is_absolute()
                        && app
                            .extension()
                            .is_some_and(|v| v.eq_ignore_ascii_case("app"))
                        && app.is_dir() =>
                {
                    app
                }
                Some(app) => {
                    return Err(AppError::new(
                        "INVALID_CONFIG",
                        format!(
                            "Set bambu_studio in config.yaml to the full path of the Bambu Studio .app bundle. Could not use {}.",
                            app.display()
                        ),
                        format!(
                            "请将 config.yaml 中的 bambu_studio 设为 Bambu Studio 的 .app 完整路径。无法使用 {}",
                            app.display()
                        ),
                    ));
                }
                None => Path::new("BambuStudio"),
            };
            command.arg("-a").arg(app);
        }
        Launch::RevealFile => {
            command.arg("-R");
        }
        Launch::RevealFolder => {}
    }
    command
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Ok(command)
}

pub(crate) fn launch(path: &Path, action: Launch) -> Result<()> {
    let configured = if action == Launch::Open {
        bambu_studio_path()?
    } else {
        None
    };
    let mut command = command(path, action, configured.as_deref())?;
    let result = command.status().and_then(|status| {
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other(status.to_string()))
        }
    });
    result.map_err(|e| match action {
        Launch::Open => AppError::new(
            "LAUNCH_FAILED",
            format!("Could not start Bambu Studio. Check that it is installed or set bambu_studio in config.yaml to its .app path. {e}"),
            format!("无法启动 Bambu Studio，请确认已安装，或在 config.yaml 中将 bambu_studio 设为 .app 路径。{e}"),
        ),
        _ => AppError::new(
            "LAUNCH_FAILED",
            format!("Could not reveal the file in Finder. {e}"),
            format!("无法在 Finder 中显示。{e}"),
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn open_and_finder_arguments() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("圆钝 + 50%; $(noop).3mf");
        let app = tmp.path().join("Bambu Studio.app");
        std::fs::create_dir(&app).unwrap();
        for (action, configured, args) in [
            (
                Launch::Open,
                None,
                vec![
                    OsStr::new("-a"),
                    OsStr::new("BambuStudio"),
                    path.as_os_str(),
                ],
            ),
            (
                Launch::Open,
                Some(app.as_path()),
                vec![OsStr::new("-a"), app.as_os_str(), path.as_os_str()],
            ),
            (
                Launch::RevealFile,
                None,
                vec![OsStr::new("-R"), path.as_os_str()],
            ),
            (Launch::RevealFolder, None, vec![path.as_os_str()]),
        ] {
            let cmd = command(&path, action, configured).unwrap();
            assert_eq!(cmd.get_program(), "/usr/bin/open");
            assert_eq!(cmd.get_args().collect::<Vec<_>>(), args);
        }
        assert_eq!(
            command(&path, Launch::Open, Some(tmp.path()))
                .unwrap_err()
                .code,
            "INVALID_CONFIG"
        );
    }
}
