//! Use explicit program paths and the native Explorer APIs. Neither model
//! filenames nor registry strings are interpreted as commands.
use crate::{AppError, Result, Slicer, actions::Launch, config::slicer_path};
use std::{
    env, io,
    os::windows::{ffi::OsStrExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_SUCCESS, RPC_E_CHANGED_MODE},
        System::{
            Com::{
                COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoTaskMemFree,
                CoUninitialize,
            },
            Registry::{
                HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
                RRF_SUBKEY_WOW6432KEY, RRF_SUBKEY_WOW6464KEY, RegGetValueW,
            },
            Threading::{CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS},
        },
        UI::{
            Shell::{
                SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
                SHOpenFolderAndSelectItems, SHParseDisplayName, ShellExecuteExW,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::w,
};

fn executable(slicer: Slicer) -> &'static str {
    match slicer {
        Slicer::Bambu => "bambu-studio.exe",
        Slicer::Orca => "orca-slicer.exe",
    }
}

const ORCA_LEGACY: &str = r"SOFTWARE\SoftFever\OrcaSlicer";

fn registry_keys(slicer: Slicer) -> &'static [(&'static str, &'static str)] {
    const BAMBU: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Bambu Studio";
    const BAMBU_ALT: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\BambuStudio";
    const ORCA: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\OrcaSlicer";
    match slicer {
        Slicer::Bambu => &[
            (
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\bambu-studio.exe",
                "",
            ),
            (BAMBU, "InstallLocation"),
            (BAMBU, "DisplayIcon"),
            (BAMBU_ALT, "InstallLocation"),
            (BAMBU_ALT, "DisplayIcon"),
            (r"SOFTWARE\BambuStudio", "InstallDir"),
            (r"SOFTWARE\Bambu Studio", "InstallDir"),
        ],
        // See OrcaSlicer's packaging/windows/orca-slicer.nsi. Older
        // installers used the default value under SoftFever in the 32-bit view.
        Slicer::Orca => &[
            (ORCA, "InstallLocation"),
            (ORCA, "DisplayIcon"),
            (ORCA_LEGACY, ""),
            (ORCA, "UninstallString"),
        ],
    }
}

