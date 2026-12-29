use super::view::rgb24;
use super::*;
use pinpix::editor::SWATCHES;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Action {
    Mark(Tool),
    More,
    Undo,
    Redo,
    Export,
    Pin,
    Copy,
    Cancel,
}
pub(super) const PRIMARY: &[(Action, &str, &str)] = &[
    (Action::Mark(Tool::Rect), "square", "ov.tool_rect"),
    (Action::Mark(Tool::Ellipse), "circle", "ov.tool_ellipse"),
    (Action::Mark(Tool::Arrow), "move-up-right", "ov.tool_arrow"),
    (Action::Mark(Tool::Brush), "pencil", "ov.tool_brush"),
    (
        Action::Mark(Tool::Highlight),
        "highlighter",
        "ov.tool_highlight",
    ),
    (Action::Mark(Tool::Text), "type", "ov.tool_text"),
    (Action::Mark(Tool::Step), "list-ordered", "ov.tool_step"),
    (Action::Mark(Tool::Mosaic), "grid-3x3", "ov.tool_mosaic"),
    (Action::More, "ellipsis", "ov.tool_more"),
    (Action::Undo, "undo-2", "ov.undo"),
    (Action::Redo, "redo-2", "ov.redo"),
    (Action::Pin, "pin", "ov.pin"),
    (Action::Export, "save", "ov.export"),
    (Action::Copy, "check", "ov.done"),
    (Action::Cancel, "x", "ov.cancel"),
];
const EXTRA: &[(Action, &str, &str)] = &[
    (
        Action::Mark(Tool::Select),
        "mouse-pointer-2",
        "ov.more_select",
    ),
    (Action::Mark(Tool::Spotlight), "focus", "ov.more_spotlight"),
    (
        Action::Mark(Tool::Polyline),
        "waypoints",
        "ov.more_polyline",
    ),
    (
        Action::Mark(Tool::Magnifier),
        "zoom-in",
        "ov.more_magnifier",
    ),
    (Action::Mark(Tool::Watermark), "stamp", "ov.more_watermark"),
    (Action::Mark(Tool::Blur), "droplets", "ov.more_blur"),
    (Action::Mark(Tool::Erase), "eraser", "ov.more_eraser"),
    (Action::Mark(Tool::Ruler), "ruler", "ov.more_ruler"),
];
fn bar(p: Palette) -> Div {
    row()
        .occlude()
        .rounded(px(15.))
        .bg(p.surface)
        .border_1()
        .border_color(p.line)
        .shadow_lg()
        .gap(px(2.))
        .p(px(5.))
        .text_size(px(12.))
        .text_color(p.text)
}
impl Overlay {
    pub(super) fn shapes(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut line = bar(p);
        for (shape, key) in [
            (Shape::Rectangle, "ov.shape_rect"),
            (Shape::Freehand, "ov.shape_free"),
            (Shape::Polygon, "ov.shape_poly"),
        ] {
            line = line.child(
                button(key, t(cx, key), p, self.editor.shape == shape).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.editor.choose_shape(shape);
                        this.desk.locked.set(false);
                        cx.notify()
                    },
                )),
            );
        }
        row()
            .absolute()
            .top(px(18.))
            .w_full()
            .justify_center()
            .child(line)
    }
    fn action(&mut self, a: Action, w: &mut Window, cx: &mut Context<Self>) {
        self.commit_text(a != Action::Cancel, w, cx);
        let opened = self.more;
        self.more = false;
        match a {
            Action::Mark(Tool::Watermark) => {
                self.editor.watermark(&state(cx).settings.watermark_text);
                let msg = t(cx, "toast.watermark_added");
                toast::show(cx, msg);
            }
            Action::Mark(tool) => self.editor.tool(tool),
            Action::More => self.more = !opened,
            Action::Undo => self.editor.undo(),
            Action::Redo => self.editor.redo(),
            Action::Copy => self.copy(cx),
            Action::Pin => {
                let image = Arc::new(self.finished(cx));
                let origin = self.editor.absolute().start();
                let title = lang(cx).pick("屏幕贴图", "Screen pin").to_owned();
                dismiss(cx);
                pins::captured(cx, image, origin, title)
            }
            Action::Export => {
                let base = Arc::new(self.editor.pixels(&self.frame.rgba));
                dismiss(cx);
                preview::show(cx, base, &self.editor.annotations);
            }
            Action::Cancel => dismiss(cx),
        }
        self.focus.focus(w, cx);
        cx.notify()
    }
    fn actions(
        &self,
        values: &[(Action, &str, &'static str)],
        p: Palette,
        cx: &Context<Self>,
    ) -> Div {
        let mut line = bar(p);
        for &(a, name, key) in values {
            let active = match a {
                Action::Mark(t) => self.editor.tool == t,
                Action::More => self.more,
                _ => false,
            };
            let label = t(cx, key);
            let item = icon_button(key, name, label.clone(), p, active)
                .tooltip(move |w, cx| {
                    gpui_component::tooltip::Tooltip::new(label.clone()).build(w, cx)
                })
                .on_click(cx.listener(move |this, _, w, cx| this.action(a, w, cx)));
            line = line.child(item.when(a == Action::Copy, |el| el.bg(p.soft)));
        }
        line
    }
    fn ink(&self, p: Palette, cx: &Context<Self>) -> Div {
        let mut line = bar(p);
        for (i, n) in [2, 4, 7].into_iter().enumerate() {
            line = line.child(
                row()
                    .id(("width", i))
                    .size(px(23.))
                    .justify_center()
                    .cursor_pointer()
                    .rounded(px(6.))
                    .when(self.editor.width == n as f64, |el| el.bg(p.soft))
                    .aria_label(lang(cx).format("ov.stroke_weight", &[&(n as f64)]))
                    .child(div().size(px(n as f32 + 2.)).rounded_full().bg(p.text))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.editor.width = n as f64;
                        this.editor.block = 2 * n + 6;
                        cx.notify();
                    })),
            );
        }
        for (i, c) in SWATCHES.into_iter().enumerate() {
            line = line.child(
                div()
                    .id(("ink", i))
                    .size(px(19.))
                    .rounded_full()
                    .cursor_pointer()
                    .bg(rgb24([c[0], c[1], c[2]]))
                    .border_1()
                    .border_color(p.line)
                    .aria_label(t(cx, "ov.color_swatch"))
                    .when(c == self.editor.ink, |el| {
                        el.border_2().border_color(p.accent)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.editor.set_ink(c);
                        cx.notify()
                    })),
            );
        }
        if matches!(self.editor.tool, Tool::Rect | Tool::Ellipse) {
            line = line.child(
                button(
                    "fill",
                    t(
                        cx,
                        if self.editor.filled {
                            "ov.filled"
                        } else {
                            "ov.stroked"
                        },
                    ),
                    p,
                    false,
                )
                .h(px(24.))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.editor.filled = !this.editor.filled;
                    cx.notify()
                })),
            );
        }
        line
    }
    pub(super) fn tools(&self, scale: f32, p: Palette, cx: &mut Context<Self>) -> Div {
        let e = &self.editor;
        let width = e.screen.w() as f32 / scale;
        let height = e.screen.h() as f32 / scale;
        let max_items = ((width - 28.) / 32.).floor().max(1.) as usize;
        let row_width = (max_items.min(PRIMARY.len()) as f32 * 32. + 12.)
            .max(360.)
            .min(width - 10.);
        let x = (e.region.r as f32 / scale - row_width).clamp(5., (width - row_width - 5.).max(5.));
        let show_ink = !matches!(e.tool, Tool::None | Tool::Ruler | Tool::Select);
        let rows = PRIMARY.len().div_ceil(max_items);
        let total = rows as f32 * 48. + if self.more || show_ink { 48. } else { 0. };
        let y = e.region.b as f32 / scale + 10.;
        let y = if y + total <= height {
            y
        } else {
            (e.region.t as f32 / scale - total - 10.).max(
                (height - total - 8.)
                    .min(e.region.b as f32 / scale - total - 10.)
                    .max(5.),
            )
        };
        let mut group = col()
            .absolute()
            .left(px(x))
            .top(px(y))
            .gap(px(5.))
            .items_end()
            .w(px(row_width));
        for chunk in PRIMARY.chunks(max_items) {
            group = group.child(self.actions(chunk, p, cx));
        }
        if self.more {
            group = group.child(self.actions(EXTRA, p, cx))
        } else if show_ink {
            group = group.child(self.ink(p, cx))
        }
        group
    }
}
