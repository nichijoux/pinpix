//! Compare the system default to explicit worker hints. All modes get
//! identical RGB32 samples, bitrate, timestamps and H.264 output settings.
use super::*;
use crate::resources;
use std::{process::Command, time::Instant};

const N: usize = 180;
const W: u32 = 1920;
const H: u32 = 1080;

fn source(i: usize, img: &mut RgbaImage) -> Result<()> {
    if i == 0 {
        *img = RgbaImage::from_fn(W, H, |x, y| {
            image::Rgba([(x / 16) as u8, (y / 8) as u8, 160, 255])
        });
    }
    for y in 0..48 {
        for x in 0..W {
            let c = if ((x / 32 + i as u32) % 15) < 4 {
                224
            } else {
                20
            };
            img.put_pixel(x, y, image::Rgba([c, c, c, 255]));
        }
    }
    Ok(())
}

fn average_error(file: &Path) -> f64 {
    let decoded = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-threads", "4", "-i"])
        .arg(file)
        .args([
            "-vf",
            "scale=240:135:flags=neighbor",
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .output()
        .unwrap();
    assert!(
        decoded.status.success(),
        "{}",
        String::from_utf8_lossy(&decoded.stderr)
    );
    assert_eq!(decoded.stdout.len(), N * 240 * 135 * 3);
    let mut error = 0u64;
    for (i, frame) in decoded
        .stdout
        .as_chunks::<{ 240 * 135 * 3 }>()
        .0
        .iter()
        .enumerate()
    {
        for (j, pixel) in frame.as_chunks::<3>().0.iter().enumerate() {
            let x = j % 240;
            let y = j / 240;
            let target = if y < 6 {
                let bright = (x / 4 + i) % 15 < 4;
                assert_eq!(pixel[1] > 120, bright, "motion at {x},{y}, frame {i}");
                [if bright { 224 } else { 20 }; 3]
            } else {
                [(x / 2) as u8, y as u8, 160]
            };
            for (&a, b) in pixel.iter().zip(target) {
                error += a.abs_diff(b) as u64;
            }
        }
    }
    error as f64 / decoded.stdout.len() as f64
}

#[test]
fn compare_h264_parallelism_with_motion() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("motion.mp4");
    let choices = [0u32, 1, 2, 4, 6];
    for round in 0..choices.len() {
        let mut errors = vec![];
        for idx in 0..choices.len() {
            let threads = choices[(idx + round) % choices.len()];
            let mut peak = 0;
            let start = Instant::now();
            encode_stream(
                &path,
                N,
                15,
                &Cancel::default(),
                |_| false,
                |_, _| (threads != 0).then_some(threads),
                |i, img| {
                    peak = peak.max(resources::Snapshot::read().private);
                    source(i, img)
                },
            )
            .unwrap();
            let ms = start.elapsed().as_millis();
            let bytes = std::fs::metadata(&path).unwrap().len();
            let error = average_error(&path);
            errors.push(error);
            println!(
                "MF_COMPARE,{},{threads},{ms},{peak},{bytes},{error:.6}",
                round + 1
            );
            std::fs::remove_file(&path).unwrap();
        }
        assert!(errors.iter().all(|&e| e < 5.), "{errors:?}");
        let worst = errors.iter().cloned().fold(0., f64::max);
        let best = errors.iter().cloned().fold(255., f64::min);
        assert!(worst - best < 1., "{errors:?}");
        resources::Snapshot::read().show(round + 1);
    }
}
