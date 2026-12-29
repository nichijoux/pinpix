use super::*;
use pinpix::geometry::pt;
use std::prelude::v1::test;

#[test]
fn card_window_uses_display_scale_on_open_and_restore() {
    probe::run(async |cx| {
        // Real HWNDs on the private desktop, with the primary display's DPI.
        let scale = capture::at(pt(0, 0)).unwrap().scale;
        for (card, x, y) in [
            (Payload::Text("PinPix".into()), 160., 140.),
            (Payload::Color([7, 8, 9]), 180., 160.),
            (Payload::File("sample.png".into()), 180., 180.),
        ] {
            let expected = pt((x * scale).round() as i32, (y * scale).round() as i32);
            cx.update(|cx| open_card(cx, card));
            for restored in [false, true] {
                if restored {
                    cx.update(restore);
                }
                probe::until(cx, |cx| state(cx).pins.stats() == (1, 0)).await;
                probe::tick(cx).await;
                cx.update(|cx| {
                    let h = state(cx).pins.live[0].window;
                    h.update(cx, |view, w, cx| {
                        let pin = view.downcast::<Pin>().ok().unwrap();
                        let hwnd = win::hwnd(w);
                        let actual = win::client(hwnd).unwrap();
                        println!(
                            "PIN_DPI,{x},{y},{scale},{restored},{},{}",
                            actual.l, actual.t
                        );
                        assert_eq!(actual.start(), expected);
                        assert_eq!(pin.read(cx).transform.position, expected);
                        assert_eq!(pin.read(cx).bounds(w), actual);
                        if !restored {
                            win::move_top(hwnd, actual.shift(pt(37, 19))).unwrap();
                        }
                    })
                    .unwrap();
                });
                probe::tick(cx).await;
                cx.update(|cx| {
                    let h = state(cx).pins.live[0].window;
                    dispatch(cx, h, Action::Close);
                });
                probe::until(cx, |cx| state(cx).pins.live.is_empty()).await;
            }
        }
    });
}
