//! Local recognition and editable result windows. No network provider is
//! involved in reading a picture, selecting text, or applying a mosaic.
mod codes;
mod manager;
use super::{kit::*, *};
pub(super) use codes::{generator, scan};
use gpui_component::{
    Root,
    input::{Textarea, TextareaState},
};
pub(super) use manager::Local;
use pinpix::{
    ocr::{Engine, Service},
    pin::Payload,
    task::Cancel,
};

pub(super) fn selected(cx: &App) -> (Service, Engine) {
    let s = state(cx);
    (
        s.local.service.clone(),
        Engine::parse(&s.settings.ocr_engine),
    )
}
fn surface(p: Palette) -> Div {
    col()
        .size_full()
        .p(px(20.))
        .gap(px(14.))
        .bg(p.bg)
        .text_color(p.text)
        .text_size(px(14.))
}
fn heading(name: &'static str, title: String, p: Palette) -> Div {
    row()
        .gap(px(9.))
        .child(icon(name, p.accent, 20.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(15.))
        .child(title)
}
fn badge(text: String, p: Palette) -> Div {
    div()
        .px(px(9.))
        .py(px(4.))
        .rounded(px(10.))
        .bg(p.soft)
        .text_size(px(12.))
        .text_color(p.accent)
        .child(text)
}
fn actions(field: &Entity<TextareaState>, labels: [&'static str; 2], p: Palette, cx: &App) -> Div {
    let mut buttons = row().gap(px(8.));
    for (i, label) in labels.into_iter().enumerate() {
        let input = field.clone();
        let enabled = !field.read(cx).value().is_empty();
        buttons = buttons.child(
            button(label, t(cx, label), p, i == 1)
                .when(!enabled, |v| v.opacity(0.45))
                .when(enabled, |v| {
                    v.on_click(move |_, _, cx| {
                        let value = input.read(cx).value();
                        if !value.is_empty() {
                            if i == 0 {
                                pins::open_card(cx, Payload::Text(value.to_string()))
                            } else {
                                copy_text(cx, &value)
                            }
                        }
                    })
                }),
        )
    }
    buttons
}
pub(super) fn ocr(cx: &mut App, img: Arc<RgbaImage>) {
    let opts = tool_options(
        cx,
        format!("PinPix · {}", t(cx, "ocr.win_title")),
        620.,
        420.,
        520.,
        360.,
    );
    let (service, kind) = selected(cx);
    open(opts, cx, move |w, cx| {
        let view = cx.new(|cx: &mut Context<Results>| {
            let thumb = render_image(history::thumbnail(&img, 360, 260));
            let input = cx.new(|cx| TextareaState::new(w, cx));
            cx.observe(&input, |_, _, cx| cx.notify()).detach();
            let stop = Cancel::default();
            let token = stop.clone();
            let source = img.clone();
            let job = background(cx, Some(token.clone()), async move {
                service.recognize(kind, &source, &token)
            });
            cx.spawn_in(w, async move |weak, cx| {
                let result = job.await;
                let _ = cx.update(|w, cx| {
                    if !cx.has_global::<Desktop>() {
                        return;
                    }
                    let _ = weak.update(cx, |view, cx| {
                        view.busy = false;
                        match result {
                            Err(e) => view.error = e.to_string(),
                            Ok(got) if got.text.trim().is_empty() => {
                                view.error = t(cx, "ocr.no_text")
                            }
                            Ok(got) => view
                                .input
                                .update(cx, |field, cx| field.set_value(got.text, w, cx)),
                        }
                        cx.notify();
                    });
                });
            })
            .detach();
            cx.on_release(|view, cx| {
                view.stop.cancel();
                cx.drop_image(view.thumb.clone(), None);
            })
            .detach();
            Results {
                img,
                thumb,
                input,
                stop,
                busy: true,
                error: String::new(),
            }
        });
        cx.new(|cx| Root::new(view, w, cx))
    });
}
struct Results {
    img: Arc<RgbaImage>,
    thumb: Arc<RenderImage>,
    input: Entity<TextareaState>,
    stop: Cancel,
    busy: bool,
    error: String,
}
impl Render for Results {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let right = col()
            .flex_1()
            .h_full()
            .min_w_0()
            .rounded(px(12.))
            .bg(p.surface);
        let right = if self.busy || !self.error.is_empty() {
            right
                .p(px(15.))
                .justify_center()
                .items_center()
                .gap(px(8.))
                .text_color(if self.busy { p.muted } else { p.danger })
                .child(icon(
                    if self.busy {
                        "scan-text"
                    } else {
                        "circle-alert"
                    },
                    p.sub,
                    24.,
                ))
                .child(if self.busy {
                    t(cx, "ocr.recognizing")
                } else {
                    self.error.clone()
                })
        } else {
            right.child(
                Textarea::new(&self.input)
                    .aria_label(t(cx, "ocr.heading"))
                    .h(relative(1.))
                    .w_full(),
            )
        };
        surface(p)
            .child(
                row()
                    .justify_between()
                    .child(heading("scan-text", t(cx, "ocr.heading"), p))
                    .child(badge(t(cx, "ocr.privacy_badge"), p)),
            )
            .child(
                row()
                    .flex_1()
                    .min_h_0()
                    .gap(px(14.))
                    .child(
                        div()
                            .w(px(210.))
                            .h_full()
                            .rounded(px(12.))
                            .overflow_hidden()
                            .p(px(6.))
                            .bg(p.surface)
                            .child(
                                img(self.thumb.clone())
                                    .size_full()
                                    .object_fit(ObjectFit::Contain),
                            ),
                    )
                    .child(right),
            )
            .child(
                row()
                    .justify_between()
                    .child(
                        button("translate", t(cx, "ov.ai_translate"), p, false)
                            .child(icon("languages", p.accent, 15.))
                            .on_click(cx.listener(|this, _, _, cx| {
                                vision::show(cx, this.img.clone(), pinpix::ai::Vision::Translate)
                            })),
                    )
                    .child(actions(
                        &self.input,
                        ["ocr.pin_as_text", "ocr.copy_all"],
                        p,
                        cx,
                    )),
            )
    }
}

#[cfg(all(test, feature = "winrt-test"))]
#[test]
fn editable_system_result_and_close() {
    probe::run(async |cx| {
        let pixels = Arc::new(probe::printed());
        let weak = Arc::downgrade(&pixels);
        cx.update(|cx| ocr(cx, pixels));
        probe::until(cx, |cx| !cx.windows().is_empty()).await;
        let (h, v) = cx.update(|cx| {
            let h = cx.windows()[0];
            (h, probe::root::<Results>(h, cx))
        });
        probe::until(cx, |cx| !v.read(cx).busy).await;
        let stop = cx.update(|cx| {
            let field = v.read(cx).input.clone();
            assert_eq!(
                field.read(cx).value().as_ref(),
                "截图测试 2026\nPinPix 12345"
            );
            assert!(v.read(cx).error.is_empty());
            h.update(cx, |_, w, cx| {
                field.update(cx, |f, cx| f.set_value("edited 文本", w, cx))
            })
            .unwrap();
            assert_eq!(field.read(cx).value().as_ref(), "edited 文本");
            close(Some(h), cx);
            v.read(cx).stop.clone()
        });
        drop(v);
        probe::until(cx, |_| stop.stopped() && weak.upgrade().is_none()).await;
    });
}

#[cfg(all(test, feature = "winrt-test"))]
use std::prelude::v1::test;
