use super::*;
use pinpix::native::host::{accelerator, key_name};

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
// Trying a slot before a later shortcut could steal its chord. Compare
// canonical Windows key combinations first, including imported aliases.
fn try_binding(
    keys: &mut Hotkeys,
    index: usize,
    value: &str,
    mut register: impl FnMut(&Hotkeys) -> Vec<usize>,
) -> bool {
    let mut next = keys.clone();
    next.set(index, value.into());
    let taken = accelerator(value).is_some_and(|key| {
        keys.entries()
            .iter()
            .enumerate()
            .any(|(i, s)| i != index && accelerator(s) == Some(key))
    });
    if taken || register(&next).contains(&index) {
        register(keys);
        return false;
    }
    *keys = next;
    true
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
                    let index = record.index;
                    self.recorder = None;
                    let s = edit(cx);
                    let updated = try_binding(&mut s.settings.hotkeys, index, &accel, |keys| {
                        bind(s.system_integration, &mut s.host, keys)
                    });
                    if !updated {
                        let message = s.lang.pick(
                            "快捷键不可用，已保留原设置",
                            "Shortcut unavailable. Kept the previous setting.",
                        );
                        toast::show(cx, message);
                    } else if save(cx) {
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
            lang(cx).text("hk.reset_default"),
            p,
            false,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.recorder = None;
            edit(cx).settings.hotkeys = Hotkeys::default();
            let failures = rebind(cx);
            if save(cx) {
                binding_notice(cx, failures, "toast.hk_reset");
            }
            cx.notify();
        }))
    }
    pub(super) fn shortcuts(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let l = lang(cx);
        let mut group = col().bg(p.surface).rounded(px(18.));
        let entries = state(cx).settings.hotkeys.entries();
        for (i, (name, ico, _)) in SHORTCUTS.into_iter().enumerate() {
            let label = l.text(name);
            let recording = self.recorder.as_ref().filter(|r| r.index == i);
            let (value, hint, color) = match recording {
                Some(r) => {
                    let value = if r.hint.is_empty() {
                        t(cx, "hk.press_prompt")
                    } else {
                        r.hint.clone()
                    };
                    let color = if r.invalid { p.danger } else { p.accent };
                    (
                        div().truncate().child(value),
                        l.text("hk.esc_cancel"),
                        color,
                    )
                }
                None if entries[i].is_empty() => (
                    div().truncate().child(l.text("hk.click_to_record")),
                    "",
                    p.text,
                ),
                None => {
                    let value = if entries[i].len() <= 18 {
                        keycaps(entries[i], p, p.surface)
                    } else {
                        div().truncate().child(entries[i].to_owned())
                    };
                    (value, l.text("hk.click_to_edit"), p.text)
                }
            };
            let control = button_row(("binding", i), l.format("hk.set_label", &[&label]))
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
                .text_color(color)
                .hover(move |el| el.bg(p.hover))
                .focus_visible(move |e| e.border_1().border_color(p.accent))
                .child(value)
                .child(caption(11., p.muted).child(hint))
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
