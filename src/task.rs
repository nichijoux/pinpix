//! A cheap cooperative cancellation flag for work that can outlive a window.
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
#[derive(Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);
impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release)
    }
    pub fn stopped(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
    pub fn check(&self) -> anyhow::Result<()> {
        anyhow::ensure!(!self.stopped(), "cancelled");
        Ok(())
    }
    pub fn wait(&self, d: std::time::Duration) -> anyhow::Result<()> {
        use std::time::{Duration, Instant};
        let until = Instant::now() + d;
        loop {
            self.check()?;
            let Some(rem) = until.checked_duration_since(Instant::now()) else {
                return Ok(());
            };
            std::thread::sleep(rem.min(Duration::from_millis(20)))
        }
    }
}
