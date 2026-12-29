#![cfg(feature = "performance-test")]
#[path = "support/timing.rs"]
mod timing;
use image::{Rgba, RgbaImage};
use pinpix::{
    export::{Preview, Request, Source},
    history::{History, PreparedCopy},
    record::{Cache, Reader},
};
use std::{sync::Arc, time::Instant};

#[test]
fn full_hd_copy_preparation_and_preview() {
    let img = Arc::new(RgbaImage::from_fn(1920, 1080, |x, y| {
        Rgba([x as u8, (3 * y) as u8, (x * y) as u8, 255])
    }));
    let mut history = History::default();
    let (worker, rx) = Preview::new(Source::new(img.clone(), &[])).unwrap();
    for round in 1..=5 {
        let mut copy = vec![];
        let mut preview = vec![];
        for i in 0..30 {
            let start = Instant::now();
            let task = PreparedCopy::new(img.clone(), Some("capture".to_owned())).unwrap();
            task.publish(&mut history, |_, _| Ok(())).unwrap();
            copy.push(start.elapsed());
            assert_eq!(history.entries().len(), 1);
            let req = Request {
                quality: 70 + i,
                ..Default::default()
            };
            let start = Instant::now();
            worker.submit(req.clone());
            let reply = rx.recv_blocking().unwrap();
            let output = reply.result.unwrap();
            preview.push(start.elapsed());
            assert_eq!(req, reply.request);
            assert_eq!(output.dimensions, (1920, 1080));
            assert_eq!(output.thumb.dimensions(), (460, 259));
            if i == 0 {
                assert_eq!(history.entries()[0].decode().unwrap(), *img);
                assert_eq!(
                    image::load_from_memory(&output.bytes).unwrap().into_rgba8(),
                    *img
                );
            }
        }
        timing::report("PrepareCopy", round, &mut copy);
        timing::report("PngPreview", round, &mut preview);
    }
    drop(worker);
    assert!(rx.recv_blocking().is_err());
}

#[test]
fn random_scrub_across_the_spill_boundary() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cache = Cache::new(tmp.path().to_owned(), (1920, 1080), 15);
    let mut seed = 1u32;
    let mut img = RgbaImage::from_fn(1920, 1080, |_, _| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let [r, g, b, _] = seed.to_le_bytes();
        Rgba([r, g, b, 255])
    });
    for i in 0..15 {
        img.as_mut()[0] = i;
        cache.push(&img).unwrap();
    }
    assert!(cache.disk() > 0);
    let clip = cache.finish();
    let mut reader = Reader::default();
    let mut dest = RgbaImage::new(0, 0);
    reader.read(&clip, 14, &mut dest).unwrap();
    let addr = dest.as_ptr();
    for round in 1..=5 {
        let mut frames = vec![];
        for i in 0..30 {
            let index = (i * 7 + round * 2) % 15;
            let start = Instant::now();
            reader.read(&clip, index, &mut dest).unwrap();
            frames.push(start.elapsed());
            assert_eq!(dest.as_raw()[0], index as u8);
            assert_eq!(dest.as_ptr(), addr);
            assert_eq!(dest[(1919, 1079)], img[(1919, 1079)]);
        }
        timing::report("SeekMixedCache", round, &mut frames)
    }
    drop(clip);
    assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
}

#[cfg(any(feature = "winrt-test", feature = "ppocr-test"))]
fn ocr_times(name: &str, mut read: impl FnMut(&Arc<RgbaImage>) -> String, mut reset: impl FnMut()) {
    let image = Arc::new(
        image::load_from_memory(include_bytes!("../testdata/behavior/ocr-zh-en.png"))
            .unwrap()
            .into_rgba8(),
    );
    let expected = "截图测试 2026\nPinPix 12345";
    for round in 1..=5 {
        let start = Instant::now();
        assert_eq!(read(&image), expected);
        println!("FIRST,{name},{round},{}", start.elapsed().as_nanos());
        let mut warm = vec![];
        for _ in 0..30 {
            let start = Instant::now();
            let text = read(&image);
            warm.push(start.elapsed());
            assert_eq!(text, expected);
        }
        timing::report(name, round, &mut warm);
        reset();
    }
}

#[cfg(feature = "winrt-test")]
#[test]
fn windows_recognition() {
    use pinpix::{ocr, task::Cancel};
    ocr_times(
        "WinRT",
        |image| ocr::system(image, &Cancel::default()).unwrap().text,
        || {},
    );
}
#[cfg(feature = "ppocr-test")]
#[test]
fn paddle_recognition() {
    use pinpix::{ocr::Service, task::Cancel};
    let service = Service::new(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/ppocr-fixture/ocr"),
    );
    ocr_times(
        "Paddle",
        |image| service.paddle(image, &Cancel::default()).unwrap().text,
        || service.release().unwrap(),
    );
}
