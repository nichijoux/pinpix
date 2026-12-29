#[cfg(test)]
mod checks;
mod delay;
#[cfg(test)]
mod displays;
#[cfg(all(test, feature = "performance-test"))]
mod timing;
mod toolbar;
#[cfg(test)]
mod typing;
mod view;
use super::{kit::*, *};
pub(super) use delay::start as countdown;
use gpui_component::{
    Root,
    input::{Input, InputEvent, InputState},
};
use pinpix::{
    canvas::{self as paint, Style, Tool},
    editor::{self, Editor, Reply, Shape},
    geometry::{Pt, Rect, pt},
    native::{capture::Monitor, snapshot},
    snap::Node,
};
use std::{cell::Cell, rc::Rc};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    #[default]
    Region,
    Scroll,
    Record,
}
#[derive(Default)]
pub(super) struct Group {
    mode: Mode,
    generation: u64,
    active: bool,
    windows: Vec<AnyWindowHandle>,
    pub delay: Option<AnyWindowHandle>,
    delay_id: u64,
}
impl Group {
    pub(super) fn busy(&self) -> bool {
        self.active || self.delay.is_some()
    }
    fn begin(&mut self) -> Option<u64> {
        if self.active {
            return None;
        }
        self.active = true;
        self.generation += 1;
        Some(self.generation)
    }
    fn matches(&self, id: u64) -> bool {
        self.active && self.generation == id
    }
}
fn dismiss(cx: &mut App) {
    let group = &mut edit(cx).capture;
    group.active = false;
    let windows = std::mem::take(&mut group.windows);
    cx.defer(move |cx| {
        for handle in windows {
            close(Some(handle), cx)
        }
    });
}
pub(super) fn closed(cx: &mut App, id: WindowId) {
    let group = &mut edit(cx).capture;
    if group.delay.is_some_and(|w| w.window_id() == id) {
        group.delay = None;
        group.delay_id += 1;
    }
    if group.windows.iter().any(|h| h.window_id() == id) {
        dismiss(cx)
    }
}

struct Frozen {
    monitor: Monitor,
    rgba: Arc<RgbaImage>,
    image: Arc<RenderImage>,
}
impl Frozen {
    fn new(mut monitor: Monitor, rgba: RgbaImage) -> Self {
        if !monitor.scale.is_finite() || monitor.scale <= 0. {
            monitor.scale = 1.;
        }
        let image = render_borrowed(&rgba);
        Self {
            monitor,
            rgba: Arc::new(rgba),
            image,
        }
    }
}
#[cfg(all(test, feature = "resource-test"))]
pub(super) fn synthetic(cx: &mut App, image: RgbaImage) -> std::sync::Weak<RgbaImage> {
    let id = edit(cx).capture.begin().unwrap();
    let bounds = Rect::xywh(0, 0, image.width() as i32, image.height() as i32);
    let monitor = Monitor {
        id: 1,
        name: "Synthetic".into(),
        bounds,
        work: bounds,
        primary: true,
        scale: 1.,
    };
    let frame = Frozen::new(monitor, image);
    let witness = Arc::downgrade(&frame.rgba);
    present(cx, id, vec![frame], Vec::new(), pt(128, 109));
    witness
}

