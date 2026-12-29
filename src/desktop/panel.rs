use super::{kit::*, *};
use gpui_component::{
    Root,
    input::{Input, InputState},
};
#[cfg(test)]
mod checks;
mod home;
#[cfg(test)]
mod placement;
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
        if unsafe { windows::Win32::UI::WindowsAndMessaging::IsIconic(win::hwnd(w)) }.as_bool() {
            return;
        }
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
        let px = |value: i32, scale: f32| (value as f64 * scale as f64).round() as i32;
        let saved = Rect::xywh(
            self.pixel_x,
            self.pixel_y,
            self.pixel_width,
            self.pixel_height,
        );
        let width = self.width.max(760);
        let height = self.height.max(500);
        let sized = |x, y, scale| Rect::xywh(x, y, px(width, scale), px(height, scale));
        // MyGo stores physical position but restores logical size at the
        // current DPI of the display containing most of the old window.
        let proposed = if !saved.empty() {
            monitors
                .iter()
                .rev()
                .max_by_key(|m| saved.intersect(m.bounds).area())
                .filter(|m| !saved.intersect(m.bounds).empty())
                .map(|m| sized(saved.l, saved.t, m.scale))
        } else if self.pixel_width <= 0 && monitors.iter().all(|m| m.scale == primary.scale) {
            Some(sized(
                px(self.x, primary.scale),
                px(self.y, primary.scale),
                primary.scale,
            ))
        } else {
            None
        };
        if let Some(r) = proposed
            && monitors.iter().any(|m| {
                let visible = r.intersect(m.work);
                visible.w() >= px(100, m.scale) && visible.h() >= px(50, m.scale)
            })
        {
            return Some(r);
        }
        let work = primary.work;
        let w = px(width, primary.scale).min(work.w());
        let h = px(height, primary.scale).min(work.h());
        Some(Rect::xywh(
            work.l + (work.w() - w) / 2,
            work.t + (work.h() - h) / 2,
            w,
            h,
        ))
    }
}

