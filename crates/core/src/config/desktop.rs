//! Per-user desktop state is independent of config.yaml and of every model library.
use super::*;
use crate::lock::write_atomic;
use std::fs::{File, TryLockError};

const PREFERENCES: &str = "desktop.json";
const LEASE: &str = "desktop.lock";
const WAKE: &str = "desktop.wake";

fn bytes(dir: &Directory, name: &str) -> io::Result<Option<Vec<u8>>> {
    let file = match child_file(dir, name) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if file_info(&file)?.links != 1 || file.metadata()?.len() > 4 * 1024 * 1024 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut data = Vec::new();
    file.take(4 * 1024 * 1024).read_to_end(&mut data)?;
    Ok(Some(data))
}

fn store(dir: &Directory, name: &str, data: &[u8]) -> Result<()> {
    let before = bytes(dir, name)?;
    if before.as_deref() == Some(data) {
        return Ok(());
    }
    write_atomic(dir, name, data, before.is_some(), |_| {
        if bytes(dir, name)? != before {
            return Err(AppError::new(
                "METADATA_CONFLICT",
                "Desktop settings changed.",
                "桌面偏好已变化。",
            ));
        }
        Ok(())
    })
}

pub fn load_preferences() -> Result<Option<Vec<u8>>> {
    Ok(bytes(
        &settings_folder(&open_root(&home()?)?)?,
        PREFERENCES,
    )?)
}

pub fn save_preferences(data: &[u8]) -> Result<()> {
    let dir = lock_directory(settings_folder(&open_root(&home()?)?)?)?;
    store(&dir, PREFERENCES, data)
}

/// A persistent file is locked only for the lifetime of the desktop process.
/// Relaunches change an opaque token. No paths or commands cross this boundary.
pub struct Session {
    _lease: File,
    home: PathBuf,
    wake: Option<Vec<u8>>,
}

impl Session {
    pub fn acquire() -> Result<Option<Self>> {
        Self::acquire_at(&home()?)
    }

    fn acquire_at(home: &Path) -> Result<Option<Self>> {
        let dir = settings_folder(&open_root(home)?)?;
        let guard = lock_directory(dir)?;
        if !crate::lock::exists(&guard, LEASE)? {
            write_atomic(&guard, LEASE, io::empty(), false, |_| Ok(()))?;
        }
        let lease = child_file(&guard, LEASE)?;
        if file_info(&lease)?.links != 1 {
            return Err(io::Error::from(io::ErrorKind::InvalidInput).into());
        }
        match lease.try_lock() {
            Ok(()) => Ok(Some(Self {
                _lease: lease,
                wake: bytes(&guard, WAKE).unwrap_or_default(),
                home: home.to_owned(),
            })),
            Err(TryLockError::WouldBlock) => {
                // A failed notification must not create another writable window.
                if let Err(error) = store(&guard, WAKE, uuid::Uuid::new_v4().as_bytes()) {
                    eprintln!("Could not activate the existing Forge3D window: {error}");
                }
                Ok(None)
            }
            Err(TryLockError::Error(error)) => Err(error.into()),
        }
    }

    pub fn take_wake(&mut self) -> Result<bool> {
        let next = bytes(
            &child_dir(&config_dir(&open_root(&self.home)?)?, "forge3d")?,
            WAKE,
        )?;
        let changed = next != self.wake;
        self.wake = next;
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relaunch_requests_activation_and_dropped_leases_are_reusable() {
        let home = tempfile::tempdir().unwrap();
        let acquire = || Session::acquire_at(home.path()).unwrap();
        let mut primary = acquire().unwrap();
        assert!(!primary.take_wake().unwrap());
        for _ in 0..2 {
            assert!(acquire().is_none());
            assert!(primary.take_wake().unwrap());
            assert!(!primary.take_wake().unwrap());
        }
        let wake = home.path().join(".config/forge3d/desktop.wake");
        std::fs::hard_link(&wake, wake.with_extension("linked")).unwrap();
        assert!(acquire().is_none());
        drop(primary);
        assert!(acquire().is_some());
    }

    #[test]
    fn preferences_preserve_other_settings_and_reject_linked_files() {
        let temp = tempfile::tempdir().unwrap();
        let dir = settings_folder(&open_root(temp.path()).unwrap()).unwrap();
        let settings = temp.path().join(".config/forge3d");
        let config = settings.join("config.yaml");
        std::fs::write(&config, "root: ~/Models").unwrap();
        store(&dir, PREFERENCES, b"{}").unwrap();
        store(&dir, PREFERENCES, br#"{"zh":true}"#).unwrap();
        let prefs = settings.join(PREFERENCES);
        std::fs::hard_link(&prefs, settings.join("other")).unwrap();
        assert!(store(&dir, PREFERENCES, b"{}").is_err());
        assert_eq!(std::fs::read_to_string(prefs).unwrap(), r#"{"zh":true}"#);
        assert_eq!(std::fs::read_to_string(config).unwrap(), "root: ~/Models");
    }
}
