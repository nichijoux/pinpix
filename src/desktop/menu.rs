use super::{kit::*, *};
use pinpix::geometry::{Pt, Rect};
use std::rc::Rc;

type Callback = Rc<dyn Fn(&mut App)>;
pub(super) struct Item {
    label: String,
    hint: String,
    icon: &'static str,
    action: Option<Callback>,
    danger: bool,
    enabled: bool,
    checked: bool,
}
impl Item {
    pub fn new(
        label: impl Into<String>,
        icon: &'static str,
        action: impl Fn(&mut App) + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            hint: String::new(),
            icon,
            action: Some(Rc::new(action)),
            danger: false,
            enabled: true,
            checked: false,
        }
    }
    pub fn hint(mut self, value: &str) -> Self {
        self.hint = value.into();
        self
    }
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
    pub fn enabled(mut self, value: bool) -> Self {
        self.enabled = value;
        self
    }
    pub fn checked(mut self, value: bool) -> Self {
        self.checked = value;
        self
    }
    pub fn line() -> Self {
        Self {
            label: String::new(),
            hint: String::new(),
            icon: "",
            action: None,
            danger: false,
            enabled: false,
            checked: false,
        }
    }
}
pub(super) fn tray(cx: &mut App) {
    present(cx, capture::cursor(), tray_items(cx), Kind::Tray)
}
fn tray_items(cx: &App) -> Vec<Item> {
    let s = state(cx);
    let mut items = vec![
        Item::new(t(cx, "tray.capture"), "scan", overlay::start).hint(&s.settings.hotkeys.capture),
        Item::new(t(cx, "tray.scroll"), "arrow-down-to-line", scroll::select)
            .hint(&s.settings.hotkeys.scroll),
        Item::new(t(cx, "tray.record"), "video", recording::select)
            .hint(&s.settings.hotkeys.record),
        Item::new(t(cx, "tray.fullscreen"), "monitor", fullscreen)
            .hint(&s.settings.hotkeys.fullscreen),
        Item::new(
            lang(cx).format("tray.delay", &[&s.settings.delay_seconds]),
            "timer",
            overlay::countdown,
        )
        .hint(&s.settings.hotkeys.delay_capture),
        Item::line(),
        Item::new(t(cx, "tray.pin_clipboard"), "pin", pins::clipboard_pin)
            .hint(&s.settings.hotkeys.pin_clipboard),
        Item::new(t(cx, "tray.restore_pin"), "rotate-ccw-clock", pins::restore)
            .hint(&s.settings.hotkeys.restore_pin),
    ];
    let (count, through) = s.pins.stats();
    if through != 0 {
        items.push(
            Item::new(
                lang(cx).format("tray.disable_passthrough", &[&through]),
                "ghost",
                pins::recover,
            )
            .checked(true),
        );
    }
    if count != 0 {
        items.push(
            Item::new(
                lang(cx).format("tray.close_all_pins", &[&count]),
                "x",
                pins::close_all,
            )
            .danger(),
        );
    }
    items.extend([
        Item::new(t(cx, "tray.qrcode"), "qr-code", recognition::generator),
        Item::line(),
        Item::new(t(cx, "tray.open_panel"), "layout-grid", |cx| {
            panel::show(cx, 0)
        }),
        Item::new(t(cx, "tray.preferences"), "settings", |cx| {
            panel::show(cx, 1)
        }),
        Item::new(
            s.updates.tray_label(s.lang),
            if s.updates.available() {
                "download"
            } else {
                "refresh-cw"
            },
            updates::from_tray,
        ),
        Item::line(),
        Item::new(t(cx, "tray.quit"), "power", |cx| cx.quit()).danger(),
    ]);
    items
}

