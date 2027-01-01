use super::*;

pub(super) fn mosaic(img: &mut RgbaImage, region: Rect, block: i32) {
    let r = region.intersect(Rect::image(img));
    let block = block.clamp(4, 32768);
    let w = img.width() as usize;
    let data = img.as_chunks_mut::<4>().0;
    for top in (r.t..r.b).step_by(block as usize) {
        let bottom = r.b.min(top.saturating_add(block));
        for left in (r.l..r.r).step_by(block as usize) {
            let right = r.r.min(left.saturating_add(block));
            let range = |y: i32| y as usize * w + left as usize..y as usize * w + right as usize;
            let mut total = [0u64; 3];
            for y in top..bottom {
                for &[r, g, b, _] in &data[range(y)] {
                    total[0] += r as u64;
                    total[1] += g as u64;
                    total[2] += b as u64;
                }
            }
            let count = ((right - left) * (bottom - top)) as u64;
            let color = total.map(|v| (v / count) as u8);
            for y in top..bottom {
                for p in &mut data[range(y)] {
                    p[..3].copy_from_slice(&color);
                }
            }
        }
    }
}
pub(super) fn magnify(img: &mut RgbaImage, src: &RgbaImage, a: &Annotation) {
    let r = (a.end - a.start).len();
    let r = if r < 24. { 52. } else { r };
    let zoom = if a.zoom_factor < 1.5 {
        2.2
    } else {
        a.zoom_factor
    };
    let pos = a.start;
    let region = rect(
        (pos.x - r - 3.) as i32,
        (pos.y - r - 3.) as i32,
        (pos.x + r + 4.) as i32,
        (pos.y + r + 4.) as i32,
    )
    .intersect(Rect::image(img));
    let inv = 1. / zoom;
    let inner = (r - 1.).powi(2);
    let outer = (r + 3.).powi(2);
    for y in region.t..region.b {
        let dy = y as f64 - pos.y;
        let sy = (pos.y + dy * inv).round() as i32;
        for x in region.l..region.r {
            let dx = x as f64 - pos.x;
            let squared = dx * dx + dy * dy;
            if squared > outer {
                continue;
            }
            // Preserve the original hypot rounding at the two boundaries.
            let dist = if squared < inner { 0. } else { dx.hypot(dy) };
            if dist <= r {
                let sx = (pos.x + dx * inv).round() as i32;
                if let Some(px) = src.get_pixel_checked(sx as _, sy as _) {
                    img.put_pixel(x as _, y as _, *px)
                }
            } else if dist <= r + 2.5 {
                paint::blend(img, x, y, a.color)
            }
        }
    }
}

// For a window of n pixels the sum is at most 255*n. Rounding 2^20/n
// upwards adds less than 255*n/2^20 to the quotient. Since 255*49^2
// is below 2^20, this error is smaller than 1/n, the smallest distance
// to the next integer. The shift gives exactly the original floor, even
// at the brightest value. Precompute once for both passes.
fn box_average(span: usize) -> impl Fn(u16) -> u8 {
    debug_assert!((5..=49).contains(&span));
    let multiplier = (1u32 << 20).div_ceil(span as u32);
    move |sum| ((u32::from(sum) * multiplier) >> 20) as u8
}

/// Two separable box passes with edge replication and truncation after each
/// pass. Only keep the horizontal rows needed by the vertical running sum.
pub fn blur(img: &mut RgbaImage, region: Rect, radius: i32) {
    let r = region.intersect(Rect::image(img));
    if r.empty() {
        return;
    }
    let radius = if radius < 2 {
        6
    } else {
        radius.min(24) as usize
    };
    let span = radius * 2 + 1;
    let average = box_average(span);
    // In each direction the accumulator holds span - 1 samples.
    // Add the last sample, write RGB only, then remove the oldest.
    let slide = |sum: &mut [u16; 3], out: &mut [u8], add: &[u8], sub: &[u8]| {
        for c in 0..3 {
            let v = sum[c] + add[c] as u16;
            out[c] = average(v);
            sum[c] = v - sub[c] as u16;
        }
    };
    let (width, height) = (r.w() as usize, r.h() as usize);
    let stride = img.width() as usize * 4;
    let rows = height.min(span);
    let mut buf = vec![[0u8; 3]; rows * width];
    let mut sums = vec![[0u16; 3]; width];
    let base = r.t as usize * stride + r.l as usize * 4;
    // Delay output by one radius, so input rows are never overwritten early.
    for i in 0..height + radius {
        let incoming = i.min(height - 1) % rows * width;
        let cache = &mut buf[incoming..incoming + width];
        if i < height {
            let from = base + stride * i;
            let row = img.as_raw()[from..from + width * 4].as_chunks::<4>().0;
            use std::iter::repeat_n;
            let mut acc = [0u16; 3];
            let head = repeat_n(&row[0], radius)
                .chain(row)
                .chain(repeat_n(&row[width - 1], radius));
            let mut tail = head.clone();
            for pixel in tail.by_ref().take(span - 1) {
                for c in 0..3 {
                    acc[c] += pixel[c] as u16;
                }
            }
            for ((dst, add), sub) in cache.iter_mut().zip(tail).zip(head) {
                slide(&mut acc, dst, add, sub);
            }
        }
        let Some(y) = i.checked_sub(radius) else {
            let n = if i == 0 { radius as u16 + 1 } else { 1 };
            for (sum, p) in sums.iter_mut().zip(cache) {
                for c in 0..3 {
                    sum[c] += p[c] as u16 * n;
                }
            }
            continue;
        };
        let out = y.saturating_sub(radius) % rows * width;
        let add = &buf[incoming..incoming + width];
        let sub = &buf[out..out + width];
        let from = base + stride * y;
        let dst = img.as_mut()[from..from + 4 * width].as_chunks_mut::<4>().0;
        for ((sum, pixel), (a, b)) in sums.iter_mut().zip(dst).zip(add.iter().zip(sub)) {
            slide(sum, pixel, a, b);
        }
    }
}

