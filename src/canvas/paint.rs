use super::*;
use image::Rgba;

pub(super) fn blend(img: &mut RgbaImage, x: i32, y: i32, c: Color) {
    if let Some(px) = img.get_pixel_mut_checked(x as _, y as _) {
        blend_pixel(&mut px.0, c);
    }
}

#[inline]
fn blend_pixel(px: &mut Color, c: Color) {
    match c[3] {
        0 => (),
        255 => *px = c,
        a => {
            let a = a as u32;
            for (out, incoming) in px.iter_mut().zip([c[0], c[1], c[2], 255]) {
                *out = ((incoming as u32 * a + *out as u32 * (255 - a) + 127) / 255) as u8;
            }
        }
    }
}

fn fill(span: &mut [Color], c: Color) {
    if c[3] == 255 {
        span.fill(c);
    } else {
        span.iter_mut().for_each(|p| blend_pixel(p, c));
    }
}

// Paint the gaps between holes. A single scan also handles overlapping spotlights.
fn shade(img: &mut RgbaImage, area: Rect, holes: &mut [Rect], c: Color) {
    if area.empty() || c[3] == 0 {
        return;
    }
    holes.sort_unstable_by_key(|r| r.l);
    let w = img.width() as usize;
    let pixels = img.as_chunks_mut::<4>().0;
    for y in area.t..area.b {
        let row = &mut pixels[y as usize * w..][..w];
        let mut x = area.l;
        for hole in holes
            .iter()
            .filter(|r| !r.empty() && (r.t..r.b).contains(&y))
        {
            if x < hole.l {
                fill(&mut row[x as usize..hole.l.min(area.r) as usize], c);
            }
            x = x.max(hole.r).min(area.r);
        }
        fill(&mut row[x as usize..area.r as usize], c);
    }
}
fn coverage(c: Color, value: f64) -> Color {
    [
        c[0],
        c[1],
        c[2],
        (c[3] as f64 * value.clamp(0., 1.) + 0.5) as u8,
    ]
}
pub fn disc(img: &mut RgbaImage, p: Pos, r: f64, c: Color) {
    let outer = r + 0.5;
    let inner = (r - 0.5).max(0.);
    let (w, h) = (img.width() as usize, img.height() as i32);
    let rows = ((p.y - outer).floor() as i32).max(0)..((p.y + outer).ceil() as i32).min(h);
    let pixels = img.as_chunks_mut::<4>().0;
    for y in rows {
        let dy = y as f64 - p.y;
        let extent = |radius: f64| (radius * radius - dy * dy).max(0.).sqrt();
        let outside = extent(outer);
        let inside = extent(inner);
        let start = ((p.x - outside).floor() as usize).min(w);
        let end = ((p.x + outside).ceil() as usize).min(w);
        let near = ((p.x - inside).ceil() as usize).min(w);
        let far = ((p.x + inside).ceil() as usize).min(w);
        let row = &mut pixels[y as usize * w..][..w];
        fill(&mut row[near..far], c);
        for x in (start..near).chain(far..end) {
            let d = (x as f64 - p.x).hypot(dy);
            blend_pixel(&mut row[x], coverage(c, outer - d));
        }
    }
}
pub fn line(img: &mut RgbaImage, start: Pos, end: Pos, c: Color, width: f64) {
    line_at(img, start, end, c, width, Pt::default())
}
// Restrict the original sample indices, not the endpoints. Rebuilding a
// shorter segment would change spacing and opacity along the visible path.
pub(super) fn samples(
    start: Pos,
    end: Pos,
    density: f64,
    bounds: Rect,
    radius: f64,
) -> impl Iterator<Item = Pos> {
    let v = end - start;
    let steps = ((v.len() * density).ceil() as usize).max(1);
    let (mut first, mut last) = (0, steps.saturating_add(1));
    if steps == usize::MAX || bounds.empty() {
        last = 0;
    } else if steps > 64 {
        for (p, d, lo, hi) in [
            (start.x, v.x, bounds.l, bounds.r),
            (start.y, v.y, bounds.t, bounds.b),
        ] {
            if d == 0. {
                continue;
            }
            let a = (lo as f64 - radius - 1. - p) / d * steps as f64;
            let b = (hi as f64 + radius + 1. - p) / d * steps as f64;
            first = first.max(a.min(b).floor() as usize);
            last = last.min((a.max(b).ceil() as usize).saturating_add(1));
        }
    }
    (first..last).map(move |i| start + v * (i as f64 / steps as f64))
}
fn line_at(img: &mut RgbaImage, start: Pos, end: Pos, c: Color, width: f64, origin: Pt) {
    let radius = width.max(1.) / 2.;
    let bounds = Rect::image(img).shift(origin);
    for point in samples(start, end, 1.5, bounds, radius) {
        disc(img, point - origin.into(), radius, c)
    }
}
fn rectangle(img: &mut RgbaImage, a: &Annotation) {
    let r = a.area().intersect(Rect::image(img));
    let hole = if a.filled {
        Rect::default()
    } else {
        r.grow(-(a.stroke_width.round() as i32).max(1))
    };
    shade(img, r, &mut [hole], a.color)
}
fn ellipse(img: &mut RgbaImage, a: &Annotation) {
    let r = a.area();
    let (rx, ry) = (r.w() as f64 / 2., r.h() as f64 / 2.);
    if rx < 1. || ry < 1. {
        return;
    }
    let (cx, cy) = (r.l as f64 + rx, r.t as f64 + ry);
    let sw = a.stroke_width.max(1.5);
    let outer = r.grow(sw as i32).intersect(Rect::image(img));
    let (w, h) = (img.width() as usize, img.height() as i32);
    let pixels = img.as_chunks_mut::<4>().0;
    let edge = sw / 2. + 0.5;
    let margin = if a.filled { 0. } else { edge / rx.min(ry) };
    for y in outer.t..=outer.b.min(h - 1) {
        let dy = (y as f64 - cy) / ry;
        // Skip the interior of a hollow ellipse. Evaluate the original
        // coverage on both edges, leaving a pixel of rounding tolerance.
        let extent = |k: f64| rx * (k * k - dy * dy).max(0.).sqrt();
        let outside = extent(1. + margin) + 1.;
        let inside = (extent((1. - margin).max(0.)) - 1.).max(0.);
        let left = outer.l.max((cx - outside).floor() as i32);
        let right = outer.r.min((cx + outside).ceil() as i32).min(w as i32 - 1);
        if left > right {
            continue;
        }
        let row = &mut pixels[y as usize * w..][..w];
        let near = ((cx - inside).ceil() as i32).clamp(left, right + 1);
        let far = ((cx + inside).ceil() as i32).clamp(left, right + 1);
        if a.filled {
            fill(&mut row[near as usize..far as usize], a.color);
        }
        for x in (left..near).chain(far..=right) {
            let d = ((x as f64 - cx) / rx).hypot(dy);
            if a.filled {
                if d <= 1. {
                    blend_pixel(&mut row[x as usize], a.color)
                }
            } else {
                let amount = edge - (d - 1.).abs() * rx.min(ry);
                blend_pixel(&mut row[x as usize], coverage(a.color, amount));
            }
        }
    }
}
/// Sample strokes in selection coordinates. Translating the endpoints
/// before interpolation can round antialiased coverage differently.
pub fn stroke(img: &mut RgbaImage, a: &Annotation, origin: Pt) {
    if a.kind != Tool::Arrow {
        let (mut c, mut width) = (a.color, a.stroke_width);
        if a.kind == Tool::Highlight {
            c[3] = 96;
            width = (width * 3.5).max(14.)
        }
        for pair in a.points.windows(2) {
            line_at(img, pair[0], pair[1], c, width, origin)
        }
        return;
    }
    let v = a.end - a.start;
    let d = v.len();
    if d < 2. {
        return;
    }
    let len = (d * 0.45).min((a.stroke_width * 4.5).max(14.));
    let unit = pos(v.x / d, v.y / d);
    let base = a.end - unit * len;
    let wing = pos(-unit.y, unit.x) * (len * 0.62 * 0.5);
    line_at(
        img,
        a.start,
        a.end - unit * len * 0.72,
        a.color,
        a.stroke_width,
        origin,
    );
    let [a1, b, c] = [a.end, base + wing, base - wing];
    let r = bounds(&[a1, b, c]).intersect(Rect::image(img).shift(origin));
    let edge = |a: Pos, b: Pos, p: Pos| (p.x - a.x) * (b.y - a.y) - (p.y - a.y) * (b.x - a.x);
    let area = edge(a1, b, c);
    if area.abs() < 1e-6 {
        return;
    }
    for y in r.t..=r.b {
        for x in r.l..=r.r {
            let p = pos(x as f64 + 0.5, y as f64 + 0.5);
            if [edge(b, c, p), edge(c, a1, p), edge(a1, b, p)]
                .iter()
                .all(|v| *v * area >= 0.)
            {
                blend(img, x - origin.x, y - origin.y, a.color)
            }
        }
    }
}

