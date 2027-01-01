use super::*;
use pinpix::record::Source;
use std::{
    fs,
    prelude::v1::test,
    sync::atomic::{AtomicBool, Ordering},
};
use windows::Win32::UI::WindowsAndMessaging::*;

struct Sample {
    idx: u8,
    closed: Arc<AtomicBool>,
}
impl Source for Sample {
    fn read(&mut self, out: &mut RgbaImage) -> anyhow::Result<()> {
        if out.width() == 0 {
            *out = RgbaImage::from_pixel(400, 200, image::Rgba([5, 6, 7, 255]));
        }
        out.put_pixel(0, 0, image::Rgba([self.idx, 33, 55, 255]));
        self.idx += 1;
        Ok(())
    }
}
impl Drop for Sample {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Release);
    }
}
fn start_sample(cx: &mut App, limit: usize) -> Arc<AtomicBool> {
    let area = Rect::xywh(300, 160, 400, 200);
    let closed = Arc::new(AtomicBool::default());
    let signal = closed.clone();
    let rec = Recorder::start(
        Options {
            region: area,
            fps: 30,
            max_frames: limit,
            ..Default::default()
        },
        state(cx).paths.temp(),
        move |_| {
            Ok(Sample {
                idx: 0,
                closed: signal,
            })
        },
    )
    .unwrap();
    listen(cx, rec, 1.);
    closed
}
fn click_at(cx: &mut App, h: AnyWindowHandle, right: f32) {
    h.update(cx, |_, w, cx| {
        let v = w.viewport_size();
        probe::click(w, cx, f32::from(v.width) - right, f32::from(v.height) / 2.);
    })
    .unwrap();
}
async fn trimmer(cx: &AsyncApp) -> (AnyWindowHandle, Entity<Trimmer>) {
    probe::until(cx, |cx| {
        state(cx).recording.is_none() && cx.windows().len() == 1
    })
    .await;
    probe::tick(cx).await;
    let (h, view) = cx.update(|cx| {
        let h = cx.windows()[0];
        (h, probe::root::<Trimmer>(h, cx))
    });
    probe::until(cx, |cx| view.read(cx).preview.is_some()).await;
    (h, view)
}
#[test]
fn protected_controls_pause_stop_and_limit() {
    probe::run(async |cx| {
        let closed = cx.update(|cx| start_sample(cx, 200));
        probe::until(cx, |cx| {
            state(cx)
                .recording
                .as_ref()
                .is_some_and(|s| s.group.handles().len() == 2 && s.recorder.status().count >= 2)
        })
        .await;
        probe::tick(cx).await;
        let bar = cx.update(|cx| {
            let mut bar = None;
            let layout = hud::Layout::new(Rect::xywh(300, 160, 400, 200), 1.);
            for handle in state(cx).recording.as_ref().unwrap().group.handles() {
                handle
                    .update(cx, |root, w, _| {
                        let hwnd = win::hwnd(w);
                        let border = root.downcast::<hud::Border>().is_ok();
                        let expected = if border {
                            layout.frame
                        } else {
                            bar = Some(handle);
                            layout.record
                        };
                        assert_eq!(win::client(hwnd).unwrap(), expected);
                        unsafe {
                            let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
                            assert_ne!(style & WS_EX_TOPMOST.0, 0);
                            assert_ne!(style & WS_EX_NOACTIVATE.0, 0);
                            if border {
                                assert_ne!(style & WS_EX_TRANSPARENT.0, 0);
                            }
                            let mut affinity = 0;
                            GetWindowDisplayAffinity(hwnd, &mut affinity).unwrap();
                            assert_eq!(affinity, WDA_EXCLUDEFROMCAPTURE.0);
                        }
                    })
                    .unwrap();
            }
            let h = bar.unwrap();
            click_at(cx, h, 87.);
            h
        });
        let status = |cx: &App| state(cx).recording.as_ref().unwrap().recorder.status();
        probe::until(cx, |cx| status(cx).paused).await;
        probe::tick(cx).await;
        let count = cx.update(|cx| status(cx).count);
        probe::tick(cx).await;
        cx.update(|cx| {
            assert_eq!(count, status(cx).count);
            click_at(cx, bar, 87.);
        });
        probe::until(cx, |cx| !status(cx).paused && status(cx).count > count).await;
        cx.update(|cx| click_at(cx, bar, 34.));
        let (h, v) = trimmer(cx).await;
        assert!(closed.load(Ordering::Acquire));
        cx.update(|cx| {
            assert!(v.read(cx).clip.len() > count);
            assert_eq!(v.read(cx).format, Format::Gif);
            assert_eq!(
                &v.read(cx).preview.as_ref().unwrap().as_bytes(0).unwrap()[..4],
                &[55, 33, 0, 255]
            );
            close(Some(h), cx);
        });
        drop(v);
        probe::until(cx, |cx| cx.windows().is_empty()).await;
        let closed = cx.update(|cx| start_sample(cx, 6));
        let (h, v) = trimmer(cx).await;
        assert!(closed.load(Ordering::Acquire));
        cx.update(|cx| {
            assert_eq!(v.read(cx).range, [0, 5]);
            close(Some(h), cx);
        });
    })
}

