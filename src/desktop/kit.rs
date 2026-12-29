use super::*;
use pinpix::geometry::Rect;

#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub dark: bool,
    pub bg: Rgba,
    pub surface: Rgba,
    pub elevated: Rgba,
    pub subtle: Rgba,
    pub divider: Rgba,
    pub toolbar: Rgba,
    pub toolbar_line: Rgba,
    pub toolbar_hover: Rgba,
    pub toolbar_active: Rgba,
    pub toolbar_text: Rgba,
    pub sidebar: Rgba,
    pub text: Rgba,
    pub sub: Rgba,
    pub muted: Rgba,
    pub accent: Rgba,
    pub soft: Rgba,
    pub hover: Rgba,
    pub danger: Rgba,
    pub line: Rgba,
}
pub(super) fn palette(cx: &App) -> Palette {
    let s = state(cx);
    palette_for(&s.settings.theme, s.appearance)
}

// GPUI's Windows backend creates a WinRT UISettings instance on every
// window_appearance() call. Query it on broadcast, including in tray-only
// mode, and keep GPUI components and PinPix controls on the same palette.
pub(super) fn refresh_appearance(cx: &mut App) {
    if !cx.has_global::<Desktop>() {
        return;
    }
    let appearance = cx.window_appearance();
    if state(cx).appearance != appearance {
        edit(cx).appearance = appearance;
        if state(cx).settings.theme == "system" {
            apply_theme(cx);
        }
    }
}

