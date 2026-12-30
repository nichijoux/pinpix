mod actions;
#[cfg(test)]
mod checks;
#[cfg(test)]
mod dpi;
mod placement;
mod selection;
mod snapshots;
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
use std::{cell::OnceCell, rc::Rc};

#[derive(Default)]
pub(super) struct Registry {
    live: Vec<Live>,
    restore: Restore,
    encoding: Vec<Rc<Encoding>>,
    spilling: bool,
    opening: Option<Task<()>>,
}
// A pin can be closed and reopened while its PNG is being prepared.
// Both windows must use the same completion, even if opening is deferred.
struct Encoding {
    base: std::sync::Weak<RgbaImage>,
    png: OnceCell<history::Png>,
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
    let count = windows.len();
    for window in windows {
        dispatch(cx, window, Action::Pass)
    }
    if count > 0 {
        toast::show(cx, lang(cx).format("toast.passthrough_disabled", &[&count]))
    }
}
pub(super) fn close_all(cx: &mut App) {
    let windows = state(cx)
        .pins
        .live
        .iter()
        .map(|e| e.window)
        .collect::<Vec<_>>();
    if !windows.is_empty() {
        toast::show(cx, t(cx, "toast.all_pins_closed"))
    }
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
    copy::enqueue(cx, async |cx| {
        let job = cx.update(|cx| background(cx, None, async { clipboard::read_unowned() }));
        let result = job.await;
        cx.update(|cx| {
            if !cx.has_global::<Desktop>() {
                return;
            }
            match result {
                Ok(Some(item)) => open_card(cx, item.into()),
                Ok(None) => toast::show(cx, t(cx, "toast.clipboard_empty")),
                Err(e) => toast::show(cx, e.to_string()),
            }
        });
    });
}
pub(super) fn restore(cx: &mut App) {
    let Some(closed) = edit(cx).pins.restore.take() else {
        toast::show(cx, t(cx, "toast.no_closed_pin"));
        return;
    };
    // Hold the encoding through both the load and the deferred window open.
    let encoding = closed
        .pending()
        .and_then(|base| snapshots::pending(cx, base));
    prepare(cx, encoding, move || closed.load());
}
pub(super) fn open_card(cx: &mut App, item: Payload) {
    let transform = item.initial();
    show(cx, item, transform)
}
pub(super) fn from_history(cx: &mut App, entry: &Entry) {
    let entry = entry.clone();
    prepare(cx, None, move || {
        let card = Payload::Image {
            base: Arc::new(entry.decode()?),
            original: Some(entry.png),
        };
        Ok((
            card,
            Transform {
                position: pinpix::geometry::pt(180, 140),
                ..Default::default()
            },
        ))
    });
}
pub(super) fn captured(cx: &mut App, image: Arc<RgbaImage>, position: Pt, title: String) {
    let stamp = edit(cx).history.reserve();
    capture_with(cx, image, position, title, stamp, history::PreparedPin::new)
}
pub(super) fn capture_rendered(
    cx: &mut App,
    render: impl FnOnce() -> Arc<RgbaImage> + Send + 'static,
    position: Pt,
    title: String,
) {
    let stamp = edit(cx).history.reserve();
    run_background(cx, render, move |cx, image| {
        capture_with(cx, image, position, title, stamp, history::PreparedPin::new);
    });
}
fn capture_with(
    cx: &mut App,
    image: Arc<RgbaImage>,
    position: Pt,
    title: String,
    stamp: history::CaptureStamp,
    encode: impl FnOnce(&RgbaImage) -> image::ImageResult<history::PreparedPin> + Send + 'static,
) {
    snapshots::encode(cx, image.clone(), encode, move |cx, base, prepared| {
        let png = prepared.publish(&mut edit(cx).history, stamp, base, title);
        panel::refresh_home(cx);
        png
    });
    show(
        cx,
        Payload::Image {
            base: image,
            original: None,
        },
        Transform {
            position,
            ..Default::default()
        },
    );
}
pub(super) fn show(cx: &mut App, card: Payload, transform: Transform) {
    let encoding = card.image().and_then(|base| snapshots::pending(cx, base));
    prepare(cx, encoding, move || Ok((card, transform)));
}