#[cfg(test)]
#[test]
fn box_average_matches_division_for_every_reachable_sum() {
    for radius in 2..=24 {
        let span = 2 * radius + 1;
        let average = box_average(span);
        for sum in 0..=255 * span as u16 {
            assert_eq!(
                average(sum),
                (sum / span as u16) as u8,
                "span={span}, sum={sum}"
            );
        }
    }
}

#[derive(Clone, Copy)]
struct Span {
    left: usize,
    right: usize,
    offset: usize,
}
impl Span {
    fn index(self, x: usize) -> usize {
        self.offset.wrapping_add(x)
    }
}
/// Diffuse on the horizontal extent of the mask and its 4-neighbor border.
pub fn erase(img: &mut RgbaImage, a: &Annotation) {
    let b = a.bounds().intersect(Rect::image(img));
    if b.empty() {
        return;
    }
    let (w, h) = (b.w() as usize, b.h() as usize);
    let mut mask = vec![false; w * h];
    let index = |x, y| (y - b.t) as usize * w + (x - b.l) as usize;
    let r = (a.stroke_width * 1.4).max(8.);
    if a.points.len() > 1 {
        for pair in a.points.windows(2) {
            for center in paint::samples(pair[0], pair[1], 1., b, r) {
                let left = b.l.max((center.x - r) as i32);
                let right = b.r.min((center.x + r + 1.) as i32);
                for y in b.t.max((center.y - r) as i32)..b.b.min((center.y + r + 1.) as i32) {
                    for x in left..right {
                        let covered = &mut mask[index(x, y)];
                        // Adjacent brush stamps overlap most of their pixels.
                        if !*covered {
                            *covered = (x as f64 - center.x).hypot(y as f64 - center.y) <= r;
                        }
                    }
                }
            }
        }
    } else {
        let rect = a.area().intersect(b);
        if !rect.empty() {
            for y in rect.t..rect.b {
                mask[index(rect.l, y)..index(rect.r, y)].fill(true);
            }
        }
    }
    let mut spans = vec![
        Span {
            left: w,
            right: 0,
            offset: 0
        };
        h
    ];
    let mut total = [0u64; 3];
    let mut count = 0;
    let stride = img.width() as usize * 4;
    let base = b.t as usize * stride + b.l as usize * 4;
    for (y, span) in spans.iter_mut().enumerate() {
        let from = base + y * stride;
        for (x, c) in img.as_raw()[from..from + w * 4]
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
        {
            if mask[y * w + x] {
                span.left = span.left.min(x);
                span.right = x + 1;
            } else {
                for i in 0..3 {
                    total[i] += c[i] as u64;
                }
                count += 1;
            }
        }
    }
    if count == 0 {
        return;
    }
    let average = total.map(|v| v as f64 / count as f64);
    let band = |spans: &[Span], y: usize| {
        let (above, cur, below) = (
            spans[y.saturating_sub(1)],
            spans[y],
            spans[(y + 1).min(h - 1)],
        );
        let left = cur.left.saturating_sub(1).min(above.left).min(below.left);
        let right = (cur.right + 1).max(above.right).max(below.right).min(w);
        left..right
    };
    let slots = (0..h).map(|y| band(&spans, y).len()).sum();
    let mut grid = Vec::with_capacity(slots);
    for y in 0..h {
        let range = band(&spans, y);
        spans[y].offset = grid.len().wrapping_sub(range.start);
        for x in range {
            let p = base + y * stride + x * 4;
            grid.push(if mask[y * w + x] {
                average
            } else {
                [
                    img.as_raw()[p] as f64,
                    img.as_raw()[p + 1] as f64,
                    img.as_raw()[p + 2] as f64,
                ]
            });
        }
    }
    for _ in 0..18 {
        for y in 1..h - 1 {
            let row = spans[y];
            for x in row.left.max(1)..row.right.min(w - 1) {
                if !mask[y * w + x] {
                    continue;
                }
                let (i, up, down) = (row.index(x), spans[y - 1].index(x), spans[y + 1].index(x));
                let (left, right, u, d) = (grid[i - 1], grid[i + 1], grid[up], grid[down]);
                for k in 0..3 {
                    grid[i][k] = (left[k] + right[k] + u[k] + d[k]) * 0.25
                }
            }
        }
    }
    for (y, row) in spans.into_iter().enumerate() {
        for x in row.left..row.right {
            if !mask[y * w + x] {
                continue;
            }
            let p = base + y * stride + x * 4;
            let rgb = grid[row.index(x)].map(|channel| (channel + 0.5) as u8);
            img.as_mut()[p..p + 3].copy_from_slice(&rgb);
        }
    }
}
