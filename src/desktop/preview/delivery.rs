//! A synthetic file picker is the only replacement in the save path.
use super::*;
use control_probe::{click, pick};
use std::{fs, prelude::v1::test};

#[test]
fn saved_export_defaults_reach_the_controls_and_file() {
    probe::run(async |cx| {
        let img = Arc::new(RgbaImage::from_pixel(
            96,
            72,
            image::Rgba([51, 67, 119, 255]),
        ));
        let path = cx.update(|cx| {
            let s = &mut edit(cx).settings;
            s.default_format = "JPEG".into();
            s.jpeg_quality = 20;
            s.corner_radius = 32;
            show(cx, img.clone(), &[]);
            state(cx).paths.captures().join("defaults.jpg")
        });
        probe::until(cx, |cx| cx.windows().len() == 1).await;
        let (h, v) = cx.update(|cx| {
            let h = cx.windows()[0];
            (h, probe::root::<ExportView>(h, cx))
        });
        probe::until(cx, |cx| v.read(cx).bytes.is_some()).await;
        let expected = cx.update(|cx| {
            let view = v.read(cx);
            assert_eq!(view.request.format, Format::Jpeg);
            for (slider, want) in view.sliders.iter().zip([20., 32., 0.]) {
                assert_eq!(slider.read(cx).value().start(), want);
            }
            pinpix::export::jpeg(&view.source.render(&view.request.style), 20).unwrap()
        });
        pick(
            cx,
            h,
            "保存文件",
            "export.save_title",
            "jpg",
            None,
            Some(&path),
        )
        .await;
        probe::until(cx, |cx| !cx.windows().contains(&h)).await;
        assert_eq!(fs::read(path).unwrap(), expected);
    });
}

#[test]
fn save_all_four_formats_from_preview_buttons_and_keep_history_unchanged() {
    probe::run(async |cx| {
        let base = Arc::new(RgbaImage::from_fn(188, 96, |x, y| {
            image::Rgba([x as u8, y as u8, 159, 255])
        }));
        for (label, format) in [
            ("PNG", Format::Png),
            ("JPEG", Format::Jpeg),
            ("WebP", Format::WebP),
            ("PDF", Format::Pdf),
        ] {
            let path = cx.update(|cx| {
                show(cx, base.clone(), &[]);
                state(cx)
                    .paths
                    .captures()
                    .join(format!("验证 图像.{}", format.ext()))
            });
            probe::until(cx, |cx| cx.windows().len() == 1).await;
            let (h, v) = cx.update(|cx| {
                let h = cx.windows()[0];
                (h, probe::root::<ExportView>(h, cx))
            });
            probe::until(cx, |cx| v.read(cx).bytes.is_some()).await;
            cx.update(|cx| assert_eq!(v.read(cx).request.format, Format::Png));
            click(cx, h, label).await;
            probe::until(cx, |cx| {
                v.read(cx).request.format == format && v.read(cx).bytes.is_some()
            })
            .await;
            let bytes = cx.update(|cx| v.read(cx).bytes.clone().unwrap());
            pick(
                cx,
                h,
                "保存文件",
                "export.save_title",
                format.ext(),
                None,
                None,
            )
            .await;
            probe::tick(cx).await;
            assert!(!path.exists());
            cx.update(|cx| {
                assert!(cx.windows().contains(&h));
                assert!(state(cx).toast.is_none());
                assert!(state(cx).history.entries().is_empty());
            });
            if format == Format::Png {
                fs::create_dir(&path).unwrap();
                pick(
                    cx,
                    h,
                    "保存文件",
                    "export.save_title",
                    format.ext(),
                    None,
                    Some(&path),
                )
                .await;
                probe::until(cx, |cx| state(cx).toast.is_some()).await;
                cx.update(|cx| {
                    assert!(cx.windows().contains(&h));
                    assert!(toast::contents(cx).0.contains("失败"));
                    close(state(cx).toast, cx);
                });
                probe::until(cx, |cx| state(cx).toast.is_none()).await;
                fs::remove_dir(&path).unwrap();
            }
            fs::write(&path, b"before").unwrap();
            pick(
                cx,
                h,
                "保存文件",
                "export.save_title",
                format.ext(),
                None,
                Some(&path),
            )
            .await;
            drop(v);
            probe::until(cx, |cx| {
                !cx.windows().contains(&h) && state(cx).toast.is_some()
            })
            .await;
            let saved = fs::read(&path).unwrap();
            assert_eq!(saved.as_slice(), bytes.as_ref());
            match format {
                Format::Png | Format::WebP => {
                    assert_eq!(image::load_from_memory(&saved).unwrap().to_rgba8(), *base)
                }
                Format::Jpeg => {
                    let decoded = image::load_from_memory(&saved).unwrap().to_rgba8();
                    assert_eq!(decoded.dimensions(), base.dimensions());
                    let pixel = decoded.get_pixel(144, 67);
                    for i in 0..3 {
                        assert!(pixel[i].abs_diff(base.get_pixel(144, 67)[i]) <= 5)
                    }
                }
                Format::Pdf => {
                    assert!(
                        String::from_utf8_lossy(&saved).contains("/MediaBox [0 0 141.00 72.00]")
                    );
                    let start = saved.windows(2).position(|v| v == [255, 216]).unwrap();
                    assert_eq!(
                        image::load_from_memory(&saved[start..])
                            .unwrap()
                            .to_rgba8()
                            .dimensions(),
                        base.dimensions()
                    );
                }
            }
            cx.update(|cx| {
                assert!(toast::contents(cx).0.contains("验证 图像"));
                assert!(state(cx).history.entries().is_empty());
                close(state(cx).toast, cx);
            });
            probe::until(cx, |cx| {
                cx.windows().is_empty() && state(cx).toast.is_none() && state(cx).jobs.idle()
            })
            .await;
        }
        assert_eq!(Arc::strong_count(&base), 1);
    });
}
