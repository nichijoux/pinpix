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
    let job = background(cx, None, async move { barcode::decode(&pixels) });
    cx.spawn(async move |cx| {
        let result = job.await;
        cx.update(|cx| {
            if !cx.has_global::<Desktop>() {
                return;
            }
            match result {
                Ok(code) => show(cx, Some(code)),
                Err(_) => toast::show(cx, t(cx, "barcode.not_found")),
            }
        })
    })
    .detach()
}
struct Codes {
    generated: bool,
    format: String,
    decoded: Entity<TextareaState>,
    source: Entity<InputState>,
    qr: Option<(Arc<RgbaImage>, Arc<RenderImage>)>,
}
fn show(cx: &mut App, code: Option<Code>) {
    let options = tool_options(
        cx,
        format!("PinPix · {}", t(cx, "barcode.win_title")),
        460.,
        420.,
        420.,
        380.,
    );
    open(options, cx, move |w, cx| {
        let view = cx.new(|cx: &mut Context<Codes>| {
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
                let content = input.read(cx).value();
                if last == content.as_ref() {
                    return;
                }
                last = content.to_string();
                this.regenerate(cx)
            })
            .detach();
            cx.on_release(|this, cx| {
                if let Some((_, texture)) = this.qr.take() {
                    cx.drop_image(texture, None)
                }
            })
            .detach();
            let mut codes = Codes {
                generated,
                format,
                decoded,
                source,
                qr: None,
            };
            codes.regenerate(cx);
            codes
        });
        cx.new(|cx| Root::new(view, w, cx))
    })
}
impl Codes {
    fn regenerate(&mut self, cx: &mut Context<Self>) {
        let content = self.source.read(cx).value();
        if let Ok(code) = barcode::qr(&content, 220) {
            let texture = render_image(code.clone());
            if let Some((_, old)) = self.qr.replace((Arc::new(code), texture)) {
                cx.drop_image(old, None)
            }
            cx.notify();
        }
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
        let weak = cx.weak_entity();
        let options = segment(
            "barcode-tab",
            vec![t(cx, "barcode.results"), t(cx, "barcode.generate")],
            usize::from(self.generated),
            p,
            move |i, cx| {
                let _ = weak.update(cx, |v, cx| {
                    v.generated = i == 1;
                    cx.notify()
                });
            },
        );
        let view = surface(p).child(
            row()
                .justify_between()
                .child(tool_heading("qr-code", t(cx, "barcode.heading"), p))
                .child(options),
        );
        if !self.generated {
            return view
                .when(!self.format.is_empty(), |el| {
                    el.child(
                        row().child(badge(lang(cx).format("barcode.format", &[&self.format]), p)),
                    )
                })
                .child(
                    div().flex_1().min_h_0().child(
                        Textarea::new(&self.decoded)
                            .aria_label(t(cx, "barcode.results"))
                            .h(relative(1.))
                            .w_full(),
                    ),
                )
                .child(row().justify_end().child(actions(
                    &self.decoded,
                    ["barcode.pin_text", "barcode.copy_content"],
                    p,
                    cx,
                )));
        }
        view.child(
            Input::new(&self.source)
                .id("qr-input")
                .aria_label(t(cx, "barcode.qrcode")),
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
                    .when_some(self.qr.as_ref(), |el, (_, texture)| {
                        el.child(
                            img(texture.clone())
                                .size_full()
                                .object_fit(ObjectFit::Contain),
                        )
                    }),
            ),
        )
        .child(
            row()
                .justify_center()
                .gap(px(8.))
                .child(
                    labeled_button("pin", "pin", t(cx, "barcode.pin_image"), p, false)
                        .on_click(cx.listener(|this, _, _, cx| this.use_image(true, cx))),
                )
                .child(
                    labeled_button("copy", "copy", t(cx, "barcode.copy_qrcode"), p, true)
                        .on_click(cx.listener(|this, _, _, cx| this.use_image(false, cx))),
                ),
        )
    }
}

#[cfg(test)]
mod checks {
    use super::*;
    use std::prelude::v1::test;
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
