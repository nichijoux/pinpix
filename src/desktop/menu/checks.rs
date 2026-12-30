use super::*;
use pinpix::{
    geometry::{pt, rect},
    pin::Payload,
};
use std::{cell::Cell, prelude::v1::test};

#[test]
fn dpi_cursor_work_area_and_shadow_edges() {
    let work = rect(0, 0, 1920, 1080);
    assert_eq!(
        place(pt(400, 300), work, 1.5, 200., 300., 10.),
        rect(385, 285, 715, 765)
    );
    assert_eq!(
        place(pt(1900, 1050), work, 1., 200., 300., 10.),
        rect(1690, 740, 1910, 1060)
    );
    let left = rect(-1920, 0, 0, 1080);
    assert_eq!(
        place(pt(-100, 900), left, 1., 200., 300., 10.),
        rect(-310, 590, -90, 910)
    );
    assert_eq!(
        place(pt(-1910, 10), left, 0., 200., 300., 10.),
        rect(-1920, 0, -1700, 320)
    );
}

fn key(cx: &mut App, h: AnyWindowHandle, k: &'static str) {
    h.update(cx, |_, w, cx| {
        w.dispatch_keystroke(Keystroke::parse(k).unwrap(), cx);
    })
    .unwrap();
}
fn view(cx: &mut App, h: AnyWindowHandle) -> Entity<Menu> {
    h.update(cx, |r, _, _| r.downcast::<Menu>().ok().unwrap())
        .unwrap()
}
async fn ready(cx: &AsyncApp) -> AnyWindowHandle {
    probe::until(cx, |cx| state(cx).menu.window.is_some()).await;
    probe::tick(cx).await;
    cx.update(|cx| state(cx).menu.window.unwrap())
}
fn moved(cx: &mut App, h: AnyWindowHandle, x: f32, y: f32) {
    h.update(cx, |_, w, cx| {
        w.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position: point(px(x), px(y)),
                pressed_button: None,
                modifiers: Modifiers::default(),
            }),
            cx,
        );
    })
    .unwrap()
}
#[test]
#[cfg(feature = "render-test")]
fn options_have_transparent_rounded_corners_and_clickable_rows() {
    probe::run(async |cx| {
        let selected = Rc::new(Cell::new(false));
        cx.update(|cx| {
            cx.set_reduce_motion(true);
            let selected = selected.clone();
            show(
                cx,
                pt(200, 200),
                vec![
                    Item::new("默认接口", "server", move |_| selected.set(true)),
                    Item::new("备用接口", "server", |_| panic!("wrong row")),
                ],
            );
        });
        let h = ready(cx).await;
        cx.update(|cx| {
            h.update(cx, |_, w, cx| {
                let frame = crate::desktop::render::readback("ai-options", w, cx);
                let inset = ((SHADOW_PAD + 1.) * w.scale_factor()).round() as u32;
                assert!(frame.get_pixel(inset, inset)[3] < 128);
                assert!(frame.get_pixel(frame.width() / 2, inset + 3)[3] >= 245);
                probe::click(w, cx, SHADOW_PAD + 50., SHADOW_PAD + 20.);
            })
            .unwrap();
        });
        probe::until(cx, |cx| state(cx).menu.window.is_none()).await;
        assert!(selected.get());
    })
}
#[test]
fn menu_focus_keyboard_pointer_and_dismiss_before_action() {
    probe::run(async |cx| {
        for trigger in ["enter", "space", "escape", "outside"] {
            let calls = Rc::new(Cell::new(0));
            cx.update(|cx| {
                let action = calls.clone();
                let items = vec![
                    Item::line(),
                    Item::new("one", "pin", move |cx| {
                        assert!(cx.windows().is_empty());
                        action.set(action.get() + 1);
                    }),
                    Item::new("disabled", "check", |_| panic!("disabled")).enabled(false),
                    Item::line(),
                    Item::new("two", "copy", |_| panic!("wrong row")),
                ];
                present(cx, pt(100, 100), items, Kind::Tray);
            });
            let h = ready(cx).await;
            cx.update(|cx| {
                let v = view(cx, h);
                for (k, index) in [("up", 4), ("down", 1), ("down", 4), ("up", 1)] {
                    key(cx, h, k);
                    assert_eq!(v.read(cx).selected, Some(index));
                }
                moved(cx, h, 81., 14. + 6. + 9. + 28. + 28. + 9. + 14.);
                assert_eq!(v.read(cx).selected, Some(4));
                moved(cx, h, 81., 43.);
                assert_eq!(v.read(cx).selected, Some(1));
                key(cx, h, "down");
                assert_eq!(v.read(cx).selected, Some(4));
                moved(cx, h, 82., 43.);
                assert_eq!(v.read(cx).selected, Some(1));
                if trigger == "outside" {
                    h.update(cx, |_, w, cx| probe::click(w, cx, 5., 8.))
                        .unwrap();
                } else {
                    key(cx, h, trigger);
                }
            });
            probe::until(cx, |cx| {
                state(cx).menu.window.is_none() && cx.windows().is_empty()
            })
            .await;
            assert_eq!(
                calls.get(),
                usize::from(matches!(trigger, "enter" | "space"))
            );
        }
    })
}
fn right(cx: &mut App, h: AnyWindowHandle, down: bool, inside: bool) {
    h.update(cx, |_, w, cx| {
        let position = point(px(if inside { 20. } else { -4. }), px(20.));
        let button = MouseButton::Right;
        let modifiers = Modifiers::default();
        let ev = if down {
            PlatformInput::MouseDown(MouseDownEvent {
                button,
                modifiers,
                position,
                click_count: 1,
                first_mouse: false,
            })
        } else {
            PlatformInput::MouseUp(MouseUpEvent {
                button,
                modifiers,
                position,
                click_count: 1,
            })
        };
        w.dispatch_event(ev, cx);
    })
    .unwrap()
}
async fn open_pin(cx: &AsyncApp, item: Payload) -> AnyWindowHandle {
    cx.update(|cx| pins::open_card(cx, item));
    probe::until(cx, |cx| {
        state(cx).pins.stats().0 == 1 && cx.windows().len() == 1
    })
    .await;
    probe::tick(cx).await;
    cx.update(|cx| cx.windows()[0])
}
#[test]
fn right_button_release_all_kinds_and_owner_close() {
    probe::run(async |cx| {
        for card in [
            Payload::Image {
                base: Arc::new(RgbaImage::new(240, 180)),
                original: None,
            },
            Payload::Text("Pinned note".into()),
            Payload::Color([0, 122, 255]),
            Payload::File("demo.png".into()),
        ] {
            let image = card.image().is_some();
            let h = open_pin(cx, card).await;
            cx.update(|cx| {
                let id = state(cx).menu.generation;
                right(cx, h, true, true);
                right(cx, h, false, false);
                assert_eq!(state(cx).menu.generation, id);
                right(cx, h, true, true);
                assert_eq!(state(cx).menu.generation, id);
                right(cx, h, false, true);
                assert_eq!(state(cx).menu.generation, id + 1);
            });
            let menu = ready(cx).await;
            cx.update(|cx| {
                let widget = view(cx, menu);
                let rows = &widget.read(cx).items;
                assert_eq!(rows.last().unwrap().label, t(cx, "pin.menu_close"));
                if image {
                    assert_eq!(rows[2].label, t(cx, "pin.menu_annotate"));
                    assert!(
                        !rows
                            .iter()
                            .find(|e| e.label == t(cx, "pin.menu_reset_size"))
                            .unwrap()
                            .enabled
                    );
                }
                assert_eq!(state(cx).menu.owner, Some(h.window_id()));
                close(Some(h), cx);
            });
            probe::until(cx, |cx| {
                state(cx).pins.stats().0 == 0
                    && state(cx).menu.window.is_none()
                    && cx.windows().is_empty()
            })
            .await;
        }
    });
}

