//! The scrolling worker owns the GDI source, scratch frame and stitched page.
//! UI commands interrupt both the sample interval and the post-wheel delay.
use crate::{
    geometry::{Pt, Rect},
    native::{capture::Grabber, input},
    stitch::{Direction, Stitcher},
};
use anyhow::Result;
use image::RgbaImage;
use std::{
    sync::{
        Arc,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Auto,
    Axis,
    ReverseCrop,
    Top,
    Bottom,
    Pin,
    Copy,
    Cancel,
}
#[derive(Clone, Default)]
pub struct Status {
    pub auto: bool,
    pub crop: bool,
    pub direction: Direction,
    pub top: i32,
    pub bottom: i32,
    pub size: (usize, usize),
    pub preview: Option<Arc<RgbaImage>>,
}
pub enum Event {
    Update(Status),
    Finished { pin: bool, image: Option<RgbaImage> },
    Failed(String),
    Closed,
}
pub trait Source {
    fn activate(&mut self) {}
    fn read(&mut self, out: &mut RgbaImage) -> Result<()>;
    fn escape(&self) -> bool {
        false
    }
    fn scroll(&mut self, horizontal: bool, simulate: bool);
}
struct Screen {
    grab: Grabber,
    center: Pt,
}
impl Source for Screen {
    fn activate(&mut self) {
        input::activate(self.center)
    }
    fn read(&mut self, out: &mut RgbaImage) -> Result<()> {
        self.grab.read(out)
    }
    fn escape(&self) -> bool {
        input::escape()
    }
    fn scroll(&mut self, horizontal: bool, simulate: bool) {
        input::wheel(self.center, horizontal, simulate);
    }
}

struct State {
    page: Stitcher,
    frame: RgbaImage,
    status: Status,
    stalls: usize,
}
impl State {
    fn new(crop: bool) -> Self {
        Self {
            page: Stitcher::new(Direction::Vertical, crop),
            frame: RgbaImage::new(0, 0),
            status: Status {
                crop,
                ..Default::default()
            },
            stalls: 0,
        }
    }
    fn refresh(&mut self, width: u32) {
        self.status.size = self.page.dimensions();
        self.status.preview = self
            .page
            .view()
            .map(|view| Arc::new(view.preview(width, 420)));
    }
    fn sample(&mut self, src: &mut impl Source, first: bool) -> bool {
        if src.read(&mut self.frame).is_ok() && self.page.add(&self.frame).changed() {
            self.stalls = 0;
            self.refresh(if first { 220 } else { 200 });
            return true;
        }
        if self.status.auto {
            self.stalls += 1;
            if self.stalls > 10 {
                self.status.auto = false;
                return true;
            }
        }
        false
    }
    fn command(&mut self, c: Command) -> Event {
        use Command::*;
        let status = &mut self.status;
        match c {
            Cancel => return Event::Closed,
            Pin | Copy => {
                let page = std::mem::take(&mut self.page);
                return Event::Finished {
                    pin: c == Pin,
                    image: page.into_result(),
                };
            }
            Auto => {
                status.auto = !status.auto;
                self.stalls = 0;
            }
            Axis => {
                status.direction = match status.direction {
                    Direction::Vertical => Direction::Horizontal,
                    Direction::Horizontal => Direction::Vertical,
                };
                self.page = Stitcher::new(status.direction, status.crop);
                status.top = 0;
                status.bottom = 0;
                self.stalls = 0;
                self.refresh(200);
            }
            ReverseCrop => {
                status.crop = !status.crop;
                self.page.set_auto_crop(status.crop);
            }
            Top | Bottom => {
                if c == Top {
                    status.top = status.top.saturating_add(24)
                } else {
                    status.bottom = status.bottom.saturating_add(24)
                }
                self.page.set_manual_crop(status.top, status.bottom);
                self.refresh(200)
            }
        }
        Event::Update(self.status.clone())
    }
}

const TICK: Duration = Duration::from_millis(140);
const SETTLE: Duration = Duration::from_millis(60);
fn run(
    mut source: impl Source,
    crop: bool,
    cmds: Receiver<Command>,
    output: &async_channel::Sender<Event>,
    tick: Duration,
    settle: Duration,
) {
    let mut state = State::new(crop);
    state.sample(&mut source, true);
    source.activate();
    if output
        .force_send(Event::Update(state.status.clone()))
        .is_err()
    {
        return;
    }
    let mut next = Instant::now() + tick;
    let mut pending = None;
    loop {
        let deadline = pending.unwrap_or(next);
        match cmds.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(cmd) => {
                let event = state.command(cmd);
                let done = !matches!(event, Event::Update(_));
                if output.force_send(event).is_err() || done {
                    return;
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                if source.escape() {
                    let _ = output.force_send(Event::Closed);
                    return;
                }
                if pending.take().is_none() {
                    next += tick;
                    if next <= Instant::now() {
                        next = Instant::now() + tick
                    }
                    if state.status.auto {
                        source.scroll(
                            state.status.direction == Direction::Horizontal,
                            state.stalls >= 2,
                        );
                        pending = Some(Instant::now() + settle);
                        continue;
                    }
                }
                if state.sample(&mut source, false)
                    && output
                        .force_send(Event::Update(state.status.clone()))
                        .is_err()
                {
                    return;
                }
            }
        }
    }
}
pub struct Runner {
    cmd: Sender<Command>,
    thread: Option<JoinHandle<()>>,
}
pub type Events = async_channel::Receiver<Event>;
impl Runner {
    pub fn screen(area: Rect, crop: bool) -> Result<(Self, Events)> {
        Self::start(crop, move || {
            Ok(Screen {
                grab: Grabber::new(area)?,
                center: area.center(),
            })
        })
    }
    pub fn start<S: Source + 'static>(
        crop: bool,
        open: impl FnOnce() -> Result<S> + Send + 'static,
    ) -> Result<(Self, Events)> {
        Self::spawn(crop, open, TICK, SETTLE)
    }
    fn spawn<S: Source + 'static>(
        crop: bool,
        open: impl FnOnce() -> Result<S> + Send + 'static,
        tick: Duration,
        settle: Duration,
    ) -> Result<(Self, Events)> {
        let (tx, rx) = mpsc::channel();
        let (events, reader) = async_channel::bounded(2);
        let thread =
            thread::Builder::new()
                .name("pinpix-scroll".into())
                .spawn(move || match open() {
                    Ok(source) => run(source, crop, rx, &events, tick, settle),
                    Err(e) => {
                        let _ = events.force_send(Event::Failed(e.to_string()));
                    }
                })?;
        Ok((
            Self {
                cmd: tx,
                thread: Some(thread),
            },
            reader,
        ))
    }
    pub fn send(&self, c: Command) {
        let _ = self.cmd.send(c);
    }
}
impl Drop for Runner {
    fn drop(&mut self) {
        self.send(Command::Cancel);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod checks;
