use super::*;
use pinpix::{
    geometry::pt,
    pin::{Word, characters},
};
use std::prelude::v1::test;
use windows::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowLongPtrW, WS_EX_TRANSPARENT};

fn send(cx: &AsyncApp, f: impl FnOnce(&mut Pin, &mut Window, &mut Context<Pin>)) {
    cx.update(|cx| {
        let handle = state(cx).pins.live.last().unwrap().window;
        handle
            .update(cx, |root, w, cx| {
                root.downcast::<Pin>()
                    .ok()
                    .unwrap()
                    .update(cx, |pin, cx| f(pin, w, cx))
            })
            .unwrap()
    })
}

#[test]
fn pending_pin_can_close_restore_and_close_again_before_encoding() {
    probe::run(async |cx| {
        let (tx, rx) = std::sync::mpsc::channel();
        let weak = cx.update(|cx| {
            let base = Arc::new(RgbaImage::from_pixel(
                320,
                240,
                image::Rgba([11, 22, 33, 255]),
            ));
            let weak = Arc::downgrade(&base);
            let stamp = edit(cx).history.reserve();
            capture_with(
                cx,
                base,
                pt(80, 90),
                "pending".into(),
                stamp,
                move |image| {
                    rx.recv_timeout(Duration::from_secs(12)).unwrap();
                    history::PreparedPin::new(image)
                },
            );
            weak
        });
        for i in 0..2 {
            probe::until(cx, |cx| state(cx).pins.stats().0 == 1).await;
            send(cx, |pin, w, cx| {
                assert_eq!(pin.card.image().unwrap()[(1, 1)].0, [11, 22, 33, 255]);
                assert!(state(cx).history.entries().is_empty());
                pin.action(Action::Close, w, cx);
            });
            probe::until(cx, |cx| state(cx).pins.restore.len() == 1).await;
            if i == 0 {
                cx.update(restore);
            }
        }
        cx.update(|cx| edit(cx).history.clear());
        tx.send(()).unwrap();
        probe::until(cx, |cx| {
            state(cx).pins.encoding.is_empty() && weak.upgrade().is_none()
        })
        .await;
        cx.update(|cx| {
            let s = edit(cx);
            assert!(s.history.entries().is_empty());
            let (item, _) = s.pins.restore.pop().unwrap().unwrap();
            assert!(matches!(
                item,
                Payload::Image {
                    original: Some(_),
                    ..
                }
            ));
            assert_eq!(item.image().unwrap()[(1, 1)].0, [11, 22, 33, 255]);
            assert!(s.pins.restore.is_empty());
        });
    });
}
#[test]
fn transform_select_recover_and_restore() {
    probe::run(async |cx| {
        let image = cx.update(|cx| {
            let base = Arc::new(RgbaImage::from_pixel(
                640,
                360,
                image::Rgba([12, 34, 56, 255]),
            ));
            let weak = Arc::downgrade(&base);
            captured(cx, base, pt(50, 60), "test".into());
            assert!(state(cx).history.entries().is_empty());
            weak
        });
        probe::until(cx, |cx| !state(cx).history.entries().is_empty()).await;
        let png = cx.update(|cx| Arc::downgrade(&state(cx).history.entries()[0].png));
        probe::until(cx, |cx| state(cx).pins.stats() == (1, 0)).await;
        probe::tick(cx).await;
        send(cx, |this, w, cx| {
            assert_eq!(win::client(win::hwnd(w)).unwrap(), this.bounds(w));
            assert!(Arc::ptr_eq(
                &this.clipboard_png().unwrap(),
                &png.upgrade().unwrap()
            ));
            this.marks.push(Annotation::default());
            assert!(this.clipboard_png().is_none());
            this.marks.clear();
            this.words.chars = characters(&[Word {
                text: "选字".into(),
                rect: Rect::xywh(5, 17, 40, 20),
                line: 1,
            }]);
            this.words.select_line(1);
            assert_eq!(this.words.text(), "选字");
            this.sync_bar(w, cx);
            cx.notify();
        });
        probe::tick(cx).await;
        send(cx, |this, w, cx| {
            assert!(this.bar.is_some());
            this.action(Action::Mark(Mark::Highlight), w, cx);
            assert!(!this.words.marks.is_empty());
            this.action(Action::Annotate, w, cx);
            assert!(this.annotating);
            this.action(Action::Escape, w, cx);
            assert!(!this.annotating);
            for a in [
                Action::Rotate,
                Action::Flip,
                Action::Gray,
                Action::Small,
                Action::Small,
                Action::Pass,
            ] {
                this.action(a, w, cx);
            }
            assert_ne!(
                unsafe { GetWindowLongPtrW(win::hwnd(w), GWL_EXSTYLE) } as u32
                    & WS_EX_TRANSPARENT.0,
                0
            );
            assert_eq!(state(cx).pins.stats(), (1, 1));
            assert!(this.bar.is_none());
        });
        cx.update(recover);
        let window = cx.update(|cx| state(cx).pins.live[0].window.downcast::<Pin>().unwrap());
        probe::until(cx, |cx| window.read(cx).unwrap().render_stop.is_none()).await;
        send(cx, |this, w, cx| {
            assert!(!this.through);
            let pixels = this.texture.as_ref().unwrap().as_bytes(0).unwrap();
            assert_eq!(&pixels[..4], &[29, 29, 29, 255]);
            assert_eq!(
                unsafe { GetWindowLongPtrW(win::hwnd(w), GWL_EXSTYLE) } as u32
                    & WS_EX_TRANSPARENT.0,
                0
            );
            edit(cx).history.clear();
            this.action(Action::Close, w, cx);
        });
        probe::until(cx, |cx| {
            state(cx).pins.stats() == (0, 0) && state(cx).pins.restore.len() == 1
        })
        .await;
        assert!(image.upgrade().is_none());
        assert!(png.upgrade().is_some());
        cx.update(restore);
        probe::until(cx, |cx| state(cx).pins.stats() == (1, 0)).await;
        send(cx, |this, w, cx| {
            assert_eq!(this.transform.rotation, 90);
            assert!(this.transform.flipped && this.transform.gray && !this.through && !this.small);
            assert!(this.words.marks.is_empty());
            assert_eq!(
                this.card.image().unwrap().get_pixel(3, 4).0,
                [12, 34, 56, 255]
            );
            assert_eq!(this.bounds(w).w(), 360);
            assert!(state(cx).pins.restore.is_empty());
        });
        cx.update(|cx| {
            open_card(cx, Payload::Color([1, 2, 3]));
            open_card(cx, Payload::Text("demo".into()));
            open_card(cx, Payload::File("f.txt".into()));
        });
        probe::until(cx, |cx| state(cx).pins.stats() == (4, 0)).await;
        cx.update(close_all);
        probe::until(cx, |cx| state(cx).pins.stats() == (0, 0)).await;
        cx.update(|cx| {
            assert_eq!(state(cx).pins.restore.len(), 4);
            edit(cx).pins.restore = Restore::default();
        });
        assert!(png.upgrade().is_none());
    })
}
