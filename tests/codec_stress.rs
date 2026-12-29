#![cfg(feature = "resource-test")]
//! Exercise independent exports under 50 cycles of COM startup, temporary
//! files, encoding, duplicate frames and complete teardown.
#[path = "support/pressure.rs"]
mod pressure;
use image::{Rgba, RgbaImage};
use pinpix::record::{Clip, Format};
use std::{
    fs,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

#[test]
fn fifty_sessions_release_files_and_bound_native_resources() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("复测视频.mp4");
    let counters = pressure::Counters::open();
    counters.sample("codec-start", 0);
    let mut warm = None;
    for i in 1..=50 {
        let start = Instant::now();
        let a = Arc::new(RgbaImage::from_pixel(
            160,
            96,
            Rgba([i as u8, 14, 235, 255]),
        ));
        let b = Arc::new(RgbaImage::from_pixel(
            160,
            96,
            Rgba([234, 125, i as u8, 255]),
        ));
        let held = [Arc::downgrade(&a), Arc::downgrade(&b)];
        let clip = Clip::raw(vec![a.clone(), a, b], 10);
        let trimmed = clip.trim(1, 2);
        drop(clip);
        for format in [Format::Gif, Format::Apng, Format::WebP, Format::Mp4] {
            let output = path.with_extension(format.ext());
            trimmed.export(&output, format).unwrap();
            let data = fs::read(&output).unwrap();
            assert!(data.len() > 32);
            match format {
                Format::Mp4 => {
                    for tag in [b"ftyp", b"moov", b"mdat", b"avc1"] {
                        assert!(data.windows(4).any(|m| m == tag));
                    }
                }
                Format::Gif => assert_eq!(&data[..3], b"GIF"),
                Format::Apng => assert!(data.windows(4).any(|m| m == b"acTL")),
                Format::WebP => assert_eq!(&data[8..12], b"WEBP"),
            }
            fs::remove_file(output).unwrap();
        }
        drop(trimmed);
        assert!(held.iter().all(|weak| weak.upgrade().is_none()));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        println!("CODEC,{i},{}", start.elapsed().as_micros());
        if i % 5 == 0 {
            thread::sleep(Duration::from_millis(100));
            let r = counters.sample("codec", i);
            if i == 10 {
                warm = Some(r);
            }
        }
    }
    thread::sleep(Duration::from_millis(4500));
    pressure::bounded(warm.unwrap(), counters.sample("codec-idle", 50));
}
