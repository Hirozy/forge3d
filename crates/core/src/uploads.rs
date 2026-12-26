//! Stream a new file into the selected model. The library lock is held
//! only while preparing the destination and committing the completed upload.
use crate::actions::{check_revision, ensure_writable, refresh_model};
use crate::lock::{PendingFile, ensure_folder, exists, lock_library};
use crate::metadata::child_dir;
use crate::platform::fs::{Directory, valid_component};
use crate::{AppError, Model, Result, details, import, scan::file_group};
use std::fs::File;
use std::path::Path;

/// The route selects the destination. A file name can never select a folder.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Destination {
    Assets,
    Originals,
}

impl Destination {
    fn folder(self) -> &'static str {
        match self {
            Self::Assets => "assets",
            Self::Originals => "originals",
        }
    }

    pub fn limit(self) -> u64 {
        match self {
            Self::Assets => 4 << 30,
            Self::Originals => 1 << 30,
        }
    }

    pub fn too_large(self) -> AppError {
        match self {
            Self::Assets => AppError::new(
                "FILE_TOO_LARGE",
                "Choose an attachment no larger than 4 GiB.",
                "单个附件不能超过 4 GiB",
            ),
            Self::Originals => AppError::new(
                "FILE_TOO_LARGE",
                "Choose a 3MF file no larger than 1 GiB.",
                "单个 3MF 原件不能超过 1 GiB",
            ),
        }
    }

    fn check_name(self, name: &str) -> Result<()> {
        let group = file_group(&format!("{}/{name}", self.folder()));
        let supported = match self {
            Self::Assets => matches!(group, "image" | "video" | "asset"),
            Self::Originals => group == "original",
        };
        if supported && valid_component(name) {
            return Ok(());
        }
        Err(match self {
            Self::Assets => AppError::new(
                "INVALID_PATH",
                "Choose a supported attachment with a valid filename.",
                "请选择文件名有效且格式受支持的附件",
            ),
            Self::Originals => AppError::new(
                "INVALID_PATH",
                "Choose an original 3MF file with a valid name.",
                "请选择文件名有效的 3MF 原件",
            ),
        })
    }
}

pub struct Upload {
    destination: Destination,
    model: Directory,
    pending: PendingFile,
    name: String,
}

fn changed() -> AppError {
    AppError::new(
        "METADATA_CONFLICT",
        "The model or destination folder changed. Refresh and upload the file again.",
        "模型或目标目录发生了变化，请刷新后重新上传",
    )
}

