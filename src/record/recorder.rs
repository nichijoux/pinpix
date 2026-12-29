use super::{Cache, Clip, Input, clip, inputs::Hints};
use crate::{
    geometry::Rect,
    native::{capture::Grabber, input},
};
use anyhow::{Result, ensure};
use image::RgbaImage;
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{
            AtomicBool, AtomicUsize,
            Ordering::{AcqRel, Acquire, Release},
        },
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
#[derive(Clone, Copy, Default, Debug)]
pub struct Options {
    pub region: Rect,
    pub fps: i32,
    pub show_inputs: bool,
    pub show_cursor: bool,
    pub max_frames: usize,
}
impl Options {
    pub fn normalized(mut self) -> Result<Self> {
        self.region = Rect::between(self.region.start(), self.region.end());
        let (w, h) = (self.region.w() as u64, self.region.h() as u64);
        ensure!(
            w > 0 && h > 0 && w * h < (1 << 30),
            "record: invalid region {:?}",
            self.region
        );
        self.fps = if self.fps <= 0 { 15 } else { self.fps.min(30) };
        if self.max_frames == 0 {
            self.max_frames = self.fps as usize * 120
        }
        Ok(self)
    }
}
pub trait Source {
    fn read(&mut self, out: &mut RgbaImage) -> Result<()>;
    fn input(&self, _hints: bool) -> Input {
        Input::default()
    }
}
impl Source for Grabber {
    fn read(&mut self, out: &mut RgbaImage) -> Result<()> {
        Grabber::read(self, out)
    }
    fn input(&self, hints: bool) -> Input {
        input::recording(hints)
    }
}
#[derive(Clone, Copy, Default, Debug)]
pub struct Status {
    pub paused: bool,
    pub count: usize,
    pub elapsed: Duration,
    pub missed: usize,
}
#[derive(Default)]
struct Progress {
    paused: AtomicBool,
    count: AtomicUsize,
    missed: AtomicUsize,
}

pub struct Outcome {
    pub clip: Clip,
    pub error: Option<anyhow::Error>,
}
/// The capture resource never moves between threads. The done channel is
/// signalled after closing it. Taking the join handle transfers the clip once.
pub struct Recorder {
    options: Options,
    progress: Arc<Progress>,
    stop: mpsc::Sender<()>,
    handle: Mutex<Option<JoinHandle<Outcome>>>,
    pub done: async_channel::Receiver<()>,
}
impl Recorder {
    pub fn screen(options: Options, temp: PathBuf) -> Result<Self> {
        Self::start(options, temp, Grabber::new)
    }
    pub fn start<S: Source + 'static>(
        options: Options,
        temp: PathBuf,
        open: impl FnOnce(Rect) -> Result<S> + Send + 'static,
    ) -> Result<Self> {
        let options = options.normalized()?;
        let (stop, request) = mpsc::channel();
        let (status, ready) = mpsc::channel();
        let (signal, done) = async_channel::bounded(1);
        let progress = Arc::new(Progress::default());
        let shared = progress.clone();
        let handle = thread::Builder::new()
            .name("pinpix-record".into())
            .spawn(move || {
                let mut source = match open(options.region) {
                    Ok(src) => src,
                    Err(e) => {
                        let _ = status.send(Err(e));
                        return Outcome {
                            clip: Clip::raw(vec![], options.fps as u32),
                            error: None,
                        };
                    }
                };
                let _ = status.send(Ok(()));
                let result = capture(options, temp, &mut source, request, shared);
                drop(source);
                let _ = signal.try_send(());
                result
            })?;
        if let Err(e) = ready.recv()? {
            let _ = handle.join();
            return Err(e);
        }
        Ok(Self {
            options,
            progress,
            stop,
            done,
            handle: Mutex::new(Some(handle)),
        })
    }
    pub fn options(&self) -> Options {
        self.options
    }
    pub fn toggle_pause(&self) -> bool {
        !self.progress.paused.fetch_xor(true, AcqRel)
    }
    pub fn status(&self) -> Status {
        let count = self.progress.count.load(Acquire);
        Status {
            paused: self.progress.paused.load(Acquire),
            count,
            elapsed: clip::elapsed(count, self.options.fps as u32),
            missed: self.progress.missed.load(Acquire),
        }
    }
    pub fn request_stop(&self) {
        let _ = self.stop.send(());
    }
    pub fn stop(&self) -> Option<Outcome> {
        let handle = self.handle.lock().unwrap().take()?;
        self.request_stop();
        Some(handle.join().unwrap_or_else(|_| Outcome {
            clip: Clip::raw(vec![], self.options.fps as u32),
            error: Some(anyhow::anyhow!("recording thread failed")),
        }))
    }
}
impl Drop for Recorder {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

fn capture(
    options: Options,
    temp: PathBuf,
    source: &mut impl Source,
    request: mpsc::Receiver<()>,
    progress: Arc<Progress>,
) -> Outcome {
    let area = options.region;
    let interval = Duration::from_secs(1) / options.fps as u32;
    let mut next = Instant::now() + interval;
    let mut cache = Cache::new(temp, (area.w() as u32, area.h() as u32), options.fps as u32);
    let mut pixels = RgbaImage::new(0, 0);
    let mut hints = Hints::default();
    let mut error = None;
    loop {
        let wait = next.saturating_duration_since(Instant::now());
        if !matches!(
            request.recv_timeout(wait),
            Err(mpsc::RecvTimeoutError::Timeout)
        ) {
            break;
        }
        let now = Instant::now();
        next += interval;
        // A slow capture must not produce catch-up frames with fake timestamps.
        if next <= now {
            next = now + interval
        }
        if progress.paused.load(Acquire) {
            continue;
        }
        if source.read(&mut pixels).is_err() {
            progress.missed.fetch_add(1, Release);
            continue;
        }
        if options.show_inputs || options.show_cursor {
            let state = source.input(options.show_inputs);
            hints.paint(
                &mut pixels,
                area.start(),
                options.show_inputs,
                options.show_cursor,
                state,
                now,
            );
        }
        if let Err(e) = cache.push(&pixels) {
            error = Some(e);
            break;
        }
        progress.count.store(cache.len(), Release);
        if cache.len() >= options.max_frames {
            break;
        }
    }
    Outcome {
        clip: cache.finish(),
        error,
    }
}
