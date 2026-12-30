use super::{kit::*, *};
use pinpix::{
    geometry::{Rect, pt},
    scroll::{Command, Event, Events, Runner, Status},
    stitch::Direction,
};

pub(super) struct Session {
    runner: Runner,
    group: hud::Group,
    state: Status,
    texture: Option<Arc<RenderImage>>,
    opened: bool,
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
        group: Default::default(),
        state: Status::default(),
        texture: None,
        opened: false,
    });
    let layout = hud::Layout::new(area, scale);
    cx.spawn(async move |cx| {
        loop {
            let event = events.recv().await.unwrap_or(Event::Closed);
            let done = !matches!(event, Event::Update(_));
            cx.update(|cx| {
                if !cx.has_global::<Desktop>() {
                    return;
                }
                match event {
                    Event::Update(status) => update(cx, status, layout),
                    Event::Finished { pin, image } => {
                        teardown(cx);
                        if let Some(image) = image {
                            if pin {
                                pins::captured(cx, Arc::new(image), pt(140, 80), "长截图".into())
                            } else {
                                let title = format!("长截图 {}×{}", image.width(), image.height());
                                copy_image(cx, Arc::new(image), Some(title));
                            }
                        }
                    }
                    Event::Closed => teardown(cx),
                    Event::Failed(error) => {
                        teardown(cx);
                        toast::show(cx, lang(cx).format("scroll.failed", &[&error]))
                    }
                }
            });
            if done {
                break;
            }
        }
    })
    .detach();
}
fn update(cx: &mut App, status: Status, layout: hud::Layout) {
    let Some(session) = &mut edit(cx).scroll else {
        return;
    };
    let same = match (&status.preview, &session.state.preview) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    };
    let preview_changed = !same || session.state.size != status.size;
    let controls_changed = session.state.auto != status.auto
        || session.state.direction != status.direction
        || session.state.crop != status.crop;
    let old = if same {
        None
    } else {
        let next = status.preview.as_ref().map(|p| render_image((**p).clone()));
        std::mem::replace(&mut session.texture, next)
    };
    session.state = status;
    let group = session.group.clone();
    if !session.opened {
        session.opened = true;
        group.add(
            cx,
            layout.px(layout.frame),
            "PinPix Scroll Frame",
            true,
            hud::Border(false),
            cancel,
        );
        group.add(
            cx,
            layout.px(layout.preview),
            "PinPix Scroll Preview",
            false,
            Preview,
            cancel,
        );
        group.add(
            cx,
            layout.px(layout.scroll),
            "PinPix Scroll Controls",
            false,
            Controls,
            cancel,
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
pub(super) fn closed(cx: &mut App, id: WindowId) {
    if state(cx)
        .scroll
        .as_ref()
        .is_some_and(|s| s.group.contains(id))
    {
        cancel(cx)
    }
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
            .bg(p.toolbar)
            .border_1()
            .border_color(p.toolbar_line)
            .rounded(px(18.))
            .gap(px(8.))
            .child(
                row()
                    .justify_between()
                    .text_color(p.text)
                    .text_size(px(12.))
                    .child(t(cx, "scroll.live_preview"))
                    .child(
                        div()
                            .text_color(p.accent)
                            .text_size(px(11.))
                            .child(format!("{w} × {h}")),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .rounded(px(7.))
                    .bg(p.subtle)
                    .overflow_hidden()
                    .when_some(session.texture.clone(), |el, v| {
                        el.child(img(v).size_full().object_fit(ObjectFit::Contain))
                    }),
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
                button(key, t(cx, key), p, active)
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
                icon_button(key, icon, t(cx, key), p, cmd == Command::Copy)
                    .size(px(28.))
                    .on_click(move |_, _, cx| send(cx, cmd)),
            )
        }
        bar
    }
}

#[cfg(test)]
mod checks;
