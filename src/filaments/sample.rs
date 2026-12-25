//! Keep a product's sample beside its metadata. Never overwrite a previous
//! photo: a new sample of the same format gets a content-derived filename.
use crate::lock::publish;
use crate::metadata::{child_file, open_relative};
use crate::platform::fs::{Directory, file_info, open_local_source};
use crate::{AppError, Result};
use ::image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, guess_format};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, Cursor, Read};
use std::path::Path;

pub const LIMIT: usize = 16 << 20;
pub const BATCH_LIMIT: usize = 64 << 20;
pub const MAX_FILES: usize = 16;
const LEGACY_PREFIX: &str = "filament-images/";

#[derive(Debug)]
pub struct Sample {
    bytes: Vec<u8>,
    format: ImageFormat,
}

pub struct Upload {
    pub replace_cover: bool,
    pub photos: Vec<Sample>,
}

// Decode and check the whole request before acquiring a write lock.
pub fn batch<T>(
    files: Vec<T>,
    replace_cover: bool,
    load: impl Fn(T) -> Result<Sample>,
) -> Result<Option<Upload>> {
    if files.is_empty() {
        return Ok(None);
    }
    if replace_cover && files.len() != 1 {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            "Use either image_path or image_paths.",
            "请只使用 image_path 或 image_paths 中的一项。",
        ));
    }
    let too_large = || {
        AppError::new(
            "FILE_TOO_LARGE",
            "Send up to 16 images and 64 MiB per upload.",
            "每次最多上传 16 张图片，合计不超过 64 MiB。",
        )
    };
    if files.len() > MAX_FILES {
        return Err(too_large());
    }
    let mut photos = Vec::new();
    let mut total = 0;
    for file in files {
        let photo = load(file)?;
        total += photo.bytes.len();
        if total > BATCH_LIMIT {
            return Err(too_large());
        }
        photos.push(photo);
    }
    Ok(Some(Upload {
        replace_cover,
        photos,
    }))
}

fn invalid_path() -> AppError {
    AppError::new(
        "INVALID_PATH",
        "Choose a local sample image file without links or parent directory references.",
        "请选择本地示例图文件，路径中不能包含链接或上级目录。",
    )
}

fn invalid_image() -> AppError {
    AppError::new(
        "INVALID_FILE",
        "Choose a valid JPEG, PNG or WebP sample image up to 25 megapixels.",
        "请选择有效的 JPEG、PNG 或 WebP 示例图，图片最多 2500 万像素。",
    )
}

fn check_size(len: usize) -> Result<()> {
    if len > LIMIT {
        return Err(AppError::new(
            "FILE_TOO_LARGE",
            "The sample image exceeds 16 MiB.",
            "耗材示例图超过 16 MiB。",
        ));
    }
    Ok(())
}

fn load(file: &File) -> Result<Vec<u8>> {
    if file_info(file)?.links != 1 {
        return Err(invalid_path());
    }
    let mut bytes = Vec::new();
    file.take(LIMIT as u64 + 1).read_to_end(&mut bytes)?;
    check_size(bytes.len())?;
    Ok(bytes)
}

pub fn from_local(root: &Path, path: &Path) -> Result<Sample> {
    if path.to_string_lossy().contains("://") {
        return Err(invalid_path());
    }
    let file = open_local_source(root, path).map_err(|_| invalid_path())?;
    from_bytes(load(&file)?)
}

pub fn from_bytes(bytes: Vec<u8>) -> Result<Sample> {
    check_size(bytes.len())?;
    let format = guess_format(&bytes).map_err(|_| invalid_image())?;
    if !matches!(
        format,
        ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP
    ) {
        return Err(invalid_image());
    }
    let mut reader = ImageReader::with_format(Cursor::new(&bytes), format);
    let mut limits = Limits::default();
    limits.max_alloc = Some(128 << 20);
    reader.limits(limits);
    let decoder = reader.into_decoder().map_err(|_| invalid_image())?;
    let (width, height) = decoder.dimensions();
    if !(1..=25_000_000).contains(&(u64::from(width) * u64::from(height)))
        || decoder.total_bytes() > 128 << 20
    {
        return Err(invalid_image());
    }
    DynamicImage::from_decoder(decoder).map_err(|_| invalid_image())?;
    Ok(Sample { bytes, format })
}

fn hashed_filename(name: &str) -> bool {
    let Some((digest, ext)) = name.split_once('.') else {
        return false;
    };
    digest.len() == 64
        && digest
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        && matches!(ext, "jpg" | "png" | "webp")
}

