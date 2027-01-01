use super::*;
use gpui_component::input::{Input, InputState};
use pinpix::{
    barcode::{self, Code},
    geometry::pt,
    pin::Transform,
};

pub(in crate::desktop) fn generator(cx: &mut App) {
    show(cx, None)
}
pub(in crate::desktop) fn scan(cx: &mut App, pixels: Arc<RgbaImage>) {
    toast::show(cx, t(cx, "barcode.scanning"));
    run_background(
        cx,
        move || barcode::decode(&pixels),
        |cx, result| match result {
            Ok(code) => show(cx, Some(code)),
            Err(_) => toast::show(cx, t(cx, "barcode.not_found")),
        },
    )
}
struct Codes {
    generated: bool,
    format: String,
    decoded: Entity<TextareaState>,
    source: Entity<InputState>,
    qr: Option<(Arc<RgbaImage>, Arc<RenderImage>)>,
}
fn show(cx: &mut App, code: Option<Code>) {
    open_tool(
        lang(cx).text("barcode.win_title"),
        [460., 420., 420., 380.],
        cx,
        move |w, cx: &mut Context<Codes>| {
            let (format, text) = code.map(|c| (c.format, c.text)).unwrap_or_default();
            let generated = text.is_empty();
            let mut last = if generated {
                "https://pinpix.local".into()
            } else {
                text.clone()
            };
            let decoded = cx.new(|cx| TextareaState::new(w, cx).default_value(text));
            let source = cx.new(|cx| {
                InputState::new(w, cx)
                    .placeholder("https://…")
                    .default_value(last.clone())
            });
            cx.observe(&decoded, |_, _, cx| cx.notify()).detach();
            cx.observe(&source, move |this, input, cx| {
                let content = input.read(cx).text();
                if content == &last {
                    return;
                }
                last = content.into();
                this.regenerate(cx)
            })
            .detach();
            cx.on_release(|this, cx| this.clear(cx)).detach();
            let mut codes = Codes {
                generated,
                format,
                decoded,
                source,
                qr: None,
            };
            if generated {
                codes.regenerate(cx);
            }
            codes
        },
    )
}
impl Codes {
    fn clear(&mut self, cx: &mut App) {
        if let Some((_, texture)) = self.qr.take() {
            cx.drop_image(texture, None)
        }
    }
    fn regenerate(&mut self, cx: &mut Context<Self>) {
        self.clear(cx);
        let text = std::borrow::Cow::<str>::from(self.source.read(cx).text());
        self.qr = barcode::qr(&text, 220).ok().map(|code| {
            let texture = render_borrowed(&code);
            (Arc::new(code), texture)
        });
        cx.notify();
    }
    fn use_image(&self, pin: bool, cx: &mut App) {
        if let Some((base, _)) = &self.qr {
            if pin {
                pins::show(
                    cx,
                    Payload::Image {
                        base: base.clone(),
                        original: None,
                    },
                    Transform {
                        position: pt(200, 140),
                        ..Default::default()
                    },
                )
            } else {
                copy_image(cx, base.clone(), Some(t(cx, "barcode.qrcode")))
            }
        }
    }
}
impl Render for Codes {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let l = lang(cx);
        let options = segment(
            "barcode-tab",
            [l.text("barcode.results"), l.text("barcode.generate")],
            usize::from(self.generated),
            cx,
            |this, i, cx| {
                this.generated = i == 1;
                if this.generated && this.qr.is_none() {
                    this.regenerate(cx);
                }
                cx.notify()
            },
        );
        let view =
            surface(p).child(tool_header("qr-code", l.text("barcode.heading"), p).child(options));
        if !self.generated {
            return view
                .when(!self.format.is_empty(), |el| {
                    el.child(row().child(badge(l.format("barcode.format", &[&self.format]), p)))
                })
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .child(text_area(&self.decoded, l.text("barcode.results"))),
                )
                .child(row().justify_end().child(actions(
                    &self.decoded,
                    ["barcode.pin_text", "barcode.copy_content"],
                    p,
                    cx,
                )));
        }
        let action = |id: &'static str, label: &'static str, pin: bool| {
            labeled_button(id, id, l.text(label), p, !pin)
                .when(self.qr.is_none(), |el| {
                    el.opacity(0.45).cursor_default().tab_stop(false)
                })
                .when(self.qr.is_some(), |el| {
                    el.on_click(cx.listener(move |this, _, _, cx| this.use_image(pin, cx)))
                })
        };
        view.child(
            Input::new(&self.source)
                .id("qr-input")
                .aria_label(l.text("barcode.qrcode")),
        )
        .child(
            row().justify_center().flex_1().min_h_0().child(
                div()
                    .h_full()
                    .max_h(px(200.))
                    .w(px(200.))
                    .bg(rgb(0xffffff))
                    .rounded(px(14.))
                    .p(px(8.))
                    .when(self.qr.is_none(), |el| {
                        let msg = if self.source.read(cx).text().len() == 0 {
                            l.pick("请输入二维码内容", "Enter text to generate a QR code")
                        } else {
                            l.pick(
                                "无法生成二维码，请缩短内容",
                                "Cannot generate a QR code. Try shorter text.",
                            )
                        };
                        el.flex()
                            .items_center()
                            .justify_center()
                            .text_center()
                            .text_color(rgb(0x535860))
                            .child(msg)
                    })
                    .when_some(self.qr.as_ref(), |el, (_, texture)| {
                        el.child(fitted(texture.clone()))
                    }),
            ),
        )
        .child(
            row()
                .justify_center()
                .gap(px(8.))
                .child(action("pin", "barcode.pin_image", true))
                .child(action("copy", "barcode.copy_qrcode", false)),
        )
    }
}

