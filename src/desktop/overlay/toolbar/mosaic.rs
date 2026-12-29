use super::*;
use pinpix::{canvas::pos, pin::Word};
use std::prelude::v1::test;

async fn selection(cx: &AsyncApp) -> Entity<Overlay> {
    cx.update(|cx| {
        let id = edit(cx).capture.begin().unwrap();
        let mut monitor = capture::monitors().into_iter().find(|m| m.primary).unwrap();
        monitor.bounds = Rect::xywh(monitor.bounds.l, monitor.bounds.t, 960, 600);
        let img = RgbaImage::from_pixel(960, 600, image::Rgba([35, 61, 92, 255]));
        present(
            cx,
            id,
            vec![Frozen::new(monitor, img)],
            vec![],
            pt(140, 150),
        );
    });
    probe::until(cx, |cx| !state(cx).capture.windows.is_empty()).await;
    cx.update(|cx| {
        let v = probe::root::<Overlay>(state(cx).capture.windows[0], cx);
        v.update(cx, |this, cx| {
            let e = &mut this.editor;
            e.region = Rect::xywh(120, 120, 400, 200);
            e.selected = true;
            e.append([paint::Annotation {
                kind: Tool::Rect,
                filled: true,
                end: pos(400., 200.),
                color: [0, 0, 0, 255],
                ..Default::default()
            }]);
            cx.notify();
        });
        v
    })
}

#[test]
fn error_and_no_match_leave_the_previous_undo_record_intact() {
    probe::run(async |cx| {
        let v = selection(cx).await;
        for fail in [true, false] {
            cx.update(|cx| {
                v.update(cx, |this, cx| {
                    this.mosaic_with(cx, move |base, _| {
                        assert_eq!(base.dimensions(), (400, 200));
                        assert_eq!(base.get_pixel(10, 10).0, [35, 61, 92, 255]);
                        anyhow::ensure!(!fail, "missing test language");
                        Ok(vec![])
                    });
                    this.mosaic_with(cx, |_, _| panic!("a second request was started"));
                })
            });
            probe::until(cx, |cx| {
                v.read(cx).mosaic.is_none() && state(cx).toast.is_some()
            })
            .await;
            cx.update(|cx| {
                let text = toast::contents(cx).0;
                if fail {
                    assert!(
                        text.contains("自动打码需要本地 OCR")
                            && text.contains("missing test language")
                    );
                } else {
                    assert_eq!(text, t(cx, "toast.no_sensitive"));
                }
                v.update(cx, |this, _| {
                    assert_eq!(this.editor.annotations.len(), 1);
                    this.editor.undo();
                    assert!(this.editor.annotations.is_empty());
                    this.editor.redo();
                    assert_eq!(this.editor.annotations.len(), 1);
                });
            });
        }
    });
}

#[test]
fn stale_rectangle_and_polygon_with_same_bounds_are_discarded() {
    probe::run(async |cx| {
        let v = selection(cx).await;
        let original = cx.update(|cx| state(cx).toast_id);
        for test_mask in [false, true] {
            cx.update(|cx| {
                v.update(cx, |this, cx| {
                    this.editor.region = Rect::xywh(120, 120, 400, 200);
                    if test_mask {
                        this.editor.shape = Shape::Polygon;
                        this.editor.contour =
                            vec![pos(120., 120.), pos(520., 120.), pos(120., 320.)];
                    }
                    this.mosaic_with(cx, move |base, _| {
                        assert_eq!(
                            base.get_pixel(375, 185).0[3],
                            if test_mask { 0 } else { 255 }
                        );
                        Ok(vec![Word {
                            text: "test@example.org".into(),
                            line: 0,
                            rect: Rect::xywh(20, 20, 120, 24),
                        }])
                    });
                    // Change the selection in the same UI turn as dispatch so
                    // the worker's result always reaches a different crop.
                    if test_mask {
                        this.editor.contour[0] = pos(520., 320.);
                        assert_eq!(paint::bounds(&this.editor.contour), this.editor.region);
                    } else {
                        this.editor.region = this.editor.region.shift(pt(1, 0));
                    }
                });
            });
            probe::until(cx, |cx| v.read(cx).mosaic.is_none()).await;
            cx.update(|cx| {
                assert_eq!(state(cx).toast_id, original);
                assert_eq!(v.read(cx).editor.annotations.len(), 1);
                assert!(state(cx).history.entries().is_empty());
            });
        }
    });
}
