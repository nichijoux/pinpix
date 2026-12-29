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

use std::{
    collections::HashMap,
    sync::{Condvar, Mutex},
};

#[derive(Default)]
struct Active {
    closing: bool,
    next: usize,
    tokens: HashMap<usize, Cancel>,
}
#[derive(Default)]
struct Group {
    active: Mutex<Active>,
    drained: Condvar,
}
/// A lease covers just the background work. UI callbacks must never hold
/// a lease while waiting for the main thread, which may be shutting down.
#[derive(Default, Clone)]
pub struct Jobs(Arc<Group>);

#[must_use]
pub struct Lease {
    group: Arc<Group>,
    id: usize,
}
impl Drop for Lease {
    fn drop(&mut self) {
        let mut active = self.group.active.lock().unwrap();
        active.tokens.remove(&self.id);
        if active.tokens.is_empty() {
            self.group.drained.notify_all();
        }
    }
}
impl Jobs {
    pub fn start(&self, token: Cancel) -> Lease {
        let mut active = self.0.active.lock().unwrap();
        if active.closing {
            token.cancel();
        }
        let id = active.next;
        active.next += 1;
        active.tokens.insert(id, token);
        Lease {
            group: self.0.clone(),
            id,
        }
    }
    pub fn close(&self) {
        let mut active = self.0.active.lock().unwrap();
        active.closing = true;
        for token in active.tokens.values() {
            token.cancel();
        }
    }
    pub fn idle(&self) -> bool {
        self.0.active.lock().unwrap().tokens.is_empty()
    }
    /// Called outside GPUI's short quit-handler timeout. The instance lock
    /// stays held while partial files and native worker resources are released.
    pub fn wait(&self) {
        let active = self.0.active.lock().unwrap();
        drop(
            self.0
                .drained
                .wait_while(active, |a| !a.tokens.is_empty())
                .unwrap(),
        );
    }
}
