use super::*;
use pinpix::geometry::rect;
use std::prelude::v1::test;

fn monitor(bounds: Rect, scale: f32, primary: bool) -> Monitor {
    Monitor {
        id: if primary { 1 } else { 2 },
        name: "Synthetic".into(),
        bounds,
        work: bounds,
        primary,
        scale,
    }
}
fn frame(m: Monitor) -> Frozen {
    let b = m.bounds;
    Frozen::new(
        m,
        RgbaImage::from_pixel(b.w() as _, b.h() as _, image::Rgba([36, 61, 92, 255])),
    )
}

#[test]
fn fallback_and_negative_origin_one_pixel_snap_for_all_scales() {
    let frames = [
        frame(monitor(rect(-360, -300, 0, -100), 0., false)),
        frame(monitor(rect(0, 0, 960, 600), 1.5, true)),
    ];
    assert_eq!(preferred(&frames, pt(-10, -200)), 0);
    assert_eq!(frames[0].monitor.scale, 1.);
    assert_eq!(
        pt(-10, -200) - frames[0].monitor.bounds.start(),
        pt(350, 100)
    );
    assert_eq!(preferred(&frames, pt(-10, 25)), 1);
    assert_eq!(Pt::from_dip(101., 121., 1.5), pt(152, 182));
    assert_eq!(Pt::from_dip(639., 399., 1.5), pt(959, 599));
    let right = rect(0, 0, 1200, 900);
    let left = rect(-1000, -200, 0, 600);
    for (scale, edge) in [(1.25, 102), (1.5, 103), (2., 103)] {
        let scene = [Node {
            title: "Cross-monitor".into(),
            bounds: rect(left.l + edge, 30, 300, 350),
            ..Default::default()
        }];
        let mut a = Editor::new(left);
        let mut b = Editor::new(right);
        let focus = Focus {
            active: Cell::new(1),
            locked: Cell::new(false),
            options: Cell::new(None),
        };
        let from_dip = |x: i32| Pt::from_dip(x as f32 / scale, 300. / scale, scale);
        a.snap_at(&scene, from_dip(edge));
        assert_eq!(a.snap, rect(edge, 230, 1000, 550));
        assert_eq!(a.title, "Cross-monitor");
        a.motion(&scene, from_dip(edge - 1));
        assert_eq!(a.snap, left.local());
        assert!(focus.activate(0, &mut b));
        b.press(&scene, pt(100, 100), false, 1.);
        focus.remember(&b);
        assert!(!focus.activate(1, &mut a));
        assert_eq!(b.release(pt(100, 100), false), Reply::Selected);
        focus.remember(&b);
        assert_eq!(b.region, rect(0, 30, 300, 350));
        assert!(!focus.activate(1, &mut a));
        b.right(&scene, pt(500, 500));
        focus.remember(&b);
        assert!(!b.selected && b.snap == right);
        assert!(focus.activate(1, &mut a));
    }
}

fn update<R>(
    cx: &AsyncApp,
    i: usize,
    op: impl FnOnce(Entity<Overlay>, &mut Window, &mut App) -> R,
) -> R {
    cx.update(|cx| {
        let h = state(cx)
            .capture
            .windows
            .iter()
            .copied()
            .collect::<Vec<_>>();
        for h in h {
            let v = probe::root::<Overlay>(h, cx);
            if v.read(cx).i == i {
                return h.update(cx, |_, w, cx| op(v, w, cx)).unwrap();
            }
        }
        panic!("missing screen {i}")
    })
}
fn moved(w: &mut Window, cx: &mut App, p: Pt) {
    let sc = w.scale_factor();
    w.dispatch_event(
        PlatformInput::MouseMove(MouseMoveEvent {
            position: point(px(p.x as f32 / sc), px(p.y as f32 / sc)),
            pressed_button: None,
            modifiers: Default::default(),
        }),
        cx,
    );
}
fn right(w: &mut Window, cx: &mut App) {
    w.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Right,
            position: point(px(54.), px(94.)),
            click_count: 1,
            first_mouse: false,
            modifiers: Default::default(),
        }),
        cx,
    );
}
#[test]
fn two_hwnds_share_shape_color_and_snap_then_reject_late_input() {
    probe::run(async |cx| {
        let (rev, weak) = cx.update(|cx| {
            let rev = edit(cx).capture.begin().unwrap();
            let frames = vec![
                frame(monitor(rect(-1000, -200, 0, 600), 1.25, false)),
                frame(monitor(rect(0, 0, 960, 600), 1., true)),
            ];
            let weak = frames
                .iter()
                .map(|f| Arc::downgrade(&f.rgba))
                .collect::<Vec<_>>();
            present(cx, rev, frames, vec![], pt(-330, 110));
            (rev, weak)
        });
        probe::until(cx, |cx| state(cx).capture.windows.len() == 2).await;
        probe::tick(cx).await;
        update(cx, 0, |v, w, cx| {
            moved(w, cx, pt(500, 300));
            assert!(v.read(cx).active());
            for k in ["space", "shift-c", "ctrl-tab"] {
                w.dispatch_keystroke(Keystroke::parse(k).unwrap(), cx);
            }
            assert_eq!(v.read(cx).editor.shape, Shape::Freehand);
        });
        update(cx, 1, |v, w, cx| {
            moved(w, cx, pt(350, 250));
            let view = v.read(cx);
            assert!(view.active());
            assert_eq!(view.editor.color_mode, 1);
            assert_eq!(view.editor.shape, Shape::Freehand);
            assert!(!view.editor.snap_enabled);
            for k in ["space", "ctrl-tab", "ctrl-tab"] {
                w.dispatch_keystroke(Keystroke::parse(k).unwrap(), cx);
            }
            probe::click(w, cx, 220., 195.);
            assert!(v.read(cx).editor.selected);
        });
        update(cx, 0, |v, w, cx| {
            moved(w, cx, pt(150, 210));
            assert!(!v.read(cx).active());
        });
        update(cx, 1, |v, w, cx| {
            right(w, cx);
            assert!(!v.read(cx).editor.selected);
            right(w, cx);
            assert!(!state(cx).capture.matches(rev));
            probe::click(w, cx, 300., 260.);
            assert!(!v.read(cx).editor.selected);
        });
        probe::until(cx, |cx| {
            state(cx).capture.windows.is_empty() && weak.iter().all(|x| x.upgrade().is_none())
        })
        .await;
        cx.update(|cx| {
            assert!(state(cx).history.entries().is_empty());
            let id = edit(cx).capture.begin().unwrap();
            failed(cx, rev, anyhow::anyhow!("stale"));
            assert!(state(cx).capture.matches(id));
            failed(cx, id, anyhow::anyhow!("synthetic capture error"));
            assert!(!state(cx).capture.active);
            assert!(edit(cx).capture.begin().is_some());
            dismiss(cx)
        });
    })
}

