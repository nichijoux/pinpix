//! A pin owns the untransformed image. Its display, copied pixels and restore
//! snapshot intentionally have different lifetimes and different contents.
use crate::{
    canvas::{self, Annotation, Pos, pos},
    geometry::{Pt, Rect, pt, rect},
    history::{self, Png},
    native::clipboard::Content,
};
use anyhow::Result;
use image::RgbaImage;
mod pixels;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashSet, VecDeque},
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone)]
pub enum Payload {
    Image {
        base: Arc<RgbaImage>,
        original: Option<Png>,
    },
    Text(String),
    Color([u8; 3]),
    File(PathBuf),
}
impl From<Content> for Payload {
    fn from(value: Content) -> Self {
        match value {
            Content::Image(img) => Self::Image {
                base: Arc::new(img),
                original: None,
            },
            Content::Text(s) => Self::Text(s),
            Content::Color(c) => Self::Color(c),
            Content::File(p) => Self::File(p),
        }
    }
}
impl Payload {
    pub fn image(&self) -> Option<&Arc<RgbaImage>> {
        if let Self::Image { base, .. } = self {
            Some(base)
        } else {
            None
        }
    }
    pub fn initial(&self) -> Transform {
        let (position, opacity) = match self {
            Self::Image { .. } => (pt(160, 120), 1.),
            Self::Text(_) => (pt(160, 140), 0.98),
            Self::Color(_) => (pt(180, 160), 1.),
            Self::File(_) => (pt(180, 180), 1.),
        };
        Transform {
            position,
            opacity,
            ..Default::default()
        }
    }
    pub fn bounds(&self, state: Transform, small: bool, dpi: f32) -> Rect {
        let dip = |w, h| Pt::from_dip(w, h, dpi);
        let size = match self {
            Self::Image { base, .. } => state.size(base.dimensions(), small),
            _ if small => dip(76., 76.),
            Self::Text(text) => {
                // Eighteen lines already fill the maximum card height.
                let lines = 1 + text.matches('\n').take(17).count();
                dip(320., (lines * 22 + 64).max(110) as f32)
            }
            Self::Color(_) => dip(248., 196.),
            Self::File(_) => dip(264., 84.),
        };
        Rect::xywh(state.position.x, state.position.y, size.x, size.y)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub position: Pt,
    pub scale: f64,
    pub opacity: f64,
    pub rotation: u16,
    pub flipped: bool,
    pub gray: bool,
}
impl Default for Transform {
    fn default() -> Self {
        Self {
            position: pt(160, 120),
            scale: 1.,
            opacity: 1.,
            rotation: 0,
            flipped: false,
            gray: false,
        }
    }
}
impl Transform {
    pub fn size(self, base: (u32, u32), thumbnail: bool) -> Pt {
        if thumbnail {
            return pt(76, 76);
        }
        let round = |v: u32| ((v as f64 * self.scale).round() as i32).max(1);
        let (w, h) = (round(base.0), round(base.1));
        if self.rotation.is_multiple_of(180) {
            pt(w, h)
        } else {
            pt(h, w)
        }
    }
    pub fn wheel(&mut self, up: bool, ctrl: bool) -> String {
        let v = if ctrl {
            self.opacity = (self.opacity + if up { 0.08 } else { -0.08 }).clamp(0.2, 1.);
            self.opacity
        } else {
            self.scale = (self.scale * if up { 1.08 } else { 1. / 1.08 }).clamp(0.25, 4.);
            self.scale
        };
        format!("{}%", (v * 100.).round() as u32)
    }
    pub fn to_view(self, p: Pos, base: (u32, u32), display: Pos) -> Pos {
        let (w, h) = (base.0 as f64, base.1 as f64);
        let (x, y) = (if self.flipped { w - p.x } else { p.x }, p.y);
        let (x, y, dw, dh) = match self.rotation % 360 {
            90 => (h - y, x, h, w),
            180 => (w - x, h - y, w, h),
            270 => (y, w - x, h, w),
            _ => (x, y, w, h),
        };
        pos(x * display.x / dw.max(1.), y * display.y / dh.max(1.))
    }
    pub fn from_view(self, p: Pos, base: (u32, u32), display: Pos) -> Pos {
        let (w, h) = (base.0 as f64, base.1 as f64);
        let (dw, dh) = if self.rotation.is_multiple_of(180) {
            (w, h)
        } else {
            (h, w)
        };
        let x = p.x * dw / display.x.max(1.);
        let y = p.y * dh / display.y.max(1.);
        let (x, y) = match self.rotation % 360 {
            90 => (y, h - x),
            180 => (w - x, h - y),
            270 => (w - y, x),
            _ => (x, y),
        };
        pos(if self.flipped { w - x } else { x }, y)
    }
    pub fn view_rect(self, r: Rect, base: (u32, u32), display: Pos) -> Rect {
        let map = |p: Pt| self.to_view(p.into(), base, display).pixel();
        Rect::between(map(r.start()), map(r.end()))
    }
}

enum Snapshot {
    Ram(Png),
    Spilled(Arc<File>, usize),
    Card(Payload),
}
impl Snapshot {
    fn restore(self) -> Result<Payload> {
        let data = match self {
            Self::Ram(bytes) => bytes,
            Self::Spilled(file, len) => {
                let mut bytes = vec![0; len];
                crate::storage::read_at(&file, 0, &mut bytes)?;
                bytes.into()
            }
            Self::Card(card) => return Ok(card),
        };
        let base = Arc::new(
            image::load_from_memory_with_format(&data, image::ImageFormat::Png)?.into_rgba8(),
        );
        Ok(Payload::Image {
            base,
            original: Some(data),
        })
    }
}

/// Removal is synchronous so repeated restore commands preserve close order.
/// The file and the PNG decoder belong to the worker that calls load.
pub struct ClosedPin(Snapshot, Transform);
impl ClosedPin {
    pub fn pending(&self) -> Option<&Arc<RgbaImage>> {
        match &self.0 {
            Snapshot::Card(card) => card.image(),
            _ => None,
        }
    }
    pub fn load(self) -> Result<(Payload, Transform)> {
        Ok((self.0.restore()?, self.1))
    }
}

pub struct Spill {
    source: Png,
    file: File,
}
impl Spill {
    fn write(source: Png, dir: &Path) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let mut file = tempfile::tempfile_in(dir)?;
        file.write_all(&source)?;
        Ok(Self { source, file })
    }
}
#[derive(Default)]
pub struct Restore {
    stack: VecDeque<(Snapshot, Transform)>,
}
impl Restore {
    pub fn len(&self) -> usize {
        self.stack.len()
    }
    pub fn is_empty(&self) -> bool {
        self.stack.is_empty()
    }
    pub fn push(&mut self, mut card: Payload, transform: Transform, dir: &Path) -> Result<()> {
        if let Payload::Image { base, original } = &mut card
            && original.is_none()
        {
            *original = Some(history::encode(base)?);
        }
        self.stage(card, transform);
        self.enforce(dir, history::BUDGET);
        Ok(())
    }
    /// No encoding or file I/O here. An unencoded image can be reopened
    /// immediately while the background encoder still owns its source.
    pub fn stage(&mut self, card: Payload, transform: Transform) {
        let (data, transform) = match card {
            Payload::Image {
                original: Some(png),
                ..
            } => (Snapshot::Ram(png), transform),
            image @ Payload::Image { .. } => (Snapshot::Card(image), transform),
            card => {
                let init = card.initial();
                (Snapshot::Card(card), init)
            }
        };
        self.push_snapshot(data, transform);
    }
    /// A close may outrun the background encoder. Keep the original restorable
    /// immediately, in close order, without encoding it a second time.
    pub fn push_pending(&mut self, base: Arc<RgbaImage>, transform: Transform) {
        self.stage(
            Payload::Image {
                base,
                original: None,
            },
            transform,
        );
    }
    pub fn finish_pending(&mut self, base: &Arc<RgbaImage>, png: &Png, dir: &Path) {
        if self.resolve(base, png) {
            self.enforce(dir, history::BUDGET);
        }
    }
    pub fn resolve(&mut self, base: &Arc<RgbaImage>, png: &Png) -> bool {
        let mut changed = false;
        for (snapshot, _) in &mut self.stack {
            if let Snapshot::Card(Payload::Image { base: pending, .. }) = snapshot
                && Arc::ptr_eq(pending, base)
            {
                *snapshot = Snapshot::Ram(png.clone());
                changed = true;
            }
        }
        changed
    }
    fn push_snapshot(&mut self, data: Snapshot, transform: Transform) {
        self.stack.push_back((data, transform));
        if self.len() > 12 {
            self.stack.pop_front();
        }
    }
    fn overflow(&self, mut bytes: usize) -> Option<&Png> {
        let mut shared = HashSet::new();
        for (snapshot, _) in self.stack.iter().rev() {
            if let Snapshot::Ram(png) = snapshot
                && shared.insert(png.as_ptr())
            {
                if png.len() > bytes {
                    return Some(png);
                }
                bytes -= png.len();
            }
        }
        None
    }
    // Multiple closed pins may share the same encoded snapshot. Read with
    // explicit offsets so concurrent restores can also share one temporary file.
    fn replace_shared(&mut self, spill: Spill) {
        let file = Arc::new(spill.file);
        for (snapshot, _) in &mut self.stack {
            if let Snapshot::Ram(png) = snapshot
                && Arc::ptr_eq(png, &spill.source)
            {
                *snapshot = Snapshot::Spilled(file.clone(), png.len());
            }
        }
    }
    fn enforce(&mut self, dir: &Path, bytes: usize) {
        while let Some(png) = self.overflow(bytes) {
            match Spill::write(png.clone(), dir) {
                Ok(spill) => self.replace_shared(spill),
                Err(e) => {
                    log::warn!("pin snapshot retained in RAM: {:?}", e.kind());
                    break;
                }
            }
        }
    }
    pub fn spill_job(&self, dir: PathBuf) -> Option<impl FnOnce() -> io::Result<Spill> + use<>> {
        let source = self.overflow(history::BUDGET)?.clone();
        Some(move || Spill::write(source, &dir))
    }
    pub fn finish_spill(&mut self, spill: Spill) {
        // A restore or eviction may have changed the stack while writing.
        if let Some(png) = self.overflow(history::BUDGET)
            && Arc::ptr_eq(png, &spill.source)
        {
            self.replace_shared(spill);
        }
    }
    pub fn take(&mut self) -> Option<ClosedPin> {
        self.stack
            .pop_back()
            .map(|(data, state)| ClosedPin(data, state))
    }
    pub fn pop(&mut self) -> Result<Option<(Payload, Transform)>> {
        self.take().map(ClosedPin::load).transpose()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Word {
    pub text: String,
    pub rect: Rect,
    pub line: i32,
}
pub fn characters(words: &[Word]) -> Vec<Word> {
    let mut result = vec![];
    for word in words {
        let b = word.rect;
        if b.empty() {
            continue;
        }
        let text = word.text.trim();
        let n = text.chars().count() as i64;
        let x = |i: i64| b.l + (b.w() as i64 * i / n) as i32;
        for (i, c) in text.chars().enumerate() {
            if c.is_whitespace() {
                continue;
            }
            let l = x(i as i64);
            let r = x(i as i64 + 1).max(l + 1);
            result.push(Word {
                text: c.to_string(),
                rect: rect(l, b.t, r, b.b),
                line: word.line,
            });
        }
    }
    result
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mark {
    Highlight,
    Wavy,
    Underline,
    Strike,
}
#[derive(Default)]
pub struct Words {
    pub chars: Vec<Word>,
    pub selected: Vec<usize>,
    pub marks: Vec<(Mark, Rect)>,
}
impl Words {
    pub fn at(&self, p: Pos) -> Option<usize> {
        self.chars.iter().position(|word| {
            word.rect
                .contains(pt(p.x.floor() as i32, p.y.floor() as i32))
        })
    }
    pub fn select_line(&mut self, idx: usize) {
        if let Some(w) = self.chars.get(idx) {
            self.selected = self
                .chars
                .iter()
                .enumerate()
                .filter(|(_, c)| c.line == w.line)
                .map(|(i, _)| i)
                .collect();
        }
    }
    pub fn select(&mut self, a: Pos, b: Pos) {
        let floor = |p: Pos| pt(p.x.floor() as i32, p.y.floor() as i32);
        let mut area = Rect::between(floor(a), floor(b));
        area.r += 1;
        area.b += 1;
        self.selected = self
            .chars
            .iter()
            .enumerate()
            .filter(|(_, c)| !c.rect.intersect(area).empty())
            .map(|(i, _)| i)
            .collect();
    }
    pub fn text(&self) -> String {
        let mut s = String::new();
        let mut last: Option<&Word> = None;
        for w in self.selected.iter().filter_map(|i| self.chars.get(*i)) {
            if let Some(prev) = last {
                if prev.line != w.line {
                    s.push('\n')
                } else if w.rect.l - prev.rect.r > 2.max(prev.rect.h().min(w.rect.h()) / 3) {
                    s.push(' ')
                }
            }
            s.push_str(&w.text);
            last = Some(w);
        }
        s
    }
    pub fn mark(&mut self, style: Mark) {
        for i in self.selected.drain(..) {
            if let Some(w) = self.chars.get(i) {
                self.marks.push((style, w.rect))
            }
        }
    }
    pub fn inline(&self, transform: Transform, base: (u32, u32), view: Pos) -> Option<bool> {
        if view.x < 260. || view.y < 120. {
            return None;
        }
        let overlaps = |y0: i32, y1: i32| {
            self.chars.iter().any(|c| {
                let r = transform.view_rect(c.rect, base, view);
                r.b > y0 && r.t < y1
            })
        };
        if !overlaps(view.y as i32 - 42, view.y as i32 - 4) {
            Some(false)
        } else if !overlaps(4, 42) {
            Some(true)
        } else {
            None
        }
    }
}
pub fn external_toolbar(pin: Rect, work: Rect, scale: f32, english: bool) -> Rect {
    let size = Pt::from_dip(if english { 372. } else { 316. }, 30., scale);
    let gap = ((8. * scale).round() as i32).max(2);
    let pad = (12. * scale).round() as i32;
    let mut r = Rect::xywh(pin.l, pin.b + gap, size.x, size.y);
    if !work.empty() {
        if r.b > work.b && pin.t - gap - size.y >= work.t {
            r = Rect::xywh(pin.l, pin.t - gap - size.y, size.x, size.y)
        }
        r = r.fit(work);
    }
    r.grow(pad)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sharing_spill_failure_and_restore_order() {
        let d = tempfile::tempdir().unwrap();
        let base = Arc::new(RgbaImage::from_pixel(
            48,
            29,
            image::Rgba([27, 41, 21, 255]),
        ));
        let mut r = Restore::default();
        let png = history::encode(&base).unwrap();
        let weak = Arc::downgrade(&png);
        let state = Transform {
            position: pt(-130, 20),
            scale: 1.2,
            rotation: 90,
            flipped: true,
            gray: true,
            opacity: 0.52,
        };
        let card = || Payload::Image {
            base: base.clone(),
            original: Some(png.clone()),
        };
        for _ in 0..3 {
            r.push(card(), state, d.path()).unwrap();
        }
        r.enforce(d.path(), png.len());
        assert_eq!(Arc::strong_count(&png), 4);
        let blocked = d.path().join("blocked");
        fs::write(&blocked, b"no").unwrap();
        r.enforce(&blocked, 1);
        assert_eq!(Arc::strong_count(&png), 4);
        r.enforce(d.path(), 0);
        assert_eq!(Arc::strong_count(&png), 1);
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 2); // blocked + one shared file
        drop(png);
        assert!(weak.upgrade().is_none());
        let (image, restored) = r.pop().unwrap().unwrap();
        assert_eq!(image.image().unwrap(), &base);
        assert_eq!(state, restored);
        let a = r.take().unwrap();
        let b = r.take().unwrap();
        std::thread::scope(|scope| {
            let task = scope.spawn(|| a.load().unwrap());
            for (restored, transform) in [b.load().unwrap(), task.join().unwrap()] {
                assert_eq!(restored.image().unwrap(), &base);
                assert_eq!(transform, state);
            }
        });
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
        for n in 1..=13 {
            r.push(Payload::Text(n.to_string()), state, d.path())
                .unwrap();
        }
        assert_eq!(r.len(), 12);
        for n in (2..=13).rev() {
            let (payload, transform) = r.pop().unwrap().unwrap();
            assert!(matches!(payload,Payload::Text(ref t) if *t==n.to_string()));
            assert_eq!(transform, payload.initial());
        }
        assert!(r.pop().unwrap().is_none());
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
    }
    #[test]
    fn selection_gaps_transforms_and_bar() {
        let mut words = Words {
            chars: characters(&[
                Word {
                    text: "abc def".into(),
                    rect: rect(10, 8, 80, 24),
                    line: 0,
                },
                Word {
                    text: "中日".into(),
                    rect: rect(20, 35, 50, 56),
                    line: 1,
                },
            ]),
            ..Default::default()
        };
        words.select(pos(24., 14.), pos(55., 14.));
        assert_eq!(words.text(), "bc d");
        words.select_line(0);
        assert_eq!(words.text(), "abc def");
        words.select(pos(10., 9.), pos(90., 54.));
        assert_eq!(words.text(), "abc def\n中日");
        assert_eq!(words.at(pos(40., 10.)), None);
        assert_eq!(words.at(pos(49., 35.)), Some(7));
        let view = pos(325., 170.);
        for flipped in [true, false] {
            for rotation in [0, 90, 180, 270] {
                let state = Transform {
                    rotation,
                    flipped,
                    ..Default::default()
                };
                for p in [pos(20., 10.), pos(39.5, 48.3), pos(199., 95.)] {
                    let v = state.to_view(p, (200, 100), view);
                    assert!((state.from_view(v, (200, 100), view) - p).len() < 1e-9);
                }
            }
        }
        assert!(
            words
                .inline(Default::default(), (200, 100), pos(255., 118.))
                .is_none()
        );
        let work = rect(-1920, 0, 0, 1080);
        for pin in [rect(-120, 110, -8, 200), rect(-700, 900, -400, 1070)] {
            let toolbar = external_toolbar(pin, work, 1.5, true).grow(-18);
            assert!(toolbar.intersect(pin).empty());
            assert_eq!(toolbar, toolbar.intersect(work));
        }
        words.mark(Mark::Wavy);
        assert_eq!(words.marks.len(), 8);
        assert!(words.selected.is_empty());
    }
    #[test]
    fn display_only_and_wheel_limits() {
        let mut tr = Transform::default();
        for _ in 0..80 {
            tr.wheel(true, false);
            tr.wheel(false, true);
        }
        assert_eq!((tr.scale, tr.opacity), (4., 0.2));
        for _ in 0..80 {
            tr.wheel(false, false);
            tr.wheel(true, true);
        }
        assert_eq!((tr.scale, tr.opacity), (0.25, 1.));
        tr.rotation = 90;
        tr.flipped = true;
        tr.gray = true;
        assert_eq!(tr.size((6, 7), true), pt(76, 76));
        assert_eq!(tr.size((11, 42), false), pt(11, 3));
        let mut img = RgbaImage::new(6, 7);
        img.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
        let view = tr.display(&img, &[]);
        assert_eq!(view.get_pixel(6, 5).0, [76, 76, 76, 255]);
        assert_eq!(img.get_pixel(0, 0).0, [255, 0, 0, 255]);
    }
}

#[cfg(test)]
mod lifetime;
