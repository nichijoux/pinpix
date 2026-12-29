mod actions;
#[cfg(test)]
mod checks;
mod selection;
mod view;
use super::{kit::*, *};
use actions::Action;
use pinpix::{
    canvas::{self as paint, Annotation, Pos, Tool, pos},
    editor::SWATCHES,
    geometry::{Pt, Rect},
    history::Entry,
    pin::{Mark, Payload, Restore, Transform, Words},
};

#[derive(Default)]
pub(super) struct Registry {
    live: Vec<Live>,
    restore: Restore,
}
struct Live {
    window: AnyWindowHandle,
    through: bool,
}
impl Registry {
    pub fn stats(&self) -> (usize, usize) {
        (
            self.live.len(),
            self.live.iter().filter(|e| e.through).count(),
        )
    }
}
pub(super) fn recover(cx: &mut App) {
    let windows = state(cx)
        .pins
        .live
        .iter()
        .filter(|e| e.through)
        .map(|e| e.window)
        .collect::<Vec<_>>();
    for window in windows {
        dispatch(cx, window, Action::Pass)
    }
}
pub(super) fn close_all(cx: &mut App) {
    let windows = state(cx)
        .pins
        .live
        .iter()
        .map(|e| e.window)
        .collect::<Vec<_>>();
    for w in windows {
        close(Some(w), cx)
    }
}
fn dispatch(cx: &mut App, handle: AnyWindowHandle, a: Action) {
    let _ = handle.update(cx, move |view, w, cx| {
        if let Ok(pin) = view.downcast::<Pin>() {
            pin.update(cx, |pin, cx| pin.action(a, w, cx));
        }
    });
}
pub(super) fn clipboard_pin(cx: &mut App) {
    if !state(cx).system_integration {
        return;
    }
    match clipboard::read(state(cx).host.hwnd) {
        Ok(Some(item)) => open_card(cx, item.into()),
        Ok(None) => toast::show(cx, t(cx, "toast.clipboard_empty")),
        Err(e) => toast::show(cx, e.to_string()),
    }
}
pub(super) fn restore(cx: &mut App) {
    match edit(cx).pins.restore.pop() {
        Ok(Some((item, transform))) => show(cx, item, transform),
        Ok(None) => toast::show(cx, t(cx, "toast.no_closed_pin")),
        Err(e) => toast::show(cx, e.to_string()),
    }
}
pub(super) fn open_card(cx: &mut App, item: Payload) {
    let transform = item.initial();
    show(cx, item, transform)
}
pub(super) fn from_history(cx: &mut App, entry: &Entry) {
    match entry.decode() {
        Ok(image) => open_card(
            cx,
            Payload::Image {
                base: Arc::new(image),
                original: Some(entry.png.clone()),
            },
        ),
        Err(e) => toast::show(cx, e.to_string()),
    }
}
pub(super) fn captured(cx: &mut App, image: Arc<RgbaImage>, position: Pt, title: String) {
    let encoded = history::encode(&image)
        .ok()
        .map(|bytes| edit(cx).history.record(&image, bytes, title).png);
    show(
        cx,
        Payload::Image {
            base: image,
            original: encoded,
        },
        Transform {
            position,
            ..Default::default()
        },
    );
}
fn show(cx: &mut App, card: Payload, transform: Transform) {
    let dpi = capture::at(transform.position).map_or(1., |m| m.scale);
    let r = card.bounds(transform, false, dpi);
    let texture = card
        .image()
        .map(|image| render_image(transform.display(image, &[])));
    let info = match &card {
        Payload::File(file) => {
            let size = std::fs::metadata(file)
                .map(|m| pinpix::export::size_text(m.len() as usize))
                .unwrap_or_default();
            format!(
                "{}   {}",
                file.extension()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_uppercase(),
                size
            )
        }
        _ => String::new(),
    };
    open(popup_opts(r, true, true), cx, move |window, cx| {
        let hwnd = win::hwnd(window);
        window.set_window_title("PinPix Pin");
        if let Err(e) = win::popup(hwnd, r, true, false) {
            log::warn!("pin placement: {e}");
        }
        let _ = win::opacity(hwnd, (transform.opacity * 255.).round() as _, false);
        let handle = window.window_handle();
        edit(cx).pins.live.push(Live {
            window: handle,
            through: false,
        });
        cx.refresh_windows();
        cx.new(|cx: &mut Context<Pin>| {
            let focus = cx.focus_handle();
            focus.focus(window, cx);
            cx.observe_window_bounds(window, |this, w, cx| {
                if let Ok(bounds) = win::client(win::hwnd(w))
                    && !bounds.empty()
                {
                    this.transform.position = bounds.start();
                    if this.card.image().is_some() && !this.resizing && bounds != this.bounds(w) {
                        this.resizing = true;
                        let _ = win::move_top(win::hwnd(w), this.bounds(w));
                        this.resizing = false;
                    }
                    this.sync_bar(w, cx);
                }
            })
            .detach();
            cx.on_release(|this, cx| {
                let bar = this.bar.take();
                cx.defer(move |cx| close(bar, cx));
                if let Some(texture) = this.texture.take() {
                    cx.drop_image(texture, None)
                }
                if !cx.has_global::<Desktop>() {
                    return;
                }
                let s = edit(cx);
                s.pins.live.retain(|e| e.window != this.handle);
                let dir = s.paths.temp();
                if let Err(e) = s.pins.restore.push(this.card.clone(), this.transform, &dir) {
                    log::warn!("restore snapshot: {e}");
                }
                cx.refresh_windows();
            })
            .detach();
            Pin {
                card,
                info,
                focus,
                handle,
                texture,
                transform,
                small: false,
                through: false,
                resizing: false,
                right: false,
                marks: vec![],
                annotating: false,
                tool: Tool::Arrow,
                ink: SWATCHES[0],
                draft: None,
                words: Words::default(),
                selecting: None,
                hover_word: false,
                hud: None,
                hud_id: 0,
                bar: None,
                bar_opening: false,
                drag_start: None,
            }
        })
    })
}
struct Pin {
    card: Payload,
    info: String,
    focus: FocusHandle,
    handle: AnyWindowHandle,
    texture: Option<Arc<RenderImage>>,
    transform: Transform,
    small: bool,
    through: bool,
    resizing: bool,
    right: bool,
    marks: Vec<Annotation>,
    annotating: bool,
    tool: Tool,
    ink: paint::Color,
    draft: Option<Annotation>,
    words: Words,
    selecting: Option<Pos>,
    hover_word: bool,
    hud: Option<String>,
    hud_id: u64,
    bar: Option<AnyWindowHandle>,
    bar_opening: bool,
    drag_start: Option<Point<Pixels>>,
}
fn size_of_view(w: &Window) -> Pos {
    let size = w.viewport_size();
    pos(f32::from(size.width) as f64, f32::from(size.height) as f64)
}
impl Pin {
    fn refresh(&mut self, w: &mut Window) {
        if let Some(base) = self.card.image() {
            let image = self.transform.display(base, &self.marks);
            if let Some(old) = self.texture.replace(render_image(image)) {
                let _ = w.drop_image(old);
            }
        }
    }
    fn bounds(&self, w: &Window) -> Rect {
        self.card
            .bounds(self.transform, self.small, w.scale_factor())
    }
    fn apply(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let h = win::hwnd(w);
        if let Ok(r) = win::client(h) {
            self.transform.position = r.start()
        }
        let _ = win::move_top(h, self.bounds(w));
        if win::opacity(
            h,
            (self.transform.opacity * 255.).round() as _,
            self.through,
        )
        .is_err()
        {
            log::warn!("pin opacity unavailable")
        }
        self.sync_bar(w, cx);
        cx.notify();
    }
    fn point(&self, p: Point<Pixels>, w: &Window) -> Pos {
        if let Some(img) = self.card.image() {
            self.transform.from_view(
                pos(f32::from(p.x) as f64, f32::from(p.y) as f64),
                img.dimensions(),
                size_of_view(w),
            )
        } else {
            Pos::default()
        }
    }
    fn down(&mut self, e: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(w, cx);
        self.drag_start = None;
        if self.card.image().is_some() && !self.small && !e.modifiers.alt {
            let p = self.point(e.position, w);
            if self.annotating {
                self.draft = Some(Annotation {
                    kind: self.tool,
                    start: p,
                    end: p,
                    stroke_width: 3.,
                    color: self.ink,
                    points: vec![p],
                    ..Default::default()
                });
                return;
            }
            if let Some(i) = self.words.at(p) {
                if e.click_count > 1 {
                    self.selecting = None;
                    self.words.select_line(i)
                } else {
                    self.selecting = Some(p);
                    self.words.select(p, p)
                }
                self.sync_bar(w, cx);
                cx.notify();
                return;
            }
            self.words.selected.clear();
            self.sync_bar(w, cx);
            cx.notify();
        }
        if e.click_count >= 2 && !self.annotating {
            w.remove_window();
        } else {
            self.drag_start = Some(e.position);
        }
    }
    fn motion(&mut self, e: &MouseMoveEvent, w: &mut Window, cx: &mut Context<Self>) {
        let p = self.point(e.position, w);
        if e.pressed_button == Some(MouseButton::Left) {
            if let Some(from) = self.drag_start {
                if (from.x - e.position.x).abs() > px(1.) || (from.y - e.position.y).abs() > px(1.)
                {
                    self.drag_start = None;
                    win::drag(win::hwnd(w))
                }
            } else if let Some(a) = &mut self.draft {
                a.end = p;
                if a.kind == Tool::Brush {
                    a.points.push(p)
                }
                cx.notify()
            } else if let Some(from) = self.selecting {
                self.words.select(from, p);
                self.sync_bar(w, cx);
                cx.notify();
            }
        } else {
            self.drag_start = None;
            let hover =
                !e.modifiers.alt && !self.small && !self.annotating && self.words.at(p).is_some();
            if hover != self.hover_word {
                self.hover_word = hover;
                cx.notify()
            }
        }
    }
    fn up(&mut self, e: &MouseUpEvent, w: &mut Window, cx: &mut Context<Self>) {
        self.drag_start = None;
        if let Some(from) = self.selecting.take() {
            self.words.select(from, self.point(e.position, w));
            self.sync_bar(w, cx);
        }
        if let Some(a) = self.draft.take() {
            self.marks.push(a);
            self.refresh(w);
        }
        cx.notify();
    }
    fn scroll(&mut self, e: &ScrollEvent, w: &mut Window, cx: &mut Context<Self>) {
        if !e.modifiers.control && (self.small || self.card.image().is_none()) {
            return;
        }
        let dy = e.delta.pixel_delta(px(20.)).y;
        if dy == px(0.) {
            return;
        }
        self.hud = Some(self.transform.wheel(dy > px(0.), e.modifiers.control));
        self.hud_id += 1;
        let id = self.hud_id;
        let weak = cx.weak_entity();
        after(cx, 850, move |cx| {
            let _ = weak.update(cx, |this, cx| {
                if this.hud_id == id {
                    this.hud = None;
                    cx.notify()
                }
            });
        });
        self.apply(w, cx);
        cx.stop_propagation();
    }
}