#[test]
fn trim_seeks_cancel_failure_and_export_after_close() {
    probe::run(async |cx| {
        let pixels = (0..10)
            .map(|i| Arc::new(RgbaImage::from_pixel(90, 60, image::Rgba([i, 23, 41, 255]))))
            .collect();
        cx.update(|cx| show(cx, Clip::raw(pixels, 10)));
        let (h, v) = trimmer(cx).await;
        cx.update(|cx| {
            h.update(cx, |_, w, cx| {
                v.update(cx, |this, cx| {
                    this.move_to(1, 3, w, cx);
                    this.move_to(0, 9, w, cx);
                    assert_eq!(this.range, [3, 3]);
                    assert_eq!(this.sliders[0].read(cx).value().start(), 3.);
                    this.move_to(1, 0, w, cx);
                    assert_eq!(this.range, [3, 3]);
                    this.move_to(0, 2, w, cx);
                    for i in 0..200 {
                        this.move_to(1, i % 10, w, cx);
                    }
                    this.move_to(1, 7, w, cx);
                    assert!(this.seek.len() <= 1);
                    assert_eq!(this.range, [2, 7]);
                    this.format = Format::WebP;
                    let (tx, rx) = async_channel::bounded(1);
                    tx.try_send(Ok(None)).unwrap();
                    this.export(h, rx, cx);
                    assert!(this.busy);
                })
            })
            .unwrap()
        });
        probe::until(cx, |cx| {
            let t = v.read(cx);
            !t.busy
                && t.message.is_empty()
                && t.preview
                    .as_ref()
                    .is_some_and(|p| p.as_bytes(0).unwrap()[..4] == [41, 23, 7, 255])
        })
        .await;
        // Native picker errors must remain distinguishable from a user cancellation.
        cx.update(|cx| {
            v.update(cx, |this, cx| {
                let (tx, rx) = async_channel::bounded(1);
                tx.try_send(Err(anyhow::anyhow!("picker unavailable")))
                    .unwrap();
                this.export(h, rx, cx);
            })
        });
        probe::until(cx, |cx| !v.read(cx).busy).await;
        cx.update(|cx| assert!(v.read(cx).message.contains("picker unavailable")));
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("sample.webp");
        cx.update(|cx| {
            v.update(cx, |this, cx| {
                let (tx, rx) = async_channel::bounded(1);
                tx.try_send(Ok(Some(d.path().into()))).unwrap();
                this.export(h, rx, cx);
            })
        });
        probe::until(cx, |cx| {
            let t = v.read(cx);
            !t.busy && !t.message.is_empty()
        })
        .await;
        let (tx, rx) = async_channel::bounded(1);
        cx.update(|cx| {
            v.update(cx, |this, cx| {
                this.export(h, rx, cx);
                this.format = Format::Apng;
            });
            close(Some(h), cx);
        });
        drop(v);
        probe::until(cx, |cx| cx.windows().is_empty()).await;
        tx.try_send(Ok(Some(path.clone()))).unwrap();
        probe::until(cx, |_| path.is_file()).await;
        let data = fs::read(&path).unwrap();
        assert_eq!(&data[8..16], b"WEBPVP8X");
        let mut count = 0;
        let mut rest = &data[44..];
        while !rest.is_empty() {
            assert_eq!(&rest[..4], b"ANMF");
            let n = u32::from_le_bytes(rest[4..8].try_into().unwrap()) as usize;
            count += 1;
            rest = &rest[8 + n + n % 2..];
        }
        assert_eq!(count, 6);
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
    })
}
