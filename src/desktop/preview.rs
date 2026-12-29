use super::{kit::*, *};
#[cfg(test)]
mod delivery;
use gpui_component::{
    Root,
    slider::{Slider, SliderEvent, SliderState},
};
use pinpix::{
    canvas::{Annotation, Style},
    export::{Format, Preview, Request, Source, size_text},
};

pub(super) fn show(cx: &mut App, image: Arc<RgbaImage>, marks: &[Annotation]) {
    let source = Source::new(image, marks);
    let s = &state(cx).settings;
    let request = Request {
        format: Format::Png,
        quality: s.jpeg_quality,
        style: Style {
            corner_radius: s.corner_radius,
            shadow_size: s.shadow_size,
            watermark: s.watermark_text.clone(),
            shadow_alpha: 0,
        },
    };
    let (jobs, events) = match Preview::tracked(source.clone(), &state(cx).jobs) {
        Ok(pair) => pair,
        Err(e) => {
            toast::show(cx, e.to_string());
            return;
        }
    };
    let options = tool_options(
        cx,
        format!("PinPix · {}", t(cx, "export.win_title")),
        640.,
        480.,
        560.,
        420.,
    );
    open(options, cx, move |w, cx| {
        let view = cx.new(|cx: &mut Context<ExportView>| {
            let mut sliders = Vec::new();
            for (n, (min, max, value)) in [
                (30, 100, request.quality),
                (0, 28, request.style.corner_radius),
                (0, 36, request.style.shadow_size),
            ]
            .into_iter()
            .enumerate()
            {
                let slider = cx.new(|_| {
                    SliderState::new()
                        .min(min as f32)
                        .max(max as f32)
                        .step(1.)
                        .default_value(value as f32)
                });
                cx.subscribe(&slider, move |this, _, e: &SliderEvent, cx| {
                    let SliderEvent::Change(v) = e else { return };
                    let value = v.start().round() as i32;
                    match n {
                        0 => this.request.quality = value,
                        1 => this.request.style.corner_radius = value,
                        _ => this.request.style.shadow_size = value,
                    };
                    this.submit(cx);
                })
                .detach();
                sliders.push(slider);
            }
            jobs.submit(request.clone());
            cx.on_release(|this, cx| {
                if let Some(img) = this.thumb.take() {
                    cx.drop_image(img, None)
                }
            })
            .detach();
            cx.spawn(async move |weak, cx| {
                while let Ok(event) = events.recv().await {
                    if weak
                        .update(cx, move |this, cx| {
                            if this.request != event.request {
                                return;
                            }
                            match event.result {
                                Ok(out) => {
                                    this.status = format!(
                                        "{}×{} · {}",
                                        out.dimensions.0,
                                        out.dimensions.1,
                                        size_text(out.bytes.len())
                                    );
                                    this.bytes = Some(out.bytes);
                                    if let Some(old) = this.thumb.replace(render_image(out.thumb)) {
                                        cx.drop_image(old, None)
                                    }
                                }
                                Err(e) => {
                                    this.status = t(cx, "export.error");
                                    this.bytes = None;
                                    let msg = lang(cx).format("toast.export_failed", &[&e]);
                                    toast::show(cx, msg);
                                }
                            }
                            cx.notify();
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .detach();
            ExportView {
                source,
                request,
                jobs,
                sliders,
                status: t(cx, "export.working"),
                bytes: None,
                thumb: None,
            }
        });
        cx.new(|cx| Root::new(view, w, cx))
    });
}

struct ExportView {
    source: Source,
    request: Request,
    jobs: Preview,
    sliders: Vec<Entity<SliderState>>,
    status: String,
    bytes: Option<Arc<[u8]>>,
    thumb: Option<Arc<RenderImage>>,
}
impl ExportView {
    fn submit(&mut self, cx: &mut Context<Self>) {
        self.bytes = None;
        self.status = t(cx, "export.working");
        self.jobs.submit(self.request.clone());
        cx.notify()
    }
    fn copy(&self, cx: &mut App) {
        let source = self.source.clone();
        let style = self.request.style.clone();
        let task = background(cx, None, async move { source.render(&style) });
        cx.spawn(async move |cx| {
            let img = task.await;
            cx.update(|cx| {
                if cx.has_global::<Desktop>() {
                    copy_image(cx, img, None)
                }
            });
        })
        .detach();
    }
}
impl Render for ExportView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let entity = cx.weak_entity();
        let l = lang(cx);
        let req = &self.request;
        let formats = segment(
            "format",
            ["PNG", "JPEG", "WebP", "PDF"].map(String::from).into(),
            req.format as usize,
            p,
            move |i, cx| {
                let _ = entity.update(cx, |this, cx| {
                    if Format::VALUES[i] != this.request.format {
                        this.request.format = Format::VALUES[i];
                        this.submit(cx)
                    }
                });
            },
        );
        let mut settings = col()
            .gap(px(9.))
            .flex_shrink_0()
            .p(px(14.))
            .bg(p.surface)
            .rounded(px(18.))
            .child(
                row()
                    .justify_between()
                    .child(l.t("export.format"))
                    .child(formats),
            );
        for (i, (label, value)) in [
            ("export.quality", format!("{}%", req.quality)),
            ("export.radius", format!("{} px", req.style.corner_radius)),
            ("export.shadow", format!("{} px", req.style.shadow_size)),
        ]
        .into_iter()
        .enumerate()
        {
            if i == 0 && !matches!(req.format, Format::Jpeg | Format::Pdf) {
                continue;
            }
            settings = settings.child(
                row()
                    .justify_between()
                    .gap(px(10.))
                    .h(px(25.))
                    .child(
                        div()
                            .flex_1()
                            .font_family("Cascadia Mono")
                            .text_size(px(12.))
                            .text_color(p.sub)
                            .child(format!("{} {value}", l.t(label))),
                    )
                    .child(
                        div()
                            .w(px(240.))
                            .child(Slider::new(&self.sliders[i]).accessibility_label(l.t(label))),
                    ),
            );
        }
        col()
            .size_full()
            .bg(p.bg)
            .p(px(20.))
            .gap(px(14.))
            .text_size(px(13.))
            .text_color(p.text)
            .child(
                row()
                    .justify_between()
                    .child(tool_heading("save", l.t("export.heading"), p))
                    .child(tool_badge(self.status.clone(), p)),
            )
            .child(
                preview_stage(p).when_some(self.thumb.clone(), |d, texture| {
                    d.child(
                        img(texture)
                            .absolute()
                            .size_full()
                            .object_fit(ObjectFit::Contain),
                    )
                }),
            )
            .child(settings)
            .child(
                row()
                    .justify_end()
                    .gap(px(10.))
                    .child(
                        labeled_button("copy", "copy", l.t("export.copy_image"), p, false)
                            .on_click(cx.listener(|this, _, _, cx| this.copy(cx))),
                    )
                    .child(
                        labeled_button("save", "save", l.t("export.save_file"), p, true)
                            .when(self.bytes.is_none(), |d| d.opacity(0.4))
                            .on_click(cx.listener(|this, _, w, cx| {
                                let Some(data) = this.bytes.clone() else {
                                    return;
                                };
                                let handle = w.window_handle();
                                dialog(
                                    w,
                                    cx,
                                    save_dialog(cx, this.request.format.ext()),
                                    move |path, cx| save_bytes(cx, path, data, Some(handle)),
                                );
                            })),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;
    #[test]
    fn rapid_format_and_close() {
        probe::run(async |cx| {
            let image = Arc::new(RgbaImage::from_pixel(
                437,
                292,
                image::Rgba([33, 55, 88, 255]),
            ));
            let weak = Arc::downgrade(&image);
            cx.update(|cx| show(cx, image, &[]));
            probe::until(cx, |cx| !cx.windows().is_empty()).await;
            let (handle, view) = cx.update(|cx| {
                let h = cx.windows()[0];
                (
                    h,
                    h.update(cx, |root, _, cx| {
                        root.downcast::<Root>()
                            .ok()
                            .unwrap()
                            .read(cx)
                            .view()
                            .clone()
                            .downcast::<ExportView>()
                            .ok()
                            .unwrap()
                    })
                    .unwrap(),
                )
            });
            probe::until(cx, |cx| view.read(cx).bytes.is_some()).await;
            cx.update(|cx| {
                view.update(cx, |v, cx| {
                    assert_eq!(v.request.format, Format::Png);
                    for quality in 50..100 {
                        v.request.quality = quality;
                        v.request.format = Format::Pdf;
                        v.submit(cx);
                        assert!(v.bytes.is_none());
                    }
                })
            });
            probe::until(cx, |cx| view.read(cx).bytes.is_some()).await;
            cx.update(|cx| {
                assert!(
                    view.read(cx)
                        .bytes
                        .as_ref()
                        .unwrap()
                        .starts_with(b"%PDF-1.4")
                );
                assert!(state(cx).history.entries().is_empty());
                close(Some(handle), cx);
            });
            drop(view);
            probe::until(cx, |cx| cx.windows().is_empty() && weak.upgrade().is_none()).await;
        });
    }
}
