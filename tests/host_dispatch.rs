//! Real HWND and application message queue, with synthetic shell notifications.
use pinpix::native::host::{Host, Signal};
use windows::{
    Win32::{
        Foundation::{LPARAM, WPARAM},
        System::{StationsAndDesktops::*, Threading::GetCurrentThreadId},
        UI::WindowsAndMessaging::*,
    },
    core::{HSTRING, PCWSTR, w},
};

#[test]
fn taskbar_restart_buttons_and_hotkey_indexes_reach_the_host_queue() {
    std::thread::spawn(|| unsafe {
        let old = GetThreadDesktop(GetCurrentThreadId()).unwrap();
        let private = CreateDesktopW(
            &HSTRING::from(format!("PinPixHost{}", std::process::id())),
            PCWSTR::null(),
            None,
            DESKTOP_CONTROL_FLAGS(0),
            0x1ff,
            None,
        )
        .unwrap();
        SetThreadDesktop(private).unwrap();
        for _ in 0..3 {
            let (tx, rx) = async_channel::unbounded();
            let host = Host::new(tx).unwrap();
            let h = host.hwnd;
            let send =
                |id: u32, w: usize, l: isize| SendMessageW(h, id, Some(WPARAM(w)), Some(LPARAM(l)));
            for i in 0..7 {
                send(WM_HOTKEY, 0x1800 + i, 0);
                assert_eq!(rx.try_recv().unwrap(), Signal::Shortcut(i));
            }
            send(WM_HOTKEY, 0x1807, 0);
            send(WM_APP + 0x41, 0, WM_LBUTTONDOWN as isize);
            assert!(rx.is_empty());
            for (id, param, expected) in [
                (WM_APP + 0x41, WM_LBUTTONUP, Signal::Open),
                (WM_APP + 0x41, WM_RBUTTONUP, Signal::Menu),
                (WM_APP + 0x41, WM_CONTEXTMENU, Signal::Menu),
                (
                    RegisterWindowMessageW(w!("TaskbarCreated")),
                    0,
                    Signal::Recreate,
                ),
                (WM_CLOSE, 0, Signal::Quit),
            ] {
                send(id, 0, param as isize);
                assert_eq!(rx.try_recv().unwrap(), expected);
            }
            drop(host);
            assert!(rx.is_closed() && !IsWindow(Some(h)).as_bool());
        }
        SetThreadDesktop(old).unwrap();
        CloseDesktop(private).unwrap();
    })
    .join()
    .unwrap()
}