fn palette_for(mode: &str, appearance: WindowAppearance) -> Palette {
    let dark = match mode {
        "dark" => true,
        "light" => false,
        _ => matches!(
            appearance,
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ),
    };
    let color = |a, b| rgb(if dark { b } else { a });
    Palette {
        dark,
        bg: color(0xf5f5f7, 0x121214),
        surface: color(0xffffff, 0x1e1e22),
        elevated: color(0xffffff, 0x28282d),
        subtle: color(0xf0f0f3, 0x25252a),
        divider: rgba(if dark { 0xffffff0e } else { 0x0000000c }),
        toolbar: rgba(if dark { 0x1e1e22f5 } else { 0xfdfdfef5 }),
        toolbar_line: rgba(if dark { 0xffffff1a } else { 0x00000014 }),
        toolbar_hover: rgba(if dark { 0xffffff16 } else { 0x0000000e }),
        toolbar_active: rgba(if dark { 0x2997ff33 } else { 0x0071e321 }),
        toolbar_text: color(0x0066cc, 0x5eb2ff),
        sidebar: color(0xefeff2, 0x17171a),
        text: color(0x1d1d1f, 0xf5f5f7),
        sub: color(0x58585e, 0xa8a8b2),
        muted: color(0x8e8e96, 0x73737c),
        accent: color(0x0071e3, 0x2997ff),
        soft: color(0xe3effc, 0x202f42),
        hover: color(0xe6e6ea, 0x343439),
        danger: color(0xe0484d, 0xf26368),
        line: color(0xe4e4e8, 0x373739),
    }
}
pub(super) fn apply_theme(cx: &mut App) {
    use gpui_component::{Theme, ThemeMode};
    let dark = palette(cx).dark;
    gpui_component::set_locale(lang(cx).code());
    Theme::change(
        if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
        None,
        cx,
    );
    cx.refresh_windows();
}
pub(super) fn render_borrowed(pixels: &RgbaImage) -> Arc<RenderImage> {
    let image = pinpix::canvas::bgra_copy(pixels);
    Arc::new(RenderImage::new(vec![image::Frame::new(image)]))
}
pub(super) fn render_image(mut pixels: RgbaImage) -> Arc<RenderImage> {
    for c in pixels.as_chunks_mut::<4>().0 {
        c.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]))
}
pub(super) fn row() -> Div {
    div().flex().flex_row().items_center()
}
pub(super) fn col() -> Div {
    div().flex().flex_col()
}
pub(super) fn icon_path(name: &str) -> SharedString {
    // Names are the fixed actions declared by the desktop views. The icon
    // is decorative. Its parent owns the accessible name and hit target.
    use std::{cell::RefCell, collections::HashMap};
    thread_local! {
        static PATHS: RefCell<HashMap<String, SharedString>> = RefCell::default();
    }
    PATHS.with_borrow_mut(|paths| {
        if let Some(path) = paths.get(name) {
            return path.clone();
        }
        if super::icons::art(name).is_some() {
            let path = SharedString::from(format!("pinpix/{name}"));
            paths.insert(name.to_owned(), path.clone());
            return path;
        }
        let path = format!("icons/{name}.svg");
        #[cfg(all(test, feature = "render-test"))]
        assert!(
            gpui_kit_assets::AllAssets::get(&path).is_some(),
            "missing action icon {path}"
        );
        let path = SharedString::from(path);
        paths.insert(name.to_owned(), path.clone());
        path
    })
}
pub(super) fn icon(name: &str, color: Rgba, n: f32) -> Canvas<()> {
    let path = icon_path(name);
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let _ = window.paint_svg(bounds, path, None, Default::default(), color.into(), cx);
        },
    )
    .size(px(n))
    .flex_shrink_0()
}
// Animate a newly mounted surface once, respecting GPUI's reduced-motion preference.
pub(super) fn popover(id: &'static str, surface: Div, offset: f32) -> impl IntoElement {
    surface.relative().with_animation(
        id,
        Animation::new(Duration::from_millis(200)).with_easing(|k| 1. - (1. - k).powi(3)),
        move |el, t| el.top(px(offset * (1. - t))).opacity(t),
    )
}
pub(super) fn brand(p: Palette, n: f32, size: f32) -> Div {
    row()
        .size(px(n))
        .rounded(px(n * 0.3))
        .bg(p.accent)
        .justify_center()
        .child(icon("brand", rgb(0xffffff), size))
}
pub(super) fn well(p: Palette, name: &str, n: f32, active: bool) -> Div {
    row()
        .size(px(n))
        .flex_shrink_0()
        .rounded_full()
        .justify_center()
        .bg(if active { p.soft } else { p.subtle })
        .child(icon(
            name,
            if active { p.accent } else { p.text },
            if n < 36. { 14. } else { 16. },
        ))
}
pub(super) fn tool_heading(name: &str, title: String, p: Palette) -> Div {
    row()
        .gap(px(9.))
        .child(well(p, name, 28., false))
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(15.))
        .child(title)
}
pub(super) fn tool_badge(text: String, p: Palette) -> Div {
    div()
        .min_w_0()
        .truncate()
        .font_family("Cascadia Mono")
        .text_size(px(10.5))
        .text_color(p.text)
        .bg(p.subtle)
        .px(px(10.))
        .py(px(5.))
        .rounded_full()
        .child(text)
}
pub(super) fn preview_stage(p: Palette) -> Div {
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_hidden()
        .rounded(px(18.))
        .bg(p.surface)
}
pub(super) fn keycaps(shortcut: &str, p: Palette, bg: Rgba) -> Div {
    row().gap(px(4.)).flex_shrink_0().children(
        shortcut
            .split('+')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| {
                row()
                    .h(px(22.))
                    .px(px(6.))
                    .rounded(px(6.))
                    .bg(bg)
                    .font_family("Cascadia Mono")
                    .text_size(px(10.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.sub)
                    .child(s.to_owned())
            }),
    )
}
pub(super) fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    p: Palette,
    primary: bool,
) -> Stateful<Div> {
    let label = label.into();
    row()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .tab_stop(true)
        .cursor_pointer()
        .justify_center()
        .px(px(13.))
        .h(px(32.))
        .gap(px(6.))
        .rounded_full()
        .text_size(px(12.5))
        .whitespace_nowrap()
        .flex_shrink_0()
        .font_weight(FontWeight::MEDIUM)
        .bg(if primary { p.accent } else { p.subtle })
        .text_color(if primary { rgb(0xffffff) } else { p.text })
        .hover(move |e| e.bg(if primary { rgb(0x0066cf) } else { p.hover }))
        .active(move |e| e.opacity(0.72))
        .focus_visible(move |e| e.border_1().border_color(p.accent))
        .child(label)
}
pub(super) fn labeled_button(
    id: impl Into<ElementId>,
    name: &str,
    label: String,
    p: Palette,
    primary: bool,
) -> Stateful<Div> {
    button(id, label, p, primary).flex_row_reverse().child(icon(
        name,
        if primary { rgb(0xffffff) } else { p.sub },
        14.,
    ))
}
pub(super) fn icon_button(
    id: impl Into<ElementId>,
    name: &str,
    label: impl Into<SharedString>,
    p: Palette,
    selected: bool,
) -> Stateful<Div> {
    row()
        .id(id)
        .role(Role::Button)
        .aria_label(label.into())
        .tab_stop(true)
        .cursor_pointer()
        .justify_center()
        .rounded(px(8.))
        .size(px(30.))
        .flex_shrink_0()
        .when(selected, |d| d.bg(p.soft))
        .hover(move |e| e.bg(p.hover))
        .active(|e| e.opacity(0.7))
        .focus_visible(move |e| e.border_1().border_color(p.accent))
        .child(icon(name, if selected { p.accent } else { p.sub }, 16.))
}
pub(super) fn popup_opts(r: Rect, focus: bool, transparent: bool) -> WindowOptions {
    let scale = capture::at(r.center()).map_or(1., |m| m.scale);
    let bounds = Bounds::new(
        point(px(r.l as f32 / scale), px(r.t as f32 / scale)),
        size(px(r.w() as f32 / scale), px(r.h() as f32 / scale)),
    );
    WindowOptions {
        kind: WindowKind::PopUp,
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus,
        is_resizable: false,
        is_minimizable: false,
        is_movable: false,
        window_background: if transparent {
            WindowBackgroundAppearance::Transparent
        } else {
            WindowBackgroundAppearance::Opaque
        },
        ..Default::default()
    }
}

