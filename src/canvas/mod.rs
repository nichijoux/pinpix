//! Image-space primitives. Public images use straight RGBA. The 1.1.1
//! compositor uses premultiplied channels internally for the final blend.
mod effects;
mod paint;
use crate::geometry::{Pt, Rect, pt, rect};
pub use effects::{blur, erase};
use image::RgbaImage;
pub use paint::{disc, line, render, render_owned, stroke, text};
use serde::{Deserialize, Serialize};
use std::ops::{Add, Mul, Sub};

pub type Color = [u8; 4];
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Pos {
    pub x: f64,
    pub y: f64,
}
pub const fn pos(x: f64, y: f64) -> Pos {
    Pos { x, y }
}
impl Pos {
    pub fn pixel(self) -> Pt {
        pt(self.x.round() as i32, self.y.round() as i32)
    }
    pub fn len(self) -> f64 {
        self.x.hypot(self.y)
    }
}
impl From<Pt> for Pos {
    fn from(p: Pt) -> Self {
        pos(p.x as f64, p.y as f64)
    }
}
impl Add for Pos {
    type Output = Self;
    fn add(self, p: Self) -> Self {
        pos(self.x + p.x, self.y + p.y)
    }
}
impl Sub for Pos {
    type Output = Self;
    fn sub(self, p: Self) -> Self {
        pos(self.x - p.x, self.y - p.y)
    }
}
impl Mul<f64> for Pos {
    type Output = Self;
    fn mul(self, t: f64) -> Self {
        pos(self.x * t, self.y * t)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tool {
    #[default]
    None,
    Select,
    Rect,
    Ellipse,
    Spotlight,
    Arrow,
    Polyline,
    Brush,
    Highlight,
    Magnifier,
    Text,
    Watermark,
    Step,
    Mosaic,
    Blur,
    Erase,
    Ruler,
}
impl Tool {
    pub fn path(self) -> bool {
        matches!(
            self,
            Self::Brush | Self::Highlight | Self::Polyline | Self::Erase
        )
    }
    pub fn key(key: &str) -> Option<Self> {
        Some(match key {
            "r" => Self::Rect,
            "o" => Self::Ellipse,
            "a" => Self::Arrow,
            "p" => Self::Brush,
            "h" => Self::Highlight,
            "t" => Self::Text,
            "n" => Self::Step,
            "x" => Self::Mosaic,
            "m" => Self::Ruler,
            _ => return None,
        })
    }
}
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Annotation {
    pub kind: Tool,
    pub color: Color,
    pub stroke_width: f64,
    pub filled: bool,
    pub font_size: f64,
    pub block_size: i32,
    pub zoom_factor: f64,
    pub opacity: f64,
    pub step_number: i32,
    pub text: String,
    pub start: Pos,
    pub end: Pos,
    pub points: Vec<Pos>,
}
impl Annotation {
    pub fn extend_to(&mut self, point: Pos) {
        self.end = point;
        if self.kind.path() {
            self.points.push(point);
        }
    }
    pub fn area(&self) -> Rect {
        Rect::between(self.start.pixel(), self.end.pixel())
    }
    pub fn bounds(&self) -> Rect {
        let (x, y) = (self.start.x as i32, self.start.y as i32);
        let pad = (self.stroke_width.ceil() as i32).saturating_add(6);
        let area = Rect::between(pt(x, y), pt(self.end.x as i32, self.end.y as i32));
        match self.kind {
            k if k.path() => {
                if self.points.is_empty() {
                    return area;
                }
                let (min, max) = extrema(&self.points);
                rect(min.x as i32, min.y as i32, max.x as i32, max.y as i32).grow(pad)
            }
            Tool::Step => rect(x, y, x, y).grow((self.font_size * 0.85).max(14.) as i32),
            Tool::Text => Rect::xywh(
                x.saturating_sub(4),
                y.saturating_sub(4),
                4 + (self.text.chars().count() as i32 * (self.font_size * 0.75) as i32 + 16)
                    .max(48),
                4 + ((self.font_size * 1.5) as i32 + 8).max(24),
            ),
            Tool::Magnifier => {
                let r = (self.end - self.start).len();
                let r = if r < 24. { 48. } else { r };
                rect(
                    (self.start.x - r) as i32,
                    (self.start.y - r) as i32,
                    (self.start.x + r) as i32,
                    (self.start.y + r) as i32,
                )
            }
            _ => area.grow(pad),
        }
    }
    pub fn translate(&mut self, delta: Pos) {
        self.start = self.start + delta;
        self.end = self.end + delta;
        for p in &mut self.points {
            *p = *p + delta
        }
    }
}
pub fn hit(list: &[Annotation], p: Pt) -> Option<usize> {
    list.iter()
        .rposition(|a| a.kind != Tool::Watermark && a.bounds().contains(p))
}

#[derive(Clone, Default, Debug, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct Style {
    pub corner_radius: i32,
    pub shadow_size: i32,
    pub shadow_alpha: u8,
    pub watermark: String,
}
impl Style {
    pub fn plain(&self) -> bool {
        self.corner_radius <= 0 && self.shadow_size <= 0 && self.watermark.is_empty()
    }
}
fn extrema(poly: &[Pos]) -> (Pos, Pos) {
    let (mut lo, mut hi) = (poly[0], poly[0]);
    for p in &poly[1..] {
        lo = pos(lo.x.min(p.x), lo.y.min(p.y));
        hi = pos(hi.x.max(p.x), hi.y.max(p.y));
    }
    (lo, hi)
}
pub fn bounds(poly: &[Pos]) -> Rect {
    if poly.is_empty() {
        return Rect::default();
    }
    let (lo, hi) = extrema(poly);
    rect(
        lo.x.floor() as i32,
        lo.y.floor() as i32,
        hi.x.ceil() as i32,
        hi.y.ceil() as i32,
    )
}
/// ImageBuffer allows trailing storage. Encoders and native transfers must
/// see exactly the visible image, even when the caller reused a larger Vec.
pub(crate) fn rgba(img: &RgbaImage) -> &[u8] {
    &img.as_raw()[..img.width() as usize * img.height() as usize * 4]
}

pub fn is_opaque(img: &RgbaImage) -> bool {
    opaque(rgba(img))
}

/// AND the alpha bytes in batches, so opaque images can be checked in
/// parallel and transparent ones still exit early.
pub(crate) fn opaque(rgba: &[u8]) -> bool {
    rgba.as_chunks::<4>().0.chunks(256).all(|pixels| {
        pixels
            .iter()
            .fold(u32::MAX, |v, p| v & u32::from_le_bytes(*p))
            >= 0xff00_0000
    })
}

#[inline]
pub(crate) fn premul(&[r, g, b, a]: &Color) -> [u8; 3] {
    if a == 255 {
        [r, g, b]
    } else {
        [r, g, b].map(|v| ((v as u32 * 257 * a as u32 / 255) >> 8) as u8)
    }
}

/// Split a destination into disjoint full rows. The caller paints one
/// strip. If a worker cannot start, finish synchronously after joining.
pub(crate) fn draw_rows(
    img: &mut RgbaImage,
    budget: usize,
    paint: impl Fn(usize, &mut [Color]) + Sync,
) {
    use std::thread;
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w == 0 || h == 0 {
        return;
    }
    let out = &mut img.as_chunks_mut::<4>().0[..w * h];
    let workers = if budget < 2 {
        1
    } else {
        budget
            .min(thread::available_parallelism().map_or(1, usize::from))
            .min(h)
    };
    if workers > 1 {
        let lines = h.div_ceil(workers);
        let done = thread::scope(|scope| {
            let (first, rest) = out.split_at_mut(lines * w);
            let paint = &paint;
            for (i, rows) in rest.chunks_mut(lines * w).enumerate() {
                if thread::Builder::new()
                    .spawn_scoped(scope, move || paint((i + 1) * lines, rows))
                    .is_err()
                {
                    return false;
                }
            }
            paint(0, first);
            true
        });
        if done {
            return;
        }
    }
    paint(0, out)
}

/// RGBA and BGRA differ only in red and blue order. GDI and RGB32
/// reserve the fourth byte, while clipboard and GPUI images may use it.
#[inline]
pub(crate) fn swap_red_blue(src: &[u8], dst: &mut [u8], force_opaque: bool) {
    debug_assert_eq!(src.len(), dst.len());
    for (&[r, g, b, a], out) in src
        .as_chunks::<4>()
        .0
        .iter()
        .zip(dst.as_chunks_mut::<4>().0)
    {
        *out = [b, g, r, if force_opaque { 255 } else { a }];
    }
}

/// Copy straight RGBA to the GPUI frame format in one pass, leaving the
/// capture available to the pixel picker, original-image export and OCR.
pub fn bgra_copy(src: &RgbaImage) -> RgbaImage {
    let data: Vec<[u8; 4]> = rgba(src)
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&[r, g, b, a]| [b, g, r, a])
        .collect();
    RgbaImage::from_raw(src.width(), src.height(), data.into_flattened()).expect("same pixel count")
}
pub fn crop(src: &RgbaImage, r: Rect) -> RgbaImage {
    let r = Rect::between(r.start(), r.end()).intersect(Rect::image(src));
    if r.empty() {
        return RgbaImage::new(1, 1);
    }
    crate::stitch::View::crop(src, r).to_image()
}
/// Fill paired scanline crossings at pixel centers, using the legacy edge
/// convention. Avoid a per-pixel walk of every sampled freehand segment.
pub fn polygon(src: &RgbaImage, points: &[Pos]) -> RgbaImage {
    if points.len() < 3 {
        return src.clone();
    }
    polygon_in(src, points, bounds(points))
}
pub(crate) fn polygon_in(src: &RgbaImage, points: &[Pos], region: Rect) -> RgbaImage {
    let r = region.intersect(Rect::image(src));
    if r.empty() {
        return RgbaImage::new(1, 1);
    }
    let mut out = RgbaImage::new(r.w() as _, r.h() as _);
    // Walk only edges crossing this row. Preserve their direction for the
    // original fractional-pixel rule, including at shared vertices.
    let mut prev = *points.last().unwrap();
    let mut edges = Vec::with_capacity(points.len());
    for &cur in points {
        let row = |y: f64| ((y - 0.5).ceil() as i32).clamp(r.t, r.b);
        let start = row(cur.y.min(prev.y));
        let end = row(cur.y.max(prev.y));
        if start < end {
            edges.push((start, end, prev, cur));
        }
        prev = cur;
    }
    edges.sort_unstable_by_key(|e| std::cmp::Reverse(e.0));
    let mut active = Vec::new();
    let mut intersections = Vec::new();
    for y in r.t..r.b {
        let scan = y as f64 + 0.5;
        while edges.last().is_some_and(|e| e.0 == y) {
            active.push(edges.pop().unwrap());
        }
        intersections.clear();
        active.retain(|&(_, end, prev, cur)| {
            let x = (prev.x - cur.x) * (scan - cur.y) / (prev.y - cur.y + 1e-9) + cur.x;
            intersections.push(((x - 0.5).ceil() as i32).clamp(r.l, r.r));
            end > y + 1
        });
        intersections.sort_unstable();
        for span in intersections.as_chunks::<2>().0 {
            let from = 4 * (y as usize * src.width() as usize + span[0] as usize);
            let to = 4 * ((y - r.t) as usize * r.w() as usize + (span[0] - r.l) as usize);
            let n = 4 * (span[1] - span[0]) as usize;
            out.as_mut()[to..to + n].copy_from_slice(&src.as_raw()[from..from + n]);
        }
    }
    out
}
pub fn color_forms([r, g, b]: [u8; 3]) -> [String; 4] {
    let [x, y, z] = [r, g, b].map(|v| v as f64 / 255.);
    let (hi, lo) = (x.max(y).max(z), x.min(y).min(z));
    let d = hi - lo;
    let mut hue = if d == 0. {
        0.
    } else if x == hi {
        (y - z) / d % 6.
    } else if y == hi {
        (z - x) / d + 2.
    } else {
        (x - y) / d + 4.
    } * 60.;
    if hue < 0. {
        hue += 360.;
    }
    let h = hue.round() as i32;
    let l = (hi + lo) / 2.;
    let sat = if d == 0. {
        0.
    } else {
        d / (1. - (2. * l - 1.).abs())
    };
    let percent = |v: f64| (100. * v).round() as i32;
    [
        format!("#{r:02X}{g:02X}{b:02X}"),
        format!("rgb({r}, {g}, {b})"),
        format!(
            "hsv({h}, {}%, {}%)",
            percent(if hi == 0. { 0. } else { d / hi }),
            percent(hi)
        ),
        format!("hsl({h}, {}%, {}%)", percent(sat), percent(l)),
    ]
}
