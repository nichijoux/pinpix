//! A hidden top-level HWND on the GPUI thread receives shell broadcasts,
//! hotkeys and the tray icon's callbacks even when no document is open.
use crate::settings::Hotkeys;
use anyhow::{Result, ensure};
use async_channel::Sender;
use std::cell::RefCell;
use windows::{
    Win32::{
        Foundation::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    core::{PCWSTR, w},
};

const TRAY: u32 = WM_APP + 0x41;
const HOTKEY_BASE: i32 = 0x1800;
const CLASS: PCWSTR = w!("PinPix.Native.Host");
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    Open,
    Menu,
    Shortcut(usize),
    Recreate,
    MotionChanged,
    AppearanceChanged,
    Quit,
}
thread_local! {
    static EVENTS:RefCell<Option<(Sender<Signal>,u32)>>=const{RefCell::new(None)};
}
unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == super::drag::MESSAGE {
        super::drag::dispatch();
        return LRESULT(0);
    }
    let sent = EVENTS
        .try_with(|cell| {
            let contents = cell.borrow();
            let Some((tx, taskbar)) = contents.as_ref() else {
                return false;
            };
            let event = match msg {
                TRAY => match l.0 as u32 {
                    WM_LBUTTONUP => Signal::Open,
                    WM_RBUTTONUP | WM_CONTEXTMENU => Signal::Menu,
                    _ => return false,
                },
                WM_HOTKEY if (HOTKEY_BASE..HOTKEY_BASE + 7).contains(&(w.0 as i32)) => {
                    Signal::Shortcut(w.0 - HOTKEY_BASE as usize)
                }
                WM_CLOSE => Signal::Quit,
                WM_SETTINGCHANGE if w.0 == SPI_SETCLIENTAREAANIMATION.0 as usize => {
                    Signal::MotionChanged
                }
                WM_SETTINGCHANGE if w.0 == 0 => Signal::AppearanceChanged,
                WM_THEMECHANGED => Signal::AppearanceChanged,
                WM_ENDSESSION if w.0 != 0 => Signal::Quit,
                m if m != 0 && m == *taskbar => Signal::Recreate,
                _ => return false,
            };
            let _ = tx.try_send(event);
            true
        })
        .unwrap_or(false);
    if sent {
        LRESULT(0)
    } else {
        unsafe { DefWindowProcW(hwnd, msg, w, l) }
    }
}

pub struct Host {
    pub hwnd: HWND,
    instance: HINSTANCE,
    tray: Option<NOTIFYICONDATAW>,
    bound: Vec<i32>,
}
impl Host {
    pub fn new(tx: Sender<Signal>) -> Result<Self> {
        unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None)?.into();
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: instance,
                lpszClassName: CLASS,
                ..Default::default()
            };
            ensure!(RegisterClassW(&wc) != 0, "registering window class failed");
            let hwnd = match CreateWindowExW(
                WS_EX_TOOLWINDOW,
                CLASS,
                w!("PinPix"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            ) {
                Ok(w) => w,
                Err(e) => {
                    let _ = UnregisterClassW(CLASS, Some(instance));
                    return Err(e.into());
                }
            };
            let taskbar = RegisterWindowMessageW(w!("TaskbarCreated"));
            EVENTS.with(|c| c.replace(Some((tx, taskbar))));
            Ok(Self {
                hwnd,
                instance,
                tray: None,
                bound: Vec::new(),
            })
        }
    }
    pub fn attach_tray(&mut self) -> Result<()> {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
            uCallbackMessage: TRAY,
            hIcon: tray_icon(self.instance)?,
            ..Default::default()
        };
        let title = super::wide("PinPix");
        data.szTip[..title.len()].copy_from_slice(&title);
        ensure!(
            unsafe { Shell_NotifyIconW(NIM_ADD, &data) }.as_bool(),
            "Shell_NotifyIcon"
        );
        self.tray = Some(data);
        Ok(())
    }
    pub fn unbind(&mut self) {
        for id in self.bound.drain(..) {
            let _ = unsafe { UnregisterHotKey(Some(self.hwnd), id) };
        }
    }
    pub fn bind(&mut self, shortcuts: &Hotkeys, indices: &[usize]) -> Vec<usize> {
        self.unbind();
        let (bound, failures) = register(shortcuts, indices, |id, mods, vk| {
            unsafe { RegisterHotKey(Some(self.hwnd), id, mods, vk) }.is_ok()
        });
        self.bound = bound;
        failures
    }
}
// MAKEINTRESOURCEW(1) names the icon group emitted by winresource. The
// value is a resource ordinal, never a dereferenced or aligned string.
fn tray_icon(instance: HINSTANCE) -> Result<HICON> {
    let ordinal = PCWSTR(std::ptr::without_provenance(1));
    Ok(unsafe { LoadIconW(Some(instance), ordinal)? })
}

fn register(
    shortcuts: &Hotkeys,
    indices: &[usize],
    mut bind: impl FnMut(i32, HOT_KEY_MODIFIERS, u32) -> bool,
) -> (Vec<i32>, Vec<usize>) {
    let mut bound = Vec::new();
    let mut failures = Vec::new();
    let values = shortcuts.entries();
    for &i in indices {
        let Some(s) = values.get(i).filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        let id = HOTKEY_BASE + i as i32;
        if let Some((mods, vk)) = accelerator(s)
            && bind(id, mods | MOD_NOREPEAT, vk)
        {
            bound.push(id)
        } else {
            log::warn!("global shortcut {} unavailable", i);
            failures.push(i)
        }
    }
    (bound, failures)
}
impl Drop for Host {
    fn drop(&mut self) {
        super::drag::clear();
        self.unbind();
        EVENTS.with(|cell| cell.replace(None));
        unsafe {
            if let Some(icon) = self.tray.take() {
                let _ = Shell_NotifyIconW(NIM_DELETE, &icon);
            }
            let _ = DestroyWindow(self.hwnd);
            let _ = UnregisterClassW(CLASS, Some(self.instance));
        }
    }
}

