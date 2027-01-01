use super::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
#[derive(Default)]
struct Metrics {
    reads: AtomicUsize,
    wheels: AtomicUsize,
    closed: AtomicBool,
    escape: AtomicBool,
}
struct Fixture(Arc<Metrics>);
impl Drop for Fixture {
    fn drop(&mut self) {
        self.0.closed.store(true, SeqCst)
    }
}
impl Source for Fixture {
    fn read(&mut self, frame: &mut RgbaImage) -> Result<()> {
        self.0.reads.fetch_add(1, SeqCst);
        *frame = RgbaImage::new(400, 200);
        Ok(())
    }
    fn escape(&self) -> bool {
        self.0.escape.load(SeqCst)
    }
    fn scroll(&mut self, _: bool, _: bool) {
        self.0.wheels.fetch_add(1, SeqCst);
    }
}
fn take(rx: &Events) -> Event {
    let start = Instant::now();
    loop {
        if let Ok(e) = rx.try_recv() {
            return e;
        }
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "missing scrolling event"
        );
        thread::sleep(Duration::from_millis(2));
    }
}
fn status(rx: &Events) -> Status {
    match take(rx) {
        Event::Update(s) => s,
        _ => panic!("expected status"),
    }
}
#[test]
fn controls_and_reset() {
    let metrics = Arc::new(Metrics::default());
    let open = metrics.clone();
    let (session, rx) = Runner::spawn(
        true,
        move || Ok(Fixture(open)),
        Duration::from_secs(120),
        SETTLE,
    )
    .unwrap();
    assert_eq!(status(&rx).size, (400, 200));
    let send = |cmd| {
        session.send(cmd);
        status(&rx)
    };
    assert!(send(Command::Auto).auto);
    assert!(!send(Command::Auto).auto);
    assert!(!send(Command::ReverseCrop).crop);
    assert_eq!(send(Command::Top).size, (400, 176));
    let s = send(Command::Bottom);
    assert_eq!(s.size, (400, 152));
    assert_eq!((s.top, s.bottom), (24, 24));
    assert!(s.preview.is_some());
    let s = send(Command::Axis);
    assert_eq!(s.direction, Direction::Horizontal);
    assert_eq!((s.top, s.bottom), (0, 0));
    assert!(s.preview.is_none());
    assert_eq!(s.size, (0, 0));
    assert_eq!(send(Command::Axis).direction, Direction::Vertical);
    session.send(Command::Cancel);
    session.send(Command::Cancel);
    assert!(matches!(take(&rx), Event::Closed));
    drop(session);
    assert!(metrics.closed.load(SeqCst));
    assert_eq!(metrics.reads.load(SeqCst), 1);
    assert_eq!(metrics.wheels.load(SeqCst), 0);
}
#[test]
fn auto_restart_after_stalling_gets_a_fresh_retry_budget() {
    let mut state = State::new(true);
    let mut src = Fixture(Arc::default());
    assert!(state.sample(&mut src, true));
    for _ in 0..2 {
        state.command(Command::Auto);
        for _ in 0..10 {
            assert!(!state.sample(&mut src, false));
            assert!(state.status.auto);
        }
        assert!(state.sample(&mut src, false));
        assert!(!state.status.auto);
    }
}
#[test]
fn cancel_interrupts_wheel_wait_and_escape_closes() {
    for escape in [true, false] {
        let metrics = Arc::new(Metrics::default());
        metrics.escape.store(escape, SeqCst);
        let open = metrics.clone();
        let (session, rx) = Runner::spawn(
            true,
            move || Ok(Fixture(open)),
            Duration::from_millis(30),
            Duration::from_secs(30),
        )
        .unwrap();
        assert_eq!(status(&rx).size, (400, 200));
        if !escape {
            session.send(Command::Auto);
            assert!(status(&rx).auto);
            let deadline = Instant::now() + Duration::from_secs(4);
            while metrics.wheels.load(SeqCst) == 0 {
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(2))
            }
            session.send(Command::Cancel);
        }
        assert!(matches!(take(&rx), Event::Closed));
        drop(session);
        assert!(metrics.closed.load(SeqCst));
        assert_eq!(metrics.reads.load(SeqCst), 1);
        assert_eq!(metrics.wheels.load(SeqCst), usize::from(!escape));
    }
    let (worker, rx) = Runner::start(true, || -> Result<Fixture> {
        anyhow::bail!("failed capture")
    })
    .unwrap();
    assert!(matches!(take(&rx),Event::Failed(s) if s=="failed capture"));
    drop(worker);
}
