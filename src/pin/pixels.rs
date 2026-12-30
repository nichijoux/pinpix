//! Map straight RGBA directly into the final orientation and channel order.
use super::*;

impl Transform {
    pub fn display(self, base: &RgbaImage, marks: &[Annotation]) -> RgbaImage {
        self.pixels::<false>(base, marks)
    }

    /// BGRA bytes for GPUI only. The source used for OCR and copy stays RGBA.
    pub fn display_bgra(self, base: &RgbaImage, marks: &[Annotation]) -> RgbaImage {
        self.pixels::<true>(base, marks)
    }

    fn pixels<const BGRA: bool>(self, base: &RgbaImage, marks: &[Annotation]) -> RgbaImage {
        let rotation = self.rotation % 360;
        if !matches!(rotation, 90 | 180 | 270) && !self.flipped && !self.gray {
            if BGRA && marks.is_empty() {
                return canvas::bgra_copy(base);
            }
            let mut result = canvas::render(base, marks, &Default::default());
            if BGRA {
                for p in result.as_chunks_mut::<4>().0 {
                    p.swap(0, 2);
                }
            }
            return result;
        }
        let painted;
        let src = if marks.is_empty() {
            base
        } else {
            painted = canvas::render(base, marks, &Default::default());
            &painted
        };
        let (w, h) = src.dimensions();
        let transpose = matches!(rotation, 90 | 270);
        let (dw, dh) = if transpose { (h, w) } else { (w, h) };
        let mut dst = RgbaImage::new(dw, dh);
        if dst.is_empty() {
            return dst;
        }
        let (w, h, dw, dh) = (w as usize, h as usize, dw as usize, dh as usize);
        let input = src.as_chunks::<4>().0;
        let output = dst.as_chunks_mut::<4>().0;
        let color = |[r, g, b, a]: [u8; 4]| {
            if self.gray {
                let v = (r as f64 * 0.299 + g as f64 * 0.587 + b as f64 * 0.114) as u8;
                [v, v, v, a]
            } else if BGRA {
                [b, g, r, a]
            } else {
                [r, g, b, a]
            }
        };
        let draw = |start: usize, rows: &mut [[u8; 4]]| {
            if transpose {
                // Consecutive source pixels become adjacent output rows.
                // Keep a small strip of those rows hot instead of streaming
                // a full column of cache misses on every source row.
                const STRIP: usize = 16;
                let reverse = self.flipped ^ (rotation == 270);
                for (i, strip) in rows.chunks_mut(STRIP * dw).enumerate() {
                    let y = start + i * STRIP;
                    let n = strip.len() / dw;
                    let left = if reverse { w - y - n } else { y };
                    for (sy, row) in input.chunks_exact(w).take(h).enumerate() {
                        let x = if rotation == 90 { h - 1 - sy } else { sy };
                        let part = &row[left..left + n];
                        for (j, dest) in strip.chunks_exact_mut(dw).enumerate() {
                            dest[x] = color(part[if reverse { n - 1 - j } else { j }]);
                        }
                    }
                }
            } else {
                let reverse = self.flipped ^ (rotation == 180);
                for (i, row) in rows.chunks_exact_mut(dw).enumerate() {
                    let y = if rotation == 180 {
                        h - 1 - start - i
                    } else {
                        start + i
                    };
                    let src = &input[y * w..(y + 1) * w];
                    for (x, dest) in row.iter_mut().enumerate() {
                        *dest = color(src[if reverse { w - 1 - x } else { x }]);
                    }
                }
            }
        };
        if output.len() < 1024 * 1024 {
            draw(0, output);
        } else {
            let workers = std::thread::available_parallelism()
                .map_or(1, usize::from)
                .min(4);
            let lines = dh.div_ceil(workers);
            std::thread::scope(|scope| {
                let mut strips = output.chunks_mut(lines * dw).enumerate();
                let (_, first) = strips.next().unwrap();
                for (i, rows) in strips {
                    let draw = &draw;
                    scope.spawn(move || draw(i * lines, rows));
                }
                draw(0, first);
            });
        }
        dst
    }
}

#[test]
fn texture_matches_flip_then_rotate_on_partial_strips() {
    use image::{Rgba, imageops};
    let img = RgbaImage::from_fn(71, 23, |x, y| Rgba([x as u8, y as u8, 92, (x + y) as u8]));
    for flipped in [false, true] {
        let src = if flipped {
            imageops::flip_horizontal(&img)
        } else {
            img.clone()
        };
        for (rotation, expected) in [
            (0, src.clone()),
            (90, imageops::rotate90(&src)),
            (180, imageops::rotate180(&src)),
            (270, imageops::rotate270(&src)),
        ] {
            let tr = Transform {
                rotation,
                flipped,
                ..Default::default()
            };
            assert_eq!(tr.display(&img, &[]), expected);
            assert_eq!(tr.display_bgra(&img, &[]), canvas::bgra_copy(&expected));
        }
    }
}
