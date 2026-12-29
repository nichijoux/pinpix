use super::*;
struct Countdown {
    focus: FocusHandle,
    left: i32,
}
#[cfg(test)]
mod contract;
pub(in crate::desktop) fn start(cx: &mut App) {
    let Some(m) = capture::at(capture::cursor()) else {
        return;
    };
    let group = &mut edit(cx).capture;
    group.delay_id += 1;
    let id = group.delay_id;
    let previous = group.delay.take();
    close(previous, cx);
    let mut left = state(cx).settings.delay_seconds;
    if left < 1 {
        left = 3;
    }
    let center = m.work.center();
    let r = Rect::xywh(
        center.x - (68. * m.scale) as i32,
        center.y - (24. * m.scale) as i32,
        (136. * m.scale) as i32,
        (48. * m.scale) as i32,
    );
    open(popup_opts(r, true, true), cx, move |w, cx| {
        if state(cx).capture.delay_id != id {
            w.remove_window();
        } else {
            let _ = win::popup(win::hwnd(w), r, true, true);
            edit(cx).capture.delay = Some(w.window_handle());
        }
        cx.new(|cx: &mut Context<Countdown>| {
            let focus = cx.focus_handle();
            focus.focus(w, cx);
            cx.spawn(async move |weak, cx| {
                for n in (0..left).rev() {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    if weak
                        .update(cx, |this, cx| {
                            if !cx.has_global::<Desktop>() || state(cx).capture.delay_id != id {
                                return false;
                            }
                            if n == 0 {
                                let handle = edit(cx).capture.delay.take();
                                close(handle, cx);
                                cx.defer(move |cx| {
                                    if state(cx).capture.delay_id == id {
                                        super::start(cx)
                                    }
                                });
                            } else {
                                this.left = n;
                                cx.notify();
                            }
                            true
                        })
                        .ok()
                        != Some(true)
                    {
                        break;
                    }
                }
            })
            .detach();
            Countdown { focus, left }
        })
    })
}
impl Render for Countdown {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        row()
            .size_full()
            .track_focus(&self.focus)
            .bg(p.surface)
            .rounded_full()
            .justify_center()
            .gap(px(9.))
            .text_color(p.text)
            .text_size(px(14.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(icon("timer", p.accent, 16.))
            .child(lang(cx).format("delay.countdown", &[&self.left]))
            .child(
                icon_button("cancel", "x", t(cx, "ov.cancel"), p, false)
                    .on_click(|_, w, _| w.remove_window()),
            )
            .on_key_down(|e, window, _| {
                if e.keystroke.key == "escape" {
                    window.remove_window()
                }
            })
    }
}
