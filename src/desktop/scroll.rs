use super::{kit::*, *};
use pinpix::{
    geometry::{Rect, pt},
    scroll::{Command, Event, Events, Runner, Status},
    stitch::Direction,
};

pub(super) struct Session {
    runner: Runner,
    pub(super) group: hud::Group,
    state: Status,
    texture: Option<Arc<RenderImage>>,
    layout: Option<hud::Layout>,
}
pub(super) fn select(cx: &mut App) {
    overlay::select(cx, overlay::Mode::Scroll)
}
pub(super) fn start(cx: &mut App, area: Rect, scale: f32) {
    let s = state(cx);
    if !s.system_integration || area.empty() || s.scroll.is_some() {
        return;
    }
    match Runner::screen(area, s.settings.auto_crop_scroll) {
        Ok((runner, events)) => listen(cx, area, scale, runner, events),
        Err(e) => toast::show(cx, lang(cx).format("scroll.failed", &[&e])),
    }
}
fn listen(cx: &mut App, area: Rect, scale: f32, runner: Runner, events: Events) {
    edit(cx).scroll = Some(Session {
        runner,
        group: hud::Group::new(cancel),
        state: Status::default(),
        texture: None,
        layout: Some(hud::Layout::new(area, scale)),
    });
    cx.spawn(async move |cx| {
        loop {
            let event = events.recv().await.unwrap_or(Event::Closed);
            let done = cx.update(|cx| {
                if !cx.has_global::<Desktop>() {
                    return true;
                }
                if let Event::Update(status) = event {
                    update(cx, status);
                    return false;
                }
                teardown(cx);
                match event {
                    Event::Finished {
                        pin,
                        image: Some(image),
                    } => {
                        let image = Arc::new(image);
                        if pin {
                            pins::captured(cx, image, pt(140, 80), "长截图".into());
                        } else {
                            let title = format!("长截图 {}×{}", image.width(), image.height());
                            copy_image(cx, image, Some(title));
                        }
                    }
                    Event::Failed(error) => {
                        toast::show(cx, lang(cx).format("scroll.failed", &[&error]))
                    }
                    _ => (),
                }
                true
            });
            if done {
                break;
            }
        }
    })
    .detach();
}
fn update(cx: &mut App, status: Status) {
    let Some(session) = &mut edit(cx).scroll else {
        return;
    };
    let same =
        status.preview.as_ref().map(Arc::as_ptr) == session.state.preview.as_ref().map(Arc::as_ptr);
    let preview_changed = !same || session.state.size != status.size;
    let controls_changed = session.state.auto != status.auto
        || session.state.direction != status.direction
        || session.state.crop != status.crop;
    let old = if !same {
        std::mem::replace(
            &mut session.texture,
            status.preview.as_deref().map(render_borrowed),
        )
    } else {
        None
    };
    session.state = status;
    let group = session.group.clone();
    if let Some(layout) = session.layout.take() {
        group.frame(cx, layout, false);
        group.open(
            cx,
            layout.px(layout.preview),
            "PinPix Scroll Preview",
            false,
            Preview,
        );
        group.open(
            cx,
            layout.px(layout.scroll),
            "PinPix Scroll Controls",
            false,
            Controls,
        );
    }
    if let Some(old) = old {
        cx.drop_image(old, None)
    }
    if preview_changed {
        group.refresh::<Preview>(cx);
    }
    if controls_changed {
        group.refresh::<Controls>(cx);
    }
}
fn teardown(cx: &mut App) {
    if let Some(s) = edit(cx).scroll.take() {
        s.group.close(cx);
        if let Some(image) = s.texture {
            cx.drop_image(image, None)
        }
    }
}
fn send(cx: &App, cmd: Command) {
    if let Some(s) = &state(cx).scroll {
        s.runner.send(cmd)
    }
}
fn cancel(cx: &mut App) {
    send(cx, Command::Cancel)
}
struct Preview;
impl Render for Preview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(session) = &state(cx).scroll else {
            return div();
        };
        let (w, h) = session.state.size;
        let p = palette(cx);
        col()
            .size_full()
            .p(px(10.))
            .map(toolbar_frame(p))
            .rounded(px(18.))
            .gap(px(8.))
            .child(
                row()
                    .justify_between()
                    .text_color(p.text)
                    .text_size(px(12.))
                    .child(lang(cx).text("scroll.live_preview"))
                    .child(caption(11., p.accent).child(format!("{w} × {h}"))),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .rounded(px(7.))
                    .bg(p.subtle)
                    .overflow_hidden()
                    .when_some(session.texture.clone(), |el, v| el.child(fitted(v))),
            )
    }
}
struct Controls;
impl Render for Controls {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(session) = &state(cx).scroll else {
            return div();
        };
        let p = palette(cx);
        let s = &session.state;
        let auto = if s.auto {
            "scroll.stop_auto"
        } else {
            "scroll.start_auto"
        };
        let axis = if s.direction == Direction::Vertical {
            "scroll.vertical"
        } else {
            "scroll.horizontal"
        };
        let mut bar = hud::bar(p);
        for (key, active, cmd) in [
            (auto, s.auto, Command::Auto),
            (axis, false, Command::Axis),
            ("scroll.auto_crop", s.crop, Command::ReverseCrop),
            ("scroll.crop_top", false, Command::Top),
            ("scroll.crop_bottom", false, Command::Bottom),
        ] {
            bar = bar.child(
                button(key, lang(cx).text(key), p, active)
                    .px(px(6.))
                    .rounded(px(8.))
                    .h(px(28.))
                    .text_size(px(11.5))
                    .on_click(move |_, _, cx| send(cx, cmd)),
            );
        }
        for (key, icon, cmd) in [
            ("ov.pin", "pin", Command::Pin),
            ("ov.done", "check", Command::Copy),
            ("ov.cancel", "x", Command::Cancel),
        ] {
            bar = bar.child(
                icon_button(key, icon, lang(cx).text(key), p, cmd == Command::Copy)
                    .size(px(28.))
                    .on_click(move |_, _, cx| send(cx, cmd)),
            )
        }
        bar
    }
}

#[cfg(test)]
mod checks;
