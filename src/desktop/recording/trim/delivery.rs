//! The export button, selection snapshot and encoder run in the real
//! trimmer. Only the file destination is synthetic.
use super::*;
use control_probe::{click, pick};
use std::{fs, prelude::v1::test};

#[test]
fn trim_buttons_preserve_format_on_cancel_and_export_selected_frames() {
    probe::run(async |cx| {
        let frames: Vec<_> = (0..6)
            .map(|i| {
                Arc::new(RgbaImage::from_pixel(
                    76,
                    52,
                    image::Rgba([i * 30, 83, 141, 255]),
                ))
            })
            .collect();
        let root = cx.update(|cx| {
            show(cx, Clip::raw(frames.clone(), 10));
            state(cx).paths.captures()
        });
        probe::until(cx, |cx| cx.windows().len() == 1).await;
        let (h, v) = cx.update(|cx| {
            let h = cx.windows()[0];
            (h, probe::root::<Trimmer>(h, cx))
        });
        probe::until(cx, |cx| v.read(cx).preview.is_some()).await;
        cx.update(|cx| {
            h.update(cx, |_, w, cx| {
                v.update(cx, |this, cx| {
                    assert_eq!(this.format, Format::Gif);
                    this.move_to(0, 2, w, cx);
                    this.move_to(1, 4, w, cx);
                })
            })
            .unwrap();
        });
        for (label, format) in [
            ("GIF", Format::Gif),
            ("MP4", Format::Mp4),
            ("WebP", Format::WebP),
            ("APNG", Format::Apng),
        ] {
            click(cx, h, label).await;
            pick(
                cx,
                h,
                "导出文件",
                "record.save_title",
                format.ext(),
                None,
                None,
            )
            .await;
            probe::until(cx, |cx| !v.read(cx).busy).await;
            cx.update(|cx| {
                let t = v.read(cx);
                assert!(t.message.is_empty());
                assert_eq!(t.format, format);
                assert_eq!(t.range, [2, 4]);
            });
            assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        }
        let path = root.join("裁剪 片段.apng");
        pick(
            cx,
            h,
            "导出文件",
            "record.save_title",
            "apng",
            None,
            Some(&path),
        )
        .await;
        drop(v);
        probe::until(cx, |cx| {
            !cx.windows().contains(&h) && state(cx).toast.is_some() && state(cx).jobs.idle()
        })
        .await;
        use image::AnimationDecoder;
        let png = image::codecs::png::PngDecoder::new(std::io::BufReader::new(
            fs::File::open(&path).unwrap(),
        ))
        .unwrap();
        let decoded = png.apng().unwrap().into_frames().collect_frames().unwrap();
        assert_eq!(decoded.len(), 3);
        for (i, frame) in decoded.iter().enumerate() {
            assert_eq!(frame.buffer(), frames[i + 2].as_ref());
            assert_eq!(frame.delay().numer_denom_ms(), (100, 1));
        }
        cx.update(|cx| {
            assert!(toast::contents(cx).0.contains("裁剪 片段.apng"));
            assert!(state(cx).history.entries().is_empty());
        });
    });
}