fn texture(base: &RgbaImage, transform: Transform, marks: &[Annotation]) -> Arc<RenderImage> {
    let bgra = transform.display_bgra(base, marks);
    Arc::new(RenderImage::new(vec![image::Frame::new(bgra)]))
}

struct PreparedView {
    card: Payload,
    transform: Transform,
    texture: Option<Arc<RenderImage>>,
    info: String,
}
impl PreparedView {
    fn new(card: Payload, transform: Transform) -> Self {
        let texture = card.image().map(|base| texture(base, transform, &[]));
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
        Self {
            card,
            transform,
            texture,
            info,
        }
    }
}

fn prepare(
    cx: &mut App,
    encoding: Option<Rc<Encoding>>,
    load: impl FnOnce() -> anyhow::Result<(Payload, Transform)> + Send + 'static,
) {
    // Repeated Ctrl+3 opens in stack order even for a mix of disk and RAM.
    in_order(
        cx,
        |s| &mut s.pins.opening,
        async move |cx| {
            let worker = cx.update(|cx| {
                background(cx, None, async move {
                    load().map(|(card, transform)| PreparedView::new(card, transform))
                })
            });
            let result = worker.await;
            cx.update(|cx| {
                if !cx.has_global::<Desktop>() {
                    return;
                }
                match result {
                    Ok(view) => present(cx, view, encoding),
                    Err(e) => toast::show(cx, e.to_string()),
                }
            });
        },
    );
}

