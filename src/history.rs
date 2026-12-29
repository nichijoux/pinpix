//! Encoded bytes are immutable. A drag, a live pin and a closed snapshot
//! may outlast the history row and share its allocation.
use crate::storage;
use chrono::{DateTime, Local};
use image::{
    ImageEncoder, RgbaImage,
    codecs::png::{CompressionType, FilterType, PngEncoder},
};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

pub const BUDGET: usize = 28 << 20;
pub const MAX_ENTRIES: usize = 18;
pub type Png = Arc<[u8]>;
pub fn encode(img: &RgbaImage) -> image::ImageResult<Png> {
    let mut out = Vec::new();
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Adaptive)
        .write_image(
            img,
            img.width(),
            img.height(),
            image::ExtendedColorType::Rgba8,
        )?;
    Ok(out.into())
}
pub fn thumbnail(src: &RgbaImage, max_w: u32, max_h: u32) -> RgbaImage {
    let (w, h) = src.dimensions();
    if w == 0 || h == 0 {
        return RgbaImage::new(1, 1);
    }
    let s = (max_w as f64 / w as f64)
        .min(max_h as f64 / h as f64)
        .min(1.);
    RgbaImage::from_fn(
        ((w as f64 * s).round() as u32).max(1),
        ((h as f64 * s).round() as u32).max(1),
        |x, y| {
            *src.get_pixel(
                ((x as f64 / s) as u32).min(w - 1),
                ((y as f64 / s) as u32).min(h - 1),
            )
        },
    )
}

#[derive(Clone)]
pub struct Entry {
    pub id: u64,
    pub title: String,
    pub time: DateTime<Local>,
    pub size: (u32, u32),
    pub png: Png,
    pub thumb: Arc<RgbaImage>,
    digest: [u8; 32],
    file: Arc<Mutex<Option<PathBuf>>>,
}
impl Entry {
    pub fn materialize(&self, temp: &Path) -> io::Result<PathBuf> {
        let mut path = self.file.lock().unwrap();
        if let Some(p) = path.as_ref().filter(|p| p.is_file()) {
            return Ok(p.clone());
        }
        let p = temp.join("PinPix-Drag").join(format!(
            "PinPix_{}_{}.png",
            self.time.format("%Y%m%d_%H%M%S"),
            self.id
        ));
        storage::save(&p, &self.png)?;
        *path = Some(p.clone());
        Ok(p)
    }
    pub fn decode(&self) -> image::ImageResult<RgbaImage> {
        Ok(image::load_from_memory(&self.png)?.into_rgba8())
    }
}
#[derive(Default)]
pub struct History {
    next: u64,
    entries: VecDeque<Entry>,
}

/// Compression and hashing run in the worker. Publication and promotion
/// stay on the UI thread that owns the clipboard and session history.
pub struct PreparedCopy {
    source: Arc<RgbaImage>,
    bytes: Png,
    record: Option<(String, [u8; 32])>,
}
impl PreparedCopy {
    pub fn new(source: Arc<RgbaImage>, title: Option<String>) -> image::ImageResult<Self> {
        let bytes = encode(&source)?;
        let record = title.map(|title| (title, Sha256::digest(&bytes).into()));
        Ok(Self {
            source,
            bytes,
            record,
        })
    }
    pub fn publish(
        self,
        history: &mut History,
        send: impl FnOnce(&RgbaImage, &Png) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        send(&self.source, &self.bytes)?;
        if let Some((title, digest)) = self.record {
            history.insert(&self.source, self.bytes, title, digest);
        }
        Ok(())
    }
}

impl History {
    pub fn entries(&self) -> &VecDeque<Entry> {
        &self.entries
    }
    pub fn remove(&mut self, id: u64) {
        self.entries.retain(|e| e.id != id);
    }
    pub fn clear(&mut self) {
        self.entries.clear()
    }
    pub fn record(&mut self, img: &RgbaImage, png: Png, title: String) -> Entry {
        let digest: [u8; 32] = Sha256::digest(&png).into();
        self.insert(img, png, title, digest)
    }
    fn insert(&mut self, img: &RgbaImage, png: Png, title: String, digest: [u8; 32]) -> Entry {
        let now = Local::now();
        let item = if let Some(i) = self.entries.iter().position(|e| e.digest == digest) {
            let mut old = self.entries.remove(i).unwrap();
            old.time = now;
            if old.title.is_empty() {
                old.title = title
            }
            old
        } else {
            self.next += 1;
            Entry {
                id: self.next,
                title,
                time: now,
                size: img.dimensions(),
                png,
                thumb: Arc::new(thumbnail(img, 240, 140)),
                digest,
                file: Default::default(),
            }
        };
        let mut bytes = item.png.len();
        let count = self
            .entries
            .iter()
            .take(MAX_ENTRIES - 1)
            .take_while(|e| {
                bytes += e.png.len();
                bytes <= BUDGET
            })
            .count();
        self.entries.truncate(count);
        self.entries.push_front(item.clone());
        item
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_identity_budget_and_lazy_file() {
        let temp = tempfile::tempdir().unwrap();
        let image = RgbaImage::new(1920, 1080);
        let mut h = History::default();
        let png = encode(&image).unwrap();
        let a = h.record(&image, png.clone(), "first".into());
        assert_eq!(a.thumb.dimensions(), (240, 135));
        let b = h.record(&image, png.clone(), "second".into());
        assert!(Arc::ptr_eq(&a.thumb, &b.thumb) && Arc::ptr_eq(&b.png, &png));
        assert_eq!(a.id, b.id);
        assert_eq!(b.title, "first");
        for n in 0..25 {
            h.record(&image, Arc::from([n]), String::new());
        }
        assert_eq!(h.entries().len(), 18);
        h.record(&image, vec![1; BUDGET + 1].into(), "large".into());
        assert_eq!(h.entries().len(), 1);
        h.clear();
        assert_eq!(std::fs::read_dir(temp.path()).unwrap().count(), 0);
        let p = a.materialize(temp.path()).unwrap();
        assert_eq!(b.materialize(temp.path()).unwrap(), p);
        assert_eq!(&std::fs::read(&p).unwrap()[..], png.as_ref());
        std::fs::remove_file(&p).unwrap();
        assert!(a.materialize(temp.path()).unwrap().is_file());
    }
}
