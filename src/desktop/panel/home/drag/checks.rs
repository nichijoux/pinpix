use super::*;
use std::prelude::v1::test;

fn motion(position: Point<Pixels>) -> MouseMoveEvent {
    MouseMoveEvent {
        position,
        pressed_button: Some(MouseButton::Left),
        modifiers: Modifiers::default(),
    }
}

#[test]
fn retained_press_has_a_single_consumer_and_never_switches_rows() {
    let mut h = history::History::default();
    let img = RgbaImage::new(2, 1);
    let png = history::encode(&img).unwrap();
    let entry = Rc::new(h.record(&img, png.clone(), "A".into()).clone());
    let id = entry.id;
    let drag = Drag::default();
    let start = point(px(10.), px(40.));
    drag.begin(entry.clone(), start);
    assert!(drag.advance(&motion(point(px(6.), px(44.)))).is_none());
    assert!(!drag.released_on(id + 1));
    assert!(!drag.released_on(id));
    drag.begin(entry, start);
    h.clear();
    let far = motion(point(px(-80.), px(310.)));
    let held = drag.advance(&far).unwrap();
    assert_eq!(held.id, id);
    assert!(Arc::ptr_eq(&held.png, &png));
    assert!(drag.advance(&far).is_none());
    assert!(!drag.released_on(id));
    drop(held);
    assert_eq!(Arc::strong_count(&png), 1);
}

#[test]
fn captured_pointer_can_leave_home_before_first_move_without_clicking() {
    probe::run(async |cx| {
        cx.update(|cx| {
            let img = RgbaImage::new(144, 90);
            edit(cx)
                .history
                .record(&img, history::encode(&img).unwrap(), "one".into());
            show(cx, 0);
        });
        probe::until(cx, |cx| state(cx).panel.is_some()).await;
        let (h, v) = cx.update(|cx| {
            let h = state(cx).panel.unwrap();
            (h, probe::root::<Panel>(h, cx))
        });
        probe::until(cx, |cx| v.read(cx).home_list.bounds_for_item(1).is_some()).await;
        probe::tick(cx).await;
        for move_first in [false, true] {
            cx.update(|cx| {
                let panel = v.read(cx);
                let drag = panel.drag.clone();
                let bounds = panel.home_list.bounds_for_item(1).unwrap();
                let position = bounds.origin + point(px(90.), px(48.));
                let outside = point(px(-90.), px(-120.));
                h.update(cx, |_, w, cx| {
                    let button = MouseButton::Left;
                    w.dispatch_event(
                        PlatformInput::MouseDown(MouseDownEvent {
                            position,
                            button,
                            modifiers: Modifiers::default(),
                            click_count: 1,
                            first_mouse: false,
                        }),
                        cx,
                    );
                    assert_eq!(drag.0.borrow().as_ref().unwrap().entry.id, 1);
                    if move_first {
                        w.dispatch_event(PlatformInput::MouseMove(motion(outside)), cx);
                        assert!(drag.0.borrow().is_none());
                    }
                    w.dispatch_event(
                        PlatformInput::MouseUp(MouseUpEvent {
                            position: if move_first { position } else { outside },
                            button,
                            modifiers: Modifiers::default(),
                            click_count: 1,
                        }),
                        cx,
                    );
                })
                .unwrap();
            });
            probe::tick(cx).await;
            cx.update(|cx| {
                assert!(v.read(cx).drag.0.borrow().is_none());
                assert_eq!(state(cx).pins.stats().0, 0);
                assert_eq!(state(cx).history.entries().len(), 1);
            });
        }
    });
}
