use super::*;
use pinpix::{native::host::key_name, settings::Hotkeys};

pub(super) struct Recording {
    index: usize,
    hint: String,
    invalid: bool,
}
impl Recording {
    fn preview(&mut self, m: Modifiers) {
        let keys = modifiers(m);
        if keys.is_empty() && self.invalid {
            return;
        }
        self.invalid = false;
        self.hint = if keys.is_empty() {
            String::new()
        } else {
            format!("{} + …", keys.join(" + "))
        };
    }
}
fn modifiers(m: Modifiers) -> Vec<&'static str> {
    [
        (m.control, "Ctrl"),
        (m.alt, "Alt"),
        (m.shift, "Shift"),
        (m.platform, "Super"),
    ]
    .into_iter()
    .filter_map(|(on, s)| on.then_some(s))
    .collect()
}

#[derive(PartialEq, Debug)]
enum Edit {
    Cancel,
    Bind(String),
    Invalid,
    Preview,
}
fn key(k: &str, m: Modifiers) -> Edit {
    if k == "escape" {
        return Edit::Cancel;
    }
    let mut mods = modifiers(m);
    if mods.is_empty() && matches!(k, "delete" | "backspace") {
        return Edit::Bind(String::new());
    }
    let Some((name, vk)) = key_name(k) else {
        return Edit::Preview;
    };
    if mods.is_empty() && !(112..=123).contains(&vk) {
        return Edit::Invalid;
    }
    mods.push(&name);
    Edit::Bind(mods.join("+"))
}
impl Panel {
    pub(super) fn stop_recording(&mut self, cx: &mut App) {
        if self.recorder.take().is_some() {
            rebind(cx);
        }
    }
    pub(super) fn modifiers(
        &mut self,
        e: &ModifiersChangedEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(record) = &mut self.recorder {
            record.preview(e.modifiers);
            cx.notify();
        }
    }
    pub(super) fn key_up(&mut self, e: &KeyUpEvent, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(record) = &mut self.recorder {
            if modifiers(e.keystroke.modifiers).is_empty()
                && !record.hint.is_empty()
                && !record.invalid
            {
                record.hint.clear();
                cx.notify();
            }
            cx.stop_propagation();
            w.prevent_default();
        }
    }
    pub(super) fn key_down(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(record) = &mut self.recorder {
            match key(&e.keystroke.key, e.keystroke.modifiers) {
                Edit::Cancel => self.stop_recording(cx),
                Edit::Bind(accel) => {
                    edit(cx).settings.hotkeys.set(record.index, accel.clone());
                    self.stop_recording(cx);
                    if save(cx) {
                        let msg = if accel.is_empty() {
                            t(cx, "toast.hk_cleared")
                        } else {
                            lang(cx).format("toast.hk_bound", &[&accel])
                        };
                        toast::show(cx, msg);
                    }
                }
                Edit::Invalid => {
                    record.hint = t(cx, "hk.need_mod_hint");
                    record.invalid = true
                }
                Edit::Preview => record.preview(e.keystroke.modifiers),
            }
            cx.stop_propagation();
            w.prevent_default();
            cx.notify();
        }
    }
    pub(super) fn reset_shortcuts(&self, p: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        labeled_button(
            "reset",
            "rotate-ccw-clock",
            t(cx, "hk.reset_default"),
            p,
            false,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.recorder = None;
            edit(cx).settings.hotkeys = Hotkeys::default();
            rebind(cx);
            if save(cx) {
                let text = t(cx, "toast.hk_reset");
                toast::show(cx, text);
            }
            cx.notify();
        }))
    }
    pub(super) fn shortcuts(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut group = col().bg(p.surface).rounded(px(18.));
        let entries = state(cx).settings.hotkeys.entries();
        for (i, (name, ico)) in [
            ("hk.capture", "scan"),
            ("hk.pin_clipboard", "pin"),
            ("hk.restore_pin", "rotate-ccw-clock"),
            ("hk.scroll", "arrow-down-to-line"),
            ("hk.record", "video"),
            ("hk.fullscreen", "monitor"),
            ("hk.delay", "timer"),
        ]
        .into_iter()
        .enumerate()
        {
            let label = t(cx, name);
            let recording = self.recorder.as_ref().filter(|r| r.index == i);
            let value = if let Some(r) = recording {
                if r.hint.is_empty() {
                    t(cx, "hk.press_prompt")
                } else {
                    r.hint.clone()
                }
            } else if entries[i].is_empty() {
                t(cx, "hk.click_to_record")
            } else {
                entries[i].into()
            };
            let hint = if recording.is_some() {
                t(cx, "hk.esc_cancel")
            } else if !entries[i].is_empty() {
                t(cx, "hk.click_to_edit")
            } else {
                String::new()
            };
            let control = row()
                .id(("binding", i))
                .role(Role::Button)
                .aria_label(lang(cx).format("hk.set_label", &[&label]))
                .cursor_pointer()
                .tab_stop(true)
                .rounded(px(10.))
                .h(px(34.))
                .w(px(224.))
                .px(px(11.))
                .justify_between()
                .bg(if recording.is_some() {
                    p.soft
                } else {
                    p.subtle
                })
                .text_size(px(12.))
                .text_color(if recording.is_some_and(|r| r.invalid) {
                    p.danger
                } else if recording.is_some() {
                    p.accent
                } else {
                    p.text
                })
                .hover(move |el| el.bg(p.hover))
                .focus_visible(move |e| e.border_1().border_color(p.accent))
                .map(|d| {
                    if recording.is_none() && !entries[i].is_empty() && entries[i].len() <= 18 {
                        d.child(keycaps(entries[i], p, p.surface))
                    } else {
                        d.child(div().truncate().child(value))
                    }
                })
                .child(div().text_color(p.muted).text_size(px(11.)).child(hint))
                .on_click(cx.listener(move |this, _, w, cx| {
                    if this.recorder.as_ref().is_some_and(|r| r.index == i) {
                        this.stop_recording(cx);
                    } else {
                        edit(cx).host.unbind();
                        this.focus.focus(w, cx);
                        this.recorder = Some(Recording {
                            index: i,
                            hint: String::new(),
                            invalid: false,
                        });
                    }
                    cx.notify();
                }));
            group = group.child(
                row()
                    .gap(px(12.))
                    .h(px(58.))
                    .px(px(18.))
                    .text_size(px(13.5))
                    .font_weight(FontWeight::MEDIUM)
                    .when(i > 0, |d| d.border_t_1().border_color(p.divider))
                    .child(well(p, ico, 32., false))
                    .child(div().flex_1().child(label))
                    .child(control),
            )
        }
        group
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;
    #[test]
    fn key_chords_and_cancellation() {
        let all = Modifiers {
            control: true,
            alt: true,
            shift: true,
            platform: true,
            ..Default::default()
        };
        assert_eq!(key("a", all), Edit::Bind("Ctrl+Alt+Shift+Super+A".into()));
        assert_eq!(key("f12", Default::default()), Edit::Bind("F12".into()));
        assert_eq!(key("escape", all), Edit::Cancel);
        assert_eq!(key("delete", Default::default()), Edit::Bind(String::new()));
        assert_eq!(key("k", Default::default()), Edit::Invalid);
        assert_eq!(key("shift", all), Edit::Preview);
        assert_eq!(
            key("pageup", all),
            Edit::Bind("Ctrl+Alt+Shift+Super+PageUp".into())
        );
    }
}

#[cfg(test)]
mod checks;
