use super::*;

pub(super) fn mosaic(img: &mut RgbaImage, region: Rect, block: i32) {
    let r = region.intersect(Rect::image(img));
    let block = block.clamp(4, 32768);
    for top in (r.t..r.b).step_by(block as usize) {
        for left in (r.l..r.r).step_by(block as usize) {
            let (right, bottom) = (r.r.min(left + block), r.b.min(top + block));
            let mut total = [0u64; 3];
            for y in top..bottom {
                for x in left..right {
                    let p = img.get_pixel(x as _, y as _);
                    for i in 0..3 {
                        total[i] += p[i] as u64;
                    }
                }
            }
            let count = ((right - left) * (bottom - top)) as u64;
            let color = total.map(|v| (v / count) as u8);
            for y in top..bottom {
                for x in left..right {
                    img.get_pixel_mut(x as _, y as _).0[..3].copy_from_slice(&color)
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
    for y in region.t..region.b {
        for x in region.l..region.r {
            let delta = Pos::from(pt(x, y)) - pos;
            let dist = delta.len();
            if dist <= r {
                let center = (pos + delta * (1. / zoom)).pixel();
                if let Some(px) = src.get_pixel_checked(center.x as _, center.y as _) {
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
    let (width, height) = (r.w() as usize, r.h() as usize);
    let stride = img.width() as usize * 4;
    let rows = height.min(span);
    let mut buf = vec![[0u8; 3]; rows * width];
    let mut sums = vec![[0u16; 3]; width];
    let base = r.t as usize * stride + r.l as usize * 4;
    let horizontal = |img: &RgbaImage, cache: &mut [[u8; 3]], y: usize| {
        let from = base + stride * y;
        let row = &img.as_raw()[from..from + width * 4];
        let mut acc = [0u16; 3];
        for k in 0..span {
            let x = 4 * k.saturating_sub(radius).min(width - 1);
            for i in 0..3 {
                acc[i] += row[x + i] as u16;
            }
        }
        for (x, dst) in cache[y % rows * width..][..width].iter_mut().enumerate() {
            let add = 4 * (x + radius + 1).min(width - 1);
            let sub = 4 * x.saturating_sub(radius);
            for i in 0..3 {
                dst[i] = average(acc[i]);
                acc[i] = acc[i] + row[add + i] as u16 - row[sub + i] as u16;
            }
        }
    };
    for y in 0..=radius.min(height - 1) {
        horizontal(img, &mut buf, y)
    }
    for k in 0..span {
        let offset = k.saturating_sub(radius).min(height - 1) * width;
        for (sum, p) in sums.iter_mut().zip(&buf[offset..]) {
            for i in 0..3 {
                sum[i] += p[i] as u16
            }
        }
    }
    for y in 0..height {
        let from = base + stride * y;
        let dst = &mut img.as_mut()[from..from + 4 * width];
        for (pixel, sum) in dst.as_chunks_mut::<4>().0.iter_mut().zip(&sums) {
            for i in 0..3 {
                pixel[i] = average(sum[i])
            }
        }
        if y == height - 1 {
            break;
        }
        let offset = y.saturating_sub(radius) % rows * width;
        for (sum, p) in sums.iter_mut().zip(&buf[offset..]) {
            for i in 0..3 {
                sum[i] -= p[i] as u16
            }
        }
        let add = y + radius + 1;
        if add < height {
            horizontal(img, &mut buf, add)
        }
        let offset = add.min(height - 1) % rows * width;
        for (sum, p) in sums.iter_mut().zip(&buf[offset..]) {
            for i in 0..3 {
                sum[i] += p[i] as u16
            }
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
            let v = pair[1] - pair[0];
            let steps = (v.len().ceil() as usize).max(1);
            for s in 0..=steps {
                let center = pair[0] + v * (s as f64 / steps as f64);
                for y in b.t.max((center.y - r) as i32)..b.b.min((center.y + r + 1.) as i32) {
                    for x in b.l.max((center.x - r) as i32)..b.r.min((center.x + r + 1.) as i32) {
                        if (x as f64 - center.x).hypot(y as f64 - center.y) <= r {
                            mask[index(x, y)] = true
                        }
                    }
                }
            }
        }
    } else {
        let rect = a.area().intersect(b);
        for y in rect.t..rect.b {
            for x in rect.l..rect.r {
                mask[index(x, y)] = true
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