pub fn valid_path(name: &str) -> bool {
    matches!(name, "sample.jpg" | "sample.png" | "sample.webp")
        || name.strip_prefix("sample-").is_some_and(hashed_filename)
}

pub fn valid_legacy_path(path: &str) -> bool {
    path.strip_prefix(LEGACY_PREFIX)
        .is_some_and(hashed_filename)
}

pub fn legacy(root: &Path, path: &str) -> Result<Sample> {
    if !valid_legacy_path(path) {
        return Err(invalid_path());
    }
    let sample = from_bytes(load(&open_relative(root, path)?)?)?;
    if path[LEGACY_PREFIX.len()..] != sample.hashed_name() {
        return Err(invalid_image());
    }
    Ok(sample)
}

pub fn read(dir: &Directory, name: &str) -> Result<(Vec<u8>, &'static str)> {
    if !valid_path(name) {
        return Err(invalid_path());
    }
    let sample = from_bytes(load(&child_file(dir, name)?)?)?;
    if name != sample.simple_name() && name != format!("sample-{}", sample.hashed_name()) {
        return Err(invalid_image());
    }
    Ok(sample.into_parts())
}

impl Sample {
    pub fn into_parts(self) -> (Vec<u8>, &'static str) {
        (self.bytes, self.format.to_mime_type())
    }

    fn simple_name(&self) -> String {
        format!("sample.{}", self.format.extensions_str()[0])
    }

    fn hashed_name(&self) -> String {
        format!(
            "{:x}.{}",
            Sha256::digest(&self.bytes),
            self.format.extensions_str()[0]
        )
    }

