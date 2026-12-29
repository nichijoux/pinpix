use super::*;
use image::{
    ExtendedColorType, ImageEncoder,
    codecs::png::{CompressionType, FilterType, PngEncoder},
};

fn chunk(out: &mut Stream, name: &[u8; 4], prefix: &[u8], data: &[u8]) -> Result<()> {
    let len = u32::try_from(prefix.len() + data.len())?;
    out.put(&len.to_be_bytes())?;
    let mut hash = crc32fast::Hasher::new();
    for part in [&name[..], prefix, data] {
        hash.update(part);
        out.put(part)?;
    }
    out.put(&hash.finalize().to_be_bytes())?;
    Ok(())
}

pub(super) fn write(c: &Clip, out: &mut Stream) -> Result<()> {
    let fps = u16::try_from(if c.fps() == 0 { 15 } else { c.fps() })?;
    let (width, height) = c.dimensions();
    out.put(b"\x89PNG\r\n\x1a\n")?;
    let mut ihdr = [0; 13];
    ihdr[..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    // Use one straight-alpha color type, even for mixed opaque/translucent runs.
    ihdr[8] = 8;
    ihdr[9] = 6;
    chunk(out, b"IHDR", &[], &ihdr)?;
    chunk(
        out,
        b"acTL",
        &u32::try_from(c.len())?.to_be_bytes(),
        &[0; 4],
    )?;

    let mut frame = RgbaImage::new(0, 0);
    let mut reader = Reader::default();
    let mut png = Vec::new();
    let mut seq = 0u32..;
    let mut fc = [0; 26];
    fc[4..12].copy_from_slice(&ihdr[..8]);
    fc[20..22].copy_from_slice(&1u16.to_be_bytes());
    fc[22..24].copy_from_slice(&fps.to_be_bytes());
    for i in 0..c.len() {
        if !c.repeated(i) {
            reader.read(c, i, &mut frame)?;
            png.clear();
            PngEncoder::new_with_quality(&mut png, CompressionType::Fast, FilterType::Adaptive)
                .write_image(&frame, width, height, ExtendedColorType::Rgba8)?;
        }
        fc[0..4].copy_from_slice(&seq.next().unwrap().to_be_bytes());
        chunk(out, b"fcTL", &[], &fc)?;
        let mut rest = &png[8..];
        while !rest.is_empty() {
            let n = u32::from_be_bytes(rest[..4].try_into()?) as usize;
            if &rest[4..8] == b"IDAT" {
                let data = &rest[8..8 + n];
                if i == 0 {
                    chunk(out, b"IDAT", &[], data)?;
                } else {
                    chunk(out, b"fdAT", &seq.next().unwrap().to_be_bytes(), data)?;
                }
            }
            rest = &rest[12 + n..];
        }
    }
    chunk(out, b"IEND", &[], &[])
}
