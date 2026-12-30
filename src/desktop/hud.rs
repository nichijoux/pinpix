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

#[derive(Default, Clone)]
pub(super) struct Group(Rc<RefCell<Vec<AnyWindowHandle>>>);
impl Group {
    pub fn contains(&self, id: WindowId) -> bool {
        self.0.borrow().iter().any(|h| h.window_id() == id)
    }
    pub fn refresh<V: Render + 'static>(&self, cx: &mut App) {
        let window = self.0.borrow().iter().find_map(|h| h.downcast::<V>());
        if let Some(handle) = window {
            let _ = handle.update(cx, |_, w, _| w.refresh());
        }
    }
    pub fn close(self, cx: &mut App) {
        let windows = std::mem::take(&mut *self.0.borrow_mut());
        cx.defer(move |cx| {
            for h in windows {
                close(Some(h), cx)
            }
        });
    }
    pub fn add<V: Render + 'static>(
        &self,
        cx: &mut App,
        area: Rect,
        title: &'static str,
        through: bool,
        view: V,
        failed: fn(&mut App),
    ) {
        let live = Rc::downgrade(&self.0);
        let owner = live.clone();
        let task = cx.open_window(popup_opts(area, false, true), move |w, cx| {
            if let Some(g) = owner.upgrade() {
                let h = win::hwnd(w);
                w.set_window_title(title);
                g.borrow_mut().push(w.window_handle());
                let result = if through {
                    win::opacity(h, 255, true)
                } else {
                    Ok(())
                }
                .and_then(|_| win::popup(h, area, false, true));
                if let Err(e) = result {
                    log::error!("cannot place capture controls: {e}");
                    w.remove_window();
                }
            } else {
                w.remove_window()
            }
            cx.new(|_| view)
        });
        cx.spawn(async move |cx| {
            if let Err(e) = task.await {
                log::error!("capture window: {e}");
                cx.update(|cx| {
                    if cx.has_global::<Desktop>() && live.upgrade().is_some() {
                        failed(cx)
                    }
                });
            }
        })
        .detach()
    }
    #[cfg(test)]
    pub fn handles(&self) -> Vec<AnyWindowHandle> {
        self.0.borrow().clone()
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
        .bg(p.toolbar)
        .border_1()
        .border_color(p.toolbar_line)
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
