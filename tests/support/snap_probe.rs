//! The real UIA provider and client share a private process-owned desktop.
//! Only the known synthetic HWND is passed to the production UIA traversal.
use super::*;
use pinpix::{
    geometry::Rect,
    native::snapshot,
    snap::{self, Node},
};
use std::prelude::v1::test;
use windows::Win32::{
    System::{StationsAndDesktops::*, Threading::GetCurrentThreadId},
    UI::WindowsAndMessaging::GetWindowThreadProcessId,
};

struct Fixture;
impl Render for Fixture {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(rgb(0xffffff)).p(px(26.)).child(
            div()
                .id("parent")
                .role(Role::Pane)
                .aria_label("Pane")
                .w(px(336.))
                .h(px(196.))
                .p(px(24.))
                .child(
                    div()
                        .id("list")
                        .role(Role::List)
                        .aria_label("List")
                        .w(px(182.))
                        .h(px(86.))
                        .child(
                            div()
                                .id("button")
                                .role(Role::Button)
                                .aria_label("Inside")
                                .w(px(92.))
                                .h(px(46.))
                                .child("Inside")
                                .on_click(|_, _, _| {}),
                        ),
                ),
        )
    }
}

#[test]
fn real_control_view_panes_are_clipped_and_snapped_in_physical_pixels() {
    probe::run(async |cx| {
        cx.update(|cx| {
            open(
                kit::tool_options(cx, "Synthetic", 510., 380., 460., 340.),
                cx,
                |_, cx| cx.new(|_| Fixture),
            )
        });
        probe::until(cx, |cx| cx.windows().len() == 1).await;
        let h = cx.update(|cx| cx.windows()[0]);
        control_probe::click(cx, h, "Inside").await;
        probe::tick(cx).await;
        let (desktop, id, bounds, scale) = cx.update(|cx| {
            h.update(cx, |_, w, _| {
                let window = win::hwnd(w);
                let mut pid = 0;
                let tid = unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
                assert_eq!(pid, std::process::id());
                assert_eq!(tid, unsafe { GetCurrentThreadId() });
                (
                    unsafe { GetThreadDesktop(tid).unwrap().0 as usize },
                    window.0 as usize,
                    win::client(window).unwrap(),
                    w.scale_factor(),
                )
            })
            .unwrap()
        });
        let parent = Rect::xywh(
            bounds.l + (26. * scale) as i32,
            bounds.t + (26. * scale) as i32,
            (336. * scale) as i32,
            (196. * scale) as i32,
        );
        let nested = Rect::xywh(
            bounds.l + (50. * scale) as i32,
            bounds.t + (50. * scale) as i32,
            (182. * scale) as i32,
            (86. * scale) as i32,
        );
        let (finish, rx) = async_channel::bounded(1);
        std::thread::spawn(move || {
            unsafe { SetThreadDesktop(HDESK(desktop as _)).unwrap() };
            let tree = || {
                snapshot::enrich(
                    vec![Node {
                        id,
                        bounds,
                        ..Default::default()
                    }],
                    nested.center(),
                )
            };
            for _ in 0..8 {
                let snap = tree();
                if !snap[0].panes.is_empty() {
                    finish.send_blocking(snap).unwrap();
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            panic!("provider returned no panes");
        });
        let roots = rx.recv().await.unwrap();
        let near = |a: Rect, b: Rect| {
            (a.start() - b.start()).len() <= 2. && (a.end() - b.end()).len() <= 2.
        };
        let panes = &roots[0].panes;
        assert!(
            panes.iter().any(|&r| near(r, parent)),
            "missing {parent:?}, got {panes:?}"
        );
        assert!(
            panes.iter().any(|&r| near(r, nested)),
            "missing {nested:?}, got {panes:?}"
        );
        let hit = snap::at(&roots, nested.center()).unwrap();
        assert_eq!(hit.id, id);
        assert!(near(hit.bounds, nested));
        assert!(near(
            snap::at(
                &roots,
                parent.center() + pinpix::geometry::pt(0, (50. * scale) as i32)
            )
            .unwrap()
            .bounds,
            parent
        ));
        assert_eq!(snap::at(&roots, bounds.start()).unwrap().bounds, bounds);
        cx.update(|cx| close(Some(h), cx));
        probe::until(cx, |cx| cx.windows().is_empty()).await;
    });
}