pub(super) fn choose_file(
    w: &Window,
    cx: &App,
    request: pinpix::native::dialog::Dialog,
) -> Option<async_channel::Receiver<anyhow::Result<Option<PathBuf>>>> {
    let s = state(cx);
    if s.system_integration {
        return Some(request.show_tracked(win::hwnd(w), &s.jobs));
    }
    #[cfg(test)]
    return control_probe::selection(cx, request);
    #[cfg(not(test))]
    None
}
pub(super) fn dialog(
    w: &Window,
    cx: &App,
    request: pinpix::native::dialog::Dialog,
    on_accept: impl FnOnce(PathBuf, &mut App) + 'static,
) {
    let Some(result) = choose_file(w, cx, request) else {
        return;
    };
    cx.spawn(async move |cx| {
        let Ok(value) = result.recv().await else {
            return;
        };
        cx.update(move |cx| {
            if !cx.has_global::<Desktop>() {
                return;
            }
            match value {
                Ok(Some(path)) => on_accept(path, cx),
                Ok(None) => (),
                Err(e) => toast::show(cx, e.to_string()),
            }
        })
    })
    .detach()
}
pub(super) fn segment(
    id: &'static str,
    values: Vec<String>,
    active: usize,
    p: Palette,
    change: impl Fn(usize, &mut App) + 'static,
) -> Div {
    let change = std::rc::Rc::new(change);
    let mut group = row().p(px(3.)).rounded_full().bg(p.subtle);
    for (i, value) in values.into_iter().enumerate() {
        let action = change.clone();
        group = group.child(
            row()
                .id((id, i))
                .role(Role::Button)
                .aria_label(value.clone())
                .cursor_pointer()
                .tab_stop(true)
                .h(px(26.))
                .px(px(11.))
                .rounded_full()
                .text_size(px(12.))
                .justify_center()
                .whitespace_nowrap()
                .hover(move |v| v.bg(p.hover))
                .focus_visible(move |v| v.border_1().border_color(p.accent))
                .when(i == active, |v| {
                    v.bg(p.elevated)
                        .text_color(p.text)
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .child(value)
                .on_click(move |_, _, cx| action(i, cx)),
        )
    }
    group
}
pub(super) fn toggle(
    id: &'static str,
    label: String,
    on: bool,
    p: Palette,
    change: impl Fn(bool, &mut App) + 'static,
) -> Stateful<Div> {
    row()
        .id(id)
        .role(Role::Switch)
        .aria_label(label)
        .tab_stop(true)
        .cursor_pointer()
        .h(px(22.))
        .w(px(40.))
        .px(px(3.))
        .rounded_full()
        .bg(if on {
            p.accent
        } else if p.dark {
            rgba(0xffffff33)
        } else {
            rgba(0x0000001f)
        })
        .when(on, |v| v.justify_end())
        .child(div().size(px(16.)).bg(rgb(0xffffff)).rounded_full())
        .hover(|v| v.opacity(0.85))
        .focus_visible(move |v| v.border_1().border_color(p.accent))
        .on_click(move |_, _, cx| change(!on, cx))
}
pub(super) fn stepper(
    id: &'static str,
    shown: String,
    p: Palette,
    change: impl Fn(i32, &mut App) + 'static,
) -> Div {
    let change = std::rc::Rc::new(change);
    let down = change.clone();
    row()
        .gap(px(6.))
        .bg(p.subtle)
        .rounded_full()
        .font_family("Cascadia Mono")
        .text_size(px(11.))
        .child(
            icon_button((id, 0usize), "minus", "−", p, false)
                .on_click(move |_, _, cx| down(-1, cx)),
        )
        .child(
            div()
                .w(px(60.))
                .text_center()
                .text_size(px(13.))
                .child(shown),
        )
        .child(
            icon_button((id, 1usize), "plus", "+", p, false)
                .on_click(move |_, _, cx| change(1, cx)),
        )
}

pub(super) fn tool_options(
    cx: &App,
    title: impl Into<SharedString>,
    w: f32,
    h: f32,
    min_w: f32,
    min_h: f32,
) -> WindowOptions {
    let area = Bounds::centered(None, size(px(w), px(h)), cx);
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(area)),
        window_min_size: Some(size(px(min_w), px(min_h))),
        titlebar: Some(TitlebarOptions {
            title: Some(title.into()),
            ..Default::default()
        }),
        app_id: Some(pinpix::ID.into()),
        ..Default::default()
    }
}
pub(super) fn save_dialog(cx: &App, ext: &str) -> pinpix::native::dialog::Dialog {
    let dir = state(cx).settings.save_dir.clone();
    if state(cx).system_integration && !dir.as_os_str().is_empty() {
        let _ = std::fs::create_dir_all(&dir);
    }
    let name = format!(
        "PinPix_{}.{ext}",
        chrono::Local::now().format("%Y%m%d_%H%M%S")
    );
    pinpix::native::dialog::Dialog::save(t(cx, "export.save_title"), dir, name, ext)
}
pub(super) fn save_bytes(
    cx: &mut App,
    path: PathBuf,
    data: Arc<[u8]>,
    close_after: Option<AnyWindowHandle>,
) {
    let task = background(cx, None, async move {
        let result = pinpix::storage::save(&path, &data);
        (path, data.len(), result)
    });
    cx.spawn(async move |cx| {
        let (path, n, result) = task.await;
        cx.update(move |cx| {
            if !cx.has_global::<Desktop>() {
                return;
            }
            match result {
                Ok(()) => {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    let label = lang(cx)
                        .format("toast.saved_file", &[&name, &pinpix::export::size_text(n)]);
                    toast::saved(cx, label, path);
                    close(close_after, cx)
                }
                Err(e) => toast::show(cx, lang(cx).format("toast.save_failed", &[&e])),
            }
        })
    })
    .detach()
}

