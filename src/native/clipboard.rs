use crate::{canvas::rgba, history::Png};
use anyhow::{Result, ensure};
#[cfg(test)]
use image::Rgba;
use image::RgbaImage;
use std::{path::PathBuf, thread, time::Duration};
use windows::{
    Win32::{
        Foundation::{HANDLE, HGLOBAL, HWND},
        System::{
            DataExchange::*,
            Memory::*,
            Ole::{CF_DIB, CF_DIBV5, CF_HDROP, CF_UNICODETEXT},
        },
        UI::Shell::{DragQueryFileW, HDROP},
    },
    core::{Owned, w},
};

#[derive(Clone)]
pub enum Content {
    File(PathBuf),
    Image(RgbaImage),
    Color([u8; 3]),
    Text(String),
}
impl Content {
    pub fn text(s: &str) -> Option<Self> {
        let s = s.trim();
        let digits = s.strip_prefix('#').unwrap_or(s);
        if digits.len() == 6
            && digits.bytes().all(|b| b.is_ascii_hexdigit())
            && let Ok(c) = u32::from_str_radix(digits, 16)
        {
            return Some(Self::Color([(c >> 16) as u8, (c >> 8) as u8, c as u8]));
        }
        (!s.is_empty()).then(|| Self::Text(s.into()))
    }
}

pub fn dib(img: &RgbaImage) -> Vec<u8> {
    let mut out = vec![0; 40 + rgba(img).len()];
    fill_dib(img, &mut out);
    out
}
fn fill_dib(img: &RgbaImage, out: &mut [u8]) {
    out[0..4].copy_from_slice(&40u32.to_le_bytes());
    out[4..8].copy_from_slice(&img.width().to_le_bytes());
    out[8..12].copy_from_slice(&(-(img.height() as i32)).to_le_bytes());
    out[12..16].copy_from_slice(&[1, 0, 32, 0]);
    out[20..24].copy_from_slice(&(rgba(img).len() as u32).to_le_bytes());
    crate::canvas::swap_red_blue(rgba(img), &mut out[40..], false);
}
pub fn decode_dib(data: &[u8]) -> Option<RgbaImage> {
    if data.len() < 40 {
        return None;
    }
    let read = |i: usize| i32::from_le_bytes(data[i..i + 4].try_into().unwrap());
    let (header, w, h, bits, mode) = (
        read(0),
        read(4),
        read(8),
        u16::from_le_bytes([data[14], data[15]]),
        read(16),
    );
    if header < 40
        || w <= 0
        || h == 0
        || data[12..14] != [1, 0]
        || !matches!(bits, 24 | 32)
        || !matches!(mode, 0 | 3)
    {
        return None;
    }
    let (bottom, w, h) = (h > 0, w as usize, h.unsigned_abs() as usize);
    if w * h > 16 << 20 {
        return None;
    }
    let masks_after = if mode == 3 && header == 40 { 12 } else { 0 };
    let start = header as usize + masks_after + usize::try_from(read(32)).ok()? * 4;
    let stride = (w * (bits as usize / 8)).div_ceil(4) * 4;
    let bytes = data.get(start..start + stride * h)?;
    // A packed V4/V5 DIB includes the masks inside the header. Only
    // BITMAPINFOHEADER stores them separately, after its 40 bytes.
    let mut masks = [
        0xff0000u32,
        0xff00,
        0xff,
        if header > 40 { 0xff000000 } else { 0 },
    ];
    if mode == 3 {
        if bits != 32 || !matches!(header, 40 | 52 | 56 | 108 | 124) {
            return None;
        }
        masks = [
            read(40) as u32,
            read(44) as u32,
            read(48) as u32,
            if header >= 56 { read(52) as u32 } else { 0 },
        ];
        let mut taken = 0;
        for (i, &mask) in masks.iter().enumerate() {
            if i == 3 && mask == 0 {
                break;
            }
            if mask == 0 || mask & taken != 0 {
                return None;
            }
            let span = mask >> mask.trailing_zeros();
            if span & span.wrapping_add(1) != 0 {
                return None;
            }
            taken |= mask;
        }
    }
    let standard = matches!(masks, [0xff0000, 0xff00, 0xff, 0 | 0xff000000]);
    let mut img = RgbaImage::new(w as _, h as _);
    for (y, src) in bytes.chunks_exact(stride).enumerate() {
        let row = if bottom { h - 1 - y } else { y };
        let dst = &mut img.as_mut()[row * w * 4..][..w * 4];
        if bits == 24 {
            for (&[b, g, r], pixel) in src
                .as_chunks::<3>()
                .0
                .iter()
                .zip(dst.as_chunks_mut::<4>().0)
            {
                *pixel = [r, g, b, 255];
            }
        } else if standard {
            crate::canvas::swap_red_blue(src, dst, masks[3] == 0);
        } else {
            for (&p, out) in src
                .as_chunks::<4>()
                .0
                .iter()
                .zip(dst.as_chunks_mut::<4>().0)
            {
                let v = u32::from_le_bytes(p);
                *out = masks.map(|mask| {
                    if mask == 0 {
                        255
                    } else {
                        (((v & mask) as u64 * 255 + mask as u64 / 2) / mask as u64) as u8
                    }
                });
            }
        }
    }
    Some(img)
}