fn freeze() -> anyhow::Result<Vec<Frozen>> {
    let monitors = capture::monitors();
    anyhow::ensure!(!monitors.is_empty(), "no displays");
    monitors
        .into_iter()
        .map(|m| {
            let image = capture::capture_monitor(&m)?;
            Ok(Frozen::new(m, image))
        })
        .collect()
}
pub(super) fn start(cx: &mut App) {
    select(cx, Mode::Region)
}
pub(super) fn select(cx: &mut App, mode: Mode) {
    if !state(cx).system_integration {
        return;
    }
    let Some(id) = edit(cx).capture.begin() else {
        return;
    };
    edit(cx).capture.mode = mode;
    let cursor = capture::cursor();
    let frames = background(cx, None, async { freeze() });
    // Freeze native geometry before opening any overlay. UIA can fill in
    // smaller panes later without holding up the first interactive frame.
    let roots = snapshot::native();
    let pending = snapshot::start_refinement(&roots, cursor);
    let nodes = cx.new(|_| roots);
    if let Some(pending) = pending {
        let result = background(cx, None, async move { pending.wait() });
        let nodes = nodes.clone();
        cx.spawn(async move |cx| {
            let panes = result.await;
            if panes.is_empty() {
                return;
            }
            cx.update(|cx| {
                if cx.has_global::<Desktop>() && state(cx).capture.matches(id) {
                    nodes.update(cx, |tree, cx| {
                        for root in tree {
                            root.attach(&panes);
                        }
                        cx.notify();
                    });
                }
            });
        })
        .detach();
    }
    cx.spawn(async move |cx| {
        let result = frames.await;
        cx.update(move |cx| {
            if !cx.has_global::<Desktop>() || !state(cx).capture.matches(id) {
                return;
            }
            match result {
                Ok(frames) => present_session(cx, id, frames, nodes, cursor),
                Err(e) => failed(cx, id, e),
            }
        });
    })
    .detach();
}
fn failed(cx: &mut App, id: u64, e: anyhow::Error) {
    if !cx.has_global::<Desktop>() || !state(cx).capture.matches(id) {
        return;
    }
    dismiss(cx);
    log::warn!("capture window: {e}");
    toast::show(cx, t(cx, "toast.capture_failed"));
}
struct Focus {
    active: Cell<usize>,
    locked: Cell<bool>,
    options: Cell<Option<Options>>,
}
// A capture is one session even when each monitor has its own HWND.
// Share the choices that outlive re-selection. Coordinates, textures and
// in-flight gestures always stay with the screen that owns them.
#[derive(Clone, Copy)]
struct Options {
    shape: Shape,
    snap: bool,
    color: usize,
    ink: paint::Color,
    width: f64,
    block: i32,
    filled: bool,
}
impl Focus {
    fn remember(&self, e: &Editor) {
        self.locked.set(e.locked());
        self.options.set(Some(Options {
            shape: e.shape,
            snap: e.snap_enabled,
            color: e.color_mode,
            ink: e.ink,
            width: e.width,
            block: e.block,
            filled: e.filled,
        }));
    }
    fn activate(&self, index: usize, e: &mut Editor) -> bool {
        if self.locked.get() {
            return false;
        }
        if let Some(o) = self.options.get() {
            e.shape = o.shape;
            e.snap_enabled = o.snap;
            e.color_mode = o.color;
            e.ink = o.ink;
            e.width = o.width;
            e.block = o.block;
            e.filled = o.filled;
        }
        self.active.set(index);
        true
    }
}
fn preferred(frames: &[Frozen], cursor: Pt) -> usize {
    frames
        .iter()
        .position(|f| f.monitor.bounds.contains(cursor))
        .or_else(|| frames.iter().position(|f| f.monitor.primary))
        .unwrap_or_default()
}
#[cfg(test)]
fn present(cx: &mut App, id: u64, frames: Vec<Frozen>, nodes: Vec<Node>, cursor: Pt) {
    let nodes = cx.new(|_| nodes);
    present_session(cx, id, frames, nodes, cursor);
}
fn present_session(
    cx: &mut App,
    id: u64,
    mut frames: Vec<Frozen>,
    nodes: Entity<Vec<Node>>,
    cursor: Pt,
) {
    let index = preferred(&frames, cursor);
    let desk = Rc::new(Focus {
        active: Cell::new(index),
        locked: Cell::new(false),
        options: Cell::new(None),
    });
    // Open the active capture last so the other monitors never steal focus.
    let mut frames = frames.drain(..).enumerate().collect::<Vec<_>>();
    frames.sort_by_key(|(i, _)| *i == index);
    for (i, frame) in frames {
        let r = frame.monitor.bounds;
        let (desk, nodes) = (desk.clone(), nodes.clone());
        let task = cx.open_window(popup_opts(r, i == index, false), move |w, cx| {
            let mut editor = Editor::new(r);
            editor.snap_at(nodes.read(cx), cursor - r.start());
            let hwnd = win::hwnd(w);
            if !state(cx).capture.matches(id) {
                w.remove_window()
            } else if let Err(e) = win::popup(hwnd, r, true, true).and_then(|_| {
                anyhow::ensure!(win::client(hwnd)? == r, "incorrect client placement");
                Ok(())
            }) {
                w.remove_window();
                failed(cx, id, e);
            } else {
                edit(cx).capture.windows.push(w.window_handle());
                if i == index {
                    win::foreground(hwnd);
                }
            }
            let view = cx.new(|cx| {
                let focus = cx.focus_handle();
                focus.focus(w, cx);
                cx.observe(&nodes, |this: &mut Overlay, tree, cx| {
                    let e = &mut this.editor;
                    if !e.selected
                        && !e.dragging()
                        && e.contour.is_empty()
                        && e.snap_enabled
                        && state(cx).capture.matches(this.id)
                    {
                        e.snap_at(tree.read(cx), e.cursor);
                        cx.notify();
                    }
                })
                .detach();
                let mut visible_controls = (false, false, false, Tool::None, None);
                cx.observe_in(&cx.entity(), w, move |this: &mut Overlay, _, w, cx| {
                    let controls = (
                        this.editor.selected,
                        this.more,
                        this.ai_open,
                        this.editor.tool,
                        this.text.as_ref().map(Entity::entity_id),
                    );
                    if controls != visible_controls {
                        visible_controls = controls;
                        if state(cx).capture.matches(this.id) {
                            sync_targets(w, cx)
                        }
                    }
                })
                .detach();
                cx.on_release(|this: &mut Overlay, cx| {
                    if let Some(job) = this.mosaic.take() {
                        job.cancel()
                    }
                    cx.drop_image(this.frame.image.clone(), None);
                    if let Some((_, image)) = this.preview.take() {
                        cx.drop_image(image, None);
                    }
                })
                .detach();
                Overlay {
                    id,
                    i,
                    frame,
                    desk,
                    nodes,
                    editor,
                    focus,
                    text: None,
                    more: false,
                    ai_open: false,
                    preview: None,
                    rendering: false,
                    mosaic: None,
                    rendered: 0,
                }
            });
            cx.new(|cx| Root::new(view, w, cx))
        });
        cx.spawn(async move |cx| {
            if let Err(e) = task.await {
                cx.update(|cx| failed(cx, id, e));
            }
        })
        .detach();
    }
}

