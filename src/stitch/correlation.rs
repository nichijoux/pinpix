use super::View;
use std::ops::Range;
type Span = Range<usize>;
type Signature = [u8; 12];

#[inline]
fn distance(a: &[u8], b: &[u8]) -> u32 {
    a[0].abs_diff(b[0]) as u32 + a[1].abs_diff(b[1]) as u32 + a[2].abs_diff(b[2]) as u32
}
fn band(
    a: View<'_>,
    b: View<'_>,
    xs: Span,
    ys: Span,
    delta: (i32, i32),
    step: (usize, usize),
    limit: f64,
) -> f64 {
    let (dx, dy) = delta;
    let (x, y) = (dx.unsigned_abs() as usize, dy.unsigned_abs() as usize);
    let cols = xs.len().saturating_sub(x);
    let rows = ys.len().saturating_sub(y);
    if cols == 0 || rows == 0 || if dx == 0 { rows < 24 } else { cols < 24 } {
        return 999.;
    }
    let (ax, bx) = (
        xs.start + dx.max(0) as usize,
        xs.start + (-dx).max(0) as usize,
    );
    let (ay, by) = (
        ys.start + dy.max(0) as usize,
        ys.start + (-dy).max(0) as usize,
    );
    let samples = (3 * cols.div_ceil(step.0) * rows.div_ceil(step.1)) as f64;
    let cutoff = (limit * samples).ceil() as u64;
    let mut sum = 0u64;
    for j in (0..rows).step_by(step.1) {
        let p = &a.row(ay + j)[ax * 4..(ax + cols) * 4];
        let q = &b.row(by + j)[bx * 4..(bx + cols) * 4];
        for i in (0..cols * 4).step_by(step.0 * 4) {
            sum += distance(&p[i..], &q[i..]) as u64;
        }
        if sum > cutoff {
            return 999.;
        }
    }
    sum as f64 / samples
}
fn sticky(a: View<'_>, b: View<'_>, xs: Span, reverse: bool) -> usize {
    let mut n = 0;
    for i in 0..a.height / 3 {
        let y = if reverse { a.height - 1 - i } else { i };
        let (p, q) = (a.row(y), b.row(y));
        let mut sum = 0;
        for x in xs.clone().step_by(4) {
            sum += distance(&p[x * 4..], &q[x * 4..]);
        }
        if sum as f64 / (xs.len().div_ceil(4) * 3) as f64 >= 1.5 {
            break;
        }
        n += 1;
    }
    if n < 16 { 0 } else { n }
}
fn signatures(buf: &mut Vec<Signature>, frame: View<'_>, xs: Span, ys: Span) {
    buf.clear();
    buf.reserve(ys.len());
    let quarter = xs.len() / 4;
    for y in ys {
        let row = frame.row(y);
        let mut sig = [0; 12];
        for band in 0..4 {
            let start = xs.start + band * quarter;
            let end = if band == 3 { xs.end } else { start + quarter };
            let (mut r, mut g, mut b) = (0, 0, 0);
            for pixel in row[start * 4..end * 4].as_chunks::<4>().0.iter().step_by(2) {
                r += pixel[0] as u32;
                g += pixel[1] as u32;
                b += pixel[2] as u32;
            }
            let n = (end - start).div_ceil(2) as u32;
            sig[band * 3..band * 3 + 3].copy_from_slice(&[
                (r / n) as u8,
                (g / n) as u8,
                (b / n) as u8,
            ]);
        }
        buf.push(sig);
    }
}
#[derive(Default)]
pub(super) struct Rows {
    a: Vec<Signature>,
    b: Vec<Signature>,
    previous_body: Span,
}
impl Rows {
    // Only advance with the actual saved viewport, even on a reverse
    // scroll that did not change the output canvas.
    pub fn accepted(&mut self) {
        std::mem::swap(&mut self.a, &mut self.b);
    }
    pub fn vertical(
        &mut self,
        prev: View<'_>,
        cur: View<'_>,
        fixed: &mut (usize, usize),
    ) -> (i32, f64, Span) {
        let (w, h) = cur.dimensions();
        let x0 = 8.min(w / 8);
        let xs = x0..w.min((x0 + 8).max(w.saturating_sub(22)));
        let top = sticky(prev, cur, xs.clone(), false);
        let bottom = sticky(prev, cur, xs.clone(), true);
        if top > fixed.0 && top < h / 3 {
            fixed.0 = top
        }
        if bottom > fixed.1 && bottom < h / 3 {
            fixed.1 = bottom
        }
        let mut body = fixed.0..h - fixed.1;
        if body.len() < 32 {
            *fixed = (0, 0);
            body = 0..h
        }
        let max = (body.len() as f64 * 0.82) as i32;
        if max < 8 || xs.len() < 4 {
            return (0, 999., body);
        }
        if band(prev, cur, xs.clone(), body.clone(), (0, 0), (6, 4), 1.2) < 1.2 {
            return (0, 0., body);
        }
        // Width is fixed by Stitcher; sticky header/footer detection can
        // still change the range of rows included in the signature.
        if self.previous_body != body {
            signatures(&mut self.a, prev, xs.clone(), body.clone());
            self.previous_body = body.clone();
        }
        signatures(&mut self.b, cur, xs.clone(), body.clone());

        // Exact scrolling is common. The first zero signature score also
        // wins the tie break if the pixel comparison verifies it.
        let candidates =
            (-max / 2..=max).filter(|&dy| dy != 0 && body.len() - dy.unsigned_abs() as usize >= 24);
        let score = |dy, limit| band(prev, cur, xs.clone(), body.clone(), (0, dy), (4, 2), limit);
        if let Some(dy) = candidates.clone().find(|&dy| {
            let n = body.len() - dy.unsigned_abs() as usize;
            let (a, b) = if dy > 0 {
                (&self.a, &self.b)
            } else {
                (&self.b, &self.a)
            };
            a[a.len() - n..] == b[..n]
        }) && score(dy, 0.) == 0.
        {
            return (dy, 0., body);
        }

        // Preserve the first four smallest mean distances. No later rows can
        // rescue a candidate once its partial sum exceeds the fourth score.
        let mut best = [(0, f64::MAX); 4];
        for dy in candidates {
            let overlap = body.len() - dy.unsigned_abs() as usize;
            let p = &self.a[dy.max(0) as usize..];
            let q = &self.b[(-dy).max(0) as usize..];
            let bytes = (overlap * 12) as f64;
            let cutoff = best[3].1 * bytes + 1.;
            let mut total = 0u32;
            for (i, (a, b)) in p.iter().zip(q).enumerate() {
                for k in 0..12 {
                    total += a[k].abs_diff(b[k]) as u32
                }
                if i % 16 == 15 && total as f64 > cutoff {
                    break;
                }
            }
            let score = total as f64 / bytes;
            if score < best[3].1 {
                best[3] = (dy, score);
                for j in (1..4).rev() {
                    if best[j].1 >= best[j - 1].1 {
                        break;
                    }
                    best.swap(j, j - 1)
                }
            }
        }
        let mut shift = (0, f64::MAX);
        for (dy, _) in best {
            if dy != 0 {
                let score = score(dy, shift.1);
                if score < shift.1 {
                    shift = (dy, score)
                }
            }
        }
        (shift.0, shift.1, body)
    }
}