/// 96 glyphs of X11 misc-fixed (public domain), packed into six bits per
/// row. Same 7×13 metrics and U+FFFD fallback as the baseline export font.
/// Source and attribution are recorded in resources/fixed-7x13.LICENSE.
pub fn text(img: &mut RgbaImage, origin: Pt, s: &str, c: Color) {
    if origin.y >= img.height() as i32 || origin.y < -13 {
        return;
    }
    const GLYPHS: &[u8; 96 * 13] = include_bytes!("../../resources/fixed-7x13.bin");
    let alpha = c[3] as u32;
    let src = c.map(|v| v as u32 * 257 * alpha / 255);
    for (i, ch) in s.chars().enumerate() {
        let base = if (' '..='~').contains(&ch) {
            ch as usize - 32
        } else {
            95
        } * 13;
        let left = origin.x + i as i32 * 7;
        if left >= img.width() as i32 {
            break;
        }
        for j in 0..13 {
            let row = GLYPHS[base + j];
            for k in 0..6 {
                if row & (1 << k) == 0 {
                    continue;
                }
                let Some(dst) =
                    img.get_pixel_mut_checked((left + k) as u32, (origin.y + 1 + j as i32) as u32)
                else {
                    continue;
                };
                // Glyph blending uses 16-bit premultiplied source channels.
                for channel in 0..4 {
                    let fg = if channel == 3 {
                        alpha * 257
                    } else {
                        src[channel]
                    };
                    dst[channel] =
                        ((dst[channel] as u32 * (255 - alpha) * 257 / 255 + fg) >> 8) as u8;
                }
            }
        }
    }
}
fn watermark(img: &mut RgbaImage, s: &str, mut c: Color, opacity: f64) {
    if s.is_empty() {
        return;
    }
    c[3] = (if opacity <= 0. { 0.25 } else { opacity } * 255.) as u8;
    let step = (s.chars().count() * 12 + 60).max(140);
    for (i, y) in (24..img.height()).step_by(90).enumerate() {
        for x in (16 + (i % 2) * step / 2..img.width() as usize).step_by(step) {
            text(img, pt(x as _, y as _), s, c)
        }
    }
}
fn rounded(src: &RgbaImage, style: &Style) -> RgbaImage {
    let (w, h) = (src.width() as i32, src.height() as i32);
    let pad = style.shadow_size.clamp(0, 1024);
    let radius = style.corner_radius as f64;
    let shadow = if style.shadow_alpha == 0 {
        72
    } else {
        style.shadow_alpha
    };
    let mut dst = RgbaImage::new((w + 2 * pad) as _, (h + 2 * pad) as _);
    let (bx, by) = (w as f64 / 2., h as f64 / 2.);
    let sdf = |x: f64, y: f64| {
        let (qx, qy) = (x.abs() - bx + radius, y.abs() - by + radius);
        qx.max(0.).hypot(qy.max(0.)) + qx.max(qy).min(0.) - radius
    };
    let cx = bx + pad as f64;
    let cy = by + pad as f64 + pad as f64 * 0.18;
    let r = style.corner_radius.max(0);
    let width = w + 2 * pad;
    for y in 0..h + 2 * pad {
        let sy = y - pad;
        // A fully covered opaque pixel replaces its shadow exactly. Keep the
        // original SDF and blend at the corners and under translucent pixels.
        let (left, right) = if (0..h).contains(&sy) && r <= w.min(h) / 2 {
            let inset = if sy < r || sy >= h - r { r } else { 0 };
            let start = (sy as usize * w as usize + inset as usize) * 4;
            let end = start + (w - 2 * inset) as usize * 4;
            let row = &src.as_raw()[start..end];
            if opaque(row) {
                let at = (y as usize * width as usize + (pad + inset) as usize) * 4;
                dst.as_mut()[at..at + row.len()].copy_from_slice(row);
                (inset, w - inset)
            } else {
                (0, 0)
            }
        } else {
            (0, 0)
        };
        if pad > 0 {
            for x in (0..pad + left).chain(pad + right..width) {
                let d = sdf(x as f64 - cx, y as f64 - cy);
                if d <= pad as f64 {
                    let t = 1. - d.max(0.) / pad as f64;
                    blend(&mut dst, x, y, [15, 23, 42, (shadow as f64 * t * t) as u8]);
                }
            }
        }
        if !(0..h).contains(&sy) {
            continue;
        }
        for x in (0..left).chain(right..w) {
            let alpha = if radius > 0. {
                0.5 - sdf(x as f64 + 0.5 - bx, sy as f64 + 0.5 - by)
            } else {
                1.
            };
            if alpha > 0. {
                let p = src[(x as u32, sy as u32)];
                blend(&mut dst, x + pad, y, coverage(p.0, alpha))
            }
        }
    }
    dst
}