fn registry_value(hive: HKEY, view: u32, key: &str, name: &str) -> Option<String> {
    let key: Vec<u16> = key.encode_utf16().chain([0]).collect();
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let mut buffer = vec![0u16; 32768];
    let mut bytes = (buffer.len() * size_of::<u16>()) as u32;
    // SAFETY: key and name are NUL-terminated. The size passed to the API
    // is the byte capacity of the live, aligned output buffer.
    let status = unsafe {
        RegGetValueW(
            hive,
            key.as_ptr(),
            name.as_ptr(),
            view | RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
            null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let value = buffer.get(..bytes as usize / 2)?.strip_suffix(&[0])?;
    String::from_utf16(value).ok()
}

fn registered_path(slicer: Slicer, key: &str, name: &str, raw: &str) -> Option<PathBuf> {
    let mut value = raw.trim();
    if name == "DisplayIcon"
        && let Some((path, index)) = value.rsplit_once(',')
        && index.trim().parse::<i32>().is_ok()
    {
        value = path.trim();
    }
    if let Some(quoted) = value.strip_prefix('"') {
        value = quoted.strip_suffix('"')?;
    }
    if value.contains(['"', '\0']) {
        return None;
    }
    let mut path = PathBuf::from(value);
    let exe = executable(slicer);
    if key == ORCA_LEGACY || matches!(name, "InstallLocation" | "InstallDir") {
        path.push(exe);
    } else if name == "UninstallString" {
        // Only use the parent directory. Never run a registry command.
        if !path.file_name()?.eq_ignore_ascii_case("uninstall.exe") {
            return None;
        }
        path.set_file_name(exe);
    }
    (path.is_absolute() && path.file_name()?.eq_ignore_ascii_case(exe)).then_some(path)
}

fn from_registry(slicer: Slicer) -> Option<PathBuf> {
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for view in [RRF_SUBKEY_WOW6464KEY, RRF_SUBKEY_WOW6432KEY] {
            for &(key, name) in registry_keys(slicer) {
                if let Some(path) = registry_value(hive, view, key, name)
                    .and_then(|raw| registered_path(slicer, key, name, &raw))
                    .filter(|p| p.is_file())
                {
                    return Some(path);
                }
            }
        }
    }
    None
}

fn standard_paths(
    slicer: Slicer,
    variable: impl Fn(&str) -> Option<PathBuf>,
) -> impl Iterator<Item = PathBuf> {
    let per_user = match slicer {
        Slicer::Orca => variable("LOCALAPPDATA").map(|p| p.join("Programs")),
        Slicer::Bambu => None,
    };
    let system = ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(variable);
    per_user
        .into_iter()
        .chain(system)
        .filter(|dir| dir.is_absolute())
        .map(move |dir| dir.join(slicer.name()).join(executable(slicer)))
}

fn resolve(
    slicer: Slicer,
    configured: Option<PathBuf>,
    registry: impl FnOnce() -> Option<PathBuf>,
    standard: impl FnOnce() -> Option<PathBuf>,
) -> Result<PathBuf> {
    let name = slicer.name();
    let key = slicer.config_key();
    if let Some(path) = configured {
        if path.is_absolute()
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
            && path.is_file()
        {
            return Ok(path);
        }
        return Err(AppError::new(
            "INVALID_CONFIG",
            format!(
                "Set {key} in config.yaml to the full path of the {name} .exe file. Could not use {}.",
                path.display()
            ),
            format!(
                "请将 config.yaml 中的 {key} 设为 {name} 的 .exe 完整路径。无法使用 {}",
                path.display()
            ),
        ));
    }
    let exe = executable(slicer);
    registry().or_else(standard).ok_or_else(|| AppError::new(
        "LAUNCH_FAILED",
        format!("Could not find {name}. Install it or set {key} in config.yaml to the full path of {exe}."),
        format!("找不到 {name}，请安装应用，或在 config.yaml 中将 {key} 设为 {exe} 的完整路径。"),
    ))
}

fn command(exe: &Path, path: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.arg(path)
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd
}

fn with_shell(operation: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    // SAFETY: COM is initialized on this thread and uninitialized on the
    // same thread below, except when it already has a different apartment.
    let init = unsafe {
        CoInitializeEx(
            null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        )
    };
    if init < 0 && init != RPC_E_CHANGED_MODE {
        return Err(io::Error::from_raw_os_error(init));
    }
    let result = operation();
    if init >= 0 {
        // SAFETY: balances this thread's successful CoInitializeEx.
        unsafe { CoUninitialize() }
    }
    result
}

fn reveal(path: &Path, file: bool) -> io::Result<()> {
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    with_shell(|| {
        if file {
            let mut item = null_mut();
            // SAFETY: the validated absolute path is NUL-terminated and the
            // shell's item pointer remains live until CoTaskMemFree. With zero
            // child IDs, Explorer selects the fully qualified item in its parent.
            let status = unsafe {
                let parsed =
                    SHParseDisplayName(path.as_ptr(), null_mut(), &mut item, 0, null_mut());
                if parsed < 0 {
                    parsed
                } else {
                    let selected = SHOpenFolderAndSelectItems(item, 0, null(), 0);
                    CoTaskMemFree(item.cast());
                    selected
                }
            };
            if status < 0 {
                Err(io::Error::from_raw_os_error(status))
            } else {
                Ok(())
            }
        } else {
            let mut operation = SHELLEXECUTEINFOW {
                cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
                lpVerb: w!("explore"),
                lpFile: path.as_ptr(),
                nShow: SW_SHOWNORMAL,
                ..Default::default()
            };
            // SAFETY: the verb is static, the folder string lives through the
            // call, and no process handle is requested.
            if unsafe { ShellExecuteExW(&mut operation) } == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        }
    })
}

fn recycle(path: &Path) -> io::Result<()> {
    use ::windows::Win32::UI::Shell::{
        BHID_Transfer, FOLDERID_RecycleBinFolder, IShellItem, ITransferSource, KF_FLAG_DEFAULT,
        SHCreateItemFromParsingName, SHGetKnownFolderItem, TSF_NORMAL,
    };
    use ::windows::core::PCWSTR;
    use std::path::{Component, Prefix};
    use windows_sys::Win32::{
        Storage::FileSystem::GetDriveTypeW, System::WindowsProgramming::DRIVE_FIXED,
    };

    // A remote share may have no recoverable delete operation. Restrict the
    // shell handoff to a regular absolute path on a local fixed disk.
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return Err(io::ErrorKind::Unsupported.into());
    };
    let drive = [letter as u16, b':' as u16, b'\\' as u16, 0];
    // SAFETY: drive is a NUL-terminated drive root.
    if !path.is_absolute() || unsafe { GetDriveTypeW(drive.as_ptr()) } != DRIVE_FIXED {
        return Err(io::ErrorKind::Unsupported.into());
    }
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: COM is initialized on the calling thread. The path buffer stays
    // alive and all owned shell interfaces are released before CoUninitialize.
    // Request recycling only. Never call RemoveItem or a delete fallback.
    let transfer = || -> ::windows::core::Result<()> {
        unsafe {
            let file: IShellItem = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None)?;
            let bin: IShellItem =
                SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None)?;
            let source: ITransferSource = file.GetParent()?.BindToHandler(None, &BHID_Transfer)?;
            source.RecycleItem(&file, &bin, TSF_NORMAL.0 as u32)?;
        }
        Ok(())
    };
    transfer().map_err(|e| io::Error::other(e.to_string()))
}

