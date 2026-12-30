//! Region capture and markup transitions in physical screen-local pixels.
//! Window management, pasteboard and disk effects belong to the caller.
use crate::{
    canvas::{self, Annotation, Color, Pos, Tool, pos},
    geometry::{Pt, Rect, pt},
    snap::{self, Node},
};
use image::RgbaImage;
use std::collections::VecDeque;

pub const SWATCHES: [Color; 8] = [
    [239, 68, 68, 255],
    [0, 113, 227, 255],
    [16, 185, 129, 255],
    [245, 158, 11, 255],
    [99, 102, 241, 255],
    [168, 85, 247, 255],
    [29, 29, 31, 255],
    [255, 255, 255, 255],
];
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Shape {
    #[default]
    Rectangle,
    Freehand,
    Polygon,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Reply {
    #[default]
    Stay,
    Selected,
    Copy,
    Text,
    Cancel,
    Color,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionHandle {
    Move,
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Gesture {
    Select(Pt),
    Resize {
        handle: SelectionHandle,
        anchor: Pt,
        original: Rect,
    },
    Move {
        index: usize,
        last: Pt,
    },
    Paint,
}

pub struct Editor {
    pub screen: Rect,
    pub cursor: Pt,
    pub snap_enabled: bool,
    pub snap: Rect,
    pub title: String,
    pub shape: Shape,
    pub contour: Vec<Pos>,
    pub region: Rect,
    pub selected: bool,
    pub tool: Tool,
    pub ink: Color,
    pub width: f64,
    pub filled: bool,
    pub block: i32,
    pub color_mode: usize,
    pub annotations: Vec<Annotation>,
    pub current: Option<Annotation>,
    pub target: Option<usize>,
    pub text_at: Option<Pos>,
    pub revision: u64,
    gesture: Option<Gesture>,
    step: i32,
    undo: VecDeque<Vec<Annotation>>,
    redo: Vec<Vec<Annotation>>,
}
impl Editor {
    pub fn new(screen: Rect) -> Self {
        Self {
            screen,
            cursor: Pt::default(),
            snap_enabled: true,
            snap: screen.local(),
            title: String::new(),
            shape: Shape::Rectangle,
            contour: vec![],
            region: Rect::default(),
            selected: false,
            tool: Tool::None,
            ink: SWATCHES[0],
            width: 3.,
            filled: false,
            block: 10,
            color_mode: 0,
            annotations: vec![],
            current: None,
            target: None,
            text_at: None,
            revision: 0,
            gesture: None,
            step: 1,
            undo: VecDeque::new(),
            redo: Vec::new(),
        }
    }
    pub fn locked(&self) -> bool {
        self.selected
            || self.gesture.is_some()
            || self.shape == Shape::Polygon && !self.contour.is_empty()
    }
    pub fn dragging(&self) -> bool {
        self.gesture.is_some()
    }
    pub fn selection_handle(&self, scale: f32) -> Option<SelectionHandle> {
        match self.gesture {
            Some(Gesture::Resize { handle, .. }) => return Some(handle),
            Some(Gesture::Move { .. }) => return Some(SelectionHandle::Move),
            Some(_) => return None,
            None => {}
        }
        if !self.selected || !matches!(self.tool, Tool::None | Tool::Select | Tool::Watermark) {
            return None;
        }
        let handle = handle_at(self.region, self.cursor, scale)?;
        // A selectable annotation takes priority over a resize at the same point.
        if self.tool == Tool::Select
            && handle != SelectionHandle::Move
            && canvas::hit(&self.annotations, self.cursor - self.region.start()).is_some()
        {
            return Some(SelectionHandle::Move);
        }
        Some(handle)
    }
    pub fn visible_bounds(&self) -> Rect {
        if self.selected || self.dragging() {
            self.region
        } else if self.snap_enabled {
            self.snap
        } else {
            Rect::default()
        }
    }
    pub fn absolute(&self) -> Rect {
        self.region.shift(self.screen.start())
    }
    pub fn snap_at(&mut self, nodes: &[Node], p: Pt) {
        self.cursor = p;
        self.title.clear();
        self.snap = if !self.snap_enabled {
            Rect::default()
        } else if self.screen.local().contains(p)
            && let Some(hit) = snap::at(nodes, p + self.screen.start())
        {
            self.title = hit.title.to_owned();
            hit.bounds
                .intersect(self.screen)
                .shift(pt(0, 0) - self.screen.start())
        } else {
            self.screen.local()
        };
    }
    pub fn choose_shape(&mut self, shape: Shape) {
        self.shape = shape;
        self.contour.clear();
        self.revision += 1;
    }
    pub fn tool(&mut self, tool: Tool) {
        self.tool = if self.tool == tool { Tool::None } else { tool };
        self.target = None;
        self.current = None;
        self.gesture = None;
        self.revision += 1;
    }
    pub fn set_ink(&mut self, c: Color) {
        self.ink = c;
        if let Some(i) = self.target
            && let Some(a) = self.annotations.get_mut(i)
        {
            a.color = c;
            self.revision += 1;
        }
    }
    fn checkpoint(&mut self) {
        if self.undo.len() >= 24 {
            self.undo.pop_front();
        }
        self.undo.push_back(self.annotations.clone());
        self.redo.clear();
    }
    pub fn append(&mut self, batch: impl IntoIterator<Item = Annotation>) {
        self.checkpoint();
        self.annotations.extend(batch);
        self.revision += 1;
    }
    pub fn undo(&mut self) {
        if let Some(prev) = self.undo.pop_back() {
            self.redo
                .push(std::mem::replace(&mut self.annotations, prev));
            self.target = None;
            self.revision += 1;
        }
    }
    pub fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo
                .push_back(std::mem::replace(&mut self.annotations, next));
            self.target = None;
            self.revision += 1;
        }
    }
    pub fn watermark(&mut self, text: &str) {
        let s = text.trim();
        self.append([Annotation {
            kind: Tool::Watermark,
            start: pos(24., 24.),
            text: if s.is_empty() {
                "PinPix · 内部预览"
            } else {
                s
            }
            .into(),
            opacity: 0.28,
            color: [120, 130, 145, 90],
            ..Default::default()
        }]);
    }
    pub fn commit_text(&mut self, draft: &str) {
        let text = draft.trim();
        if let Some(p) = self.text_at.take()
            && !text.is_empty()
        {
            self.append([Annotation {
                kind: Tool::Text,
                start: p,
                end: p,
                font_size: 16.,
                color: self.ink,
                text: text.to_owned(),
                ..Default::default()
            }]);
        }
    }
    fn commit(&mut self) {
        self.gesture = None;
        if let Some(a) = self.current.take()
            && a.kind != Tool::Ruler
        {
            self.append([a]);
        }
        self.revision += 1;
    }
    pub fn right(&mut self, nodes: &[Node], p: Pt) -> Reply {
        if self
            .current
            .as_ref()
            .is_some_and(|a| a.kind == Tool::Polyline)
        {
            self.commit();
        } else if self.selected {
            self.selected = false;
            self.tool = Tool::None;
            self.annotations.clear();
            self.contour.clear();
            self.text_at = None;
            self.current = None;
            self.gesture = None;
            self.target = None;
            self.snap_at(nodes, p);
            self.revision += 1;
        } else {
            return Reply::Cancel;
        }
        Reply::Stay
    }
    pub fn press(&mut self, nodes: &[Node], p: Pt, double: bool, scale: f32) -> Reply {
        self.cursor = p;
        let point = Pos::from(p);
        if !self.selected {
            if self.shape == Shape::Polygon {
                if double && self.contour.len() >= 3 {
                    self.region = canvas::bounds(&self.contour).intersect(self.screen.local());
                    self.selected = !self.region.empty();
                    self.revision += 1;
                    if self.selected {
                        return Reply::Selected;
                    }
                } else {
                    self.contour.push(point)
                }
            } else {
                self.snap_at(nodes, p);
                self.gesture = Some(Gesture::Select(p));
                self.contour = vec![point];
                self.region = Rect::default()
            }
            return Reply::Stay;
        }
        let q = p - self.region.start();
        let local = Pos::from(q);
        if double && self.tool == Tool::None && self.region.contains(p) {
            return Reply::Copy;
        }
        match self.tool {
            Tool::Text => {
                self.text_at = Some(local);
                return Reply::Text;
            }
            Tool::Step => {
                self.append([Annotation {
                    kind: Tool::Step,
                    color: self.ink,
                    start: local,
                    end: local,
                    step_number: self.step,
                    font_size: 18.,
                    ..Default::default()
                }]);
                self.step += 1;
            }
            Tool::Polyline => {
                if let Some(a) = &mut self.current {
                    a.points.push(local);
                    if double {
                        self.commit();
                    }
                } else {
                    self.current = Some(Annotation {
                        kind: self.tool,
                        color: self.ink,
                        stroke_width: self.width,
                        points: vec![local],
                        ..Default::default()
                    });
                }
            }
            Tool::Select | Tool::None | Tool::Watermark => {
                if self.tool == Tool::Select {
                    self.target = canvas::hit(&self.annotations, q);
                    if let Some(index) = self.target {
                        self.checkpoint();
                        self.gesture = Some(Gesture::Move { index, last: p });
                        return Reply::Stay;
                    }
                }
                if let Some(handle) = handle_at(self.region, p, scale) {
                    self.gesture = Some(Gesture::Resize {
                        handle,
                        anchor: p,
                        original: self.region,
                    });
                }
            }
            kind => {
                self.gesture = Some(Gesture::Paint);
                self.current = Some(Annotation {
                    kind,
                    color: self.ink,
                    stroke_width: self.width,
                    filled: self.filled,
                    block_size: self.block,
                    zoom_factor: 2.2,
                    start: local,
                    end: local,
                    points: vec![local],
                    ..Default::default()
                });
            }
        }
        self.revision += 1;
        Reply::Stay
    }
    pub fn motion(&mut self, nodes: &[Node], p: Pt) {
        self.cursor = p;
        let clip = self.screen.local();
        match self.gesture {
            Some(Gesture::Select(start)) => {
                self.region = if self.shape == Shape::Freehand {
                    self.contour.push(p.into());
                    canvas::bounds(&self.contour)
                } else {
                    Rect::between(start, p)
                }
                .intersect(clip);
            }
            Some(Gesture::Resize {
                handle,
                anchor,
                original,
            }) => {
                let delta = p - anchor;
                let mut r = original;
                use SelectionHandle::*;
                match handle {
                    Move => r = r.shift(delta),
                    Left | TopLeft | BottomLeft => r.l += delta.x,
                    Right | TopRight | BottomRight => r.r += delta.x,
                    Top | Bottom => {}
                }
                match handle {
                    Top | TopLeft | TopRight => r.t += delta.y,
                    Bottom | BottomLeft | BottomRight => r.b += delta.y,
                    Move | Left | Right => {}
                }
                r = Rect::between(r.start(), r.end()).intersect(clip);
                if r.w() >= 16 && r.h() >= 16 {
                    self.region = r;
                }
            }
            Some(Gesture::Move { index, last }) => {
                if let Some(a) = self.annotations.get_mut(index) {
                    a.translate((p - last).into());
                    // Preserve the observed 1.1.1 path-move undo result without
                    // sharing mutable data with export/preview snapshots.
                    if a.kind.path()
                        && let Some(prior) = self.undo.back_mut().and_then(|v| v.get_mut(index))
                    {
                        prior.points.clone_from(&a.points);
                    }
                    self.gesture = Some(Gesture::Move { index, last: p });
                }
            }
            Some(Gesture::Paint) => {
                if let Some(a) = &mut self.current {
                    a.end = (p - self.region.start()).into();
                    if a.kind.path() {
                        a.points.push(a.end)
                    }
                }
            }
            None if !self.selected => {
                self.snap_at(nodes, p);
                return;
            }
            // Hovering a polyline previews its trailing segment. It is
            // committed only by the next press or a terminating click.
            None if self
                .current
                .as_ref()
                .is_some_and(|a| a.kind == Tool::Polyline) => {}
            None => return,
        }
        self.revision += 1;
    }
    pub fn release(&mut self, p: Pt, canceled: bool) -> Reply {
        self.cursor = p;
        match self.gesture.take() {
            Some(Gesture::Select(start)) => {
                if self.shape == Shape::Rectangle {
                    self.region = Rect::between(start, p).intersect(self.screen.local());
                }
                if canceled || self.region.w() < 8 || self.region.h() < 8 {
                    let delta = p - start;
                    self.region = if !canceled && delta.x.abs() < 8 && delta.y.abs() < 8 {
                        self.snap
                    } else {
                        Rect::default()
                    };
                    self.contour.clear()
                }
                self.selected = !self.region.empty();
                self.revision += 1;
                if self.selected {
                    return Reply::Selected;
                }
            }
            Some(Gesture::Paint) => {
                if canceled {
                    self.current = None;
                    self.revision += 1;
                } else {
                    self.commit()
                }
            }
            _ => (),
        }
        Reply::Stay
    }
    pub fn key(&mut self, nodes: &[Node], key: &str, ctrl: bool, shift: bool) -> Reply {
        if self.text_at.is_some() {
            return Reply::Stay;
        }
        match (ctrl, shift, key) {
            (false, false, "escape") => return Reply::Cancel,
            (false, false, "enter") if self.selected => return Reply::Copy,
            (true, false, "z") => self.undo(),
            (true, true, "z") | (true, false, "y") => self.redo(),
            (true, false, "tab") => self.choose_shape(match self.shape {
                Shape::Rectangle => Shape::Freehand,
                Shape::Freehand => Shape::Polygon,
                Shape::Polygon => Shape::Rectangle,
            }),
            (false, true, "c") => self.color_mode = (self.color_mode + 1) % 4,
            (false, false, "c") if !self.selected => return Reply::Color,
            (false, false, "space") if !self.selected && !self.dragging() => {
                self.snap_enabled = !self.snap_enabled;
                self.snap_at(nodes, self.cursor);
            }
            (false, false, "delete") if self.selected => {
                if let Some(i) = self.target.take().filter(|&i| i < self.annotations.len()) {
                    self.checkpoint();
                    self.annotations.remove(i);
                    self.revision += 1;
                }
            }
            (false, false, key) if self.selected => {
                if let Some(tool) = Tool::key(key) {
                    self.tool(tool)
                } else {
                    let delta = match key {
                        "left" => pt(-1, 0),
                        "right" => pt(1, 0),
                        "up" => pt(0, -1),
                        "down" => pt(0, 1),
                        _ => return Reply::Stay,
                    };
                    self.region = self.region.shift(delta);
                    self.revision += 1;
                }
            }
            _ => (),
        }
        Reply::Stay
    }
    pub fn pixels(&self, src: &RgbaImage) -> RgbaImage {
        self.shape.crop(src, self.region, &self.contour)
    }
}
impl Shape {
    pub fn crop(self, src: &RgbaImage, region: Rect, contour: &[Pos]) -> RgbaImage {
        if self != Shape::Rectangle && contour.len() >= 3 {
            canvas::polygon(src, contour)
        } else {
            canvas::crop(src, region)
        }
    }
}
fn handle_at(r: Rect, p: Pt, scale: f32) -> Option<SelectionHandle> {
    use SelectionHandle::*;
    // Leave room to grab the center even in small high-DPI selections.
    let corner = (10. * scale).round() as i32;
    let edge = (5. * scale).round() as i32;
    let dx = (p.x - r.l).abs().min((p.x - r.r).abs());
    let dy = (p.y - r.t).abs().min((p.y - r.b).abs());
    let left = p.x < r.center().x;
    let top = p.y < r.center().y;
    if dx <= corner.min(r.w() / 3) && dy <= corner.min(r.h() / 3) {
        return Some(match (left, top) {
            (true, true) => TopLeft,
            (false, true) => TopRight,
            (true, false) => BottomLeft,
            (false, false) => BottomRight,
        });
    }
    if dx <= edge.min(r.w() / 3) && (r.t..=r.b).contains(&p.y) {
        return Some(if left { Left } else { Right });
    }
    if dy <= edge.min(r.h() / 3) && (r.l..=r.r).contains(&p.x) {
        return Some(if top { Top } else { Bottom });
    }
    r.contains(p).then_some(Move)
}
pub fn pixel(img: &RgbaImage, p: Pt) -> [u8; 3] {
    img.get_pixel_checked(p.x as u32, p.y as u32)
        .map(|c| [c[0], c[1], c[2]])
        .unwrap_or([17, 18, 20])
}