#[cfg(test)]
mod checks {
    use super::*;
    use std::prelude::v1::test;
    #[test]
    fn rejected_input_never_publishes_the_previous_qr() {
        probe::run(async |cx| {
            cx.update(generator);
            probe::until(cx, |cx| !cx.windows().is_empty()).await;
            let (h, v) = cx.update(|cx| {
                let h = cx.windows()[0];
                (h, probe::root::<Codes>(h, cx))
            });
            for invalid in [String::new(), "汉".repeat(4096)] {
                for value in [invalid, "new content".to_owned()] {
                    let valid = value == "new content";
                    cx.update(|cx| {
                        h.update(cx, |_, w, cx| {
                            let source = v.read(cx).source.clone();
                            source.update(cx, |input, cx| input.set_value(value, w, cx));
                        })
                        .unwrap();
                    });
                    probe::tick(cx).await;
                    cx.update(|cx| {
                        let codes = v.read(cx);
                        if valid {
                            assert_eq!(
                                barcode::decode(&codes.qr.as_ref().unwrap().0).unwrap().text,
                                "new content"
                            );
                        } else {
                            assert!(codes.qr.is_none());
                            v.update(cx, |codes, cx| {
                                codes.use_image(true, cx);
                                codes.use_image(false, cx);
                            });
                            assert!(state(cx).clipboard_tail.is_none());
                            assert_eq!(state(cx).pins.stats(), (0, 0));
                        }
                    });
                }
            }
            cx.update(|cx| close(Some(h), cx));
        });
    }
    #[test]
    fn regenerate_and_copy() {
        probe::run(async |cx| {
            cx.update(|cx| {
                show(
                    cx,
                    Some(Code {
                        format: "CODE_128".into(),
                        text: "detected".into(),
                    }),
                )
            });
            probe::until(cx, |cx| !cx.windows().is_empty()).await;
            let (h, v) = cx.update(|cx| {
                let h = cx.windows()[0];
                (h, probe::root::<Codes>(h, cx))
            });
            cx.update(|cx| {
                assert_eq!(v.read(cx).decoded.read(cx).value().as_ref(), "detected");
                assert!(!v.read(cx).generated);
                v.update(cx, |this, cx| {
                    this.generated = true;
                    cx.notify()
                });
                h.update(cx, |_, w, cx| {
                    v.read(cx)
                        .source
                        .clone()
                        .update(cx, |source, cx| source.set_value("截图 PinPix 2026", w, cx))
                })
                .unwrap();
            });
            probe::tick(cx).await;
            cx.update(|cx| {
                v.update(cx, |this, cx| {
                    let pixels = &this.qr.as_ref().unwrap().0;
                    assert_eq!(pixels.dimensions(), (220, 220));
                    assert_eq!(barcode::decode(pixels).unwrap().text, "截图 PinPix 2026");
                    this.use_image(true, cx);
                    assert!(state(cx).history.entries().is_empty());
                    this.use_image(false, cx);
                });
            });
            probe::until(cx, |cx| {
                state(cx).pins.stats().0 == 1 && state(cx).history.entries().len() == 1
            })
            .await;
            cx.update(|cx| {
                let item = &state(cx).history.entries()[0];
                assert_eq!(
                    barcode::decode(&item.decode().unwrap()).unwrap().text,
                    "截图 PinPix 2026"
                );
                assert_eq!(item.title, t(cx, "barcode.qrcode"));
                close(Some(h), cx);
                pins::close_all(cx);
            });
            drop(v);
            probe::until(cx, |cx| state(cx).pins.stats().0 == 0).await;
        })
    }
}
