use super::{Recognition, clean_line};
use crate::{
    geometry::{Rect, rect},
    pin::Word,
    task::Cancel,
};
use anyhow::{Result, ensure};
use image::{Rgba, RgbaImage};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use windows::{
    Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::Streams::DataWriter,
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
};

#[derive(Debug)]
pub struct NoLanguage;
impl std::fmt::Display for NoLanguage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("未检测到可用的 Windows OCR 语言包，请在系统「设置 → 时间和语言 → 语言」中安装中文或英文语言功能")
    }
}
impl std::error::Error for NoLanguage {}

fn rank(tag: &str) -> u8 {
    let tag = tag.to_ascii_lowercase();
    if tag.starts_with("zh-hans") || tag == "zh-cn" {
        100
    } else if tag.starts_with("zh-hant") || tag == "zh-tw" || tag == "zh-hk" {
        80
    } else if tag.starts_with("zh") {
        70
    } else if tag.starts_with("en") {
        40
    } else {
        1
    }
}
fn preferred() -> Option<OcrEngine> {
    let langs = OcrEngine::AvailableRecognizerLanguages().ok()?;
    let mut best = None;
    let mut high = 0;
    for i in 0..langs.Size().ok()? {
        let Ok(lang) = langs.GetAt(i) else { continue };
        let score = rank(&lang.LanguageTag().unwrap_or_default().to_string_lossy());
        if score > high {
            high = score;
            best = Some(lang)
        }
    }
    OcrEngine::TryCreateFromLanguage(&best?).ok()
}
const PAD: u32 = 24;
pub(super) fn edge(img: &RgbaImage, samples: u32) -> [u8; 3] {
    let (w, h) = img.dimensions();
    let mut sum = [0u32; 3];
    let mut n = 0u32;
    let mut add = |p: Rgba<u8>| {
        for (s, c) in sum.iter_mut().zip(p.0) {
            *s += c as u32
        }
        n += 1;
    };
    for x in (0..w).step_by((w / samples).max(1) as usize) {
        add(img[(x, 0)]);
        add(img[(x, h - 1)])
    }
    for y in (0..h).step_by((h / samples).max(1) as usize) {
        add(img[(0, y)]);
        add(img[(w - 1, y)])
    }
    sum.map(|v| (v / n) as u8)
}

/// Scale around pixel centers, brighten dark backgrounds, and fill the WinRT BGRA buffer.
fn prepare(src: &RgbaImage, max: u32) -> (RgbaImage, f64) {
    let max = if max < 256 { 4096 } else { max };
    let (w, h) = src.dimensions();
    let [r, g, b] = edge(src, 24);
    let dark = 0.2126 * r as f64 + 0.7152 * g as f64 + 0.0722 * (b as f64) < 115.;
    let invert = |v: u8| if dark { 255 - v } else { v };
    let scale = f64::min(
        if w < 160 || h < 64 { 2.5 } else { 2. },
        (max - 2 * PAD) as f64 / w.max(h) as f64,
    );
    let dim = |v: u32| ((v as f64 * scale).round() as u32).max(1);
    let (dw, dh) = (dim(w), dim(h));
    let mut dst = RgbaImage::from_pixel(
        dw + 2 * PAD,
        dh + 2 * PAD,
        Rgba([invert(b), invert(g), invert(r), 255]),
    );
    let inv = scale.recip();
    let coord = |i: u32, bound: u32| {
        let v = (i as f64 + 0.5) * inv - 0.5;
        let a = (v as u32).min(bound - 1);
        (a, (a + 1).min(bound - 1), (v - a as f64).max(0.))
    };
    let xs: Vec<_> = (0..dw).map(|x| coord(x, w)).collect();
    for y in 0..dh {
        let (y0, y1, fy) = coord(y, h);
        for (x, &(x0, x1, fx)) in xs.iter().enumerate() {
            let pixel = &mut dst[(x as u32 + PAD, y + PAD)];
            for c in 0..3 {
                let row = |y| src[(x0, y)][c] as f64 * (1. - fx) + src[(x1, y)][c] as f64 * fx;
                pixel[2 - c] = invert((row(y0) * (1. - fy) + row(y1) * fy + 0.5) as u8);
            }
        }
    }
    (dst, scale)
}

struct RoScope;
impl Drop for RoScope {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}
struct Bitmap(SoftwareBitmap);
impl Drop for Bitmap {
    fn drop(&mut self) {
        let _ = self.0.Close();
    }
}

