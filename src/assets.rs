//! Stream an attachment into the selected model. The library lock is held
//! only while preparing the destination and committing the completed upload.
use crate::actions::{ensure_writable, refresh_model};
use crate::lock::{PendingFile, ensure_folder, exists, lock_library};
use crate::metadata::child_dir;
use crate::platform::fs::{Directory, valid_component};
use crate::{AppError, Model, Result, details, scan::file_group};
use std::fs::File;
use std::path::Path;

pub const LIMIT: u64 = 4 * 1024 * 1024 * 1024;

pub fn too_large() -> AppError {
    AppError::new(
        "FILE_TOO_LARGE",
        "Choose an attachment no larger than 4 GiB.",
        "单个附件不能超过 4 GiB",
    )
}

pub struct Upload {
    model: Directory,
    pending: PendingFile,
    name: String,
}

fn changed() -> AppError {
    AppError::new(
        "METADATA_CONFLICT",
        "The model or its assets folder changed. Refresh and upload the file again.",
        "模型或附件目录发生了变化，请刷新后重新上传",
    )
}

fn model_dir(root: &Path, library: &Directory, number: &str) -> Result<Directory> {
    let model = details(root, number)?;
    ensure_writable(&model)?;
    child_dir(library, &model.dir).map_err(|_| changed())
}

fn same_dir(a: &Directory, b: &Directory) -> std::io::Result<bool> {
    #[cfg(unix)]
    {
        use crate::platform::fs::file_info;
        Ok(file_info(a)?.id == file_info(b)?.id)
    }
    #[cfg(windows)]
    {
        // Directory pins this path and every ancestor against renames.
        Ok(a.path() == b.path())
    }
}

pub fn begin(root: &Path, number: &str, name: &str) -> Result<(Upload, File)> {
    if !valid_component(name)
        || !matches!(
            file_group(&format!("assets/{name}")),
            "image" | "video" | "asset"
        )
    {
        return Err(AppError::new(
            "INVALID_PATH",
            "Choose a supported attachment with a valid filename.",
            "请选择文件名有效且格式受支持的附件",
        ));
    }
    let library = lock_library(root)?;
    let model = model_dir(root, &library, number)?;
    let assets = ensure_folder(&model, "assets")?;
    if exists(&assets, name)? {
        return Err(AppError::new(
            "TARGET_EXISTS",
            format!("{name} already exists in assets. Choose another name."),
            format!("附件目录中已存在 {name}，请换个文件名"),
        ));
    }
    let (pending, writer) = PendingFile::create(assets)?;
    Ok((
        Upload {
            model,
            pending,
            name: name.into(),
        },
        writer,
    ))
}

impl Upload {
    /// The caller must flush, sync and close its writer before committing.
    pub fn finish(self, root: &Path, number: &str, size: u64) -> Result<Model> {
        let library = lock_library(root)?;
        let model = model_dir(root, &library, number)?;
        let assets = child_dir(&model, "assets").map_err(|_| changed())?;
        if !same_dir(&self.model, &model)? || !same_dir(&self.pending.dir, &assets)? {
            return Err(changed());
        }
        let written = self.pending.size()?;
        if size > LIMIT || written > LIMIT {
            return Err(too_large());
        }
        if size == 0 || written != size {
            return Err(AppError::new(
                "INVALID_FILE",
                "The attachment is empty or incomplete. Upload the file again.",
                "附件为空或上传不完整，请重新上传",
            ));
        }
        self.pending.publish(&self.name)?;
        refresh_model(root, number)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::tests::{ORIGINAL, fixture};
    use std::{fs, io::Write};

    fn staged(root: &Path, name: &str, data: &[u8]) -> Upload {
        let (upload, mut file) = begin(root, "034", name).unwrap();
        file.write_all(data).unwrap();
        file.sync_all().unwrap();
        upload
    }

    #[test]
    fn attachments_appear_only_after_commit_and_preserve_project_and_metadata() {
        let (tmp, model) = fixture();
        let root = tmp.path();
        let original = fs::read(model.join(ORIGINAL)).unwrap();
        let yaml = "# keep this comment\nname: example\n";
        fs::write(model.join("model.yaml"), yaml).unwrap();
        for (name, group) in [
            ("打印 + 1.MP4", "video"),
            ("sample.png", "image"),
            ("guide.pdf", "asset"),
        ] {
            let path = format!("assets/{name}");
            let upload = staged(root, name, b"data");
            assert!(!model.join(&path).exists());
            assert!(details(root, "034").unwrap().find(&path).is_err());
            let updated = upload.finish(root, "034", 4).unwrap();
            let file = updated.find(&path).unwrap();
            assert_eq!(file.group, group);
            assert_eq!(file.size, 4);
            assert_eq!(fs::read(model.join(&path)).unwrap(), b"data");
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_HIDDEN;
                let attrs = model.join(&path).metadata().unwrap().file_attributes();
                assert_eq!(attrs & FILE_ATTRIBUTE_HIDDEN, 0);
            }
        }
        assert_eq!(fs::read_dir(model.join("assets")).unwrap().count(), 3);
        assert_eq!(fs::read_to_string(model.join("model.yaml")).unwrap(), yaml);
        assert_eq!(fs::read(model.join(ORIGINAL)).unwrap(), original);
    }

