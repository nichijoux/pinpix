use super::*;
use gpui_component::{
    Root,
    slider::{Slider, SliderEvent, SliderState},
};
use pinpix::record::{Clip, Format, Reader};

pub(super) fn show(cx: &mut App, clip: Clip) {
    if clip.is_empty() {
        return;
    }
    let opts = tool_options(
        cx,
        format!("PinPix · {}", t(cx, "record.trim_title")),
        620.,
        480.,
        540.,
        420.,
    );
    open(opts, cx, move |w, cx| {
        let view = cx.new(|cx| Trimmer::new(clip, w, cx));
        cx.new(|cx| Root::new(view, w, cx))
    })
}

struct Trimmer {
    clip: Clip,
    range: [usize; 2],
    sliders: [Entity<SliderState>; 2],
    seek: async_channel::Sender<usize>,
    requested: usize,
    preview: Option<Arc<RenderImage>>,
    format: Format,
    busy: bool,
    message: String,
}
impl Trimmer {
    fn new(clip: Clip, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let last = clip.len() - 1;
        let range = [0, last];
        let sliders = std::array::from_fn(|i| {
            let value = cx.new(|_| {
                SliderState::new()
                    .min(0.)
                    .max(last.max(1) as f32)
                    .step(1.)
                    .default_value(range[i] as f32)
            });
            cx.subscribe_in(&value, w, move |this, _, e: &SliderEvent, w, cx| {
                if let SliderEvent::Change(pos) = e {
                    this.move_to(i, pos.start().round() as usize, w, cx);
                }
            })
            .detach();
            value
        });

        // One active decode and only the newest queued seek. The UI owns the
        // displayed texture. Never let a decoder write to a visible buffer.
        let (seek, requests) = async_channel::bounded(1);
        let mut frames = clip.clone();
        let reader_jobs = state(cx).jobs.clone();
        cx.spawn(async move |weak, cx| {
            let mut reader = Reader::default();
            let mut spare = RgbaImage::new(0, 0);
            while let Ok(index) = requests.recv().await {
                if requests.is_closed() {
                    break;
                }
                let result;
                let pending = requests.clone();
                let lease = reader_jobs.start(Cancel::default());
                (reader, frames, spare, result) = cx
                    .background_spawn(async move {
                        let _lease = lease;
                        let decoded = reader.read(&frames, index, &mut spare);
                        // Reuse the decode allocation if the scrubber moved
                        // while reading. Only a visible frame transfers to GPUI.
                        let display = if pending.is_closed() || !pending.is_empty() {
                            None
                        } else {
                            Some(decoded.map(|_| render_image(std::mem::take(&mut spare))))
                        };
                        (reader, frames, spare, display)
                    })
                    .await;
                let Some(result) = result else {
                    continue;
                };
                if weak
                    .update(cx, move |this, cx| {
                        if index != this.requested {
                            return;
                        }
                        match result {
                            Ok(image) => {
                                if let Some(old) = this.preview.replace(image) {
                                    cx.drop_image(old, None);
                                }
                            }
                            Err(_) => this.message = t(cx, "record.storage"),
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
        cx.on_release(|this, cx| {
            this.seek.close();
            if let Some(old) = this.preview.take() {
                cx.drop_image(old, None);
            }
        })
        .detach();
        let _ = seek.try_send(0);
        Self {
            clip,
            range,
            sliders,
            seek,
            requested: 0,
            preview: None,
            format: Format::Gif,
            busy: false,
            message: String::new(),
        }
    }

    fn move_to(&mut self, which: usize, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let i = if which == 0 {
            index.min(self.range[1])
        } else {
            index.clamp(self.range[0], self.clip.len() - 1)
        };
        self.range[which] = i;
        if self.sliders[which].read(cx).value().start() != i as f32 {
            self.sliders[which].update(cx, |s, cx| s.set_value(i as f32, w, cx));
        }
        if self.requested != i {
            self.requested = i;
            let _ = self.seek.force_send(i);
        }
        cx.notify()
    }

    fn save(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !state(cx).system_integration {
            return;
        }
        let mut request = save_dialog(cx, self.format.ext());
        request.title = t(cx, "record.save_title");
        self.export(
            w.window_handle(),
            request.show_tracked(win::hwnd(w), &state(cx).jobs),
            cx,
        )
    }

    fn export(
        &mut self,
        window: AnyWindowHandle,
        chosen: async_channel::Receiver<anyhow::Result<Option<PathBuf>>>,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        // Snapshot both endpoints and format before the asynchronous picker.
        // A close while it is open must not invalidate this export.
        let clip = self
            .clip
            .trim(self.range[0] as isize, self.range[1] as isize);
        let format = self.format;
        let exports = state(cx).jobs.clone();
        self.busy = true;
        self.message = String::new();
        cx.notify();
        cx.spawn(async move |weak, cx| {
            let Some(path) = chosen.recv().await.ok().and_then(Result::ok).flatten() else {
                let _ = weak.update(cx, |this, cx| {
                    this.busy = false;
                    cx.notify()
                });
                return;
            };
            let stop = Cancel::default();
            let lease = exports.start(stop.clone());
            let (path, result) = cx
                .background_spawn(async move {
                    let _lease = lease;
                    let result = clip.export_with_cancel(&path, format, &stop);
                    (path, result)
                })
                .await;
            cx.update(|cx| {
                if !cx.has_global::<Desktop>() {
                    return;
                }
                match result {
                    Ok(()) => {
                        let name = path.file_name().unwrap_or_default().to_string_lossy();
                        let msg = lang(cx).format("toast.exported_file", &[&name]);
                        toast::saved(cx, msg, path);
                        close(Some(window), cx);
                    }
                    Err(error) => {
                        log::error!("recording export {format:?}: {error:#}");
                        let _ = weak.update(cx, |this, cx| {
                            this.message = lang(cx).format("toast.export_failed", &[&error]);
                            this.busy = false;
                            cx.notify();
                        });
                    }
                }
            })
        })
        .detach()
    }
}
impl Render for Trimmer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let l = lang(cx);
        let count = self.range[1] - self.range[0] + 1;
        let (w, h) = self.clip.dimensions();
        let fps = self.clip.fps();
        let seconds = count as f64 / fps.max(1) as f64;
        let meta = l.format("record.frames_meta", &[&w, &h, &fps, &seconds, &count]);
        let title = row()
            .justify_between()
            .w_full()
            .child(
                row()
                    .gap(px(9.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(15.))
                    .child(icon("scissors", p.accent, 18.))
                    .child(l.t("record.trim_heading")),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(p.sub)
                    .bg(p.sidebar)
                    .px(px(10.))
                    .py(px(5.))
                    .rounded_full()
                    .child(meta),
            );
        let stage = div()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .rounded(px(12.))
            .bg(if p.dark { rgb(0x08080a) } else { rgb(0xe4e5ea) })
            .when_some(self.preview.clone(), |el, image| {
                el.child(img(image).size_full().object_fit(ObjectFit::Contain))
            });
        let mut sliders = col()
            .w_full()
            .px(px(14.))
            .py(px(9.))
            .gap(px(5.))
            .rounded(px(15.))
            .bg(p.surface);
        for (i, key) in ["record.start_frame", "record.end_frame"]
            .iter()
            .enumerate()
        {
            let label = format!("{} #{}", l.t(key), self.range[i] + 1);
            sliders = sliders.child(
                row()
                    .h(px(28.))
                    .gap(px(12.))
                    .child(
                        div()
                            .w(px(79.))
                            .text_size(px(11.5))
                            .text_color(p.sub)
                            .child(label.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .child(Slider::new(&self.sliders[i]).accessibility_label(label)),
                    ),
            );
        }
        let weak = cx.weak_entity();
        let formats = segment(
            "record-format",
            ["GIF", "MP4", "WebP", "APNG"].map(String::from).into(),
            self.format as usize,
            p,
            move |i, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.format = Format::VALUES[i];
                    cx.notify();
                });
            },
        );
        let label = l.t(if self.busy {
            "record.exporting"
        } else {
            "record.export_save"
        });
        let footer = row().justify_between().gap(px(9.)).child(formats).child(
            button("export-recording", label, p, true)
                .child(icon("save", rgb(0xffffff), 15.))
                .when(self.busy, |v| v.opacity(0.6).cursor_default())
                .on_click(cx.listener(|this, _, w, cx| this.save(w, cx))),
        );
        col()
            .size_full()
            .p(px(20.))
            .gap(px(14.))
            .bg(p.bg)
            .text_color(p.text)
            .text_size(px(13.))
            .child(title)
            .child(stage)
            .child(sliders)
            .when(!self.message.is_empty(), |v| {
                v.child(
                    div()
                        .text_size(px(12.))
                        .text_color(p.danger)
                        .child(self.message.clone()),
                )
            })
            .child(footer)
    }
}

#[cfg(test)]
mod checks;

#[cfg(test)]
mod queue;
