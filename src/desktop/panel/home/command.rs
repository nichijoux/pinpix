use super::*;
use std::rc::Rc;
#[cfg(test)]
mod checks;

/// Cache the shaped title and the keycap layout for each capture button.
#[derive(Default)]
pub(in crate::desktop::panel) struct Commands(HashMap<&'static str, Rc<Lines>>);
struct Lines {
    title: ShapedLine,
    hint: String,
    key_width: Pixels,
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
        title: &'static str,
        shortcut: &str,
    ) -> (SharedString, AnyElement) {
        let face = row()
            .flex_1()
            .min_w_0()
            .gap(px(12.))
            .child(well(p, name, 36., name == "scan"));
        if shortcut.contains(['\r', '\n']) || shortcut.is_empty() {
            self.0.remove(name);
            return wrapped(face, title, shortcut, p);
        }
        let style = w.text_style();
        let font = style.font();
        let scale = w.scale_factor();
        let lines = match self.0.get(name) {
            Some(pair)
                if pair.title.text.as_ref() == title
                    && pair.hint == shortcut
                    && pair.font == font
                    && pair.dark == p.dark
                    && pair.scale == scale =>
            {
                pair.clone()
            }
            _ => {
                let mut run = style.to_run(title.len());
                run.font.weight = FontWeight::SEMIBOLD;
                run.color = p.text.into();
                let key_width = shortcut
                    .split('+')
                    .map(|key| 16. + 6.3 * key.chars().count() as f32)
                    .sum::<f32>()
                    - 4.;
                let lines = Rc::new(Lines {
                    title: w
                        .text_system()
                        .shape_line(title.into(), px(13.5), &[run], None),
                    hint: shortcut.to_owned(),
                    key_width: px(key_width),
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
        if width + px(60.) + lines.key_width > inner {
            return wrapped(face, title, shortcut, p);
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
        let face = face
            .child(div().flex_1().min_w_0().overflow_hidden().child(title))
            .child(
                keycaps(shortcut, p, p.subtle)
                    .max_w(relative(0.54))
                    .overflow_hidden(),
            );
        (label, face.into_any())
    }
}

fn wrapped(
    face: Div,
    title: &'static str,
    shortcut: &str,
    p: Palette,
) -> (SharedString, AnyElement) {
    let label = SharedString::from(title);
    let face = face.child(
        expanding_column()
            .gap(px(2.))
            .child(
                div()
                    .truncate()
                    .text_size(px(13.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(label.clone()),
            )
            .when(!shortcut.is_empty(), |el| {
                el.child(mono(10.5, p.sub).truncate().child(shortcut.to_owned()))
            }),
    );
    (label, face.into_any())
}