#[test]
fn tray_order_checked_state_and_recovery_action() {
    probe::run(async |cx| {
        cx.update(|cx|{
            let s=edit(cx);
            s.lang=Language::English;
            s.settings.hotkeys.restore_pin="Alt+7".into();
            s.settings.delay_seconds=11;
            let items=tray_items(cx);
            let list=items.iter().filter(|i|i.action.is_some()).map(|it|{
                assert!(it.enabled);
                format!("{} {}",it.label,it.hint).trim().to_string()
            }).collect::<Vec<_>>().join("|");
            assert_eq!(list,"Area Capture Ctrl+1|Scroll Capture Ctrl+Shift+L|Record Ctrl+Shift+G|Fullscreen Ctrl+Shift+S|11s Delay Capture Ctrl+Shift+D|Pin Clipboard Ctrl+2|Restore Pin Alt+7|QR Code…|Workspace|Settings…|Check Updates…|Quit");
            edit(cx).lang=Language::Chinese;
        });
        let h = open_pin(cx, Payload::Text("sample".into())).await;
        cx.update(|cx| {
            key(cx, h, "t");
            pins::open_card(cx, Payload::Color([2, 3, 4]));
            edit(cx).updates.release = Some(Arc::new(pinpix::update::Release {
                version: "1.2.3".into(),
                ..Default::default()
            }));
        });
        probe::until(cx, |cx| state(cx).pins.stats() == (2, 1)).await;
        cx.update(|cx| {
            let items = tray_items(cx);
            let recover = items
                .iter()
                .find(|i| i.label == "取消贴图穿透 (1)")
                .unwrap();
            assert!(recover.checked);
            let all = items
                .iter()
                .find(|i| i.label == "关闭全部贴图 (2)")
                .unwrap();
            assert!(all.danger);
            assert!(
                items
                    .iter()
                    .any(|i| i.label == "更新至 v1.2.3…" && i.action.is_some())
            );
            recover.action.as_ref().unwrap()(cx);
            assert_eq!(state(cx).pins.stats(), (2, 0));
            assert!(!tray_items(cx).iter().any(|i| i.label == recover.label));
            all.action.as_ref().unwrap()(cx);
        });
        probe::until(cx, |cx| state(cx).pins.stats().0 == 0).await;
        cx.update(|cx| {
            assert!(
                !tray_items(cx)
                    .iter()
                    .any(|i| i.label.starts_with("关闭全部贴图"))
            )
        });
    })
}
