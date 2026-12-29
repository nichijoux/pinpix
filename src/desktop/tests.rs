//! The child owns a private desktop, never switches the input desktop, and
//! creates neither a shell icon nor system bindings. No desktop contents,
//! user preferences, network endpoints or external clipboard are involved.
use super::*;
use std::{prelude::v1::test, process::Command, time::Instant};
use windows::{
    Win32::{
        System::{StationsAndDesktops::*, Threading::GetCurrentThreadId},
        UI::WindowsAndMessaging::*,
    },
    core::{HSTRING, PCWSTR},
};

#[test]
fn isolated_windows() {
    let flag = "PINPIX_RUST_DESKTOP_TEST";
    if std::env::var_os(flag).is_none() {
        let tmp = tempfile::tempdir().unwrap();
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.args(["--exact", "desktop::tests::isolated_windows", "--nocapture"])
            .env(flag, "1")
            .current_dir(tmp.path())
            .env("XDG_RUNTIME_DIR", ".");
        for key in [
            "HOME",
            "USERPROFILE",
            "APPDATA",
            "LOCALAPPDATA",
            "PINPIX_DATA_DIR",
            "TEMP",
            "TMP",
        ] {
            let path = tmp.path().join(key);
            std::fs::create_dir_all(&path).unwrap();
            cmd.env(key, path);
        }
        let mut child = cmd.spawn().unwrap();
        let start = Instant::now();
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success(), "{status}");
                break;
            }
            if start.elapsed() > Duration::from_secs(60) {
                let _ = child.kill();
                let _ = child.wait();
                panic!("private GPUI desktop stalled");
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(tmp.path().join("passed").is_file());
        return;
    }
    let data = std::env::current_dir().unwrap();
    assert_eq!(
        std::env::var_os("PINPIX_DATA_DIR").unwrap(),
        data.join("PINPIX_DATA_DIR")
    );
    let previous = unsafe { GetThreadDesktop(GetCurrentThreadId()).unwrap() };
    let name = HSTRING::from(format!("PinPixRustTests-{}", std::process::id()));
    let private = unsafe {
        CreateDesktopW(
            &name,
            PCWSTR::null(),
            None,
            DESKTOP_CONTROL_FLAGS(0),
            0x01ff,
            None,
        )
        .unwrap()
    };
    unsafe {
        SetThreadDesktop(private).unwrap();
    }
    let paths = Paths::discover().unwrap();
    assert!(paths.root.starts_with(&data));
    assert!(paths.legacy.as_ref().unwrap().starts_with(&data));
    paths.initialize().unwrap();
    let mut settings = Settings::defaults(paths.captures());
    settings.language = "zh-CN".into();
    settings.auto_check_updates = false;
    let (tx, rx) = async_channel::unbounded();
    gpui_platform::application()
        .with_assets(crate::desktop::icons::Assets)
        .run(move |cx| {
            start(cx, paths, settings, rx, false).unwrap();
            assert!(cx.windows().is_empty());
            cx.spawn(async move |cx| {
                for i in 0..3 {
                    tx.send(Launch {
                        args: vec![],
                        working_dir: String::new(),
                    })
                    .await
                    .unwrap();
                    wait(cx, |app| state(app).panel.is_some()).await;
                    cx.update(|cx| {
                        let handle = state(cx).panel.unwrap();
                        panel::show(cx, 0);
                        assert_eq!(cx.windows().len(), 1);
                        handle
                            .update(cx, |_, window, _| {
                                let h = win::hwnd(window);
                                assert!(unsafe { IsWindow(Some(h)) }.as_bool());
                                let r = win::client(h).unwrap();
                                assert!(r.w() >= 700 && r.h() >= 460, "panel bounds {r:?}");
                            })
                            .unwrap();
                        let pixels = RgbaImage::from_pixel(48, 36, image::Rgba([i, 90, 100, 255]));
                        copy_image(cx, Arc::new(pixels), Some("fixture".into()));
                    });
                    wait(cx, |app| state(app).toast.is_some()).await;
                    cx.update(|cx| {
                        assert_eq!(state(cx).history.entries().len(), i as usize + 1);
                        let h = state(cx).toast.unwrap();
                        h.update(cx, |_, w, _| {
                            let h = win::hwnd(w);
                            let ex = unsafe { GetWindowLongW(h, GWL_EXSTYLE) } as u32;
                            for flag in [
                                WS_EX_TOOLWINDOW,
                                WS_EX_TOPMOST,
                                WS_EX_TRANSPARENT,
                                WS_EX_NOACTIVATE,
                            ] {
                                assert_ne!(ex & flag.0, 0);
                            }
                        })
                        .unwrap();
                        close(Some(h), cx);
                        close(state(cx).panel, cx);
                    });
                    wait(cx, |app| {
                        app.windows().is_empty() && state(app).panel.is_none()
                    })
                    .await;
                }
                cx.update(|cx| {
                    assert!(state(cx).paths.root.join("window-state.json").is_file());
                    std::fs::write("passed", b"ok").unwrap();
                    cx.quit();
                });
            })
            .detach();
        });
    unsafe {
        let _ = SetThreadDesktop(previous);
        let _ = CloseDesktop(private);
    }
}
async fn wait(cx: &mut AsyncApp, condition: impl Fn(&App) -> bool) {
    for _ in 0..300 {
        cx.background_executor()
            .timer(Duration::from_millis(15))
            .await;
        if cx.update(|cx| condition(cx)) {
            return;
        }
    }
    panic!("window transition timed out");
}
