//! Non-activating capture controls. Coordinates follow the baseline's DIP
//! formulas, including the left clamp and the fixed 1880 preview threshold.
use super::{kit::*, *};
use pinpix::geometry::Rect;
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Copy, Debug)]
pub(super) struct Layout {
    pub frame: Rect,
    pub preview: Rect,
    pub scroll: Rect,
    pub record: Rect,
    scale: f32,
}
impl Layout {
    pub fn new(area: Rect, scale: f32) -> Self {
        let scale = if scale <= 0. { 1. } else { scale };
        let dip = |v: i32| (v as f64 / scale as f64).round() as i32;
        let (x, y, w, h) = (
            dip(area.l),
            dip(area.t),
            dip(area.w()).max(40),
            dip(area.h()).max(40),
        );
        let mut side = x + w + 14;
        if side + 212 > 1880 {
            side = (x - 212 - 14).max(12)
        }
        let below = y + h + 12;
        let above = y - 42 - 12;
        Self {
            frame: Rect::xywh(x - 2, y - 2, w + 4, h + 4),
            preview: Rect::xywh(side, y, 212, h.clamp(240, 460)),
            scroll: Rect::xywh((x + (w - 520) / 2).max(12), below, 520, 42),
            record: Rect::xywh(
                (x + (w - 332) / 2).max(12),
                if above < 12 { below } else { above },
                332,
                42,
            ),
            scale,
        }
    }
    pub fn px(self, dip: Rect) -> Rect {
        let round = |v: i32| (v as f64 * self.scale as f64).round() as i32;
        Rect::xywh(round(dip.l), round(dip.t), round(dip.w()), round(dip.h()))
    }
}

#[derive(Clone)]
pub(super) struct Group {
    windows: Rc<RefCell<Vec<AnyWindowHandle>>>,
    cancel: fn(&mut App),
}
impl Group {
    pub fn new(cancel: fn(&mut App)) -> Self {
        Self {
            windows: Default::default(),
            cancel,
        }
    }
    pub fn on_close(&self, id: WindowId) -> Option<fn(&mut App)> {
        self.windows
            .borrow()
            .iter()
            .any(|h| h.window_id() == id)
            .then_some(self.cancel)
    }
    pub fn refresh<V: Render + 'static>(&self, cx: &mut App) {
        let window = self.windows.borrow().iter().find_map(|h| h.downcast::<V>());
        if let Some(handle) = window {
            let _ = handle.update(cx, |_, w, _| w.refresh());
        }
    }
    pub fn close(self, cx: &mut App) {
        close_windows(cx, std::mem::take(&mut *self.windows.borrow_mut()));
    }
    pub fn frame(&self, cx: &mut App, layout: Layout, record: bool) {
        let title = if record {
            "PinPix Record Frame"
        } else {
            "PinPix Scroll Frame"
        };
        self.open(cx, layout.px(layout.frame), title, true, Border(record));
    }
    pub fn open(
        &self,
        cx: &mut App,
        area: Rect,
        title: &'static str,
        through: bool,
        view: impl Render + 'static,
    ) {
        let live = Rc::downgrade(&self.windows);
        let owner = live.clone();
        let cancel = self.cancel;
        let failed = move |cx: &mut App| {
            if live.upgrade().is_some() {
                cancel(cx)
            }
        };
        open_or_else(popup_opts(area, false, true), cx, failed, move |w, cx| {
            if let Some(g) = owner.upgrade() {
                let h = win::hwnd(w);
                w.set_window_title(title);
                g.borrow_mut().push(w.window_handle());
                let place = || -> anyhow::Result<()> {
                    if through {
                        win::opacity(h, 255, true)?;
                    }
                    win::popup(h, area, false, true)
                };
                if let Err(e) = place() {
                    log::error!("cannot place capture controls: {e}");
                    w.remove_window();
                }
            } else {
                w.remove_window()
            }
            cx.new(|_| view)
        });
    }
    #[cfg(test)]
    pub fn handles(&self) -> Vec<AnyWindowHandle> {
        self.windows.borrow().clone()
    }
}
pub(super) struct Border(pub bool);
impl Render for Border {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        div()
            .size_full()
            .border_2()
            .border_color(if self.0 { p.danger } else { p.accent })
            .rounded(px(4.))
    }
}
pub(super) fn bar(p: Palette) -> Div {
    row()
        .size_full()
        .justify_between()
        .px(px(8.))
        .gap(px(3.))
        .rounded(px(16.))
        .map(toolbar_frame(p))
        .text_color(p.text)
        .text_size(px(12.))
}
#[cfg(test)]
mod tests {
    use super::*;
    use pinpix::geometry::pt;
    use std::prelude::v1::test;
    #[test]
    fn legacy_dip_positions() {
        for (area, scale, expected) in [
            (
                [-900, 30, -500, 230],
                1.,
                [(-902, 28), (-486, 30), (12, 242), (12, 242)],
            ),
            (
                [150, -600, 750, -300],
                1.5,
                [(98, -402), (514, -400), (40, -188), (134, -188)],
            ),
            (
                [80, 80, 880, 400],
                1.25,
                [(62, 62), (718, 64), (124, 332), (218, 332)],
            ),
            (
                [3000, 500, 3800, 900],
                2.,
                [(1498, 248), (1274, 250), (1440, 462), (1534, 196)],
            ),
        ] {
            let pos = Layout::new(area.into(), scale);
            assert_eq!(
                [pos.frame, pos.preview, pos.scroll, pos.record].map(Rect::start),
                expected.map(|(x, y)| pt(x, y))
            );
        }
    }
}
