use super::*;

// The plain-text selection is projected during paint. A quick Ctrl+C can
// arrive in the same turn as the release, before GPUI's next animation frame.
pub(super) fn project_note_selection(w: &mut Window, cx: &mut App) {
    if gpui_base::TextSelection::has_selection(w, cx) {
        w.refresh();
        w.draw(cx).clear(cx);
        w.refresh();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Copy,
    CopyAll,
    Ocr,
    Translate,
    Scan,
    Annotate,
    Undo,
    Export,
    Rotate,
    Flip,
    Gray,
    Actual,
    Small,
    Pass,
    Close,
    Escape,
    Clear,
    Mark(Mark),
}
impl Pin {
    pub(super) fn clipboard_png(&self) -> Option<history::Png> {
        let Payload::Image { original, .. } = &self.card else {
            return None;
        };
        original
            .as_ref()
            .or_else(|| self.encoding.as_ref()?.png.get())
            .filter(|_| self.marks.is_empty())
            .cloned()
    }
    fn copy_all(&self, cx: &mut App) {
        match &self.card {
            Payload::Image { base, .. } => {
                let source = pinpix::export::Source::new(base.clone(), &self.marks);
                copy::snapshot(cx, self.clipboard_png(), move || {
                    source.render(&Default::default())
                })
            }
            Payload::Color(c) => copy_color(cx, &paint::color_forms(*c)[0]),
            Payload::File(path) if !path.as_os_str().is_empty() => copy_with_message(
                cx,
                path.to_string_lossy().into_owned(),
                t(cx, "toast.copied"),
            ),
            Payload::File(_) => (),
            Payload::Text(s) => copy_text(cx, s.clone()),
        }
    }
    pub(super) fn action(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        use Action::*;
        let image = self.card.image().is_some();
        match action {
            Copy if !self.words.selected.is_empty() => copy_text(cx, self.words.text()),
            Copy if matches!(self.card, Payload::Text(_))
                && !self.small
                && gpui_base::TextSelection::has_selection(w, cx) =>
            {
                w.defer(cx, |w, cx| {
                    if cx.has_global::<Desktop>() {
                        project_note_selection(w, cx);
                        let selected = gpui_base::TextSelection::selected_text(w, cx);
                        if !selected.is_empty() {
                            copy_text(cx, selected);
                        }
                    }
                });
                return;
            }
            Copy | CopyAll => self.copy_all(cx),
            Ocr | Scan if image => {
                let source = self.card.image().unwrap().clone();
                if action == Ocr {
                    recognition::ocr(cx, source)
                } else {
                    recognition::scan(cx, source)
                }
            }
            Translate if image => vision::show(
                cx,
                self.card.image().unwrap().clone(),
                pinpix::ai::Vision::Translate,
            ),
            Escape if self.annotating => {
                self.annotating = false;
                self.draft = None;
            }
            Clear | Escape if !self.words.selected.is_empty() => self.words.selected.clear(),
            Close | Escape => {
                w.remove_window();
                return;
            }
            Annotate if image => {
                self.annotating = !self.annotating;
                self.draft = None;
                self.words.selected.clear();
                self.selecting = None;
                self.hover_word = false;
            }
            Undo if self.annotating => {
                self.marks.pop();
            }
            Mark(style) => self.words.mark(style),
            Export => {
                if let Some(img) = self.card.image() {
                    preview::show(cx, img.clone(), &self.marks)
                }
            }
            Rotate if image => {
                self.transform.rotation = (self.transform.rotation + 90) % 360;
            }
            Flip if image => {
                self.transform.flipped = !self.transform.flipped;
            }
            Gray if image => {
                self.transform.gray = !self.transform.gray;
            }
            Actual if image => {
                self.small = false;
                self.transform.scale = 1.;
            }
            Small => {
                self.small = !self.small;
                if self.small {
                    self.annotating = false;
                    self.draft = None;
                    self.selecting = None;
                    self.hover_word = false;
                }
            }
            Pass => {
                self.through = !self.through;
                if let Some(item) = edit(cx)
                    .pins
                    .live
                    .iter_mut()
                    .find(|item| item.window == self.handle)
                {
                    item.through = self.through
                }
                if self.through {
                    self.words.selected.clear();
                    self.selecting = None;
                    let msg = t(cx, "toast.pin_passthrough");
                    toast::show(cx, msg);
                }
                panel::refresh_home(cx);
            }
            _ => return,
        }
        // Overlap conversion of the new texture with the native resize.
        if matches!(action, Rotate | Flip | Gray | Undo) {
            self.refresh(cx);
        }
        self.apply(w, cx);
    }
    pub(super) fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let m = e.keystroke.modifiers;
        if m.alt || m.shift || m.platform {
            return;
        }
        let a = match (m.control, e.keystroke.key.as_str()) {
            (true, "c") => Action::Copy,
            (true, "z") => Action::Undo,
            (false, "escape") => Action::Escape,
            (false, "r") => Action::Rotate,
            (false, "h") => Action::Flip,
            (false, "g") => Action::Gray,
            (false, "0") => Action::Actual,
            (false, "m") => Action::Small,
            (false, "t") => Action::Pass,
            _ => return,
        };
        self.action(a, w, cx);
        cx.stop_propagation()
    }
    pub(super) fn menu(&self, cx: &mut App) {
        use menu::Item;
        let handle = self.handle;
        let l = lang(cx);
        let entry = |key: &'static str, icon, action, hint: &'static str| {
            Item::new(l.text(key), icon, move |cx| dispatch(cx, handle, action)).hint(hint)
        };
        let mut items = Vec::new();
        if self.card.image().is_some() {
            let selected = !self.words.selected.is_empty();
            if selected && !self.small {
                items.push(entry("pin.menu_copy_text", "copy", Action::Copy, "Ctrl+C"));
                for (label, style) in selection::MARKS {
                    items.push(entry(label, "pencil", Action::Mark(style), ""))
                }
                items.push(entry("pin.menu_clear_selection", "x", Action::Clear, "Esc"));
                items.push(Item::line());
            }
            items.extend([
                entry(
                    "pin.menu_copy_image",
                    "copy",
                    Action::CopyAll,
                    if selected { "" } else { "Ctrl+C" },
                ),
                entry("pin.menu_export", "save", Action::Export, ""),
                entry("pin.menu_annotate", "pencil", Action::Annotate, "").checked(self.annotating),
                entry("pin.menu_translate", "languages", Action::Translate, ""),
                entry("pin.menu_ocr", "scan-text", Action::Ocr, ""),
                entry("pin.menu_scan_qrcode", "scan-qr-code", Action::Scan, ""),
                Item::line(),
                entry("pin.menu_rotate", "rotate-cw", Action::Rotate, "R"),
                entry("pin.menu_flip_h", "flip-horizontal-2", Action::Flip, "H")
                    .checked(self.transform.flipped),
                entry("pin.menu_grayscale", "contrast", Action::Gray, "G")
                    .checked(self.transform.gray),
                entry("pin.menu_reset_size", "maximize", Action::Actual, "0")
                    .enabled(self.small || (self.transform.scale - 1.).abs() >= 0.01),
            ]);
        } else {
            let k = match self.card {
                Payload::Color(_) => "pin.menu_copy_color",
                Payload::File(_) => "pin.menu_copy_path",
                _ => "pin.menu_copy_content",
            };
            items.push(entry(k, "copy", Action::Copy, "Ctrl+C"));
        }
        items.extend([
            entry("pin.menu_thumbnail", "minimize-2", Action::Small, "M").checked(self.small),
            entry("pin.menu_passthrough", "ghost", Action::Pass, "T").checked(self.through),
            Item::line(),
            entry("pin.menu_close", "x", Action::Close, "Esc").danger(),
        ]);
        menu::pin(cx, self.handle, items);
    }
}
