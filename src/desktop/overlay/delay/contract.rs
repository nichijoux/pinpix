use super::*;
use std::{prelude::v1::test, time::Instant};

#[test]
fn hide_before_countdown_fallback_first_tick_and_cancellation() {
    probe::run(async |cx| {
        cx.update(|cx| {
            assert!(!state(cx).system_integration);
            edit(cx).settings.delay_seconds = 0;
            panel::show(cx, 0)
        });
        probe::until(cx, |cx| state(cx).panel.is_some()).await;
        let started = Instant::now();
        cx.update(|cx| {
            let handle = state(cx).panel.unwrap();
            handle
                .update(cx, |_, _, cx| {
                    panel::launch(6, cx);
                    assert!(state(cx).panel.is_none());
                    assert_eq!(state(cx).capture.delay_id, 0);
                })
                .unwrap();
        });
        probe::until(cx, |cx| state(cx).capture.delay_id == 1).await;
        assert!(started.elapsed() >= Duration::from_millis(110));
        probe::until(cx, |cx| state(cx).capture.delay.is_some()).await;
        let old = cx.update(|cx| {
            let previous = state(cx).capture.delay.unwrap();
            assert_eq!(cx.windows().len(), 1);
            panel::launch(6, cx);
            // No panel now. The cancellation generation changes synchronously.
            assert_eq!(state(cx).capture.delay_id, 2);
            previous.window_id()
        });
        probe::until(cx, |cx| {
            state(cx)
                .capture
                .delay
                .is_some_and(|h| h.window_id() != old)
        })
        .await;
        let (handle, countdown) = cx.update(|cx| {
            assert_eq!(cx.windows().len(), 1);
            let h = state(cx).capture.delay.unwrap();
            let view = h
                .update(cx, |v, _, _| v.downcast::<Countdown>().ok().unwrap())
                .unwrap();
            assert_eq!(view.read(cx).left, 3);
            (h, view)
        });
        probe::until(cx, |cx| countdown.read(cx).left == 2).await;
        drop(countdown);
        cx.update(|cx| {
            handle
                .update(cx, |_, w, cx| {
                    w.dispatch_keystroke(Keystroke::parse("escape").unwrap(), cx);
                })
                .unwrap();
        });
        probe::until(cx, |cx| {
            cx.windows().is_empty() && !state(cx).capture.busy()
        })
        .await;
        cx.update(|cx| {
            assert!(state(cx).capture.delay_id > 2);
            assert!(state(cx).history.entries().is_empty());
        });
    });
}
