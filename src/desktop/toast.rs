use super::{kit::*, *};
use pinpix::geometry::Rect;

fn estimate(s: &str) -> f32 {
    s.chars()
        .map(|c| match c {
            c if !c.is_ascii() => 12.6,
            ' ' => 4.,
            'A'..='Z' => 7.8,
            '0'..='9' => 7.2,
            c if ".,:;!'|ilIjtf()".contains(c) => 4.2,
            _ => 6.8,
        })
        .sum()
}
fn width(text: &str, action: &str) -> i32 {
    (estimate(text)
        + 32.
        + if action.is_empty() {
            0.
        } else {
            56. + estimate(action)
        })
    .ceil()
    .clamp(76., 480.) as i32
}
struct Toast {
    msg: String,
    action: String,
    path: Option<PathBuf>,
}
pub(super) fn show(cx: &mut App, msg: impl Into<String>) {
    display(cx, msg.into(), None)
}
pub(super) fn saved(cx: &mut App, msg: String, path: PathBuf) {
    display(cx, msg, Some(path))
}
fn display(cx: &mut App, msg: String, path: Option<PathBuf>) {
    let Some(m) = capture::at(capture::cursor()) else {
        return;
    };
    let actionable = path.is_some();
    let action = if actionable {
        lang(cx).pick("定位", "Show").to_string()
    } else {
        String::new()
    };
    let w = ((width(&msg, &action) + 72) as f32 * m.scale).ceil() as i32;
    let h = (112. * m.scale).ceil() as i32;
    let r = Rect::xywh(
        m.work.center().x - w / 2,
        m.work.b - h - (38. * m.scale) as i32,
        w,
        h,
    )
    .fit(m.work);
    let previous = edit(cx).toast.take();
    close(previous, cx);
    edit(cx).toast_id += 1;
    let id = state(cx).toast_id;
    open(popup_opts(r, false, true), cx, move |window, cx| {
        if state(cx).toast_id != id {
            window.remove_window();
        } else {
            let hwnd = win::hwnd(window);
            let _ = win::popup(hwnd, r, false, true);
            if !actionable {
                let _ = win::opacity(hwnd, 255, true);
            }
            edit(cx).toast = Some(window.window_handle());
            after(cx, if actionable { 4500 } else { 2200 }, move |cx| {
                if state(cx).toast_id == id {
                    let win = edit(cx).toast.take();
                    close(win, cx);
                }
            });
        }
        cx.new(|_| Toast { msg, action, path })
    });
}
impl Render for Toast {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        row().size_full().justify_center().px(px(36.)).child(
            row()
                .w_full()
                .h(px(40.))
                .justify_center()
                .px(px(15.))
                .gap(px(10.))
                .rounded_full()
                .shadow_lg()
                .bg(p.surface)
                .text_color(p.text)
                .text_size(px(13.))
                .child(div().truncate().child(self.msg.clone()))
                .when_some(self.path.clone(), |el, path| {
                    el.child(
                        row()
                            .id("explore")
                            .cursor_pointer()
                            .gap(px(4.))
                            .flex_shrink_0()
                            .text_color(p.accent)
                            .child(icon("folder-open", p.accent, 13.))
                            .child(self.action.clone())
                            .on_click(move |_, w, cx| {
                                if state(cx).system_integration {
                                    explore(&path);
                                }
                                w.remove_window()
                            }),
                    )
                }),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;
    #[test]
    fn pill_and_shadow_extent() {
        assert_eq!(width("", ""), 76);
        assert_eq!(width(&"一".repeat(100), ""), 480);
        assert_eq!(width("已复制", "定位"), 151);
        for s in [1., 1.25, 1.5, 2.] {
            assert!(36. * s > (18. * 1.5 + 6.) * s);
        }
    }
}
