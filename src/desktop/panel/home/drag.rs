//! On Windows GPUI captures the pointer at button-down. A quick drag can
//! leave the thumbnail or even the panel before the first move. Track that
//! gesture at the window and keep the original entry alive across list edits.
use super::*;
use std::{cell::RefCell, rc::Rc};

struct Press {
    entry: Rc<history::Entry>,
    start: Point<Pixels>,
}

#[derive(Clone, Default)]
pub(in crate::desktop::panel) struct Drag(Rc<RefCell<Option<Press>>>);

impl Drag {
    pub(super) fn begin(&self, entry: Rc<history::Entry>, start: Point<Pixels>) {
        self.0.replace(Some(Press { entry, start }));
    }
    pub(in crate::desktop::panel) fn cancel(&self) {
        self.0.take();
    }
    pub(super) fn released_on(&self, id: u64) -> bool {
        self.0.take().is_some_and(|p| p.entry.id == id)
    }
    fn advance(&self, ev: &MouseMoveEvent) -> Option<Rc<history::Entry>> {
        let mut current = self.0.borrow_mut();
        let start = current.as_ref()?.start;
        if ev.pressed_button != Some(MouseButton::Left) {
            current.take();
            return None;
        }
        if (ev.position.x - start.x).abs() > px(4.) || (ev.position.y - start.y).abs() > px(4.) {
            return current.take().map(|p| p.entry);
        }
        None
    }
    pub(super) fn tracker(&self) -> impl IntoElement {
        let tracking = self.clone();
        let release = self.clone();
        canvas(
            |_, _, _| (),
            move |_, _, w, _| {
                w.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture()
                        && let Some(entry) = tracking.advance(ev)
                        && cx.has_global::<Desktop>()
                        && state(cx).system_integration
                    {
                        pinpix::native::drag::enqueue(state(cx).host.hwnd, (*entry).clone());
                    }
                });
                w.on_mouse_event(move |ev: &MouseUpEvent, phase, _, cx| {
                    if phase.capture()
                        && ev.button == MouseButton::Left
                        && release.0.borrow().is_some()
                    {
                        // Give the row's ClickEvent the first opportunity to consume it.
                        let drag = release.clone();
                        cx.defer(move |_| drag.cancel());
                    }
                });
            },
        )
        .absolute()
        .size_full()
    }
}

#[cfg(test)]
mod checks;
