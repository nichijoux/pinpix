//! Physical-coordinate wheel routing. Only active, user-started capture
//! sessions dispatch input. Prefer sending the target its own wheel message.
use crate::geometry::Pt;
use windows::Win32::{
    Foundation::*,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

pub fn escape() -> bool {
    unsafe { GetAsyncKeyState(VK_ESCAPE.0 as i32) < 0 }
}
fn target(at: Pt) -> HWND {
    unsafe { WindowFromPoint(POINT { x: at.x, y: at.y }) }
}
pub fn activate(at: Pt) {
    let hwnd = target(at);
    if !hwnd.is_invalid() {
        unsafe {
            let root = GetAncestor(hwnd, GA_ROOT);
            let _ = SetForegroundWindow(if root.is_invalid() { hwnd } else { root });
        }
    }
}
const DELTA: i32 = -3 * (WHEEL_DELTA as i32);
pub(crate) fn post_wheel(h: HWND, at: Pt, horizontal: bool) -> bool {
    if h.is_invalid() {
        return false;
    }
    let msg = if horizontal {
        WM_MOUSEHWHEEL
    } else {
        WM_MOUSEWHEEL
    };
    let w = WPARAM((DELTA as u16 as usize) << 16);
    let l = LPARAM((at.x as u16 as usize | ((at.y as u16 as usize) << 16)) as isize);
    unsafe { PostMessageW(Some(h), msg, w, l).is_ok() }
}
pub fn wheel(at: Pt, horizontal: bool, simulate: bool) -> bool {
    if !simulate {
        return post_wheel(target(at), at, horizontal);
    }
    unsafe {
        let mut old = POINT::default();
        if GetCursorPos(&mut old).is_err() || SetCursorPos(at.x, at.y).is_err() {
            return false;
        }
        let event = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    mouseData: DELTA as u32,
                    dwFlags: if horizontal {
                        MOUSEEVENTF_HWHEEL
                    } else {
                        MOUSEEVENTF_WHEEL
                    },
                    ..Default::default()
                },
            },
        };
        let result = SendInput(&[event], size_of::<INPUT>() as i32);
        let _ = SetCursorPos(old.x, old.y);
        result == 1
    }
}

/// Used only by the active recorder. Without the user's input-hints option,
/// poll the cursor alone. No raw events or key history leave this function.
pub(crate) fn recording(hints: bool) -> crate::record::Input {
    let cursor = super::capture::cursor();
    let mut state = crate::record::Input {
        cursor,
        ..Default::default()
    };
    if hints {
        let down = |vk: i32| unsafe { GetAsyncKeyState(vk) < 0 };
        state.left = down(1);
        state.right = down(2);
        state.middle = down(4);
        state.chord = chord(down);
    }
    state
}
fn chord(down: impl Fn(i32) -> bool) -> String {
    let mut parts = vec![];
    for (vk, label) in [(0x11, "Ctrl"), (0x12, "Alt"), (0x10, "Shift")] {
        if down(vk) {
            parts.push(label.to_string())
        }
    }
    if down(0x5b) || down(0x5c) {
        parts.push("Win".into())
    }
    if let Some(c) = ('A'..='Z').chain('0'..='9').find(|&c| down(c as i32)) {
        parts.push(c.to_string())
    } else if let Some((_, label)) = [
        (8, "Backspace"),
        (9, "Tab"),
        (13, "Enter"),
        (27, "Esc"),
        (32, "Space"),
        (37, "←"),
        (38, "↑"),
        (39, "→"),
        (40, "↓"),
        (46, "Del"),
        (36, "Home"),
        (35, "End"),
        (33, "PgUp"),
        (34, "PgDn"),
    ]
    .into_iter()
    .find(|(vk, _)| down(*vk))
    {
        parts.push(label.into())
    } else if let Some(n) = (1..=12).find(|i| down(i + 0x6f)) {
        parts.push(format!("F{n}"))
    }
    parts.join(" + ")
}
#[test]
fn synthetic_chord_priority() {
    assert_eq!(
        chord(|k| [0x11, 0x10, 0x5c, 0x41, 0x39].contains(&k)),
        "Ctrl + Shift + Win + A"
    );
    assert_eq!(chord(|k| k == 0x7b), "F12");
    assert_eq!(chord(|k| k == 37), "←");
    assert_eq!(chord(|_| false), "");
}
