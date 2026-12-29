use super::*;
use crate::geometry::rect;
use image::Rgba;

pub fn padded(src: &RgbaImage) -> RgbaImage {
    let [r, g, b] = super::super::system::edge(src, 16);
    let pad = PAD as u32;
    let mut out = RgbaImage::from_pixel(
        src.width() + 2 * pad,
        src.height() + 2 * pad,
        Rgba([r, g, b, 255]),
    );
    image::imageops::replace(&mut out, src, pad as i64, pad as i64);
    out
}

/// Bilinear sampling of a literal input crop, without allocating a separate
/// image for each text box. The right side of a shorter batch member stays zero.
pub fn bgr(
    src: &RgbaImage,
    crop: Rect,
    dst: &mut [f32],
    width: usize,
    stride: usize,
    height: usize,
) {
    let plane = height * stride;
    let axis = |v: usize, begin: i32, n: i32, target: usize| {
        let s = (v as f64 + 0.5) * (n as f64 / target as f64) - 0.5;
        let a = (s.floor() as i32).clamp(0, n - 1);
        (
            (begin + a) as u32,
            (begin + (a + 1).min(n - 1)) as u32,
            (s - a as f64).max(0.),
        )
    };
    let xs: Vec<_> = (0..width)
        .map(|x| axis(x, crop.l, crop.w(), width))
        .collect();
    for y in 0..height {
        let (y0, y1, fy) = axis(y, crop.t, crop.h(), height);
        for (x, &(x0, x1, fx)) in xs.iter().enumerate() {
            let at = y * stride + x;
            for c in 0..3 {
                let row = |yy| src[(x0, yy)][c] as f64 * (1. - fx) + src[(x1, yy)][c] as f64 * fx;
                let sample = row(y0) * (1. - fy) + row(y1) * fy;
                dst[(2 - c) * plane + at] = (sample * (1. / 127.5) - 1.) as f32;
            }
        }
    }
}
pub fn input(src: &RgbaImage) -> (Vec<f32>, usize, usize) {
    let (w, h) = src.dimensions();
    let scale = (736. / w.min(h) as f64)
        .clamp(1., 2.)
        .min(1600. / w.max(h) as f64);
    let dim = |n: u32| ((n as f64 * scale / 32.).round() as usize).max(1) * 32;
    let (w, h) = (dim(w), dim(h));
    let mut data = vec![0.; 3 * w * h];
    bgr(src, Rect::image(src), &mut data, w, w, h);
    (data, w, h)
}

/// Dilate one pixel then flood eight-connected components in raster order.
/// Score the dilated component against the original probabilities.
pub fn boxes(probs: &[f32], w: usize, h: usize, bounds: Rect) -> Vec<(Rect, f32)> {
    let mut items = vec![];
    if w == 0 || h == 0 || w.saturating_mul(h) > probs.len() || bounds.empty() {
        return items;
    }
    let mut mask = vec![0u8; w * h];
    let (sx, sy) = (bounds.w() as f64 / w as f64, bounds.h() as f64 / h as f64);
    for (i, p) in probs[..w * h].iter().enumerate() {
        if *p > 0.30 {
            let (x, y) = (i % w, i / w);
            for row in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                mask[row * w + x.saturating_sub(1)..=row * w + (x + 1).min(w - 1)].fill(1);
            }
        }
    }
    let mut queue = Vec::with_capacity(256);
    for i in 0..mask.len() {
        if mask[i] == 0 {
            continue;
        }
        mask[i] = 0;
        queue.clear();
        queue.push(i);
        let (mut l, mut t, mut r, mut b) = (i % w, i / w, i % w, i / w);
        let mut score = 0.;
        let mut j = 0;
        while j < queue.len() {
            let k = queue[j];
            j += 1;
            let (x, y) = (k % w, k / w);
            l = l.min(x);
            r = r.max(x);
            t = t.min(y);
            b = b.max(y);
            score += probs[k] as f64;
            for row in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for col in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    let k = row * w + col;
                    if mask[k] != 0 {
                        mask[k] = 0;
                        queue.push(k);
                    }
                }
            }
        }
        let (bw, bh) = ((r - l + 1) as f64, (b - t + 1) as f64);
        let score = (score / queue.len() as f64) as f32;
        if bw < 3. || bh < 3. || score < 0.50 {
            continue;
        }
        let d = (bw * bh) * 1.6 / (2. * (bw + bh));
        let (dx, dy) = ((d * 0.85).max(1.), (d * 0.90).max(1.));
        let area = rect(
            ((l as f64 - dx) * sx).floor() as i32,
            ((t as f64 - dy) * sy).floor() as i32,
            (((r + 1) as f64 + dx) * sx).ceil() as i32,
            (((b + 1) as f64 + dy) * sy).ceil() as i32,
        )
        .intersect(bounds);
        if area.w() >= 4 && area.h() >= 4 {
            items.push((area, score));
            if items.len() >= 1000 {
                break;
            }
        }
    }
    items
}
#[test]
fn expansion_noise_and_layout() {
    let mut probs = vec![0.; 800];
    for y in 5..13 {
        for x in 4..14 {
            probs[y * 40 + x] = 1.
        }
    }
    probs[18 * 40 + 35] = 1.;
    let r = rect(0, 0, 80, 40);
    assert_eq!(boxes(&probs, 40, 20, r), [(rect(0, 0, 38, 36), 2. / 3.)]);
    assert!(boxes(&probs[..600], 40, 20, r).is_empty());
    let img = RgbaImage::from_pixel(80, 32, Rgba([255, 0, 51, 255]));
    let (tensor, w, h) = input(&img);
    assert_eq!((w, h, tensor.len()), (160, 64, 3 * 160 * 64));
    assert_eq!(
        [tensor[0], tensor[w * h], tensor[2 * w * h]],
        [-0.6, -1., 1.]
    );
    let mut row = [0.; 12];
    bgr(&img, Rect::image(&img), &mut row, 2, 4, 1);
    assert_eq!(row, [-0.6, -0.6, 0., 0., -1., -1., 0., 0., 1., 1., 0., 0.]);
}
