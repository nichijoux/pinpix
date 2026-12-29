//! VP8L literal streams use a uniform 8-bit code. This is the legacy speed
//! tradeoff for recordings. ANMF replaces only the bounding box of changes.
use super::*;

#[derive(Clone, Copy)]
struct Crop {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}
impl Crop {
    const DOT: Self = Self {
        x: 0,
        y: 0,
        w: 1,
        h: 1,
    };
    fn full((w, h): (u32, u32)) -> Result<Self> {
        ensure!(
            (1..=16384).contains(&w) && (1..=16384).contains(&h),
            "record: invalid WebP dimensions (maximum 16384 per side)"
        );
        Ok(Self { x: 0, y: 0, w, h })
    }
    fn lines(self, img: &RgbaImage) -> impl Iterator<Item = &[u8]> {
        let stride = 4 * img.width() as usize;
        let start = self.x as usize * 4;
        let end = start + self.w as usize * 4;
        img.chunks_exact(stride)
            .skip(self.y as usize)
            .take(self.h as usize)
            .map(move |line| &line[start..end])
    }
}

fn changes(last: &RgbaImage, now: &RgbaImage) -> Crop {
    let (w, h) = now.dimensions();
    let (mut left, mut right, mut top, mut bottom) = (w as usize, 0, h as usize, 0);
    let rows = |f: &RgbaImage| f.as_raw().len() / h as usize;
    for (y, (a, b)) in last
        .chunks_exact(rows(last))
        .zip(now.chunks_exact(rows(now)))
        .enumerate()
    {
        if a == b {
            continue;
        }
        top = top.min(y);
        bottom = y + 1;
        if let Some(x) = a[..4 * left]
            .as_chunks::<4>()
            .0
            .iter()
            .zip(b.as_chunks::<4>().0)
            .position(|(p, q)| p != q)
        {
            left = x;
        }
        if let Some(x) = a[4 * right..]
            .as_chunks::<4>()
            .0
            .iter()
            .zip(b[4 * right..].as_chunks::<4>().0)
            .rposition(|(p, q)| p != q)
        {
            right += x + 1;
        }
    }
    if bottom == 0 {
        return Crop::DOT;
    }
    left &= !1;
    top &= !1;
    Crop {
        x: left as u32,
        y: top as u32,
        w: (right - left) as u32,
        h: (bottom - top) as u32,
    }
}

struct Bits<'a> {
    buf: &'a mut Vec<u8>,
    pending: u64,
    used: u32,
}
impl Bits<'_> {
    #[inline]
    fn put(&mut self, v: u32, n: u32) {
        self.pending |= (v as u64) << self.used;
        self.used += n;
        while self.used >= 8 {
            self.buf.push(self.pending as u8);
            self.pending >>= 8;
            self.used -= 8;
        }
    }
    // Code lengths 8 and 16 (repeat) have one bit each. Encode one literal
    // length, then 42 runs of six and one run of three to reach 256.
    fn literal_code(&mut self) {
        self.put(8 << 1, 5);
        for length in [0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 1] {
            self.put(length, 3);
        }
        self.put(1, 1);
        self.put(3, 3);
        self.put(42, 8);
        self.put(0, 1);
        for _ in 0..42 {
            self.put(7, 3);
        }
        self.put(1, 3);
    }
}

fn lossless(buf: &mut Vec<u8>, img: &RgbaImage, r: Crop) {
    let alpha = r
        .lines(img)
        .any(|row| row.as_chunks::<4>().0.iter().any(|p| p[3] != 255));
    let channels = if alpha { 4 } else { 3 };
    buf.reserve(r.w as usize * r.h as usize * channels + 128);
    let mut bits = Bits {
        buf,
        pending: 0,
        used: 0,
    };
    bits.put(0x2f, 8);
    bits.put(r.w - 1, 14);
    bits.put(r.h - 1, 14);
    bits.put(alpha as u32, 1);
    bits.put(0, 6);
    for _ in 0..channels {
        bits.literal_code();
    }
    if !alpha {
        bits.put(5, 3);
        bits.put(255, 8);
    }
    bits.put(1, 4);
    for line in r.lines(img) {
        for p in line.as_chunks::<4>().0 {
            // Source images use straight RGBA, VP8L uses G,R,B,A.
            let pixel = u32::from_le_bytes([
                p[1].reverse_bits(),
                p[0].reverse_bits(),
                p[2].reverse_bits(),
                if alpha { p[3].reverse_bits() } else { 0 },
            ]);
            if alpha {
                bits.put(pixel, 32)
            } else {
                bits.put(pixel, 24)
            }
        }
    }
    if bits.used > 0 {
        bits.buf.push(bits.pending as u8)
    }
}

