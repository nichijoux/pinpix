use super::{kit::*, *};
use gpui_component::Root;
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
            cx.observe_window_bounds(w, |this: &mut Panel, w, _| this.placement.record(w))
                .detach();
            cx.on_release(|this: &mut Panel, cx| {
                if cx.has_global::<Desktop>() {
                    this.placement.save(cx);
                }
            })
            .detach();
            let mut placement = saved;
            placement.record(w);
            Panel {
                placement,
                thumbs: HashMap::new(),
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
    placement: Placement,
    thumbs: HashMap<u64, Arc<RenderImage>>,
}
impl Panel {
    fn home(&mut self, p: Palette, cx: &mut Context<Self>) -> Div {
        let s = state(cx);
        let history = s.history.entries().clone();
        let capture = row()
            .id("fullscreen")
            .role(Role::Button)
            .tab_stop(true)
            .aria_label(t(cx, "home.fullscreen"))
            .cursor_pointer()
            .bg(p.surface)
            .rounded(px(18.))
            .p(px(22.))
            .gap(px(15.))
            .hover(move |e| e.bg(p.soft))
            .child(icon("monitor", p.accent, 26.))
            .child(
                div()
                    .flex_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(cx, "home.fullscreen")),
            )
            .child(
                div()
                    .text_color(p.muted)
                    .text_size(px(12.))
                    .child(s.settings.hotkeys.fullscreen.clone()),
            )
            .on_click(|_, w, cx| {
                w.remove_window();
                fullscreen(cx)
            });
        self.thumbs
            .retain(|id, _| history.iter().any(|e| e.id == *id));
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
            list = list.child(
                row()
                    .gap(px(12.))
                    .bg(p.surface)
                    .p(px(12.))
                    .rounded(px(16.))
                    .child(
                        img(thumb)
                            .w(px(128.))
                            .h(px(72.))
                            .object_fit(ObjectFit::Contain),
                    )
                    .child(col().flex_1().gap(px(4.)).child(e.title.clone()).child(
                        div().text_color(p.muted).text_size(px(12.)).child(format!(
                            "{} × {}     {}",
                            e.size.0,
                            e.size.1,
                            e.time.format("%H:%M:%S")
                        )),
                    ))
                    .child(button(("copy", id), t(cx, "home.copy"), p, false).on_click(
                        move |_, _, cx| {
                            if let Ok(image) = e.decode() {
                                copy_image(cx, Arc::new(image), None)
                            }
                        },
                    ))
                    .child(
                        icon_button(("delete", id), "trash-2", t(cx, "home.delete"), p, false)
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
impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let sidebar = col()
            .w(px(196.))
            .flex_shrink_0()
            .h_full()
            .bg(p.sidebar)
            .p(px(16.))
            .gap(px(12.))
            .child(
                row()
                    .gap(px(10.))
                    .mb(px(20.))
                    .child(img(state(cx).logo.clone()).size(px(34.)))
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(21.))
                            .child("PinPix"),
                    ),
            )
            .child(
                row()
                    .rounded(px(12.))
                    .bg(p.surface)
                    .text_color(p.accent)
                    .gap(px(10.))
                    .p(px(12.))
                    .child(icon("layout-grid", p.accent, 16.))
                    .child(t(cx, "nav.quick_start")),
            )
            .child(div().flex_1())
            .child(
                row()
                    .justify_between()
                    .child(
                        div()
                            .text_color(p.muted)
                            .child(format!("v{}", pinpix::VERSION)),
                    )
                    .child(
                        icon_button(
                            "theme",
                            if p.dark { "sun" } else { "moon" },
                            "Theme",
                            p,
                            false,
                        )
                        .on_click(move |_, _, cx| {
                            let s = edit(cx);
                            s.settings.theme = if p.dark { "light" } else { "dark" }.into();
                            if let Err(e) = s.settings.save(&s.paths.settings()) {
                                toast::show(cx, e.to_string());
                            }
                            apply_theme(cx);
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
                            w.start_window_move()
                        }
                    }),
            )
            .child(
                icon_button("min", "minus", "Minimize", p, false)
                    .on_click(|_, w, _| w.minimize_window()),
            )
            .child(
                icon_button("zoom", "square", "Maximize", p, false)
                    .on_click(|_, w, _| w.zoom_window()),
            )
            .child(
                icon_button("close", "x", "Close", p, false).on_click(|_, w, _| w.remove_window()),
            );
        row()
            .size_full()
            .text_size(px(14.))
            .text_color(p.text)
            .bg(p.bg)
            .child(sidebar)
            .child(
                col().flex_1().min_w_0().h_full().child(title).child(
                    col()
                        .id("scroll")
                        .overflow_y_scroll()
                        .px(px(30.))
                        .pb(px(26.))
                        .gap(px(20.))
                        .child(
                            div()
                                .text_size(px(25.))
                                .font_weight(FontWeight::BOLD)
                                .child(t(cx, "nav.quick_start")),
                        )
                        .child(self.home(p, cx)),
                ),
            )
    }
}
