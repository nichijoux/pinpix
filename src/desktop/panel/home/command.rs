use super::*;
use std::rc::Rc;
#[cfg(test)]
mod checks;

/// Keep a single pair of lines for each of the four capture buttons. The
/// parent button owns accessibility, focus, hover and input dispatch.
#[derive(Default)]
pub(in crate::desktop::panel) struct Commands(HashMap<&'static str, Rc<Lines>>);
struct Lines {
    title: ShapedLine,
    hint: ShapedLine,
    font: Font,
    dark: bool,
    scale: f32,
}

impl Commands {
    pub(super) fn face(
        &mut self,
        w: &Window,
        p: Palette,
        name: &'static str,
        title: &str,
        shortcut: &str,
    ) -> (SharedString, AnyElement) {
        let style = w.text_style();
        let font = style.font();
        let scale = w.scale_factor();
        let line_height =
            |size: f32| w.pixel_snap(style.line_height.to_pixels(px(size).into(), w.rem_size()));
        let title_h = line_height(14.);
        let hint_h = line_height(12.);
        let gap = w.pixel_snap(px(5.));
        let diameter = w.pixel_snap(px(42.));
        let icon_size = w.pixel_snap(px(22.));

        if shortcut.contains(['\r', '\n']) || shortcut.is_empty() {
            self.0.remove(name);
            return wrapped(name, title, shortcut, p);
        }
        let lines = match self.0.get(name) {
            Some(pair)
                if pair.title.text.as_ref() == title
                    && pair.hint.text.as_ref() == shortcut
                    && pair.font == font
                    && pair.dark == p.dark
                    && pair.scale == scale =>
            {
                pair.clone()
            }
            _ => {
                let line = |text: &str, size, weight, color: Rgba| {
                    let mut run = style.to_run(text.len());
                    run.font.weight = weight;
                    run.color = color.into();
                    w.text_system()
                        .shape_line(text.to_owned().into(), size, &[run], None)
                };
                let lines = Rc::new(Lines {
                    title: line(title, px(14.), FontWeight::SEMIBOLD, p.text),
                    hint: line(shortcut, px(12.), FontWeight::NORMAL, p.muted),
                    dark: p.dark,
                    font,
                    scale,
                });
                self.0.insert(name, lines.clone());
                lines
            }
        };
        // At the minimum panel width a card has at least 160 DIP for text.
        // Use natural GPUI wrapping for longer custom key combinations.
        if lines.hint.width > px(160.) || lines.title.width > px(160.) {
            return wrapped(name, title, shortcut, p);
        }
        let label = lines.title.text.clone();
        let path = kit::icon_path(name);
        let height = title_h + gap + hint_h;
        let face = canvas(
            |_, _, _| (),
            move |bounds, _, w, cx| {
                let origin = bounds.origin + point(px(0.), w.pixel_snap((height - diameter) / 2.));
                let tile = Bounds::new(origin, size(diameter, diameter));
                w.paint_quad(fill(tile, p.soft).corner_radii(diameter / 2.));
                let pad = w.pixel_snap((diameter - icon_size) / 2.);
                let rect = Bounds::new(origin + point(pad, pad), size(icon_size, icon_size));
                let _ = w.paint_svg(rect, path, None, Default::default(), p.accent.into(), cx);
                let start = bounds.origin + point(diameter + w.pixel_snap(px(14.)), px(0.));
                let _ = lines
                    .title
                    .paint(start, title_h, TextAlign::Left, None, w, cx);
                let _ = lines.hint.paint(
                    start + point(px(0.), title_h + gap),
                    hint_h,
                    TextAlign::Left,
                    None,
                    w,
                    cx,
                );
            },
        )
        .flex_1()
        .h(height);
        (label, face.into_any())
    }
}

fn wrapped(name: &str, title: &str, shortcut: &str, p: Palette) -> (SharedString, AnyElement) {
    let label = SharedString::from(title.to_owned());
    let row = row()
        .flex_1()
        .gap(px(14.))
        .child(
            row()
                .size(px(42.))
                .justify_center()
                .rounded_full()
                .bg(p.soft)
                .child(icon(name, p.accent, 22.)),
        )
        .child(
            col()
                .flex_1()
                .gap(px(5.))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(label.clone()))
                .child(
                    div()
                        .text_color(p.muted)
                        .text_size(px(12.))
                        .child(shortcut.to_owned()),
                ),
        );
    (label, row.into_any())
}
