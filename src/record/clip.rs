//! Previews and full exports share an immutable index. Partial trims keep
//! only selected blocks, so an in-memory trim never pins a scratch file.
use crate::storage::read_at;
use anyhow::{Context, Result, ensure};
use image::RgbaImage;
use lz4_flex::block::{
    CompressTable, compress_into_with_table, decompress_into, get_maximum_output_size,
};
use std::{
    fs::{self, File},
    io,
    os::windows::fs::FileExt,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use windows::{Win32::Storage::FileSystem::GetDiskFreeSpaceExW, core::HSTRING};
mod packing;
pub const CACHE_BYTES: usize = 32 << 20;
pub const DISK_RESERVE: u64 = 512 << 20;

#[derive(Clone)]
enum Block {
    Raw(Arc<RgbaImage>),
    Packed(Arc<[u8]>),
    Disk(Arc<DiskBlock>),
}

struct DiskBlock {
    file: Arc<File>,
    at: u64,
    len: usize,
    crc: u32,
    // A delta always points to one in-budget raw frame, never a chain.
    base: Option<Arc<[u8]>>,
}

// Include the offset in the CRC. Two distant edits must not force every
// intervening scanline out to disk.
const PAGE: usize = 256;
fn sparse_delta(base: &[u8], data: &[u8], delta: &mut Vec<u8>) -> bool {
    debug_assert_eq!(base.len(), data.len());
    // Dense motion should not allocate or fill a scratch delta. Sampling
    // can only select an unmodified full write, never discard changes.
    if data.len() >= 16 * PAGE
        && (0..16).all(|i| {
            let at = data.len() / 16 * i;
            data[at..at + 64] != base[at..at + 64]
        })
    {
        return false;
    }
    delta.clear();
    let limit = (data.len() / 2).min(1 << 20);
    for (i, (a, b)) in base.chunks(PAGE).zip(data.chunks(PAGE)).enumerate() {
        if a != b {
            if delta.len() + 4 + b.len() >= limit || i > u32::MAX as usize {
                return false;
            }
            delta.extend_from_slice(&(i as u32).to_le_bytes());
            delta.extend_from_slice(b);
        }
    }
    true
}
impl Block {
    fn same(&self, b: &Self) -> bool {
        match (self, b) {
            (Self::Raw(a), Self::Raw(b)) => Arc::ptr_eq(a, b),
            (Self::Packed(a), Self::Packed(b)) => Arc::ptr_eq(a, b),
            (Self::Disk(a), Self::Disk(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}
#[derive(Clone)]
pub struct Clip {
    size: (u32, u32),
    fps: u32,
    blocks: Arc<Vec<Block>>,
}
impl Clip {
    pub fn raw(frames: Vec<Arc<RgbaImage>>, fps: u32) -> Self {
        Self {
            size: frames.first().map_or((0, 0), |f| f.dimensions()),
            fps,
            blocks: Arc::new(frames.into_iter().map(Block::Raw).collect()),
        }
    }
    pub fn dimensions(&self) -> (u32, u32) {
        self.size
    }
    pub fn fps(&self) -> u32 {
        self.fps
    }
    pub fn len(&self) -> usize {
        self.blocks.len()
    }
    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }
    pub fn duration(&self) -> Duration {
        elapsed(self.len(), self.fps)
    }
    pub fn repeated(&self, i: usize) -> bool {
        i > 0 && i < self.len() && self.blocks[i].same(&self.blocks[i - 1])
    }
    pub fn trim(&self, first: isize, last: isize) -> Self {
        if self.is_empty() {
            return self.clone();
        }
        let max = self.len() as isize - 1;
        let start = first.clamp(0, max);
        let end = last.clamp(start, max);
        if start == 0 && end == max {
            return self.clone();
        }
        Self {
            size: self.size,
            fps: self.fps,
            blocks: Arc::new(self.blocks[start as usize..=end as usize].to_vec()),
        }
    }
    pub fn frame(&self, i: usize) -> Result<RgbaImage> {
        let mut img = RgbaImage::new(0, 0);
        Reader::default().read(self, i, &mut img)?;
        Ok(img)
    }
    pub(super) fn borrowed(&self, i: usize) -> Option<&RgbaImage> {
        match self.blocks.get(i)? {
            Block::Raw(pixels) => Some(pixels),
            _ => None,
        }
    }
    pub fn close(&mut self) {
        self.blocks = Arc::default()
    }
}
pub(super) fn elapsed(n: usize, fps: u32) -> Duration {
    if fps == 0 {
        return Duration::ZERO;
    }
    Duration::from_nanos(n as u64 * 1_000_000_000 / fps as u64)
}

fn append(file: &File, mut pos: u64, mut src: &[u8]) -> io::Result<()> {
    while !src.is_empty() {
        let n = file.seek_write(src, pos)?;
        if n == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        pos += n as u64;
        src = &src[n..]
    }
    Ok(())
}

/// A reader belongs to one preview or export. It holds no file handle across
/// reads. The owner can return a frame for reuse after releasing the renderer.
#[derive(Default)]
pub struct Reader {
    bytes: Vec<u8>,
}
impl Reader {
    /// Encoders can use raw frames in place. Cache reads still validate and
    /// materialize into the caller's reusable buffer.
    pub(super) fn pixels<'a>(
        &mut self,
        clip: &'a Clip,
        i: usize,
        buf: &'a mut RgbaImage,
    ) -> Result<&'a RgbaImage> {
        if let Some(img) = clip.borrowed(i) {
            ensure!(
                img.dimensions() == clip.size && img.width() > 0 && img.height() > 0,
                "record: invalid frame {i}"
            );
            return Ok(img);
        }
        self.read(clip, i, buf)?;
        Ok(buf)
    }
    pub fn read(&mut self, clip: &Clip, i: usize, dest: &mut RgbaImage) -> Result<()> {
        let block = clip
            .blocks
            .get(i)
            .with_context(|| format!("record: frame {i} out of range"))?;
        let (w, h) = clip.size;
        ensure!(w > 0 && h > 0, "record: invalid frame {i}");
        if dest.dimensions() != clip.size || dest.len() != w as usize * h as usize * 4 {
            *dest = RgbaImage::new(w, h)
        }
        match block {
            Block::Raw(img) => {
                ensure!(img.dimensions() == clip.size, "record: invalid frame {i}");
                dest.copy_from_slice(crate::canvas::rgba(img));
                Ok(())
            }
            Block::Packed(bytes) => packing::unpack(bytes, dest),
            Block::Disk(disk) => {
                let load = |buf: &mut [u8]| -> Result<()> {
                    read_at(&disk.file, disk.at, buf)?;
                    ensure!(
                        crc32fast::hash(buf) == disk.crc,
                        "record: corrupt cached frame {i}"
                    );
                    Ok(())
                };
                // An uncompressed block can be read and verified in place.
                if disk.len == dest.len() {
                    return load(dest);
                }
                self.bytes.resize(disk.len, 0);
                load(&mut self.bytes)?;
                let Some(base) = &disk.base else {
                    return packing::unpack(&self.bytes, dest);
                };
                dest.copy_from_slice(base);
                for page in self.bytes.chunks(4 + PAGE) {
                    let (id, data) = page
                        .split_first_chunk::<4>()
                        .context("record: incomplete patch")?;
                    let start = u32::from_le_bytes(*id) as usize * PAGE;
                    dest.as_mut()
                        .get_mut(start..start + data.len())
                        .context("record: invalid patch")?
                        .copy_from_slice(data);
                }
                Ok(())
            }
        }
    }
}
fn available(dir: &Path) -> io::Result<u64> {
    let mut n = 0;
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(dir.as_os_str()), Some(&mut n), None, None)? };
    Ok(n)
}
struct Spill {
    file: Arc<File>,
    end: u64,
    check_at: u64,
    compare: Vec<u8>,
    delta: Vec<u8>,
}
impl Spill {
    fn new(dir: &Path) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let file = Arc::new(tempfile::tempfile_in(dir)?);
        Ok(Self {
            file,
            end: 0,
            check_at: 0,
            compare: vec![],
            delta: vec![],
        })
    }
    fn same(file: &File, at: u64, bytes: &[u8], compare: &mut Vec<u8>) -> bool {
        const CHUNK: usize = 256 << 10;
        compare.resize(CHUNK.min(bytes.len()), 0);
        for (i, block) in bytes.chunks(CHUNK).enumerate() {
            let part = &mut compare[..block.len()];
            if read_at(file, at + (i * CHUNK) as u64, part).is_err() || part != block {
                return false;
            }
        }
        true
    }
    fn store(
        &mut self,
        dir: &Path,
        bytes: &[u8],
        space: fn(&Path) -> io::Result<u64>,
        last: Option<&Block>,
        raw_size: usize,
    ) -> Result<Block> {
        let base = match last {
            Some(Block::Packed(data)) if data.len() == raw_size => Some(data),
            Some(Block::Disk(d)) => d.base.as_ref(),
            _ => None,
        }
        .filter(|base| bytes.len() == raw_size && sparse_delta(base, bytes, &mut self.delta));
        let bytes = if let Some(base) = base {
            if self.delta.is_empty() {
                return Ok(Block::Packed(base.clone()));
            }
            &self.delta[..]
        } else {
            bytes
        };
        let len = bytes.len();
        let crc = crc32fast::hash(bytes);
        if let Some(Block::Disk(d)) = last
            && d.len == len
            && d.crc == crc
            && d.base.is_some() == base.is_some()
            && Self::same(&self.file, d.at, bytes, &mut self.compare)
        {
            return Ok(Block::Disk(d.clone()));
        }
        let at = self.end;
        if at + len as u64 > self.check_at {
            let free = space(dir)?;
            ensure!(
                free >= DISK_RESERVE + len as u64,
                "record: insufficient temporary disk space"
            );
            self.check_at = at + (free - DISK_RESERVE).min(64 << 20);
        }
        append(&self.file, at, bytes)?;
        self.end += len as u64;
        Ok(Block::Disk(Arc::new(DiskBlock {
            file: self.file.clone(),
            at,
            len,
            crc,
            base: base.cloned(),
        })))
    }
}

