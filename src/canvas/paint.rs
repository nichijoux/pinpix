use super::*;
use image::Rgba;

pub(super) fn blend(img: &mut RgbaImage, x: i32, y: i32, c: Color) {
    if c[3] == 0 {
        return;
    }
    let Some(px) = img.get_pixel_mut_checked(x as _, y as _) else {
        return;
    };
    if c[3] == 255 {
        px.0 = c;
        return;
    }
    let a = c[3] as u32;
    for (out, incoming) in px.0.iter_mut().zip([c[0], c[1], c[2], 255]) {
        *out = ((incoming as u32 * a + *out as u32 * (255 - a) + 127) / 255) as u8;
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
    let b = rect(
        (p.x - r - 1.).floor() as i32,
        (p.y - r - 1.).floor() as i32,
        (p.x + r + 2.).ceil() as i32,
        (p.y + r + 2.).ceil() as i32,
    )
    .intersect(Rect::image(img));
    for y in b.t..b.b {
        for x in b.l..b.r {
            let d = (x as f64 - p.x).hypot(y as f64 - p.y);
            if d <= r + 0.5 {
                blend(img, x, y, coverage(c, r + 0.5 - d))
            }
        }
    }
}
pub fn line(img: &mut RgbaImage, start: Pos, end: Pos, c: Color, width: f64) {
    let v = end - start;
    let steps = ((v.len() * 1.5).ceil() as usize).max(1);
    for i in 0..=steps {
        disc(
            img,
            start + v * (i as f64 / steps as f64),
            width.max(1.) / 2.,
            c,
        )
    }
}
fn rectangle(img: &mut RgbaImage, a: &Annotation) {
    let r = a.area().intersect(Rect::image(img));
    let inner = r.grow(-(a.stroke_width.round() as i32).max(1));
    for y in r.t..r.b {
        for x in r.l..r.r {
            if a.filled || !inner.contains(pt(x, y)) {
                blend(img, x, y, a.color)
            }
        }
    }
}
fn ellipse(img: &mut RgbaImage, a: &Annotation) {
    let r = a.area();
    let (rx, ry) = (r.w() as f64 / 2., r.h() as f64 / 2.);
    if rx < 1. || ry < 1. {
        return;
    }
    let (cx, cy) = (r.l as f64 + rx, r.t as f64 + ry);
    let sw = a.stroke_width.max(1.5);
    let outer = r.grow(sw as i32);
    for y in outer.t..=outer.b {
        for x in outer.l..=outer.r {
            let d = ((x as f64 - cx) / rx).hypot((y as f64 - cy) / ry);
            if a.filled {
                if d <= 1. {
                    blend(img, x, y, a.color)
                }
            } else {
                let amount = sw / 2. + 0.5 - (d - 1.).abs() * rx.min(ry);
                if amount >= 0. {
                    blend(img, x, y, coverage(a.color, amount))
                }
            }
        }
    }
}
fn arrow(img: &mut RgbaImage, a: &Annotation) {
    let v = a.end - a.start;
    let d = v.len();
    if d < 2. {
        return;
    }
    let len = (d * 0.45).min((a.stroke_width * 4.5).max(14.));
    let unit = pos(v.x / d, v.y / d);
    let base = a.end - unit * len;
    let wing = pos(-unit.y, unit.x) * (len * 0.62 * 0.5);
    line(
        img,
        a.start,
        a.end - unit * len * 0.72,
        a.color,
        a.stroke_width,
    );
    let [a1, b, c] = [a.end, base + wing, base - wing];
    let r = bounds(&[a1, b, c]);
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
                blend(img, x, y, a.color)
            }
        }
    }
}

/// 96 glyphs of X11 misc-fixed (public domain), packed into six bits per
/// row. Same 7×13 metrics and U+FFFD fallback as the baseline export font.
/// Source and attribution are recorded in resources/fixed-7x13.LICENSE.
pub fn text(img: &mut RgbaImage, origin: Pt, s: &str, c: Color) {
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
            if row.as_chunks::<4>().0.iter().all(|p| p[3] == 255) {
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
    let alpha = img.as_chunks::<4>().0.iter().any(|p| p[3] != 255);
    if alpha {
        for p in img.pixels_mut() {
            for i in 0..3 {
                p[i] = ((p[i] as u32 * 257 * p[3] as u32 / 255) >> 8) as u8;
            }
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
        for y in 0..img.height() as i32 {
            for x in 0..img.width() as i32 {
                if !spots.iter().any(|s| s.contains(pt(x, y))) {
                    blend(&mut img, x, y, [15, 23, 42, 135]);
                }
            }
        }
    }
    let mut marked = false;
    for a in annotations {
        match a.kind {
            Tool::Rect => rectangle(&mut img, a),
            Tool::Ellipse => ellipse(&mut img, a),
            Tool::Arrow => arrow(&mut img, a),
            Tool::Brush | Tool::Polyline | Tool::Highlight => {
                let (mut c, mut width) = (a.color, a.stroke_width);
                if a.kind == Tool::Highlight {
                    c[3] = 96;
                    width = (width * 3.5).max(14.)
                }
                for pair in a.points.windows(2) {
                    line(&mut img, pair[0], pair[1], c, width)
                }
            }
            Tool::Step => {
                let r = (a.font_size * 0.75).max(14.);
                disc(&mut img, a.start, r + 1.5, [255, 255, 255, 245]);
                disc(&mut img, a.start, r, a.color);
                let label = a.step_number.to_string();
                text(
                    &mut img,
                    pt(
                        a.start.x as i32 - label.len() as i32 * 7 / 2,
                        a.start.y as i32 - 6,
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
