use super::*;
use std::prelude::v1::test;

fn item(row: &[(Action, &str, &str)], item: Action) -> f32 {
    let index = row.iter().position(|(a, _, _)| *a == item).unwrap();
    let left = 800. - BAR_WIDTH;
    if row == PRIMARY {
        left + 23.
            + 31. * index as f32
            + if index >= 15 {
                16.
            } else if index >= 10 {
                8.
            } else {
                0.
            }
    } else {
        left + if row == VISION { 200. } else { 0. }
            + 9.
            + OPTION_WIDTH / 2.
            + index as f32 * (OPTION_WIDTH + 4.)
    }
}

#[test]
fn pin_button_leaves_a_visible_topmost_image_after_overlay_closes() {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::*;
    probe::run(async |cx| {
        let (origin, scale) = cx.update(|cx| {
            cx.set_reduce_motion(true);
            let id = edit(cx).capture.begin().unwrap();
            let mut m = capture::monitors().into_iter().find(|m| m.primary).unwrap();
            let s = m.scale;
            let origin = m.bounds.start();
            let w = (960. * s) as i32;
            let h = (600. * s) as i32;
            m.bounds = Rect::xywh(origin.x, origin.y, w, h);
            let pixels = RgbaImage::from_pixel(w as u32, h as u32, image::Rgba([17, 88, 156, 255]));
            present(cx, id, vec![Frozen::new(m, pixels)], vec![], pt(111, 211));
            (origin, s)
        });
        probe::until(cx, |cx| !state(cx).capture.windows.is_empty()).await;
        probe::tick(cx).await;
        let region = Rect::xywh(
            (100. * scale) as i32,
            (100. * scale) as i32,
            (700. * scale) as i32,
            (300. * scale) as i32,
        );
        let handle = cx.update(|cx| {
            let handle = state(cx).capture.windows[0];
            let v = probe::root::<Overlay>(handle, cx);
            v.update(cx, |this, cx| {
                this.editor.region = region;
                this.editor.selected = true;
                cx.notify()
            });
            handle
        });
        probe::tick(cx).await;
        cx.update(|cx| {
            handle
                .update(cx, |_, w, cx| {
                    probe::click(w, cx, item(PRIMARY, Action::Pin), 431.)
                })
                .unwrap();
        });
        probe::until(cx, |cx| {
            !state(cx).capture.active
                && state(cx).pins.stats() == (1, 0)
                && !state(cx).history.entries().is_empty()
        })
        .await;
        probe::tick(cx).await;
        let pin = cx.update(|cx| {
            let entries = state(cx).history.entries();
            assert_eq!(entries.len(), 1);
            let saved = entries[0].decode().unwrap();
            assert_eq!(saved.dimensions(), (region.w() as u32, region.h() as u32));
            assert!(saved.pixels().all(|p| p.0 == [17, 88, 156, 255]));
            assert_eq!(cx.windows().len(), 1);
            let pin = cx.windows()[0];
            assert_ne!(pin, handle);
            pin.update(cx, |_, w, _cx| {
                let h = win::hwnd(w);
                assert_eq!(win::client(h).unwrap(), region.shift(origin));
                unsafe {
                    assert!(IsWindowVisible(h).as_bool());
                    assert!(!IsIconic(h).as_bool());
                    assert_ne!(GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0, 0);
                    assert!(GetWindow(h, GW_OWNER).is_err());
                }
                #[cfg(feature = "render-test")]
                {
                    let frame = crate::desktop::render::readback("pin-outline", w, _cx);
                    let mid = frame.height() / 2;
                    let center = frame.get_pixel(frame.width() / 2, mid);
                    assert_eq!(center, saved.get_pixel(0, 0));
                    assert_eq!(frame.get_pixel(0, 0)[3], 0, "expected rounded corners");
                    assert_ne!(
                        frame.get_pixel(0, mid),
                        center,
                        "pin blends into its source"
                    );
                }
                // Exercise the Windows backend's click counter on the new pin.
                let at = LPARAM(40 | (40 << 16));
                unsafe {
                    PostMessageW(Some(h), WM_LBUTTONDOWN, WPARAM(1), at).unwrap();
                    PostMessageW(Some(h), WM_LBUTTONUP, WPARAM(0), at).unwrap();
                }
            })
            .unwrap();
            pin
        });
        probe::tick(cx).await;
        cx.update(|cx| {
            assert_eq!(state(cx).pins.stats(), (1, 0));
            assert_eq!(cx.windows(), vec![pin]);
            close(Some(pin), cx);
        });
    });
}

#[test]
fn wrapped_tools_keep_the_last_command_reachable_above_a_low_selection() {
    probe::run(async |cx| {
        cx.update(|cx| {
            cx.set_reduce_motion(true);
            edit(cx).lang = Language::English;
            let id = edit(cx).capture.begin().unwrap();
            let mut m = capture::monitors().into_iter().find(|m| m.primary).unwrap();
            let w = (484. * m.scale) as i32;
            let h = (500. * m.scale) as i32;
            m.bounds = Rect::xywh(m.bounds.l, m.bounds.t, w, h);
            let pixels = RgbaImage::from_pixel(w as u32, h as u32, image::Rgba([255; 4]));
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
                            (30. * s) as i32,
                            (320. * s) as i32,
                            (420. * s) as i32,
                            (150. * s) as i32,
                        );
                        this.editor.selected = true;
                        cx.notify()
                    })
                })
                .unwrap();
            (handle, v)
        });
        probe::tick(cx).await;
        cx.update(|cx| {
            handle
                .update(cx, |_, w, cx| probe::click(w, cx, 314., 218.))
                .unwrap()
        });
        probe::until(cx, |cx| v.read(cx).more).await;
        probe::tick(cx).await;
        cx.update(|cx| {
            handle
                .update(cx, |_, w, cx| {
                    #[cfg(feature = "render-test")]
                    crate::desktop::render::readback("capture-narrow", w, cx);
                    probe::click(w, cx, 390., 174.);
                })
                .unwrap();
            assert_eq!(v.read(cx).editor.tool, Tool::Ruler);
            dismiss(cx);
        });
    });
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
        #[cfg(feature = "render-test")]
        cx.update(|cx| {
            handle
                .update(cx, |_, w, cx| {
                    crate::desktop::render::readback("capture-tools", w, cx);
                })
                .unwrap()
        });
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
