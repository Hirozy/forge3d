//! Shared workspace and application settings for all Forge3D entry points.
pub mod desktop;
use crate::lock::{lock_directory, publish_config, settings_folder};
use crate::platform::fs::{Directory, child_dir, child_file, config_dir, file_info, open_root};
use crate::{AppError, Result, Slicer};
use serde::Deserialize;
use std::{
    env,
    io::{self, Read},
    path::{Path, PathBuf},
};

#[derive(Default, Deserialize)]
#[serde(default)]
struct Config {
    root: PathBuf,
    bambu_studio: Option<PathBuf>,
    orca_slicer: Option<PathBuf>,
}

pub fn home() -> Result<PathBuf> {
    let variable = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    env::var_os(variable)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| {
            AppError::new(
                "INVALID_CONFIG",
                format!("{variable} is not set."),
                format!("未设置 {variable}"),
            )
        })
}

// Agent instructions and product folders belong to the same workspace.
pub fn workspace(root: &Path, home: &Path) -> PathBuf {
    let default = home.join("Forge3D");
    if root == default.join("Models") {
        default
    } else {
        root.to_owned()
    }
}

const CONFIG: &str = ".config/forge3d/config.yaml";
const BOM: &[u8] = b"\xef\xbb\xbf";

fn invalid_config(path: &Path) -> AppError {
    AppError::new(
        "INVALID_CONFIG",
        format!("Check the configuration file at {}.", path.display()),
        format!("请检查配置文件 {}。", path.display()),
    )
}

fn read(dir: &Directory) -> io::Result<Option<Vec<u8>>> {
    let mut file = match child_file(dir, "config.yaml") {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err),
    };
    if file_info(&file)?.links != 1 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut data = Vec::new();
    file.read_to_end(&mut data)?;
    Ok(Some(data))
}

fn parse(data: &[u8], path: &Path) -> Result<Config> {
    // Windows PowerShell can prefix UTF-8 config files with a BOM.
    let yaml = data.strip_prefix(BOM).unwrap_or(data);
    serde_yaml::from_slice::<Option<Config>>(yaml)
        .map(Option::unwrap_or_default)
        .map_err(|err| {
            AppError::new(
                "INVALID_CONFIG",
                format!("Could not read configuration {}. {err}", path.display()),
                format!("无法读取配置文件 {}。{err}", path.display()),
            )
        })
}

fn config() -> Result<Config> {
    let home = home()?;
    let dir = config_dir(&open_root(&home)?).and_then(|d| child_dir(&d, "forge3d"));
    match dir.and_then(|d| read(&d)) {
        Ok(Some(data)) => parse(&data, &home.join(CONFIG)),
        Ok(None) => Ok(Config::default()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Config::default()),
        Err(err) => Err(err.into()),
    }
}

/// Only persist an explicit selection made by the user in the desktop app.
pub fn save_root(root: &Path) -> Result<()> {
    save_selection(&home()?, root)
}

fn save_selection(home: &Path, root: &Path) -> Result<()> {
    let path = home.join(CONFIG);
    let invalid = || invalid_config(&path);
    let root = root
        .to_str()
        .filter(|_| root.is_absolute())
        .ok_or_else(invalid)?;
    open_root(Path::new(root))?;
    let dir = lock_directory(settings_folder(&open_root(home)?)?)?;
    let before = read(&dir)?;
    let data = before.as_deref().unwrap_or_default();
    if parse(data, &path)?.root == Path::new(root) {
        return Ok(());
    }

    // Change just the root field. Check all other values after rendering, so
    // comments and user-defined settings survive changes of library.
    let text =
        std::str::from_utf8(data.strip_prefix(BOM).unwrap_or(data)).map_err(|_| invalid())?;
    let mut expected = serde_yaml::from_str::<Option<serde_yaml::Mapping>>(text)
        .map_err(|_| invalid())?
        .unwrap_or_default();
    expected.insert("root".into(), root.into());
    let yaml = text.parse::<yaml_edit::YamlFile>().map_err(|_| invalid())?;
    let value = format!("root: {}\n", serde_json::to_string(root)?)
        .parse::<yaml_edit::Document>()
        .map_err(|_| invalid())?
        .get("root")
        .ok_or_else(invalid)?;
    yaml.ensure_document().set("root", value);
    let rendered = yaml.to_string();
    if serde_yaml::from_str::<serde_yaml::Mapping>(&rendered).map_err(|_| invalid())? != expected {
        return Err(invalid());
    }
    let mut bytes = Vec::new();
    if data.starts_with(BOM) {
        bytes.extend_from_slice(BOM);
    }
    bytes.extend_from_slice(rendered.as_bytes());
    publish_config(&dir, &bytes, before.is_some(), || {
        if read(&dir)? != before {
            return Err(AppError::new(
                "METADATA_CONFLICT",
                "The configuration changed. Choose the library again.",
                "配置已变化，请重新选择模型库。",
            ));
        }
        Ok(())
    })
}

