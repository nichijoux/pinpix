//! Local recognition and editable result windows. No network provider is
//! involved in reading a picture, selecting text, or applying a mosaic.
mod codes;
mod manager;
use super::{kit::*, *};
pub(super) use codes::{generator, scan};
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
    tool_surface(p).text_size(px(14.))
}
fn badge(text: impl Into<SharedString>, p: Palette) -> Div {
    caption(12., p.accent)
        .px(px(9.))
        .py(px(4.))
        .rounded(px(10.))
        .bg(p.soft)
        .child(text.into())
}
fn actions(
    field: &Entity<TextareaState>,
    [pin, copy]: [&'static str; 2],
    p: Palette,
    cx: &App,
) -> Div {
    let enabled = field.read(cx).text().len() > 0;
    let controls = [(pin, "pin", false), (copy, "copy", true)].map(|(key, icon, copy)| {
        let input = field.clone();
        labeled_button(key, icon, lang(cx).text(key), p, copy)
            .when(!enabled, |v| v.opacity(0.45))
            .when(enabled, |v| {
                v.on_click(move |_, _, cx| {
                    let value = input.read(cx).text().clone();
                    if value.len() == 0 {
                        return;
                    }
                    if copy {
                        copy_text(cx, value)
                    } else {
                        pins::open_card(cx, Payload::Text(value.into()))
                    }
                })
            })
    });
    row().gap(px(8.)).children(controls)
}
pub(super) fn ocr(cx: &mut App, img: Arc<RgbaImage>) {
    let (service, kind) = selected(cx);
    open_tool(
        lang(cx).text("ocr.win_title"),
        [620., 420., 520., 360.],
        cx,
        move |w, cx: &mut Context<Results>| {
            let thumb = render_image(history::thumbnail(&img, 360, 260));
            let input = cx.new(|cx| TextareaState::new(w, cx));
            cx.observe(&input, |_, _, cx| cx.notify()).detach();
            let stop = Cancel::default();
            let token = stop.clone();
            let source = img.clone();
            let job = background(cx, Some(token.clone()), async move {
                service.recognize(kind, &source, &token)
            });
            let weak = cx.weak_entity();
            on_window(cx, w.window_handle(), job, move |w, result, cx| {
                let _ = weak.update(cx, |view, cx| {
                    view.busy = false;
                    match result {
                        Err(e) => view.error = e.to_string(),
                        Ok(got) if got.text.trim().is_empty() => view.error = t(cx, "ocr.no_text"),
                        Ok(got) => view
                            .input
                            .update(cx, |field, cx| field.set_value(got.text, w, cx)),
                    }
                    cx.notify();
                });
            });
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
        },
    );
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
        let l = lang(cx);
        let right = col()
            .flex_1()
            .h_full()
            .min_w_0()
            .rounded(px(18.))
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
            right.child(text_area(&self.input, l.text("ocr.heading")))
        };
        surface(p)
            .child(
                tool_header("scan-text", l.text("ocr.heading"), p)
                    .child(badge(l.text("ocr.privacy_badge"), p)),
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
                            .rounded(px(18.))
                            .overflow_hidden()
                            .p(px(6.))
                            .bg(p.surface)
                            .child(fitted(self.thumb.clone())),
                    )
                    .child(right),
            )
            .child(
                row()
                    .justify_between()
                    .child(
                        labeled_button(
                            "translate",
                            "languages",
                            l.text("ov.ai_translate"),
                            p,
                            false,
                        )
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
