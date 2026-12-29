//! Only the last window close can request a working set trim. An export
//! may legitimately retain its clip after the trimmer has been destroyed.
use super::*;

pub(super) fn on_close(cx: &mut App) {
    edit(cx).idle_id += 1;
    if cx.windows().is_empty() {
        schedule(cx, state(cx).idle_id, 4000, win::trim);
    }
}

fn schedule(cx: &App, generation: u64, ms: u64, trim: impl FnOnce() + 'static) {
    after(cx, ms, move |cx| {
        let s = state(cx);
        if s.idle_id != generation || !cx.windows().is_empty() {
            return;
        }
        if s.opening
            || s.recording.is_some()
            || s.scroll.is_some()
            || s.pins.stats().0 != 0
            || s.capture.busy()
            || !s.jobs.idle()
        {
            // No application-wide polling. Retry only while work survives
            // that close, and let new windows invalidate the old request.
            schedule(cx, generation, ms, trim);
        } else {
            trim();
        }
    });
}

#[cfg(test)]
#[std::prelude::v1::test]
fn background_lease_postpones_trim_and_a_new_window_supersedes_it() {
    use std::{cell::Cell, rc::Rc};
    probe::run(async |cx| {
        let calls = Rc::new(Cell::new(0));
        let arm = |cx: &App| {
            let calls = calls.clone();
            schedule(cx, state(cx).idle_id, 15, move || {
                calls.set(calls.get() + 1)
            });
        };
        let lease = cx.update(|cx| {
            assert!(cx.windows().is_empty());
            let worker = state(cx).jobs.start(Cancel::default());
            arm(cx);
            worker
        });
        probe::tick(cx).await;
        assert_eq!(calls.get(), 0);
        drop(lease);
        probe::until(cx, |_| calls.get() == 1).await;
        let stale = cx.update(|cx| {
            let worker = state(cx).jobs.start(Cancel::default());
            arm(cx);
            panel::show(cx, 0);
            worker
        });
        probe::until(cx, |cx| state(cx).panel.is_some()).await;
        let old = cx.update(|cx| {
            let id = state(cx).idle_id;
            close(state(cx).panel, cx);
            id
        });
        probe::until(cx, |cx| state(cx).idle_id > old && cx.windows().is_empty()).await;
        drop(stale);
        probe::tick(cx).await;
        assert_eq!(calls.get(), 1);
        cx.update(|cx| arm(cx));
        probe::until(cx, |_| calls.get() == 2).await;
        probe::tick(cx).await;
        assert_eq!(calls.get(), 2);
    });
}
