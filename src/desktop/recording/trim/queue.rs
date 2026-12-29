use super::*;
use std::{cell::Cell, prelude::v1::test, rc::Rc};
use windows::Win32::UI::WindowsAndMessaging::GetWindowTextW;

#[test]
fn closing_with_first_preview_queued_releases_all_but_the_export() {
    probe::run(async |cx| {
        let mut image = RgbaImage::new(120, 64);
        image.put_pixel(0, 0, image::Rgba([172, 0, 0, 255]));
        let image = Arc::new(image);
        let witness = Arc::downgrade(&image);
        let clip = Clip::raw(vec![image.clone(), image], 10);
        let mut export = clip.trim(1, 1);

        cx.update(|cx| {
            show(cx, Clip::raw(Vec::new(), 10));
        });
        probe::tick(cx).await;
        let closed = Rc::new(Cell::new(false));
        let signal = closed.clone();
        cx.update(|cx| {
            assert!(cx.windows().is_empty());
            cx.observe_new(move |trimmer: &mut Trimmer, _, cx| {
                assert_eq!(trimmer.clip.len(), 2);
                assert!(trimmer.clip.repeated(1));
                assert_eq!(trimmer.requested, 0);
                assert!(trimmer.preview.is_none());
                let signal = signal.clone();
                cx.defer(move |cx| {
                    let handles = cx.windows();
                    assert_eq!(handles.len(), 1);
                    handles[0]
                        .update(cx, |_, w, cx| {
                            let mut name = [0u16; 256];
                            let n = unsafe { GetWindowTextW(win::hwnd(w), &mut name) };
                            let title = String::from_utf16(&name[..n as usize]).unwrap();
                            assert_eq!(title, format!("PinPix · {}", t(cx, "record.trim_title")));
                            w.remove_window();
                            signal.set(true);
                        })
                        .unwrap();
                });
            })
            .detach();
            show(cx, clip);
        });
        probe::until(cx, |cx| {
            closed.get()
                && cx.windows().is_empty()
                && state(cx).jobs.idle()
                && witness.strong_count() == 1
        })
        .await;
        assert_eq!(export.len(), 1);
        assert_eq!(export.frame(0).unwrap()[(0, 0)].0, [172, 0, 0, 255]);
        export.close();
        assert!(witness.upgrade().is_none());
    });
}