/// Runs on a background MTA thread. No screenshots are uploaded.
pub fn system(src: &RgbaImage, cancel: &Cancel) -> Result<Recognition> {
    let bounds = Rect::image(src);
    ensure!(!bounds.empty(), "empty image for OCR");
    cancel.check()?;
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let _ro = RoScope;
    let engine = preferred()
        .or_else(|| OcrEngine::TryCreateFromUserProfileLanguages().ok())
        .ok_or(NoLanguage)?;
    let (data, scale) = prepare(src, OcrEngine::MaxImageDimension().unwrap_or(4096));
    cancel.check()?;
    let bitmap = {
        let writer = DataWriter::new()?;
        writer.WriteBytes(&data)?;
        let buf = writer.DetachBuffer()?;
        let _ = writer.Close();
        Bitmap(SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
            &buf,
            BitmapPixelFormat::Bgra8,
            data.width() as i32,
            data.height() as i32,
            BitmapAlphaMode::Ignore,
        )?)
    };
    drop(data);
    let op = engine.RecognizeAsync(&bitmap.0)?;
    let done = Arc::new(AtomicBool::new(false));
    let completed = done.clone();
    let wake = cancel.clone();
    op.SetCompleted(&windows_future::AsyncOperationCompletedHandler::new(
        move |_, _| {
            completed.store(true, Ordering::Release);
            wake.wake();
            Ok(())
        },
    ))?;
    if !cancel.wait_until(Duration::from_secs(15), || done.load(Ordering::Acquire)) {
        let _ = op.Cancel();
        cancel.check()?;
        anyhow::bail!("OCR recognition timed out")
    }
    cancel.check()?;
    let lines = op.GetResults()?.Lines()?;
    let mut out = Recognition::default();
    for i in 0..lines.Size()? {
        let line = lines.GetAt(i)?;
        let cleaned = clean_line(&line.Text()?.to_string_lossy());
        if !cleaned.is_empty() {
            out.lines.push(cleaned);
        }
        let words = line.Words()?;
        for j in 0..words.Size()? {
            let word = words.GetAt(j)?;
            let text = word.Text()?.to_string_lossy().trim().to_owned();
            let b = word.BoundingRect()?;
            let map = |v: f32| (v as f64 - PAD as f64) / scale;
            let r = rect(
                map(b.X).floor() as i32,
                map(b.Y).floor() as i32,
                map(b.X + b.Width).ceil() as i32,
                map(b.Y + b.Height).ceil() as i32,
            )
            .intersect(bounds);
            if !r.empty() && !text.is_empty() {
                out.words.push(Word {
                    text,
                    rect: r,
                    line: i as i32,
                })
            }
        }
    }
    out.text = out.lines.join("\n");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn priority_and_padding() {
        assert_eq!(
            [
                "zh-Hans-CN",
                "zh-CN",
                "zh-hant",
                "zh-HK",
                "zh",
                "en-GB",
                "fr"
            ]
            .map(rank),
            [100, 100, 80, 80, 70, 40, 1]
        );
        assert_eq!(
            clean_line("   截 图 ， 测 试 2026  あ ア   "),
            "截图，测试 2026  あア"
        );
        let img = RgbaImage::from_pixel(10, 32, Rgba([4, 6, 8, 0]));
        let (bgra, scale) = prepare(&img, 0);
        assert_eq!(bgra.dimensions(), (73, 128));
        assert_eq!(scale, 2.5);
        assert!(bgra.pixels().all(|v| v.0 == [247, 249, 251, 255]));
        let img = RgbaImage::from_pixel(1000, 400, Rgba([228, 201, 188, 0]));
        let (bgra, scale) = prepare(&img, 548);
        assert_eq!(scale, 0.5);
        assert_eq!(bgra.dimensions(), (548, 248));
        assert_eq!(bgra[(0, 0)].0, [188, 201, 228, 255]);
        assert!(system(&RgbaImage::new(0, 0), &Cancel::default()).is_err());
        let cancel = Cancel::default();
        cancel.cancel();
        assert!(system(&img, &cancel).is_err());
    }
}

#[test]
fn legacy_sizes_and_ink() {
    for (w, h, max, bg, border, scale, dim) in [
        (100, 40, 0, [10, 20, 30], [245, 235, 225], 2.5, (298, 148)),
        (
            160,
            64,
            4096,
            [224, 211, 203],
            [224, 211, 203],
            2.,
            (368, 176),
        ),
        (
            416,
            120,
            256,
            [255, 255, 255],
            [255, 255, 255],
            0.5,
            (256, 108),
        ),
    ] {
        let rgb = |[r, g, b]: [u8; 3]| Rgba([r, g, b, 255]);
        let mut src = RgbaImage::from_pixel(w, h, rgb(bg));
        for y in 8..h - 8 {
            for x in 8..w - 8 {
                src[(x, y)] = rgb([32, 80, 240])
            }
        }
        let (dst, s) = prepare(&src, max);
        assert_eq!(dst.dimensions(), dim);
        assert_eq!(scale, s);
        let [r, g, b] = border;
        for p in [(0, 0), (24, 24)] {
            assert_eq!(dst[p], rgb([b, g, r]))
        }
        assert_eq!(
            dst[(dim.0 / 2, dim.1 / 2)],
            rgb(if bg == border {
                [240, 80, 32]
            } else {
                [15, 175, 223]
            })
        );
    }
    for (s, want) in [
        ("  中 文 ， 日 本 語 。 \n", "中文，日本語。"),
        ("A B 1 中 文 test", "A B 1 中文 test"),
        ("字  字\t符", "字  字\t符"),
        ("カ タ カ ナ", "カタカナ"),
        ("\t ", ""),
    ] {
        assert_eq!(clean_line(s), want);
    }
}