fn model_dir(library: &Directory, model: &Model) -> Result<Directory> {
    ensure_writable(model)?;
    let dir = child_dir(library, &model.dir).map_err(|_| changed())?;
    check_revision(&dir, model)?;
    Ok(dir)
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

pub fn begin(
    root: &Path,
    id: &str,
    destination: Destination,
    name: &str,
) -> Result<(Upload, File)> {
    destination.check_name(name)?;
    let library = lock_library(root)?;
    let model = model_dir(&library, &details(root, id)?)?;
    let folder = destination.folder();
    let dir = ensure_folder(&model, folder)?;
    if exists(&dir, name)? {
        return Err(AppError::new(
            "TARGET_EXISTS",
            format!("{name} already exists in {folder}. Choose another name."),
            format!("{folder}/ 中已存在 {name}，请换个文件名"),
        ));
    }
    let (pending, writer) = PendingFile::create(dir)?;
    Ok((
        Upload {
            destination,
            model,
            pending,
            name: name.into(),
        },
        writer,
    ))
}

impl Upload {
    /// The caller must flush, sync and close its writer before committing.
    pub fn finish(self, root: &Path, id: &str, size: u64) -> Result<Model> {
        let written = self.pending.size()?;
        if size > self.destination.limit() || written > self.destination.limit() {
            return Err(self.destination.too_large());
        }
        if size == 0 || written != size {
            return Err(AppError::new(
                "INVALID_FILE",
                "The file is empty or incomplete. Upload the file again.",
                "文件为空或上传不完整，请重新上传",
            ));
        }
        // Validate the staged bytes using the same rules as a new model import.
        if self.destination == Destination::Originals {
            import::validate_original(&mut self.pending.reader()?, &self.name)?;
        }
        let library = lock_library(root)?;
        let model = model_dir(&library, &details(root, id)?)?;
        let dir = child_dir(&model, self.destination.folder()).map_err(|_| changed())?;
        if !same_dir(&self.model, &model)? || !same_dir(&self.pending.dir, &dir)? {
            return Err(changed());
        }
        self.pending.publish(&self.name)?;
        refresh_model(root, id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::tests::{ID, ORIGINAL, fixture, model_yaml};
    use std::{fs, io::Write};

    fn staged(root: &Path, name: &str, data: &[u8]) -> Upload {
        let (upload, mut file) = begin(root, ID, Destination::Assets, name).unwrap();
        file.write_all(data).unwrap();
        file.sync_all().unwrap();
        upload
    }

    #[test]
    fn attachments_appear_only_after_commit_and_preserve_project_and_metadata() {
        let (tmp, model) = fixture();
        let root = tmp.path();
        let original = fs::read(model.join(ORIGINAL)).unwrap();
        let yaml = model_yaml("# keep this comment\nname: example\n");
        fs::write(model.join("model.yaml"), &yaml).unwrap();
        for (name, group) in [
            ("打印 + 1.MP4", "video"),
            ("sample.png", "image"),
            ("guide.pdf", "asset"),
        ] {
            let path = format!("assets/{name}");
            let upload = staged(root, name, b"data");
            assert!(!model.join(&path).exists());
            assert!(details(root, ID).unwrap().find(&path).is_err());
            let updated = upload.finish(root, ID, 4).unwrap();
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
    fn original_is_not_published_if_model_becomes_read_only() {
        let (tmp, model) = fixture();
        let root = tmp.path();
        let bytes = fs::read(model.join(ORIGINAL)).unwrap();
        let (upload, mut writer) = begin(root, ID, Destination::Originals, "new.3mf").unwrap();
        writer.write_all(&bytes).unwrap();
        writer.sync_all().unwrap();
        drop(writer);
        let yaml = model_yaml("schema_version: 9999\n");
        fs::write(model.join("model.yaml"), &yaml).unwrap();
        // Unsupported metadata cannot supply a trusted UUID for the pending upload.
        assert!(crate::scan::scan(root, false).unwrap().models[0].read_only);
        assert_eq!(
            upload
                .finish(root, ID, bytes.len() as u64)
                .unwrap_err()
                .code,
            "NOT_FOUND"
        );
        assert_eq!(fs::read_dir(model.join("originals")).unwrap().count(), 0);
        assert_eq!(fs::read_to_string(model.join("model.yaml")).unwrap(), yaml);
        assert_eq!(fs::read(model.join(ORIGINAL)).unwrap(), bytes);
    }

    #[test]
    fn upload_destination_must_still_match_the_scan() {
        let (tmp, model) = fixture();
        let root = tmp.path();
        let library = lock_library(root).unwrap();
        let scanned = details(root, ID).unwrap();
        let yaml = format!("id: {}\n", uuid::Uuid::new_v4());
        fs::write(model.join("model.yaml"), yaml).unwrap();
        assert!(matches!(model_dir(&library, &scanned), Err(e) if e.code == "METADATA_CONFLICT"));
    }

    #[test]
    fn replacing_the_model_uuid_cancels_an_in_progress_upload() {
        let (tmp, model) = fixture();
        let root = tmp.path();
        let upload = staged(root, "clip.mp4", b"data");
        let yaml = format!("id: {}\n", uuid::Uuid::new_v4());
        fs::write(model.join("model.yaml"), &yaml).unwrap();
        assert_eq!(upload.finish(root, ID, 4).unwrap_err().code, "NOT_FOUND");
        assert_eq!(fs::read_dir(model.join("assets")).unwrap().count(), 0);
        assert_eq!(fs::read_to_string(model.join("model.yaml")).unwrap(), yaml);
    }

    #[test]
    fn overlapping_uploads_do_not_overwrite() {
        let (tmp, model) = fixture();
        let root = tmp.path();
        let name = "clip.mp4";
        let first = staged(root, name, b"first");
        let second = staged(root, name, b"second");
        second.finish(root, ID, 6).unwrap();
        assert_eq!(first.finish(root, ID, 5).unwrap_err().code, "TARGET_EXISTS");
        assert_eq!(
            begin(root, ID, Destination::Assets, name)
                .err()
                .unwrap()
                .code,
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
            assert_eq!(
                begin(root, ID, Destination::Assets, name)
                    .err()
                    .unwrap()
                    .code,
                "INVALID_PATH"
            );
        }
        let assets = model.join("assets");
        assert!(!assets.exists());
        let (upload, mut writer) = begin(root, ID, Destination::Assets, "movie.mov").unwrap();
        writer.write_all(b"partial").unwrap();
        // Cancelling a request can drop the guard before the async writer.
        drop(upload);
        drop(writer);
        for (data, size, code) in [
            ("", 0, "INVALID_FILE"),
            ("a", 2, "INVALID_FILE"),
            ("b", Destination::Assets.limit() + 1, "FILE_TOO_LARGE"),
        ] {
            let upload = staged(root, "sample.mp4", data.as_bytes());
            assert_eq!(upload.finish(root, ID, size).unwrap_err().code, code);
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
            upload.finish(root, ID, 4).unwrap_err().code,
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
        assert!(upload.finish(root, ID, 4).is_err());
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
        symlink(outside.path(), model.join("originals")).unwrap();
        assert!(begin(root, ID, Destination::Originals, "new.3mf").is_err());
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
        let assets = model.join("assets");
        symlink(outside.path(), &assets).unwrap();
        assert!(begin(root, ID, Destination::Assets, "a.mp4").is_err());
        fs::remove_file(&assets).unwrap();

        let upload = staged(root, "a.mp4", b"data");
        let moved = root.join("moved");
        fs::rename(&assets, &moved).unwrap();
        symlink(outside.path(), &assets).unwrap();
        assert!(upload.finish(root, ID, 4).is_err());
        assert_eq!(fs::read_dir(&moved).unwrap().count(), 0);
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
        fs::remove_file(&assets).unwrap();
        fs::rename(moved, &assets).unwrap();

        // Even the same assets inode must not be published under a replacement model.
        let upload = staged(root, "a.mp4", b"data");
        let old = root.join("old-model");
        fs::rename(&model, &old).unwrap();
        fs::create_dir(&model).unwrap();
        fs::rename(old.join("model.yaml"), model.join("model.yaml")).unwrap();
        fs::rename(old.join("assets"), &assets).unwrap();
        assert_eq!(
            upload.finish(root, ID, 4).unwrap_err().code,
            "METADATA_CONFLICT"
        );
        assert_eq!(fs::read_dir(assets).unwrap().count(), 0);
    }
}
