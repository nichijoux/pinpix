//! All enumeration is on this thread's private desktop, with synthetic controls.
use pinpix::{
    geometry::pt,
    native::{snapshot, window},
    snap,
};
use windows::{
    Win32::{
        Graphics::Gdi::*,
        System::{StationsAndDesktops::*, Threading::GetCurrentThreadId},
        UI::WindowsAndMessaging::*,
    },
    core::{HSTRING, PCWSTR, w},
};

#[test]
fn hwnd_z_order_region_and_client_clip() {
    std::thread::spawn(|| unsafe {
        let h = GetThreadDesktop(GetCurrentThreadId()).unwrap();
        let desk = CreateDesktopW(
            &HSTRING::from(format!("SnapTest{}", std::process::id())),
            PCWSTR::null(),
            None,
            DESKTOP_CONTROL_FLAGS(0),
            0x01ff,
            None,
        )
        .unwrap();
        SetThreadDesktop(desk).unwrap();
        let make = |name: &str, x, y, w, h, parent: Option<windows::Win32::Foundation::HWND>| {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                &HSTRING::from(name),
                WS_VISIBLE | if parent.is_none() { WS_POPUP } else { WS_CHILD },
                x,
                y,
                w,
                h,
                parent,
                None,
                None,
                None,
            )
            .unwrap()
        };
        let back = make("background", 20, 20, 360, 280, None);
        let child = make("child", 12, 12, 400, 100, Some(back));
        let front = make("foreground", 30, 30, 250, 180, None);
        let region = CreateRectRgn(0, 0, 80, 180);
        assert_ne!(SetWindowRgn(front, Some(region), true), 0);
        let list = snapshot::native();
        assert_eq!(snap::at(&list, pt(65, 55)).unwrap().id, front.0 as usize);
        let behind = snap::at(&list, pt(140, 55)).unwrap();
        assert_eq!(behind.id, child.0 as usize);
        assert_eq!(behind.bounds.r, 380);
        window::opacity(front, 255, true).unwrap();
        assert_eq!(
            snap::at(&snapshot::native(), pt(65, 55)).unwrap().id,
            child.0 as usize
        );
        window::opacity(front, 0, false).unwrap();
        assert_eq!(
            snap::at(&snapshot::native(), pt(65, 55)).unwrap().id,
            child.0 as usize
        );
        DestroyWindow(front).unwrap();
        DestroyWindow(back).unwrap();
        SetThreadDesktop(h).unwrap();
        CloseDesktop(desk).unwrap();
    })
    .join()
    .unwrap();
}