pub(super) fn horizontal(prev: View<'_>, cur: View<'_>) -> (i32, f64) {
    let (w, h) = cur.dimensions();
    let max = (w as f64 * 0.8) as i32;
    if max < 8 {
        return (0, 999.);
    }
    let y0 = 8.min(h / 8);
    let ys = y0..h.min((y0 + 8).max(h.saturating_sub(20)));
    // Probe for a perfect match in the same order as the coarse search.
    // On the first non-matching scanline the candidate can be discarded.
    let coarse = (-max / 2..=max).step_by(4).filter(|&dx| dx != 0);
    let score = |dx, step, limit| band(prev, cur, 0..w, ys.clone(), (dx, 0), (step, step), limit);
    if let Some(dx) = coarse.clone().find(|&dx| score(dx, 6, 0.) == 0.) {
        return (dx, 0.);
    }
    let mut best = (0, f64::MAX);
    let sample = |dx: i32, step: usize, best: &mut (i32, f64)| {
        if dx == 0 {
            return;
        }
        let score = score(dx, step, best.1);
        if score < best.1 {
            *best = (dx, score)
        }
    };
    for dx in coarse {
        sample(dx, 6, &mut best)
    }
    for dx in (-max / 2).max(best.0 - 5)..=max.min(best.0 + 5) {
        sample(dx, 3, &mut best)
    }
    best
}
