//! Draw optional real-time hints only onto the current recording frame.
use crate::{
    canvas,
    geometry::{Pt, pt},
};
use image::RgbaImage;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Input {
    pub cursor: Pt,
    pub left: bool,
    pub right: bool,
    pub middle: bool,
    pub chord: String,
}
#[derive(Default)]
pub(super) struct Hints {
    label: String,
    expires: Option<Instant>,
}
impl Hints {
    pub fn paint(
        &mut self,
        frame: &mut RgbaImage,
        position: Pt,
        show_inputs: bool,
        show_cursor: bool,
        state: Input,
        now: Instant,
    ) {
        if show_inputs && !state.chord.is_empty() {
            self.label = state.chord;
            self.expires = Some(now + Duration::from_millis(900))
        }
        let center = state.cursor - position;
        if crate::geometry::Rect::image(frame).contains(center) {
            if show_inputs && (state.left || state.right || state.middle) {
                ring(
                    frame,
                    center,
                    16.,
                    2.5,
                    if state.right {
                        [234, 88, 12, 210]
                    } else {
                        [0, 122, 255, 210]
                    },
                );
            }
            if show_cursor {
                ring(frame, center, 4., 2., [15, 23, 42, 220]);
            }
        }
        if show_inputs && self.expires.is_some_and(|t| t > now) {
            pill(frame, &self.label)
        }
    }
}
fn ring(img: &mut RgbaImage, center: Pt, radius: f64, thickness: f64, color: [u8; 4]) {
    let extent = radius + thickness + 1.;
    let range = |c: i32, n: u32| {
        ((c as f64 - extent) as i32).max(0)..=((c as f64 + extent) as i32).min(n as i32 - 1)
    };
    for y in range(center.y, img.height()) {
        for x in range(center.x, img.width()) {
            let d = ((x - center.x) as f64).hypot((y - center.y) as f64);
            let gap = (d - radius).abs();
            if gap <= thickness {
                let a = color[3] as f64 / 255. * (1. - gap / (thickness + 0.5));
                let p = &mut img[(x as u32, y as u32)];
                for c in 0..3 {
                    p[c] = (color[c] as f64 * a + p[c] as f64 * (1. - a)) as u8
                }
            }
        }
    }
}
fn pill(img: &mut RgbaImage, label: &str) {
    let (w, h) = img.dimensions();
    let pw = label.len() as u32 * 7 + 20;
    if w < pw + 16 || h < 48 {
        return;
    }
    let x0 = (w - pw) / 2;
    let y0 = h - 38;
    for y in y0..y0 + 24 {
        for x in x0..x0 + pw {
            let p = &mut img[(x, y)];
            for (c, base) in [15., 23., 42.].into_iter().enumerate() {
                p[c] = (base * 0.85 + p[c] as f64 * 0.15) as u8
            }
        }
    }
    // The fixed font takes the top of the 13-pixel cell. Its ascent is 11.
    canvas::text(
        img,
        pt(x0 as i32 + 10, y0 as i32 + 5),
        label,
        [248, 250, 252, 255],
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    fn white(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_pixel(w, h, image::Rgba([255; 4]))
    }
    #[test]
    fn ring_and_key_boundaries() {
        for (r, width, ink, want) in [
            (16, 2.5, [0, 122, 255, 210], [45, 145, 255, 255]),
            (16, 2.5, [234, 88, 12, 210], [237, 117, 54, 255]),
            (4, 2., [15, 23, 42, 220], [47, 54, 71, 255]),
        ] {
            let mut img = white(24, 24);
            ring(&mut img, pt(0, 0), r as f64, width, ink);
            assert_eq!(img[(0, r)].0, want);
            assert_eq!(img[(r, 0)].0, want);
            assert_eq!(img[(0, 0)].0, [255; 4]);
            assert_eq!(img[(23, 23)].0, [255; 4]);
        }
        for (w, h) in [(77, 48), (78, 47), (78, 48)] {
            let mut img = white(w, h);
            pill(&mut img, "Ctrl+1");
            if (w, h) == (78, 48) {
                assert_eq!(img[(8, 10)].0, [51, 57, 73, 255]);
                assert_eq!(img[(7, 10)].0, [255; 4]);
                assert_eq!(img[(8, 34)].0, [255; 4]);
                assert!(img.pixels().any(|p| p.0 == [248, 250, 252, 255]));
            } else {
                assert_eq!(img, white(w, h))
            }
        }
    }
    #[test]
    fn hints_expire_and_respect_opt_in() {
        let mut hints = Hints::default();
        let t = Instant::now();
        let cursor = pt(-10, 2);
        let sample = || Input {
            cursor,
            right: true,
            chord: "Ctrl + 1".into(),
            ..Default::default()
        };
        let mut image = white(140, 92);
        hints.paint(&mut image, cursor, false, false, sample(), t);
        assert_eq!(image, white(140, 92));
        hints.paint(&mut image, cursor, true, true, sample(), t);
        assert_eq!(image[(16, 0)].0, [237, 117, 54, 255]);
        assert_eq!(image[(4, 0)].0, [47, 54, 71, 255]);
        for ms in [899, 900] {
            let mut image = white(140, 92);
            hints.paint(
                &mut image,
                cursor,
                true,
                false,
                Input::default(),
                t + Duration::from_millis(ms),
            );
            assert_eq!(image == white(140, 92), ms == 900)
        }
    }
}
