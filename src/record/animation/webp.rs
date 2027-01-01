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
    let frame = Crop { x: 0, y: 0, w, h };
    for (y, (a, b)) in frame.lines(last).zip(frame.lines(now)).enumerate() {
        if a == b {
            continue;
        }
        top = top.min(y);
        bottom = y + 1;
        let pixels = a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0);
        if let Some(x) = pixels.clone().take(left).position(|(p, q)| p != q) {
            left = x;
        }
        if let Some(x) = pixels.skip(right).rposition(|(p, q)| p != q) {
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
    if r.lines(img).all(crate::canvas::opaque) {
        literals::<3>(buf, img, r)
    } else {
        literals::<4>(buf, img, r)
    }
}

fn literals<const N: usize>(buf: &mut Vec<u8>, img: &RgbaImage, r: Crop) {
    let alpha = N == 4;
    let stride = r.w as usize * N;
    let len = stride * r.h as usize;
    buf.reserve(len + 128);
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
    for _ in 0..N {
        bits.literal_code();
    }
    if !alpha {
        bits.put(5, 3);
        bits.put(255, 8);
    }
    bits.put(1, 4);
    // Every literal has eight bits. Keep the fixed header offset and
    // emit a complete GRB(A) pixel at once, carrying only the high bits.
    let start = bits.buf.len();
    bits.buf.resize(start + len, 0);
    let shift = bits.used;
    for (line, dest) in r.lines(img).zip(bits.buf[start..].chunks_exact_mut(stride)) {
        for (&[r, g, b, a], out) in line
            .as_chunks::<4>()
            .0
            .iter()
            .zip(dest.as_chunks_mut::<N>().0)
        {
            let literal = u32::from_be_bytes([g, r, b, a]).reverse_bits();
            let packed = ((literal as u64) << shift) | bits.pending;
            out.copy_from_slice(&packed.to_le_bytes()[..N]);
            bits.pending = ((literal as u64) >> (8 * N as u32 - shift)) & ((1 << shift) - 1);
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
        out.put(&still(reader.pixels(c, 0, &mut current)?)?)?;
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
    for i in 0..c.len() {
        let (pixels, rect) = if c.repeated(i) {
            (c.borrowed(i).unwrap_or(&current), Crop::DOT)
        } else {
            std::mem::swap(&mut last, &mut current);
            let pixels = reader.pixels(c, i, &mut current)?;
            let rect = if i == 0 {
                canvas
            } else {
                changes(c.borrowed(i - 1).unwrap_or(&last), pixels)
            };
            (pixels, rect)
        };
        encoded.clear();
        lossless(&mut encoded, pixels, rect);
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
