use anyhow::Result;
use image::{Rgba, RgbaImage};
use pinpix::{
    geometry::{Rect, rect},
    record::{Options, Recorder, Source},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::SeqCst},
        mpsc,
    },
    thread,
    time::Duration,
};
use tempfile::tempdir;

#[derive(Default)]
struct Trace {
    tries: AtomicUsize,
    drops: AtomicUsize,
}
struct Frames {
    events: Arc<Trace>,
    miss_first: bool,
    end_bad: bool,
    gate: Option<(mpsc::SyncSender<()>, mpsc::Receiver<()>)>,
}
impl Frames {
    fn new(events: Arc<Trace>) -> Self {
        Self {
            events,
            miss_first: false,
            end_bad: false,
            gate: None,
        }
    }
}
impl Drop for Frames {
    fn drop(&mut self) {
        self.events.drops.fetch_add(1, SeqCst);
    }
}
impl Source for Frames {
    fn read(&mut self, out: &mut RgbaImage) -> Result<()> {
        let n = self.events.tries.fetch_add(1, SeqCst) + 1;
        if let Some((start, finish)) = self.gate.take() {
            start.send(())?;
            finish.recv_timeout(Duration::from_secs(5))?
        }
        if n == 1 && self.miss_first {
            anyhow::bail!("temporary capture failure")
        }
        let w = if n == 3 && self.end_bad { 15 } else { 16 };
        *out = RgbaImage::from_fn(w, 16, |x, y| {
            Rgba([
                (x + n as u32) as u8,
                (y * 3) as u8,
                (x * y + n as u32) as u8,
                255,
            ])
        });
        Ok(())
    }
}
fn options() -> Options {
    Options {
        region: rect(16, 16, 0, 0),
        fps: 30,
        max_frames: 3,
        ..Default::default()
    }
}
fn await_stop(r: &Recorder) {
    let start = std::time::Instant::now();
    while r.done.is_empty() && !r.done.is_closed() {
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(4));
    }
}
#[test]
fn pause_auto_stop_and_layout_check() {
    let dir = tempdir().unwrap();
    let trace = Arc::new(Trace::default());
    let log = trace.clone();
    let recorder = Recorder::start(options(), dir.path().into(), move |r| {
        assert_eq!(r, rect(0, 0, 16, 16));
        Ok(Frames::new(log))
    })
    .unwrap();
    assert!(recorder.toggle_pause());
    thread::sleep(Duration::from_millis(150));
    assert!(recorder.status().paused);
    assert!(recorder.status().count <= 1);
    assert!(recorder.done.is_empty());
    assert!(!recorder.toggle_pause());
    await_stop(&recorder);
    assert_eq!(trace.drops.load(SeqCst), 1);
    assert_eq!(trace.tries.load(SeqCst), 3);
    let got = recorder.stop().unwrap();
    assert!(got.error.is_none());
    assert_eq!(got.clip.duration(), Duration::from_millis(100));
    assert_eq!(got.clip.len(), 3);
    for i in 0..3 {
        assert_eq!(
            got.clip.frame(i).unwrap()[(0, 0)].0,
            [i as u8 + 1, 0, i as u8 + 1, 255]
        )
    }
    assert!(recorder.stop().is_none());
}
#[test]
fn simultaneous_stop_awaits_inflight() {
    let dir = tempdir().unwrap();
    let (entered, ready) = mpsc::sync_channel(0);
    let (release, hold) = mpsc::channel();
    let trace = Arc::new(Trace::default());
    let log = trace.clone();
    let r = Recorder::start(options(), dir.path().into(), move |_| {
        let mut f = Frames::new(log);
        f.gate = Some((entered, hold));
        Ok(f)
    })
    .unwrap();
    ready.recv_timeout(Duration::from_secs(5)).unwrap();
    thread::scope(|scope| {
        let a = scope.spawn(|| r.stop());
        let b = scope.spawn(|| r.stop());
        // The second caller can return immediately, but the first must wait.
        let now = std::time::Instant::now();
        while !a.is_finished() && !b.is_finished() {
            assert!(now.elapsed() < Duration::from_secs(5));
            thread::yield_now()
        }
        assert!(!a.is_finished() || !b.is_finished());
        assert_eq!(trace.drops.load(SeqCst), 0);
        release.send(()).unwrap();
        let outcomes: Vec<_> = [a.join().unwrap(), b.join().unwrap()]
            .into_iter()
            .flatten()
            .collect();
        assert_eq!(outcomes.len(), 1);
        assert_eq!(outcomes[0].clip.len(), 1);
        assert!(outcomes[0].error.is_none());
    });
    assert_eq!(trace.drops.load(SeqCst), 1);
}
#[test]
fn transient_misses_and_intact_prefix() {
    let dir = tempdir().unwrap();
    for bad in [false, true] {
        let trace = Arc::new(Trace::default());
        let log = trace.clone();
        let r = Recorder::start(
            Options {
                fps: 55,
                max_frames: 2,
                ..options()
            },
            dir.path().into(),
            move |_| {
                let mut f = Frames::new(log);
                f.miss_first = true;
                f.end_bad = bad;
                Ok(f)
            },
        )
        .unwrap();
        await_stop(&r);
        let result = r.stop().unwrap();
        let n = if bad { 1 } else { 2 };
        assert_eq!(trace.tries.load(SeqCst), 3);
        assert_eq!(trace.drops.load(SeqCst), 1);
        assert_eq!(r.status().missed, 1);
        assert_eq!(result.clip.len(), n);
        assert_eq!(result.clip.fps(), 30);
        assert_eq!(r.status().count, n);
        assert_eq!(r.status().elapsed, Duration::from_secs(n as u64) / 30);
        assert_eq!(result.clip.duration(), r.status().elapsed);
        assert_eq!(result.error.is_some(), bad);
        if let Some(e) = result.error {
            assert!(e.to_string().contains("unexpected captured frame layout"))
        }
        for i in 0..n {
            assert_eq!(result.clip.frame(i).unwrap()[(0, 0)][0], i as u8 + 2)
        }
        assert!(r.stop().is_none())
    }
}
#[test]
fn options_checked_before_open_and_zero_ticks() {
    let dir = tempdir().unwrap();
    for r in [
        Rect::default(),
        rect(0, 0, 0, 200),
        rect(0, 0, 1 << 20, 1 << 20),
    ] {
        let got = Recorder::start(
            Options {
                region: r,
                ..Default::default()
            },
            dir.path().into(),
            |_| -> Result<Frames> { panic!("opened invalid region") },
        );
        assert!(got.err().unwrap().to_string().contains("invalid region"));
    }
    for (fps, want) in [(0, 15), (7, 7), (80, 30)] {
        let trace = Arc::new(Trace::default());
        let log = trace.clone();
        let r = Recorder::start(
            Options {
                fps,
                max_frames: 0,
                ..options()
            },
            dir.path().into(),
            move |_| Ok(Frames::new(log)),
        )
        .unwrap();
        let out = r.stop().unwrap();
        assert!(out.clip.is_empty() && out.error.is_none());
        assert_eq!(out.clip.fps(), want);
        assert_eq!(r.options().max_frames, want as usize * 120);
        assert_eq!(trace.drops.load(SeqCst), 1);
    }
    let failure = Recorder::start(options(), dir.path().into(), |_| -> Result<Frames> {
        anyhow::bail!("no display")
    });
    assert_eq!(failure.err().unwrap().to_string(), "no display");
}
