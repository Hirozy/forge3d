//! Only request covers for visible rows. Limit simultaneous decodes even on a
//! page of large photos, and invalidate pending results when the stock changes.
use super::*;
use forge3d_core::filaments::sample;
use std::{
    collections::{HashSet, VecDeque},
    path::Path,
};

#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) enum Photo {
    Stored(String, usize),
    Picked(PathBuf),
}

impl Photo {
    pub fn stored(product: &Product, index: usize) -> Self {
        Self::Stored(product.product_id.clone(), index)
    }

    pub fn decode(self, root: &Path, side: u32) -> Option<Arc<RenderImage>> {
        // Both paths use core's checked handles, file limits and format validation.
        let (bytes, _) = match self {
            Self::Stored(id, index) => filaments::image(root, Target::Product(id), index).ok()?,
            Self::Picked(path) => sample::from_local(root, &path).ok()?.into_parts(),
        };
        let pixels = image::load_from_memory(&bytes).ok()?.thumbnail(side, side);
        Some(render_image(pixels.into_rgba8()))
    }
}

#[derive(Default)]
pub(super) struct Thumbnails {
    entries: VecDeque<(Photo, Option<Arc<RenderImage>>)>,
    pending: HashSet<Photo>,
    generation: usize,
}

impl Thumbnails {
    pub fn failed(&self, photo: &Photo) -> bool {
        self.entries
            .iter()
            .any(|(key, image)| key == photo && image.is_none())
    }

    pub fn forget_picked(&mut self, cx: &mut App) {
        self.generation += 1;
        self.pending.clear();
        self.entries.retain_mut(|(key, image)| {
            if matches!(key, Photo::Picked(_)) {
                if let Some(image) = image.take() {
                    cx.drop_image(image, None);
                }
                return false;
            }
            true
        });
    }

    pub fn clear(&mut self, cx: &mut App) {
        self.generation += 1;
        self.pending.clear();
        for (_, image) in self.entries.drain(..) {
            if let Some(image) = image {
                cx.drop_image(image, None);
            }
        }
    }
}

impl InventoryView {
    pub(super) fn thumbnail(
        &self,
        photo: Photo,
        cx: &mut Context<Self>,
    ) -> Option<Arc<RenderImage>> {
        let mut cache = self.thumbnails.borrow_mut();
        if let Some(index) = cache.entries.iter().position(|(key, _)| *key == photo) {
            let entry = cache.entries.remove(index).unwrap();
            let frame = entry.1.clone();
            cache.entries.push_back(entry);
            return frame;
        }
        if cache.pending.len() >= 2 || !cache.pending.insert(photo.clone()) {
            return None;
        }
        let generation = cache.generation;
        let root = self.root.clone();
        let job = cx.background_spawn(async move {
            let image = photo.clone().decode(&root, 140);
            (photo, image)
        });
        cx.spawn(async move |this, cx| {
            let (photo, image) = job.await;
            let _ = this.update(cx, |view, cx| {
                let cache = view.thumbnails.get_mut();
                if cache.generation != generation {
                    return;
                }
                cache.pending.remove(&photo);
                cache.entries.push_back((photo, image));
                if cache.entries.len() > 96
                    && let Some((_, Some(old))) = cache.entries.pop_front()
                {
                    cx.drop_image(old, None);
                }
                cx.notify();
            });
        })
        .detach();
        None
    }
}

#[cfg(test)]
mod tests {
    use super::Photo;
    use image::{Rgb, RgbImage};
    use std::fs;

    #[test]
    fn preview_rejects_missing_invalid_and_linked_samples() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let path = root.join("sample.png");
        let photo = Photo::Picked(path.clone());
        assert!(photo.clone().decode(&root, 32).is_none());
        fs::write(&path, b"invalid").unwrap();
        assert!(photo.clone().decode(&root, 32).is_none());
        RgbImage::from_pixel(3, 4, Rgb([20, 40, 60]))
            .save(&path)
            .unwrap();
        assert!(photo.clone().decode(&root, 32).is_some());
        fs::hard_link(&path, root.join("copy.png")).unwrap();
        assert!(photo.decode(&root, 32).is_none());
    }
}
