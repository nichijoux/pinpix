#![cfg(all(feature = "long-record-test", feature = "ffmpeg-test"))]
//! Run the real capture clock, cache, file-backed export and Windows H.264
//! encoder end to end. The source is strictly synthetic. Each frame carries
//! its index in broad luma cells so an independent decoder can check all
//! 1800 samples without retaining a 15 GB uncompressed video.
#[path = "support/resources.rs"]
mod resources;
use image::{Rgba, RgbaImage};
use pinpix::{
    geometry::Rect,
    record::{Format, Options, Recorder, Source},
};
use resources::Snapshot;
use std::{
    fs,
    process::Command,
    thread,
    time::{Duration, Instant},
};

struct Numbered(usize);
impl Source for Numbered {
    fn read(&mut self, out: &mut RgbaImage) -> anyhow::Result<()> {
        if out.is_empty() {
            *out = RgbaImage::from_fn(1920, 1080, |x, y| {
                Rgba([(x / 16) as u8, (y / 8) as u8, 160, 255])
            });
        }
        let id = self.0 | 2048;
        for bit in 0..12 {
            let level = if id & (1 << bit) == 0 { 0 } else { 255 };
            let color = Rgba([level, level, level, 255]);
            for y in 0..32 {
                for x in bit * 32..(bit + 1) * 32 {
                    out.put_pixel(x, y, color);
                }
            }
        }
        self.0 += 1;
        Ok(())
    }
}

#[test]
fn two_minutes_1080p_every_frame_and_timestamp() {
    let dir = tempfile::tempdir().unwrap();
    let start = Instant::now();
    let rec = Recorder::start(
        Options {
            region: Rect::xywh(-1920, 0, 1920, 1080),
            ..Default::default()
        },
        dir.path().to_owned(),
        |_| Ok(Numbered(0)),
    )
    .unwrap();
    let mut report = 150;
    let mut peak_capture = 0;
    while rec.done.try_recv().is_err() && !rec.done.is_closed() {
        let current = Snapshot::read();
        peak_capture = peak_capture.max(current.private);
        let frames = rec.status().count;
        if frames >= report {
            current.show(frames);
            report += 150;
        }
        assert!(start.elapsed() < Duration::from_secs(240));
        thread::sleep(Duration::from_millis(50));
    }
    let outcome = rec.stop().unwrap();
    let capture_time = start.elapsed();
    assert!(outcome.error.is_none(), "{:?}", outcome.error);
    assert_eq!(rec.status().missed, 0);
    assert!(capture_time >= Duration::from_secs(119));
    drop(rec);
    let clip = outcome.clip;
    assert_eq!(clip.len(), 1800);
    assert_eq!(clip.fps(), 15);
    assert_eq!(clip.duration(), Duration::from_secs(120));
    let segment = clip.trim(0, 1799);
    drop(clip);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    let path = dir.path().join("双分钟 播放.mp4");
    let start = Instant::now();
    let mut peak_export = 0;
    thread::scope(|scope| {
        let export = scope.spawn(|| segment.export(&path, Format::Mp4));
        while !export.is_finished() {
            peak_export = peak_export.max(Snapshot::read().private);
            thread::sleep(Duration::from_millis(25));
        }
        export.join().unwrap().unwrap();
    });
    let export_time = start.elapsed();
    drop(segment);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    println!(
        "SUSTAINED,1800,15,{},{},{peak_capture},{peak_export},{}",
        capture_time.as_millis(),
        export_time.as_millis(),
        fs::metadata(&path).unwrap().len()
    );
    Snapshot::read().show(1801);
    let decode = Command::new("ffmpeg")
        .args(["-nostdin", "-hide_banner", "-threads", "4", "-i"])
        .arg(&path)
        .args([
            "-vf",
            "crop=384:32:0:0,scale=12:1:flags=neighbor,format=gray,showinfo",
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .output()
        .expect("put ffmpeg on PATH");
    let log = String::from_utf8_lossy(&decode.stderr);
    assert!(
        decode.status.success(),
        "{}",
        log.lines().last().unwrap_or_default()
    );
    assert!(log.contains("1920x1080"));
    assert_eq!(decode.stdout.len(), 1800 * 12);
    let info = regex::Regex::new(r"\bn:\s*(\d+)\s+pts:\s*\d+\s+pts_time:(\S+)").unwrap();
    let timestamps: Vec<_> = info
        .captures_iter(&log)
        .map(|m| (m[1].parse::<usize>().unwrap(), m[2].parse::<f64>().unwrap()))
        .collect();
    assert_eq!(timestamps.len(), 1800);
    for (i, row) in decode.stdout.as_chunks::<12>().0.iter().enumerate() {
        let actual = row
            .iter()
            .enumerate()
            .fold(0usize, |n, (bit, v)| n | (usize::from(*v > 127) << bit));
        assert_eq!(actual, 2048 + i, "decoded frame {i} {row:?}");
        assert_eq!(timestamps[i].0, i);
        assert!(
            (timestamps[i].1 - i as f64 / 15.).abs() <= 0.001,
            "frame {i} {:?}",
            timestamps[i]
        );
    }
    fs::remove_file(path).unwrap();
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    Snapshot::read().show(1802);
}
