use crate::history::Png;
use anyhow::{Result, ensure};
use image::{Rgba, RgbaImage};
use std::{path::PathBuf, thread, time::Duration};
use windows::{
    Win32::{
        Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND},
        System::{
            DataExchange::*,
            Memory::*,
            Ole::{CF_DIB, CF_DIBV5, CF_HDROP, CF_UNICODETEXT},
        },
        UI::Shell::{DragQueryFileW, HDROP},
    },
    core::w,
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
    let mut out = vec![0; 40 + img.len()];
    out[0..4].copy_from_slice(&40u32.to_le_bytes());
    out[4..8].copy_from_slice(&img.width().to_le_bytes());
    out[8..12].copy_from_slice(&(-(img.height() as i32)).to_le_bytes());
    out[12..16].copy_from_slice(&[1, 0, 32, 0]);
    out[20..24].copy_from_slice(&(img.len() as u32).to_le_bytes());
    for (p, c) in out[40..]
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(img.pixels())
    {
        p.copy_from_slice(&[c[2], c[1], c[0], c[3]]);
    }
    out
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
    if header < 40 || w <= 0 || h == 0 || !matches!(bits, 24 | 32) || !matches!(mode, 0 | 3) {
        return None;
    }
    let start = header as usize + if mode == 3 && header == 40 { 12 } else { 0 };
    let (bottom, w, h) = (h > 0, w as usize, h.unsigned_abs() as usize);
    if w * h > 16 << 20 {
        return None;
    }
    let step = bits as usize / 8;
    let stride = (w * step).div_ceil(4) * 4;
    let bytes = data.get(start..start + stride * h)?;
    Some(RgbaImage::from_fn(w as _, h as _, |x, y| {
        let row = if bottom {
            h - 1 - y as usize
        } else {
            y as usize
        };
        let i = row * stride + x as usize * step;
        Rgba([
            bytes[i + 2],
            bytes[i + 1],
            bytes[i],
            if bits == 32 && header > 40 {
                bytes[i + 3]
            } else {
                255
            },
        ])
    }))
}

struct Open;
impl Open {
    fn with_owner(owner: HWND) -> Result<Self> {
        for _ in 0..10 {
            if unsafe { OpenClipboard(Some(owner)) }.is_ok() {
                return Ok(Self);
            }
            thread::sleep(Duration::from_millis(8));
        }
        unsafe {
            OpenClipboard(Some(owner))?;
        }
        Ok(Self)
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

pub(super) struct Block(HGLOBAL);
impl Block {
    pub(super) fn copy(data: &[u8]) -> Result<Self> {
        unsafe {
            let mem = Self(GlobalAlloc(GMEM_MOVEABLE, data.len())?);
            let p = GlobalLock(mem.0);
            ensure!(!p.is_null(), "GlobalLock");
            std::ptr::copy_nonoverlapping(data.as_ptr(), p.cast(), data.len());
            let _ = GlobalUnlock(mem.0);
            Ok(mem)
        }
    }
    pub(super) fn transfer(self) -> HGLOBAL {
        let h = self.0;
        std::mem::forget(self);
        h
    }
    fn publish(self, format: u32) -> Result<()> {
        unsafe {
            SetClipboardData(format, Some(HANDLE(self.0.0)))?;
        }
        self.transfer();
        Ok(())
    }
}
impl Drop for Block {
    fn drop(&mut self) {
        unsafe {
            let _ = GlobalFree(Some(self.0));
        }
    }
}

pub fn png_format() -> u32 {
    unsafe { RegisterClipboardFormatW(w!("PNG")) }
}
pub fn read(owner: HWND) -> Result<Option<Content>> {
    let _open = Open::with_owner(owner)?;
    Ok(decode(|format| unsafe {
        Some(HGLOBAL(GetClipboardData(format).ok()?.0))
    }))
}

// Consume each borrowed block while the owner still has the clipboard open.
fn decode(get: impl Fn(u32) -> Option<HGLOBAL>) -> Option<Content> {
    if let Some(p) = get(CF_HDROP.0.into()).and_then(first_file) {
        return Some(Content::File(p));
    }
    if let Some(data) = get(png_format()).and_then(bytes)
        && let Ok(img) = image::load_from_memory(&data)
    {
        return Some(Content::Image(img.into_rgba8()));
    }
    for f in [CF_DIB, CF_DIBV5] {
        if let Some(img) = get(f.0.into())
            .and_then(bytes)
            .as_deref()
            .and_then(decode_dib)
        {
            return Some(Content::Image(img));
        }
    }
    get(CF_UNICODETEXT.0.into())
        .and_then(bytes)
        .and_then(|bytes| {
            let u: Vec<_> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect();
            Content::text(&super::from_wide(&u))
        })
}
pub fn write_text(owner: HWND, text: &str) -> Result<()> {
    let bytes: Vec<u8> = super::wide(text)
        .into_iter()
        .flat_map(u16::to_le_bytes)
        .collect();
    let block = Block::copy(&bytes)?;
    let _open = Open::with_owner(owner)?;
    unsafe {
        EmptyClipboard()?;
    }
    block.publish(CF_UNICODETEXT.0.into())
}
pub fn write_image(owner: HWND, img: &RgbaImage, png: &Png) -> Result<()> {
    let format = png_format();
    ensure!(format != 0, "RegisterClipboardFormat(PNG)");
    // Prepare both payloads before opening and replacing the clipboard.
    let compressed = Block::copy(png)?;
    let bitmap = Block::copy(&dib(img))?;
    let _open = Open::with_owner(owner)?;
    unsafe {
        EmptyClipboard()?;
    }
    compressed.publish(format)?;
    bitmap.publish(CF_DIB.0.into())
}
#[cfg(test)]
mod tests {
    use super::*;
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
    let read = |formats: &HashMap<u32, Block>| decode(|format| formats.get(&format).map(|b| b.0));
    assert!(read(&formats).is_none());
    let text = "🐾 PinPix 中文\n两行";
    let wide: Vec<u8> = super::wide(text)
        .into_iter()
        .flat_map(u16::to_le_bytes)
        .collect();
    formats.insert(CF_UNICODETEXT.0.into(), Block::copy(&wide).unwrap());
    assert!(matches!(read(&formats),Some(Content::Text(t)) if t==text));
    let bitmap = RgbaImage::from_fn(11, 8, |x, y| Rgba([x as u8, 45, y as u8, 255]));
    formats.insert(CF_DIB.0.into(), Block::copy(&dib(&bitmap)).unwrap());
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
        assert_eq!(unsafe { GlobalFlags(block.0) } & 0xff, 0);
    }
}
