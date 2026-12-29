use super::*;

impl Pin {
    fn annotator(&self, p: Palette, cx: &Context<Self>) -> Div {
        let mut bar = row()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .bg(p.surface)
            .rounded(px(12.))
            .shadow_md()
            .p(px(4.))
            .gap(px(3.));
        for (key, name, tool) in [
            ("pin.annotate_arrow", "move-up-right", Tool::Arrow),
            ("pin.annotate_brush", "pencil", Tool::Brush),
            ("pin.annotate_rect", "square", Tool::Rect),
        ] {
            bar = bar.child(
                icon_button(key, name, t(cx, key), p, self.tool == tool).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.tool = tool;
                        cx.notify()
                    },
                )),
            )
        }
        for (i, c) in SWATCHES.into_iter().enumerate() {
            bar = bar.child(
                div()
                    .id(("color", i))
                    .cursor_pointer()
                    .rounded_full()
                    .size(px(16.))
                    .bg(rgb(u32::from_be_bytes([0, c[0], c[1], c[2]])))
                    .border_1()
                    .border_color(if c == self.ink { p.accent } else { p.line })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ink = c;
                        cx.notify()
                    })),
            )
        }
        for (key, name, a) in [
            ("pin.annotate_undo", "undo-2", Action::Undo),
            ("pin.annotate_done", "check", Action::Annotate),
        ] {
            bar = bar.child(
                icon_button(key, name, t(cx, key), p, false)
                    .on_click(cx.listener(move |this, _, w, cx| this.action(a, w, cx))),
            );
        }
        row()
            .absolute()
            .bottom(px(7.))
            .left(px(7.))
            .right(px(7.))
            .justify_center()
            .child(bar)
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
                    Payload::Text(_) => icon("text", p.accent, 28.).into_any_element(),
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
                if self.annotating {
                    view = view.child(self.annotator(p, cx));
                }
                view
            }
            Payload::Text(text) => fill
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
                        .child(text.clone()),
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
                            .on_click(move |_, _, cx| copy_text(cx, &value)),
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
            } else if self.hover_word {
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
            .child(card)
            .when_some(self.hud.clone(), |el, text| {
                el.child(
                    div()
                        .absolute()
                        .top(px(9.))
                        .left(px(9.))
                        .rounded(px(8.))
                        .bg(rgba(0x16171bd0))
                        .text_color(rgb(0xffffff))
                        .px(px(10.))
                        .py(px(5.))
                        .child(text),
                )
            })
    }
}
