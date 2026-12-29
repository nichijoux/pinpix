use super::*;
use std::{prelude::v1::test, time::Instant};

#[test]
fn delayed_fullscreen_uses_one_png_and_failed_grab_leaves_history_untouched() {
    probe::run(async |cx| {
        let fixture = RgbaImage::from_fn(320, 180, |x, y| image::Rgba([x as u8, y as u8, 43, 255]));
        let source = fixture.clone();
        let (tx, rx) = async_channel::bounded(1);
        cx.update(|cx| {
            assert!(!state(cx).system_integration);
            let start = Instant::now();
            schedule_fullscreen(cx, move || {
                tx.try_send(start.elapsed()).unwrap();
                Ok(source)
            });
            assert!(state(cx).history.entries().is_empty());
        });
        probe::until(cx, |cx| {
            state(cx).toast.is_some() && state(cx).history.entries().len() == 1
        })
        .await;
        assert!(rx.try_recv().unwrap() >= Duration::from_millis(110));
        let (generation, held) = cx.update(|cx| {
            let s = state(cx);
            let e = &s.history.entries()[0];
            assert_eq!(e.size, (320, 180));
            assert_eq!(e.title, t(cx, "home.fullscreen"));
            assert_eq!(e.decode().unwrap(), fixture);
            let v = (s.toast_id, e.png.clone());
            assert_eq!(toast::contents(cx).0, t(cx, "toast.copied"));
            schedule_fullscreen(cx, || anyhow::bail!("synthetic display removed"));
            v
        });
        probe::until(cx, |cx| {
            state(cx).toast_id > generation && state(cx).jobs.idle()
        })
        .await;
        cx.update(|cx| {
            let entries = state(cx).history.entries();
            assert_eq!(entries.len(), 1);
            assert!(Arc::ptr_eq(&held, &entries[0].png));
            assert_eq!(toast::contents(cx).0, t(cx, "toast.fullscreen_failed"));
            close(state(cx).toast, cx)
        });
    });
}