pub(crate) fn trash(path: &Path) -> Result<()> {
    with_shell(|| recycle(path)).map_err(|e| {
        AppError::new(
            "TRASH_FAILED",
            format!("Could not move the working file to the Recycle Bin. Close the file and check that the drive supports recycling. {e}"),
            format!("无法将工作文件移到回收站，请关闭该文件，并确认所在磁盘支持回收站。{e}"),
        )
    })
}

pub(crate) fn launch(path: &Path, action: Launch) -> Result<()> {
    if let Launch::Open(slicer) = action {
        let exe = resolve(
            slicer,
            slicer_path(slicer)?,
            || from_registry(slicer),
            || {
                standard_paths(slicer, |key| env::var_os(key).map(PathBuf::from))
                    .find(|p| p.is_file())
            },
        )?;
        let name = slicer.name();
        command(&exe, path).spawn().map_err(|e| {
            AppError::new(
                "LAUNCH_FAILED",
                format!("Could not start {name} at {}. {e}", exe.display()),
                format!("无法启动位于 {} 的 {name}。{e}", exe.display()),
            )
        })?;
        return Ok(());
    }
    reveal(path, action == Launch::RevealFile).map_err(|e| {
        AppError::new(
            "LAUNCH_FAILED",
            format!("Could not show {} in File Explorer. {e}", path.display()),
            format!("无法在文件资源管理器中显示 {}。{e}", path.display()),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_accepts_paths_only() {
        for (slicer, app, file) in [
            (Slicer::Bambu, "Bambu Studio", "bambu-studio.exe"),
            (Slicer::Orca, "OrcaSlicer", "orca-slicer.exe"),
        ] {
            let dir = format!(r"D:\Program Files\{app}");
            let exe = PathBuf::from(&dir).join(file);
            let key = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{app}");
            assert!(registry_keys(slicer).contains(&(key.as_str(), "InstallLocation")));
            for (name, value) in [
                ("", format!(r#""{dir}\{file}""#)),
                ("InstallLocation", dir.clone()),
                ("DisplayIcon", format!(r#""{dir}\{file}",0"#)),
            ] {
                assert_eq!(registered_path(slicer, &key, name, &value).unwrap(), exe);
            }
            for value in [
                file.to_owned(),
                r"C:\installer.exe".into(),
                format!(r#""{dir}\{file}" "%1""#),
                format!(r"{dir}\{file} --parameter"),
            ] {
                assert!(registered_path(slicer, &key, "", &value).is_none());
            }
        }
        assert!(registered_path(Slicer::Orca, "", "DisplayIcon", r"C:\bambu-studio.exe").is_none());
        assert!(registered_path(Slicer::Bambu, "", "DisplayIcon", r"C:\orca-slicer.exe").is_none());
    }

    #[test]
    fn legacy_orca_registry_and_default_directories() {
        let exe = PathBuf::from(r"D:\Portable Apps\Orca\orca-slicer.exe");
        assert_eq!(
            registered_path(Slicer::Orca, ORCA_LEGACY, "", r"D:\Portable Apps\Orca").unwrap(),
            exe
        );
        assert_eq!(
            registered_path(
                Slicer::Orca,
                "",
                "UninstallString",
                r#""D:\Portable Apps\Orca\Uninstall.exe""#
            )
            .unwrap(),
            exe
        );
        assert!(
            registered_path(
                Slicer::Orca,
                "",
                "UninstallString",
                r#""D:\Orca\uninstall.exe" /S"#
            )
            .is_none()
        );
        let var = |key: &str| match key {
            "LOCALAPPDATA" => Some(PathBuf::from(r"C:\Local")),
            "ProgramFiles" => Some(PathBuf::from(r"C:\Program Files")),
            _ => None,
        };
        assert!(standard_paths(Slicer::Orca, var).eq([
            PathBuf::from(r"C:\Local\Programs\OrcaSlicer\orca-slicer.exe"),
            PathBuf::from(r"C:\Program Files\OrcaSlicer\orca-slicer.exe"),
        ]));
        assert!(standard_paths(Slicer::Bambu, var).eq([PathBuf::from(
            r"C:\Program Files\Bambu Studio\bambu-studio.exe"
        ),]));
    }

    #[test]
    fn executable_precedence_and_single_argument() {
        let tmp = tempfile::tempdir().unwrap();
        for slicer in [Slicer::Bambu, Slicer::Orca] {
            let exe = tmp.path().join(format!("Portable {}.EXE", slicer.name()));
            std::fs::write(&exe, b"").unwrap();
            let never = || -> Option<PathBuf> { panic!("unexpected lookup") };
            assert_eq!(
                resolve(slicer, Some(exe.clone()), never, never).unwrap(),
                exe
            );
            assert_eq!(
                resolve(slicer, None, || Some(exe.clone()), never).unwrap(),
                exe
            );
            assert_eq!(
                resolve(slicer, None, || None, || Some(exe.clone())).unwrap(),
                exe
            );
            let missing = resolve(slicer, None, || None, || None).unwrap_err();
            for text in [&missing.message, &missing.zh_message] {
                assert!(text.contains(slicer.name()));
                assert!(text.contains(slicer.config_key()));
                assert!(text.contains(executable(slicer)));
            }
            for invalid in [
                tmp.path().join("missing.exe"),
                tmp.path().join("bad.cmd"),
                PathBuf::from("relative.exe"),
            ] {
                let err = resolve(slicer, Some(invalid), never, never).unwrap_err();
                assert_eq!(err.code, "INVALID_CONFIG");
                assert!(err.message.contains(slicer.config_key()));
            }
            let project = tmp.path().join("暴风, 50% & %HOME% + PETG.3mf");
            let cmd = command(&exe, &project);
            assert_eq!(cmd.get_program(), exe.as_os_str());
            assert!(cmd.get_args().eq([project.as_os_str()]));
        }
    }
}
