//! Use explicit program paths and the native Explorer APIs. Neither model
//! filenames nor registry strings are interpreted as commands.
use crate::{AppError, Result, actions::Launch, cli::bambu_studio_path};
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

const EXE: &str = "bambu-studio.exe";
const APP_PATHS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\bambu-studio.exe";
const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Bambu Studio";
const UNINSTALL_ALT: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\BambuStudio";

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

fn registered_path(name: &str, raw: &str) -> Option<PathBuf> {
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
    if name == "InstallLocation" || name == "InstallDir" {
        path.push(EXE);
    }
    (path.is_absolute() && path.file_name()?.eq_ignore_ascii_case(EXE)).then_some(path)
}

fn from_registry() -> Option<PathBuf> {
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for view in [RRF_SUBKEY_WOW6464KEY, RRF_SUBKEY_WOW6432KEY] {
            for (key, name) in [
                (APP_PATHS, ""),
                (UNINSTALL, "InstallLocation"),
                (UNINSTALL, "DisplayIcon"),
                (UNINSTALL_ALT, "InstallLocation"),
                (UNINSTALL_ALT, "DisplayIcon"),
                (r"SOFTWARE\BambuStudio", "InstallDir"),
                (r"SOFTWARE\Bambu Studio", "InstallDir"),
            ] {
                if let Some(path) = registry_value(hive, view, key, name)
                    .and_then(|raw| registered_path(name, &raw))
                    .filter(|p| p.is_file())
                {
                    return Some(path);
                }
            }
        }
    }
    None
}

fn from_program_files() -> Option<PathBuf> {
    ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(env::var_os)
        .map(|dir| PathBuf::from(dir).join("Bambu Studio").join(EXE))
        .find(|path| path.is_absolute() && path.is_file())
}

fn resolve(
    configured: Option<PathBuf>,
    registry: impl FnOnce() -> Option<PathBuf>,
    standard: impl FnOnce() -> Option<PathBuf>,
) -> Result<PathBuf> {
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
                "Set bambu_studio in config.yaml to the full path of Bambu Studio's .exe file. Could not use {}.",
                path.display()
            ),
            format!(
                "请将 config.yaml 中的 bambu_studio 设为 Bambu Studio 的 .exe 完整路径。无法使用 {}",
                path.display()
            ),
        ));
    }
    registry().or_else(standard).ok_or_else(|| AppError::new(
        "LAUNCH_FAILED",
        "Could not find Bambu Studio. Install it or set bambu_studio in config.yaml to the full path of bambu-studio.exe.",
        "找不到 Bambu Studio，请安装应用，或在 config.yaml 中将 bambu_studio 设为 bambu-studio.exe 的完整路径。",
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

fn reveal(path: &Path, file: bool) -> io::Result<()> {
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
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
    let result = if file {
        let mut item = null_mut();
        // SAFETY: the validated absolute path is NUL-terminated and the
        // shell's item pointer remains live until CoTaskMemFree. With zero
        // child IDs, Explorer selects the fully qualified item in its parent.
        let status = unsafe {
            let parsed = SHParseDisplayName(path.as_ptr(), null_mut(), &mut item, 0, null_mut());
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
    };
    if init >= 0 {
        // SAFETY: balances this thread's successful CoInitializeEx.
        unsafe { CoUninitialize() }
    }
    result
}

pub(crate) fn launch(path: &Path, action: Launch) -> Result<()> {
    if action == Launch::Open {
        let exe = resolve(bambu_studio_path()?, from_registry, from_program_files)?;
        command(&exe, path).spawn().map_err(|e| {
            AppError::new(
                "LAUNCH_FAILED",
                format!("Could not start Bambu Studio at {}. {e}", exe.display()),
                format!("无法启动位于 {} 的 Bambu Studio。{e}", exe.display()),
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
        let exe = PathBuf::from(r"D:\Program Files\Bambu Studio\bambu-studio.exe");
        for (key, value) in [
            ("", r#""D:\Program Files\Bambu Studio\bambu-studio.exe""#),
            ("InstallLocation", r"D:\Program Files\Bambu Studio"),
            (
                "DisplayIcon",
                r#""D:\Program Files\Bambu Studio\bambu-studio.exe",0"#,
            ),
        ] {
            assert_eq!(registered_path(key, value).unwrap(), exe);
        }
        for value in [
            r"bambu-studio.exe",
            r"C:\installer.exe",
            r#""D:\Bambu\bambu-studio.exe" "%1""#,
            r"D:\Bambu\bambu-studio.exe --parameter",
        ] {
            assert!(registered_path("", value).is_none());
        }
    }

    #[test]
    fn executable_precedence_and_single_argument() {
        let tmp = tempfile::tempdir().unwrap();
        let exe = tmp.path().join("Portable Bambu.EXE");
        std::fs::write(&exe, b"").unwrap();
        let never = || -> Option<PathBuf> { panic!("unexpected lookup") };
        assert_eq!(resolve(Some(exe.clone()), never, never).unwrap(), exe);
        assert_eq!(resolve(None, || Some(exe.clone()), never).unwrap(), exe);
        assert_eq!(resolve(None, || None, || Some(exe.clone())).unwrap(), exe);
        let missing = resolve(None, || None, || None).unwrap_err();
        assert!(missing.message.contains("bambu_studio"));
        assert!(missing.zh_message.contains("bambu_studio"));
        for invalid in [
            tmp.path().join("missing.exe"),
            tmp.path().join("bad.cmd"),
            PathBuf::from("relative.exe"),
        ] {
            assert_eq!(
                resolve(Some(invalid), never, never).unwrap_err().code,
                "INVALID_CONFIG"
            );
        }
        let project = tmp.path().join("暴风, 50% & %HOME% + PETG.3mf");
        let cmd = command(&exe, &project);
        assert_eq!(cmd.get_program(), exe.as_os_str());
        assert!(cmd.get_args().eq([project.as_os_str()]));
    }
}
