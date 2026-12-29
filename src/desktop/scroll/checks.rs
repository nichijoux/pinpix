use super::*;
use pinpix::scroll::Source;
use std::{
    prelude::v1::test,
    sync::atomic::{AtomicBool, Ordering},
};
use windows::Win32::UI::WindowsAndMessaging::*;

struct Sample {
    dropped: Arc<AtomicBool>,
}
impl Drop for Sample {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::Release)
    }
}
impl Source for Sample {
    fn read(&mut self, out: &mut RgbaImage) -> anyhow::Result<()> {
        if out.width() == 0 {
            *out = RgbaImage::from_pixel(400, 200, image::Rgba([24, 42, 198, 255]))
        }
        Ok(())
    }
    fn scroll(&mut self, _: bool, _: bool) {}
}
fn start_sample(cx: &mut App, area: Rect, scale: f32) -> Arc<AtomicBool> {
    let flag = Arc::new(AtomicBool::new(false));
    let dropped = flag.clone();
    let (runner, events) = Runner::start(true, move || Ok(Sample { dropped })).unwrap();
    listen(cx, area, scale, runner, events);
    flag
}
async fn ready(cx: &AsyncApp) {
    probe::until(cx, |cx| {
        state(cx)
            .scroll
            .as_ref()
            .is_some_and(|s| s.group.handles().len() == 3)
    })
    .await;
    probe::tick(cx).await;
}
#[test]
fn placed_windows_ignore_input_and_release() {
    probe::run(async |cx| {
        for (area, scale) in [
            ([-900, 30, -500, 230], 1.),
            ([150, -600, 750, -300], 1.5),
            ([80, 80, 880, 400], 1.25),
            ([3000, 500, 3800, 900], 2.),
        ] {
            let r = Rect::from(area);
            let layout = hud::Layout::new(r, scale);
            let closed = cx.update(|cx| start_sample(cx, r, scale));
            ready(cx).await;
            cx.update(|cx| {
                let session = state(cx).scroll.as_ref().unwrap();
                assert_eq!(session.state.size, (400, 200));
                for h in session.group.handles() {
                    h.update(cx, |root, w, _| {
                        let hwnd = win::hwnd(w);
                        let through = root.clone().downcast::<hud::Border>().is_ok();
                        let bounds = if through {
                            layout.frame
                        } else if root.downcast::<Preview>().is_ok() {
                            layout.preview
                        } else {
                            layout.scroll
                        };
                        assert_eq!(win::client(hwnd).unwrap(), layout.px(bounds));
                        unsafe {
                            let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
                            assert_ne!(style & WS_EX_NOACTIVATE.0, 0);
                            assert_ne!(style & WS_EX_TOPMOST.0, 0);
                            if through {
                                assert_ne!(style & WS_EX_TRANSPARENT.0, 0)
                            }
                            let mut affinity = 0;
                            GetWindowDisplayAffinity(hwnd, &mut affinity).unwrap();
                            assert_eq!(affinity, WDA_EXCLUDEFROMCAPTURE.0);
                        }
                    })
                    .unwrap();
                }
                send(cx, Command::Cancel);
            });
            probe::until(cx, |cx| {
                state(cx).scroll.is_none() && cx.windows().is_empty()
            })
            .await;
            assert!(closed.load(Ordering::Acquire));
        }
        assert!(cx.update(|cx| state(cx).history.entries().is_empty()));
    })
}
#[test]
fn crop_pin_restore_and_copy() {
    probe::run(async |cx| {
        for pin in [true, false] {
            let dropped = cx.update(|cx| start_sample(cx, Rect::xywh(200, 180, 400, 200), 1.));
            ready(cx).await;
            cx.update(|cx| {
                send(cx, Command::Top);
                send(cx, Command::Bottom);
            });
            probe::until(cx, |cx| {
                state(cx)
                    .scroll
                    .as_ref()
                    .is_some_and(|s| s.state.size == (400, 152))
            })
            .await;
            cx.update(|cx| send(cx, if pin { Command::Pin } else { Command::Copy }));
            probe::until(cx, |cx| {
                state(cx).scroll.is_none() && state(cx).history.entries().len() == 1
            })
            .await;
            assert!(dropped.load(Ordering::Acquire));
            cx.update(|cx| {
                let first = &state(cx).history.entries()[0];
                assert_eq!(first.size, (400, 152));
                assert_eq!(
                    first.title,
                    if pin {
                        "长截图"
                    } else {
                        "长截图 400×152"
                    }
                );
                assert_eq!(first.decode().unwrap()[(42, 132)].0, [24, 42, 198, 255]);
                edit(cx).history.clear();
            });
            if pin {
                probe::until(cx, |cx| state(cx).pins.stats().0 == 1).await;
                cx.update(pins::close_all);
                probe::until(cx, |cx| state(cx).pins.stats().0 == 0).await;
                cx.update(pins::restore);
                probe::until(cx, |cx| state(cx).pins.stats().0 == 1).await;
                cx.update(pins::close_all);
                probe::until(cx, |cx| state(cx).pins.stats().0 == 0).await;
            }
        }
    });
}
