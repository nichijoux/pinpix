use super::*;
use std::prelude::v1::test;

fn send<R>(cx: &AsyncApp, action: impl FnOnce(Entity<Overlay>, &mut Window, &mut App) -> R) -> R {
    cx.update(|cx| {
        state(cx)
            .capture
            .windows
            .last()
            .unwrap()
            .update(cx, |root, w, cx| {
                let v = root.downcast::<Root>().ok().unwrap();
                let overlay = v
                    .read(cx)
                    .view()
                    .clone()
                    .downcast::<Overlay>()
                    .ok()
                    .unwrap();
                action(overlay, w, cx)
            })
            .unwrap()
    })
}
fn drag(w: &mut Window, cx: &mut App, from: Pt, to: Pt) {
    let pos = |p: Pt| {
        point(
            px(p.x as f32 / w.scale_factor()),
            px(p.y as f32 / w.scale_factor()),
        )
    };
    let (a, b) = (pos(from), pos(to));
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    w.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            button,
            position: a,
            modifiers,
            click_count: 1,
            first_mouse: false,
        }),
        cx,
    );
    w.dispatch_event(
        PlatformInput::MouseMove(MouseMoveEvent {
            position: b,
            pressed_button: Some(button),
            modifiers,
        }),
        cx,
    );
    w.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            button,
            position: b,
            modifiers,
            click_count: 1,
        }),
        cx,
    );
}
#[test]
fn isolated_selection_toolbar_and_copy() {
    probe::run(async |cx| {
        let weak = cx.update(|cx| {
            let id = edit(cx).capture.begin().unwrap();
            assert!(edit(cx).capture.begin().is_none());
            let mut m = capture::monitors().into_iter().find(|m| m.primary).unwrap();
            m.bounds = Rect::xywh(
                m.bounds.l,
                m.bounds.t,
                (960. * m.scale) as i32,
                (600. * m.scale) as i32,
            );
            let img = RgbaImage::from_pixel(
                m.bounds.w() as _,
                m.bounds.h() as _,
                image::Rgba([22, 44, 68, 255]),
            );
            let frame = Frozen::new(m, img);
            let weak = Arc::downgrade(&frame.rgba);
            present(cx, id, vec![frame], vec![], pt(180, 210));
            weak
        });
        probe::until(cx, |cx| !state(cx).capture.windows.is_empty()).await;
        probe::tick(cx).await;
        send(cx, |_, w, cx| drag(w, cx, pt(45, 90), pt(600, 330)));
        probe::tick(cx).await;
        send(cx, |view, w, cx| {
            assert_eq!(view.read(cx).editor.region, Rect::xywh(45, 90, 555, 240));
            w.dispatch_keystroke(Keystroke::parse("r").unwrap(), cx);
            drag(w, cx, pt(98, 126), pt(322, 198));
        });
        probe::tick(cx).await;
        send(cx, |view, w, cx| {
            assert_eq!(view.read(cx).editor.annotations.len(), 1);
            let x = (600. / w.scale_factor() - (toolbar::PRIMARY.len() as f32 * 32. + 12.)).max(5.);
            let y = 330. / w.scale_factor() + 10.;
            probe::click(w, cx, x + 20., y + 20.);
        });
        probe::tick(cx).await;
        send(cx, |view, w, cx| {
            assert_eq!(view.read(cx).editor.tool, Tool::None);
            assert_eq!(view.read(cx).editor.annotations.len(), 1);
            w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
        });
        probe::until(cx, |cx| {
            !state(cx).history.entries().is_empty() && !state(cx).capture.active
        })
        .await;
        cx.update(|cx| {
            let img = state(cx).history.entries()[0].decode().unwrap();
            assert_eq!(img.dimensions(), (555, 240));
            assert_eq!(img.get_pixel(53, 36).0, editor::SWATCHES[0]);
            assert_eq!(img.get_pixel(56, 39).0, [22, 44, 68, 255]);
        });
        probe::until(cx, |_| weak.upgrade().is_none()).await;
    });
}
#[test]
fn delayed_replacement_and_escape() {
    probe::run(async |cx| {
        cx.update(countdown);
        probe::until(cx, |cx| state(cx).capture.delay.is_some()).await;
        let prev = cx.update(|cx| {
            let prev = state(cx).capture.delay.unwrap();
            countdown(cx);
            prev.window_id()
        });
        probe::until(cx, |cx| {
            state(cx)
                .capture
                .delay
                .is_some_and(|w| w.window_id() != prev)
        })
        .await;
        cx.background_executor()
            .timer(Duration::from_millis(1150))
            .await;
        cx.update(|cx| {
            assert_eq!(cx.windows().len(), 1);
            state(cx)
                .capture
                .delay
                .unwrap()
                .update(cx, |_, w, cx| {
                    w.dispatch_keystroke(Keystroke::parse("escape").unwrap(), cx);
                })
                .unwrap();
        });
        probe::until(cx, |cx| {
            state(cx).capture.delay.is_none() && cx.windows().is_empty()
        })
        .await;
        assert!(!cx.update(|cx| state(cx).capture.active));
    })
}
