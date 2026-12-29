use super::*;

// Measure the command area as the first item in the same scroll context.
// Create controls for visible history rows only, sharing a single entry
// between the actions of each row. PNG buffers stay in History.
impl Panel {
    pub(super) fn home(&mut self, p: Palette, cx: &mut Context<Self>) -> Div {
        let history = state(cx).history.entries();
        let count = history.len();
        let total = count + 1;
        let old = self.home_list.item_count();
        if total != old {
            self.home_list
                .splice(old.min(total)..old, total.saturating_sub(old));
        }
        for (_, image) in self
            .thumbs
            .extract_if(|id, _| !history.iter().any(|e| e.id == *id))
            .collect::<Vec<_>>()
        {
            cx.defer(move |cx| cx.drop_image(image, None));
        }

        let render = cx.processor(move |this, i: usize, _, cx| {
            let line = col()
                .w_full()
                .px(px(27.))
                .pb(px(if i == count { 28. } else { 12. }));
            if i == 0 {
                line.gap(px(18.))
                    .child(this.motion.title(0, cx))
                    .child(this.commands(p, cx))
                    .into_any()
            } else if let Some(row) = state(cx).history.entries().get(i - 1).cloned() {
                line.child(this.history_row(std::rc::Rc::new(row), p, cx))
                    .into_any()
            } else {
                line.into_any()
            }
        });
        col()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(list(self.home_list.clone(), render).flex_1().w_full())
    }
    fn commands(&mut self, p: Palette, cx: &mut Context<Self>) -> Div {
        let s = state(cx);
        let history = s.history.entries();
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
                        .on_click(move |_, _, cx| launch(i, cx)),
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
            (2, "rotate-ccw-clock", l.t("home.restore_pin")),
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
                    .on_click(move |_, _, cx| launch(i, cx)),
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
        col()
            .gap(px(12.))
            .child(capture)
            .child(
                row()
                    .justify_between()
                    .mt(px(12.))
                    .child(lang(cx).format("home.recent_captures", &[&history.len()]))
                    .when(!history.is_empty(), |d| {
                        d.child(button("clear", t(cx, "home.clear"), p, false).on_click(
                            |_, _, cx| {
                                edit(cx).history.clear();
                                cx.refresh_windows()
                            },
                        ))
                    }),
            )
            .when(history.is_empty(), |page| {
                page.child(
                    col()
                        .items_center()
                        .justify_center()
                        .gap(px(10.))
                        .py(px(30.))
                        .w_full()
                        .bg(p.surface)
                        .rounded(px(16.))
                        .child(icon("images", Rgba { a: 0.55, ..p.muted }, 40.))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(p.muted)
                                .child(l.format("home.empty_hint", &[&s.settings.hotkeys.capture])),
                        ),
                )
            })
    }
    fn history_row(
        &mut self,
        e: std::rc::Rc<history::Entry>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let l = lang(cx);
        let thumb = self
            .thumbs
            .entry(e.id)
            .or_insert_with(|| render_image((*e.thumb).clone()))
            .clone();
        let id = e.id;
        let export = e.clone();
        let pin = e.clone();
        let pin_action = e.clone();
        let drag = e.clone();
        let ocr = e.clone();
        let scan = e.clone();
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
                                pinpix::native::drag::enqueue(state(cx).host.hwnd, (*drag).clone())
                            }
                        }
                    }))
                    .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                        if this.drag_start.take().is_some() || matches!(ev, ClickEvent::Keyboard(_))
                        {
                            pins::from_history(cx, &pin)
                        }
                    })),
            )
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(4.))
                    .child(div().truncate().child(e.title.clone()))
                    .child(
                        div()
                            .text_color(p.muted)
                            .text_size(px(11.))
                            .truncate()
                            .child(format!(
                                "{}×{} · {}",
                                e.size.0,
                                e.size.1,
                                e.time.format("%H:%M")
                            )),
                    ),
            )
            .child(
                button(("pin", id), l.t("home.pin"), p, false)
                    .on_click(move |_, _, cx| pins::from_history(cx, &pin_action)),
            )
            .child(
                icon_button(("ocr", id), "scan-text", t(cx, "home.ocr"), p, false).on_click(
                    move |_, _, cx| {
                        if let Ok(image) = ocr.decode() {
                            recognition::ocr(cx, Arc::new(image))
                        }
                    },
                ),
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
                icon_button(("save", id), "save", t(cx, "home.export_preview"), p, false).on_click(
                    move |_, _, cx| {
                        if let Ok(image) = export.decode() {
                            preview::show(cx, Arc::new(image), &[])
                        }
                    },
                ),
            )
            .child(
                button(("copy", id), t(cx, "home.copy"), p, false)
                    .on_click(move |_, _, cx| copy_entry(cx, &e)),
            )
            .child(
                icon_button(("delete", id), "trash", t(cx, "home.delete_item"), p, false).on_click(
                    move |_, _, cx| {
                        edit(cx).history.remove(id);
                        cx.refresh_windows()
                    },
                ),
            )
    }
}

fn copy_entry(cx: &mut App, entry: &history::Entry) {
    let s = state(cx);
    let result = entry
        .decode()
        .map_err(anyhow::Error::from)
        .and_then(|image| {
            if s.system_integration {
                clipboard::write_image(s.host.hwnd, &image, &entry.png)?;
            }
            Ok(())
        });
    let message = match result {
        Ok(()) => t(cx, "toast.copied"),
        Err(e) => lang(cx).format("toast.copy_failed", &[&e]),
    };
    toast::show(cx, message)
}
#[cfg(test)]
mod interaction;
