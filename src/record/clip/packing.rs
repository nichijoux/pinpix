//! Per-frame lossless storage. LZ4 handles ordinary screen content and
//! flat areas. Repeated textures can span more than its 64 KiB window, so
//! store whole scanline references and exact horizontal periods in that
//! case. A raw block is never larger than the source, even on noise.
use super::*;

const LZ4: u8 = 0;
const ROWS: u8 = 1;
const COPY: u16 = 1 << 15;
const RGB: u16 = 1 << 14;

pub(super) fn pack<'a>(
    img: &'a RgbaImage,
    work: &'a mut Vec<u8>,
    table: &mut CompressTable,
) -> Result<&'a [u8]> {
    let (w, h) = img.dimensions();
    let stride = w as usize * 4;
    let len = img.len();
    if len >= 128 * 1024 && (16..RGB as u32).contains(&w) && h < COPY as u32 {
        // Only a verified, fully repeating row can select the texture path.
        let mid = (h as usize / 2) * stride;
        if let Some(pitch) = period(&img.as_raw()[mid..mid + stride])
            && rows(img, stride, pitch, work)
        {
            return Ok(work.as_slice());
        }
        // Avoid writing and then storing an expanded copy of a noisy frame.
        const SAMPLE: usize = 8 << 10;
        if work.len() < get_maximum_output_size(SAMPLE) {
            work.resize(get_maximum_output_size(SAMPLE), 0);
        }
        let mut noisy = true;
        for i in [1, 3, 5, 7] {
            let offset = (len - SAMPLE) * i / 8;
            if compress_into_with_table(&img.as_raw()[offset..offset + SAMPLE], work, table)?
                < SAMPLE * 98 / 100
            {
                noisy = false;
                break;
            }
        }
        if noisy {
            return Ok(img.as_raw());
        }
    }
    work.resize(1 + get_maximum_output_size(len), 0);
    work[0] = LZ4;
    let size = 1 + compress_into_with_table(img, &mut work[1..], table)?;
    if size >= len {
        Ok(img.as_raw())
    } else {
        Ok(&work[..size])
    }
}

fn period(row: &[u8]) -> Option<usize> {
    let first = &row[..4];
    // Solid backgrounds compress directly. Bound the work for a mostly
    // flat row with e.g. a cursor near its right edge.
    if row[4..] == row[..row.len() - 4] {
        return None;
    }
    (4..=row.len() / 2)
        .step_by(4)
        .filter(|&i| &row[i..i + 4] == first)
        .take(8)
        .find(|&i| row[i..] == row[..row.len() - i])
}

fn rows(img: &RgbaImage, stride: usize, pitch: usize, work: &mut Vec<u8>) -> bool {
    let data = img.as_raw();
    let mut lookup = [u16::MAX; 4096];
    work.clear();
    work.reserve(1 + img.height() as usize * (pitch + 2));
    work.push(ROWS);
    for (y, row) in data.chunks_exact(stride).enumerate() {
        // A collision only costs compression. Both alias checks compare all
        // bytes, including alpha, and never reference a different frame.
        let sample = u32::from_le_bytes(row[..4].try_into().unwrap())
            ^ u32::from_le_bytes(row[stride - 4..].try_into().unwrap()).rotate_left(15);
        let key = (sample.wrapping_mul(2654435769) >> 20) as usize;
        let last = std::mem::replace(&mut lookup[key], y as u16);
        if last != u16::MAX {
            let base = last as usize * stride;
            if row == &data[base..base + stride] {
                work.extend_from_slice(&(last | COPY).to_le_bytes());
                continue;
            }
        }
        let tile = if row[pitch..] == row[..stride - pitch] {
            &row[..pitch]
        } else {
            row
        };
        let cols = (tile.len() / 4) as u16;
        if tile.len() < stride && crate::canvas::opaque(tile) {
            work.extend_from_slice(&(cols | RGB).to_le_bytes());
            let start = work.len();
            work.resize(start + cols as usize * 3, 0);
            for (dst, &[r, g, b, _]) in work[start..]
                .as_chunks_mut::<3>()
                .0
                .iter_mut()
                .zip(tile.as_chunks::<4>().0)
            {
                *dst = [r, g, b];
            }
        } else {
            work.extend_from_slice(&cols.to_le_bytes());
            work.extend_from_slice(tile);
        }
        if work.len() > data.len() / 4 {
            return false;
        }
    }
    work.len() < data.len() / 4
}

