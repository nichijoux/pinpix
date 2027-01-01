use image::{Rgba, RgbaImage};
use pinpix::{
    canvas::*,
    geometry::{Rect, rect},
};
use serde::Deserialize;

fn base() -> RgbaImage {
    RgbaImage::from_fn(96, 64, |x, y| {
        Rgba([
            (3 * x + y) as u8,
            (x + 5 * y) as u8,
            (((x / 6) ^ (y / 5)) * 17) as u8,
            255,
        ])
    })
}
#[test]
fn clipping_long_strokes_preserves_the_original_sample_grid() {
    let color = [240, 29, 131, 109];
    for end in [pos(120., 80.), pos(-30., -50.), pos(42., 12.), pos(0., 52.)] {
        for start in [pos(-545.5, 12.), pos(54., 1964.), pos(2000., -14.5)] {
            let mut expected = base();
            let mut actual = expected.clone();
            let v = end - start;
            let n = (v.len() * 1.5).ceil() as usize;
            for i in 0..=n {
                disc(
                    &mut expected,
                    start + v * (i as f64 / n as f64),
                    3.25,
                    color,
                );
            }
            line(&mut actual, start, end, color, 6.5);
            assert!(expected == actual);
        }
    }
    let mut img = base();
    let points = [pos(i32::MIN as f64, 10.), pos(i32::MAX as f64, 10.)];
    line(&mut img, points[0], points[1], [0, 0, 0, 255], 4.);
    assert!(img.rows().nth(10).unwrap().all(|p| p.0 == [0, 0, 0, 255]));
    erase(
        &mut img,
        &Annotation {
            kind: Tool::Erase,
            points: points.into(),
            stroke_width: 3.,
            ..Default::default()
        },
    );
}
#[test]
fn reference_pixels() {
    #[derive(Deserialize)]
    struct Case {
        name: String,
        #[serde(default)]
        annotations: Vec<Annotation>,
        #[serde(default)]
        style: Style,
    }
    let cases: Vec<Case> =
        serde_json::from_str(include_str!("../testdata/behavior/render-cases.json")).unwrap();
    let atlas =
        image::load_from_memory(include_bytes!("../testdata/behavior/render-reference.png"))
            .unwrap()
            .into_rgba8();
    assert_eq!(atlas.dimensions(), (432, 380));
    assert_eq!(cases.len(), 20);
    let mut errors = vec![];
    for (i, mut case) in cases.into_iter().enumerate() {
        for a in &mut case.annotations {
            a.color = [231, 37, 91, 255];
            if a.stroke_width == 0. {
                a.stroke_width = 3.
            }
        }
        let src = base();
        let result = render(&src, &case.annotations, &case.style);
        assert_eq!(src, base());
        let pad = case.style.shadow_size as u32;
        assert_eq!(result.dimensions(), (96 + 2 * pad, 64 + 2 * pad));
        let (left, top) = (i as u32 % 4 * 108, i as u32 / 4 * 76);
        let mut diff = 0;
        for (x, y, actual) in result.enumerate_pixels() {
            let expected = atlas.get_pixel(left + x, top + y);
            if expected != actual {
                if diff == 0 {
                    errors.push(format!(
                        "{} ({x},{y}) {actual:?} vs {expected:?}",
                        case.name
                    ));
                }
                diff += 1;
            }
        }
        if diff > 0 {
            errors.push(format!("{diff} mismatched pixels"));
        }
    }
    assert!(errors.is_empty(), "{errors:#?}")
}
#[test]
fn fractional_polygon_and_reverse_crop() {
    let original = base();
    let img = crop(&original, rect(15, 9, 25, 23));
    let points = [pos(-1.1, 1.2), pos(3.4, 1.2), pos(3.4, 3.3), pos(-1.1, 3.3)];
    let expected = RgbaImage::from_fn(4, 3, |x, y| {
        if x < 3 && y < 2 {
            *original.get_pixel(x + 15, y + 10)
        } else {
            Rgba([0; 4])
        }
    });
    assert_eq!(polygon(&img, &points), expected);
    assert_eq!(
        crop(&img, rect(4, 2, -12, -1)),
        crop(&original, rect(15, 9, 19, 11))
    );
    let short = polygon(&img, &points[..2]);
    assert_eq!(short, img);
    assert_ne!(short.as_ptr(), img.as_ptr());
    assert_eq!(crop(&img, rect(-3, -3, 0, 0)), RgbaImage::new(1, 1));
    assert_eq!(
        polygon(&img, &[pos(-1., -1.), pos(-2., -1.), pos(-1., -2.)]),
        RgbaImage::new(1, 1)
    );
}
#[test]
fn color_card_rounding() {
    for (rgb, want) in [
        (
            [0, 0, 0],
            [
                "#000000",
                "rgb(0, 0, 0)",
                "hsv(0, 0%, 0%)",
                "hsl(0, 0%, 0%)",
            ],
        ),
        (
            [128, 128, 128],
            [
                "#808080",
                "rgb(128, 128, 128)",
                "hsv(0, 0%, 50%)",
                "hsl(0, 0%, 50%)",
            ],
        ),
        (
            [255, 0, 128],
            [
                "#FF0080",
                "rgb(255, 0, 128)",
                "hsv(330, 100%, 100%)",
                "hsl(330, 100%, 50%)",
            ],
        ),
        (
            [37, 99, 235],
            [
                "#2563EB",
                "rgb(37, 99, 235)",
                "hsv(221, 84%, 92%)",
                "hsl(221, 83%, 53%)",
            ],
        ),
    ] {
        assert_eq!(color_forms(rgb), want);
    }
}
fn sample(w: u32, h: u32) -> RgbaImage {
    let data = (0..w * h * 4)
        .map(|i| ((i * 1451) ^ (i >> 8)) as u8)
        .collect();
    RgbaImage::from_raw(w, h, data).unwrap()
}
#[test]
fn sparse_erase_diffusion() {
    for (points, checksum) in [
        (vec![pos(1., 1.), pos(123., 78.)], 0xc856d1d0),
        (
            vec![pos(40., 20.), pos(45., 25.), pos(46., 90.), pos(8., 89.)],
            0x37175092,
        ),
        (
            vec![pos(-12., 80.), pos(105., 10.), pos(140., 40.)],
            0x1c560fd7,
        ),
    ] {
        let mut img = sample(128, 96);
        erase(
            &mut img,
            &Annotation {
                kind: Tool::Erase,
                stroke_width: 4.,
                points,
                ..Default::default()
            },
        );
        assert_eq!(crc32fast::hash(&img), checksum);
    }
}
#[test]
fn blur_matches_direct_sum() {
    for r in [
        rect(0, 0, 1, 1),
        rect(1, 2, 2, 54),
        rect(3, 5, 67, 6),
        rect(0, 0, 99, 82),
        rect(24, 21, 75, 68),
        rect(-4, 65, 20, 99),
    ] {
        for radius in [2, 4, 10, 24] {
            let mut img = sample(99, 82);
            let mut expected = img.clone();
            let b = r.intersect(Rect::image(&img));
            for (dx, dy) in [(1, 0), (0, 1)] {
                let src = expected.clone();
                for y in b.t..b.b {
                    for x in b.l..b.r {
                        for c in 0..3 {
                            let sum: i32 = (-radius..=radius)
                                .map(|k| {
                                    src.get_pixel(
                                        (x + k * dx).clamp(b.l, b.r - 1) as _,
                                        (y + k * dy).clamp(b.t, b.b - 1) as _,
                                    )[c] as i32
                                })
                                .sum();
                            expected.get_pixel_mut(x as _, y as _)[c] =
                                (sum / (radius * 2 + 1)) as u8;
                        }
                    }
                }
            }
            blur(&mut img, r, radius);
            assert_eq!(img, expected);
        }
    }
}
