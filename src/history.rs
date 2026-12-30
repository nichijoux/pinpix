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
    sequence: u64,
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
    sequence: u64,
    cleared: u64,
    entries: VecDeque<Entry>,
}

/// Reserve the capture order before starting a background encoder. IDs are
/// assigned separately because promoting an existing PNG preserves its ID.
pub struct CaptureStamp {
    sequence: u64,
    time: DateTime<Local>,
}

pub struct PreparedPin {
    png: Png,
    digest: [u8; 32],
}
impl PreparedPin {
    pub fn new(image: &RgbaImage) -> image::ImageResult<Self> {
        let png = encode(image)?;
        let digest = Sha256::digest(&png).into();
        Ok(Self { png, digest })
    }
    pub fn publish(
        self,
        history: &mut History,
        stamp: CaptureStamp,
        image: &RgbaImage,
        title: String,
    ) -> Png {
        if stamp.sequence <= history.cleared {
            return self.png;
        }
        history
            .insert_at(stamp, image, self.png, title, self.digest)
            .png
    }
}

/// Compression and hashing run in the worker. Publication and promotion
/// stay on the UI thread that owns the clipboard and session history.
pub struct PreparedCopy {
    source: Arc<RgbaImage>,
    bytes: Png,
    record: Option<(String, [u8; 32])>,
}
impl PreparedCopy {
    pub fn data(&self) -> (&RgbaImage, &Png) {
        (&self.source, &self.bytes)
    }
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
        self.record_delivery(history, None);
        Ok(())
    }
    /// Only call after successful clipboard publication. A reserved stamp
    /// keeps asynchronous captures in order and respects a subsequent clear.
    pub fn record_delivery(self, history: &mut History, stamp: Option<CaptureStamp>) {
        if let Some((title, digest)) = self.record {
            let stamp = stamp.unwrap_or_else(|| history.reserve());
            if stamp.sequence > history.cleared {
                history.insert_at(stamp, &self.source, self.bytes, title, digest);
            }
        }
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
        self.cleared = self.sequence;
        self.entries.clear()
    }
    pub fn reserve(&mut self) -> CaptureStamp {
        self.sequence += 1;
        CaptureStamp {
            sequence: self.sequence,
            time: Local::now(),
        }
    }
    pub fn record(&mut self, img: &RgbaImage, png: Png, title: String) -> Entry {
        let digest: [u8; 32] = Sha256::digest(&png).into();
        self.insert(img, png, title, digest)
    }
    fn insert(&mut self, img: &RgbaImage, png: Png, title: String, digest: [u8; 32]) -> Entry {
        let stamp = self.reserve();
        self.insert_at(stamp, img, png, title, digest)
    }
    fn insert_at(
        &mut self,
        stamp: CaptureStamp,
        img: &RgbaImage,
        png: Png,
        title: String,
        digest: [u8; 32],
    ) -> Entry {
        let CaptureStamp {
            sequence,
            time: now,
        } = stamp;
        let item = if let Some(i) = self.entries.iter().position(|e| e.digest == digest) {
            if self.entries[i].sequence > sequence {
                return self.entries[i].clone();
            }
            let mut old = self.entries.remove(i).unwrap();
            old.sequence = sequence;
            old.time = now;
            if old.title.is_empty() {
                old.title = title
            }
            old
        } else {
            self.next += 1;
            Entry {
                id: self.next,
                sequence,
                title,
                time: now,
                size: img.dimensions(),
                png,
                thumb: Arc::new(thumbnail(img, 240, 140)),
                digest,
                file: Default::default(),
            }
        };
        let pos = self.entries.partition_point(|e| e.sequence > sequence);
        self.entries.insert(pos, item.clone());
        // Always retain the newest entry, even when it alone exceeds the budget.
        let mut bytes = self.entries[0].png.len();
        let count = self
            .entries
            .iter()
            .skip(1)
            .take(MAX_ENTRIES - 1)
            .take_while(|e| {
                bytes += e.png.len();
                bytes <= BUDGET
            })
            .count();
        self.entries.truncate(count + 1);
        item
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_pin_completions_respect_capture_order_dedup_and_clear() {
        let mut h = History::default();
        let older = RgbaImage::new(8, 4);
        let newer = RgbaImage::new(9, 4);
        let first = h.reserve();
        let duplicate = h.reserve();
        let last = h.record(&newer, encode(&newer).unwrap(), "last".into());
        PreparedPin::new(&older)
            .unwrap()
            .publish(&mut h, first, &older, "first".into());
        let share =
            PreparedPin::new(&newer)
                .unwrap()
                .publish(&mut h, duplicate, &newer, "second".into());
        assert!(Arc::ptr_eq(&share, &last.png));
        assert_eq!(h.entries()[0].title, "last");
        assert_eq!(h.entries()[1].title, "first");
        let pending = h.reserve();
        h.clear();
        let png = PreparedPin::new(&older)
            .unwrap()
            .publish(&mut h, pending, &older, String::new());
        assert!(!png.is_empty() && h.entries().is_empty());
    }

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