/// Defer because a history action can run while the panel is borrowed.
/// Other windows do not show the pin counters or history.
pub(super) fn refresh_home(cx: &mut App) {
    if state(cx).tab == 0
        && let Some(panel) = state(cx).panel
    {
        cx.defer(move |cx| {
            let _ = panel.update(cx, |_, window, _| window.refresh());
        });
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
                    this.drag.cancel();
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
            cx.observe_window_appearance(w, |_, _, cx| refresh_appearance(cx))
                .detach();
            let mut placement = saved;
            placement.record(w);
            Panel {
                placement,
                motion: PageMotion::default(),
                command_faces: home::Commands::default(),
                home_list: ListState::new(0, ListAlignment::Top, px(0.)),
                thumbs: HashMap::new(),
                drag: home::Drag::default(),
                inputs: HashMap::new(),
                provider_picker: None,
                model_picker: None,
                input_profile: String::new(),
                input_language: lang(cx),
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
    motion: PageMotion,
    command_faces: home::Commands,
    home_list: ListState,
    drag: home::Drag,
    placement: Placement,
    inputs: HashMap<&'static str, Entity<InputState>>,
    provider_picker: Option<preferences::Picker>,
    model_picker: Option<preferences::Picker>,
    input_profile: String,
    input_language: Language,
    tab: usize,
    recorder: Option<shortcuts::Recording>,
    focus: FocusHandle,
    thumbs: HashMap<u64, Arc<RenderImage>>,
}
const PAGES: [(&str, &str); 5] = [
    ("nav.quick_start", "zap"),
    ("nav.general", "settings"),
    ("nav.hotkeys", "keyboard"),
    ("nav.ai", "sparkles"),
    ("nav.about", "info"),
];
#[derive(Default)]
struct PageMotion {
    previous: Option<usize>,
    direction: i32,
}
impl PageMotion {
    fn update(&mut self, tab: usize, reduced: bool) {
        if let Some(prev) = self.previous.replace(tab)
            && prev != tab
        {
            self.direction = if reduced {
                0
            } else if tab > prev {
                1
            } else {
                -1
            };
        }
        if reduced {
            self.direction = 0;
        }
    }

    fn page(&self, tab: usize, page: AnyElement) -> AnyElement {
        if self.direction == 0 {
            return page;
        }
        col()
            .flex_1()
            .min_h_0()
            .child(page)
            .with_animation(
                ("page-fade", tab),
                Animation::new(Duration::from_millis(220)).with_easing(|k| 1. - (1. - k).powi(3)),
                |body, progress| body.opacity(progress),
            )
            .into_any()
    }

    // Keep hit targets stationary even when the very first frame is clicked.
    fn title(&self, tab: usize, cx: &App) -> AnyElement {
        let title = heading(tab, cx);
        if self.direction == 0 {
            return title.into_any();
        }
        let direction = self.direction as f32;
        title
            .relative()
            .with_animation(
                ("page-enter", tab),
                Animation::new(Duration::from_millis(220)).with_easing(|k| 1. - (1. - k).powi(3)),
                move |title, progress| {
                    title
                        .top(px((1. - progress) * 16. * direction))
                        .opacity(0.5 + progress * 0.5)
                },
            )
            .into_any()
    }
}
impl Render for Panel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let active = state(cx).tab;
        self.motion.update(active, cx.reduce_motion());
        if self.tab != active {
            self.provider_picker = None;
            self.model_picker = None;
            self.drag.cancel();
            self.stop_recording(cx);
            self.tab = active;
        }
        let l = lang(cx);
        let mut sidebar = col()
            .w(px(184.))
            .flex_shrink_0()
            .h_full()
            .bg(p.sidebar)
            .px(px(12.))
            .pt(px(16.))
            .pb(px(14.))
            .gap(px(4.))
            .child(
                row()
                    .gap(px(10.))
                    .px(px(4.))
                    .mb(px(14.))
                    .h(px(32.))
                    .on_mouse_down(MouseButton::Left, |e, w, _| {
                        if e.click_count == 2 {
                            w.titlebar_double_click()
                        } else {
                            win::drag(win::hwnd(w))
                        }
                    })
                    .child(brand(p, 28., 16.))
                    .child(
                        col()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(14.5))
                                    .line_height(px(18.))
                                    .child("PinPix"),
                            )
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .font_family("Cascadia Mono")
                                    .line_height(px(14.))
                                    .text_color(p.muted)
                                    .child(l.format("app.version_prefix", &[&pinpix::VERSION])),
                            ),
                    ),
            );
        for (i, (key, symbol)) in PAGES.into_iter().enumerate() {
            let fg = if active == i { p.text } else { p.sub };
            let label = t(cx, key);
            sidebar = sidebar.child(
                row()
                    .id(("page", i))
                    .role(Role::Button)
                    .aria_label(label.clone())
                    .cursor_pointer()
                    .tab_stop(true)
                    .gap(px(10.))
                    .h(px(36.))
                    .px(px(12.))
                    .rounded_full()
                    .text_size(px(13.))
                    .text_color(fg)
                    .when(active == i, |el| {
                        el.bg(p.elevated).font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(active != i, |el| el.hover(move |d| d.bg(p.hover)))
                    .focus_visible(move |e| e.border_1().border_color(p.accent))
                    .child(icon(
                        symbol,
                        if active == i { p.accent } else { p.muted },
                        16.,
                    ))
                    .child(label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.drag.cancel();
                        this.stop_recording(cx);
                        this.tab = i;
                        edit(cx).tab = i;
                        this.mount_inputs(i, window, cx);
                        cx.notify();
                        sync_targets(window, cx);
                    })),
            );
        }
        let theme_label = t(
            cx,
            if p.dark {
                "theme.switch_light"
            } else {
                "theme.switch_dark"
            },
        );
        let sidebar = sidebar.child(div().flex_1()).child(
            row()
                .id("theme")
                .role(Role::Button)
                .aria_label(theme_label.clone())
                .tab_stop(true)
                .cursor_pointer()
                .rounded_full()
                .bg(p.surface)
                .gap(px(9.))
                .px(px(12.))
                .h(px(34.))
                .text_color(p.text)
                .text_size(px(12.5))
                .hover(move |el| el.bg(p.hover))
                .child(icon(if p.dark { "sun" } else { "moon" }, p.sub, 15.))
                .child(theme_label)
                .on_click(move |_, _, cx| {
                    edit(cx).settings.theme = if p.dark { "light" } else { "dark" }.into();
                    apply_settings(cx)
                }),
        );
        let title = row()
            .absolute()
            .top_0()
            .right_0()
            .h(px(30.))
            .w_full()
            .justify_end()
            .flex_shrink_0()
            .child(div().flex_1().h(px(18.)).self_start().on_mouse_down(
                MouseButton::Left,
                |e, w, _| {
                    if e.click_count == 2 {
                        w.titlebar_double_click()
                    } else {
                        win::drag(win::hwnd(w))
                    }
                },
            ))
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
        let page = if active == 0 {
            self.home(p, cx).into_any()
        } else {
            let body = match active {
                1 => self.general(w, p, cx),
                2 => self.shortcuts(p, cx),
                3 => self.ai(w, p, cx),
                _ => self.about(p, cx),
            };
            col()
                .id(("page-scroll", active))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(
                    col()
                        .w_full()
                        .flex_shrink_0()
                        .px(px(26.))
                        .pt(px(18.))
                        .pb(px(28.))
                        .gap(px(18.))
                        .child(
                            row()
                                .justify_between()
                                .h(px(29.))
                                .px(px(4.))
                                .child(self.motion.title(active, cx))
                                .when(active == 2, |d| {
                                    d.pr(px(78.)).child(self.reset_shortcuts(p, cx))
                                }),
                        )
                        .child(body),
                )
                .into_any()
        };
        row()
            .track_focus(&self.focus)
            .size_full()
            .text_size(px(14.))
            .text_color(p.text)
            .bg(p.bg)
            .capture_key_down(cx.listener(Self::key_down))
            .capture_key_up(cx.listener(Self::key_up))
            .on_modifiers_changed(cx.listener(Self::modifiers))
            .child(sidebar)
            .child(
                col()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.motion.page(active, page))
                    .child(title),
            )
    }
}

