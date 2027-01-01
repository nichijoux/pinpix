//! Real GPUI focus, keystrokes and text input handlers with a synthetic
//! UTF-16 composition. The OS keyboard layout and the input desktop are untouched.
use super::*;
use std::prelude::v1::test;

#[test]
fn marked_text_commits_once_then_escape_and_enter_return_to_the_overlay() {
    probe::run(async |cx| {
        cx.update(|cx| {
            let id = edit(cx).capture.begin().unwrap();
            let mut m = capture::monitors().into_iter().find(|m| m.primary).unwrap();
            m.bounds = Rect::xywh(m.bounds.l, m.bounds.t, 1360, 840);
            let pixels = RgbaImage::from_pixel(1360, 840, image::Rgba([22, 55, 88, 255]));
            present(cx, id, vec![Frozen::new(m, pixels)], vec![], pt(100, 145));
        });
        probe::until(cx, |cx| !state(cx).capture.windows.is_empty()).await;
        probe::tick(cx).await;
        let (h, v) = cx.update(|cx| {
            let h = state(cx).capture.windows[0];
            let v = probe::root::<Overlay>(h, cx);
            h.update(cx, |_, w, cx| {
                probe::click(w, cx, 170., 140.);
                assert!(v.read(cx).editor.selected);
                w.dispatch_keystroke(Keystroke::parse("t").unwrap(), cx);
                assert_eq!(v.read(cx).editor.tool, Tool::Text);
            })
            .unwrap();
            (h, v)
        });
        for submit in [true, false] {
            probe::tick(cx).await;
            let field = cx.update(|cx| {
                h.update(cx, |_, w, cx| {
                    probe::click(w, cx, 185., 145.);
                    v.read(cx).text.clone().unwrap()
                })
                .unwrap()
            });
            probe::tick(cx).await;
            let old = field.downgrade();
            cx.update(|cx| {
                h.update(cx, |_, w, cx| {
                    field.update(cx, |input, cx| {
                        assert!(input.focus_handle(cx).is_focused(w));
                        input.replace_text_in_range(None, "PP🚀 ", w, cx);
                        input.replace_and_mark_text_in_range(None, "pin", Some(3..3), w, cx);
                        assert_eq!(input.marked_text_range(w, cx), Some(5..8));
                        input.replace_and_mark_text_in_range(None, "pintu", Some(5..5), w, cx);
                        assert_eq!(input.marked_text_range(w, cx), Some(5..10));
                        input.replace_text_in_range(None, "拼图", w, cx);
                        assert_eq!(input.marked_text_range(w, cx), None);
                        assert_eq!(input.value().as_ref(), "PP🚀 拼图");
                    });
                    let key = if submit { "enter" } else { "escape" };
                    w.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
                })
                .unwrap();
            });
            drop(field);
            probe::until(cx, |cx| v.read(cx).text.is_none()).await;
            probe::tick(cx).await;
            cx.update(|cx| {
                assert!(old.upgrade().is_none());
                let overlay = v.read(cx);
                assert!(state(cx).history.entries().is_empty());
                assert!(state(cx).capture.active);
                assert!(overlay.editor.text_at.is_none());
                assert_eq!(overlay.editor.annotations.len(), 1);
                let text = &overlay.editor.annotations[0];
                assert_eq!(text.kind, Tool::Text);
                assert_eq!(text.text, "PP🚀 拼图");
                assert!(
                    h.update(cx, |_, w, cx| v.read(cx).focus.is_focused(w))
                        .unwrap()
                );
            });
        }
        probe::until(cx, |cx| {
            let o = v.read(cx);
            o.preview.is_some() && !o.rendering && o.editor.revision == o.rendered
        })
        .await;
        let expected = cx.update(|cx| {
            let o = v.read(cx);
            let pixels = o
                .selection()
                .render(&o.editor.annotations, &Overlay::style(cx));
            let (_, preview) = o.preview.as_ref().unwrap().layers().next().unwrap();
            assert!(pixels.pixels().any(|p| p.0 != [22, 55, 88, 255]));
            assert!(render_borrowed(&pixels).as_bytes(0) == preview.as_bytes(0));
            h.update(cx, |_, w, cx| {
                w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
            })
            .unwrap();
            pixels
        });
        drop(v);
        probe::until(cx, |cx| {
            !state(cx).capture.busy() && !state(cx).history.entries().is_empty()
        })
        .await;
        cx.update(|cx| {
            let items = state(cx).history.entries();
            assert_eq!(items.len(), 1);
            assert!(items[0].decode().unwrap() == *expected);
        });
    });
}
