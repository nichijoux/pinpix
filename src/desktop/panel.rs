use super::{kit::*, *};
use gpui_component::{
    Root,
    input::{Input, InputState},
};
#[cfg(test)]
mod checks;
mod preferences;
mod shortcuts;
use pinpix::geometry::Rect;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs};

const KEY: &str = "pinpix.main.panel";
#[derive(Default, Serialize, Deserialize, Clone, Copy)]
#[serde(default, rename_all = "camelCase")]
struct Placement {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    maximized: bool,
    full_screen: bool,
    pixel_x: i32,
    pixel_y: i32,
    pixel_width: i32,
    pixel_height: i32,
}
impl Placement {
    fn file(cx: &App) -> PathBuf {
        state(cx).paths.root.join("window-state.json")
    }
    fn all(cx: &App) -> serde_json::Map<String, serde_json::Value> {
        fs::read(Self::file(cx))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    fn load(cx: &App) -> Self {
        Self::all(cx)
            .remove(KEY)
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default()
    }
    fn record(&mut self, w: &Window) {
        self.maximized = w.is_maximized();
        self.full_screen = w.is_fullscreen();
        if self.maximized || self.full_screen {
            return;
        }
        let Ok(r) = win::outer(win::hwnd(w)) else {
            return;
        };
        if r.empty() || r.l <= -32000 {
            return;
        }
        let logical = |v: i32| (v as f32 / w.scale_factor()).round() as i32;
        *self = Self {
            x: logical(r.l),
            y: logical(r.t),
            width: logical(r.w()),
            height: logical(r.h()),
            pixel_x: r.l,
            pixel_y: r.t,
            pixel_width: r.w(),
            pixel_height: r.h(),
            ..Default::default()
        };
    }
    fn save(&self, cx: &App) {
        if self.width <= 0 || self.height <= 0 {
            return;
        }
        let mut all = Self::all(cx);
        all.insert(KEY.into(), serde_json::to_value(self).unwrap());
        if pinpix::storage::save(&Self::file(cx), &serde_json::to_vec_pretty(&all).unwrap())
            .is_err()
        {
            log::warn!("window position not saved")
        }
    }
    fn restore(self, monitors: &[capture::Monitor]) -> Option<Rect> {
        if self.width <= 0 || self.height <= 0 {
            return None;
        }
        let primary = monitors
            .iter()
            .find(|m| m.primary)
            .or_else(|| monitors.first())?;
        let px = |v: i32| (v as f32 * primary.scale).round() as i32;
        let physical = Rect::xywh(
            self.pixel_x,
            self.pixel_y,
            self.pixel_width,
            self.pixel_height,
        );
        let w = px(self.width.max(760));
        let h = px(self.height.max(500));
        let proposed = if !physical.empty() {
            physical
        } else if monitors.iter().all(|m| m.scale == primary.scale) {
            Rect::xywh(px(self.x), px(self.y), w, h)
        } else {
            Rect::default()
        };
        if monitors
            .iter()
            .any(|m| proposed.intersect(m.work).w() >= 32 && proposed.intersect(m.work).h() >= 32)
        {
            return Some(proposed);
        }
        let mid = primary.work.center();
        Some(Rect::xywh(mid.x - w / 2, mid.y - h / 2, w, h).fit(primary.work))
    }
}

pub(super) fn save_placement(cx: &mut App) {
    if let Some(h) = state(cx).panel {
        let _ = h.update(cx, |root, w, cx| {
            let Ok(root) = root.downcast::<Root>() else {
                return;
            };
            let Ok(panel) = root.read(cx).view().clone().downcast::<Panel>() else {
                return;
            };
            let mut pos = panel.read(cx).placement;
            pos.record(w);
            pos.save(cx);
        });
    }
}
pub(super) fn show(cx: &mut App, tab: usize) {
    edit(cx).tab = tab;
    if let Some(h) = state(cx).panel
        && h.update(cx, |_, w, cx| {
            win::foreground(win::hwnd(w));
            w.activate_window();
            cx.refresh_windows();
        })
        .is_ok()
    {
        return;
    }
    if state(cx).opening {
        return;
    }
    edit(cx).opening = true;
    let saved = Placement::load(cx);
    let target = saved.restore(&capture::monitors());
    let bounds = Bounds::centered(None, size(px(900.), px(600.)), cx);
    let opts = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(760.), px(500.))),
        titlebar: None,
        app_id: Some(pinpix::ID.into()),
        ..Default::default()
    };
    open(opts, cx, move |w, cx| {
        edit(cx).opening = false;
        edit(cx).panel = Some(w.window_handle());
        w.set_window_title("PinPix");
        if let Some(r) = target {
            use windows::Win32::UI::WindowsAndMessaging::*;
            unsafe {
                let _ = SetWindowPos(win::hwnd(w), None, r.l, r.t, r.w(), r.h(), SWP_NOZORDER);
            }
        }
        let panel = cx.new(|cx| {
            cx.observe_global_in::<Desktop>(w, |this: &mut Panel, w, cx| {
                if cx.has_global::<Desktop>() && state(cx).tab != this.tab {
                    this.stop_recording(cx);
                    this.tab = state(cx).tab;
                    this.mount_inputs(this.tab, w, cx);
                    cx.notify();
                    sync_targets(w, cx)
                }
            })
            .detach();
            cx.observe_window_bounds(w, |this: &mut Panel, w, _| this.placement.record(w))
                .detach();
            cx.on_release(|this: &mut Panel, cx| {
                for (_, image) in this.thumbs.drain() {
                    cx.drop_image(image, None);
                }
                if cx.has_global::<Desktop>() {
                    this.placement.save(cx);
                    this.stop_recording(cx);
                }
            })
            .detach();
            cx.observe_window_appearance(w, |_, _, cx| {
                if state(cx).settings.theme == "system" {
                    apply_theme(cx)
                }
            })
            .detach();
            let mut placement = saved;
            placement.record(w);
            Panel {
                placement,
                thumbs: HashMap::new(),
                drag_start: None,
                inputs: HashMap::new(),
                input_profile: String::new(),
                tab: state(cx).tab,
                recorder: None,
                focus: cx.focus_handle(),
            }
        });
        if saved.full_screen {
            w.toggle_fullscreen();
        } else if saved.maximized {
            w.zoom_window();
        }
        win::foreground(win::hwnd(w));
        cx.new(|cx| Root::new(panel, w, cx))
    })
}

