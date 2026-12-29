//! One worker owns the optional runtime and both models. The queue carries
//! weak images so cancelling a queued pin releases its pixels immediately.
use super::{Recognition, models, paddle, system};
use crate::task::Cancel;
use anyhow::{Result, ensure};
use image::RgbaImage;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex, OnceLock, Weak,
        mpsc::{self, RecvTimeoutError, Sender},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Engine {
    #[default]
    System,
    Paddle,
}
impl Engine {
    pub fn parse(s: &str) -> Self {
        if s.trim().eq_ignore_ascii_case("ppocrv6") {
            Self::Paddle
        } else {
            Self::System
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Paddle => "ppocrv6",
        }
    }
}

const IDLE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(20);
enum Request {
    Run(Weak<RgbaImage>, Cancel, Sender<Result<Recognition>>),
    Release {
        remove: bool,
        done: Sender<Result<()>>,
    },
    Stop,
}

struct Worker {
    tx: Sender<Request>,
    thread: Option<JoinHandle<()>>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.tx.send(Request::Stop);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Worker {
    fn start(dir: PathBuf, idle: Duration) -> Result<Self> {
        let (tx, rx) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("pinpix-ppocr".into())
            .spawn(move || {
                let mut sessions = None;
                loop {
                    let request = if sessions.is_none() {
                        match rx.recv() {
                            Ok(r) => r,
                            Err(_) => break,
                        }
                    } else {
                        match rx.recv_timeout(idle) {
                            Ok(r) => r,
                            Err(RecvTimeoutError::Timeout) => {
                                sessions = None;
                                continue;
                            }
                            Err(_) => break,
                        }
                    };
                    match request {
                        Request::Run(img, stop, reply) => {
                            let result = (|| {
                                stop.check()?;
                                let img =
                                    img.upgrade().ok_or_else(|| anyhow::anyhow!("cancelled"))?;
                                ensure!(
                                    img.width() >= 2 && img.height() >= 2,
                                    "图像为空或尺寸过小"
                                );
                                if sessions.is_none() {
                                    sessions = Some(paddle::Engine::load(&dir)?)
                                }
                                sessions.as_ref().unwrap().recognize(&img, &stop)
                            })();
                            let _ = reply.send(result);
                        }
                        Request::Release { remove, done } => {
                            sessions = None;
                            let result = if remove {
                                models::remove(&dir).map_err(Into::into)
                            } else {
                                Ok(())
                            };
                            let _ = done.send(result);
                        }
                        Request::Stop => break,
                    }
                }
            })?;
        Ok(Self {
            tx,
            thread: Some(thread),
        })
    }
}

#[derive(Default)]
struct Slots {
    busy: Mutex<usize>,
    changed: Condvar,
}
struct Permit<'a>(&'a Slots);
impl Slots {
    fn enter(&self, cancel: &Cancel) -> Result<Permit<'_>> {
        let mut busy = self.busy.lock().unwrap();
        while *busy >= 2 {
            cancel.check()?;
            busy = self.changed.wait_timeout(busy, POLL).unwrap().0;
        }
        cancel.check()?;
        *busy += 1;
        Ok(Permit(self))
    }
}
impl Drop for Permit<'_> {
    fn drop(&mut self) {
        *self.0.busy.lock().unwrap() -= 1;
        self.0.changed.notify_one();
    }
}

