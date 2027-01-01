use super::*;
use pinpix::{
    geometry::rect,
    pin::{Word, characters},
};
use std::prelude::v1::test;

type PointPx = Point<Pixels>;
fn at(x: f32, y: f32) -> PointPx {
    point(px(x), px(y))
}
fn press(w: &mut Window, cx: &mut App, position: PointPx, click_count: usize, alt: bool) {
    w.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position,
            modifiers: Modifiers {
                alt,
                ..Default::default()
            },
            click_count,
            first_mouse: false,
        }),
        cx,
    );
}
fn moved(w: &mut Window, cx: &mut App, position: PointPx, held: bool) {
    w.dispatch_event(
        PlatformInput::MouseMove(MouseMoveEvent {
            pressed_button: held.then_some(MouseButton::Left),
            position,
            modifiers: Default::default(),
        }),
        cx,
    );
}
fn up(w: &mut Window, cx: &mut App, position: PointPx) {
    w.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position,
            modifiers: Default::default(),
            click_count: 1,
        }),
        cx,
    );
    // Deliver the paint that materializes a text-note selection before copy.
    actions::project_note_selection(w, cx);
}
fn chord(w: &mut Window, cx: &mut App, k: &'static str) {
    w.dispatch_keystroke(Keystroke::parse(k).unwrap(), cx);
}
fn wheel(w: &mut Window, cx: &mut App, dy: f32, control: bool) {
    w.dispatch_event(
        PlatformInput::Scroll(ScrollEvent {
            position: at(12., 12.),
            delta: ScrollDelta::Lines(point(0., dy)),
            modifiers: Modifiers {
                control,
                ..Default::default()
            },
            ..Default::default()
        }),
        cx,
    );
}

