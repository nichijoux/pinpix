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
                    title: line(title, px(13.5), FontWeight::SEMIBOLD, p.text),
                    hint: line(shortcut, px(10.5), FontWeight::NORMAL, p.muted),
                    dark: p.dark,
                    font,
                    scale,
                });
                self.0.insert(name, lines.clone());
                lines
            }
        };
        let label = lines.title.text.clone();
        let width = lines.title.width;
        // Two equal tiles share the space after sidebar, page padding and gap.
        let inner = (w.viewport_size().width - px(184. + 52. + 12.)) / 2. - px(32.);
        let key_width = shortcut
            .split('+')
            .map(|key| 16. + 6.3 * key.chars().count() as f32)
            .sum::<f32>()
            - 4.;
        if width + px(60. + key_width) > inner {
            return wrapped(name, title, shortcut, p);
        }
        let title = canvas(
            |_, _, _| (),
            move |b, _, w, cx| {
                let _ = lines
                    .title
                    .paint(b.origin, b.size.height, TextAlign::Left, None, w, cx);
            },
        )
        .h(px(21.))
        .w(width);
        let face = row()
            .flex_1()
            .min_w_0()
            .gap(px(12.))
            .child(well(p, name, 36., name == "scan"))
            .child(div().flex_1().min_w_0().overflow_hidden().child(title))
            .when(!shortcut.is_empty(), |el| {
                el.child(
                    keycaps(shortcut, p, p.subtle)
                        .max_w(relative(0.54))
                        .overflow_hidden(),
                )
            });
        (label, face.into_any())
    }
}

fn wrapped(name: &str, title: &str, shortcut: &str, p: Palette) -> (SharedString, AnyElement) {
    let label = SharedString::from(title.to_owned());
    let face = row()
        .flex_1()
        .min_w_0()
        .gap(px(12.))
        .child(well(p, name, 36., name == "scan"))
        .child(
            col()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(
                    div()
                        .truncate()
                        .text_size(px(13.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(label.clone()),
                )
                .when(!shortcut.is_empty(), |el| {
                    el.child(
                        div()
                            .truncate()
                            .font_family("Cascadia Mono")
                            .text_size(px(10.5))
                            .text_color(p.sub)
                            .child(shortcut.to_owned()),
                    )
                }),
        );
    (label, face.into_any())
}