    fn store_if_available(&self, dir: &Directory, name: &str) -> Result<bool> {
        match child_file(dir, name) {
            Ok(file) if file.metadata()?.len() != self.bytes.len() as u64 => {
                if file_info(&file)?.links != 1 {
                    return Err(invalid_path());
                }
                Ok(false)
            }
            Ok(file) => Ok(load(&file)? == self.bytes),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                publish(dir, name, self.bytes.as_slice(), false, |_| Ok(()))?;
                Ok(true)
            }
            Err(e) => Err(e.into()),
        }
    }

    /// The caller holds the library lock until filament.yaml is published.
    pub fn store(&self, dir: &Directory) -> Result<String> {
        let name = self.simple_name();
        if self.store_if_available(dir, &name)? {
            return Ok(name);
        }
        let fallback = format!("sample-{}", self.hashed_name());
        if self.store_if_available(dir, &fallback)? {
            return Ok(fallback);
        }
        Err(AppError::new(
            "TARGET_EXISTS",
            "A different file already occupies the sample image path.",
            "示例图路径已存在其他文件。",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lock::{ensure_folder, lock_library};
    use std::fs;

    fn picture(format: ImageFormat, width: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        DynamicImage::new_rgb8(width, 1)
            .write_to(&mut Cursor::new(&mut bytes), format)
            .unwrap();
        bytes
    }

    #[test]
    fn store_once_and_verify_replacements_without_overwriting() {
        let tmp = tempfile::tempdir().unwrap();
        let lock = lock_library(tmp.path()).unwrap();
        let dir = ensure_folder(&lock, "product").unwrap();
        let product = tmp.path().join("product");
        for (format, ext) in [
            (ImageFormat::Png, "png"),
            (ImageFormat::Jpeg, "jpg"),
            (ImageFormat::WebP, "webp"),
        ] {
            let bytes = picture(format, 1);
            let image = from_bytes(bytes.clone()).unwrap();
            let name = image.store(&dir).unwrap();
            assert_eq!(name, format!("sample.{ext}"));
            assert_eq!(image.store(&dir).unwrap(), name);
            let replacement = from_bytes(picture(format, 2)).unwrap();
            let fallback = replacement.store(&dir).unwrap();
            assert_eq!(
                fallback,
                format!("sample-{:x}.{ext}", Sha256::digest(&replacement.bytes))
            );
            assert_eq!(replacement.store(&dir).unwrap(), fallback);
            assert_eq!(read(&dir, &fallback).unwrap().0, replacement.bytes);
            assert_eq!(
                read(&dir, &name).unwrap(),
                (bytes.clone(), format.to_mime_type())
            );
            fs::write(product.join(&fallback), &bytes).unwrap();
            assert!(read(&dir, &fallback).is_err());
            assert_eq!(replacement.store(&dir).unwrap_err().code, "TARGET_EXISTS");
            assert_eq!(fs::read(product.join(&fallback)).unwrap(), bytes);
        }
        assert_eq!(fs::read_dir(&product).unwrap().count(), 6);
        fs::write(product.join("sample.png"), picture(ImageFormat::Jpeg, 1)).unwrap();
        assert!(read(&dir, "sample.png").is_err());
        fs::write(product.join("sample.png"), b"invalid").unwrap();
        assert!(read(&dir, "sample.png").is_err());
    }

    #[test]
    fn import_legacy_by_checked_digest_and_format() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let bytes = picture(ImageFormat::Png, 1);
        let path = format!("filament-images/{:x}.png", Sha256::digest(&bytes));
        assert!(valid_legacy_path(&path));
        assert!(!valid_path(&path));
        fs::create_dir(root.join("filament-images")).unwrap();
        fs::write(root.join(&path), &bytes).unwrap();
        let image = legacy(root, &path).unwrap();
        let lock = lock_library(root).unwrap();
        let dir = ensure_folder(&lock, "product").unwrap();
        let name = image.store(&dir).unwrap();
        assert_eq!(read(&dir, &name).unwrap(), image.into_parts());
        assert_eq!(fs::read(root.join(&path)).unwrap(), bytes);
        fs::write(root.join(&path), picture(ImageFormat::Png, 2)).unwrap();
        assert!(legacy(root, &path).is_err());
        for bad in [
            path.to_uppercase(),
            path.replace('/', "/../"),
            path.replace('/', "\\"),
            path.replace(".png", ".svg"),
            "sample.png".into(),
        ] {
            assert!(!valid_legacy_path(&bad));
            assert!(legacy(root, &bad).is_err());
        }
    }

    #[test]
    fn reject_invalid_files_and_noncanonical_paths() {
        let bytes = picture(ImageFormat::Png, 2);
        assert!(from_bytes(bytes[..32].to_vec()).is_err());
        assert!(from_bytes(b"<svg/>".to_vec()).is_err());
        assert_eq!(
            from_bytes(vec![0; LIMIT + 1]).unwrap_err().code,
            "FILE_TOO_LARGE"
        );
        for name in [
            "../sample.png",
            "sample.jpeg",
            "sample-X.png",
            "sample.svg",
            "SAMPLE.JPG",
            "photos/sample.png",
            "sample.png/b",
        ] {
            assert!(!valid_path(name));
        }
    }

    #[test]
    fn import_only_independent_local_files() {
        let temp = tempfile::tempdir().unwrap();
        let workspace = temp.path().canonicalize().unwrap();
        let root = workspace.join("library");
        fs::create_dir(&root).unwrap();
        let bytes = picture(ImageFormat::WebP, 2);
        let src = workspace.join("sample.webp");
        fs::write(&src, &bytes).unwrap();
        let absolute = from_local(&root, &src).unwrap();
        fs::write(root.join("示例.webp"), &bytes).unwrap();
        let relative = from_local(&root, Path::new("示例.webp")).unwrap();
        assert_eq!(absolute.into_parts(), relative.into_parts());
        for path in ["../sample.webp", "https://example.com/sample.webp", "."] {
            assert!(from_local(&root, Path::new(path)).is_err());
        }
        let link = root.join("linked.webp");
        fs::hard_link(&src, &link).unwrap();
        assert!(from_local(&root, &link).is_err());
        assert_eq!(fs::read(src).unwrap(), bytes);
    }

    #[cfg(unix)]
    #[test]
    fn reject_symlinks_in_sources_and_storage() {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let outside = tempfile::tempdir().unwrap();
        let img = from_bytes(picture(ImageFormat::Png, 2)).unwrap();
        let source = outside.path().join("sample.png");
        fs::write(&source, &img.bytes).unwrap();
        symlink(&source, root.join("sample.png")).unwrap();
        symlink(outside.path(), root.join("filament-images")).unwrap();
        assert!(from_local(root, Path::new("sample.png")).is_err());
        assert!(from_local(root, &root.join("filament-images/sample.png")).is_err());
        assert!(legacy(root, &format!("{LEGACY_PREFIX}{}", img.hashed_name())).is_err());
        let dir = lock_library(root).unwrap();
        assert!(img.store(&dir).is_err());
        assert!(read(&dir, "sample.png").is_err());
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 1);
    }
}