fn visit<R>(cx: &AsyncApp, op: impl FnOnce(Entity<Pin>, &mut Window, &mut App) -> R) -> R {
    cx.update(|cx| {
        state(cx).pins.live[0]
            .window
            .update(cx, |view, w, cx| {
                op(view.downcast::<Pin>().ok().unwrap(), w, cx)
            })
            .unwrap()
    })
}
async fn picture(cx: &AsyncApp) {
    cx.update(|cx| {
        open_card(
            cx,
            Payload::Image {
                base: Arc::new(RgbaImage::from_pixel(600, 240, image::Rgba([255; 4]))),
                original: None,
            },
        )
    });
    probe::until(cx, |cx| state(cx).pins.stats() == (1, 0)).await;
    probe::tick(cx).await;
}
fn populate(pin: &Entity<Pin>, cx: &mut App) {
    pin.update(cx, |this, cx| {
        this.words.chars = characters(&[
            Word {
                text: "Hello world".into(),
                rect: rect(50, 100, 220, 125),
                line: 0,
            },
            Word {
                text: "Next".into(),
                rect: rect(50, 150, 120, 175),
                line: 1,
            },
            Word {
                text: "Top".into(),
                rect: rect(20, 10, 80, 30),
                line: 2,
            },
        ]);
        cx.notify()
    })
}
#[test]
fn direct_text_gestures_leave_blank_alt_and_thumbnail_for_dragging() {
    probe::run(async |cx| {
        picture(cx).await;
        visit(cx, |v, w, cx| {
            let sc = w.scale_factor();
            let hello = at(52. / sc, 110. / sc);
            let off = at(300. / sc, 180. / sc);
            press(w, cx, hello, 1, false);
            assert!(v.read(cx).drag_start.is_some() && v.read(cx).selecting.is_none());
            up(w, cx, hello);
            populate(&v, cx);
            moved(w, cx, hello, false);
            assert!(v.read(cx).hover_word && v.read(cx).bar.is_none() && !v.read(cx).annotating);
            moved(w, cx, off, false);
            assert!(!v.read(cx).hover_word);
            let end = at(78. / sc, 110. / sc);
            press(w, cx, hello, 1, false);
            moved(w, cx, end, true);
            up(w, cx, end);
            assert_eq!(v.read(cx).words.text(), "He");
            assert_eq!(v.read(cx).words.selected, [0, 1]);
            assert!(v.read(cx).selecting.is_none());
            press(w, cx, hello, 1, true);
            assert!(v.read(cx).drag_start.is_some());
            up(w, cx, hello);
            assert_eq!(v.read(cx).words.text(), "He");
            press(w, cx, off, 1, false);
            assert!(v.read(cx).drag_start.is_some() && v.read(cx).words.selected.is_empty());
            up(w, cx, off);
            let top = at(25. / sc, 18. / sc);
            press(w, cx, top, 1, false);
            up(w, cx, top);
            assert_eq!(v.read(cx).words.text(), "T");
            press(w, cx, hello, 2, false);
            up(w, cx, hello);
            assert_eq!(v.read(cx).words.text(), "Hello world");
        });
        probe::tick(cx).await;
        cx.update(|cx| {
            let owner = state(cx).pins.live[0].window;
            let bar = cx.windows().into_iter().find(|h| *h != owner).unwrap();
            let bounds = |h: AnyWindowHandle, cx: &mut App| {
                h.update(cx, |_, w, _| win::client(win::hwnd(w)).unwrap())
                    .unwrap()
            };
            let gap = bar
                .update(cx, |_, w, _| (12. * w.scale_factor()).round() as i32)
                .unwrap();
            assert!(
                bounds(bar, cx)
                    .grow(-gap)
                    .intersect(bounds(owner, cx))
                    .empty()
            );
            bar.update(cx, |_, w, cx| probe::click(w, cx, 105., 27.))
                .unwrap();
        });
        probe::until(cx, |cx| cx.windows().len() == 1).await;
        visit(cx, |v, w, cx| {
            assert_eq!(v.read(cx).words.marks.len(), 10);
            assert!(
                v.read(cx)
                    .words
                    .marks
                    .iter()
                    .all(|(kind, _)| *kind == Mark::Highlight)
            );
            assert!(v.read(cx).words.selected.is_empty() && v.read(cx).marks.is_empty());
            chord(w, cx, "m");
        });
        probe::tick(cx).await;
        visit(cx, |v, w, cx| {
            let point = at(8., 8.);
            assert!(v.read(cx).small);
            assert_eq!(win::client(win::hwnd(w)).unwrap().w(), 76);
            press(w, cx, point, 1, false);
            assert!(v.read(cx).drag_start.is_some());
            up(w, cx, point);
            chord(w, cx, "escape");
        });
        probe::until(cx, |cx| state(cx).pins.stats().0 == 0).await;
    })
}

