use super::*;
use pinpix::geometry::Rect;

#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub dark: bool,
    pub bg: Rgba,
    pub surface: Rgba,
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
        surface: color(0xffffff, 0x212124),
        sidebar: color(0xefeff2, 0x19191b),
        text: color(0x1d1d1f, 0xf5f5f7),
        sub: color(0x58585e, 0xc4c4cb),
        muted: color(0x77777f, 0x97979f),
        accent: color(0x0071e3, 0x2997ff),
        soft: color(0xe2f0ff, 0x173553),
        hover: color(0xe6e6ea, 0x343439),
        danger: color(0xd13e45, 0xff7171),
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
        .rounded(px(10.))
        .text_size(px(13.))
        .whitespace_nowrap()
        .flex_shrink_0()
        .font_weight(FontWeight::MEDIUM)
        .bg(if primary { p.accent } else { p.sidebar })
        .text_color(if primary { rgb(0xffffff) } else { p.text })
        .hover(move |e| e.bg(if primary { rgb(0x0066cf) } else { p.hover }))
        .active(move |e| e.opacity(0.72))
        .focus_visible(move |e| e.border_1().border_color(p.accent))
        .child(label)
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
    let mut group = row().p(px(3.)).rounded(px(10.)).bg(p.sidebar);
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
                .rounded(px(8.))
                .text_size(px(12.))
                .justify_center()
                .whitespace_nowrap()
                .hover(move |v| v.bg(p.hover))
                .focus_visible(move |v| v.border_1().border_color(p.accent))
                .when(i == active, |v| {
                    v.bg(p.surface)
                        .text_color(p.accent)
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
        .h(px(24.))
        .w(px(43.))
        .px(px(3.))
        .rounded_full()
        .bg(if on { p.accent } else { p.muted })
        .when(on, |v| v.justify_end())
        .child(div().size(px(18.)).bg(rgb(0xffffff)).rounded_full())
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
        .bg(p.sidebar)
        .rounded(px(10.))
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
