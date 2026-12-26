//! Decode only visible tiles, off the UI thread. Eviction also frees GPU atlas entries.
use crate::Gallery;
use forge3d_core::{FileEntry, Model};
use gpui_kit::{App, AppContext, Context, RenderImage};
use image::{Frame, ImageReader, RgbaImage};
use std::{
    collections::{HashSet, VecDeque},
    io::Cursor,
    path::Path,
    sync::Arc,
};

pub fn render_image(mut buf: RgbaImage) -> Arc<RenderImage> {
    for pixel in buf.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Arc::new(RenderImage::new([Frame::new(buf)]))
}

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub struct Source {
    pub kind: &'static str,
    pub number: usize,
    pub side: u32,
}

impl Source {
    pub fn tile(file: &FileEntry) -> Self {
        Self {
            kind: if file.group == "image" {
                "asset"
            } else {
                "cover"
            },
            number: 0,
            side: 360,
        }
    }
}

fn decode(root: &Path, model: &Model, f: &FileEntry, src: Source) -> Option<Arc<RenderImage>> {
    let max_side = src.side;
    let (bytes, _) = forge3d_core::image::image(root, model, f, src.kind, src.number).ok()?;
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(96 * 1024 * 1024);
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    let pixels = if image.width().max(image.height()) > max_side {
        image.thumbnail(max_side, max_side).into_rgba8()
    } else {
        image.into_rgba8()
    };
    Some(render_image(pixels))
}

#[derive(Clone, Eq, Hash, PartialEq)]
struct Key {
    dir: String,
    path: String,
    modified: String,
    size: u64,
    src: Source,
}

type Tile = Option<Arc<RenderImage>>;
#[derive(Default)]
pub struct Cache {
    entries: VecDeque<(Key, Tile)>,
    pending: HashSet<Key>,
    generation: usize,
    pub capacity: usize,
}

impl Cache {
    pub fn clear(&mut self, cx: &mut App) {
        self.generation += 1;
        self.pending.clear();
        for (_, image) in self.entries.drain(..) {
            if let Some(image) = image {
                cx.drop_image(image, None);
            }
        }
    }

    pub fn get(
        &mut self,
        root: &Path,
        model: &Model,
        f: &FileEntry,
        src: Source,
        cx: &mut Context<Gallery>,
    ) -> Tile {
        let key = Key {
            dir: model.dir.clone(),
            path: f.path.clone(),
            modified: f.modified.clone(),
            size: f.size,
            src,
        };
        if let Some(ix) = self.entries.iter().position(|entry| entry.0 == key) {
            let hit = self.entries.remove(ix).unwrap();
            let image = hit.1.clone();
            self.entries.push_back(hit);
            return image;
        }
        // A completed decode triggers a new render. During a fast scroll, rows
        // which have left the viewport never join a stale work queue.
        if self.pending.len() >= 4 || !self.pending.insert(key.clone()) {
            return None;
        }
        let (generation, root, model, f) =
            (self.generation, root.to_owned(), model.clone(), f.clone());
        let job = cx.background_spawn(async move { decode(&root, &model, &f, src) });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |view, cx| {
                let cache = &mut view.cache;
                if cache.generation != generation {
                    return;
                }
                cache.pending.remove(&key);
                // Keep a small number of high resolution slides alongside the visible grid.
                if key.src.side > 720
                    && cache
                        .entries
                        .iter()
                        .filter(|(k, _)| k.src.side > 720)
                        .count()
                        >= 3
                    && let Some(ix) = cache.entries.iter().position(|(k, _)| k.src.side > 720)
                    && let Some((_, Some(old))) = cache.entries.remove(ix)
                {
                    cx.drop_image(old, None);
                }
                cache.entries.push_back((key, result));
                while cache.entries.len() > cache.capacity.max(72) {
                    if let Some((_, Some(old))) = cache.entries.pop_front() {
                        cx.drop_image(old, None);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        None
    }
}

#[cfg(feature = "smoke")]
impl Cache {
    #[cfg(feature = "visual")]
    pub fn ready(&self) -> bool {
        self.pending.is_empty()
    }

    pub fn loaded_photo(&self, kind: &str, number: usize) -> bool {
        self.entries.iter().any(|(key, image)| {
            key.src.kind == kind
                && key.src.number == number
                && key.src.side == 1600
                && image.is_some()
        })
    }
    pub fn loaded(&self, dir: &str) -> bool {
        self.entries
            .iter()
            .any(|(key, image)| key.dir == dir && key.src.side == 360 && image.is_some())
    }
}
