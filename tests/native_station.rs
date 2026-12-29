#![cfg(feature = "station-test")]
#[path = "support/station.rs"]
mod station;

use pinpix::{
    history,
    native::{
        clipboard::{self, Content},
        host::{Host, Signal},
    },
    settings::Hotkeys,
};
use windows::{
    Win32::{
        Foundation::{HANDLE, HWND, LPARAM, WPARAM},
        System::{
            DataExchange::*,
            Memory::*,
            Ole::{CF_DIB, CF_HDROP},
        },
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::w,
};

#[test]
fn isolated_wndproc_tray_broadcast_and_seven_hotkey_routes() {
    station::isolated(|s| {
        s.verify();
        let (tx, rx) = async_channel::unbounded();
        let mut host = Host::new(tx).unwrap();
        let h = host.hwnd;
        let send = |id: u32, w: usize, l: isize| unsafe {
            SendMessageW(h, id, Some(WPARAM(w)), Some(LPARAM(l)))
        };
        let mut keys = Hotkeys::default();
        for i in 0..7 {
            keys.set(i, format!("Ctrl+Alt+Shift+F{}", i + 1));
        }
        s.verify();
        let indices = [0, 1, 2, 3, 4, 5, 6];
        assert!(host.bind(&keys, &indices).is_empty());
        for i in indices {
            send(WM_HOTKEY, 0x1800 + i, 0);
            assert_eq!(rx.try_recv().unwrap(), Signal::Shortcut(i));
        }
        send(WM_HOTKEY, 0x1807, 0);
        assert!(rx.is_empty());
        let mods = MOD_CONTROL | MOD_ALT | MOD_SHIFT;
        unsafe {
            assert!(RegisterHotKey(None, 71, mods, VK_F2.0 as u32).is_err());
            host.unbind();
            RegisterHotKey(None, 71, mods, VK_F2.0 as u32).unwrap();
            assert_eq!(host.bind(&keys, &indices), [1]);
            UnregisterHotKey(None, 71).unwrap();
            assert!(host.bind(&keys, &indices).is_empty());
        }
        for (id, param, expected) in [
            (WM_APP + 0x41, WM_LBUTTONUP, Signal::Open),
            (WM_APP + 0x41, WM_RBUTTONUP, Signal::Menu),
            (WM_APP + 0x41, WM_CONTEXTMENU, Signal::Menu),
            (
                unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
                0,
                Signal::Recreate,
            ),
            (WM_CLOSE, 0, Signal::Quit),
        ] {
            send(id, 0, param as isize);
            assert_eq!(rx.try_recv().unwrap(), expected);
        }
        drop(host);
        assert!(rx.is_closed());
        unsafe {
            assert!(!IsWindow(Some(h)).as_bool());
            RegisterHotKey(None, 71, mods, VK_F2.0 as u32).unwrap();
            UnregisterHotKey(None, 71).unwrap();
        }
        let (tx, _) = async_channel::unbounded();
        drop(Host::new(tx).unwrap());
    })
}

fn add(s: &station::Station, h: HWND, fmt: u32, bytes: &[u8], clear: bool) {
    s.verify();
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).unwrap();
        let p = GlobalLock(mem);
        assert!(!p.is_null());
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p.cast(), bytes.len());
        let _ = GlobalUnlock(mem);
        OpenClipboard(Some(h)).unwrap();
        if clear {
            EmptyClipboard().unwrap()
        }
        SetClipboardData(fmt, Some(HANDLE(mem.0))).unwrap();
        CloseClipboard().unwrap();
    }
}

#[test]
fn private_clipboard_unicode_png_dib_fallback_and_file_priority() {
    station::isolated(|s| {
        let (tx, _) = async_channel::unbounded();
        let host = Host::new(tx).unwrap();
        let h = host.hwnd;
        s.verify();
        unsafe {
            assert_eq!(CountClipboardFormats(), 0);
        }
        assert!(clipboard::read(h).unwrap().is_none());
        for text in ["🐾 PinPix 中文\n两行", "#feAA23", "  "] {
            s.verify();
            clipboard::write_text(h, text).unwrap();
            let result = clipboard::read(h).unwrap();
            match text {
                "  " => assert!(result.is_none()),
                "#feAA23" => assert!(matches!(result, Some(Content::Color([254, 170, 35])))),
                _ => assert!(matches!(result,Some(Content::Text(ref t)) if t==text)),
            }
        }
        let image =
            image::RgbaImage::from_fn(13, 19, |x, y| image::Rgba([x as u8, 45, y as u8, 128]));
        let png = history::encode(&image).unwrap();
        s.verify();
        clipboard::write_image(h, &image, &png).unwrap();
        unsafe {
            IsClipboardFormatAvailable(clipboard::png_format()).unwrap();
            IsClipboardFormatAvailable(CF_DIB.0.into()).unwrap();
            assert_eq!(GetClipboardOwner().unwrap(), h);
        }
        assert!(matches!(clipboard::read(h).unwrap(),Some(Content::Image(ref i)) if *i==image));
        let files = "C:\\fixture\\一.txt\0C:\\fixture\\two.txt\0\0";
        let mut drop = vec![0; 20];
        drop[0] = 20;
        drop[16] = 1;
        drop.extend(files.encode_utf16().flat_map(u16::to_le_bytes));
        add(s, h, CF_HDROP.0.into(), &drop, false);
        assert!(
            matches!(clipboard::read(h).unwrap(),Some(Content::File(ref p)) if p==std::path::Path::new("C:\\fixture\\一.txt"))
        );
        add(s, h, CF_DIB.0.into(), &clipboard::dib(&image), true);
        let Some(Content::Image(dib)) = clipboard::read(h).unwrap() else {
            panic!("missing CF_DIB")
        };
        assert_eq!(dib.dimensions(), image.dimensions());
        for (dst, src) in dib.pixels().zip(image.pixels()) {
            assert_eq!(dst.0, [src[0], src[1], src[2], 255]);
        }
    })
}
