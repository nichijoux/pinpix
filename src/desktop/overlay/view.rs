use super::*;
use pinpix::geometry::rect;

fn place(r: Rect, scale: f32) -> Div {
    div()
        .absolute()
        .left(px(r.l as f32 / scale))
        .top(px(r.t as f32 / scale))
        .w(px(r.w() as f32 / scale))
        .h(px(r.h() as f32 / scale))
}
pub(super) fn rgb24([r, g, b]: [u8; 3]) -> Rgba {
    rgb(u32::from_be_bytes([0, r, g, b]))
}
fn path(points: Vec<paint::Pos>, scale: f32, color: Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            let mut path = PathBuilder::stroke(px(2.));
            for (i, p) in points.into_iter().enumerate() {
                let p = point(px(p.x as f32 / scale), px(p.y as f32 / scale));
                if i == 0 {
                    path.move_to(p)
                } else {
                    path.line_to(p)
                }
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, color)
            }
        },
    )
    .absolute()
    .size_full()
}
impl Overlay {
    fn loupe(&self, scale: f32, p: Palette, l: Language) -> Div {
        let cursor = self.editor.cursor;
        let b = self.editor.screen;
        let (x, y) = (cursor.x as f32 / scale, cursor.y as f32 / scale);
        let (width, height) = (b.w() as f32 / scale, b.h() as f32 / scale);
        let left = if x + 161. > width { x - 149. } else { x + 20. };
        let top = if y + 211. > height { y - 199. } else { y + 20. };
        // All cells share the same clip, scale and lifetime. Keep just one
        // layout node and sample the immutable frame directly while painting.
        let frame = self.frame.rgba.clone();
        let grid = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                // Div layout snaps absolute lengths independently of their
                // origins, rounding half-pixels toward zero. Match that in
                // physical pixels before the renderer snaps both edges.
                let edges: [Pixels; 11] =
                    std::array::from_fn(|i| window.pixel_snap(px((i * 11) as f32)));
                let cell = size(edges[1], edges[1]);
                for y in 0..11 {
                    for x in 0..11 {
                        let color = editor::pixel(&frame, cursor + pt(x - 5, y - 5));
                        let origin = bounds.origin + point(edges[x as usize], edges[y as usize]);
                        let tile = Bounds::new(origin, cell);
                        let center = x == 5 && y == 5;
                        let (width, border) = if center {
                            (2., rgb(0xffffff))
                        } else {
                            (1., rgba(0xffffff1c))
                        };
                        // Match Div's compositing order. Combining fill and
                        // translucent border in a quad changes color rounding.
                        window.paint_quad(fill(tile, rgb24(color)));
                        if center {
                            window.paint_quad(
                                outline(tile, p.accent, BorderStyle::Solid).corner_radii(2.),
                            );
                        }
                        window.paint_quad(
                            outline(tile, border, BorderStyle::Solid).border_widths(width),
                        );
                    }
                }
            },
        )
        .size(px(121.));
        col()
            .absolute()
            .left(px(left.max(0.)))
            .top(px(top.max(0.)))
            .p(px(4.))
            .w(px(129.))
            .h(px(179.))
            .bg(p.surface)
            .rounded(px(10.))
            .shadow_lg()
            .child(grid.flex_shrink_0())
            .child(
                row()
                    .mt(px(7.))
                    .ml(px(4.))
                    .h(px(14.))
                    .gap(px(5.))
                    .whitespace_nowrap()
                    .text_size(px(if self.editor.color_mode == 0 {
                        11.
                    } else {
                        9.5
                    }))
                    .text_color(p.text)
                    .child(
                        div()
                            .size(px(12.))
                            .flex_shrink_0()
                            .rounded(px(2.))
                            .bg(rgb24(editor::pixel(&self.frame.rgba, cursor))),
                    )
                    .child(self.color()),
            )
            .child(
                div()
                    .ml(px(4.))
                    .mt(px(3.))
                    .h(px(14.))
                    .text_size(px(10.))
                    .text_color(p.sub)
                    .child(format!("{}, {}", cursor.x, cursor.y)),
            )
            .child(
                div()
                    .ml(px(4.))
                    .h(px(12.))
                    .text_size(px(9.5))
                    .whitespace_nowrap()
                    .text_color(p.muted)
                    .child(l.t("ov.loupe_copy")),
            )
    }

    fn decorations(&self, scale: f32, p: Palette, l: Language) -> Div {
        let e = &self.editor;
        let b = e.screen.local();
        let r = if self.active() {
            e.visible_bounds().intersect(b)
        } else {
            Rect::default()
        };
        let scrim = rgba(if p.dark { 0x0607098f } else { 0x0a0c0e66 });
        let mut layer = div().absolute().size_full();
        if r.empty() {
            layer = layer.bg(scrim);
        } else {
            for outside in [
                rect(0, 0, b.r, r.t),
                rect(0, r.b, b.r, b.b),
                rect(0, r.t, r.l, r.b),
                rect(r.r, r.t, b.r, r.b),
            ] {
                if !outside.empty() {
                    layer = layer.child(place(outside, scale).bg(scrim))
                }
            }
            let snap = !e.selected && !e.dragging();
            if let Some((area, texture)) = &self.preview
                && e.selected
                && *area == e.region
            {
                layer = layer.child(
                    place(r, scale)
                        .child(img(texture.clone()).size_full().object_fit(ObjectFit::Fill)),
                );
            }
            layer = layer.child(
                place(r, scale)
                    .border_2()
                    .border_color(p.accent)
                    .when(snap, |d| d.bg(rgba(0x0071e30f))),
            );
            if !snap {
                let x = r.center().x;
                let y = r.center().y;
                for q in [
                    r.start(),
                    pt(x, r.t),
                    pt(r.r, r.t),
                    pt(r.l, y),
                    pt(r.r, y),
                    pt(r.l, r.b),
                    pt(x, r.b),
                    r.end(),
                ] {
                    layer = layer.child(
                        div()
                            .absolute()
                            .left(px(q.x as f32 / scale - 3.5))
                            .top(px(q.y as f32 / scale - 3.5))
                            .size(px(7.))
                            .rounded(px(1.5))
                            .border_1()
                            .border_color(p.accent)
                            .bg(rgb(0xffffff)),
                    );
                }
            }
            let mut label = format!("{} × {}", r.w(), r.h());
            if snap {
                let title = if e.title.is_empty() {
                    l.t("ov.entire_screen")
                } else {
                    e.title.chars().take(18).collect::<String>()
                };
                label.push_str(&format!(" · {} · {}", title, l.t("ov.snap_hint")));
            }
            let x = (r.l as f32 / scale)
                .min((b.r as f32 / scale - 10. - label.chars().count() as f32 * 10.).max(8.))
                .max(8.);
            let mut y = r.t as f32 / scale - 28.;
            if y < 8. {
                y += 36.;
            }
            layer = layer.child(badge(x, y, label, p));
            if let Some(target) = e.target.and_then(|i| e.annotations.get(i)) {
                layer = layer.child(
                    place(target.bounds().shift(r.start()).intersect(b), scale)
                        .border_1()
                        .border_color(p.accent),
                );
            }
            if let Some(a) = &e.current
                && a.kind == Tool::Ruler
            {
                let offset = paint::Pos::from(r.start());
                let end = a.end + offset;
                let d = a.end - a.start;
                layer = layer
                    .child(path(vec![a.start + offset, end], scale, p.accent))
                    .child(badge(
                        end.x as f32 / scale + 8.,
                        end.y as f32 / scale - 12.,
                        format!(
                            "{:.0} px (Δ{}, {})",
                            d.len(),
                            d.x.abs() as i32,
                            d.y.abs() as i32
                        ),
                        p,
                    ));
            }
        }
        if self.active() {
            if e.contour.len() > 1 {
                let mut pts = e.contour.clone();
                if e.selected {
                    pts.push(pts[0])
                } else if e.shape == Shape::Polygon {
                    pts.push(e.cursor.into())
                }
                layer = layer.child(path(pts, scale, p.accent));
            }
            if !e.selected && b.contains(e.cursor) {
                let Pt { x, y } = e.cursor;
                layer = layer
                    .child(
                        place(rect(x, 0, x + 1, b.b), scale)
                            .bg(p.accent)
                            .opacity(0.42),
                    )
                    .child(
                        place(rect(0, y, b.r, y + 1), scale)
                            .bg(p.accent)
                            .opacity(0.42),
                    )
                    .child(self.loupe(scale, p, l));
            }
        }
        layer
    }
}
fn badge(x: f32, y: f32, text: String, p: Palette) -> Div {
    div()
        .absolute()
        .left(px(x))
        .top(px(y))
        .bg(p.toolbar)
        .border_1()
        .border_color(p.toolbar_line)
        .text_color(p.text)
        .font_family("Cascadia Mono")
        .text_size(px(12.))
        .px(px(9.))
        .py(px(3.))
        .rounded(px(6.))
        .child(text)
}
pub(super) fn canvas_cursor(e: &Editor, scale: f32) -> CursorStyle {
    use editor::SelectionHandle::*;
    match e.selection_handle(scale) {
        Some(TopLeft | BottomRight) => CursorStyle::ResizeUpLeftDownRight,
        Some(TopRight | BottomLeft) => CursorStyle::ResizeUpRightDownLeft,
        Some(Left | Right) => CursorStyle::ResizeLeftRight,
        Some(Top | Bottom) => CursorStyle::ResizeUpDown,
        Some(Move) => CursorStyle::PointingHand,
        None if e.selected && e.tool == Tool::None => CursorStyle::Arrow,
        None => CursorStyle::Crosshair,
    }
}
impl Render for Overlay {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let scale = w.scale_factor();
        self.refresh_preview(cx);
        let e = &self.editor;
        let mut content = div()
            .relative()
            .size_full()
            .overflow_hidden()
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key))
            .child(
                img(self.frame.image.clone())
                    .absolute()
                    .size_full()
                    .object_fit(ObjectFit::Fill),
            )
            .child(self.decorations(scale, p, lang(cx)))
            .child(
                div()
                    .id("capture-canvas")
                    .absolute()
                    .size_full()
                    .cursor(canvas_cursor(e, scale))
                    .on_mouse_move(cx.listener(Self::motion))
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::down))
                    .on_mouse_down(MouseButton::Right, cx.listener(Self::down))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::up))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(Self::up)),
            );
        if self.active() {
            if e.selected {
                content = content.child(self.tools(scale, p, cx));
                if let Some(start) = e.text_at
                    && let Some(input) = &self.text
                {
                    let p = start.pixel() + e.region.start();
                    content = content.child(
                        div()
                            .occlude()
                            .absolute()
                            .left(px((p.x as f32 / scale)
                                .min(e.screen.w() as f32 / scale - 210.)
                                .max(0.)))
                            .top(px((p.y as f32 / scale)
                                .min(e.screen.h() as f32 / scale - 38.)
                                .max(0.)))
                            .w(px(206.))
                            .child(Input::new(input).aria_label(t(cx, "ov.tool_text"))),
                    );
                }
            } else if !e.dragging() {
                content = content.child(self.shapes(p, cx))
            }
        }
        content
    }
}
