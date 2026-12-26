use crate::{AppError, Result, Slicer, actions::Launch, config::slicer_path};
use std::{
    io,
    os::unix::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
};

// Resolve the basename from the checked directory, even if another process
// swaps the path to its parent after confirmation. Never fall back to unlink.
fn trash_command(path: &Path, parent: &super::fs::Directory) -> io::Result<Command> {
    let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let dir = parent.try_clone()?;
    let mut command = Command::new("/usr/bin/trash");
    command
        .arg("-s")
        .arg(Path::new(".").join(name))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // SAFETY: the child only calls the async-signal-safe fchdir syscall.
    // The cloned directory descriptor stays alive until exec.
    unsafe {
        command.pre_exec(move || rustix::process::fchdir(&dir).map_err(Into::into));
    }
    Ok(command)
}

pub(crate) fn trash(path: &Path, parent: &super::fs::Directory) -> Result<()> {
    if trash_command(path, parent)?
        .status()
        .is_ok_and(|s| s.success())
    {
        return Ok(());
    }
    Err(AppError::new(
        "TRASH_FAILED",
        "Could not move the file to Trash. Check permissions and make sure /usr/bin/trash is available.",
        "无法将文件移到废纸篓，请检查文件权限和系统工具 /usr/bin/trash 是否可用。",
    ))
}

// macOS Launch Services locates each slicer by name unless the user has
// selected a specific .app bundle. No shell sees either path.
fn command(path: &Path, action: Launch, configured: Option<&Path>) -> Result<Command> {
    let mut command = Command::new("/usr/bin/open");
    match action {
        Launch::Open(slicer) => {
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
                    let key = slicer.config_key();
                    let name = slicer.name();
                    return Err(AppError::new(
                        "INVALID_CONFIG",
                        format!(
                            "Set {key} in config.yaml to the full path of the {name} .app bundle. Could not use {}.",
                            app.display()
                        ),
                        format!(
                            "请将 config.yaml 中的 {key} 设为 {name} 的 .app 完整路径。无法使用 {}",
                            app.display()
                        ),
                    ));
                }
                None => Path::new(match slicer {
                    Slicer::Bambu => "BambuStudio",
                    Slicer::Orca => "OrcaSlicer",
                }),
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
    let configured = if let Launch::Open(slicer) = action {
        slicer_path(slicer)?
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
        Launch::Open(slicer) => {
            let name = slicer.name();
            let key = slicer.config_key();
            AppError::new(
                "LAUNCH_FAILED",
                format!("Could not start {name}. Check that it is installed or set {key} in config.yaml to its .app path. {e}"),
                format!("无法启动 {name}，请确认已安装，或在 config.yaml 中将 {key} 设为 .app 路径。{e}"),
            )
        }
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
    fn trash_passes_one_relative_filename_even_with_leading_dash() {
        let tmp = tempfile::tempdir().unwrap();
        let parent = super::super::fs::open_root(tmp.path()).unwrap();
        let path = tmp.path().join("-s 配色 + 1.3mf");
        let cmd = trash_command(&path, &parent).unwrap();
        assert_eq!(cmd.get_program(), "/usr/bin/trash");
        assert!(cmd.get_args().eq(["-s", "./-s 配色 + 1.3mf"]));
    }

    #[test]
    fn open_and_finder_arguments() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("圆钝 + 50%; $(noop).3mf");
        let app = tmp.path().join("Bambu Studio.app");
        let orca = tmp.path().join("OrcaSlicer Beta.app");
        std::fs::create_dir(&app).unwrap();
        std::fs::create_dir(&orca).unwrap();
        for (action, configured, args) in [
            (
                Launch::Open(Slicer::Bambu),
                None,
                vec![
                    OsStr::new("-a"),
                    OsStr::new("BambuStudio"),
                    path.as_os_str(),
                ],
            ),
            (
                Launch::Open(Slicer::Bambu),
                Some(app.as_path()),
                vec![OsStr::new("-a"), app.as_os_str(), path.as_os_str()],
            ),
            (
                Launch::Open(Slicer::Orca),
                None,
                vec![OsStr::new("-a"), OsStr::new("OrcaSlicer"), path.as_os_str()],
            ),
            (
                Launch::Open(Slicer::Orca),
                Some(orca.as_path()),
                vec![OsStr::new("-a"), orca.as_os_str(), path.as_os_str()],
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
        for slicer in [Slicer::Bambu, Slicer::Orca] {
            let error = command(&path, Launch::Open(slicer), Some(tmp.path())).unwrap_err();
            assert_eq!(error.code, "INVALID_CONFIG");
            assert!(error.message.contains(slicer.config_key()));
            assert!(error.zh_message.contains(slicer.name()));
        }
    }
}
