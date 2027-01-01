use super::*;

pub(super) const MARKS: [(&str, Mark); 4] = [
    ("pin.mark_highlight", Mark::Highlight),
    ("pin.mark_wavy", Mark::Wavy),
    ("pin.mark_underline", Mark::Underline),
    ("pin.mark_strike", Mark::Strike),
];

struct SelectionBar {
    owner: AnyWindowHandle,
}
impl Render for SelectionBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let handle = self.owner;
        let mut line = row()
            .map(toolbar_frame(p))
            .shadow_md()
            .h(px(30.))
            .rounded(px(12.))
            .px(px(6.))
            .gap(px(3.))
            .absolute()
            .left(px(12.))
            .top(px(12.))
            .text_size(px(11.))
            .text_color(p.text);
        for (key, a) in std::iter::once(("pin.copy_text", Action::Copy))
            .chain(MARKS.map(|(key, m)| (key, Action::Mark(m))))
        {
            line = line.child(
                button(key, lang(cx).text(key), p, false)
                    .bg(rgba(0))
                    .rounded(px(8.))
                    .text_size(px(11.5))
                    .px(px(7.))
                    .h(px(22.))
                    .on_click(move |_, _, cx| dispatch(cx, handle, a)),
            );
        }
        div().relative().size_full().child(line)
    }
}
impl Pin {
    fn bar_bounds(&self, w: &Window, cx: &App) -> Option<Rect> {
        if self.small || self.annotating || self.through || self.words.selected.is_empty() {
            return None;
        }
        let pin = self.bounds(w);
        let m = capture::at(pin.start())?;
        Some(pinpix::pin::external_toolbar(
            pin,
            m.work,
            m.scale,
            lang(cx) == Language::English,
        ))
    }
    pub(super) fn sync_bar(&mut self, w: &Window, cx: &mut Context<Self>) {
        let Some(r) = self.bar_bounds(w, cx) else {
            if let Some(h) = self.bar.take() {
                cx.defer(move |cx| close(Some(h), cx));
            }
            return;
        };
        if let Some(bar) = self.bar
            && bar
                .update(cx, |_, w, _| {
                    let _ = win::move_top(win::hwnd(w), r);
                })
                .is_ok()
        {
            return;
        }
        if self.bar_opening {
            return;
        }
        self.bar_opening = true;
        let owner = self.handle;
        let weak = cx.weak_entity();
        let failed = weak.clone();
        open_or_else(
            popup_opts(r, false, true),
            cx,
            move |cx| {
                let _ = failed.update(cx, |pin, _| pin.bar_opening = false);
            },
            move |w, cx| {
                let handle = w.window_handle();
                let visible = weak
                    .update(cx, |this, _| {
                        this.bar_opening = false;
                        if this.words.selected.is_empty()
                            || this.through
                            || this.annotating
                            || this.small
                        {
                            return false;
                        }
                        this.bar = Some(handle);
                        true
                    })
                    .unwrap_or(false);
                if visible {
                    w.set_window_title("PinPix Selection Bar");
                    let _ = win::popup(win::hwnd(w), r, false, true);
                } else {
                    w.remove_window()
                }
                cx.new(|_| SelectionBar { owner })
            },
        )
    }
    pub(super) fn draw_marks(&self, w: &Window, p: Palette) -> impl IntoElement {
        let size = size_of_view(w);
        let base = self
            .card
            .image()
            .map(|i| i.dimensions())
            .unwrap_or_default();
        let map = |r| self.transform.view_rect(r, base, size);
        let marks = self
            .words
            .marks
            .iter()
            .map(|(kind, r)| (*kind, map(*r)))
            .collect::<Vec<_>>();
        let selected = self
            .words
            .selected
            .iter()
            .filter_map(|&i| self.words.chars.get(i))
            .map(|c| map(c.rect))
            .collect::<Vec<_>>();
        let points = self.draft.as_ref().map(|a| {
            let map = |p| self.transform.to_view(p, base, size);
            let path = if a.kind == Tool::Brush {
                a.points.iter().copied().map(map).collect()
            } else {
                vec![map(a.start), map(a.end)]
            };
            (a.kind, path, a.color)
        });
        canvas(
            |_, _, _| (),
            move |_, _, w, _| {
                let quad = |w: &mut Window, r: Rect, c: Rgba| {
                    w.paint_quad(fill(
                        Bounds::new(
                            point(px(r.l as _), px(r.t as _)),
                            gpui::size(px(r.w() as _), px(r.h() as _)),
                        ),
                        c,
                    ))
                };
                for r in selected {
                    quad(w, r, rgba(0x0071e359))
                }
                for (mark, r) in marks {
                    match mark {
                        Mark::Highlight => quad(w, r, rgba(0xffd32170)),
                        Mark::Strike | Mark::Underline => {
                            let y = if mark == Mark::Strike {
                                r.center().y
                            } else {
                                r.b - 2
                            };
                            quad(w, Rect::xywh(r.l, y, r.w(), 2), p.accent);
                        }
                        Mark::Wavy => {
                            let mut line = PathBuilder::stroke(px(1.5));
                            line.move_to(point(px(r.l as _), px(r.b as _)));
                            for (i, x) in (r.l..=r.r).step_by(2).enumerate() {
                                line.line_to(point(px(x as _), px((r.b - 2 * (i as i32 % 2)) as _)))
                            }
                            if let Ok(path) = line.build() {
                                w.paint_path(path, p.danger)
                            }
                        }
                    }
                }
                if let Some((kind, pts, c)) = points
                    && pts.len() > 1
                {
                    let mut line = PathBuilder::stroke(px(3.));
                    let point_of = |p: Pos| point(px(p.x as _), px(p.y as _));
                    let (a, b) = (pts[0], *pts.last().unwrap());
                    line.move_to(point_of(a));
                    if kind == Tool::Rect {
                        for v in [pos(a.x, b.y), b, pos(b.x, a.y), a] {
                            line.line_to(point_of(v))
                        }
                    } else {
                        for &v in &pts[1..] {
                            line.line_to(point_of(v))
                        }
                        if kind == Tool::Arrow {
                            let d = b - a;
                            let n = d * (12. / d.len().max(1.));
                            let side = pos(-n.y, n.x) * 0.42;
                            line.line_to(point_of(b - n + side));
                            line.move_to(point_of(b));
                            line.line_to(point_of(b - n - side));
                        }
                    }
                    if let Ok(path) = line.build() {
                        w.paint_path(path, rgb(u32::from_be_bytes([0, c[0], c[1], c[2]])))
                    }
                }
            },
        )
        .absolute()
        .size_full()
    }
}
