use super::*;
use crate::record::Format;
use image::{GenericImage, Rgba};
use std::io::Cursor;

fn sample(w: u32, h: u32, seed: u32) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, y| {
        Rgba([(x + seed) as u8, (y * 3) as u8, (x * y + seed) as u8, 255])
    })
}

fn check_apng(data: &[u8], want: &[&RgbaImage], den: u16) {
    let mut reader = png::Decoder::new(Cursor::new(data)).read_info().unwrap();
    let control = reader.info().animation_control().unwrap();
    assert_eq!(control.num_frames as usize, want.len());
    assert_eq!(control.num_plays, 0);
    let mut bytes = vec![0; reader.output_buffer_size().unwrap()];
    for img in want {
        let info = reader.next_frame(&mut bytes).unwrap();
        assert_eq!((info.width, info.height), img.dimensions());
        assert_eq!(info.color_type, png::ColorType::Rgba);
        let fc = reader.info().frame_control().unwrap();
        assert_eq!((fc.delay_num, fc.delay_den), (1, den));
        assert_eq!(fc.blend_op, png::BlendOp::Source);
        assert_eq!(fc.dispose_op, png::DisposeOp::None);
        assert_eq!(bytes, img.as_raw().as_slice());
    }
    let mut seq = 0;
    let mut pos = 8;
    let mut end = false;
    while pos < data.len() {
        let n = u32::from_be_bytes(data[pos..pos + 4].try_into().unwrap()) as usize;
        let name = &data[pos + 4..pos + 8];
        assert_eq!(
            crc32fast::hash(&data[pos + 4..pos + 8 + n]).to_be_bytes(),
            data[pos + 8 + n..pos + 12 + n]
        );
        if name == b"fcTL" || name == b"fdAT" {
            assert_eq!(
                u32::from_be_bytes(data[pos + 8..pos + 12].try_into().unwrap()),
                seq
            );
            seq += 1;
        }
        end = name == b"IEND";
        pos += n + 12;
    }
    assert!(end);
    assert!(seq >= 2 * want.len() as u32 - 1);
}

fn check_webp(data: &[u8], want: &[&RgbaImage], ms: u32) {
    let le = |b: &[u8]| u32::from_le_bytes(b[..4].try_into().unwrap());
    let n24 = |b: &[u8]| le(b) & 0xffffff;
    assert_eq!(&data[..4], b"RIFF");
    assert_eq!(le(&data[4..]) as usize, data.len() - 8);
    assert_eq!(&data[8..16], b"WEBPVP8X");
    assert_eq!(&data[30..34], b"ANIM");
    assert_eq!(data[20], 0x12);
    let mut canvas = RgbaImage::new(n24(&data[24..]) + 1, n24(&data[27..]) + 1);
    let mut rest = &data[44..];
    for (i, img) in want.iter().enumerate() {
        assert_eq!(&rest[..4], b"ANMF");
        let size = le(&rest[4..]) as usize;
        let chunk = &rest[8..8 + size];
        assert_eq!(n24(&chunk[12..]), ms);
        assert_eq!(chunk[15], 2);
        let (x, y) = (n24(chunk) * 2, n24(&chunk[3..]) * 2);
        let (w, h) = (n24(&chunk[6..]) + 1, n24(&chunk[9..]) + 1);
        assert_eq!(&chunk[16..20], b"VP8L");
        if i > 0 && want[i - 1] == *img {
            assert_eq!((x, y, w, h), (0, 0, 1, 1));
        }
        let mut file = b"RIFF".to_vec();
        file.extend_from_slice(&((size - 12) as u32).to_le_bytes());
        file.extend_from_slice(b"WEBP");
        file.extend_from_slice(&chunk[16..]);
        let decoded = image::load_from_memory(&file).unwrap().to_rgba8();
        assert_eq!(decoded.dimensions(), (w, h));
        canvas.copy_from(&decoded, x, y).unwrap();
        assert_eq!(&canvas, *img);
        rest = &rest[8 + size + size % 2..];
    }
    assert!(rest.is_empty());
}

