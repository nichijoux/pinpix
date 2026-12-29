//! Cache payloads are immutable. Each trim owns its own index, and only disk
//! blocks hold the scratch handle. Windows deletes it on the last close.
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
    Disk {
        file: Arc<File>,
        at: u64,
        len: usize,
        crc: u32,
    },
}
impl Block {
    fn same(&self, b: &Self) -> bool {
        match (self, b) {
            (Self::Raw(a), Self::Raw(b)) => Arc::ptr_eq(a, b),
            (Self::Packed(a), Self::Packed(b)) => Arc::ptr_eq(a, b),
            (
                Self::Disk { file, at, .. },
                Self::Disk {
                    file: other,
                    at: offset,
                    ..
                },
            ) => at == offset && Arc::ptr_eq(file, other),
            _ => false,
        }
    }
}
#[derive(Clone)]
pub struct Clip {
    size: (u32, u32),
    fps: u32,
    blocks: Vec<Block>,
}
impl Clip {
    pub fn raw(frames: Vec<Arc<RgbaImage>>, fps: u32) -> Self {
        Self {
            size: frames.first().map_or((0, 0), |f| f.dimensions()),
            fps,
            blocks: frames.into_iter().map(Block::Raw).collect(),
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
        Self {
            size: self.size,
            fps: self.fps,
            blocks: self.blocks[start as usize..=end as usize].to_vec(),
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
        self.blocks = Vec::new()
    }
}
pub(super) fn elapsed(n: usize, fps: u32) -> Duration {
    if fps == 0 {
        return Duration::ZERO;
    }
    Duration::from_nanos(n as u64 * 1_000_000_000 / fps as u64)
}

fn read(file: &File, mut pos: u64, mut dest: &mut [u8]) -> io::Result<()> {
    while !dest.is_empty() {
        let n = file.seek_read(dest, pos)?;
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        pos += n as u64;
        dest = &mut dest[n..]
    }
    Ok(())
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
    pub fn read(&mut self, clip: &Clip, i: usize, dest: &mut RgbaImage) -> Result<()> {
        let block = clip
            .blocks
            .get(i)
            .with_context(|| format!("record: frame {i} out of range"))?;
        let (w, h) = clip.size;
        ensure!(w > 0 && h > 0, "record: invalid frame {i}");
        if dest.dimensions() != clip.size {
            *dest = RgbaImage::new(w, h)
        }
        let data = match block {
            Block::Raw(img) => {
                ensure!(img.dimensions() == clip.size, "record: invalid frame {i}");
                dest.copy_from_slice(img);
                return Ok(());
            }
            Block::Packed(bytes) => &bytes[..],
            Block::Disk { file, at, len, crc } => {
                self.bytes.resize(*len, 0);
                read(file, *at, &mut self.bytes)?;
                ensure!(
                    crc32fast::hash(&self.bytes) == *crc,
                    "record: corrupt cached frame {i}"
                );
                &self.bytes
            }
        };
        packing::unpack(data, dest)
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
        })
    }
    fn same(&mut self, at: u64, bytes: &[u8]) -> bool {
        const CHUNK: usize = 256 << 10;
        self.compare.resize(CHUNK.min(bytes.len()), 0);
        for (i, block) in bytes.chunks(CHUNK).enumerate() {
            let part = &mut self.compare[..block.len()];
            if read(&self.file, at + (i * CHUNK) as u64, part).is_err() || part != block {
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
    ) -> Result<Block> {
        let len = bytes.len();
        let crc = crc32fast::hash(bytes);
        if let Some(
            b @ Block::Disk {
                at,
                len: n,
                crc: hash,
                ..
            },
        ) = last
            && *n == len
            && *hash == crc
            && self.same(*at, bytes)
        {
            return Ok(b.clone());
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
        Ok(Block::Disk {
            file: self.file.clone(),
            at,
            len,
            crc,
        })
    }
}

/// Single-writer capture cache. No failed append can advance the index.
pub struct Cache {
    clip: Clip,
    dir: PathBuf,
    used: usize,
    budget: usize,
    work: Vec<u8>,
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
                blocks: vec![],
            },
            dir,
            used: 0,
            budget: CACHE_BYTES,
            work: vec![],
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
        let bytes = packing::pack(img, &mut self.work, &mut self.table)?;
        let n = bytes.len();
        let last = self.clip.blocks.last();
        let block = if let Some(Block::Packed(prev)) = last
            && prev.as_ref() == bytes
        {
            Block::Packed(prev.clone())
        } else if self.used + n <= self.budget {
            self.used += n;
            Block::Packed(Arc::from(bytes))
        } else {
            if self.file.is_none() {
                self.file = Some(Spill::new(&self.dir)?)
            }
            self.file
                .as_mut()
                .unwrap()
                .store(&self.dir, bytes, self.space, last)?
        };
        self.clip.blocks.push(block);
        Ok(())
    }
}

#[cfg(test)]
mod checks;

#[cfg(test)]
mod animation_checks;