/// Single-writer capture cache. No failed append can advance the index.
pub struct Cache {
    clip: Clip,
    dir: PathBuf,
    used: usize,
    budget: usize,
    work: Vec<u8>,
    work_is_last: bool,
    table: CompressTable,
    file: Option<Spill>,
    space: fn(&Path) -> io::Result<u64>,
}
impl Cache {
    pub fn new(dir: PathBuf, size: (u32, u32), fps: u32) -> Self {
        Self {
            clip: Clip {
                size,
                fps,
                blocks: Arc::default(),
            },
            dir,
            used: 0,
            budget: CACHE_BYTES,
            work: vec![],
            work_is_last: false,
            table: CompressTable::large(),
            file: None,
            space: available,
        }
    }
    pub fn memory(&self) -> usize {
        self.used
    }
    pub fn disk(&self) -> u64 {
        self.file.as_ref().map_or(0, |f| f.end)
    }
    pub fn len(&self) -> usize {
        self.clip.len()
    }
    pub fn is_empty(&self) -> bool {
        self.clip.is_empty()
    }
    pub fn finish(self) -> Clip {
        self.clip
    }
    pub fn push(&mut self, img: &RgbaImage) -> Result<()> {
        ensure!(
            img.dimensions() == self.clip.size
                && !img.is_empty()
                && img.len() == img.width() as usize * img.height() as usize * 4,
            "record: unexpected captured frame layout"
        );
        let blocks = Arc::make_mut(&mut self.clip.blocks);
        let last = blocks.last();
        if let Some(prev) = last
            && (self.work_is_last && &self.work[..img.len()] == img.as_raw()
                || matches!(prev, Block::Packed(data) if data.as_ref() == img.as_raw()))
        {
            blocks.push(prev.clone());
            return Ok(());
        }
        self.work_is_last = false;
        let bytes = packing::pack(img, &mut self.work, &mut self.table)?;
        let n = bytes.len();
        let block = if let Some(Block::Packed(prev)) = last
            && n < img.len()
            && prev.as_ref() == bytes
        {
            Block::Packed(prev.clone())
        } else if self.used + n <= self.budget {
            self.used += n;
            Block::Packed(Arc::from(bytes))
        } else {
            let spill = match &mut self.file {
                Some(file) => file,
                None => self.file.insert(Spill::new(&self.dir)?),
            };
            spill.store(&self.dir, bytes, self.space, last, img.len())?
        };
        // Once a compressed screen repeats, reuse the encoder's existing
        // scratch allocation for exact comparisons until the next change.
        if n < img.len() && self.work.len() >= img.len() && last.is_some_and(|b| b.same(&block)) {
            self.work[..img.len()].copy_from_slice(img);
            self.work_is_last = true;
        }
        blocks.push(block);
        Ok(())
    }
}

#[cfg(test)]
mod checks;

#[cfg(test)]
mod animation_checks;