fn check_gif(data: &[u8], count: usize, delay: u16) -> (u32, Vec<u32>) {
    let mut decoder = gif::DecodeOptions::new()
        .read_info(Cursor::new(data))
        .unwrap();
    let colors = crc32fast::hash(decoder.global_palette().unwrap());
    let mut frames = vec![];
    while let Some(f) = decoder.read_next_frame().unwrap() {
        assert_eq!(f.delay, delay);
        assert!(f.palette.is_none());
        frames.push(crc32fast::hash(&f.buffer));
    }
    assert_eq!(decoder.repeat(), gif::Repeat::Infinite);
    assert_eq!(frames.len(), count);
    (colors, frames)
}
#[test]
fn stream_seek_and_trim_at_duplicate_on_disk_or_in_memory() {
    let a = sample(160, 96, 5);
    let mut b = a.clone();
    b.put_pixel(73, 31, Rgba([250, 90, 0, 255]));
    b.put_pixel(155, 81, Rgba([0, 0, 222, 255]));
    let end = sample(160, 96, 80);
    let want = [&a, &b, &b, &a, &end];
    for budget in [0, CACHE_BYTES] {
        let dir = tempfile::tempdir().unwrap();
        let mut cache = Cache::new(dir.path().to_owned(), (160, 96), 10);
        cache.budget = budget;
        for (i, img) in want.iter().enumerate() {
            let before = cache.disk();
            cache.push(img).unwrap();
            assert_eq!(cache.clip.repeated(i), i == 2);
            if i == 2 {
                assert_eq!(before, cache.disk());
            }
        }
        let mut clip = cache.finish();
        let preview = clip.trim(2, 4);
        let saved = clip.trim(0, 4);
        clip.close();
        std::thread::scope(|s| {
            s.spawn(|| {
                let mut reader = Reader::default();
                let mut frame = RgbaImage::new(0, 0);
                for i in [1, 2, 0, 1, 0] {
                    reader.read(&preview, i, &mut frame).unwrap();
                    assert_eq!(&frame, want[i + 2]);
                }
                check_apng(&preview.encode(Format::Apng).unwrap(), &want[2..], 10);
                check_webp(&preview.encode(Format::WebP).unwrap(), &want[2..], 100);
            });
            for fmt in [Format::Gif, Format::WebP, Format::Apng] {
                let target = dir.path().join(format!("saved.{}", fmt.ext()));
                fs::write(&target, b"replace this").unwrap();
                saved.export(&target, fmt).unwrap();
                let bytes = fs::read(&target).unwrap();
                fs::remove_file(&target).unwrap();
                if fmt == Format::Gif {
                    // Go image/draw.FloydSteinberg using the same tie-sorted
                    // 64 frequent colors and image/color/palette.Plan9.
                    let (pal, frames) = check_gif(&bytes, 5, 10);
                    assert_eq!(pal, 0xd9a0bd35);
                    assert_eq!(
                        frames,
                        [0x91cf2f46, 0x7f52449a, 0x7f52449a, 0x91cf2f46, 0xa5143690]
                    );
                } else if fmt == Format::WebP {
                    check_webp(&bytes, &want, 100);
                    // 1660413 EncodeAnimatedWebP on animationFrames().
                    assert_eq!((bytes.len(), crc32fast::hash(&bytes)), (118956, 0x6374431f));
                } else {
                    check_apng(&bytes, &want, 10);
                }
            }
        });
        drop(saved);
        drop(preview);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}

#[test]
fn alpha_replacement_order_and_vp8l_limits() {
    let a = sample(9, 7, 3);
    let mut b = a.clone();
    b.put_pixel(1, 3, Rgba([0, 255, 0, 128]));
    b.put_pixel(8, 6, Rgba([0; 4]));
    for want in [[&a, &b, &a], [&b, &a, &b]] {
        let clip = Clip::raw(want.iter().map(|p| Arc::new((*p).clone())).collect(), 10);
        check_webp(&clip.encode(Format::WebP).unwrap(), &want, 100);
        check_apng(&clip.encode(Format::Apng).unwrap(), &want, 10);
    }
    for (w, h) in [
        (1, 1),
        (4, 3),
        (120, 80),
        (640, 360),
        (16384, 1),
        (1, 16384),
    ] {
        let mut img = sample(w, h, 11);
        for alpha in [false, true] {
            if alpha {
                img.put_pixel(0, 0, Rgba([255, 0, 255, 128]));
            }
            let clip = Clip::raw(vec![Arc::new(img.clone())], 10);
            let bytes = clip.encode(Format::WebP).unwrap();
            assert_eq!(&bytes[12..16], b"VP8L");
            assert_eq!(image::load_from_memory(&bytes).unwrap().to_rgba8(), img);
        }
    }
    for (w, h) in [(16385, 1), (1, 16385)] {
        let clip = Clip::raw(vec![Arc::new(sample(w, h, 1))], 10);
        assert!(clip.encode(Format::WebP).is_err());
    }
}

#[test]
fn six_animation_clocks_include_duplicate() {
    let data = include_bytes!("../../../testdata/behavior/record-timing.json");
    let rows: Vec<serde_json::Value> = serde_json::from_slice(data).unwrap();
    assert_eq!(rows.len(), 6);
    let img = Arc::new(sample(18, 14, 11));
    for row in rows {
        let clip = Clip::raw(
            vec![img.clone(), img.clone()],
            row["fps"].as_u64().unwrap() as u32,
        );
        check_gif(
            &clip.encode(Format::Gif).unwrap(),
            2,
            row["gif_cs"].as_u64().unwrap() as u16,
        );
        check_apng(
            &clip.encode(Format::Apng).unwrap(),
            &[&img, &img],
            row["apng_denominator"].as_u64().unwrap() as u16,
        );
        check_webp(
            &clip.encode(Format::WebP).unwrap(),
            &[&img, &img],
            row["webp_ms"].as_u64().unwrap() as u32,
        );
    }
}