fn heading(tab: usize, cx: &App) -> Div {
    div()
        .flex_1()
        .h(px(29.))
        .line_height(px(27.))
        .text_size(px(20.))
        .font_weight(FontWeight::SEMIBOLD)
        .on_mouse_down(MouseButton::Left, |e, w, _| {
            if e.click_count == 2 {
                w.titlebar_double_click()
            } else {
                win::drag(win::hwnd(w))
            }
        })
        .child(t(
            cx,
            match tab {
                0 => "home.section_capture",
                4 => "nav.about_title",
                _ => PAGES[tab].0,
            },
        ))
}

fn hide_then(cx: &mut App, action: impl FnOnce(&mut App) + 'static) {
    if let Some(panel) = edit(cx).panel.take() {
        // A home button runs inside the window's own update. Close it after
        // dispatch unwinds, then leave time for DWM to present the desktop.
        cx.defer(move |cx| {
            close(Some(panel), cx);
            after(cx, 120, action);
        });
    } else {
        action(cx);
    }
}

pub(super) fn launch(i: usize, cx: &mut App) {
    match i {
        1 => pins::clipboard_pin(cx),
        2 => pins::restore(cx),
        _ => {
            hide_then(cx, move |cx| match i {
                0 => overlay::start(cx),
                3 => scroll::select(cx),
                4 => recording::select(cx),
                5 => fullscreen(cx),
                _ => overlay::countdown(cx),
            });
        }
    }
}

#[cfg(test)]
#[std::prelude::v1::test]
fn navigation_tracks_direction_and_obeys_reduced_motion() {
    use windows::Win32::{
        Foundation::{LPARAM, WPARAM},
        UI::WindowsAndMessaging::*,
    };
    probe::run(async |cx| {
        cx.update(|cx| {
            cx.set_reduce_motion(false);
            show(cx, 0)
        });
        probe::until(cx, |cx| state(cx).panel.is_some()).await;
        let (h, panel) = cx.update(|cx| {
            let h = state(cx).panel.unwrap();
            (h, probe::root::<Panel>(h, cx))
        });
        for (tab, dir, reduced) in [
            (0, 0, false),
            (2, 1, false),
            (1, -1, false),
            (4, 0, true),
            (3, 0, true),
        ] {
            cx.update(|cx| {
                cx.set_reduce_motion(reduced);
                show(cx, tab)
            });
            probe::tick(cx).await;
            cx.update(|cx| {
                h.update(cx, |_, w, cx| {
                    w.refresh();
                    w.draw(cx).clear(cx);
                })
                .unwrap();
                let view = panel.read(cx);
                assert_eq!(view.motion.previous, Some(tab));
                assert_eq!(view.motion.direction, dir);
                assert_eq!(view.tab, tab);
            });
        }
        let system = win::reduce_motion();
        cx.update(|cx| {
            cx.set_reduce_motion(!system);
            unsafe {
                SendMessageW(
                    state(cx).host.hwnd,
                    WM_SETTINGCHANGE,
                    Some(WPARAM(SPI_SETCLIENTAREAANIMATION.0 as usize)),
                    Some(LPARAM(0)),
                );
            }
        });
        probe::until(cx, |cx| cx.reduce_motion() == system).await;
        cx.update(|cx| close(Some(h), cx));
    })
}