#[test]
fn pin_marks_include_release_and_drop_an_interrupted_stroke() {
    probe::run(async |cx| {
        picture(cx).await;
        visit(cx, |v, w, cx| {
            v.update(cx, |pin, cx| pin.action(Action::Annotate, w, cx));
            let (from, to) = (at(15., 24.), at(103., 69.));
            let start = v.read(cx).point(from, w);
            let end = v.read(cx).point(to, w);
            for tool in [Tool::Brush, Tool::Rect] {
                v.update(cx, |pin, _| pin.tool = tool);
                press(w, cx, from, 1, false);
                up(w, cx, to);
                let a = v.read(cx).marks.last().unwrap();
                assert_eq!((a.start, a.end), (start, end));
                if tool == Tool::Brush {
                    assert_eq!(a.points, [start, end]);
                }
            }
            press(w, cx, from, 1, false);
            moved(w, cx, to, false);
            assert!(v.read(cx).draft.is_none());
            up(w, cx, to);
            assert_eq!(v.read(cx).marks.len(), 2);
        });
        cx.update(close_all);
    })
}
#[test]
fn menu_annotation_over_text_draws_once_and_done_leaves_selection_idle() {
    probe::run(async |cx| {
        picture(cx).await;
        let h = visit(cx, |v, _, cx| {
            populate(&v, cx);
            v.update(cx, |pin, cx| pin.menu(cx));
            v.read(cx).handle
        });
        probe::until(cx, |cx| cx.windows().len() == 2).await;
        probe::tick(cx).await;
        cx.update(|cx| {
            let menu = cx.windows().into_iter().find(|m| *m != h).unwrap();
            menu.update(cx, |_, w, cx| {
                for k in ["home", "down", "down", "enter"] {
                    chord(w, cx, k)
                }
            })
            .unwrap()
        });
        probe::until(cx, |cx| cx.windows().len() == 1).await;
        probe::tick(cx).await;
        visit(cx, |v, w, cx| {
            assert!(v.read(cx).annotating);
            let sc = w.scale_factor();
            let end = at(210. / sc, 110. / sc);
            for _ in 0..2 {
                press(w, cx, at(60. / sc, 110. / sc), 1, false);
                moved(w, cx, end, true);
                up(w, cx, end);
                assert!(v.read(cx).words.selected.is_empty());
            }
            assert_eq!(v.read(cx).marks.len(), 2);
            chord(w, cx, "ctrl-z");
            assert_eq!(v.read(cx).marks.len(), 1);
            let y = f32::from(w.viewport_size().height) - 24.;
            probe::click(w, cx, 150., y);
            assert!(!v.read(cx).annotating);
            assert_eq!(v.read(cx).marks.len(), 1);
            assert!(v.read(cx).draft.is_none() && v.read(cx).words.selected.is_empty());
        });
        cx.update(close_all)
    })
}
#[test]
fn a_second_down_without_a_completed_click_cannot_close_the_pin() {
    probe::run(async |cx| {
        picture(cx).await;
        let p = at(30., 30.);
        visit(cx, |_, w, cx| {
            press(w, cx, p, 1, false);
            // An extra native mouse-down can advance GPUI's count before the first up.
            press(w, cx, p, 2, false);
            up(w, cx, p);
        });
        probe::tick(cx).await;
        cx.update(|cx| {
            assert_eq!(state(cx).pins.stats(), (1, 0));
            close_all(cx);
        });
    })
}
#[test]
fn only_a_completed_double_click_closes_the_pin() {
    probe::run(async |cx| {
        picture(cx).await;
        let p = at(30., 30.);
        visit(cx, |_, w, cx| {
            press(w, cx, p, 1, false);
            up(w, cx, p);
            press(w, cx, p, 2, false);
        });
        probe::tick(cx).await;
        cx.update(|cx| assert_eq!(state(cx).pins.stats(), (1, 0)));
        visit(cx, |_, w, cx| up(w, cx, p));
        probe::until(cx, |cx| state(cx).pins.stats().0 == 0).await;
    })
}
#[test]
fn short_drag_requests_a_move_without_a_second_mouse_down() {
    use windows::Win32::UI::WindowsAndMessaging::*;
    probe::run(async |cx| {
        picture(cx).await;
        visit(cx, |v, w, cx| {
            press(w, cx, at(30., 30.), 1, false);
            up(w, cx, at(30., 30.));
            press(w, cx, at(30., 30.), 2, false);
            moved(w, cx, at(32., 30.), true);
            assert!(v.read(cx).drag_start.is_none());
            let h = Some(win::hwnd(w));
            let mut msg = MSG::default();
            // Consume the request here so the private test desktop never enters a modal move.
            unsafe {
                assert!(
                    !PeekMessageW(&mut msg, h, WM_NCLBUTTONDOWN, WM_NCLBUTTONDOWN, PM_REMOVE)
                        .as_bool()
                );
                assert!(
                    PeekMessageW(&mut msg, h, WM_SYSCOMMAND, WM_SYSCOMMAND, PM_REMOVE).as_bool()
                );
            }
            assert_eq!(msg.wParam.0, (SC_MOVE | HTCAPTION) as usize);
            up(w, cx, at(32., 30.));
        });
        probe::tick(cx).await;
        cx.update(|cx| assert_eq!(state(cx).pins.stats(), (1, 0)));
        cx.update(close_all)
    })
}
#[test]
#[cfg(feature = "render-test")]
fn rounded_frame_stays_neutral_on_hover() {
    use crate::desktop::render::readback;
    probe::run(async |cx| {
        cx.update(|cx| {
            cx.set_reduce_motion(true);
            open_card(
                cx,
                Payload::Image {
                    base: Arc::new(RgbaImage::from_pixel(
                        480,
                        240,
                        image::Rgba([128, 128, 128, 255]),
                    )),
                    original: None,
                },
            );
        });
        probe::until(cx, |cx| state(cx).pins.stats() == (1, 0)).await;
        probe::tick(cx).await;
        for theme in ["light", "dark"] {
            cx.update(|cx| {
                edit(cx).settings.theme = theme.into();
                kit::apply_theme(cx);
            });
            visit(cx, |v, w, cx| {
                moved(w, cx, at(-10., -10.), false);
                let resting = readback(&format!("pin-{theme}"), w, cx);
                assert!(!v.read(cx).hovered);
                assert_eq!(resting.get_pixel(0, 0)[3], 0);
                let edge = resting.get_pixel(0, 120).0;
                assert_eq!(edge[0], edge[2]);
                let expected = if theme == "light" { 112 } else { 144 };
                assert!(edge[0].abs_diff(expected) <= 2, "{theme}: {edge:?}");
                moved(w, cx, at(20., 20.), false);
                let hover = readback(&format!("pin-{theme}-hover"), w, cx);
                assert!(v.read(cx).hovered);
                let highlighted = hover.get_pixel(0, 120).0;
                assert_eq!(highlighted[0], highlighted[1]);
                assert_eq!(highlighted[1], highlighted[2]);
                assert!((20..=34).contains(&highlighted[0].abs_diff(128)));
                assert_eq!(hover.get_pixel(240, 120).0, [128, 128, 128, 255]);
            });
        }
        cx.update(close_all)
    })
}
#[test]
fn wheel_resizes_the_frame_without_a_followup_click() {
    probe::run(async |cx| {
        cx.update(|cx| {
            cx.set_reduce_motion(true);
            edit(cx).settings.theme = "light".into();
        });
        picture(cx).await;
        for steps in [-1_i32, -3, 6, -2, -20, 20] {
            visit(cx, |_, w, cx| {
                for _ in 0..steps.unsigned_abs() {
                    wheel(w, cx, steps.signum() as f32, false);
                }
            });
            probe::tick(cx).await;
            visit(cx, |v, w, cx| {
                let r = win::client(win::hwnd(w)).unwrap();
                assert_eq!(r, v.read(cx).bounds(w));
                let viewport = w.viewport_size().to_device_pixels(w.scale_factor());
                assert_eq!((viewport.width.0, viewport.height.0), (r.w(), r.h()));
                #[cfg(feature = "render-test")]
                {
                    // Inspect the last scene without forcing a new draw or dispatching input.
                    let frame = w.render_to_image().unwrap();
                    let (width, height) = frame.dimensions();
                    assert_eq!((width, height), (r.w() as u32, r.h() as u32));
                    assert_eq!(frame.get_pixel(width / 2, height / 2).0, [255; 4]);
                    for (x, y) in [
                        (0, height / 2),
                        (width - 1, height / 2),
                        (width / 2, 0),
                        (width / 2, height - 1),
                    ] {
                        let pixel = frame.get_pixel(x, y);
                        assert!(
                            pixel[0] < 255 && pixel[3] == 255,
                            "{steps}: {x},{y} {pixel:?}"
                        );
                    }
                }
            });
        }
        cx.update(close_all)
    })
}
#[test]
fn compositor_shadow_keeps_pin_client_area_exact() {
    use windows::Win32::Graphics::Dwm::*;
    probe::run(async |cx| {
        picture(cx).await;
        visit(cx, |v, w, cx| {
            let h = win::hwnd(w);
            assert_eq!(win::outer(h).unwrap(), v.read(cx).bounds(w));
            assert_eq!(win::client(h).unwrap(), v.read(cx).bounds(w));
            let mut enabled = windows::core::BOOL::default();
            unsafe {
                DwmGetWindowAttribute(
                    h,
                    DWMWA_NCRENDERING_ENABLED,
                    std::ptr::from_mut(&mut enabled).cast(),
                    size_of_val(&enabled) as u32,
                )
                .unwrap();
            }
            assert!(enabled.as_bool());
        });
        cx.update(close_all)
    })
}
#[test]
fn pin_opens_without_a_badge_and_only_shows_it_during_adjustments() {
    probe::run(async |cx| {
        picture(cx).await;
        let pin = visit(cx, |v, w, cx| {
            assert!(v.read(cx).hud.is_none());
            wheel(w, cx, 1., false);
            assert_eq!(v.read(cx).hud.as_deref(), Some("108%"));
            v
        });
        probe::until(cx, |cx| pin.read(cx).hud.is_none()).await;
        drop(pin);
        cx.update(|cx| {
            assert_eq!(state(cx).pins.stats(), (1, 0));
            close_all(cx)
        });
    })
}
#[test]
fn keyboard_and_wheel_restore_pixels_and_display_parameters_separately() {
    probe::run(async |cx| {
        picture(cx).await;
        let before = visit(cx, |v, w, cx| {
            wheel(w, cx, 1., false);
            wheel(w, cx, -1., true);
            assert_eq!(v.read(cx).hud.as_deref(), Some("92%"));
            assert_eq!(v.read(cx).transform.scale, 1.08);
            for k in ["r", "h", "g", "t", "m"] {
                chord(w, cx, k)
            }
            let pin = v.read(cx);
            assert!(pin.through && pin.small);
            assert!(pin.transform.flipped && pin.transform.gray);
            assert_eq!(pin.transform.rotation, 90);
            pin.transform
        });
        cx.update(close_all);
        probe::until(cx, |cx| state(cx).pins.restore.len() == 1).await;
        cx.update(restore);
        probe::until(cx, |cx| state(cx).pins.stats().0 == 1).await;
        probe::tick(cx).await;
        visit(cx, |v, w, cx| {
            assert_eq!(v.read(cx).transform, before);
            assert!(!v.read(cx).through && !v.read(cx).small);
            let img = v.read(cx).card.image().unwrap();
            assert_eq!(img.dimensions(), (600, 240));
            assert!(img.as_raw().iter().all(|&b| b == 255));
            chord(w, cx, "0");
            assert_eq!(v.read(cx).transform.scale, 1.);
            chord(w, cx, "escape");
        });
        probe::until(cx, |cx| state(cx).pins.restore.len() == 1).await;
    })
}
#[test]
fn text_note_supports_window_local_selection_without_dragging_pin() {
    probe::run(async |cx| {
        cx.update(|cx| open_card(cx, Payload::Text("Hello world 文字卡片\nnext line".into())));
        probe::until(cx, |cx| state(cx).pins.stats().0 == 1).await;
        probe::tick(cx).await;
        visit(cx, |v, w, cx| {
            let y = (30..70)
                .find(|y| {
                    // GPUI resolves hitboxes from the most recent pointer event.
                    let p = at(18., *y as f32);
                    moved(w, cx, p, false);
                    gpui_base::TextSelection::is_selectable_at(p, w, cx)
                })
                .unwrap() as f32
                + 8.;
            press(w, cx, at(16., y), 1, false);
            assert!(v.read(cx).drag_start.is_none());
            moved(w, cx, at(102., y), true);
            up(w, cx, at(102., y));
            let selection = gpui_base::TextSelection::selected_text(w, cx);
            assert!(
                selection.starts_with("Hello") && !selection.contains("next"),
                "{selection:?}"
            );
            press(w, cx, at(8., 9.), 1, false);
            assert!(v.read(cx).drag_start.is_some());
            up(w, cx, at(8., 9.));
        });
        cx.update(close_all);
    })
}