struct Panel {
    drag_start: Option<(u64, Point<Pixels>)>,
    placement: Placement,
    inputs: HashMap<&'static str, Entity<InputState>>,
    input_profile: String,
    tab: usize,
    recorder: Option<shortcuts::Recording>,
    focus: FocusHandle,
    thumbs: HashMap<u64, Arc<RenderImage>>,
}
impl Panel {
    fn home(&mut self, p: Palette, cx: &mut Context<Self>) -> Div {
        let s = state(cx);
        let history = s.history.entries().clone();
        let l = lang(cx);
        let mut capture = col().gap(px(11.));
        let commands = [
            (0, "scan", l.t("home.capture_rect")),
            (3, "arrow-down-to-line", l.t("home.capture_scroll")),
            (4, "video", l.t("home.capture_record")),
            (1, "pin", l.t("home.pin_clipboard")),
        ];
        for pair in commands.chunks(2) {
            let mut cards = row().gap(px(12.));
            for (i, ico, title) in pair.iter().cloned() {
                let shortcut = s.settings.hotkeys.entries()[i].to_string();
                cards = cards.child(
                    row()
                        .id(("capture", i))
                        .role(Role::Button)
                        .tab_stop(true)
                        .aria_label(title.clone())
                        .cursor_pointer()
                        .bg(p.surface)
                        .rounded(px(18.))
                        .p(px(18.))
                        .gap(px(14.))
                        .flex_1()
                        .hover(move |e| e.bg(p.soft))
                        .active(|e| e.opacity(0.78))
                        .child(
                            row()
                                .size(px(42.))
                                .justify_center()
                                .rounded_full()
                                .bg(p.soft)
                                .child(icon(ico, p.accent, 22.)),
                        )
                        .child(
                            col()
                                .flex_1()
                                .gap(px(5.))
                                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                                .child(
                                    div().text_color(p.muted).text_size(px(12.)).child(shortcut),
                                ),
                        )
                        .on_click(move |_, w, cx| launch(i, w, cx)),
                );
            }
            capture = capture.child(cards);
        }
        let mut utilities = row().bg(p.surface).rounded(px(14.)).p(px(6.)).gap(px(3.));
        for (i, ico, title) in [
            (5, "monitor", l.t("home.fullscreen")),
            (
                6,
                "timer",
                l.format("home.delay_capture", &[&s.settings.delay_seconds]),
            ),
            (2, "history", l.t("home.restore_pin")),
        ] {
            let hint = s.settings.hotkeys.entries()[i].to_owned();
            utilities = utilities.child(
                row()
                    .id(("utility", i))
                    .role(Role::Button)
                    .aria_label(title.clone())
                    .tab_stop(true)
                    .cursor_pointer()
                    .flex_1()
                    .gap(px(6.))
                    .h(px(39.))
                    .justify_center()
                    .rounded(px(9.))
                    .hover(move |d| d.bg(p.hover))
                    .text_size(px(13.))
                    .child(icon(ico, p.sub, 15.))
                    .child(title)
                    .tooltip(move |w, cx| {
                        gpui_component::tooltip::Tooltip::new(hint.clone()).build(w, cx)
                    })
                    .on_click(move |_, w, cx| launch(i, w, cx)),
            );
        }
        capture = capture.child(
            utilities.child(
                button("qr", l.t("home.qrcode_tool"), p, false)
                    .child(icon("qr-code", p.sub, 15.))
                    .on_click(|_, _, cx| recognition::generator(cx)),
            ),
        );
        let (count, through) = s.pins.stats();
        if count > 0 {
            capture = capture.child(
                row()
                    .bg(p.surface)
                    .rounded(px(14.))
                    .p(px(11.))
                    .gap(px(8.))
                    .text_size(px(12.))
                    .child(icon("pin", p.accent, 16.))
                    .child(
                        div()
                            .flex_1()
                            .child(l.format("home.active_pins", &[&count])),
                    )
                    .when(through > 0, |el| {
                        el.child(
                            div()
                                .text_color(p.danger)
                                .child(l.format("home.passthrough_badge", &[&through])),
                        )
                        .child(
                            button("recover", l.t("home.disable_passthrough"), p, true)
                                .on_click(|_, _, cx| pins::recover(cx)),
                        )
                    })
                    .child(
                        button("close-all", l.t("home.close_all_pins"), p, false)
                            .text_color(p.danger)
                            .on_click(|_, _, cx| pins::close_all(cx)),
                    ),
            );
        }
        for (_, image) in self
            .thumbs
            .extract_if(|id, _| !history.iter().any(|e| e.id == *id))
        {
            cx.defer(move |cx| cx.drop_image(image, None));
        }
        let mut list = col().gap(px(12.)).child(capture).child(
            row()
                .justify_between()
                .mt(px(12.))
                .child(lang(cx).format("home.recent_captures", &[&history.len()]))
                .when(!history.is_empty(), |d| {
                    d.child(
                        button("clear", t(cx, "home.clear"), p, false).on_click(|_, _, cx| {
                            edit(cx).history.clear();
                            cx.refresh_windows()
                        }),
                    )
                }),
        );
        for e in history {
            let thumb = self
                .thumbs
                .entry(e.id)
                .or_insert_with(|| render_image((*e.thumb).clone()))
                .clone();
            let id = e.id;
            let export = e.clone();
            let pin = e.clone();
            let drag = e.clone();
            let ocr = e.clone();
            let scan = e.clone();
            list = list.child(
                row()
                    .gap(px(12.))
                    .bg(p.surface)
                    .p(px(12.))
                    .rounded(px(16.))
                    .child(
                        div()
                            .id(("thumb", id))
                            .role(Role::Button)
                            .aria_label(l.format("home.pin_item_label", &[&e.title]))
                            .tab_stop(true)
                            .cursor_pointer()
                            .w(px(128.))
                            .h(px(72.))
                            .rounded(px(9.))
                            .overflow_hidden()
                            .bg(p.bg)
                            .child(img(thumb).size_full().object_fit(ObjectFit::Contain))
                            .tooltip(move |w, cx| {
                                gpui_component::tooltip::Tooltip::new(t(cx, "home.click_to_pin"))
                                    .build(w, cx)
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, ev: &MouseDownEvent, _, _| {
                                    this.drag_start = Some((id, ev.position))
                                }),
                            )
                            .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                                if ev.pressed_button != Some(MouseButton::Left) {
                                    this.drag_start = None;
                                    return;
                                }
                                if let Some((key, start)) = this.drag_start
                                    && key == id
                                    && ((ev.position.x - start.x).abs() > px(4.)
                                        || (ev.position.y - start.y).abs() > px(4.))
                                {
                                    this.drag_start = None;
                                    if state(cx).system_integration {
                                        pinpix::native::drag::enqueue(
                                            state(cx).host.hwnd,
                                            drag.clone(),
                                        )
                                    }
                                }
                            }))
                            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                                if this.drag_start.take().is_some()
                                    || matches!(ev, ClickEvent::Keyboard(_))
                                {
                                    pins::from_history(cx, &pin)
                                }
                            })),
                    )
                    .child(col().flex_1().gap(px(4.)).child(e.title.clone()).child(
                        div().text_color(p.muted).text_size(px(12.)).child(format!(
                            "{} × {}     {}",
                            e.size.0,
                            e.size.1,
                            e.time.format("%H:%M:%S")
                        )),
                    ))
                    .child(
                        icon_button(("ocr", id), "scan-text", t(cx, "home.ocr"), p, false)
                            .on_click(move |_, _, cx| {
                                if let Ok(image) = ocr.decode() {
                                    recognition::ocr(cx, Arc::new(image))
                                }
                            }),
                    )
                    .child(
                        icon_button(
                            ("scan", id),
                            "scan-qr-code",
                            t(cx, "home.scan_qrcode"),
                            p,
                            false,
                        )
                        .on_click(move |_, _, cx| {
                            if let Ok(image) = scan.decode() {
                                recognition::scan(cx, Arc::new(image))
                            }
                        }),
                    )
                    .child(
                        icon_button(("save", id), "save", t(cx, "home.export_preview"), p, false)
                            .on_click(move |_, _, cx| {
                                if let Ok(image) = export.decode() {
                                    preview::show(cx, Arc::new(image), &[])
                                }
                            }),
                    )
                    .child(button(("copy", id), t(cx, "home.copy"), p, false).on_click(
                        move |_, _, cx| {
                            if let Ok(image) = e.decode() {
                                copy_image(cx, Arc::new(image), None)
                            }
                        },
                    ))
                    .child(
                        icon_button(
                            ("delete", id),
                            "trash-2",
                            t(cx, "home.delete_item"),
                            p,
                            false,
                        )
                        .on_click(move |_, _, cx| {
                            edit(cx).history.remove(id);
                            cx.refresh_windows()
                        }),
                    ),
            );
        }
        list
    }
}

