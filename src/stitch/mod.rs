//! Incremental scrolling capture. A frame may be a borrowed subimage with
//! padding between rows. The saved reference is independent of the grabber.
mod correlation;
use crate::geometry::Rect;
use image::RgbaImage;

pub const LIMIT: usize = 32000;

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Direction {
    #[default]
    Vertical,
    Horizontal,
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Change {
    pub appended: bool,
    pub auto_cropped: bool,
    pub delta_px: i32,
    pub total_w: usize,
    pub total_h: usize,
}
impl Change {
    pub fn changed(self) -> bool {
        self.appended || self.auto_cropped
    }
}

#[derive(Clone, Copy)]
pub struct View<'a> {
    width: usize,
    height: usize,
    stride: usize,
    data: &'a [u8],
}
impl<'a> From<&'a RgbaImage> for View<'a> {
    fn from(img: &'a RgbaImage) -> Self {
        Self {
            width: img.width() as usize,
            height: img.height() as usize,
            stride: img.width() as usize * 4,
            data: img,
        }
    }
}
impl<'a> View<'a> {
    pub fn crop(img: &'a RgbaImage, bounds: Rect) -> Self {
        let r = bounds.intersect(Rect::image(img));
        let stride = img.width() as usize * 4;
        if r.empty() {
            return Self {
                width: 0,
                height: 0,
                stride,
                data: &[],
            };
        }
        Self {
            width: r.w() as usize,
            height: r.h() as usize,
            stride,
            data: &img.as_raw()[r.t as usize * stride + r.l as usize * 4..],
        }
    }
    pub fn dimensions(self) -> (usize, usize) {
        (self.width, self.height)
    }
    pub fn row(self, y: usize) -> &'a [u8] {
        assert!(y < self.height);
        let start = y * self.stride;
        &self.data[start..start + self.width * 4]
    }
    fn skip_rows(self, y: usize) -> Self {
        Self {
            height: self.height - y,
            data: &self.data[y * self.stride..],
            ..self
        }
    }
    fn copy_to(self, out: &mut [u8]) {
        let n = self.width * 4;
        if out.is_empty() {
            return;
        }
        if self.stride == n {
            out.copy_from_slice(&self.data[..n * self.height]);
            return;
        }
        for (y, row) in out.chunks_exact_mut(n).enumerate() {
            row.copy_from_slice(self.row(y));
        }
    }
    pub fn to_image(self) -> RgbaImage {
        let mut out = RgbaImage::new(self.width as u32, self.height as u32);
        self.copy_to(&mut out);
        out
    }
    pub fn preview(self, max_w: u32, max_h: u32) -> RgbaImage {
        if self.width == 0 || self.height == 0 {
            return RgbaImage::new(1, 1);
        }
        if self.width <= max_w as usize && self.height <= max_h as usize {
            return self.to_image();
        }
        let scale = (max_w as f64 / self.width as f64).min(max_h as f64 / self.height as f64);
        let dim = |n: usize| ((n as f64 * scale).round() as u32).max(1);
        let (w, h) = (dim(self.width), dim(self.height));
        let cols: Vec<_> = (0..w)
            .map(|x| ((x as f64 / scale) as usize).min(self.width - 1))
            .collect();
        let mut out = RgbaImage::new(w, h);
        for (y, dst) in out
            .as_chunks_mut::<4>()
            .0
            .chunks_exact_mut(w as usize)
            .enumerate()
        {
            let y = ((y as f64 / scale) as usize).min(self.height - 1);
            let row = self.row(y).as_chunks::<4>().0;
            for (pixel, &x) in dst.iter_mut().zip(&cols) {
                *pixel = row[x];
            }
        }
        out
    }
    pub fn same(self, other: Self) -> bool {
        if self.dimensions() != other.dimensions() {
            return false;
        }
        if self.stride == self.width * 4 && self.stride == other.stride {
            let n = self.stride * self.height;
            return self.data[..n] == other.data[..n];
        }
        (0..self.height).all(|y| self.row(y) == other.row(y))
    }
}

