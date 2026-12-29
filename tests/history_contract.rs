use chrono::{Local, TimeZone};
use image::{Rgba, RgbaImage};
use pinpix::{
    history::{self, BUDGET, History, PreparedCopy},
    pin::{Payload, Restore, Transform},
};
use std::{
    fs,
    sync::{Arc, Mutex},
};

#[test]
fn concurrent_copies_deduplicate_after_success_and_never_on_error() {
    let img = Arc::new(RgbaImage::from_pixel(90, 20, Rgba([10, 30, 50, 255])));
    let mut items = History::default();
    let failed = PreparedCopy::new(img.clone(), Some("failed".into())).unwrap();
    assert!(
        failed
            .publish(&mut items, |_, _| anyhow::bail!("clipboard busy"))
            .is_err()
    );
    assert!(items.entries().is_empty());
    let copies: Vec<_> = (0..8)
        .map(|_| {
            let img = img.clone();
            std::thread::spawn(move || PreparedCopy::new(img, Some("capture".into())).unwrap())
        })
        .collect();
    let mut shared = None;
    for task in copies {
        task.join()
            .unwrap()
            .publish(&mut items, |image, png| {
                assert!(std::ptr::eq(image, img.as_ref()));
                if shared.is_none() {
                    shared = Some(Arc::downgrade(png));
                }
                Ok(())
            })
            .unwrap();
        let first = &items.entries()[0];
        assert_eq!(first.id, 1);
        assert_eq!(first.title, "capture");
        assert_eq!(items.entries().len(), 1);
        assert!(Arc::ptr_eq(
            &first.png,
            &shared.as_ref().unwrap().upgrade().unwrap()
        ));
    }
    let when = items.entries()[0].time;
    PreparedCopy::new(img, None)
        .unwrap()
        .publish(&mut items, |_, _| Ok(()))
        .unwrap();
    assert_eq!(items.entries()[0].time, when, "copy-only must not promote");
    items.remove(1);
    assert!(shared.unwrap().upgrade().is_none());
}

#[test]
fn promotion_drag_laziness_and_failure_preserve_the_encoded_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let mut history = History::default();
    let img = RgbaImage::new(300, 20);
    let png = history::encode(&img).unwrap();
    let first = history.record(&img, png.clone(), String::new());
    let other = RgbaImage::new(3, 5);
    let second = history.record(&other, history::encode(&other).unwrap(), "other".into());
    let mut promoted = history.record(&img, png.clone(), "title".into());
    assert!(Arc::ptr_eq(&first.thumb, &promoted.thumb));
    assert_eq!(history.entries()[0].id, 1);
    assert_eq!(history.entries()[1].id, second.id);
    assert_eq!(promoted.title, "title");
    assert!(promoted.time >= first.time);
    promoted.time = Local.with_ymd_and_hms(2025, 4, 3, 2, 1, 0).unwrap();
    let folder = dir.path().join("PinPix-Drag");
    assert_eq!(promoted.png, png);
    assert!(!folder.exists());
    let want = folder.join("PinPix_20250403_020100_1.png");
    assert_eq!(promoted.materialize(dir.path()).unwrap(), want);
    let next = history.record(&img, png.clone(), "ignored".into());
    assert_eq!(next.title, "title");
    assert_eq!(next.materialize(dir.path()).unwrap(), want);
    assert_eq!(fs::read(&want).unwrap(), png.as_ref());
    fs::remove_file(want).unwrap();
    fs::remove_dir(&folder).unwrap();
    fs::write(&folder, b"blocked").unwrap();
    history.clear();
    assert!(next.materialize(dir.path()).is_err());
    assert_eq!(next.png, png);
    assert_eq!(next.decode().unwrap(), img);
    assert_eq!(fs::read(folder).unwrap(), b"blocked");
}

#[test]
fn byte_and_count_limits_and_thin_thumbnail_geometry() {
    let mut h = History::default();
    let img = RgbaImage::new(1, 1);
    for n in 1..=19 {
        h.record(&img, Arc::from([n]), String::new());
    }
    assert_eq!(h.entries().len(), 18);
    assert_eq!(h.entries().back().unwrap().id, 2);
    // Arc<[u8]> uses the exact visible slice length as the allocation size.
    h.record(&img, vec![9; BUDGET - 1].into(), String::new());
    assert_eq!(h.entries().len(), 2);
    assert_eq!(h.entries()[1].id, 19);
    h.record(&img, vec![8; BUDGET + 1].into(), String::new());
    assert_eq!(h.entries().len(), 1);
    assert_eq!(h.entries()[0].id, 21);
    for ((w, h), expected) in [
        ((480, 160), (240, 80)),
        ((600, 600), (140, 140)),
        ((18, 11), (18, 11)),
        ((1, 600), (1, 140)),
    ] {
        assert_eq!(
            history::thumbnail(&RgbaImage::new(w, h), 240, 140).dimensions(),
            expected
        )
    }
}

struct Warnings(Mutex<Vec<String>>);
impl log::Log for Warnings {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() == log::Level::Warn
    }
    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            self.0.lock().unwrap().push(r.args().to_string())
        }
    }
    fn flush(&self) {}
}
#[test]
fn blocked_spill_keeps_the_only_copy_decodable_and_emits_a_warning() {
    static WARN: Warnings = Warnings(Mutex::new(Vec::new()));
    log::set_logger(&WARN).unwrap();
    log::set_max_level(log::LevelFilter::Warn);
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("temp");
    fs::write(&dir, b"regular file").unwrap();
    let mut r = Restore::default();
    let img = Arc::new(RgbaImage::from_pixel(4, 3, Rgba([192, 191, 190, 255])));
    let mut raw = history::encode(&img).unwrap().to_vec();
    raw.resize(BUDGET + 1, 0);
    r.push(
        Payload::Image {
            base: img.clone(),
            original: Some(raw.into()),
        },
        Transform::default(),
        &dir,
    )
    .unwrap();
    assert!(
        WARN.0
            .lock()
            .unwrap()
            .iter()
            .any(|line| line.contains("pin snapshot retained in RAM"))
    );
    assert_eq!(r.pop().unwrap().unwrap().0.image().unwrap(), &img);
    assert!(r.is_empty());
    assert_eq!(fs::read(dir).unwrap(), b"regular file");
}
