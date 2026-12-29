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