pub fn render(base: &RgbaImage, annotations: &[Annotation], style: &Style) -> RgbaImage {
    compose(base.clone(), Some(base), annotations, style)
}

/// The crop belongs to this render. Only magnifiers sample the untouched
/// source, even when earlier marks have already changed those pixels.
pub fn render_owned(base: RgbaImage, annotations: &[Annotation], style: &Style) -> RgbaImage {
    if annotations.iter().any(|a| a.kind == Tool::Magnifier) {
        return render(&base, annotations, style);
    }
    compose(base, None, annotations, style)
}
fn compose(
    mut img: RgbaImage,
    source: Option<&RgbaImage>,
    annotations: &[Annotation],
    style: &Style,
) -> RgbaImage {
    if annotations.is_empty() && style.plain() {
        return img;
    }
    let alpha = !is_opaque(&img);
    if alpha {
        for p in img.pixels_mut() {
            let rgb = premul(&p.0);
            p.0[..3].copy_from_slice(&rgb);
        }
    }
    let mut spots = Vec::new();
    for a in annotations {
        match a.kind {
            Tool::Mosaic => effects::mosaic(&mut img, a.area(), a.block_size.max(6)),
            Tool::Blur => effects::blur(&mut img, a.area(), a.block_size.max(4)),
            Tool::Erase => effects::erase(&mut img, a),
            Tool::Magnifier => {
                effects::magnify(&mut img, source.expect("original for magnifier"), a)
            }
            Tool::Spotlight => spots.push(a.area()),
            _ => (),
        }
    }
    if !spots.is_empty() {
        let area = Rect::image(&img);
        shade(&mut img, area, &mut spots, [15, 23, 42, 135]);
    }
    let mut marked = false;
    for a in annotations {
        match a.kind {
            Tool::Rect => rectangle(&mut img, a),
            Tool::Ellipse => ellipse(&mut img, a),
            Tool::Arrow | Tool::Brush | Tool::Polyline | Tool::Highlight => {
                stroke(&mut img, a, Pt::default())
            }
            Tool::Step => {
                let r = (a.font_size * 0.75).max(14.);
                disc(&mut img, a.start, r + 1.5, [255, 255, 255, 245]);
                disc(&mut img, a.start, r, a.color);
                let label = a.step_number.to_string();
                text(
                    &mut img,
                    pt(
                        (a.start.x as i32).saturating_sub(label.len() as i32 * 7 / 2),
                        (a.start.y as i32).saturating_sub(6),
                    ),
                    &label,
                    [255; 4],
                )
            }
            Tool::Text => text(
                &mut img,
                pt(a.start.x as i32, a.start.y as i32),
                &a.text,
                a.color,
            ),
            Tool::Watermark => {
                marked = true;
                watermark(
                    &mut img,
                    if a.text.is_empty() {
                        &style.watermark
                    } else {
                        &a.text
                    },
                    a.color,
                    a.opacity,
                )
            }
            _ => (),
        }
    }
    if !marked {
        watermark(&mut img, &style.watermark, [120, 130, 145, 72], 0.28)
    }
    let corners = style.corner_radius > 0 || style.shadow_size > 0;
    if corners {
        img = rounded(&img, style)
    }
    if alpha || corners {
        for p in img.pixels_mut() {
            match p[3] {
                255 => (),
                0 => *p = Rgba([0; 4]),
                a => {
                    for v in &mut p.0[..3] {
                        *v = ((*v as u32 * 65535 / a as u32) >> 8) as u8
                    }
                }
            }
        }
    }
    img
}