const PAGES: [(&str, &str); 5] = [
    ("nav.quick_start", "layout-grid"),
    ("nav.general", "settings"),
    ("nav.hotkeys", "keyboard"),
    ("nav.ai", "scan-text"),
    ("nav.about", "info"),
];
impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let active = state(cx).tab;
        if self.tab != active {
            self.stop_recording(cx);
            self.tab = active;
        }
        let l = lang(cx);
        let mut sidebar = col()
            .w(px(183.))
            .flex_shrink_0()
            .h_full()
            .bg(p.sidebar)
            .p(px(14.))
            .gap(px(5.))
            .child(
                row()
                    .gap(px(10.))
                    .px(px(8.))
                    .mt(px(10.))
                    .mb(px(25.))
                    .child(img(state(cx).logo.clone()).size(px(36.)))
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(21.))
                            .child("PinPix"),
                    ),
            );
        for (i, (key, symbol)) in PAGES.into_iter().enumerate() {
            let fg = if active == i { p.accent } else { p.sub };
            let label = t(cx, key);
            sidebar = sidebar.child(
                row()
                    .id(("page", i))
                    .role(Role::Button)
                    .aria_label(label.clone())
                    .cursor_pointer()
                    .tab_stop(true)
                    .gap(px(11.))
                    .h(px(42.))
                    .px(px(13.))
                    .rounded(px(12.))
                    .text_color(fg)
                    .when(active == i, |el| {
                        el.bg(p.surface).font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(active != i, |el| el.hover(move |d| d.bg(p.hover)))
                    .focus_visible(move |e| e.border_1().border_color(p.accent))
                    .child(icon(symbol, fg, 17.))
                    .child(label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.stop_recording(cx);
                        this.tab = i;
                        edit(cx).tab = i;
                        this.mount_inputs(i, window, cx);
                        cx.notify();
                        sync_targets(window, cx);
                    })),
            );
        }
        let sidebar = sidebar.child(div().flex_1()).child(
            row()
                .justify_between()
                .px(px(7.))
                .child(
                    div()
                        .text_color(p.muted)
                        .text_size(px(12.))
                        .child(format!("v{}", pinpix::VERSION)),
                )
                .child(
                    icon_button(
                        "theme",
                        if p.dark { "sun" } else { "moon" },
                        t(
                            cx,
                            if p.dark {
                                "theme.switch_light"
                            } else {
                                "theme.switch_dark"
                            },
                        ),
                        p,
                        false,
                    )
                    .on_click(move |_, _, cx| {
                        edit(cx).settings.theme = if p.dark { "light" } else { "dark" }.into();
                        apply_settings(cx);
                    }),
                ),
        );
        let title = row()
            .h(px(38.))
            .w_full()
            .justify_end()
            .flex_shrink_0()
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .on_mouse_down(MouseButton::Left, |e, w, _| {
                        if e.click_count == 2 {
                            w.titlebar_double_click()
                        } else {
                            win::drag(win::hwnd(w))
                        }
                    }),
            )
            .child(
                icon_button("min", "minus", l.pick("最小化", "Minimize"), p, false)
                    .on_click(|_, w, _| w.minimize_window()),
            )
            .child(
                icon_button("zoom", "square", l.pick("最大化", "Maximize"), p, false)
                    .on_click(|_, w, _| w.zoom_window()),
            )
            .child(
                icon_button("close", "x", l.pick("关闭", "Close"), p, false)
                    .on_click(|_, w, _| w.remove_window()),
            );
        let page = match active {
            1 => self.general(w, p, cx),
            2 => self.shortcuts(p, cx),
            3 => self.ai(w, p, cx),
            4 => self.about(p, cx),
            _ => self.home(p, cx),
        };
        let heading = div()
            .text_size(px(25.))
            .font_weight(FontWeight::BOLD)
            .child(t(cx, PAGES[active].0));
        row()
            .track_focus(&self.focus)
            .size_full()
            .text_size(px(14.))
            .text_color(p.text)
            .bg(p.bg)
            .capture_key_down(cx.listener(Self::key_down))
            .on_modifiers_changed(cx.listener(Self::modifiers))
            .child(sidebar)
            .child(
                col().flex_1().min_w_0().h_full().child(title).child(
                    col()
                        .id(("page-scroll", active))
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(
                            col()
                                .w_full()
                                .flex_shrink_0()
                                .px(px(27.))
                                .pb(px(28.))
                                .gap(px(18.))
                                .child(heading)
                                .child(page),
                        ),
                ),
            )
    }
}

fn launch(i: usize, w: &mut Window, cx: &mut App) {
    match i {
        1 => pins::clipboard_pin(cx),
        2 => pins::restore(cx),
        _ => {
            w.remove_window();
            after(cx, 120, move |cx| match i {
                0 => overlay::start(cx),
                3 => scroll::select(cx),
                4 => recording::select(cx),
                5 => fullscreen(cx),
                _ => overlay::countdown(cx),
            });
        }
    }
}
