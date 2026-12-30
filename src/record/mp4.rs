//! H.264 sink writer on a dedicated COM MTA thread. Windows N installations
//! may lack Media Foundation. Resolve the six constructors from System32
//! only when the user exports an MP4 so other tools still work there.
use super::{Clip, Reader};
use crate::task::Cancel;
#[cfg(all(test, feature = "performance-test", feature = "ffmpeg-test"))]
mod comparison;
#[cfg(all(test, feature = "performance-test"))]
mod pressure;
use anyhow::{Context, Result, ensure};
use image::RgbaImage;
use std::{
    ffi::c_void,
    path::Path,
    ptr::{null, null_mut},
};
use windows::{
    Win32::{
        Foundation::{FreeLibrary, HMODULE},
        Media::MediaFoundation::*,
        System::{
            Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
            LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
        },
    },
    core::{GUID, HRESULT, HSTRING, PCWSTR, s, w},
};
type NewObject<T> = unsafe extern "system" fn(*mut Option<T>) -> HRESULT;
type NewBuffer = unsafe extern "system" fn(u32, *mut Option<IMFMediaBuffer>) -> HRESULT;
type NewSink = unsafe extern "system" fn(
    PCWSTR,
    *const c_void,
    *const c_void,
    *mut Option<IMFSinkWriter>,
) -> HRESULT;
type Startup = unsafe extern "system" fn(u32, u32) -> HRESULT;
type Shutdown = unsafe extern "system" fn() -> HRESULT;

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}
struct Module(HMODULE);
impl Drop for Module {
    fn drop(&mut self) {
        unsafe {
            let _ = FreeLibrary(self.0);
        }
    }
}
struct Platform {
    shutdown: Shutdown,
    media_type: NewObject<IMFMediaType>,
    sample: NewObject<IMFSample>,
    buffer: NewBuffer,
    sink: NewSink,
    _rw: Module,
    _mf: Module,
}
impl Drop for Platform {
    fn drop(&mut self) {
        unsafe {
            let _ = (self.shutdown)();
        }
    }
}
impl Platform {
    fn start() -> Result<Self> {
        // SAFETY: the function signatures mirror mfapi.h and mfreadwrite.h.
        // All derived interfaces are local to the writer and drop before us.
        unsafe {
            let mf = Module(
                LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
                    .context("Media Foundation (mfplat.dll)")?,
            );
            let rw = Module(
                LoadLibraryExW(w!("mfreadwrite.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
                    .context("Media Foundation (mfreadwrite.dll)")?,
            );
            macro_rules! bind {
                ($module:expr,$name:literal,$ty:ty) => {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(
                        GetProcAddress($module.0, s!($name)).context($name)?,
                    )
                };
            }
            let start = bind!(mf, "MFStartup", Startup);
            let shutdown = bind!(mf, "MFShutdown", Shutdown);
            let media_type = bind!(mf, "MFCreateMediaType", NewObject<IMFMediaType>);
            let sample = bind!(mf, "MFCreateSample", NewObject<IMFSample>);
            let buffer = bind!(mf, "MFCreateMemoryBuffer", NewBuffer);
            let sink = bind!(rw, "MFCreateSinkWriterFromURL", NewSink);
            start(MF_VERSION, MFSTARTUP_FULL)
                .ok()
                .context("MFStartup")?;
            Ok(Self {
                shutdown,
                media_type,
                sample,
                buffer,
                sink,
                _rw: rw,
                _mf: mf,
            })
        }
    }

    fn video(&self, subtype: &GUID, w: u32, h: u32, fps: u32) -> Result<IMFMediaType> {
        let pair = |hi: u32, lo: u32| (hi as u64) << 32 | lo as u64;
        unsafe {
            let mut media = None;
            (self.media_type)(&mut media).ok()?;
            let m = media.context("MFCreateMediaType")?;
            m.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            m.SetGUID(&MF_MT_SUBTYPE, subtype)?;
            m.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            m.SetUINT64(&MF_MT_FRAME_SIZE, pair(w, h))?;
            m.SetUINT64(&MF_MT_FRAME_RATE, pair(fps, 1))?;
            m.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
            Ok(m)
        }
    }
    fn frame(
        &self,
        size: u32,
        time: i64,
        duration: i64,
        fill: impl FnOnce(&mut [u8]),
    ) -> Result<IMFSample> {
        unsafe {
            let mut buf = None;
            (self.buffer)(size, &mut buf).ok()?;
            let buf = buf.context("MFCreateMemoryBuffer")?;
            let mut ptr = null_mut();
            let mut capacity = 0;
            buf.Lock(&mut ptr, Some(&mut capacity), None)?;
            if ptr.is_null() || capacity < size {
                buf.Unlock()?;
                anyhow::bail!("record: invalid MF buffer");
            }
            // SAFETY: the locked allocation has at least 'size' bytes.
            fill(std::slice::from_raw_parts_mut(ptr, size as usize));
            buf.Unlock()?;
            buf.SetCurrentLength(size)?;
            let mut sample = None;
            (self.sample)(&mut sample).ok()?;
            let sample = sample.context("MFCreateSample")?;
            sample.AddBuffer(&buf)?;
            sample.SetSampleTime(time)?;
            sample.SetSampleDuration(duration)?;
            Ok(sample)
        }
    }
}

fn rgb32(img: &RgbaImage, w: u32, h: u32, dst: &mut [u8]) {
    // Crop at the right and bottom edges before reversing scanlines.
    let rows = img
        .chunks_exact(img.width() as usize * 4)
        .take(h as usize)
        .rev();
    for (src, line) in rows.zip(dst.chunks_exact_mut(w as usize * 4)) {
        for (p, q) in src
            .as_chunks::<4>()
            .0
            .iter()
            .zip(line.as_chunks_mut::<4>().0)
        {
            *q = [p[2], p[1], p[0], 255];
        }
    }
}

pub(super) fn export(c: &Clip, target: &Path, cancel: &Cancel) -> Result<()> {
    std::thread::scope(|s| {
        std::thread::Builder::new()
            .name("pinpix-mf".into())
            .spawn_scoped(s, || {
                let mut reader = Reader::default();
                encode_checked(
                    target,
                    c.len(),
                    c.fps(),
                    cancel,
                    |i| c.repeated(i),
                    |i, dst| reader.read(c, i, dst),
                )
            })?
            .join()
            .map_err(|_| anyhow::anyhow!("record: MP4 thread failed"))?
    })
}

#[cfg(test)]
fn encode(
    target: &Path,
    count: usize,
    fps: u32,
    read: impl FnMut(usize, &mut RgbaImage) -> Result<()>,
) -> Result<()> {
    encode_checked(target, count, fps, &Cancel::default(), |_| false, read)
}
fn encode_checked(
    target: &Path,
    count: usize,
    fps: u32,
    cancel: &Cancel,
    repeated: impl Fn(usize) -> bool,
    read: impl FnMut(usize, &mut RgbaImage) -> Result<()>,
) -> Result<()> {
    encode_stream(
        target,
        count,
        fps,
        cancel,
        repeated,
        |w, h| {
            if w as u64 * (h as u64) < 1280 * 720 {
                return None;
            }
            let available = std::thread::available_parallelism().map_or(4, |n| n.get());
            Some(available.min(4) as u32)
        },
        read,
    )
}

fn encode_stream(
    target: &Path,
    count: usize,
    fps: u32,
    cancel: &Cancel,
    repeated: impl Fn(usize) -> bool,
    workers: impl FnOnce(u32, u32) -> Option<u32>,
    mut read: impl FnMut(usize, &mut RgbaImage) -> Result<()>,
) -> Result<()> {
    ensure!(count > 0, "record: no frames to encode");
    let fps = if fps == 0 { 15 } else { fps };
    let mut img = RgbaImage::new(0, 0);
    cancel.check()?;
    read(0, &mut img)?;
    ensure!(!img.is_empty(), "record: empty first frame");
    let (width, height) = img.dimensions();
    let (w, h) = (width & !1, height & !1);
    ensure!(
        w >= 16 && h >= 16,
        "record: frame too small ({width}x{height}) for H.264"
    );
    ensure!(
        w as u64 * h as u64 <= u32::MAX as u64 / 4 && fps <= 10_000_000,
        "record: invalid MP4 format"
    );
    let path = tempfile::Builder::new()
        .prefix(".pinpix-")
        .suffix(".mp4")
        .tempfile_in(super::animation::parent(target))?
        .into_temp_path();
    let url = HSTRING::from(path.as_os_str());
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .context("CoInitializeEx")?;
        let _com = Apartment;
        let mf = Platform::start()?;
        let mut sink = None;
        (mf.sink)(PCWSTR(url.as_ptr()), null(), null(), &mut sink)
            .ok()
            .context("MFCreateSinkWriterFromURL")?;
        let writer = sink.context("MFCreateSinkWriterFromURL")?;
        let out = mf.video(&MFVideoFormat_H264, w, h, fps)?;
        let bitrate = (w as u64 * h as u64 * fps as u64 / 3).max(1_500_000);
        out.SetUINT32(&MF_MT_AVG_BITRATE, u32::try_from(bitrate)?)?;
        let stream = writer.AddStream(&out).context("IMFSinkWriter::AddStream")?;
        let input = mf.video(&MFVideoFormat_RGB32, w, h, fps)?;
        // SetInputMediaType accepts an IMFAttributes store for the encoder.
        // IMFMediaType inherits that store. Keep the Windows default for
        // codecs that reject the optional worker hint.
        let configured = workers(w, h).and_then(|threads| {
            let mut parameters = None;
            (mf.media_type)(&mut parameters).ok().ok()?;
            let parameters = parameters?;
            parameters
                .SetUINT32(&CODECAPI_AVEncNumWorkerThreads, threads)
                .ok()?;
            writer.SetInputMediaType(stream, &input, &parameters).ok()
        });
        if configured.is_none() {
            writer
                .SetInputMediaType(stream, &input, None)
                .context("IMFSinkWriter::SetInputMediaType")?;
        }
        writer
            .BeginWriting()
            .context("IMFSinkWriter::BeginWriting")?;
        let duration = 10_000_000 / fps as i64;
        let size = w * h * 4;
        let mut cached = false;
        for i in 0..count {
            cancel.check()?;
            if i != 0 && !cached {
                read(i, &mut img)?;
                ensure!(
                    img.width() >= w && img.height() >= h,
                    "record: invalid video frame"
                );
            }
            let cache_next = i + 1 < count && repeated(i + 1);
            let sample = mf.frame(size, i as i64 * duration, duration, |dst| {
                if cached {
                    dst.copy_from_slice(&img.as_raw()[..dst.len()]);
                } else {
                    rgb32(&img, w, h, dst);
                    if cache_next {
                        // Reader overwrites the entire image on the next distinct
                        // frame. Use its storage until then, never a queued sample.
                        img.as_mut()[..dst.len()].copy_from_slice(dst);
                    }
                }
            })?;
            cached = cache_next;
            writer
                .WriteSample(stream, &sample)
                .context("IMFSinkWriter::WriteSample")?;
            #[cfg(all(test, feature = "performance-test"))]
            if count >= 300 && ((i + 1).is_multiple_of(10) || i == 0) {
                pressure::inspect(&writer, stream);
            }
        }
        cancel.check()?;
        writer.Finalize().context("IMFSinkWriter::Finalize")?;
    }
    std::fs::OpenOptions::new()
        .write(true)
        .open(&path)?
        .sync_all()?;
    cancel.check()?;
    path.persist(target).map_err(|e| e.error)?;
    Ok(())
}

#[cfg(test)]
mod checks;

#[cfg(test)]
#[test]
fn cancellation_during_final_read_does_not_replace_an_existing_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("kept.mp4");
    std::fs::write(&path, b"keep").unwrap();
    let stop = Cancel::default();
    let result = encode_checked(
        &path,
        2,
        15,
        &stop,
        |_| false,
        |i, output| {
            *output = RgbaImage::new(160, 96);
            if i == 1 {
                stop.cancel()
            }
            Ok(())
        },
    );
    assert_eq!(result.unwrap_err().to_string(), "cancelled");
    assert_eq!(std::fs::read(&path).unwrap(), b"keep");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}
