//! Desktop file selection, staged copies and export. The webview only sees
//! opaque selection IDs. Source paths come from the OS picker or a drop event.
use crate::{
    AppError, Model, Result, image, lock,
    platform::fs::{file_info, open_local_source, open_root},
    uploads::{self, Destination},
};
use std::{
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub struct Selection {
    path: PathBuf,
    before: lock::Fingerprint,
    size: u64,
}

fn changed() -> AppError {
    AppError::new(
        "SOURCE_CHANGED",
        "The selected file changed. Choose it again.",
        "所选文件已变化，请重新选择。",
    )
}

impl Selection {
    pub fn new(path: PathBuf) -> Result<Self> {
        if !path.is_absolute() {
            return Err(changed());
        }
        let file = open_local_source(Path::new(""), &path)?;
        if file_info(&file)?.links != 1 {
            return Err(changed());
        }
        Ok(Self {
            path,
            before: lock::fingerprint(&file)?,
            size: file.metadata()?.len(),
        })
    }

    pub fn name(&self) -> &str {
        // open_local_source checked the final component and its encoding.
        self.path.file_name().unwrap().to_str().unwrap()
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    fn checked(&self) -> Result<File> {
        let file = open_local_source(Path::new(""), &self.path)?;
        if file_info(&file)?.links != 1 || lock::fingerprint(&file)? != self.before {
            return Err(changed());
        }
        Ok(file)
    }

    pub fn checked_path(&self) -> Result<&Path> {
        self.checked()?;
        Ok(&self.path)
    }

    pub fn copy_into(
        &self,
        root: &Path,
        number: &str,
        destination: Destination,
        name: &str,
        mut progress: impl FnMut(u8),
    ) -> Result<Model> {
        if self.size > destination.limit() {
            return Err(destination.too_large());
        }
        let mut source = self.checked()?;
        let (pending, mut writer) = uploads::begin(root, number, destination, name)?;
        let mut buffer = vec![0; 256 * 1024];
        let mut total = 0;
        let mut previous = 0;
        loop {
            let n = source.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            total += n as u64;
            if total > self.size {
                return Err(changed());
            }
            writer.write_all(&buffer[..n])?;
            let percent = (100 * total / self.size) as u8;
            if percent != previous {
                progress(percent);
                previous = percent;
            }
        }
        writer.sync_all()?;
        drop(writer);
        self.checked()?;
        if total != self.size {
            return Err(changed());
        }
        pending.finish(root, number, total)
    }
}

/// Save only attachments, never overwrite an existing file (including originals).
pub fn save_as(root: &Path, model: &Model, path: &str, target: &Path) -> Result<()> {
    let entry = model.find(path)?;
    let open = || image::open_asset(root, model, entry);
    let mut src = open()?;
    let name = target
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(changed)?;
    let dir = open_root(target.parent().ok_or_else(changed)?)?;
    lock::copy_checked(&mut src, &dir, name, || {
        open().map_err(std::io::Error::other)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        actions::tests::{ORIGINAL, fixture},
        details,
    };
    use std::fs;

    #[test]
    fn upload_and_export_preserve_existing_files() {
        let (tmp, dir) = fixture();
        let root = tmp.path().canonicalize().unwrap();
        let path = root.join("guide.pdf");
        let data = vec![42u8; 560_000];
        fs::write(&path, &data).unwrap();
        let picked = Selection::new(path.clone()).unwrap();
        let mut progress = Vec::new();
        let model = picked
            .copy_into(&root, "034", Destination::Assets, picked.name(), |p| {
                progress.push(p)
            })
            .unwrap();
        assert_eq!(progress.last(), Some(&100));
        assert!(progress.len() > 1);
        let file = "assets/guide.pdf";
        let out = root.join("export.pdf");
        save_as(&root, &model, file, &out).unwrap();
        assert_eq!(fs::read(&out).unwrap(), data);
        let original = dir.join(ORIGINAL);
        let before = fs::read(&original).unwrap();
        assert!(save_as(&root, &model, file, &original).is_err());
        assert_eq!(fs::read(&original).unwrap(), before);
        assert!(save_as(&root, &model, ORIGINAL, &root.join("copy.3mf")).is_err());
        fs::write(&path, b"change").unwrap();
        assert!(picked.checked_path().is_err());
        assert!(
            picked
                .copy_into(&root, "034", Destination::Assets, "two.pdf", |_| {})
                .is_err()
        );
        assert!(
            details(&root, "034")
                .unwrap()
                .find("assets/two.pdf")
                .is_err()
        );
    }

    #[cfg(unix)]
    #[test]
    fn picker_rejects_links_and_replacements_during_copy() {
        let (tmp, dir) = fixture();
        let root = tmp.path().canonicalize().unwrap();
        let path = root.join("notes.txt");
        fs::write(&path, b"data").unwrap();
        let link = root.join("link.txt");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(Selection::new(link).is_err());
        let picked = Selection::new(path.clone()).unwrap();
        let result = picked.copy_into(&root, "034", Destination::Assets, picked.name(), |_| {
            fs::rename(&path, root.join("old.txt")).unwrap();
            fs::write(&path, b"more").unwrap();
        });
        assert_eq!(result.unwrap_err().code, "SOURCE_CHANGED");
        assert_eq!(fs::read_dir(dir.join("assets")).unwrap().count(), 0);
    }
}