#[cfg(test)]
#[test]
fn owned_crops_reuse_storage_and_preserve_the_magnifier_source() {
    let src = RgbaImage::from_fn(140, 120, |x, y| Rgba([x as u8, y as u8, 88, (x + y) as u8]));
    let mut marks = vec![Annotation {
        kind: Tool::Blur,
        start: pos(8., 8.),
        end: pos(95., 82.),
        block_size: 7,
        ..Default::default()
    }];
    let src_copy = src.clone();
    let ptr = src_copy.as_ptr();
    let result = render_owned(src_copy, &marks, &Style::default());
    assert_eq!(result.as_ptr(), ptr);
    assert_eq!(result, render(&src, &marks, &Style::default()));
    marks.push(Annotation {
        kind: Tool::Magnifier,
        start: pos(64., 60.),
        end: pos(91., 70.),
        ..Default::default()
    });
    for style in [
        Style::default(),
        Style {
            corner_radius: 7,
            shadow_size: 4,
            ..Default::default()
        },
    ] {
        assert_eq!(
            render_owned(src.clone(), &marks, &style),
            render(&src, &marks, &style)
        );
    }
    let bgra = bgra_copy(&src);
    assert!(
        src.pixels()
            .zip(bgra.pixels())
            .all(|(a, b)| b.0 == [a[2], a[1], a[0], a[3]])
    );
}
