use super::*;
use std::prelude::v1::test;

fn item(row: &[(Action, &str, &str)], item: Action) -> f32 {
    let index = row.iter().position(|(a, _, _)| *a == item).unwrap();
    800. - (row.len() as f32 * 32. + 12.) + 21. + 32. * index as f32
}
#[test]
fn submenus_keep_pressed_buttons_and_direct_scan() {
    probe::run(async |cx| {
        cx.update(|cx| {
            let id = edit(cx).capture.begin().unwrap();
            let mut m = capture::monitors().into_iter().find(|m| m.primary).unwrap();
            let w = (960. * m.scale) as i32;
            let h = (600. * m.scale) as i32;
            m.bounds = Rect::xywh(m.bounds.l, m.bounds.t, w, h);
            let mut pixels = RgbaImage::from_pixel(w as u32, h as u32, image::Rgba([255; 4]));
            image::imageops::replace(
                &mut pixels,
                &pinpix::barcode::qr("local test", 220).unwrap(),
                (280. * m.scale) as i64,
                (130. * m.scale) as i64,
            );
            present(cx, id, vec![Frozen::new(m, pixels)], vec![], pt(111, 211));
        });
        probe::until(cx, |cx| !state(cx).capture.windows.is_empty()).await;
        let (handle, v) = cx.update(|cx| {
            let handle = state(cx).capture.windows[0];
            let v = probe::root::<Overlay>(handle, cx);
            handle
                .update(cx, |_, w, cx| {
                    v.update(cx, |this, cx| {
                        let s = w.scale_factor();
                        this.editor.region = Rect::xywh(
                            (100. * s) as i32,
                            (100. * s) as i32,
                            (700. * s) as i32,
                            (300. * s) as i32,
                        );
                        this.editor.selected = true;
                        this.editor.tool = Tool::Arrow;
                        cx.notify()
                    })
                })
                .unwrap();
            (handle, v)
        });
        probe::tick(cx).await;
        let click = |x, y| {
            cx.update(|cx| {
                handle
                    .update(cx, |_, w, cx| probe::click(w, cx, x, y))
                    .unwrap()
            })
        };
        click(item(PRIMARY, Action::Ai), 431.);
        probe::until(cx, |cx| v.read(cx).ai_open).await;
        probe::tick(cx).await;
        for (action, _, _) in VISION {
            let mouse = MouseButton::Left;
            cx.update(|cx| {
                handle
                    .update(cx, |_, w, cx| {
                        w.dispatch_event(
                            PlatformInput::MouseDown(MouseDownEvent {
                                position: point(px(item(VISION, *action)), px(478.)),
                                button: mouse,
                                click_count: 1,
                                first_mouse: false,
                                modifiers: Modifiers::default(),
                            }),
                            cx,
                        );
                        let overlay = v.read(cx);
                        assert!(
                            overlay.ai_open
                                && overlay.editor.annotations.is_empty()
                                && !overlay.editor.dragging()
                        );
                        w.dispatch_event(
                            PlatformInput::MouseUp(MouseUpEvent {
                                position: point(px(950.), px(590.)),
                                button: mouse,
                                click_count: 1,
                                modifiers: Modifiers::default(),
                            }),
                            cx,
                        );
                    })
                    .unwrap()
            });
        }
        click(item(PRIMARY, Action::More), 431.);
        probe::until(cx, |cx| v.read(cx).more && !v.read(cx).ai_open).await;
        probe::tick(cx).await;
        click(item(EXTRA, Action::Mark(Tool::Magnifier)), 478.);
        cx.update(|cx| {
            let overlay = v.read(cx);
            assert_eq!(overlay.editor.tool, Tool::Magnifier);
            assert!(
                !overlay.more
                    && !overlay.editor.dragging()
                    && overlay.editor.annotations.is_empty()
            );
        });
        click(item(PRIMARY, Action::Ai), 431.);
        probe::tick(cx).await;
        click(50., 50.);
        cx.update(|cx| {
            assert!(!v.read(cx).ai_open && !v.read(cx).more);
            v.update(cx, |this, cx| {
                this.editor.selected = true;
                this.editor.tool = Tool::None;
                cx.notify()
            });
        });
        probe::tick(cx).await;
        click(item(PRIMARY, Action::Scan), 431.);
        drop(v);
        probe::until(cx, |cx| !state(cx).capture.active).await;
        assert!(cx.update(|cx| state(cx).history.entries().is_empty()));
    });
}
