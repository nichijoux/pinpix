//! Stopwatch starts with a synthetic frozen screen and window tree already
//! available. End at the first key accepted by a GPUI window on a private
//! desktop. The separate motion measurement forces layout and scene building.
use super::*;
use std::{prelude::v1::test, time::Instant};
#[path = "../../../tests/support/timing.rs"]
mod metrics;

// Compare the previous full-selection operation with the compositor's
// actual patch path, including BGRA conversion and texture preparation.
#[test]
fn rectangle_drag_preview() {
    let screen = RgbaImage::from_fn(3840, 2160, |x, y| {
        image::Rgba([x as u8, y as u8, (x * y) as u8, 255])
    });
    let area = Rect::image(&screen);
    let marks = [paint::Annotation {
        kind: Tool::Ellipse,
        start: pt(812, 645).into(),
        end: pt(1121, 851).into(),
        color: [20, 120, 181, 159],
        filled: true,
        ..Default::default()
    }];
    let committed = paint::render(&screen, &marks, &Style::default());
    for round in 1..=5 {
        let mut cached = None;
        let mut layered = draft::Base::matching(None, area, &marks).render(&screen, None);
        let (mut full, mut local) = (Vec::new(), Vec::new());
        let (mut repaint, mut patch) = (Vec::new(), Vec::new());
        for i in 0..30 {
            let a = paint::Annotation {
                kind: Tool::Rect,
                start: pt(960, 680).into(),
                end: pt(1110 + i * 2, 785 + i).into(),
                color: [247, 60, 0, 255],
                stroke_width: 3.,
                ..Default::default()
            };
            let t = Instant::now();
            let texture = render_image(paint::render(
                &screen,
                std::slice::from_ref(&a),
                &Style::default(),
            ));
            full.push(t.elapsed());
            drop(std::hint::black_box(texture));
            let t = Instant::now();
            let base = draft::Base::matching(cached.as_ref(), area, &[]);
            let preview = base.render(&screen, Some(a.clone()));
            local.push(t.elapsed());
            cached = Some(std::hint::black_box(preview));
            let t = Instant::now();
            let texture = render_image(paint::render(
                &committed,
                std::slice::from_ref(&a),
                &Style::default(),
            ));
            repaint.push(t.elapsed());
            drop(std::hint::black_box(texture));
            let t = Instant::now();
            let base = draft::Base::matching(Some(&layered), area, &marks);
            let preview = base.render(&screen, Some(a));
            patch.push(t.elapsed());
            layered = std::hint::black_box(preview);
        }
        metrics::report("FullPreview4K", round, &mut full);
        metrics::report("LocalPreview4K", round, &mut local);
        metrics::report("RepaintMarked4K", round, &mut repaint);
        metrics::report("PatchMarked4K", round, &mut patch);
    }
}

#[test]
fn interaction_after_freeze_and_loupe_redraw() {
    probe::run(async |cx| {
        let bounds = Rect::xywh(0, 0, 1920, 1080);
        let monitor = Monitor {
            id: 1,
            name: "Synthetic".into(),
            bounds,
            work: bounds,
            primary: true,
            scale: 1.5,
        };
        let pixels = RgbaImage::from_fn(1920, 1080, |x, y| {
            image::Rgba([x as u8, (y * 3) as u8, (x * y) as u8, 255])
        });
        let (ready, rx) = async_channel::bounded(1);
        let _new = cx.update(|cx| {
            cx.observe_new(move |_: &mut Overlay, _, _| {
                ready.try_send(()).unwrap();
            })
        });
        for round in 1..=5 {
            let mut startup = Vec::new();
            let mut motion = Vec::new();
            for i in 0..30 {
                let image = pixels.clone();
                let start = Instant::now();
                let weak = cx.update(|cx| {
                    let id = edit(cx).capture.begin().unwrap();
                    let frame = Frozen::new(monitor.clone(), image);
                    let weak = Arc::downgrade(&frame.rgba);
                    present(cx, id, vec![frame], vec![], pt(320, 320));
                    weak
                });
                rx.recv().await.unwrap();
                cx.update(|cx| {
                    let h = state(cx).capture.windows[0];
                    let v = probe::root::<Overlay>(h, cx);
                    h.update(cx, |_, w, cx| {
                        w.refresh();
                        w.draw(cx).clear(cx);
                        assert!(v.read(cx).editor.snap_enabled);
                        w.dispatch_keystroke(Keystroke::parse("space").unwrap(), cx);
                        assert!(!v.read(cx).editor.snap_enabled);
                        startup.push(start.elapsed());
                        let x = 384 + i * 7;
                        let position =
                            point(px(x as f32 / w.scale_factor()), px(685. / w.scale_factor()));
                        let time = Instant::now();
                        w.dispatch_event(
                            PlatformInput::MouseMove(MouseMoveEvent {
                                position,
                                pressed_button: None,
                                modifiers: Modifiers::default(),
                            }),
                            cx,
                        );
                        w.refresh();
                        w.draw(cx).clear(cx);
                        motion.push(time.elapsed());
                        assert_eq!(v.read(cx).editor.cursor, pt(x, 685));
                        w.dispatch_keystroke(Keystroke::parse("escape").unwrap(), cx);
                    })
                    .unwrap();
                });
                probe::until(cx, |cx| {
                    cx.windows().is_empty() && !state(cx).capture.busy() && weak.upgrade().is_none()
                })
                .await;
            }
            metrics::report("FrozenToOverlay", round, &mut startup);
            metrics::report("LoupeMotion", round, &mut motion);
        }
    });
}
