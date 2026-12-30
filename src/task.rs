//! A cheap cooperative cancellation flag for work that can outlive a window.
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicBool, Ordering},
};
#[derive(Default)]
struct Cancellation {
    stopped: AtomicBool,
    guard: Mutex<()>,
    changed: Condvar,
}
#[derive(Clone, Default)]
pub struct Cancel(Arc<Cancellation>);
impl Cancel {
    pub fn cancel(&self) {
        self.0.stopped.store(true, Ordering::Release);
        self.wake();
    }
    pub fn stopped(&self) -> bool {
        self.0.stopped.load(Ordering::Acquire)
    }
    pub fn check(&self) -> anyhow::Result<()> {
        anyhow::ensure!(!self.stopped(), "cancelled");
        Ok(())
    }
    pub fn wait(&self, d: std::time::Duration) -> anyhow::Result<()> {
        self.wait_until(d, || false);
        self.check()
    }
    // The same waiter can be released by a native completion or cancellation.
    // Take the guard before notifying to avoid missing a wake between the
    // predicate check and the start of the wait.
    pub(crate) fn wake(&self) {
        let _guard = self.0.guard.lock().unwrap();
        self.0.changed.notify_all();
    }
    pub(crate) fn wait_until(&self, d: std::time::Duration, ready: impl Fn() -> bool) -> bool {
        let guard = self.0.guard.lock().unwrap();
        let (_guard, _) = self
            .0
            .changed
            .wait_timeout_while(guard, d, |_| !self.stopped() && !ready())
            .unwrap();
        ready()
    }
}

use std::collections::HashMap;

#[derive(Default)]
struct Active {
    closing: bool,
    next: usize,
    tokens: HashMap<usize, Cancel>,
}
struct Group {
    active: Mutex<Active>,
    drained: Condvar,
    shutdown: (async_channel::Sender<()>, async_channel::Receiver<()>),
}
impl Default for Group {
    fn default() -> Self {
        Self {
            active: Mutex::default(),
            drained: Condvar::new(),
            shutdown: async_channel::bounded(1),
        }
    }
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
        drop(active);
        self.0.shutdown.0.close();
    }
    pub(crate) async fn closing(&self) {
        let _ = self.0.shutdown.1.recv().await;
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
