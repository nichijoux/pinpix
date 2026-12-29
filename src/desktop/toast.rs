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
#[derive(Clone)]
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
// GPUI unregisters a window synchronously but schedules RevokeDragDrop
// and DestroyWindow for the next turn. Retire the active handle only once
// Windows has finished destroying it. A replacement has its own window id.
pub(super) fn closed(cx: &mut App, id: WindowId) {
    let s = state(cx);
    if !s.toast.is_some_and(|h| h.window_id() == id) {
        return;
    }
    if unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(s.toast_hwnd)) }.as_bool() {
        after(cx, 8, move |cx| closed(cx, id));
    } else {
        edit(cx).toast = None;
        edit(cx).toast_hwnd = Default::default();
    }
}
fn display(cx: &mut App, msg: String, path: Option<PathBuf>) {
    if msg.trim().is_empty() {
        return;
    }
    let actionable = path.is_some();
    let action = if actionable {
        t(cx, "toast.open_folder")
    } else {
        String::new()
    };
    let pill = width(&msg, &action);
    let screens = capture::monitors();
    let (x, y, scale) = screens
        .iter()
        .find(|m| m.primary)
        .or_else(|| screens.first())
        .map(|m| {
            let dip = |n: i32| (n as f32 / m.scale) as i32;
            (
                dip(m.work.l) + (dip(m.work.w()) - pill) / 2,
                dip(m.work.b) - 76,
                m.scale,
            )
        })
        .unwrap_or((800, 960, 1.));
    let real = |n: i32| (n as f32 * scale).round() as i32;
    let r = Rect::xywh(real(x - 36), real(y - 36), real(pill + 72), real(112));
    let next = Toast { msg, action, path };
    edit(cx).toast_id += 1;
    let id = state(cx).toast_id;
    let place = move |window: &mut Window, cx: &mut App| {
        let hwnd = win::hwnd(window);
        let _ = win::popup(hwnd, r, false, true);
        let _ = win::opacity(hwnd, 255, !actionable);
        edit(cx).toast = Some(window.window_handle());
        edit(cx).toast_hwnd = hwnd;
        after(cx, if actionable { 4500 } else { 2200 }, move |cx| {
            if state(cx).toast_id == id {
                close(state(cx).toast, cx);
            }
        });
    };
    // Updating one HWND also avoids dropping the new action when an earlier
    // notification's dismissal arrives.
    if let Some(previous) = state(cx).toast {
        let result = previous.update(cx, |root, w, cx| {
            let Ok(view) = root.downcast::<Toast>() else {
                return false;
            };
            place(w, cx);
            view.update(cx, |view, cx| {
                *view = next.clone();
                cx.notify();
            });
            true
        });
        if result.unwrap_or(false) {
            return;
        }
    }
    open(popup_opts(r, false, true), cx, move |window, cx| {
        if !cx.has_global::<Desktop>() || state(cx).toast_id != id {
            window.remove_window();
        } else {
            window.set_window_title("PinPix Toast");
            place(window, cx);
        }
        cx.new(|_| next)
    });
}
impl Render for Toast {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        row()
            .size_full()
            .justify_center()
            .px(px(36.))
            .child(popover(
                "toast-enter",
                row()
                    .w_full()
                    .h(px(40.))
                    .justify_center()
                    .px(px(15.))
                    .gap(px(10.))
                    .rounded_full()
                    .shadow_lg()
                    .bg(p.toolbar)
                    .border_1()
                    .border_color(p.toolbar_line)
                    .text_color(p.text)
                    .text_size(px(13.))
                    .child(div().truncate().child(self.msg.clone()))
                    .when_some(self.path.clone(), |el, path| {
                        el.child(div().w(px(1.)).h(px(16.)).bg(p.line)).child(
                            row()
                                .id("explore")
                                .role(Role::Button)
                                .aria_label(self.action.clone())
                                .cursor_pointer()
                                .h(px(24.))
                                .px(px(9.))
                                .rounded_full()
                                .bg(p.soft)
                                .hover(move |d| d.bg(p.hover))
                                .gap(px(4.))
                                .flex_shrink_0()
                                .text_color(p.accent)
                                .child(icon("folder-open", p.accent, 13.))
                                .child(self.action.clone())
                                .on_click(move |_, w, cx| {
                                    edit(cx).toast_id += 1;
                                    if state(cx).system_integration {
                                        explore(&path);
                                    }
                                    w.remove_window()
                                }),
                        )
                    }),
                8.,
            ))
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

#[cfg(test)]
pub(super) fn contents(cx: &mut App) -> (String, String) {
    state(cx)
        .toast
        .unwrap()
        .update(cx, |root, _, cx| {
            let view = root.downcast::<Toast>().ok().unwrap();
            let v = view.read(cx);
            (v.msg.clone(), v.action.clone())
        })
        .unwrap()
}

#[cfg(test)]
#[std::prelude::v1::test]
fn replaces_in_place_and_protects_action_from_stale_dismissals() {
    use windows::Win32::UI::WindowsAndMessaging::*;
    probe::run(async |cx| {
        cx.update(|cx| {
            show(cx, "   ");
            assert!(state(cx).toast.is_none());
            assert_eq!(state(cx).toast_id, 0);
            show(cx, "first");
        });
        probe::until(cx, |cx| state(cx).toast.is_some()).await;
        let (handle, hwnd) = cx.update(|cx| {
            let h = state(cx).toast.unwrap();
            let hwnd = h.update(cx, |_, w, _| win::hwnd(w)).unwrap();
            assert_ne!(
                unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32 & WS_EX_TRANSPARENT.0,
                0
            );
            show(cx, "second");
            assert_eq!(contents(cx), ("second".into(), String::new()));
            saved(cx, "saved".into(), state(cx).paths.root.join("sample.png"));
            assert_eq!(h.window_id(), state(cx).toast.unwrap().window_id());
            assert_eq!(state(cx).toast_id, 3);
            assert_eq!(
                unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32 & WS_EX_TRANSPARENT.0,
                0
            );
            (h, hwnd)
        });
        cx.background_executor()
            .timer(Duration::from_millis(2500))
            .await;
        cx.update(|cx| {
            assert_eq!(contents(cx), ("saved".into(), "打开目录".into()));
            assert_eq!(handle.window_id(), state(cx).toast.unwrap().window_id());
            assert!(unsafe { IsWindow(Some(hwnd)) }.as_bool());
        });
        probe::until(cx, |cx| {
            state(cx).toast.is_none() && cx.windows().is_empty()
        })
        .await;
        assert!(!unsafe { IsWindow(Some(hwnd)) }.as_bool());
    });
}
