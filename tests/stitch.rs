#[path = "support/memory.rs"]
mod memory;
use Direction::*;
use image::{Rgba, RgbaImage};
use pinpix::{geometry::Rect, stitch::*};
use serde::Deserialize;

fn texture(w: u32, h: u32) -> RgbaImage {
    let mut seed = 42u32;
    RgbaImage::from_fn(w, h, |_, _| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        Rgba([
            (seed >> 24) as u8,
            (seed >> 16) as u8,
            (seed >> 8) as u8,
            255,
        ])
    })
}

#[test]
fn rejected_frames_and_reverse_policy() {
    #[derive(Deserialize, Default)]
    #[serde(default, rename_all = "camelCase")]
    struct Step {
        y: i32,
        narrow: bool,
        blank: bool,
        auto_crop: bool,
        expected: Change,
    }
    let mut s = Stitcher::new(Vertical, false);
    assert!(s.view().is_none());
    assert!(s.result().is_none());
    assert_eq!(s.add(&RgbaImage::new(0, 0)), Change::default());
    let page = RgbaImage::from_fn(200, 320, |x, y| {
        Rgba([x as u8, (3 * y) as u8, (x * y) as u8, 255])
    });
    let blank = RgbaImage::new(200, 160);
    let seq: Vec<Step> =
        serde_json::from_str(include_str!("../testdata/behavior/scroll.json")).unwrap();
    assert_eq!(seq.len(), 7);
    for step in seq {
        s.set_auto_crop(step.auto_crop);
        let cur = if step.blank {
            View::from(&blank)
        } else {
            View::crop(
                &page,
                Rect::xywh(0, step.y, 200 - i32::from(step.narrow), 160),
            )
        };
        let change = s.add_view(cur);
        assert_eq!(change, step.expected);
        assert_eq!(
            s.result().unwrap().as_raw(),
            &page.as_raw()[..change.total_h * 800]
        );
    }
}
#[test]
fn unrelated_horizontal_frames_cannot_trim_the_canvas() {
    let page = texture(320, 160);
    let mut s = Stitcher::new(Horizontal, true);
    for x in [0, 60, 120] {
        assert!(
            s.add_view(View::crop(&page, Rect::xywh(x, 0, 200, 160)))
                .appended
        );
    }
    for value in [0, 64, 128, 255] {
        let unrelated = RgbaImage::from_pixel(200, 160, Rgba([value; 4]));
        assert!(!s.add(&unrelated).changed());
    }
    assert_eq!(s.into_result().unwrap(), page);
}

#[test]
fn empty_and_strided_thumbnails_match_nearest_pixel_sampling() {
    let page = texture(163, 91);
    let empty = View::crop(&page, Rect::xywh(200, 0, 6, 6));
    assert!(empty.to_image().is_empty());
    assert_eq!(empty.preview(100, 100), RgbaImage::new(1, 1));
    let view = View::crop(&page, Rect::xywh(7, 2, 150, 81));
    assert_eq!(view.preview(150, 81), view.to_image());
    let small = view.preview(50, 40);
    assert_eq!(small.dimensions(), (50, 27));
    for (x, y, p) in small.enumerate_pixels() {
        assert_eq!(p, page.get_pixel(7 + x * 3, 2 + y * 3));
    }
}