pub(crate) fn still(img: &RgbaImage) -> Result<Vec<u8>> {
    let r = Crop::full(img.dimensions())?;
    let mut buf = vec![0; 20];
    lossless(&mut buf, img, r);
    let n = buf.len() - 20;
    if n % 2 != 0 {
        buf.push(0)
    }
    let len = (buf.len() - 8) as u32;
    buf[..4].copy_from_slice(b"RIFF");
    buf[4..8].copy_from_slice(&len.to_le_bytes());
    buf[8..16].copy_from_slice(b"WEBPVP8L");
    buf[16..20].copy_from_slice(&(n as u32).to_le_bytes());
    Ok(buf)
}

fn le24(field: &mut [u8], n: u32) {
    field[..3].copy_from_slice(&n.to_le_bytes()[..3]);
}
pub(super) fn write(c: &Clip, out: &mut Stream) -> Result<()> {
    let canvas = Crop::full(c.dimensions())?;
    let mut current = RgbaImage::new(0, 0);
    let mut last = RgbaImage::new(0, 0);
    let mut reader = Reader::default();
    if c.len() == 1 {
        if let Some(img) = c.borrowed(0) {
            out.put(&still(img)?)?;
            return Ok(());
        }
        reader.read(c, 0, &mut current)?;
        out.put(&still(&current)?)?;
        return Ok(());
    }
    let mut header = [0; 44];
    header[..4].copy_from_slice(b"RIFF");
    header[8..16].copy_from_slice(b"WEBPVP8X");
    header[16] = 10;
    header[20] = 0x12;
    le24(&mut header[24..], canvas.w - 1);
    le24(&mut header[27..], canvas.h - 1);
    header[30..34].copy_from_slice(b"ANIM");
    header[34] = 6;
    out.put(&header)?;
    let fps = if c.fps() == 0 { 12 } else { c.fps() };
    let mut encoded = Vec::new();
    let mut original = None;
    for i in 0..c.len() {
        let rect = if c.repeated(i) {
            Crop::DOT
        } else if let Some(pixels) = c.borrowed(i) {
            ensure!(
                pixels.dimensions() == c.dimensions(),
                "record: invalid frame {i}"
            );
            let rect = original.map_or(canvas, |prev| changes(prev, pixels));
            original = Some(pixels);
            rect
        } else {
            reader.read(c, i, &mut current)?;
            let rect = if i == 0 {
                canvas
            } else {
                changes(&last, &current)
            };
            std::mem::swap(&mut last, &mut current);
            rect
        };
        encoded.clear();
        lossless(&mut encoded, original.unwrap_or(&last), rect);
        let len = encoded.len() as u32;
        let size = 24 + len + (len & 1);
        ensure!(
            out.written + size as u64 <= u32::MAX as u64,
            "record: WebP exceeds the 4 GiB RIFF limit"
        );
        let mut hdr = [0; 32];
        hdr[..4].copy_from_slice(b"ANMF");
        hdr[4..8].copy_from_slice(&size.to_le_bytes());
        le24(&mut hdr[8..], rect.x / 2);
        le24(&mut hdr[11..], rect.y / 2);
        le24(&mut hdr[14..], rect.w - 1);
        le24(&mut hdr[17..], rect.h - 1);
        le24(&mut hdr[20..], (1000 / fps).max(20));
        hdr[23] = 2;
        hdr[24..28].copy_from_slice(b"VP8L");
        hdr[28..].copy_from_slice(&len.to_le_bytes());
        out.put(&hdr)?;
        out.put(&encoded)?;
        if len & 1 != 0 {
            out.put(&[0])?
        }
    }
    Ok(())
}