pub(super) fn unpack(data: &[u8], dest: &mut RgbaImage) -> Result<()> {
    if data.len() == dest.len() {
        dest.copy_from_slice(data);
        return Ok(());
    }
    let (mode, mut rest) = data.split_first().context("record: missing block")?;
    if *mode == LZ4 {
        ensure!(
            decompress_into(rest, dest).context("record: damaged frame")? == dest.len(),
            "record: invalid frame size"
        );
        return Ok(());
    }
    ensure!(*mode == ROWS, "record: unknown block");
    let stride = dest.width() as usize * 4;
    for y in 0..dest.height() as usize {
        ensure!(rest.len() >= 2, "record: incomplete row");
        let cmd = u16::from_le_bytes([rest[0], rest[1]]);
        rest = &rest[2..];
        let offset = y * stride;
        if cmd & COPY != 0 {
            let source = (cmd & !COPY) as usize;
            ensure!(source < y, "record: forward row reference");
            dest.as_mut()
                .copy_within(source * stride..(source + 1) * stride, offset);
            continue;
        }
        let width = (cmd & !RGB) as usize;
        let rgb = cmd & RGB != 0;
        let n = width * if rgb { 3 } else { 4 };
        ensure!(
            width > 0 && width * 4 <= stride && rest.len() >= n,
            "record: invalid row size"
        );
        let row = &mut dest.as_mut()[offset..offset + stride];
        let mut filled = width * 4;
        if rgb {
            for (src, dst) in rest[..n]
                .as_chunks::<3>()
                .0
                .iter()
                .zip(row.as_chunks_mut::<4>().0)
            {
                dst.copy_from_slice(&[src[0], src[1], src[2], 255]);
            }
        } else {
            row[..filled].copy_from_slice(&rest[..n]);
        }
        rest = &rest[n..];
        while filled < stride {
            let next = filled.min(stride - filled);
            row.copy_within(..next, filled);
            filled += next;
        }
    }
    ensure!(rest.is_empty(), "record: excess frame bytes");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;
    #[test]
    fn lossless_periods_aliases_transparency_and_literal_fallback() {
        let mut table = CompressTable::large();
        let mut scratch = vec![];
        let mut seed = 0x12345u32;
        let mut seen = [false; 3];
        for (w, h, pitch, vertical, alpha) in [
            (1, 1, 1, 1, false),
            (16, 5, 2, 1, true),
            (513, 333, 7, 23, true),
            (751, 410, 103, 33, false),
            (896, 363, 64, 123, true),
            (518, 231, 517, 229, true),
            (2048, 131, 1, 1, false),
            (480, 360, 12, 41, false),
            (1024, 200, 1024, 200, false),
        ] {
            let mut frame = RgbaImage::from_fn(w, h, |x, y| {
                if pitch == w {
                    seed ^= seed << 13;
                    seed ^= seed >> 17;
                    seed ^= seed << 5;
                    let [a, b, c, _] = seed.to_le_bytes();
                    return Rgba([a, b, c, 255]);
                }
                let (x, y) = (x % pitch, y % vertical);
                Rgba([
                    x as u8,
                    y as u8,
                    (x * y) as u8,
                    if alpha { (x + y) as u8 } else { 255 },
                ])
            });
            let mut decoded = RgbaImage::new(w, h);
            for i in 0..3 {
                if i > 0 {
                    frame.put_pixel(w - 1, i, Rgba([0, 1, i as u8, 17]));
                }
                let data = pack(&frame, &mut scratch, &mut table).unwrap();
                seen[if data.len() == frame.len() {
                    2
                } else {
                    data[0] as usize
                }] = true;
                assert!(data.len() <= frame.len());
                unpack(data, &mut decoded).unwrap();
                assert_eq!(frame, decoded);
                if h <= 2 {
                    break;
                }
            }
        }
        assert_eq!(seen, [true; 3]);
    }
    #[test]
    fn reject_bad_tile_streams() {
        for data in [
            vec![],
            vec![2],
            vec![ROWS],
            vec![ROWS, 0],
            vec![ROWS, 0, 0],
            vec![ROWS, 0, 128],
            vec![ROWS, 255, 127],
            vec![ROWS, 3, 64, 1, 2, 3],
            vec![LZ4, 0],
        ] {
            assert!(unpack(&data, &mut RgbaImage::new(33, 2)).is_err());
        }
    }
    #[test]
    fn varied_desktop_cache_stays_in_memory_and_seeks_in_reverse() {
        let temp = tempfile::tempdir().unwrap();
        let mut cache = Cache::new(temp.path().into(), (1920, 1080), 15);
        let mut f = RgbaImage::from_fn(1920, 1080, |x, y| {
            Rgba([x as u8, (y * 3) as u8, (x * y) as u8, 255])
        });
        for i in 0..30 {
            f.as_mut()[0] = i;
            cache.push(&f).unwrap();
        }
        assert!(cache.memory() <= CACHE_BYTES);
        assert_eq!(cache.disk(), 0);
        let clip = cache.finish();
        assert_eq!(clip.len(), 30);
        let mut read = Reader::default();
        let mut dest = RgbaImage::new(0, 0);
        for i in (0..30).rev() {
            assert!(!clip.repeated(i));
            f.as_mut()[0] = i as u8;
            read.read(&clip, i, &mut dest).unwrap();
            assert!(dest == f, "changed pixels in frame {i}");
        }
    }
}