struct Canvas {
    data: Vec<u8>,
    stride: usize,
    width: usize,
    height: usize,
}
impl Canvas {
    fn new(frame: View<'_>) -> Self {
        let (width, height) = frame.dimensions();
        Self {
            data: frame.to_image().into_raw(),
            width,
            height,
            stride: width * 4,
        }
    }
    fn view(&self, top: usize, height: usize) -> View<'_> {
        View {
            width: self.width,
            height,
            stride: self.stride,
            data: &self.data[top * self.stride..],
        }
    }
    fn resize(&mut self, dir: Direction, size: usize, previous: &mut Option<RgbaImage>) {
        // Initially the canvas also serves as the previous viewport. On
        // the first growth keep its allocation for the next accepted frame.
        let old_size = (self.width as u32, self.height as u32);
        let mut saved = None;
        match dir {
            Direction::Vertical => {
                let cap = self.data.capacity() / self.stride;
                let needed = size * self.stride;
                if size > cap {
                    let reserve = size.max(cap * 2).min(LIMIT) * self.stride;
                    if previous.is_none() {
                        let mut next = Vec::with_capacity(reserve);
                        next.extend_from_slice(&self.data);
                        saved = Some(std::mem::replace(&mut self.data, next));
                    } else {
                        self.data.reserve_exact(reserve - self.data.len());
                    }
                }
                self.data.resize(needed, 0);
                if size < cap / 3 {
                    self.data.shrink_to_fit()
                }
                self.height = size
            }
            Direction::Horizontal => {
                let cap = self.stride / 4;
                if size > cap || size < cap / 3 {
                    let new = if size > cap {
                        size.max(cap * 2).min(LIMIT)
                    } else {
                        size
                    } * 4;
                    let mut out = vec![0; new * self.height];
                    let copy = self.width.min(size) * 4;
                    for (dst, src) in out
                        .chunks_exact_mut(new)
                        .zip(self.data.chunks_exact(self.stride))
                    {
                        dst[..copy].copy_from_slice(&src[..copy]);
                    }
                    self.stride = new;
                    let old = std::mem::replace(&mut self.data, out);
                    if previous.is_none() {
                        saved = Some(old);
                    }
                }
                self.width = size;
            }
        }
        if let Some(bytes) = saved {
            *previous = RgbaImage::from_raw(old_size.0, old_size.1, bytes);
        }
    }
}
#[derive(Default)]
pub struct Stitcher {
    dir: Direction,
    auto_crop: bool,
    sticky: (usize, usize),
    crop: (usize, usize),
    canvas: Option<Canvas>,
    previous: Option<RgbaImage>,
    scratch: correlation::Rows,
}
impl Stitcher {
    pub fn new(dir: Direction, auto_crop: bool) -> Self {
        Self {
            dir,
            auto_crop,
            ..Self::default()
        }
    }
    pub fn set_auto_crop(&mut self, enabled: bool) {
        self.auto_crop = enabled
    }
    pub fn set_manual_crop(&mut self, top: i32, bottom: i32) {
        self.crop = (top.max(0) as usize, bottom.max(0) as usize)
    }
    pub fn margins(&self) -> (usize, usize) {
        self.crop
    }
    pub fn dimensions(&self) -> (usize, usize) {
        self.view().map_or((0, 0), View::dimensions)
    }
    pub fn view(&self) -> Option<View<'_>> {
        let c = self.canvas.as_ref()?;
        let (top, height) = self.visible_rows(c.height);
        Some(c.view(top, height))
    }
    fn visible_rows(&self, height: usize) -> (usize, usize) {
        let top = self.crop.0.min(height.saturating_sub(32));
        let bottom = self.crop.1.min((height - top).saturating_sub(32));
        (top, height - top - bottom)
    }
    pub fn result(&self) -> Option<RgbaImage> {
        self.view().map(View::to_image)
    }
    /// Transfer the canvas allocation. Horizontal growth leaves row padding,
    /// so pack visible rows forward in place before handing them to image.
    pub fn into_result(mut self) -> Option<RgbaImage> {
        let mut c = self.canvas.take()?;
        let (top, height) = self.visible_rows(c.height);
        let row = c.width * 4;
        if c.stride != row {
            for y in 0..height {
                let start = (top + y) * c.stride;
                c.data.copy_within(start..start + row, y * row);
            }
        } else if top != 0 {
            c.data.copy_within(top * row..(top + height) * row, 0);
        }
        c.data.truncate(height * row);
        RgbaImage::from_raw(c.width as u32, height as u32, c.data)
    }
    pub fn add(&mut self, img: &RgbaImage) -> Change {
        self.add_view(img.into())
    }
    pub fn add_view(&mut self, cur: View<'_>) -> Change {
        let (w, h) = cur.dimensions();
        if w == 0 || h == 0 {
            return Change::default();
        }
        let Some(canvas) = &mut self.canvas else {
            self.canvas = Some(Canvas::new(cur));
            return Change {
                appended: true,
                total_w: w,
                total_h: h,
                ..Default::default()
            };
        };
        let mut change = Change {
            total_w: canvas.width,
            total_h: canvas.height,
            ..Default::default()
        };
        let prev = self
            .previous
            .as_ref()
            .map_or_else(|| canvas.view(0, canvas.height), View::from);
        if prev.dimensions() != cur.dimensions() || prev.same(cur) {
            return change;
        }
        let dir = self.dir;
        let mut sticky = self.sticky;
        let (delta, score, body) = match dir {
            Direction::Vertical => self.scratch.vertical(prev, cur, &mut sticky),
            Direction::Horizontal => {
                let (dx, score) = correlation::horizontal(prev, cur);
                (dx, score, 0..0)
            }
        };
        if delta == 0 || score > 14. {
            return change;
        }
        if delta < 0 {
            let (axis, min) = if dir == Direction::Vertical {
                (canvas.height, h)
            } else {
                (canvas.width, w)
            };
            let size = axis.saturating_sub(delta.unsigned_abs() as usize).max(min);
            if self.auto_crop && size < axis {
                canvas.resize(dir, size, &mut self.previous);
                // Truncating the canvas also cuts off the fixed footer.
                if dir == Direction::Vertical && sticky.1 > 0 {
                    let start = (size - sticky.1) * canvas.stride;
                    cur.skip_rows(h - sticky.1)
                        .copy_to(&mut canvas.data[start..]);
                }
                change.auto_cropped = true;
                change.delta_px = delta;
            } else if dir == Direction::Horizontal {
                // The old horizontal path leaves the previous viewport unchanged here.
                return change;
            }
        } else {
            let shift = delta as usize;
            match dir {
                Direction::Vertical => {
                    let keep = canvas.height - sticky.1;
                    let from = body.start.max(body.end - shift);
                    let height = keep + (h - from);
                    if height > LIMIT {
                        return change;
                    }
                    canvas.resize(dir, height, &mut self.previous);
                    cur.skip_rows(from)
                        .copy_to(&mut canvas.data[keep * canvas.stride..]);
                }
                Direction::Horizontal => {
                    let x = canvas.width;
                    if x + shift > LIMIT {
                        return change;
                    }
                    canvas.resize(dir, x + shift, &mut self.previous);
                    for (y, row) in canvas.data.chunks_exact_mut(canvas.stride).enumerate() {
                        row[x * 4..(x + shift) * 4].copy_from_slice(&cur.row(y)[(w - shift) * 4..])
                    }
                }
            }
            change.appended = true;
            change.delta_px = delta;
        }
        let saved = self
            .previous
            .get_or_insert_with(|| RgbaImage::new(w as u32, h as u32));
        cur.copy_to(saved);
        if dir == Direction::Vertical {
            self.sticky = sticky;
            self.scratch.accepted();
        }
        change.total_w = canvas.width;
        change.total_h = canvas.height;
        change
    }
}