#[derive(Clone)]
pub struct Service(Arc<State>);
struct State {
    dir: PathBuf,
    worker: OnceLock<Worker>,
    pins: Slots,
    idle: Duration,
}
impl Service {
    pub fn new(dir: PathBuf) -> Self {
        Self::with_idle(dir, IDLE)
    }
    fn with_idle(dir: PathBuf, idle: Duration) -> Self {
        Self(Arc::new(State {
            dir,
            idle,
            worker: OnceLock::new(),
            pins: Slots::default(),
        }))
    }
    pub fn path(&self) -> &Path {
        &self.0.dir
    }
    fn worker(&self) -> Result<&Worker> {
        if let Some(worker) = self.0.worker.get() {
            return Ok(worker);
        }
        let worker = Worker::start(self.0.dir.clone(), self.0.idle)?;
        Ok(self.0.worker.get_or_init(|| worker))
    }
    fn reset(&self, remove: bool) -> Result<()> {
        if !remove && self.0.worker.get().is_none() {
            return Ok(());
        }
        let (done, rx) = mpsc::channel();
        self.worker()?
            .tx
            .send(Request::Release { remove, done })
            .map_err(|_| anyhow::anyhow!("OCR worker stopped"))?;
        rx.recv()?
    }
    pub fn release(&self) -> Result<()> {
        self.reset(false)
    }
    pub fn uninstall(&self) -> Result<()> {
        self.reset(true)
    }
    pub fn paddle(&self, img: &Arc<RgbaImage>, stop: &Cancel) -> Result<Recognition> {
        stop.check()?;
        let (tx, rx) = mpsc::channel();
        self.worker()?
            .tx
            .send(Request::Run(Arc::downgrade(img), stop.clone(), tx))
            .map_err(|_| anyhow::anyhow!("OCR worker stopped"))?;
        loop {
            stop.check()?;
            match rx.recv_timeout(POLL) {
                Ok(r) => return r,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(e) => return Err(e.into()),
            }
        }
    }
    pub fn recognize(
        &self,
        engine: Engine,
        img: &Arc<RgbaImage>,
        stop: &Cancel,
    ) -> Result<Recognition> {
        if engine == Engine::Paddle && models::installed(self.path()) {
            match self.paddle(img, stop) {
                Ok(r) => return Ok(r),
                Err(first) => {
                    stop.check()?;
                    log::warn!("offline recognition failed, trying Windows OCR");
                    return system(img, stop).map_err(|_| first);
                }
            }
        }
        system(img, stop)
    }
    pub fn for_pin(
        &self,
        engine: Engine,
        img: &Arc<RgbaImage>,
        stop: &Cancel,
    ) -> Result<Recognition> {
        let _permit = self.0.pins.enter(stop)?;
        self.recognize(engine, img, stop)
    }
}

#[cfg(test)]
mod checks {
    use super::*;

    #[test]
    fn missing_invalid_and_busy() {
        let root = tempfile::tempdir().unwrap();
        let service = Service::new(root.path().to_owned());
        assert_eq!(Engine::parse("  PPOCRv6 "), Engine::Paddle);
        assert_eq!(Engine::parse("other"), Engine::System);
        let stop = Cancel::default();
        for (n, msg) in [(0, "尺寸过小"), (1, "尺寸过小"), (30, "尚未下载")] {
            assert!(
                service
                    .paddle(&Arc::new(RgbaImage::new(n, 30)), &stop)
                    .unwrap_err()
                    .to_string()
                    .contains(msg)
            )
        }
        service.release().unwrap();
        service.release().unwrap();
        let first = service.0.pins.enter(&stop).unwrap();
        let second = service.0.pins.enter(&stop).unwrap();
        let (tx, rx) = mpsc::channel();
        let pending = stop.clone();
        let queue = service.clone();
        let task = thread::spawn(move || {
            tx.send(queue.0.pins.enter(&pending).is_err()).unwrap();
        });
        assert!(matches!(
            rx.recv_timeout(POLL * 2),
            Err(RecvTimeoutError::Timeout)
        ));
        stop.cancel();
        assert!(rx.recv_timeout(Duration::from_secs(2)).unwrap());
        task.join().unwrap();
        drop((first, second));
        assert_eq!(*service.0.pins.busy.lock().unwrap(), 0);
    }

    #[cfg(feature = "winrt-test")]
    #[test]
    fn system_fallback_on_invalid_model() {
        let root = tempfile::tempdir().unwrap();
        let service = Service::new(root.path().to_owned());
        let sample = Arc::new(
            image::load_from_memory(include_bytes!("../../testdata/behavior/ocr-zh-en.png"))
                .unwrap()
                .to_rgba8(),
        );
        for file in [models::DET, models::REC, models::DLL] {
            std::fs::write(root.path().join(file), [42; 1050]).unwrap()
        }
        let result = service
            .recognize(Engine::Paddle, &sample, &Cancel::default())
            .unwrap();
        assert_eq!(result.lines, ["截图测试 2026", "PinPix 12345"]);
        let err = service
            .recognize(
                Engine::Paddle,
                &Arc::new(RgbaImage::new(0, 0)),
                &Cancel::default(),
            )
            .unwrap_err();
        assert!(err.to_string().contains("尺寸过小"));
        service.uninstall().unwrap();
        assert_eq!(models::usage(root.path()), 0);
    }
}
