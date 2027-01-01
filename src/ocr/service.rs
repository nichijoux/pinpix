//! One worker owns the optional runtime and both models. The queue carries
//! weak images so cancelling a queued pin releases its pixels immediately.
use super::{Recognition, models, paddle, system};
use crate::task::Cancel;
use anyhow::{Result, ensure};
use image::RgbaImage;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock, Weak,
        mpsc::{self, RecvTimeoutError, Sender},
    },
    thread::{self, JoinHandle},
    time::Duration,
};
use tokio::sync::{Semaphore, oneshot};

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
enum Request {
    Run(
        Weak<RgbaImage>,
        Cancel,
        oneshot::Sender<Result<Recognition>>,
    ),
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
                    let request = if sessions.is_some() {
                        rx.recv_timeout(idle)
                    } else {
                        rx.recv().map_err(RecvTimeoutError::from)
                    };
                    match request {
                        Ok(Request::Run(img, stop, reply)) => {
                            let result = (|| {
                                stop.check()?;
                                let img =
                                    img.upgrade().ok_or_else(|| anyhow::anyhow!("cancelled"))?;
                                ensure!(
                                    img.width() >= 2 && img.height() >= 2,
                                    "图像为空或尺寸过小"
                                );
                                let engine = match &sessions {
                                    Some(engine) => engine,
                                    None => sessions.insert(paddle::Engine::load(&dir)?),
                                };
                                engine.recognize(&img, &stop)
                            })();
                            let _ = reply.send(result);
                        }
                        Ok(Request::Release { remove, done }) => {
                            sessions = None;
                            let result = if remove {
                                models::remove(&dir).map_err(Into::into)
                            } else {
                                Ok(())
                            };
                            let _ = done.send(result);
                        }
                        Err(RecvTimeoutError::Timeout) => sessions = None,
                        Ok(Request::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
            })?;
        Ok(Self {
            tx,
            thread: Some(thread),
        })
    }
}

#[derive(Clone)]
pub struct Service(Arc<State>);
struct State {
    dir: PathBuf,
    worker: OnceLock<Worker>,
    pins: Semaphore,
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
            pins: Semaphore::new(2),
        }))
    }
    pub fn path(&self) -> &Path {
        &self.0.dir
    }
    fn send(&self, request: Request) -> Result<()> {
        let worker = match self.0.worker.get() {
            Some(worker) => worker,
            None => {
                let worker = Worker::start(self.0.dir.clone(), self.0.idle)?;
                self.0.worker.get_or_init(|| worker)
            }
        };
        worker
            .tx
            .send(request)
            .map_err(|_| anyhow::anyhow!("OCR worker stopped"))
    }
    fn reset(&self, remove: bool) -> Result<()> {
        if !remove && self.0.worker.get().is_none() {
            return Ok(());
        }
        let (done, rx) = mpsc::channel();
        self.send(Request::Release { remove, done })?;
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
        let (tx, rx) = oneshot::channel();
        self.send(Request::Run(Arc::downgrade(img), stop.clone(), tx))?;
        stop.block_on(rx)?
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
        let _permit = stop.block_on(self.0.pins.acquire())?;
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
        let first = stop.block_on(service.0.pins.acquire()).unwrap();
        let second = stop.block_on(service.0.pins.acquire()).unwrap();
        let (tx, rx) = mpsc::channel();
        let pending = stop.clone();
        let queue = service.clone();
        let task = thread::spawn(move || {
            tx.send(pending.block_on(queue.0.pins.acquire()).is_err())
                .unwrap();
        });
        assert!(matches!(
            rx.recv_timeout(Duration::from_millis(40)),
            Err(RecvTimeoutError::Timeout)
        ));
        stop.cancel();
        assert!(rx.recv_timeout(Duration::from_secs(2)).unwrap());
        task.join().unwrap();
        drop((first, second));
        assert_eq!(service.0.pins.available_permits(), 2);
        assert!(stop.block_on(service.0.pins.acquire()).is_err());
        assert_eq!(service.0.pins.available_permits(), 2);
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
