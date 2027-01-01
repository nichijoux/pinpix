use super::*;
mod command;
mod drag;
pub(super) use command::Commands;
pub(super) use drag::Drag;

// Measure the command area as the first item in the same scroll context.
// Create controls for visible history rows only, sharing a single entry
// between the actions of each row. PNG buffers stay in History.
impl Panel {
    pub(super) fn home(&mut self, p: Palette, cx: &mut Context<Self>) -> Div {
        let history = state(cx).history.entries();
        let count = history.len();
        let total = count.div_ceil(2) + 1;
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

        let render = cx.processor(move |this, i: usize, w, cx| {
            let line = col().w_full().px(px(26.)).pb(px(if i + 1 == total {
                28.
            } else if i == 0 {
                12.
            } else {
                14.
            }));
            if i == 0 {
                line.pt(px(18.))
                    .gap(px(18.))
                    .child(row().px(px(4.)).h(px(29.)).child(this.motion.title(0, cx)))
                    .child(this.commands(p, w, cx))
                    .into_any()
            } else {
                let mut pair = row().gap(px(14.));
                for index in [2 * i - 2, 2 * i - 1] {
                    pair = match state(cx).history.entries().get(index).cloned() {
                        Some(entry) => pair.child(this.history_row(std::rc::Rc::new(entry), p, cx)),
                        None => pair.child(div().flex_1()),
                    };
                }
                line.child(pair).into_any()
            }
        });
        col()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(self.drag.tracker())
            .child(list(self.home_list.clone(), render).flex_1().w_full())
    }
    fn commands(&mut self, p: Palette, w: &Window, cx: &mut Context<Self>) -> Div {
        let s = state(cx);
        let history = s.history.entries();
        let l = lang(cx);
        let mut capture = col().gap(px(12.));
        let shortcuts = s.settings.hotkeys.entries();
        let command = |name: &'static str, i: usize, title: SharedString| {
            let button = button_row((name, i), title);
            let Some(&shortcut) = shortcuts.get(i).filter(|s| !s.is_empty()) else {
                return button;
            };
            let hint = SharedString::from(shortcut.to_owned());
            button.aria_description(hint.clone()).tooltip(move |w, cx| {
                gpui_component::tooltip::Tooltip::new(hint.clone()).build(w, cx)
            })
        };
        let commands = [
            (0, "home.capture_rect"),
            (3, "home.capture_scroll"),
            (4, "home.capture_record"),
            (1, "home.pin_clipboard"),
        ];
        for pair in commands.chunks(2) {
            let mut cards = row().gap(px(12.));
            for &(i, key) in pair {
                let (label, face) =
                    self.command_faces
                        .face(w, p, SHORTCUTS[i].1, l.text(key), shortcuts[i]);
                cards = cards.child(
                    command("capture", i, label)
                        .bg(p.surface)
                        .rounded(px(18.))
                        .h(px(62.))
                        .px(px(16.))
                        .min_w_0()
                        .flex_1()
                        .hover(move |e| e.bg(if p.dark { p.elevated } else { rgb(0xfafafc) }))
                        .active(|e| e.opacity(0.78))
                        .child(face)
                        .on_click(move |_, _, cx| launch(i, cx)),
                );
            }
            capture = capture.child(cards);
        }
        let mut utilities = row().bg(p.surface).rounded(px(16.)).overflow_hidden();
        for (i, title) in [
            (5, SharedString::from(l.text("home.fullscreen"))),
            (
                6,
                l.format("home.delay_capture", &[&s.settings.delay_seconds])
                    .into(),
            ),
            (2, l.text("home.restore_pin").into()),
            (7, l.text("home.qrcode_tool").into()),
        ] {
            let ico = SHORTCUTS.get(i).map_or("qr-code", |s| s.1);
            if i != 5 {
                utilities = utilities.child(div().w(px(1.)).h(px(40.)).bg(p.divider));
            }
            utilities = utilities.child(
                command("utility", i, title.clone())
                    .flex_1()
                    .min_w_0()
                    .gap(px(7.))
                    .h(px(40.))
                    .justify_center()
                    .rounded(px(12.))
                    .hover(move |d| d.bg(p.hover))
                    .text_size(px(12.5))
                    .font_weight(FontWeight::MEDIUM)
                    .child(icon(ico, p.sub, 14.))
                    .child(div().truncate().child(title))
                    .on_click(move |_, _, cx| {
                        if i == 7 {
                            recognition::generator(cx)
                        } else {
                            launch(i, cx)
                        }
                    }),
            );
        }
        capture = capture.child(utilities);
        let (count, through) = s.pins.stats();
        if count > 0 {
            capture = capture.child(
                row()
                    .bg(if through == 0 {
                        p.surface
                    } else if p.dark {
                        rgba(0xf5a52426)
                    } else {
                        rgba(0xd9820b1c)
                    })
                    .rounded(px(16.))
                    .py(px(12.))
                    .px(px(16.))
                    .gap(px(8.))
                    .text_size(px(12.))
                    .child(well(p, "pin", 30., through == 0))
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
                            button("recover", l.text("home.disable_passthrough"), p, true)
                                .on_click(|_, _, cx| pins::recover(cx)),
                        )
                    })
                    .child(
                        button("close-all", l.text("home.close_all_pins"), p, false)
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
                    .px(px(6.))
                    .mt(px(8.))
                    .h(px(28.))
                    .text_size(px(12.))
                    .text_color(p.muted)
                    .font_weight(FontWeight::MEDIUM)
                    .justify_between()
                    .child(lang(cx).format("home.recent_captures", &[&history.len()]))
                    .when(!history.is_empty(), |d| {
                        d.child(
                            pill("clear", "trash", lang(cx).text("home.clear"), p)
                                .bg(rgba(0x00000000))
                                .on_click(|_, _, cx| {
                                    edit(cx).history.clear();
                                    super::refresh_home(cx)
                                }),
                        )
                    }),
            )
            .when(history.is_empty(), |page| {
                page.child(
                    col()
                        .items_center()
                        .justify_center()
                        .gap(px(10.))
                        .py(px(36.))
                        .w_full()
                        .bg(p.surface)
                        .rounded(px(18.))
                        .child(icon("images", Rgba { a: 0.55, ..p.muted }, 48.).w(px(72.)))
                        .child(
                            caption(12.5, p.muted)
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
            .or_insert_with(|| render_borrowed(&e.thumb))
            .clone();
        let id = e.id;
        let pin = e.clone();
        let pin_action = e.clone();
        let copy = e.clone();
        let start = self.drag.clone();
        let pressed = self.drag.clone();
        let export_entry: fn(&mut App, Arc<RgbaImage>) = |cx, img| preview::show(cx, img, &[]);
        let actions = [
            ("save", "save", "home.export_preview", export_entry),
            ("ocr", "scan-text", "home.ocr", recognition::ocr),
            ("scan", "qr-code", "home.scan_qrcode", recognition::scan),
        ]
        .map(|(tag, name, key, done)| {
            let entry = e.clone();
            action(tag, id, name, key, p, cx)
                .on_click(move |_, _, cx| decode_entry(cx, &entry, done))
        });
        expanding_column()
            .gap(px(10.))
            .bg(p.surface)
            .p(px(10.))
            .rounded(px(18.))
            .child(
                div()
                    .id(("thumb", id))
                    .role(Role::Button)
                    .aria_label(l.format("home.pin_item_label", &[&e.title]))
                    .tab_stop(true)
                    .cursor_pointer()
                    .w_full()
                    .h(px(106.))
                    .p(px(8.))
                    .rounded(px(12.))
                    .overflow_hidden()
                    .bg(p.subtle)
                    .hover(move |el| el.bg(p.hover))
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .h(px(90.))
                            .child(fitted(thumb).absolute()),
                    )
                    .tooltip(tip("home.click_to_pin"))
                    .on_mouse_down(MouseButton::Left, move |ev, _, _| {
                        start.begin(pin.clone(), ev.position)
                    })
                    .on_click({
                        let entry = e.clone();
                        move |ev, _, cx| {
                            if pressed.released_on(id) || matches!(ev, ClickEvent::Keyboard(_)) {
                                pins::from_history(cx, &entry)
                            }
                        }
                    }),
            )
            .child(
                col()
                    .px(px(4.))
                    .gap(px(8.))
                    .child(
                        row()
                            .gap(px(6.))
                            .h(px(17.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_size(px(12.5))
                                    .child(e.title.clone()),
                            )
                            .child(mono(10.5, p.muted).child(format!(
                                "{}×{} · {}",
                                e.size.0,
                                e.size.1,
                                e.time.format("%H:%M")
                            ))),
                    )
                    .child(
                        row()
                            .gap(px(4.))
                            .child(
                                pill(("pin", id), "pin", l.text("home.pin"), p)
                                    .on_click(move |_, _, cx| pins::from_history(cx, &pin_action)),
                            )
                            .child(
                                pill(("copy", id), "copy", l.text("home.copy"), p)
                                    .on_click(move |_, _, cx| copy::entry(cx, &copy)),
                            )
                            .children(actions)
                            .child(div().flex_1())
                            .child(
                                action("delete", id, "trash", "home.delete_item", p, cx).on_click(
                                    move |_, _, cx| {
                                        edit(cx).history.remove(id);
                                        super::refresh_home(cx)
                                    },
                                ),
                            ),
                    ),
            )
    }
}
fn pill(id: impl Into<ElementId>, name: &str, label: &'static str, p: Palette) -> Stateful<Div> {
    button_row(id, label)
        .rounded_full()
        .gap(px(4.))
        .h(px(24.))
        .px(px(7.))
        .bg(p.subtle)
        .text_size(px(11.))
        .text_color(p.text)
        .whitespace_nowrap()
        .hover(move |d| d.bg(p.hover))
        .focus_visible(move |d| d.border_1().border_color(p.accent))
        .child(icon(name, p.sub, 12.))
        .child(label)
}
fn action(
    id: &'static str,
    entry: u64,
    name: &str,
    key: &'static str,
    p: Palette,
    cx: &App,
) -> Stateful<Div> {
    icon_button((id, entry), name, lang(cx).text(key), p, false)
        .size(px(24.))
        .rounded_full()
        .bg(p.subtle)
        .tooltip(tip(key))
}
fn decode_entry(cx: &App, entry: &history::Entry, done: fn(&mut App, Arc<RgbaImage>)) {
    let entry = entry.clone();
    run_background(
        cx,
        move || entry.decode(),
        move |cx, result| match result {
            Ok(image) => done(cx, Arc::new(image)),
            Err(e) => toast::show(cx, e.to_string()),
        },
    );
}
#[cfg(test)]
mod interaction;
