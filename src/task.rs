//! A cheap cooperative cancellation flag for work that can outlive a window.
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicBool, Ordering},
};
use tokio::sync::Notify;
#[derive(Default)]
struct Cancellation {
    stopped: AtomicBool,
    guard: Mutex<()>,
    changed: Condvar,
    cancelled: Notify,
}
#[derive(Clone, Default)]
pub struct Cancel(Arc<Cancellation>);
impl Cancel {
    pub fn cancel(&self) {
        self.0.stopped.store(true, Ordering::Release);
        self.0.cancelled.notify_waiters();
        self.wake();
    }
    pub fn stopped(&self) -> bool {
        self.0.stopped.load(Ordering::Acquire)
    }
    /// Register before checking so a cancellation before the first poll
    /// also releases a blocked worker.
    pub(crate) async fn interruptible<T, E: Into<anyhow::Error>>(
        &self,
        work: impl Future<Output = Result<T, E>>,
    ) -> anyhow::Result<T> {
        let event = self.0.cancelled.notified();
        self.check()?;
        futures_lite::future::or(
            async {
                event.await;
                anyhow::bail!("cancelled")
            },
            async { work.await.map_err(Into::into) },
        )
        .await
    }
    pub(crate) fn block_on<T, E: Into<anyhow::Error>>(
        &self,
        work: impl Future<Output = Result<T, E>>,
    ) -> anyhow::Result<T> {
        futures_lite::future::block_on(self.interruptible(work))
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
