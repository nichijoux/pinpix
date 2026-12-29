use super::{kit::*, *};
use pinpix::{
    geometry::Rect,
    record::{Options, Recorder},
};

mod trim;

pub(super) struct Session {
    group: hud::Group,
    recorder: Recorder,
}

pub(super) fn select(cx: &mut App) {
    overlay::select(cx, overlay::Mode::Record)
}
pub(super) fn start(cx: &mut App, area: Rect, scale: f32) {
    let s = state(cx);
    if !s.system_integration || area.empty() || s.recording.is_some() {
        return;
    }
    let opts = Options {
        region: area,
        fps: s.settings.record_fps,
        show_inputs: s.settings.record_inputs,
        show_cursor: true,
        ..Default::default()
    };
    match Recorder::screen(opts, s.paths.temp()) {
        Ok(recorder) => listen(cx, recorder, scale),
        Err(error) => {
            log::error!("recording: {error}");
            toast::show(cx, lang(cx).format("record.failed", &[&error]))
        }
    }
}

fn listen(cx: &mut App, recorder: Recorder, scale: f32) {
    let done = recorder.done.clone();
    let layout = hud::Layout::new(recorder.options().region, scale);
    let group = hud::Group::default();
    edit(cx).recording = Some(Session {
        group: group.clone(),
        recorder,
    });
    group.add(
        cx,
        layout.px(layout.frame),
        "PinPix Record Frame",
        true,
        hud::Border(true),
        stop,
    );
    group.add(
        cx,
        layout.px(layout.record),
        "PinPix Record Bar",
        false,
        Bar { ticking: false },
        stop,
    );
    cx.spawn(async move |cx| {
        let _ = done.recv().await;
        cx.update(|cx| {
            if !cx.has_global::<Desktop>() {
                return;
            }
            let Some(session) = edit(cx).recording.take() else {
                return;
            };
            session.group.close(cx);
            let Some(out) = session.recorder.stop() else {
                return;
            };
            if let Some(err) = out.error {
                log::error!("recording stopped: {err}");
                toast::show(cx, t(cx, "record.storage"));
            } else if out.clip.is_empty() {
                toast::show(cx, t(cx, "toast.no_recorded_frame"));
            }
            if !out.clip.is_empty() {
                trim::show(cx, out.clip);
            }
        });
    })
    .detach()
}
fn stop(cx: &mut App) {
    if let Some(session) = &state(cx).recording {
        session.recorder.request_stop();
    }
}
pub(super) fn closed(cx: &mut App, id: WindowId) {
    if state(cx)
        .recording
        .as_ref()
        .is_some_and(|s| s.group.contains(id))
    {
        stop(cx);
    }
}

struct Bar {
    ticking: bool,
}
impl Render for Bar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.ticking {
            self.ticking = true;
            cx.spawn(async move |weak, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(250))
                        .await;
                    if weak.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
        let Some(session) = &state(cx).recording else {
            return div();
        };
        let s = session.recorder.status();
        let area = session.recorder.options().region;
        let p = palette(cx);
        let (pause, tip, color, opacity) = if s.paused {
            ("play", t(cx, "record.resume"), rgb(0xffa31a), 1.)
        } else {
            let phase = (s.elapsed.as_millis() % 1400) as f32 / 1400.;
            (
                "pause",
                t(cx, "record.pause"),
                p.danger,
                0.55 + 0.45 * (std::f32::consts::TAU * phase).sin(),
            )
        };
        let sec = s.elapsed.as_secs();
        hud::bar(p)
            .rounded(px(21.))
            .child(
                row()
                    .flex_1()
                    .min_w_0()
                    .gap(px(7.))
                    .pl(px(4.))
                    .whitespace_nowrap()
                    .child(div().size(px(8.)).rounded_full().bg(color).opacity(opacity))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(format!(
                        "{:02}:{:02}",
                        sec / 60,
                        sec % 60
                    )))
                    .child(div().text_color(p.muted).text_size(px(10.5)).child(format!(
                        "{}×{} · {}f",
                        area.w(),
                        area.h(),
                        s.count
                    ))),
            )
            .child(
                icon_button("pause", pause, tip.clone(), p, false)
                    .size(px(28.))
                    .tooltip(move |w, cx| {
                        gpui_component::tooltip::Tooltip::new(tip.clone()).build(w, cx)
                    })
                    .on_click(cx.listener(|_, _, _, cx| {
                        if let Some(s) = &state(cx).recording {
                            s.recorder.toggle_pause();
                            cx.notify();
                        }
                    })),
            )
            .child(
                row()
                    .id("stop")
                    .role(Role::Button)
                    .aria_label(t(cx, "record.stop_trim"))
                    .tab_stop(true)
                    .cursor_pointer()
                    .flex_shrink_0()
                    .gap(px(5.))
                    .rounded(px(8.))
                    .text_color(rgb(0xffffff))
                    .bg(p.danger)
                    .px(px(10.))
                    .h(px(28.))
                    .text_size(px(12.))
                    .hover(move |d| d.bg(p.danger).opacity(0.88))
                    .child(icon("square", rgb(0xffffff), 12.))
                    .child(t(cx, "ov.done"))
                    .on_click(|_, _, cx| stop(cx)),
            )
    }
}

#[cfg(all(test, any(feature = "render-test", feature = "resource-test")))]
pub(super) fn show_test_clip(cx: &mut App, clip: pinpix::record::Clip) {
    trim::show(cx, clip)
}
