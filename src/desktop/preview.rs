use super::{kit::*, *};
#[cfg(test)]
mod delivery;
use pinpix::{
    canvas::{Annotation, Style},
    export::{Format, Preview, Request, Source, size_text},
};

pub(super) fn show(cx: &mut App, image: Arc<RgbaImage>, marks: &[Annotation]) {
    let source = Source::new(image, marks);
    let s = &state(cx).settings;
    let request = Request {
        format: Format::parse(&s.default_format),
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
    open_tool(
        lang(cx).text("export.win_title"),
        [640., 480., 560., 420.],
        cx,
        move |w, cx: &mut Context<ExportView>| {
            let mut request = request;
            let mut control = |min, max, field: fn(&mut Request) -> &mut i32| {
                let initial = *field(&mut request) as f32;
                slider(w, cx, min, max, initial, move |this, value, _, cx| {
                    *field(&mut this.request) = value as i32;
                    this.submit(cx);
                })
            };
            let sliders = [
                control(20., 100., |r| &mut r.quality),
                control(0., 32., |r| &mut r.style.corner_radius),
                control(0., 36., |r| &mut r.style.shadow_size),
            ];
            jobs.submit(request.clone());
            cx.on_release(|this, cx| replace_texture(&mut this.thumb, None, cx))
                .detach();
            let weak = cx.weak_entity();
            on_events(cx, events, move |cx, event| {
                let _ = weak.update(cx, move |this, cx| {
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
                            this.rendered = out.rendered;
                            replace_texture(&mut this.thumb, Some(render_image(out.thumb)), cx);
                        }
                        Err(e) => {
                            this.status = t(cx, "export.error");
                            this.bytes = None;
                            let msg = lang(cx).format("toast.export_failed", &[&e]);
                            toast::show(cx, msg);
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
            ExportView {
                source,
                request,
                jobs,
                sliders,
                status: t(cx, "export.working"),
                bytes: None,
                rendered: Default::default(),
                thumb: None,
            }
        },
    );
}

struct ExportView {
    source: Source,
    request: Request,
    jobs: Preview,
    sliders: [Entity<SliderState>; 3],
    status: String,
    bytes: Option<Arc<[u8]>>,
    rendered: std::sync::Weak<RgbaImage>,
    thumb: Option<Arc<RenderImage>>,
}
impl ExportView {
    fn submit(&mut self, cx: &mut Context<Self>) {
        self.bytes = None;
        self.rendered = Default::default();
        self.status = t(cx, "export.working");
        self.jobs.submit(self.request.clone());
        cx.notify()
    }
    fn copy(&self, cx: &mut App) {
        let source = self.source.clone();
        let style = self.request.style.clone();
        let rendered = self.rendered.upgrade();
        let png = self
            .bytes
            .as_ref()
            .filter(|_| self.request.format == Format::Png)
            .cloned();
        copy::snapshot(cx, png, move || {
            rendered.unwrap_or_else(|| source.render(&style))
        });
    }
}
impl Render for ExportView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let l = lang(cx);
        let req = &self.request;
        let formats = segment(
            "format",
            Format::LABELS,
            req.format as usize,
            cx,
            |this, i, cx| {
                if Format::VALUES[i] != this.request.format {
                    this.request.format = Format::VALUES[i];
                    this.submit(cx)
                }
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
                    .child(l.text("export.format"))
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
            settings =
                settings.child(
                    row()
                        .justify_between()
                        .gap(px(10.))
                        .h(px(25.))
                        .child(
                            mono(12., p.sub)
                                .flex_1()
                                .child(format!("{} {value}", l.text(label))),
                        )
                        .child(div().w(px(240.)).child(
                            Slider::new(&self.sliders[i]).accessibility_label(l.text(label)),
                        )),
                );
        }
        tool_surface(p)
            .text_size(px(13.))
            .child(
                tool_header("save", l.text("export.heading"), p)
                    .child(tool_badge(self.status.clone(), p)),
            )
            .child(preview_stage(p, self.thumb.clone()))
            .child(settings)
            .child(
                row()
                    .justify_end()
                    .gap(px(10.))
                    .child(
                        labeled_button("copy", "copy", l.text("export.copy_image"), p, false)
                            .on_click(cx.listener(|this, _, _, cx| this.copy(cx))),
                    )
                    .child(
                        labeled_button("save", "save", l.text("export.save_file"), p, true)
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
                (h, probe::root::<ExportView>(h, cx))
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
                        assert!(v.rendered.upgrade().is_none());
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