fn expand_home(path: PathBuf) -> Result<PathBuf> {
    match path.strip_prefix("~") {
        Ok(rest) => Ok(home()?.join(rest)),
        Err(_) => Ok(path),
    }
}

pub fn slicer_path(slicer: Slicer) -> Result<Option<PathBuf>> {
    let config = config()?;
    let path = match slicer {
        Slicer::Bambu => config.bambu_studio,
        Slicer::Orca => config.orca_slicer,
    };
    path.map(expand_home).transpose()
}

pub fn resolve_root(override_root: Option<PathBuf>) -> Result<PathBuf> {
    let mut root = override_root.unwrap_or_default();
    if root.as_os_str().is_empty() {
        root = config()?.root;
    }
    if root.as_os_str().is_empty() {
        root = home()?.join("Forge3D");
    }
    Ok(std::path::absolute(expand_home(root)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn saves_only_an_explicit_library_and_keeps_existing_settings() {
        let temp = tempdir().unwrap();
        let home = temp.path();
        let selected = home.join("测试 library #1");
        fs::create_dir(&selected).unwrap();
        let path = home.join(CONFIG);
        assert!(save_selection(home, Path::new("relative")).is_err());
        assert!(save_selection(home, &home.join("missing")).is_err());
        assert!(!path.exists());
        save_selection(home, &selected).unwrap();
        assert_eq!(
            parse(&fs::read(&path).unwrap(), &path).unwrap().root,
            selected
        );
        let old = "\u{feff}# My tools\nroot: ~/old\nother: [a, b]\norca_slicer: ~/Orca\n";
        fs::write(&path, old).unwrap();
        save_selection(home, &selected).unwrap();
        let new = fs::read_to_string(&path).unwrap();
        assert!(new.starts_with("\u{feff}# My tools\n"));
        assert!(new.contains("other: [a, b]"));
        let settings = parse(new.as_bytes(), &path).unwrap();
        assert_eq!(settings.root, selected);
        assert_eq!(settings.orca_slicer, Some("~/Orca".into()));
        save_selection(home, &selected).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), new);
    }

    #[test]
    fn invalid_and_linked_settings_are_never_overwritten() {
        let temp = tempdir().unwrap();
        let home = temp.path();
        let path = home.join(CONFIG);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        for yaml in ["root: [\n", "bambu_studio: [1]\n", "root: a\nroot: b\n"] {
            fs::write(&path, yaml).unwrap();
            assert_eq!(
                save_selection(home, home).unwrap_err().code,
                "INVALID_CONFIG"
            );
            assert_eq!(fs::read_to_string(&path).unwrap(), yaml);
        }
        fs::write(&path, "root: old\n").unwrap();
        fs::hard_link(&path, home.join("linked")).unwrap();
        assert!(save_selection(home, home).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "root: old\n");
    }

    #[test]
    #[cfg(unix)]
    fn settings_refuse_linked_parent_folders() {
        let home = tempdir().unwrap();
        let other = tempdir().unwrap();
        std::os::unix::fs::symlink(other.path(), home.path().join(".config")).unwrap();
        assert!(save_selection(home.path(), home.path()).is_err());
        assert!(!other.path().join("forge3d").exists());
    }
}
