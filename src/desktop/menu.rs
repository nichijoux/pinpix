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
    pub fn line() -> Self {
        Self {
            label: String::new(),
            hint: String::new(),
            icon: "",
            action: None,
            danger: false,
            enabled: false,
        }
    }
}
pub(super) fn tray(cx: &mut App) {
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
        Item::new(t(cx, "tray.restore_pin"), "history", pins::restore)
            .hint(&s.settings.hotkeys.restore_pin),
    ];
    let (count, through) = s.pins.stats();
    if through != 0 {
        items.push(Item::new(
            lang(cx).format("tray.disable_passthrough", &[&through]),
            "ghost",
            pins::recover,
        ));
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
        Item::line(),
        Item::new(t(cx, "tray.qrcode"), "qr-code", recognition::generator),
        Item::new(t(cx, "tray.open_panel"), "layout-grid", |cx| {
            panel::show(cx, 0)
        }),
        Item::new(t(cx, "tray.preferences"), "settings", |cx| {
            panel::show(cx, 1)
        }),
        Item::new(
            s.updates.tray_label(s.lang),
            if s.updates.newer {
                "download"
            } else {
                "refresh-cw"
            },
            updates::from_tray,
        ),
        Item::line(),
        Item::new(t(cx, "tray.quit"), "power", |cx| cx.quit()).danger(),
    ]);
    show(cx, capture::cursor(), items);
}

struct Menu {
    scroll: ScrollHandle,
    focus: FocusHandle,
    items: Vec<Item>,
    selected: Option<usize>,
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
    let Some(m) = capture::at(pos) else { return };
    let h = items
        .iter()
        .map(|i| if i.action.is_none() { 9 } else { 31 })
        .sum::<i32>()
        + 14;
    let r = Rect::xywh(
        pos.x,
        pos.y,
        (260. * m.scale).round() as _,
        (h as f32 * m.scale).ceil() as _,
    )
    .fit(m.work);
    open(popup_opts(r, true, false), cx, move |w, cx| {
        let h = win::hwnd(w);
        let _ = win::popup(h, r, true, true);
        win::foreground(h);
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
            .bg(p.surface)
            .p(px(6.))
            .text_color(p.text)
            .text_size(px(13.))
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
                    .h(px(31.))
                    .flex_shrink_0()
                    .when(self.selected == Some(i), |v| v.bg(p.hover))
                    .when(item.enabled, |v| {
                        v.cursor_pointer()
                            .on_hover(cx.listener(move |this, hover: &bool, _, cx| {
                                if *hover {
                                    this.selected = Some(i);
                                    cx.notify()
                                }
                            }))
                            .on_click(
                                cx.listener(move |this, _, w, cx| choose(w, cx, &this.items[i])),
                            )
                    })
                    .child(icon(item.icon, fg, 15.))
                    .child(div().flex_1().truncate().child(item.label.clone()))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(p.muted)
                            .child(item.hint.clone()),
                    ),
            );
        }
        root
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
