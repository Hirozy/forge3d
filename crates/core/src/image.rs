//! Read 3MF previews directly from the archive. No ZIP names are taken from
//! the client and no mesh, G-code or image is ever extracted to disk.
use crate::{AppError, FileEntry, Model, Result, metadata, scan};
use quick_xml::{Reader, events::Event};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use zip::ZipArchive;

const MAX_IMAGE: u64 = 16 << 20;
const MAX_XML: u64 = 1 << 20;

#[derive(Default)]
struct Previews {
    model: Option<usize>,
    covers: Vec<usize>,
    pictures: Vec<usize>,
    plates: BTreeMap<usize, usize>,
}

impl Previews {
    fn collect(zip: &mut ZipArchive<File>) -> Self {
        let mut out = Self::default();
        let mut small = Vec::new();
        for i in 0..zip.len() {
            let Some(name) = zip.name_for_index(i) else {
                continue;
            };
            let lower = name.to_ascii_lowercase();
            if lower.ends_with(".model") {
                if lower == "3d/3dmodel.model" || out.model.is_none() {
                    out.model = Some(i)
                }
                continue;
            }
            if scan::file_group(&lower) != "image" {
                continue;
            }
            let Ok(entry) = zip.by_index_raw(i) else {
                continue;
            };
            if !(1..=MAX_IMAGE).contains(&entry.size()) || entry.enclosed_name().is_none() {
                continue;
            }
            match lower.as_str() {
                "auxiliaries/.thumbnails/thumbnail_middle.png" => out.covers.push(i),
                "auxiliaries/.thumbnails/thumbnail_3mf.png"
                | "auxiliaries/.thumbnails/thumbnail_small.png"
                | "metadata/thumbnail.png" => small.push(i),
                s if s.starts_with("auxiliaries/model pictures/") => out.pictures.push(i),
                s => {
                    if let Some(n) = s
                        .strip_prefix("metadata/plate_")
                        .and_then(|s| s.strip_suffix(".png"))
                        && n.len() <= 6
                        && !n.starts_with('0')
                        && n.bytes().all(|c| c.is_ascii_digit())
                        && let Ok(plate) = n.parse::<usize>()
                    {
                        out.plates.insert(plate, i);
                    }
                }
            }
        }
        // Re-saving a working copy can reorder entries. Profile Pictures often
        // repeats the author gallery and should not be counted a second time.
        out.pictures.sort_by_key(|i| zip.name_for_index(*i));
        out.covers.extend_from_slice(&out.pictures);
        out.covers.extend(small);
        out
    }

    fn candidates(&self, kind: &str, number: usize) -> Vec<usize> {
        match kind {
            "picture" => number
                .checked_sub(1)
                .and_then(|i| self.pictures.get(i))
                .copied()
                .into_iter()
                .collect(),
            "cover" => self
                .covers
                .iter()
                .take(3)
                .chain(self.plates.values().take(1))
                .copied()
                .collect(),
            "plate" if number == 0 => self.plates.values().take(1).copied().collect(),
            "plate" => self.plates.get(&number).copied().into_iter().collect(),
            _ => vec![],
        }
    }
}

pub fn inspect_project(file: File, entry: &mut FileEntry) -> Result<()> {
    let mut zip = ZipArchive::new(file)?;
    let images = Previews::collect(&mut zip);
    let idx = images.model.ok_or_else(|| {
        AppError::new(
            "IO_ERROR",
            "The project has no .model file.",
            "工程中缺少 .model 文件",
        )
    })?;
    let part = zip.by_index(idx)?;
    let (title, author) = xml_header(part.take(MAX_XML));
    entry.title = title;
    entry.author = author;
    entry.has_cover = !images.covers.is_empty();
    entry.pictures = images.pictures.len();
    entry.plates = images.plates.into_keys().collect();
    Ok(())
}