#[cfg(feature = "render-test")]
#[test]
fn direct3d_loupe_all_cells_reticle_and_outside_edge() {
    probe::run(async |cx| {
        cx.update(|cx| {
            let id = edit(cx).capture.begin().unwrap();
            let m = monitor(rect(0, 0, 960, 600), 1.5, true);
            let mut base = RgbaImage::from_pixel(960, 600, image::Rgba([217, 231, 246, 255]));
            for y in 0..11 {
                for x in 0..11 {
                    base.put_pixel(
                        147 + x,
                        177 + y,
                        image::Rgba([(18 * x + 5) as u8, (20 * y + 4) as u8, 92, 255]),
                    );
                }
            }
            base.put_pixel(959, 599, image::Rgba([99, 0, 0, 255]));
            present(cx, id, vec![Frozen::new(m, base)], vec![], pt(152, 182));
        });
        probe::until(cx, |cx| state(cx).capture.windows.len() == 1).await;
        probe::tick(cx).await;
        update(cx, 0, |v, w, cx| {
            let sc = w.scale_factor();
            let hover = Pt::from_dip(101., 121., 1.5);
            moved(w, cx, hover);
            let view = v.read(cx);
            assert_eq!(view.editor.cursor, pt(152, 182));
            assert_eq!(view.color(), "#5F685C");
            let image = super::super::render::readback("loupe", w, cx);
            let sample =
                |image: &RgbaImage, x: f32, y: f32| image.get_pixel((x * sc) as _, (y * sc) as _).0;
            let x0 = hover.x as f32 / sc + 29.5;
            let y0 = hover.y as f32 / sc + 29.5;
            for y in 0..11 {
                for x in 0..11 {
                    assert_eq!(
                        sample(&image, x0 + 11. * x as f32, y0 + 11. * y as f32),
                        [(18 * x + 5) as u8, (20 * y + 4) as u8, 92, 255],
                        "cell {x},{y}"
                    );
                }
            }
            let last = Pt::from_dip(639., 399., 1.5);
            moved(w, cx, last);
            assert_eq!(v.read(cx).color(), "#630000");
            let edge = super::super::render::readback("loupe-edge", w, cx);
            assert_eq!(
                sample(
                    &edge,
                    last.x as f32 / sc - 149. + 9.5 + 66.,
                    last.y as f32 / sc - 199. + 9.5 + 55.
                ),
                [17, 18, 20, 255]
            );
        });
        cx.update(dismiss);
    });
}

#[test]
fn late_panes_refine_hover_but_never_change_a_press_or_selection() {
    probe::run(async |cx| {
        let bounds = rect(0, 0, 960, 600);
        let pos = pt(120, 100);
        let tree = cx.update(|cx| {
            let id = edit(cx).capture.begin().unwrap();
            let tree = cx.new(|_| {
                vec![Node {
                    id: 1,
                    bounds,
                    ..Default::default()
                }]
            });
            present_session(
                cx,
                id,
                vec![frame(monitor(bounds, 1., true))],
                tree.clone(),
                pos,
            );
            tree
        });
        probe::until(cx, |cx| !state(cx).capture.windows.is_empty()).await;
        let overlay = cx.update(|cx| probe::root::<Overlay>(state(cx).capture.windows[0], cx));
        let refine = |area| {
            cx.update(|cx| {
                tree.update(cx, |nodes, cx| {
                    nodes[0].attach(&[(1, area)]);
                    cx.notify();
                })
            })
        };
        let pane = rect(20, 20, 350, 310);
        cx.update(|cx| {
            overlay.update(cx, |v, cx| {
                v.editor.snap_at(tree.read(cx), pos);
                assert_eq!(v.editor.snap, bounds);
            })
        });
        refine(pane);
        cx.update(|cx| {
            overlay.update(cx, |v, cx| {
                assert_eq!(v.editor.snap, pane);
                v.editor.press(tree.read(cx), pos, false, 1.);
            })
        });
        refine(rect(40, 40, 300, 280));
        cx.update(|cx| {
            overlay.update(cx, |v, _| {
                assert_eq!(v.editor.snap, pane);
                v.editor.release(pos, false);
                assert_eq!(v.editor.region, pane);
            })
        });
        refine(rect(55, 55, 220, 220));
        cx.update(|cx| {
            assert_eq!(overlay.read(cx).editor.region, pane);
            overlay.update(cx, |v, _| {
                v.editor.region = bounds;
                assert!(Arc::ptr_eq(&v.selection().pixels(), &v.frame.rgba));
                v.editor.region = pane;
                assert_eq!(v.selection().pixels().dimensions(), (330, 290));
            });
            dismiss(cx)
        })
    });
}
