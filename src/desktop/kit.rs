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
    let dark = match state(cx).settings.theme.as_str() {
        "dark" => true,
        "light" => false,
        _ => matches!(
            cx.window_appearance(),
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
    for c in pixels.chunks_exact_mut(4) {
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
pub(super) fn icon(name: &str, color: Rgba, n: f32) -> Svg {
    svg()
        .path(format!("icons/{name}.svg"))
        .text_color(color)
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
