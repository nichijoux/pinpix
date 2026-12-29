//! Offscreen readback from GPUI's D3D11 render target. The source scene is
//! synthetic and never reads back any part of the interactive desktop.
use super::*;

pub(super) fn readback(label: &str, w: &mut Window, cx: &mut App) -> RgbaImage {
    w.refresh();
    w.draw(cx).clear(cx);
    let frame = w.render_to_image().unwrap();
    assert_eq!(frame.width() as i32, win::client(win::hwnd(w)).unwrap().w());
    assert_eq!(
        frame.height() as i32,
        win::client(win::hwnd(w)).unwrap().h()
    );
    if std::env::var_os("PINPIX_SAVE_SYNTHETIC_VIEWS").is_some() {
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("synthetic-views");
        std::fs::create_dir_all(&out).unwrap();
        frame.save(out.join(format!("{label}.png"))).unwrap();
    }
    frame
}

use std::prelude::v1::test;

async fn one(cx: &AsyncApp, name: &str, start: impl FnOnce(&mut App)) {
    cx.update(start);
    probe::until(cx, |cx| cx.windows().len() == 1).await;
    probe::tick(cx).await;
    cx.update(|cx| {
        let h = cx.windows()[0];
        h.update(cx, |_, w, cx| {
            let image = readback(name, w, cx);
            assert!(image.pixels().any(|c| c[3] > 230));
            w.remove_window();
        })
        .unwrap()
    });
    probe::until(cx, |cx| cx.windows().is_empty()).await;
}

fn patterned() -> Arc<RgbaImage> {
    Arc::new(RgbaImage::from_fn(440, 240, |x, y| {
        let rgb = match (x / 110 + y / 60) % 4 {
            0 => [10, 44, 126],
            1 => [9, 113, 227],
            2 => [81, 196, 201],
            _ => [227, 244, 249],
        };
        image::Rgba([rgb[0], rgb[1], rgb[2], 255])
    }))
}

#[test]
fn direct3d_bilingual_pages_and_history() {
    probe::run(async |cx| {
        cx.update(|cx| {
            cx.set_reduce_motion(true);
            let img = patterned();
            let s = edit(cx);
            s.history
                .record(&img, history::encode(&img).unwrap(), "区域截图".into());
            panel::show(cx, 0)
        });
        probe::until(cx, |cx| state(cx).panel.is_some()).await;
        let h = cx.update(|cx| state(cx).panel.unwrap());
        for (language, theme) in [("zh-CN", "light"), ("en", "dark")] {
            cx.update(|cx| {
                let s = edit(cx);
                s.lang = Language::resolve(language);
                s.settings.language = language.into();
                s.settings.theme = theme.into();
                kit::apply_theme(cx)
            });
            for tab in 0..5 {
                cx.update(|cx| panel::show(cx, tab));
                probe::tick(cx).await;
                cx.update(|cx| {
                    h.update(cx, |_, w, cx| {
                        let image = readback(&format!("panel-{language}-{tab}"), w, cx);
                        let sidebar = if theme == "light" {
                            [239, 239, 242]
                        } else {
                            [23, 23, 26]
                        };
                        let accent = if theme == "light" {
                            [0, 113, 227]
                        } else {
                            [41, 151, 255]
                        };
                        assert_eq!(image.get_pixel(8, image.height() / 2).0[..3], sidebar);
                        assert!(
                            image
                                .pixels()
                                .any(|c| (0..3).all(|k| c[k].abs_diff(accent[k]) <= 3)),
                            "missing accent on {language}/{tab}"
                        );
                        if tab == 0 {
                            assert!(
                                image.pixels().any(|c| c.0[..3] == [81, 196, 201]),
                                "thumbnail missing"
                            );
                        }
                    })
                    .unwrap()
                });
            }
        }
        cx.update(|cx| close(Some(h), cx));
        probe::until(cx, |cx| state(cx).panel.is_none()).await
    })
}

#[test]
fn direct3d_tool_windows_and_cards() {
    use pinpix::{pin::Payload, record::Cache};
    probe::run(async |cx| {
        cx.update(|cx| {
            cx.set_reduce_motion(true);
            edit(cx).settings.theme = "light".into();
            kit::apply_theme(cx)
        });
        one(cx, "pin-image", |cx| {
            pins::open_card(
                cx,
                Payload::Image {
                    base: patterned(),
                    original: None,
                },
            )
        })
        .await;
        one(cx, "pin-color", |cx| {
            pins::open_card(cx, Payload::Color([0, 113, 227]))
        })
        .await;
        one(cx, "pin-text", |cx| {
            pins::open_card(
                cx,
                Payload::Text("PinPix 文字卡片\n点击并拖动选择文本".into()),
            )
        })
        .await;
        one(cx, "pin-file", |cx| {
            pins::open_card(cx, Payload::File("example.txt".into()))
        })
        .await;
        one(cx, "qr", recognition::generator).await;
        one(cx, "export", |cx| preview::show(cx, patterned(), &[])).await;
        one(cx, "trim", |cx| {
            let mut frames = Cache::new(state(cx).paths.temp(), (440, 240), 15);
            let img = patterned();
            for _ in 0..15 {
                frames.push(&img).unwrap()
            }
            recording::show_test_clip(cx, frames.finish())
        })
        .await;
        one(cx, "toast", |cx| toast::show(cx, t(cx, "toast.copied"))).await;
        one(cx, "tray", menu::tray).await;
    })
}