fn present(cx: &mut App, view: PreparedView, encoding: Option<Rc<Encoding>>) {
    let PreparedView {
        card,
        mut transform,
        texture,
        info,
    } = view;
    let r = if card.image().is_some() {
        card.bounds(transform, false, 1.)
    } else {
        placement::opening_bounds(&card, transform, &capture::monitors())
    };
    transform.position = r.start();
    open(popup_opts(r, true, true), cx, move |window, cx| {
        let hwnd = win::hwnd(window);
        window.set_window_title("PinPix Pin");
        if let Err(e) = win::popup(hwnd, r, true, false) {
            log::warn!("pin placement: {e}");
        }
        let _ = win::opacity(hwnd, (transform.opacity * 255.).round() as _, false);
        if let Err(e) = win::pin_shadow(hwnd) {
            log::debug!("pin shadow unavailable: {e}");
        }
        let handle = window.window_handle();
        edit(cx).pins.live.push(Live {
            window: handle,
            through: false,
        });
        panel::refresh_home(cx);
        cx.new(|cx: &mut Context<Pin>| {
            let focus = cx.focus_handle();
            focus.focus(window, cx);
            cx.observe_window_bounds(window, |this, w, cx| {
                if let Ok(bounds) = win::client(win::hwnd(w))
                    && !bounds.empty()
                {
                    this.transform.position = bounds.start();
                    if this.card.image().is_some() {
                        this.resize(bounds, w, cx);
                    }
                    this.sync_bar(w, cx);
                }
            })
            .detach();
            cx.on_release(move |this, cx| {
                this.ocr_stop.cancel();
                if let Some(stop) = this.render_stop.take() {
                    stop.cancel();
                }
                let bar = this.bar.take();
                cx.defer(move |cx| close(bar, cx));
                if let Some(texture) = this.texture.take() {
                    cx.drop_image(texture, None)
                }
                if !cx.has_global::<Desktop>() {
                    return;
                }
                edit(cx).pins.live.retain(|e| e.window != this.handle);
                snapshots::save(cx, this.card.clone(), this.transform, encoding);
                panel::refresh_home(cx);
            })
            .detach();
            let ocr_stop = pinpix::task::Cancel::default();
            if state(cx).system_integration
                && let Some(source) = card.image()
            {
                listen(cx, source, ocr_stop.clone());
            }
            Pin {
                card,
                ocr_stop,
                info,
                focus,
                handle,
                texture,
                render_stop: None,
                revision: 0,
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
                hovered: false,
                hover_word: false,
                hud: None,
                hud_id: 0,
                bar: None,
                bar_opening: false,
                drag_start: None,
                clicked: false,
            }
        })
    })
}
struct Pin {
    ocr_stop: pinpix::task::Cancel,
    card: Payload,
    info: String,
    focus: FocusHandle,
    handle: AnyWindowHandle,
    texture: Option<Arc<RenderImage>>,
    render_stop: Option<Cancel>,
    revision: u64,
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
    hovered: bool,
    hover_word: bool,
    hud: Option<String>,
    hud_id: u64,
    bar: Option<AnyWindowHandle>,
    bar_opening: bool,
    drag_start: Option<PinPress>,
    clicked: bool,
}
#[derive(Clone, Copy)]
struct PinPress {
    origin: Point<Pixels>,
    second: bool,
}
impl PinPress {
    fn moved(self, to: Point<Pixels>) -> bool {
        (self.origin.x - to.x).abs() > px(1.) || (self.origin.y - to.y).abs() > px(1.)
    }
}
fn size_of_view(w: &Window) -> Pos {
    let size = w.viewport_size();
    pos(f32::from(size.width) as f64, f32::from(size.height) as f64)
}
impl Pin {
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.revision += 1;
        if let Some(stop) = &self.render_stop {
            stop.cancel();
            return;
        }
        self.render_latest(cx);
    }
    // Allow one compositor per pin. Coalesce changes while it is running
    // and never display an older transform over a newer edit.
    fn render_latest(&mut self, cx: &mut Context<Self>) {
        let Some(base) = self.card.image() else {
            return;
        };
        let base = Arc::downgrade(base);
        let revision = self.revision;
        let transform = self.transform;
        let marks = self.marks.clone();
        let stop = Cancel::default();
        self.render_stop = Some(stop.clone());
        let job = background(cx, Some(stop.clone()), async move {
            if stop.stopped() {
                return None;
            }
            let base = base.upgrade()?;
            let image = texture(&base, transform, &marks);
            (!stop.stopped()).then_some(image)
        });
        cx.spawn(async move |weak, cx| {
            let result = job.await;
            let _ = weak.update(cx, move |this, cx| {
                this.render_stop = None;
                if !cx.has_global::<Desktop>() {
                    return;
                }
                if revision != this.revision {
                    this.render_latest(cx);
                } else if let Some(image) = result {
                    if let Some(old) = this.texture.replace(image) {
                        cx.drop_image(old, None);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn bounds(&self, w: &Window) -> Rect {
        self.card
            .bounds(self.transform, self.small, w.scale_factor())
    }
    fn resize(&mut self, current: Rect, w: &mut Window, cx: &mut Context<Self>) {
        let target = self.bounds(w);
        if current == target || self.resizing {
            return;
        }
        self.resizing = true;
        let result = win::move_top(win::hwnd(w), target);
        self.resizing = false;
        if let Err(e) = result {
            log::warn!("pin resize: {e}");
            return;
        }
        // SetWindowPos sends WM_SIZE while this window is borrowed by GPUI.
        // Re-read the latest platform size once the event handler has returned.
        w.defer(cx, |w, cx| {
            if w.viewport_size() != w.bounds().size {
                w.bounds_changed(cx);
            }
        });
    }
    fn apply(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let h = win::hwnd(w);
        if let Ok(r) = win::client(h) {
            self.transform.position = r.start();
            self.resize(r, w, cx);
        }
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
        // GPUI counts presses, including native non-client presses. Require a
        // completed click on this pin before a second press can close it.
        let clicked = std::mem::take(&mut self.clicked);
        self.drag_start = None;
        if matches!(self.card, Payload::Text(_))
            && !self.small
            && !e.modifiers.alt
            && gpui_base::TextSelection::is_selectable_at(e.position, w, cx)
        {
            return;
        }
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
        self.drag_start = Some(PinPress {
            origin: e.position,
            second: clicked && e.click_count >= 2,
        });
    }
    fn motion(&mut self, e: &MouseMoveEvent, w: &mut Window, cx: &mut Context<Self>) {
        let p = self.point(e.position, w);
        if e.pressed_button == Some(MouseButton::Left) {
            if let Some(press) = self.drag_start {
                if press.moved(e.position) {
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
        if let Some(press) = self.drag_start.take()
            && !press.moved(e.position)
            && !self.annotating
            && Bounds::new(Point::default(), w.viewport_size()).contains(&e.position)
        {
            if press.second {
                w.remove_window();
                return;
            }
            self.clicked = true;
        }
        if let Some(from) = self.selecting.take() {
            self.words.select(from, self.point(e.position, w));
            self.sync_bar(w, cx);
        }
        if let Some(a) = self.draft.take() {
            self.marks.push(a);
            self.refresh(cx);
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
        after(cx, 900, move |cx| {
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

fn listen(cx: &mut Context<Pin>, source: &Arc<RgbaImage>, stop: pinpix::task::Cancel) {
    let source = Arc::downgrade(source);
    let (service, engine) = recognition::selected(cx);
    let worker = background(cx, Some(stop.clone()), async move {
        let img = source.upgrade()?;
        let result = service.for_pin(engine, &img, &stop).ok()?;
        (!stop.stopped()).then(|| pinpix::pin::characters(&result.words))
    });
    cx.spawn(async move |weak, cx| {
        if let Some(chars) = worker.await {
            let _ = weak.update(cx, move |this, cx| {
                if !this.ocr_stop.stopped() {
                    this.words.chars = chars;
                    cx.notify()
                }
            });
        }
    })
    .detach()
}

#[cfg(all(test, feature = "winrt-test"))]
mod native_words {
    use super::*;
    use std::prelude::v1::test;
    #[test]
    fn pin_words_before_after_ocr_and_transforms() {
        probe::run(async |cx| {
            cx.update(|cx| {
                open_card(
                    cx,
                    Payload::Image {
                        base: Arc::new(probe::printed()),
                        original: None,
                    },
                )
            });
            probe::until(cx, |cx| state(cx).pins.stats() == (1, 0)).await;
            let (h, view) = cx.update(|cx| {
                let h = state(cx).pins.live[0].window;
                let v = h
                    .update(cx, |root, _, _| root.downcast::<Pin>().ok().unwrap())
                    .unwrap();
                v.update(cx, |this, cx| {
                    assert!(this.words.at(pos(100., 60.)).is_none());
                    listen(cx, this.card.image().unwrap(), this.ocr_stop.clone())
                });
                (h, v)
            });
            probe::until(cx, |cx| !view.read(cx).words.chars.is_empty()).await;
            let stop = cx.update(|cx| {
                let stop = view.read(cx).ocr_stop.clone();
                h.update(cx, |_, w, cx| {
                    view.update(cx, |this, cx| {
                        let all = this
                            .words
                            .chars
                            .iter()
                            .map(|c| c.text.as_str())
                            .collect::<String>();
                        assert_eq!(all, "截图测试2026PinPix12345");
                        for a in [Action::Flip, Action::Rotate, Action::Gray] {
                            this.action(a, w, cx)
                        }
                        let c = this.words.chars[0].rect.center();
                        let at = this.transform.to_view(
                            pos(c.x as f64, c.y as f64),
                            (560, 200),
                            size_of_view(w),
                        );
                        let position = point(px(at.x as f32), px(at.y as f32));
                        this.motion(
                            &MouseMoveEvent {
                                position,
                                pressed_button: None,
                                modifiers: Modifiers::default(),
                            },
                            w,
                            cx,
                        );
                        assert!(this.hover_word);
                        this.down(
                            &MouseDownEvent {
                                position,
                                button: MouseButton::Left,
                                modifiers: Modifiers::default(),
                                click_count: 2,
                                first_mouse: false,
                            },
                            w,
                            cx,
                        );
                        assert_eq!(this.words.text().replace(' ', ""), "截图测试2026");
                        this.action(Action::Escape, w, cx);
                        assert!(this.words.selected.is_empty());
                        this.motion(
                            &MouseMoveEvent {
                                position,
                                pressed_button: None,
                                modifiers: Modifiers {
                                    alt: true,
                                    ..Default::default()
                                },
                            },
                            w,
                            cx,
                        );
                        assert!(!this.hover_word);
                        this.action(Action::Close, w, cx);
                    })
                })
                .unwrap();
                stop
            });
            drop(view);
            probe::until(cx, |cx| state(cx).pins.stats().0 == 0 && stop.stopped()).await;
        })
    }
}

#[cfg(test)]
mod gestures;
