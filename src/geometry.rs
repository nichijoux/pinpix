//! Half-open rectangles. Coordinates stay in signed physical pixels right up
//! to the GPUI event/paint boundary (including monitors left of the primary).
use serde::{Deserialize, Serialize};
use std::ops::{Add, Sub};
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug, Serialize, Deserialize)]
pub struct Pt {
    pub x: i32,
    pub y: i32,
}
pub const fn pt(x: i32, y: i32) -> Pt {
    Pt { x, y }
}
impl Add for Pt {
    type Output = Self;
    fn add(self, p: Self) -> Self {
        pt(self.x + p.x, self.y + p.y)
    }
}
impl Sub for Pt {
    type Output = Self;
    fn sub(self, p: Self) -> Self {
        pt(self.x - p.x, self.y - p.y)
    }
}
impl Pt {
    pub fn len(self) -> f64 {
        (self.x as f64).hypot(self.y as f64)
    }
    pub fn within(self, r: Rect) -> Self {
        pt(
            self.x.clamp(r.l, r.r.max(r.l)),
            self.y.clamp(r.t, r.b.max(r.t)),
        )
    }
    pub fn from_dip(x: f32, y: f32, scale: f32) -> Self {
        pt((x * scale).round() as i32, (y * scale).round() as i32)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug, Serialize, Deserialize)]
pub struct Rect {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}
pub const fn rect(l: i32, t: i32, r: i32, b: i32) -> Rect {
    Rect { l, t, r, b }
}
impl From<[i32; 4]> for Rect {
    fn from([l, t, r, b]: [i32; 4]) -> Self {
        rect(l, t, r, b)
    }
}
impl Rect {
    pub fn xywh(x: i32, y: i32, w: i32, h: i32) -> Self {
        rect(x, y, x.saturating_add(w), y.saturating_add(h))
    }
    pub fn between(a: Pt, b: Pt) -> Self {
        rect(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y))
    }
    pub fn w(self) -> i32 {
        self.r.saturating_sub(self.l).max(0)
    }
    pub fn h(self) -> i32 {
        self.b.saturating_sub(self.t).max(0)
    }
    pub fn empty(self) -> bool {
        self.l >= self.r || self.t >= self.b
    }
    pub fn start(self) -> Pt {
        pt(self.l, self.t)
    }
    pub fn end(self) -> Pt {
        pt(self.r, self.b)
    }
    pub fn center(self) -> Pt {
        pt(self.l + self.w() / 2, self.t + self.h() / 2)
    }
    pub fn area(self) -> i64 {
        self.w() as i64 * self.h() as i64
    }
    pub fn local(self) -> Self {
        rect(0, 0, self.w(), self.h())
    }
    pub fn contains(self, p: Pt) -> bool {
        p.x >= self.l && p.x < self.r && p.y >= self.t && p.y < self.b
    }
    pub fn shift(self, p: Pt) -> Self {
        rect(
            self.l.saturating_add(p.x),
            self.t.saturating_add(p.y),
            self.r.saturating_add(p.x),
            self.b.saturating_add(p.y),
        )
    }
    pub fn grow(self, n: i32) -> Self {
        rect(
            self.l.saturating_sub(n),
            self.t.saturating_sub(n),
            self.r.saturating_add(n),
            self.b.saturating_add(n),
        )
    }
    pub fn intersect(self, other: Self) -> Self {
        rect(
            self.l.max(other.l),
            self.t.max(other.t),
            self.r.min(other.r),
            self.b.min(other.b),
        )
    }
    pub fn union(self, other: Self) -> Self {
        if self.empty() {
            other
        } else if other.empty() {
            self
        } else {
            rect(
                self.l.min(other.l),
                self.t.min(other.t),
                self.r.max(other.r),
                self.b.max(other.b),
            )
        }
    }
    pub fn fit(self, bounds: Self) -> Self {
        let w = self.w().min(bounds.w());
        let h = self.h().min(bounds.h());
        let x = self.l.clamp(bounds.l, (bounds.r - w).max(bounds.l));
        let y = self.t.clamp(bounds.t, (bounds.b - h).max(bounds.t));
        Self::xywh(x, y, w, h)
    }
    pub fn image(image: &image::RgbaImage) -> Self {
        rect(0, 0, image.width() as i32, image.height() as i32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_physical_boundary() {
        let display = rect(-2560, -168, -480, 1392);
        let hit = rect(-2000, 20, -1816, 986);
        for scale in [1.25, 1.5, 2.0] {
            for dx in [-1, 0, 183, 184] {
                let p =
                    display.start() + Pt::from_dip((560 + dx) as f32 / scale, 188. / scale, scale);
                assert_eq!(hit.contains(p), matches!(dx, 0 | 183));
            }
        }
        let q = Rect::between(pt(-1200, -100), pt(-2345, -220));
        assert_eq!(q.intersect(display), rect(-2345, -168, -1200, -100));
        assert_eq!(q.fit(display), rect(-2345, -168, -1200, -48));
    }
}
