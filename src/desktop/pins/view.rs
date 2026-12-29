use super::*;

impl Pin {
    fn annotator(&self, p: Palette, cx: &Context<Self>) -> Div {
        let mut bar = row()
            .absolute()
            .bottom(px(8.))
            .left(px(8.))
            .h(px(32.))
            .px(px(6.))
            .gap(px(3.))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .bg(p.surface)
            .rounded(px(10.))
            .shadow_md();
        for (key, name, tool) in [
            ("pin.annotate_arrow", "move-up-right", Tool::Arrow),
            ("pin.annotate_brush", "pencil", Tool::Brush),
            ("pin.annotate_rect", "square", Tool::Rect),
        ] {
            bar = bar.child(
                icon_button(key, name, t(cx, key), p, self.tool == tool)
                    .size(px(24.))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.tool = tool;
                        cx.notify()
                    })),
            )
        }
        let undo = icon_button(
            "pin.annotate_undo",
            "undo-2",
            t(cx, "pin.annotate_undo"),
            p,
            false,
        )
        .size(px(24.))
        .when(self.marks.is_empty(), |el| {
            el.cursor_default().opacity(0.45)
        })
        .when(!self.marks.is_empty(), |el| {
            el.on_click(cx.listener(|this, _, w, cx| this.action(Action::Undo, w, cx)))
        });
        bar.child(div().w(px(1.)).h(px(14.)).mx(px(2.)).bg(p.line))
            .child(undo)
            .child(
                button("pin.annotate_done", t(cx, "pin.annotate_done"), p, true)
                    .h(px(22.))
                    .px(px(8.))
                    .text_size(px(11.5))
                    .child(icon("check", rgb(0xffffff), 12.))
                    .on_click(cx.listener(|this, _, w, cx| this.action(Action::Annotate, w, cx))),
            )
    }
    fn card_view(&self, w: &Window, p: Palette, cx: &Context<Self>) -> Div {
        let fill = col()
            .size_full()
            .bg(p.surface)
            .overflow_hidden()
            .rounded(px(11.));
        if self.small {
            return fill
                .justify_center()
                .items_center()
                .child(match &self.card {
                    Payload::Image { .. } => img(self.texture.as_ref().unwrap().clone())
                        .size_full()
                        .object_fit(ObjectFit::Contain)
                        .into_any_element(),
                    Payload::File(_) => icon("file", p.accent, 28.).into_any_element(),
                    Payload::Text(_) => icon("text-align-start", p.accent, 28.).into_any_element(),
                    Payload::Color([r, g, b]) => div()
                        .size_full()
                        .bg(rgb(u32::from_be_bytes([0, *r, *g, *b])))
                        .into_any_element(),
                });
        }
        match &self.card {
            Payload::Image { .. } => {
                let mut view = div()
                    .relative()
                    .size_full()
                    .child(
                        img(self.texture.as_ref().unwrap().clone())
                            .absolute()
                            .size_full()
                            .object_fit(ObjectFit::Fill),
                    )
                    .child(self.draw_marks(w, p));
                if self.annotating
                    && w.viewport_size().width >= px(200.)
                    && w.viewport_size().height >= px(56.)
                {
                    view = view.child(self.annotator(p, cx));
                }
                view
            }
            Payload::Text(text) => fill
                .child(gpui_base::TextSelectionLayer)
                .p(px(15.))
                .gap(px(7.))
                .child(
                    row()
                        .gap(px(6.))
                        .text_size(px(12.))
                        .text_color(p.sub)
                        .child(icon("type", p.accent, 14.))
                        .child(t(cx, "pin.text_card")),
                )
                .child(
                    div()
                        .id("note")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .text_size(px(14.))
                        .line_height(px(22.))
                        .child(gpui_base::SelectableText::new("pin-text", text.clone())),
                ),
            Payload::Color(color) => {
                let mut card = fill.p(px(12.)).gap(px(4.)).child(
                    div()
                        .w_full()
                        .h(px(54.))
                        .rounded(px(8.))
                        .bg(rgb(u32::from_be_bytes([0, color[0], color[1], color[2]]))),
                );
                for (i, value) in paint::color_forms(*color).into_iter().enumerate() {
                    card = card.child(
                        row()
                            .id(("copy", i))
                            .h(px(25.))
                            .justify_between()
                            .px(px(5.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .child(
                                div()
                                    .text_color(p.muted)
                                    .child(["HEX", "RGB", "HSV", "HSL"][i]),
                            )
                            .child(value.clone())
                            .hover(move |el| el.bg(p.hover))
                            .on_click(move |_, _, cx| copy_color(cx, &value)),
                    );
                }
                card
            }
            Payload::File(path) => fill.justify_center().p(px(14.)).child(
                row().gap(px(12.)).child(icon("file", p.accent, 27.)).child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(4.))
                        .child(
                            div().truncate().child(
                                path.file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .into_owned(),
                            ),
                        )
                        .child(
                            div()
                                .text_color(p.sub)
                                .text_size(px(12.))
                                .child(self.info.clone()),
                        ),
                ),
            ),
        }
    }
}
impl Render for Pin {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let card = self.card_view(w, p, cx);
        div()
            .id("pin")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .text_size(px(14.))
            .text_color(p.text)
            .cursor(if self.annotating {
                CursorStyle::Crosshair
            } else if self.hover_word || self.selecting.is_some() {
                CursorStyle::IBeam
            } else {
                CursorStyle::Arrow
            })
            .on_key_down(cx.listener(Self::key))
            .on_scroll(cx.listener(Self::scroll))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, _| this.right = true),
            )
            .on_mouse_up_out(
                MouseButton::Right,
                cx.listener(|this, _, _, _| this.right = false),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    if std::mem::take(&mut this.right) {
                        this.menu(cx)
                    }
                }),
            )
            .on_mouse_down(MouseButton::Left, cx.listener(Self::down))
            .on_mouse_move(cx.listener(Self::motion))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::up))
            .on_hover(cx.listener(|this, over, _, cx| {
                if !over && this.hover_word && this.selecting.is_none() {
                    this.hover_word = false;
                    cx.notify()
                }
            }))
            .child(card)
            .when_some(
                self.hud.clone().filter(|_| {
                    self.card.image().is_some()
                        && !self.small
                        && w.viewport_size().width >= px(72.)
                        && w.viewport_size().height >= px(40.)
                }),
                |el, text| {
                    el.child(
                        div()
                            .absolute()
                            .top(px(8.))
                            .right(px(8.))
                            .rounded_full()
                            .h(px(22.))
                            .line_height(px(22.))
                            .text_size(px(10.5))
                            .bg(rgba(0x16171bd0))
                            .text_color(rgb(0xffffff))
                            .px(px(8.))
                            .child(text),
                    )
                },
            )
    }
}