#[test]
fn manual_crop_retains_last_rows() {
    for (h, t, b, y, n) in [
        (100, -2, -9, 0, 100),
        (100, 24, 24, 24, 52),
        (100, 24, 240, 24, 32),
        (100, 240, 24, 68, 32),
        (17, 30, 42, 0, 17),
    ] {
        let mut s = Stitcher::new(Vertical, true);
        let page = texture(80, h);
        s.add(&page);
        s.set_manual_crop(t, b);
        assert_eq!(s.margins(), (t.max(0) as usize, b.max(0) as usize));
        let out = s.result().unwrap();
        assert_eq!(out.height(), n as u32);
        assert_eq!(out.as_raw(), &page.as_raw()[y * 320..(y + n) * 320]);
        assert_eq!(s.into_result().unwrap(), out);
    }
}
#[test]
fn offset_views_resize_and_ownership() {
    let page = texture(980, 980);
    for dir in [Vertical, Horizontal] {
        let mut s = Stitcher::new(dir, true);
        let mut detached = None;
        for (i, shift) in [
            0, 60, 120, 180, 240, 300, 360, 420, 480, 540, 600, 540, 480, 420, 360, 300, 240, 180,
            120, 60, 0, 60, 120,
        ]
        .into_iter()
        .enumerate()
        {
            let (dx, dy) = if dir == Vertical {
                (0, shift)
            } else {
                (shift, 0)
            };
            let frame = View::crop(&page, Rect::xywh(9 + dx, 7 + dy, 200, 160));
            let got = s.add_view(frame);
            assert_eq!(
                (got.total_w, got.total_h),
                ((dx + 200) as usize, (dy + 160) as usize),
                "{dir:?} step {i}"
            );
            assert!(!s.add_view(frame).changed());
            s.set_manual_crop(12, 8);
            let expected = View::crop(&page, Rect::xywh(9, 19, 200 + dx, 140 + dy));
            let result = s.result().unwrap();
            assert!(s.view().unwrap().same(expected));
            assert!(expected.same((&result).into()));
            assert_eq!(
                s.view().unwrap().preview(200, 420),
                pinpix::history::thumbnail(&result, 200, 420)
            );
            if i == 2 {
                detached = Some((result, expected.to_image()))
            }
        }
        let (before, want) = detached.unwrap();
        assert_eq!(before, want);
        let expected = s.result();
        let (finished, count) = memory::measure(|| s.into_result());
        assert_eq!(count, memory::Count::default());
        assert_eq!(finished, expected);
    }
}
#[test]
fn sticky_bands_and_reused_buffer() {
    let mut s = Stitcher::new(Vertical, true);
    let page = texture(240, 600);
    let mut frame = RgbaImage::new(240, 160);
    for top in [0, 60, 120, 180, 240, 300, 270, 240, 210, 180, 240] {
        frame.as_mut()[20 * 960..140 * 960]
            .copy_from_slice(&page.as_raw()[(top + 20) * 960..(top + 140) * 960]);
        let result = s.add(&frame);
        assert_eq!(result.total_h, top + 160);
        frame.fill(0);
        let got = s.result().unwrap();
        assert!(got.as_raw()[..20 * 960].iter().all(|b| *b == 0));
        assert_eq!(
            &got.as_raw()[20 * 960..(140 + top) * 960],
            &page.as_raw()[20 * 960..(140 + top) * 960]
        );
        assert!(got.as_raw()[(140 + top) * 960..].iter().all(|b| *b == 0));
    }
}
#[test]
fn unchanged_has_zero_allocations() {
    let page = texture(320, 180);
    let mut s = Stitcher::new(Vertical, true);
    assert!(s.add(&page).appended);
    let (_, count) = memory::measure(|| {
        for _ in 0..20 {
            assert!(!std::hint::black_box(s.add(&page)).changed());
        }
    });
    assert_eq!(count, memory::Count::default());
}
#[test]
fn limit_and_recovery() {
    for dir in [Vertical, Horizontal] {
        let size = |n: usize| if dir == Vertical { (64, n) } else { (n, 64) };
        let (w, h) = size(32160);
        let page = texture(w as u32, h as u32);
        let frame = |end| {
            let (r, b) = size(end);
            let (w, h) = size(320);
            View::crop(
                &page,
                Rect::xywh((r - w) as i32, (b - h) as i32, w as i32, h as i32),
            )
        };
        let mut s = Stitcher::new(dir, true);
        for end in (320..=32000).step_by(160) {
            let result = s.add_view(frame(end));
            assert!(result.appended);
            assert_eq!(s.dimensions(), size(end));
        }
        let rejected = s.add_view(frame(32160));
        assert!(!rejected.changed());
        assert_eq!(s.dimensions(), size(32000));
        let result = s.add_view(frame(31920));
        assert!(result.auto_cropped);
        assert_eq!(result.delta_px, -80);
        assert_eq!(s.dimensions(), size(31920));
        let (w, h) = size(31920);
        let want = View::crop(&page, Rect::xywh(0, 0, w as i32, h as i32));
        let got = s.result().unwrap();
        for y in 0..h {
            assert_eq!(View::from(&got).row(y), want.row(y), "{dir:?} row {y}");
        }
    }
}
