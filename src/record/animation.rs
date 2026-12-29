//! Streaming animated exports. Reset sampling and compression at the first
//! visible frame even when a trim starts in the middle of a duplicate run.
use super::{Clip, Reader};
use crate::task::Cancel;
use anyhow::{Result, ensure};
use image::RgbaImage;
use std::{
    io::{self, BufWriter, Seek, SeekFrom, Write},
    path::Path,
};

mod apng;
mod gif;
pub(super) mod webp;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Format {
    #[default]
    Gif,
    Mp4,
    WebP,
    Apng,
}
impl Format {
    pub const VALUES: [Self; 4] = [Self::Gif, Self::Mp4, Self::WebP, Self::Apng];
    pub fn ext(self) -> &'static str {
        match self {
            Self::Gif => "gif",
            Self::Mp4 => "mp4",
            Self::WebP => "webp",
            Self::Apng => "apng",
        }
    }
}
struct Stream<'a> {
    out: &'a mut dyn Write,
    written: u64,
}
impl Stream<'_> {
    fn put(&mut self, data: &[u8]) -> io::Result<()> {
        if !data.is_empty() {
            if self.out.write(data)? != data.len() {
                return Err(io::ErrorKind::WriteZero.into());
            }
            self.written += data.len() as u64;
        }
        Ok(())
    }
}

pub(super) fn parent(target: &Path) -> &Path {
    target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

struct Checked<'a, W>(&'a mut W, &'a Cancel);
impl<W: Write> Write for Checked<'_, W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.1.stopped() {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
        }
        self.0.write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

impl Clip {
    fn write(&self, out: &mut impl Write, format: Format) -> Result<Option<u32>> {
        let mut s = Stream { out, written: 0 };
        ensure!(!self.is_empty(), "record: empty clip");
        match format {
            Format::Gif => gif::write(self, &mut s)?,
            Format::Mp4 => anyhow::bail!("record: MP4 requires a file destination"),
            Format::Apng => apng::write(self, &mut s)?,
            Format::WebP => {
                webp::write(self, &mut s)?;
                return Ok(Some(u32::try_from(s.written - 8)?));
            }
        };
        Ok(None)
    }

    pub fn encode(&self, format: Format) -> Result<Vec<u8>> {
        if self.is_empty() && matches!(format, Format::Apng | Format::WebP) {
            return Ok(Vec::new());
        }
        let mut bytes = Vec::new();
        if format == Format::WebP
            && let Some(first) = self.borrowed(0)
        {
            if self.len() == 1 {
                return webp::still(first);
            }
            // Most captures are opaque. Reserve for the initial frame and
            // small replacement frames without retaining the full sequence.
            bytes.reserve((first.len() / 4 * 3 + 2048).min(16 << 20));
        }
        if let Some(n) = self.write(&mut bytes, format)? {
            bytes[4..8].copy_from_slice(&n.to_le_bytes());
        }
        Ok(bytes)
    }

    pub fn export(&self, target: &Path, format: Format) -> Result<()> {
        self.export_with_cancel(target, format, &Cancel::default())
    }
    pub fn export_with_cancel(&self, target: &Path, format: Format, cancel: &Cancel) -> Result<()> {
        cancel.check()?;
        ensure!(!self.is_empty(), "record: empty clip");
        if format == Format::Mp4 {
            return super::mp4::export(self, target, cancel);
        }
        let mut f = tempfile::Builder::new()
            .prefix(".pinpix-")
            .suffix(".tmp")
            .tempfile_in(parent(target))?;
        let mut buf = BufWriter::with_capacity(64 << 10, f.as_file_mut());
        let riff = self.write(&mut Checked(&mut buf, cancel), format)?;
        buf.flush()?;
        if let Some(n) = riff {
            buf.seek(SeekFrom::Start(4))?;
            buf.write_all(&n.to_le_bytes())?;
            buf.flush()?;
        }
        drop(buf);
        f.as_file_mut().sync_all()?;
        cancel.check()?;
        f.into_temp_path().persist(target).map_err(|e| e.error)?;
        Ok(())
    }
}

#[cfg(test)]
mod failures;