    #[test]
    fn overlapping_uploads_do_not_overwrite() {
        let (tmp, model) = fixture();
        let root = tmp.path();
        let name = "clip.mp4";
        let first = staged(root, name, b"first");
        let second = staged(root, name, b"second");
        second.finish(root, "034", 6).unwrap();
        assert_eq!(
            first.finish(root, "034", 5).unwrap_err().code,
            "TARGET_EXISTS"
        );
        assert_eq!(
            begin(root, "034", name).err().unwrap().code,
            "TARGET_EXISTS"
        );
        assert_eq!(fs::read(model.join("assets/clip.mp4")).unwrap(), b"second");
        assert_eq!(fs::read_dir(model.join("assets")).unwrap().count(), 1);
    }

    #[test]
    fn invalid_or_cancelled_uploads_leave_no_files() {
        let (tmp, model) = fixture();
        let root = tmp.path();
        for name in [
            "../x.mp4",
            "dir/file.pdf",
            "x\\file.png",
            ".tmp.mp4",
            ORIGINAL,
            "model.yaml",
            "app.exe",
        ] {
            assert_eq!(begin(root, "034", name).err().unwrap().code, "INVALID_PATH");
        }
        let assets = model.join("assets");
        assert!(!assets.exists());
        let (upload, mut writer) = begin(root, "034", "movie.mov").unwrap();
        writer.write_all(b"partial").unwrap();
        // Cancelling a request can drop the guard before the async writer.
        drop(upload);
        drop(writer);
        for (data, size, code) in [
            ("", 0, "INVALID_FILE"),
            ("a", 2, "INVALID_FILE"),
            ("b", LIMIT + 1, "FILE_TOO_LARGE"),
        ] {
            let upload = staged(root, "sample.mp4", data.as_bytes());
            assert_eq!(upload.finish(root, "034", size).unwrap_err().code, code);
        }
        assert_eq!(fs::read_dir(assets).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn reject_links_inserted_during_upload() {
        use std::os::unix::fs::symlink;
        let (tmp, model) = fixture();
        let root = tmp.path();
        let source = model.join(ORIGINAL);
        let bytes = fs::read(&source).unwrap();
        let assets = model.join("assets");
        let target = assets.join("a.mp4");
        let upload = staged(root, "a.mp4", b"data");
        symlink(&source, &target).unwrap();
        assert_eq!(
            upload.finish(root, "034", 4).unwrap_err().code,
            "TARGET_EXISTS"
        );
        assert!(target.is_symlink());
        fs::remove_file(&target).unwrap();

        let upload = staged(root, "a.mp4", b"data");
        let temp = fs::read_dir(assets)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        fs::remove_file(&temp).unwrap();
        symlink(&source, &temp).unwrap();
        assert!(upload.finish(root, "034", 4).is_err());
        assert!(temp.is_symlink());
        assert!(!target.exists());
        assert_eq!(fs::read(source).unwrap(), bytes);
    }

    #[cfg(unix)]
    #[test]
    fn reject_directory_links_and_detect_replaced_folders() {
        use std::os::unix::fs::symlink;
        let (tmp, model) = fixture();
        let root = tmp.path();
        let outside = tempfile::tempdir().unwrap();
        let assets = model.join("assets");
        symlink(outside.path(), &assets).unwrap();
        assert!(begin(root, "034", "a.mp4").is_err());
        fs::remove_file(&assets).unwrap();

        let upload = staged(root, "a.mp4", b"data");
        let moved = root.join("moved");
        fs::rename(&assets, &moved).unwrap();
        symlink(outside.path(), &assets).unwrap();
        assert!(upload.finish(root, "034", 4).is_err());
        assert_eq!(fs::read_dir(&moved).unwrap().count(), 0);
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
        fs::remove_file(&assets).unwrap();
        fs::rename(moved, &assets).unwrap();

        // Even the same assets inode must not be published under a replacement model.
        let upload = staged(root, "a.mp4", b"data");
        let old = root.join("old-model");
        fs::rename(&model, &old).unwrap();
        fs::create_dir(&model).unwrap();
        fs::rename(old.join("assets"), &assets).unwrap();
        assert_eq!(
            upload.finish(root, "034", 4).unwrap_err().code,
            "METADATA_CONFLICT"
        );
        assert_eq!(fs::read_dir(assets).unwrap().count(), 0);
    }
}
