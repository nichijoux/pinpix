//! Five real GPUI windows per cycle, all in a disposable non-input desktop.
//! No live pixels, shell, keyboard hooks, system clipboard or model downloads.
use super::*;
use pinpix::{pin::Payload, record::Clip};
use std::{fs, prelude::v1::test, time::Instant};
use windows::Win32::UI::WindowsAndMessaging::IsWindow;
#[path = "../../tests/support/pressure.rs"]
mod pressure;

fn idle(cx: &App) -> bool {
    let s = state(cx);
    cx.windows().is_empty()
        && s.panel.is_none()
        && !s.opening
        && s.toast.is_none()
        && s.pins.stats() == (0, 0)
        && !s.capture.busy()
        && s.recording.is_none()
        && s.scroll.is_none()
        && s.jobs.idle()
}

async fn cycle(cx: &AsyncApp, n: usize, counters: &pressure::Counters) {
    let start = Instant::now();
    let (source, screen) = cx.update(|cx| {
        assert!(idle(cx));
        let image = Arc::new(RgbaImage::from_pixel(
            440,
            240,
            image::Rgba([n as u8, 75, 190, 255]),
        ));
        let weak = Arc::downgrade(&image);
        panel::show(cx, n % 5);
        pins::open_card(
            cx,
            Payload::Image {
                base: image.clone(),
                original: Some(history::encode(&image).unwrap()),
            },
        );
        let frame = RgbaImage::from_pixel(960, 540, image::Rgba([12, 101, n as u8, 255]));
        let screen = overlay::synthetic(cx, frame);
        recording::show_test_clip(cx, Clip::raw(vec![image; 5], 15));
        toast::show(cx, format!("PinPix 关闭窗口 {n}"));
        (weak, screen)
    });
    probe::until(cx, |cx| {
        let s = state(cx);
        cx.windows().len() == 5
            && s.panel.is_some()
            && s.toast.is_some()
            && s.capture.busy()
            && s.pins.stats() == (1, 0)
    })
    .await;
    probe::tick(cx).await;
    let handles = cx.update(|cx| {
        assert_eq!(cx.windows().len(), 5);
        let mut hwnd = vec![];
        for h in cx.windows() {
            h.update(cx, |_, w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
                hwnd.push(win::hwnd(w));
            })
            .unwrap();
        }
        assert!(hwnd.iter().all(|h| unsafe { IsWindow(Some(*h)) }.as_bool()));
        assert!(source.strong_count() > 0 && screen.strong_count() > 0);
        if n % 10 == 0 {
            counters.sample("open", n);
        }
        for h in cx.windows() {
            close(Some(h), cx);
        }
        hwnd
    });
    probe::until(cx, |cx| {
        idle(cx)
            && source.strong_count() == 0
            && screen.strong_count() == 0
            && handles
                .iter()
                .all(|h| !unsafe { IsWindow(Some(*h)) }.as_bool())
    })
    .await;
    let tmp = cx.update(|cx| state(cx).paths.temp());
    assert!(tmp.is_dir());
    assert_eq!(fs::read_dir(tmp).unwrap().count(), 0);
    println!("CYCLE,{n},{}", start.elapsed().as_millis());
}

#[test]
fn fifty_cycles_release_every_window_frame_and_task() {
    probe::run(async |cx| {
        let counters = pressure::Counters::open();
        let mut warm = None;
        counters.sample("initial", 0);
        for i in 1..=50 {
            cycle(cx, i, &counters).await;
            if i % 5 == 0 {
                probe::tick(cx).await;
                let r = counters.sample("closed", i);
                if i == 10 {
                    warm = Some(r)
                }
            }
        }
        cx.background_executor()
            .timer(Duration::from_millis(4500))
            .await;
        assert!(cx.update(|cx| idle(cx)));
        let end = counters.sample("idle", 50);
        pressure::bounded(warm.unwrap(), end);
    });
}

// Compare the same five-window cycle after idle, including the cost of
// touching memory that Windows may have reclaimed.
#[test]
fn reopening_after_idle_keeps_windows_interactive() {
    probe::run(async |cx| {
        let counters = pressure::Counters::open();
        for i in 1..=5 {
            cycle(cx, i, &counters).await;
        }
        let warm = counters.sample("warm", 5);
        for i in 6..=11 {
            probe::tick(cx).await;
            assert!(cx.update(|cx| idle(cx)));
            // Alternate the old residency-only request and the idle policy.
            // Run before the idle timer so the two policies cannot overlap.
            let before = counters.sample("before", i);
            let start = Instant::now();
            if i % 2 == 0 {
                use windows::Win32::System::Threading::{
                    GetCurrentProcess, SetProcessWorkingSetSize,
                };
                unsafe {
                    let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
                }
            } else {
                win::trim();
            }
            let elapsed = start.elapsed().as_micros();
            let end = counters.sample("reopen", i);
            println!(
                "TRIM,{i},{elapsed},{},{}",
                before.process.private, end.process.private
            );
            pressure::bounded(warm, end);
            cycle(cx, i, &counters).await;
        }
    });
}
