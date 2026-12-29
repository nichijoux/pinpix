use super::*;
use std::prelude::v1::test;

fn click_last(cx: &mut App, handle: AnyWindowHandle, panel: &Entity<Panel>, x: f32, y: f32) {
    let bounds = panel
        .read(cx)
        .home_list
        .bounds_for_item(9)
        .expect("oldest visible");
    handle
        .update(cx, |_, w, cx| {
            let pos = if x < 0. {
                f32::from(bounds.right()) + x
            } else {
                f32::from(bounds.center().x) + x
            };
            probe::click(w, cx, pos, f32::from(bounds.top()) + y);
        })
        .unwrap();
}
#[test]
fn history_scroll_click_and_removal_keep_identity() {
    probe::run(async |cx| {
        cx.update(|cx| {
            for i in 1..=18 {
                let f = RgbaImage::from_pixel(144, 90, image::Rgba([i, 99, 33, 255]));
                let e = edit(cx).history.record(
                    &f,
                    history::encode(&f).unwrap(),
                    format!("capture {i}"),
                );
                assert_eq!(e.id, i as u64);
            }
            show(cx, 0);
        });
        probe::until(cx, |cx| state(cx).panel.is_some()).await;
        probe::tick(cx).await;
        let (h, v) = cx.update(|cx| {
            let h = state(cx).panel.unwrap();
            let v = probe::root::<Panel>(h, cx);
            let p = v.read(cx);
            assert_eq!(p.home_list.item_count(), 10);
            assert!(p.thumbs.len() < 18);
            p.home_list.scroll_to_end();
            cx.refresh_windows();
            (h, v)
        });
        probe::until(cx, |cx| v.read(cx).home_list.bounds_for_item(9).is_some()).await;
        probe::tick(cx).await;
        cx.update(|cx| click_last(cx, h, &v, 95., 48.));
        probe::until(cx, |cx| state(cx).pins.stats().0 == 1).await;
        cx.update(pins::close_all);
        probe::until(cx, |cx| state(cx).pins.stats().0 == 0).await;
        probe::tick(cx).await;
        cx.update(|cx| click_last(cx, h, &v, 106., 162.));
        probe::until(cx, |cx| state(cx).toast.is_some()).await;
        cx.update(|cx| {
            assert_eq!(toast::contents(cx).0, t(cx, "toast.copied"));
            assert_eq!(state(cx).history.entries().len(), 18);
            click_last(cx, h, &v, -52., 162.);
        });
        probe::until(cx, |cx| {
            state(cx).history.entries().len() == 17
                && v.read(cx).home_list.item_count() == 10
                && !v.read(cx).thumbs.contains_key(&1)
        })
        .await;
        cx.update(|cx| {
            assert_eq!(state(cx).history.entries().back().unwrap().id, 2);
            assert!(!v.read(cx).thumbs.contains_key(&1));
            edit(cx).history.clear();
            cx.refresh_windows();
        });
        probe::until(cx, |cx| v.read(cx).home_list.item_count() == 1).await;
        cx.update(|cx| {
            assert!(v.read(cx).thumbs.is_empty());
            assert!(v.read(cx).home_list.bounds_for_item(0).is_some());
        });
    });
}