pub fn key_name(input: &str) -> Option<(String, u32)> {
    let key = input.to_ascii_uppercase();
    if key.len() == 1 && key.as_bytes()[0].is_ascii_alphanumeric() {
        return Some((key.clone(), key.as_bytes()[0] as u32));
    }
    if let Some(n) = key
        .strip_prefix('F')
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|n| (1..=12).contains(n))
    {
        return Some((format!("F{n}"), 0x6f + n));
    }
    let (name, code) = match key.as_str() {
        "SPACE" | " " => ("Space", 0x20),
        "TAB" => ("Tab", 9),
        "ENTER" | "RETURN" => ("Enter", 13),
        "INSERT" => ("Insert", 45),
        "HOME" => ("Home", 36),
        "END" => ("End", 35),
        "PAGEUP" | "PAGE-UP" => ("PageUp", 33),
        "PAGEDOWN" | "PAGE-DOWN" => ("PageDown", 34),
        "LEFT" => ("Left", 37),
        "UP" => ("Up", 38),
        "RIGHT" => ("Right", 39),
        "DOWN" => ("Down", 40),
        ";" => (";", 186),
        "=" => ("=", 187),
        "," => (",", 188),
        "-" => ("-", 189),
        "." => (".", 190),
        "/" => ("/", 191),
        "\x60" => ("\x60", 192),
        "[" => ("[", 219),
        "\\" => ("\\", 220),
        "]" => ("]", 221),
        "'" => ("'", 222),
        _ => return None,
    };
    Some((name.into(), code))
}
pub fn accelerator(s: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let mut parts = s.split('+').map(str::trim);
    let (_, vk) = key_name(parts.next_back()?)?;
    let mut mods = HOT_KEY_MODIFIERS(0);
    for part in parts {
        mods |= match part.to_lowercase().as_str() {
            "ctrl" | "control" => MOD_CONTROL,
            "alt" => MOD_ALT,
            "shift" => MOD_SHIFT,
            "super" | "win" | "meta" => MOD_WIN,
            _ => return None,
        }
    }
    Some((mods, vk))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hotkey_names() {
        for (i, s) in Hotkeys::default().entries().into_iter().enumerate() {
            let (m, v) = accelerator(s).unwrap();
            assert_eq!(v, b"123LGSD"[i] as u32);
            assert_eq!(
                m,
                if i < 3 {
                    MOD_CONTROL
                } else {
                    MOD_SHIFT | MOD_CONTROL
                }
            );
        }
        assert_eq!(
            accelerator("Ctrl+Alt+Shift+Super+F12"),
            Some((MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_WIN, 123))
        );
        for k in "[]\\;',./-=\x60".chars() {
            assert!(key_name(&k.to_string()).is_some());
        }
        for s in ["Ctrl+", "Ctrl+F13", "Alt+bogus", "Oops+1"] {
            assert!(accelerator(s).is_none());
        }
    }
}

#[cfg(test)]
#[test]
fn conflict_and_invalid_accelerator_keep_other_slots_live() {
    let keys = Hotkeys {
        delay_capture: "Unknown+5".into(),
        restore_pin: String::new(),
        ..Hotkeys::default()
    };
    let mut attempted = vec![];
    let (bound, failed) = register(&keys, &[0, 1, 2, 3, 4, 5, 6], |id, mods, vk| {
        assert!(mods.contains(MOD_NOREPEAT));
        attempted.push((id - HOTKEY_BASE, vk as u8));
        id != HOTKEY_BASE + 3
    });
    assert_eq!(
        attempted,
        [(0, b'1'), (1, b'2'), (3, b'L'), (4, b'G'), (5, b'S')]
    );
    assert_eq!(failed, [3, 6]);
    assert_eq!(bound, [0x1800, 0x1801, 0x1804, 0x1805]);
    let (bound, failed) = register(&Hotkeys::default(), &[0, 1, 2, 3, 4, 5, 6], |_, _, _| true);
    assert_eq!(bound, (0x1800..0x1807).collect::<Vec<_>>());
    assert!(failed.is_empty());
}

#[test]
fn icon_ordinal_loads_the_embedded_group_without_starting_the_shell() {
    use windows::Win32::Graphics::Gdi::{BITMAP, DeleteObject, GetObjectW};
    // LoadIcon returns a shared icon. GetIconInfo creates two independent
    // bitmaps that this test must release.
    unsafe {
        let icon = tray_icon(GetModuleHandleW(None).unwrap().into()).unwrap();
        let mut info = ICONINFO::default();
        GetIconInfo(icon, &mut info).unwrap();
        assert!(info.fIcon.as_bool());
        let mut bitmap = BITMAP::default();
        assert_eq!(
            GetObjectW(
                info.hbmColor.into(),
                size_of::<BITMAP>() as i32,
                Some(std::ptr::from_mut(&mut bitmap).cast())
            ),
            size_of::<BITMAP>() as i32
        );
        assert!(DeleteObject(info.hbmColor.into()).as_bool());
        assert!(DeleteObject(info.hbmMask.into()).as_bool());
        assert!(bitmap.bmWidth >= 16 && bitmap.bmWidth == bitmap.bmHeight);
    }
}