#[derive(Default)]
pub(super) struct Open {
    window: Option<AnyWindowHandle>,
    owner: Option<WindowId>,
    generation: u64,
}
pub(super) fn closed(cx: &mut App, id: WindowId) {
    let popup = &mut edit(cx).menu;
    if popup.window.is_some_and(|h| h.window_id() == id) {
        popup.window = None;
        popup.owner = None;
    } else if popup.owner == Some(id) {
        popup.generation += 1;
        popup.owner = None;
        let window = popup.window.take();
        cx.defer(move |cx| close(window, cx));
    }
}
enum Kind {
    Tray,
    Pin(WindowId),
    Options,
}
const SHADOW_PAD: f32 = 14.;
struct Menu {
    scroll: ScrollHandle,
    focus: FocusHandle,
    items: Vec<Item>,
    selected: Option<usize>,
    row: f32,
}
fn next(items: &[Item], selected: Option<usize>, up: bool) -> Option<usize> {
    let n = items.len();
    if n == 0 {
        return None;
    }
    let from = selected.unwrap_or(if up { 0 } else { n - 1 });
    (1..=n)
        .map(|i| {
            if up {
                (from + n - i) % n
            } else {
                (from + i) % n
            }
        })
        .find(|i| items[*i].enabled)
}
fn choose(w: &mut Window, cx: &mut App, item: &Item) {
    if item.enabled
        && let Some(cb) = item.action.clone()
    {
        w.remove_window();
        cx.defer(move |cx| cb(cx));
    }
}
pub(super) fn show(cx: &mut App, pos: Pt, items: Vec<Item>) {
    present(cx, pos, items, Kind::Options)
}
pub(super) fn pin(cx: &mut App, owner: AnyWindowHandle, items: Vec<Item>) {
    present(cx, capture::cursor(), items, Kind::Pin(owner.window_id()))
}
fn place(cursor: Pt, work: Rect, scale: f32, w: f32, h: f32, pad: f32) -> Rect {
    let scale = if scale > 0. { scale as f64 } else { 1. };
    let physical = |n: f32| (n as f64 * scale).round() as i32;
    let (w, h) = (physical(w).max(1), physical(h).max(1));
    let mut card = Rect::xywh(cursor.x, cursor.y, w, h);
    if !work.empty() {
        let x = if card.r > work.r {
            cursor.x - w
        } else {
            cursor.x
        };
        let y = if card.b > work.b {
            cursor.y - h
        } else {
            cursor.y
        };
        card = Rect::xywh(x, y, w, h).fit(work);
    }
    card.grow(physical(pad).max(0))
}
fn present(cx: &mut App, pos: Pt, items: Vec<Item>, kind: Kind) {
    let Some(m) = capture::at(pos) else { return };
    let mut work = if m.work.empty() { m.bounds } else { m.work };
    let (w, row, owner) = match kind {
        Kind::Tray => {
            let area = work.grow(-((8. * m.scale).round() as i32));
            if !area.empty() {
                work = area;
            }
            (228., 28, None)
        }
        Kind::Pin(id) => (216., 28, Some(id)),
        Kind::Options => (260., 31, None),
    };
    let h = items
        .iter()
        .map(|i| if i.action.is_none() { 9 } else { row })
        .sum::<i32>()
        + 12;
    let r = place(pos, work, m.scale, w, h as f32, SHADOW_PAD);
    let popup = &mut edit(cx).menu;
    let last = popup.window.take();
    popup.owner = owner;
    popup.generation += 1;
    let generation = popup.generation;
    close(last, cx);
    open(popup_opts(r, true, true), cx, move |w, cx| {
        let live = cx.has_global::<Desktop>() && state(cx).menu.generation == generation;
        let h = win::hwnd(w);
        if live {
            edit(cx).menu.window = Some(w.window_handle());
            w.set_window_title("PinPix Menu");
            let _ = win::popup(h, r, true, true);
            win::foreground(h);
        } else {
            w.remove_window();
        }
        cx.new(|cx| {
            let focus = cx.focus_handle();
            focus.focus(w, cx);
            cx.observe_window_activation(w, |_, w, _| {
                if !w.is_window_active() {
                    w.remove_window()
                }
            })
            .detach();
            Menu {
                scroll: ScrollHandle::new(),
                focus,
                items,
                row: row as f32,
                selected: None,
            }
        })
    });
}
impl Render for Menu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let mut root = col()
            .id("menu")
            .track_focus(&self.focus)
            .size_full()
            .bg(p.toolbar)
            .border_1()
            .border_color(p.toolbar_line)
            .p(px(5.))
            .shadow_lg()
            .rounded(px(16.))
            .on_mouse_down_out(|_, w, _| w.remove_window())
            .text_color(p.text)
            .text_size(px(12.))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, w, cx| {
                match e.keystroke.key.as_str() {
                    "escape" => w.remove_window(),
                    "home" | "end" => {
                        this.selected = next(&this.items, None, e.keystroke.key == "end");
                        if let Some(i) = this.selected {
                            this.scroll.scroll_to_item(i);
                        }
                        cx.notify();
                    }
                    "up" | "down" => {
                        this.selected = next(&this.items, this.selected, e.keystroke.key == "up");
                        if let Some(i) = this.selected {
                            this.scroll.scroll_to_item(i);
                        }
                        cx.notify();
                    }
                    "enter" | "space" => {
                        if let Some(i) = this.selected {
                            choose(w, cx, &this.items[i])
                        }
                    }
                    _ => return,
                }
                cx.stop_propagation();
            }));
        for (i, item) in self.items.iter().enumerate() {
            if item.action.is_none() {
                root = root.child(div().my(px(4.)).h(px(1.)).bg(p.line).flex_shrink_0());
                continue;
            }
            let fg = if !item.enabled {
                p.muted
            } else if item.danger {
                p.danger
            } else {
                p.text
            };
            root = root.child(
                row()
                    .id(("option", i))
                    .role(Role::MenuItem)
                    .aria_label(item.label.clone())
                    .text_color(fg)
                    .rounded(px(7.))
                    .px(px(8.))
                    .gap(px(9.))
                    .h(px(self.row))
                    .flex_shrink_0()
                    .when(self.selected == Some(i), |v| v.bg(p.toolbar_hover))
                    .when(item.enabled, |v| {
                        v.cursor_pointer()
                            .on_mouse_move(cx.listener(move |this, _: &MouseMoveEvent, _, cx| {
                                if this.selected != Some(i) {
                                    this.selected = Some(i);
                                    cx.notify()
                                }
                            }))
                            .on_click(
                                cx.listener(move |this, _, w, cx| choose(w, cx, &this.items[i])),
                            )
                    })
                    .child(icon(
                        item.icon,
                        if item.checked { p.accent } else { fg },
                        13.5,
                    ))
                    .child(div().flex_1().truncate().child(item.label.clone()))
                    .when(item.checked, |v| {
                        v.font_weight(FontWeight::MEDIUM)
                            .child(icon("check", p.accent, 12.))
                    })
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(p.muted)
                            .child(item.hint.clone()),
                    ),
            );
        }
        div().size_full().p(px(SHADOW_PAD)).child(popover(
            "menu-enter",
            div().size_full().child(root),
            -4.,
        ))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;
    #[test]
    fn keyboard_wrap_and_skip() {
        let items = [
            Item::line(),
            Item::new("a", "", |_| {}),
            Item::new("b", "", |_| {}).enabled(false),
            Item::line(),
            Item::new("c", "", |_| {}),
        ];
        assert_eq!(next(&items, None, false), Some(1));
        assert_eq!(next(&items, None, true), Some(4));
        assert_eq!(next(&items, Some(1), true), Some(4));
        assert_eq!(next(&items, Some(4), false), Some(1));
        assert_eq!(next(&items[2..4], None, true), None);
    }
}

#[cfg(test)]
mod checks;