struct Open;
impl Open {
    fn once(owner: Option<HWND>) -> Result<Self> {
        unsafe { OpenClipboard(owner)? };
        Ok(Self)
    }
    fn with_retry(owner: Option<HWND>) -> Result<Self> {
        for _ in 0..10 {
            if let Ok(open) = Self::once(owner) {
                return Ok(open);
            }
            thread::sleep(Duration::from_millis(8));
        }
        Self::once(owner)
    }
}
fn bytes(memory: HGLOBAL) -> Option<Vec<u8>> {
    unsafe {
        let len = GlobalSize(memory);
        if len == 0 || len > 512 << 20 {
            return None;
        }
        let data = GlobalLock(memory);
        if data.is_null() {
            return None;
        }
        let out = std::slice::from_raw_parts(data.cast::<u8>(), len).to_owned();
        let _ = GlobalUnlock(memory);
        Some(out)
    }
}
fn first_file(memory: HGLOBAL) -> Option<PathBuf> {
    unsafe {
        let drop = HDROP(memory.0);
        let n = DragQueryFileW(drop, 0, None);
        if n == 0 || n > 32767 {
            return None;
        }
        let mut buf = vec![0; n as usize + 1];
        if DragQueryFileW(drop, 0, Some(&mut buf)) == 0 {
            return None;
        }
        Some(super::from_wide(&buf).into())
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

pub(super) struct Block(Owned<HGLOBAL>);
impl Block {
    fn new(len: usize, write: impl FnOnce(&mut [u8])) -> Result<Self> {
        unsafe {
            // GlobalSize may exceed len. Never expose uninitialized padding.
            let mem = Self(Owned::new(GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, len)?));
            let p = GlobalLock(*mem.0);
            ensure!(!p.is_null(), "GlobalLock");
            write(std::slice::from_raw_parts_mut(p.cast(), len));
            let _ = GlobalUnlock(*mem.0);
            Ok(mem)
        }
    }
    fn bitmap(img: &RgbaImage) -> Result<Self> {
        Self::new(40 + rgba(img).len(), |out| fill_dib(img, out))
    }
    pub(super) fn copy(data: &[u8]) -> Result<Self> {
        Self::new(data.len(), |out| out.copy_from_slice(data))
    }
    pub(super) fn transfer(mut self) -> HGLOBAL {
        std::mem::take(&mut *self.0)
    }
    fn publish(self, format: u32) -> Result<()> {
        unsafe {
            SetClipboardData(format, Some(HANDLE((*self.0).0)))?;
        }
        self.transfer();
        Ok(())
    }
}

pub fn png_format() -> u32 {
    unsafe { RegisterClipboardFormatW(w!("PNG")) }
}
pub fn read(owner: HWND) -> Result<Option<Content>> {
    read_from(Some(owner))
}
/// Readers need no owner. Open, copy and close on the same worker thread.
pub fn read_unowned() -> Result<Option<Content>> {
    read_from(None)
}
fn read_from(owner: Option<HWND>) -> Result<Option<Content>> {
    let mut sequence = None;
    decode(
        || {
            let open = Open::with_retry(owner)?;
            let current = unsafe { GetClipboardSequenceNumber() };
            ensure!(
                sequence.replace(current).is_none_or(|last| last == current),
                "clipboard changed"
            );
            Ok(open)
        },
        |format| unsafe { Some(HGLOBAL(GetClipboardData(format).ok()?.0)) },
    )
}

fn decode<G>(
    mut open: impl FnMut() -> Result<G>,
    get: impl Fn(u32) -> Option<HGLOBAL>,
) -> Result<Option<Content>> {
    let png = png_format();
    let text = u32::from(CF_UNICODETEXT.0);
    let mut formats = [png, CF_DIB.0.into(), CF_DIBV5.0.into(), text].into_iter();
    let mut first = true;
    loop {
        // Only reopen for a malformed preferred format. Copying all fallback
        // formats up front could materialize two additional full-size DIBs.
        let (format, data) = {
            let _open = open()?;
            if first && let Some(p) = get(CF_HDROP.0.into()).and_then(first_file) {
                return Ok(Some(Content::File(p)));
            }
            first = false;
            let Some(pair) = formats.find_map(|f| get(f).and_then(bytes).map(|data| (f, data)))
            else {
                return Ok(None);
            };
            pair
        };
        if format == text {
            let u: Vec<_> = data
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect();
            return Ok(Content::text(&super::from_wide(&u)));
        }
        let image = if format == png {
            image::load_from_memory(&data)
                .ok()
                .map(|img| img.into_rgba8())
        } else {
            decode_dib(&data)
        };
        if let Some(img) = image {
            return Ok(Some(Content::Image(img)));
        }
    }
}

pub struct PreparedWrite(Vec<(u32, Block)>);
// SAFETY: only uniquely owned, unlocked GlobalAlloc blocks cross threads.
// Neither a borrowed clipboard handle nor the owner HWND is stored here.
unsafe impl Send for PreparedWrite {}

impl PreparedWrite {
    pub fn text(text: &str) -> Result<Self> {
        let block = Block::new((text.encode_utf16().count() + 1) * 2, |out| {
            for (unit, dst) in text.encode_utf16().zip(out.as_chunks_mut::<2>().0) {
                *dst = unit.to_le_bytes();
            }
        })?;
        Ok(Self(vec![(CF_UNICODETEXT.0.into(), block)]))
    }
    pub fn image(img: &RgbaImage, png: &Png) -> Result<Self> {
        let format = png_format();
        ensure!(format != 0, "RegisterClipboardFormat(PNG)");
        Ok(Self(vec![
            (format, Block::copy(png)?),
            (CF_DIB.0.into(), Block::bitmap(img)?),
        ]))
    }
    /// A busy clipboard leaves both blocks untouched for a later UI turn.
    pub fn try_publish(&mut self, owner: HWND) -> Result<bool> {
        let Ok(open) = Open::once(Some(owner)) else {
            return Ok(false);
        };
        self.publish(open)?;
        Ok(true)
    }
    fn publish(&mut self, _open: Open) -> Result<()> {
        ensure!(!self.0.is_empty(), "clipboard data already transferred");
        unsafe { EmptyClipboard()? };
        for (format, block) in self.0.drain(..) {
            block.publish(format)?;
        }
        Ok(())
    }
}
pub fn write_text(owner: HWND, text: &str) -> Result<()> {
    PreparedWrite::text(text)?.publish(Open::with_retry(Some(owner))?)
}
pub fn write_image(owner: HWND, img: &RgbaImage, png: &Png) -> Result<()> {
    PreparedWrite::image(img, png)?.publish(Open::with_retry(Some(owner))?)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dib_channel_masks_padding_and_missing_data() {
        let mut data = dib(&RgbaImage::new(1, 1));
        data.truncate(40);
        data[16] = 3;
        // Low byte is red rather than blue, with opaque reserved padding.
        for mask in [0xffu32, 0xff00, 0xff0000] {
            data.extend_from_slice(&mask.to_le_bytes());
        }
        data.extend_from_slice(&[18, 86, 210, 0]);
        assert_eq!(
            decode_dib(&data).unwrap().get_pixel(0, 0).0,
            [18, 86, 210, 255]
        );
        assert!(decode_dib(&data[..55]).is_none());
        data[0] = 124;
        data.truncate(52);
        data.extend_from_slice(&0xff000000u32.to_le_bytes());
        data.resize(124, 0);
        data.extend_from_slice(&[15, 91, 182, 63]);
        assert_eq!(
            decode_dib(&data).unwrap().get_pixel(0, 0).0,
            [15, 91, 182, 63]
        );
        for (dst, mask) in data[40..56]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip([0x3ffu32, 0xffc00, 0x3ff00000, 0xc0000000])
        {
            *dst = mask.to_le_bytes();
        }
        data[124..].copy_from_slice(&0x800803ffu32.to_le_bytes());
        assert_eq!(
            decode_dib(&data).unwrap().get_pixel(0, 0).0,
            [255, 128, 0, 170]
        );
        for bad in [0u32, 0x7ff, 0x3fd] {
            data[40..44].copy_from_slice(&bad.to_le_bytes());
            assert!(decode_dib(&data).is_none());
        }
        let mut data = dib(&RgbaImage::new(1, 2));
        data[14] = 24;
        data[40..].copy_from_slice(&[1, 2, 3, 9, 4, 5, 6, 8]);
        assert_eq!(
            decode_dib(&data).unwrap().as_raw(),
            &[3, 2, 1, 255, 6, 5, 4, 255]
        );
        data[8..12].copy_from_slice(&2i32.to_le_bytes());
        data[32] = 1;
        data.splice(40..40, [0; 4]);
        assert_eq!(
            decode_dib(&data).unwrap().as_raw(),
            &[6, 5, 4, 255, 3, 2, 1, 255]
        );
        data[12] = 2;
        assert!(decode_dib(&data).is_none());
    }

    #[test]
    fn clipboard_formats_and_color_priority() {
        assert!(matches!(
            Content::text(" \n#01ffab "),
            Some(Content::Color([1, 255, 171]))
        ));
        assert!(matches!(
            Content::text("001AFF"),
            Some(Content::Color([0, 26, 255]))
        ));
        for s in ["+00000", "##ff22ff", "中文", "aabbccd"] {
            assert!(matches!(Content::text(s), Some(Content::Text(_))))
        }
        assert!(Content::text("   ").is_none());
        let img = RgbaImage::from_fn(3, 4, |x, y| Rgba([x as u8, 0x39, y as u8, 255]));
        let mut data = dib(&img);
        assert_eq!(decode_dib(&data).unwrap(), img);
        assert!(decode_dib(&data[..data.len() - 1]).is_none());
        data[8..12].copy_from_slice(&i32::MIN.to_le_bytes());
        assert!(decode_dib(&data).is_none());
        data[8..12].copy_from_slice(&4i32.to_le_bytes());
        assert_eq!(
            decode_dib(&data).unwrap(),
            image::imageops::flip_vertical(&img)
        );
        data[14] = 24;
        assert_eq!(
            decode_dib(&data).unwrap().get_pixel(0, 3).0,
            [0, 0x39, 0, 255]
        );
    }
}

#[cfg(test)]
#[test]
fn native_memory_file_list_png_dib_and_unicode_priority() {
    use std::collections::HashMap;
    let mut formats: HashMap<u32, Block> = HashMap::new();
    let read = |formats: &HashMap<u32, Block>| {
        decode(|| Ok(()), |format| formats.get(&format).map(|b| *b.0)).unwrap()
    };
    assert!(read(&formats).is_none());
    let text = "🐾 PinPix 中文\n两行";
    let wide: Vec<u8> = super::wide(text)
        .into_iter()
        .flat_map(u16::to_le_bytes)
        .collect();
    let (id, block) = PreparedWrite::text(text).unwrap().0.pop().unwrap();
    assert_eq!(id, CF_UNICODETEXT.0 as u32);
    assert!(bytes(*block.0).unwrap().starts_with(&wide));
    formats.insert(id, block);
    assert!(matches!(read(&formats),Some(Content::Text(t)) if t==text));
    let bitmap = RgbaImage::from_fn(11, 8, |x, y| Rgba([x as u8, 45, y as u8, 255]));
    formats.insert(CF_DIB.0.into(), Block::bitmap(&bitmap).unwrap());
    formats.insert(png_format(), Block::copy(b"malformed").unwrap());
    assert!(matches!(read(&formats),Some(Content::Image(i)) if i==bitmap));
    let image = RgbaImage::from_fn(13, 19, |x, y| Rgba([x as u8, 45, y as u8, 128]));
    let png = crate::history::encode(&image).unwrap();
    formats.insert(png_format(), Block::copy(&png).unwrap());
    assert!(matches!(read(&formats),Some(Content::Image(i)) if i==image));
    let names = "C:\\fixture\\一.txt\0C:\\fixture\\two.txt\0\0";
    let mut files = vec![0; 20];
    files[0] = 20;
    files[16] = 1;
    files.extend(names.encode_utf16().flat_map(u16::to_le_bytes));
    formats.insert(CF_HDROP.0.into(), Block::copy(&files).unwrap());
    assert!(
        matches!(read(&formats),Some(Content::File(p)) if p==std::path::Path::new("C:\\fixture\\一.txt"))
    );
    for block in formats.values() {
        assert_eq!(unsafe { GlobalFlags(*block.0) } & 0xff, 0);
    }
}