struct Overlay {
    mosaic: Option<pinpix::task::Cancel>,
    id: u64,
    i: usize,
    desk: Rc<Focus>,
    frame: Frozen,
    nodes: Entity<Vec<Node>>,
    editor: Editor,
    focus: FocusHandle,
    text: Option<Entity<InputState>>,
    more: bool,
    ai_open: bool,
    preview: Option<(Rect, Arc<RenderImage>)>,
    rendering: bool,
    rendered: u64,
}
impl Overlay {
    fn active(&self) -> bool {
        self.desk.active.get() == self.i
    }
    fn activate(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if !state(cx).capture.matches(self.id) {
            return false;
        }
        if self.active() {
            return true;
        }
        if !self.desk.activate(self.i, &mut self.editor) {
            return false;
        }
        self.focus.focus(w, cx);
        win::foreground(win::hwnd(w));
        cx.refresh_windows();
        true
    }
    fn at(&self, p: Point<Pixels>, w: &Window) -> Pt {
        Pt::from_dip(p.x.into(), p.y.into(), w.scale_factor())
    }
    fn color(&self) -> String {
        paint::color_forms(editor::pixel(&self.frame.rgba, self.editor.cursor))
            [self.editor.color_mode]
            .clone()
    }
    fn commit_text(&mut self, accept: bool, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(input) = self.text.take() {
            let value = input.read(cx).value();
            self.editor
                .commit_text(if accept { value.as_ref() } else { "" });
            self.focus.focus(w, cx);
            // The field disappears before it can render a blur. Querying
            // the component registry evicts the stale strong reference.
            let _ = gpui_component::WindowExt::focused_input(w, cx);
            cx.notify();
        }
    }
    fn respond(&mut self, reply: Reply, w: &mut Window, cx: &mut Context<Self>) {
        if !state(cx).capture.matches(self.id) {
            return;
        }
        self.desk.remember(&self.editor);
        match reply {
            Reply::Copy => self.copy(cx),
            Reply::Cancel => dismiss(cx),
            Reply::Color => {
                let color = self.color();
                dismiss(cx);
                if state(cx).system_integration
                    && let Err(e) = clipboard::write_text(state(cx).host.hwnd, &color)
                {
                    toast::show(cx, e.to_string());
                } else {
                    let msg = lang(cx).format("toast.copied_color", &[&color]);
                    toast::show(cx, msg);
                }
            }
            Reply::Text => {
                // The parent tracks focus for capture shortcuts. Suppress
                // its default mouse-down focus transfer after this handler.
                w.prevent_default();
                let input = cx.new(|cx| InputState::new(w, cx));
                cx.subscribe_in(&input, w, |this, _, e: &InputEvent, w, cx| {
                    if matches!(e, InputEvent::PressEnter { .. }) {
                        this.commit_text(true, w, cx)
                    }
                })
                .detach();
                input.update(cx, |field, cx| field.focus(w, cx));
                self.text = Some(input);
            }
            Reply::Selected => {
                let mode = state(cx).capture.mode;
                self.launch(mode, cx)
            }
            Reply::Stay => (),
        }
        cx.notify();
    }
    fn launch(&self, mode: Mode, cx: &mut App) {
        if mode == Mode::Region || !self.editor.selected {
            return;
        }
        let area = self.editor.absolute();
        let scale = self.frame.monitor.scale;
        dismiss(cx);
        cx.defer(move |cx| {
            if !cx.has_global::<Desktop>() {
                return;
            }
            match mode {
                Mode::Region => (),
                Mode::Scroll => scroll::start(cx, area, scale),
                Mode::Record => recording::start(cx, area, scale),
            }
        })
    }
    fn full_frame(&self) -> bool {
        self.editor.shape == Shape::Rectangle && self.editor.region == Rect::image(&self.frame.rgba)
    }
    fn selected_pixels(&self) -> Arc<RgbaImage> {
        if self.full_frame() {
            self.frame.rgba.clone()
        } else {
            Arc::new(self.editor.pixels(&self.frame.rgba))
        }
    }
    fn finished(&self, cx: &App) -> Arc<RgbaImage> {
        let s = &state(cx).settings;
        let style = Style {
            corner_radius: s.corner_radius,
            shadow_size: s.shadow_size,
            ..Default::default()
        };
        if self.editor.annotations.is_empty() && style.plain() {
            return self.selected_pixels();
        }
        let marks = &self.editor.annotations;
        Arc::new(if self.full_frame() {
            paint::render(&self.frame.rgba, marks, &style)
        } else {
            paint::render_owned(self.editor.pixels(&self.frame.rgba), marks, &style)
        })
    }
    fn copy(&mut self, cx: &mut Context<Self>) {
        if !state(cx).capture.matches(self.id) {
            return;
        }
        let image = self.finished(cx);
        let title = "区域截图".into();
        dismiss(cx);
        copy_image(cx, image, Some(title));
    }
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if !self.active() || !state(cx).capture.matches(self.id) {
            return;
        }
        let k = e.keystroke.key.as_str();
        if self.text.is_some() {
            if k == "escape" {
                self.commit_text(false, w, cx);
                cx.stop_propagation();
            }
            return;
        }
        let m = e.keystroke.modifiers;
        if m.alt || m.platform {
            return;
        }
        let reply = self.editor.key(self.nodes.read(cx), k, m.control, m.shift);
        self.respond(reply, w, cx);
        cx.stop_propagation();
        w.prevent_default();
    }
    fn down(&mut self, e: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if !self.activate(w, cx) {
            return;
        }
        let p = self.at(e.position, w);
        self.more = false;
        self.ai_open = false;
        let left = e.button == MouseButton::Left;
        self.commit_text(left, w, cx);
        self.focus.focus(w, cx);
        let reply = if left {
            self.editor
                .press(self.nodes.read(cx), p, e.click_count >= 2, w.scale_factor())
        } else {
            self.editor.right(self.nodes.read(cx), p)
        };
        self.respond(reply, w, cx)
    }
    fn motion(&mut self, e: &MouseMoveEvent, w: &mut Window, cx: &mut Context<Self>) {
        if !self.activate(w, cx) {
            return;
        }
        let p = self.at(e.position, w);
        let previous = view::canvas_cursor(&self.editor, w.scale_factor());
        if self.editor.dragging() && e.pressed_button.is_none() {
            self.editor.release(p, true);
            self.desk.remember(&self.editor);
        }
        self.editor.motion(self.nodes.read(cx), p);
        if !self.editor.selected
            || self.editor.dragging()
            || self.editor.current.is_some()
            || previous != view::canvas_cursor(&self.editor, w.scale_factor())
        {
            cx.notify()
        }
    }
    fn up(&mut self, e: &MouseUpEvent, w: &mut Window, cx: &mut Context<Self>) {
        if !self.active() || !state(cx).capture.matches(self.id) || !self.editor.dragging() {
            return;
        }
        let reply = self.editor.release(self.at(e.position, w), false);
        self.respond(reply, w, cx)
    }
    // At most one compositor job per screen. New motion invalidates a
    // revision rather than queueing another full-frame allocation.
    fn refresh_preview(&mut self, cx: &mut Context<Self>) {
        let rev = self.editor.revision;
        if self.rendered == rev || self.rendering {
            return;
        }
        let mut marks = self.editor.annotations.clone();
        if let Some(current) = &self.editor.current
            && current.kind != Tool::Ruler
        {
            let mut a = current.clone();
            if a.kind == Tool::Polyline {
                a.points
                    .push((self.editor.cursor - self.editor.region.start()).into());
            }
            marks.push(a)
        }
        if marks.is_empty() || !self.editor.selected {
            self.rendered = rev;
            if let Some((_, old)) = self.preview.take() {
                cx.drop_image(old, None)
            }
            return;
        }
        let area = self.editor.region;
        let frozen = self.frame.rgba.clone();
        self.rendering = true;
        let task = background(cx, None, async move {
            let style = Style::default();
            render_image(if area == Rect::image(&frozen) {
                paint::render(&frozen, &marks, &style)
            } else {
                paint::render_owned(paint::crop(&frozen, area), &marks, &style)
            })
        });
        cx.spawn(async move |this, cx| {
            let image = task.await;
            let _ = this.update(cx, |view, cx| {
                view.rendering = false;
                if area == view.editor.region
                    && view.editor.selected
                    && let Some((_, old)) = view.preview.replace((area, image))
                {
                    cx.drop_image(old, None);
                }
                view.rendered = rev;
                cx.notify()
            });
        })
        .detach();
    }
}
