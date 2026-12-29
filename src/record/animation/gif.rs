use super::*;
use std::cmp::Reverse;
use weezl::{BitOrder, encode::Encoder};

type Rgb = [i32; 3];

fn premul(p: &[u8]) -> [u8; 3] {
    let rgb = [p[0], p[1], p[2]];
    if p[3] == 255 {
        rgb
    } else {
        rgb.map(|n| ((n as u32 * 257 * p[3] as u32 / 255) >> 8) as u8)
    }
}

// Plan 9's color-cube permutation in index order.
fn plan9(i: usize) -> [u8; 3] {
    let (r, v) = (i >> 6, (i >> 4) & 3);
    let gb = (16 + i + r - v) & 15;
    let (g, b) = (gb >> 2, gb & 3);
    let den = r.max(g).max(b);
    if den == 0 {
        [(17 * v) as u8; 3]
    } else {
        [r, g, b].map(|c| (c * 17 * (4 * den + v) / den) as u8)
    }
}
fn palette(frame: &RgbaImage) -> [[u8; 3]; 256] {
    let (w, h) = frame.dimensions();
    let mut counts = vec![0u32; 1 << 15];
    for y in (0..h).step_by((h / 80).max(1) as usize) {
        for x in (0..w).step_by((w / 80).max(1) as usize) {
            let [r, g, b] = premul(&frame.get_pixel(x, y).0).map(|n| n as usize >> 3);
            counts[(r << 10) | (g << 5) | b] += 1;
        }
    }
    let mut top = counts
        .into_iter()
        .enumerate()
        .filter(|(_, n)| *n != 0)
        .collect::<Vec<_>>();
    // Stable RGB tie break for the legacy top-64 histogram.
    top.sort_unstable_by_key(|&(k, n)| (Reverse(n), k));
    let n = top.len().min(64);
    std::array::from_fn(|i| {
        if i < n {
            let k = top[i].0;
            [k >> 10, k >> 5, k].map(|n| ((n & 31) << 3) as u8)
        } else {
            plan9(i - n)
        }
    })
}

#[inline]
fn sq(a: i32, b: i32) -> u32 {
    let d = a.abs_diff(b);
    (d * d) >> 2
}
#[inline]
fn distance(a: Rgb, b: Rgb) -> u32 {
    sq(a[0], b[0]) + sq(a[1], b[1]) + sq(a[2], b[2])
}
struct Dither {
    colors: [Rgb; 256],
    bins: Vec<Vec<u8>>,
    here: Vec<Rgb>,
    next: Vec<Rgb>,
}
impl Dither {
    fn new(pal: [[u8; 3]; 256], width: usize) -> Self {
        Self {
            colors: pal.map(|p| p.map(|v| v as i32 * 257)),
            bins: vec![vec![]; 4096],
            here: vec![[0; 3]; width + 2],
            next: vec![[0; 3]; width + 2],
        }
    }
    // Discard a palette entry only when its *minimum* squared distance to
    // the entire cell exceeds another entry's worst case. Preserve index
    // order for exact ties. Alpha is constant across all candidate colors.
    fn nearest(&mut self, rgb: Rgb) -> u8 {
        let [r, g, b] = rgb.map(|c| c as usize >> 12);
        let candidates = &mut self.bins[(r << 8) | (g << 4) | b];
        if candidates.is_empty() {
            let lo = rgb.map(|v| v & !4095);
            let hi = lo.map(|v| v + 4095);
            let limit = self
                .colors
                .iter()
                .map(|p| {
                    (0..3)
                        .map(|k| sq(lo[k], p[k]).max(sq(hi[k], p[k])))
                        .sum::<u32>()
                })
                .min()
                .unwrap();
            for (i, p) in self.colors.iter().enumerate() {
                let bound = std::array::from_fn(|k| p[k].clamp(lo[k], hi[k]));
                if distance(*p, bound) <= limit {
                    candidates.push(i as u8);
                }
            }
        }
        let mut min = u32::MAX;
        let mut idx = 0;
        for &i in candidates.iter() {
            let d = distance(self.colors[i as usize], rgb);
            if d < min {
                min = d;
                idx = i;
                if d == 0 {
                    break;
                }
            }
        }
        idx
    }

    fn indices(&mut self, frame: &RgbaImage, out: &mut [u8]) {
        let w = frame.width() as usize;
        self.here.fill([0; 3]);
        for (line, pixels) in frame.chunks_exact(4 * w).zip(out.chunks_exact_mut(w)) {
            self.next.fill([0; 3]);
            for (x, (p, idx)) in line.as_chunks::<4>().0.iter().zip(pixels).enumerate() {
                let color = premul(p);
                let rgb = std::array::from_fn(|c| {
                    (color[c] as i32 * 257 + self.here[x + 1][c] / 16).clamp(0, 65535)
                });
                *idx = self.nearest(rgb);
                for (k, &val) in rgb.iter().enumerate() {
                    let error = val - self.colors[*idx as usize][k];
                    self.here[x + 2][k] += 7 * error;
                    self.next[x][k] += 3 * error;
                    self.next[x + 1][k] += 5 * error;
                    self.next[x + 2][k] += error;
                }
            }
            std::mem::swap(&mut self.here, &mut self.next);
        }
    }
}

pub(super) fn write(c: &Clip, out: &mut Stream) -> Result<()> {
    let (width, height) = c.dimensions();
    ensure!(
        width <= 65535 && height <= 65535,
        "record: GIF dimensions exceed 65535"
    );
    let mut reader = Reader::default();
    let mut frame = RgbaImage::new(0, 0);
    reader.read(c, 0, &mut frame)?;
    let pal = palette(&frame);
    let mut header = Vec::with_capacity(781);
    header.extend_from_slice(b"GIF89a");
    header.extend_from_slice(&(width as u16).to_le_bytes());
    header.extend_from_slice(&(height as u16).to_le_bytes());
    header.extend_from_slice(&[0xf7, 0, 0]);
    header.extend_from_slice(pal.as_flattened());
    out.put(&header)?;
    if c.len() > 1 {
        out.put(b"\x21\xff\x0bNETSCAPE2.0\x03\x01\0\0\0")?;
    }
    let fps = if c.fps() == 0 { 12 } else { c.fps() };
    let delay = (100 / fps).max(2) as u8;
    let ctl = [
        0x21, 0xf9, 4, 0, delay, 0, 0, 0, 0x2c, 0, 0, 0, 0, header[6], header[7], header[8],
        header[9], 0, 8,
    ];
    let mut dither = Dither::new(pal, width as usize);
    let mut indices = vec![0u8; width as usize * height as usize];
    let mut compressed = Vec::new();
    let mut encoder = Encoder::new(BitOrder::Lsb, 8);
    for i in 0..c.len() {
        if !c.repeated(i) {
            if i > 0 {
                reader.read(c, i, &mut frame)?;
            }
            dither.indices(&frame, &mut indices);
            compressed.clear();
            encoder.reset();
            encoder
                .into_vec(&mut compressed)
                .encode_all(&indices)
                .status?;
        }
        out.put(&ctl)?;
        for sub in compressed.chunks(255) {
            out.put(&[sub.len() as u8])?;
            out.put(sub)?;
        }
        out.put(&[0])?;
    }
    out.put(&[0x3b])?;
    Ok(())
}