fn xml_header(input: impl Read) -> (String, String) {
    let mut reader = Reader::from_reader(BufReader::new(input));
    let (mut title, mut author) = (String::new(), String::new());
    let (mut buf, mut text) = (Vec::new(), String::new());
    let mut key = None;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(tag) | Event::Empty(tag))
                if matches!(tag.local_name().as_ref(), b"resources" | b"build") =>
            {
                break;
            }
            Ok(Event::Start(tag)) if tag.local_name().as_ref() == b"metadata" => {
                text.clear();
                key = tag
                    .attributes()
                    .flatten()
                    .find(|a| a.key.local_name().as_ref() == b"name")
                    .map(|a| a.value.to_ascii_lowercase())
                    .filter(|key| {
                        matches!(
                            key.as_slice(),
                            b"title" | b"designer" | b"author" | b"creator"
                        )
                    });
            }
            Ok(Event::Text(t)) if key.is_some() => {
                if let Ok(s) = t.decode() {
                    text.push_str(&s)
                }
            }
            Ok(Event::CData(t)) if key.is_some() => {
                if let Ok(s) = t.decode() {
                    text.push_str(&s)
                }
            }
            Ok(Event::GeneralRef(r)) if key.is_some() => {
                if let Ok(name) = r.decode()
                    && let Ok(value) = quick_xml::escape::unescape(&format!("&{name};"))
                {
                    text.push_str(&value)
                }
            }
            Ok(Event::End(tag)) if tag.local_name().as_ref() == b"metadata" => {
                if let Some(key) = key.take()
                    && text.len() <= 4096
                {
                    if key == b"title" {
                        title = text.trim().to_owned()
                    } else if key == b"designer" || author.is_empty() {
                        author = text.trim().to_owned()
                    }
                }
            }
            Err(_) | Ok(Event::Eof) => break,
            _ => (),
        }
        buf.clear();
    }
    (title, author)
}

fn open_model_file(root: &Path, m: &Model, f: &FileEntry) -> Result<File> {
    if !scan::model_folder(&m.dir) || f.group.is_empty() || scan::file_group(&f.path) != f.group {
        return Err(AppError::new(
            "INVALID_PATH",
            "Invalid file path.",
            "无效的文件路径",
        ));
    }
    m.find(&f.path)?;
    let dir = metadata::open_dir(root, &m.dir)?;
    let yaml = metadata::read_metadata(&dir, "model.yaml", 1 << 20)?;
    if yaml.is_none() || metadata::yaml_revision(yaml.as_deref()) != m.revision {
        return Err(AppError::new(
            "METADATA_CONFLICT",
            "The model changed. Refresh before reopening this file.",
            "模型已变化，请刷新后再打开文件。",
        ));
    }
    Ok(metadata::open_below(dir, &f.path)?)
}

pub fn open_asset(root: &Path, m: &Model, f: &FileEntry) -> Result<File> {
    if !matches!(f.group.as_str(), "image" | "video" | "asset") {
        return Err(AppError::new(
            "INVALID_PATH",
            "Choose an attachment.",
            "请选择附件",
        ));
    }
    open_model_file(root, m, f)
}

fn image_data(r: impl Read) -> Result<(Vec<u8>, String)> {
    let mut data = Vec::new();
    r.take(MAX_IMAGE + 1).read_to_end(&mut data)?;
    if data.len() as u64 > MAX_IMAGE {
        return Err(AppError::new(
            "IO_ERROR",
            "The preview exceeds the size limit.",
            "预览图超过大小限制",
        ));
    }
    let mime = match data.as_slice() {
        [0xff, 0xd8, 0xff, ..] => "image/jpeg",
        d if d.starts_with(b"\x89PNG\r\n\x1a\n") => "image/png",
        d if d.starts_with(b"RIFF") && d.get(8..14) == Some(b"WEBPVP") => "image/webp",
        d if d.starts_with(b"GIF87a") || d.starts_with(b"GIF89a") => "image/gif",
        d if d.starts_with(b"BM") => "image/bmp",
        _ => {
            return Err(AppError::new(
                "IO_ERROR",
                "Unsupported image format.",
                "不支持的图片格式",
            ));
        }
    };
    Ok((data, mime.to_owned()))
}

pub fn image(
    root: &Path,
    m: &Model,
    f: &FileEntry,
    kind: &str,
    plate: usize,
) -> Result<(Vec<u8>, String)> {
    if kind == "asset" && f.group == "image" {
        return image_data(open_asset(root, m, f)?);
    }
    if !f.project() || !matches!(kind, "plate" | "picture" | "cover") {
        return Err(AppError::new(
            "INVALID_PATH",
            "Unsupported preview type.",
            "不支持的预览类型",
        ));
    }
    let file = open_model_file(root, m, f)?;
    let mut zip = ZipArchive::new(file).map_err(|_| {
        AppError::new(
            "NOT_FOUND",
            "No preview is available for this project.",
            "工程暂无预览图",
        )
    })?;
    for i in Previews::collect(&mut zip).candidates(kind, plate) {
        if let Ok(item) = zip.by_index(i)
            && let Ok(result) = image_data(item)
        {
            return Ok(result);
        }
    }
    Err(AppError::new(
        "NOT_FOUND",
        format!("No preview is available for {}.", f.path),
        format!("{} 无可用预览图", f.path),
    ))
}
