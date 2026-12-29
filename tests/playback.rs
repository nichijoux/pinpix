#![cfg(feature = "ffmpeg-test")]
use image::{Rgba, RgbaImage};
use pinpix::record::{Cache, Format};
use std::process::Command;

#[test]
fn ffmpeg_odd_crop_trim_and_pts() {
    let dir = tempfile::tempdir().unwrap();
    let mut cache = Cache::new(dir.path().to_owned(), (161, 97), 10);
    let (red, green, blue, white) = (
        [232, 22, 20, 255],
        [23, 224, 20, 255],
        [30, 30, 229, 255],
        [255; 4],
    );
    let colors = [green, red, red, blue, green];
    for c in colors {
        let frame = RgbaImage::from_fn(161, 97, |_, y| if y < 48 { Rgba(c) } else { Rgba(white) });
        cache.push(&frame).unwrap();
    }
    let mut clip = cache.finish();
    let mut part = clip.trim(1, 4);
    clip.close();
    assert!(part.repeated(1));
    let path = dir.path().join("录制 选段.mp4");
    part.export(&path, Format::Mp4).unwrap();
    part.close();
    let output = Command::new("ffmpeg")
        .args(["-nostdin", "-hide_banner", "-i"])
        .arg(&path)
        .args([
            "-vf",
            "showinfo",
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .output()
        .expect("put ffmpeg on PATH");
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    let re = regex::Regex::new(r"\bn:\s*\d+\s+pts:\s*\d+\s+pts_time:(\S+).*\bs:160x96\b").unwrap();
    let pts: Vec<f64> = re
        .captures_iter(&log)
        .map(|m| m[1].parse().unwrap())
        .collect();
    const STRIDE: usize = 160 * 96 * 3;
    assert_eq!(pts.len(), 4, "{log}");
    assert_eq!(output.stdout.len(), 4 * STRIDE);
    for (i, ts) in pts.iter().enumerate() {
        assert!((ts - i as f64 / 10.).abs() <= 0.001);
        for (y, c) in [(24, colors[i + 1]), (72, white)] {
            let start = i * STRIDE + (y * 160 + 80) * 3;
            for (a, b) in output.stdout[start..start + 3].iter().zip(c) {
                assert!(a.abs_diff(b) <= 12, "{i} {y} channel {a} vs {b}");
            }
        }
    }
}
