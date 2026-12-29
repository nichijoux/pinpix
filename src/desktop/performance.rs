//! The Go comparison uses the MyGo headless tester. This case renders the
//! actual panel view in GPUI on a private desktop. The measurement includes
//! CPU layout and drawing, excluding compositor presentation/vsync.
use super::*;
use std::{prelude::v1::test, time::Instant};
#[path = "../../tests/support/memory.rs"]
mod memory;

fn fixture(cx: &mut App, bytes: usize) {
    let h = &mut edit(cx).history;
    h.clear();
    for i in 0..6 {
        let thumb = RgbaImage::from_pixel(120, 72, image::Rgba([i, 38, 49, 255]));
        h.record(&thumb, vec![i; bytes].into(), "capture".into());
    }
    assert_eq!(h.entries().len(), 6);
    cx.refresh_windows();
}
fn redraw(cx: &AsyncApp, h: AnyWindowHandle) -> (u64, memory::Count) {
    let start = Instant::now();
    let (_, count) = memory::measure(|| {
        cx.update(|cx| {
            h.update(cx, |_, w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            })
            .unwrap();
        })
    });
    (start.elapsed().as_nanos() as u64, count)
}
#[test]
fn history_panel_6x4mib() {
    probe::run(async |cx| {
        cx.update(|cx| panel::show(cx, 0));
        probe::until(cx, |cx| state(cx).panel.is_some()).await;
        probe::tick(cx).await;
        let h = cx.update(|cx| state(cx).panel.unwrap());
        let mut baseline = 0u64;
        for (name, size) in [("HistoryPanelSmall", 128), ("HistoryPanel", 4 << 20)] {
            cx.update(|cx| fixture(cx, size));
            probe::tick(cx).await;
            for _ in 0..16 {
                redraw(cx, h);
            }
            let mut averages = Vec::new();
            for round in 1..=5 {
                const N: u64 = 120;
                let mut bytes = 0;
                let mut allocs = 0;
                let mut times = Vec::new();
                for _ in 0..N {
                    let (ns, count) = redraw(cx, h);
                    times.push(ns);
                    bytes += count.bytes;
                    allocs += count.calls;
                }
                times.sort_unstable();
                let mean = times.iter().sum::<u64>() as f64 / N as f64;
                averages.push(bytes / N);
                println!(
                    "PINPIX,{name},{round},{N},{mean:.2},{},{},{:.1},{:.1},0,0,0",
                    times[113],
                    times[119],
                    bytes as f64 / N as f64,
                    allocs as f64 / N as f64
                );
                probe::tick(cx).await;
            }
            averages.sort_unstable();
            if size == 128 {
                baseline = averages[2];
            } else {
                assert!(
                    averages[2] < baseline + 65536,
                    "repaint allocations grew with PNG data: {baseline} to {}",
                    averages[2]
                );
                assert!(averages[2] < 4 << 20, "a full entry buffer was copied");
            }
        }
        cx.update(|cx| close(Some(h), cx));
    });
}