/// A new page or submenu replaces mouse targets. GPUI refreshes its dispatch
/// tree before a key event, but mouse dispatch uses the last drawn tree. Lay
/// out these discrete changes after the handler releases its entity borrow,
/// even if the compositor has not supplied another vsync yet.
pub(super) fn sync_targets(w: &Window, cx: &mut App) {
    w.defer(cx, |w, cx| {
        if cx.has_global::<Desktop>() {
            w.refresh();
            w.draw(cx).clear(cx);
            w.refresh();
        }
    })
}

#[cfg(test)]
#[std::prelude::v1::test]
fn system_following_and_forced_themes_match_the_legacy_accent() {
    use WindowAppearance::*;
    for (mode, appearance, dark) in [
        ("system", Light, false),
        ("system", Dark, true),
        ("system", VibrantLight, false),
        ("system", VibrantDark, true),
        ("light", Dark, false),
        ("dark", Light, true),
    ] {
        let colors = palette_for(mode, appearance);
        assert_eq!(colors.dark, dark);
        assert_eq!(colors.accent, rgb(if dark { 0x2997ff } else { 0x0071e3 }));
    }
}

#[cfg(test)]
#[std::prelude::v1::test]
fn system_colors_reach_components_while_only_the_hidden_host_is_open() {
    use WindowAppearance::*;
    use gpui_component::{Theme, ThemeMode};
    use windows::Win32::UI::WindowsAndMessaging::*;
    probe::run(async |cx| {
        for (msg, system) in [(WM_SETTINGCHANGE, true), (WM_THEMECHANGED, false)] {
            let actual = cx.update(|cx| {
                assert!(cx.windows().is_empty());
                let now = cx.window_appearance();
                let dark = palette_for("system", now).dark;
                let s = edit(cx);
                s.appearance = if dark { Light } else { Dark };
                s.settings.theme = if system {
                    "system"
                } else if dark {
                    "light"
                } else {
                    "dark"
                }
                .into();
                apply_theme(cx);
                assert_ne!(palette(cx).dark, dark);
                assert_ne!(Theme::global(cx).mode == ThemeMode::Dark, dark);
                unsafe {
                    SendMessageW(state(cx).host.hwnd, msg, None, None);
                }
                now
            });
            probe::until(cx, |cx| state(cx).appearance == actual).await;
            cx.update(|cx| {
                let expected = system == palette_for("system", actual).dark;
                assert_eq!(palette(cx).dark, expected);
                assert_eq!(Theme::global(cx).mode == ThemeMode::Dark, expected);
                assert!(cx.windows().is_empty());
            });
        }
    })
}
