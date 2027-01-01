use super::*;
#[cfg(test)]
mod delivery;
use pinpix::record::{Clip, Format, Reader};

pub(super) fn show(cx: &mut App, clip: Clip) {
    if clip.is_empty() {
        return;
    }
    open_tool(
        lang(cx).text("record.trim_title"),
        [620., 480., 540., 420.],
        cx,
        move |w, cx| Trimmer::new(clip, w, cx),
    )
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
            slider(
                w,
                cx,
                0.,
                last.max(1) as f32,
                range[i] as f32,
                move |this, pos, w, cx| {
                    this.move_to(i, pos as usize, w, cx);
                },
            )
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
                                replace_texture(&mut this.preview, Some(image), cx);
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
            replace_texture(&mut this.preview, None, cx);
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
        if self.busy {
            return;
        }
        let mut request = save_dialog(cx, self.format.ext());
        request.title = t(cx, "record.save_title");
        if let Some(chosen) = choose_file(w, cx, request) {
            self.export(w.window_handle(), chosen, cx)
        }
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
        self.busy = true;
        self.message.clear();
        cx.notify();
        let weak = cx.weak_entity();
        let jobs = state(cx).jobs.clone();
        let executor = cx.background_executor().clone();
        let export = async move {
            let Some(path) = chosen.recv().await?? else {
                return Ok(None);
            };
            let stop = Cancel::default();
            let lease = jobs.start(stop.clone());
            executor
                .spawn(async move {
                    let _lease = lease;
                    clip.export_with_cancel(&path, format, &stop)?;
                    Ok(Some(path))
                })
                .await
        };
        on_ready(
            cx,
            export,
            move |cx, result: anyhow::Result<Option<PathBuf>>| {
                if let Ok(Some(path)) = result {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    let msg = lang(cx).format("toast.exported_file", &[&name]);
                    toast::saved(cx, msg, path);
                    close(Some(window), cx);
                    return;
                }
                let _ = weak.update(cx, |this, cx| {
                    if let Err(error) = result {
                        log::error!("recording export {format:?}: {error:#}");
                        this.message = lang(cx).format("toast.export_failed", &[&error]);
                    }
                    this.busy = false;
                    cx.notify();
                });
            },
        )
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
        let title = tool_header("scissors", l.text("record.trim_heading"), p)
            .w_full()
            .child(tool_badge(meta, p));
        let stage = preview_stage(p, self.preview.clone());
        let mut sliders = col()
            .w_full()
            .px(px(14.))
            .py(px(9.))
            .gap(px(5.))
            .rounded(px(18.))
            .bg(p.surface);
        for (i, key) in ["record.start_frame", "record.end_frame"]
            .iter()
            .enumerate()
        {
            let label = format!("{} #{}", l.text(key), self.range[i] + 1);
            sliders = sliders.child(
                row()
                    .h(px(28.))
                    .gap(px(12.))
                    .child(caption(11.5, p.sub).w(px(79.)).child(label.clone()))
                    .child(
                        div()
                            .flex_1()
                            .child(Slider::new(&self.sliders[i]).accessibility_label(label)),
                    ),
            );
        }
        let formats = segment(
            "record-format",
            Format::LABELS,
            self.format as usize,
            cx,
            |this, i, cx| {
                this.format = Format::VALUES[i];
                cx.notify();
            },
        );
        let label = l.text(if self.busy {
            "record.exporting"
        } else {
            "record.export_save"
        });
        let footer = row().justify_between().gap(px(9.)).child(formats).child(
            labeled_button("export-recording", "save", label, p, true)
                .when(self.busy, |v| v.opacity(0.6).cursor_default())
                .on_click(cx.listener(|this, _, w, cx| this.save(w, cx))),
        );
        tool_surface(p)
            .text_size(px(13.))
            .child(title)
            .child(stage)
            .child(sliders)
            .when(!self.message.is_empty(), |v| {
                v.child(caption(12., p.danger).child(self.message.clone()))
            })
            .child(footer)
    }
}

#[cfg(test)]
mod checks;

#[cfg(test)]
mod queue;
