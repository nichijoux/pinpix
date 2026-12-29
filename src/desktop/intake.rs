//! Queue native messages on the actual application host before GPUI finishes
//! creating the D3D device and registering component handlers.
use super::*;
use std::{prelude::v1::test, process::Command, time::Instant};
use windows::{
    Win32::{
        Foundation::{LPARAM, WPARAM},
        System::{StationsAndDesktops::*, Threading::GetCurrentThreadId},
        UI::WindowsAndMessaging::*,
    },
    core::{HSTRING, PCWSTR, w},
};

#[test]
fn native_events_during_gpu_startup_reach_a_drawable_panel() {
    let stamp = "PINPIX_PRIVATE_INTAKE";
    let test = std::thread::current().name().unwrap().to_owned();
    if std::env::var(stamp).as_ref() != Ok(&test) {
        let dir = tempfile::tempdir().unwrap();
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.args(["--exact", &test, "--nocapture"])
            .env(stamp, test)
            .env("XDG_RUNTIME_DIR", ".")
            .current_dir(dir.path());
        for key in [
            "USERPROFILE",
            "HOME",
            "APPDATA",
            "LOCALAPPDATA",
            "TEMP",
            "TMP",
            "PINPIX_DATA_DIR",
        ] {
            let site = dir.path().join(key);
            std::fs::create_dir(&site).unwrap();
            cmd.env(key, site);
        }
        let mut child = cmd.spawn().unwrap();
        let start = Instant::now();
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success());
                break;
            }
            if start.elapsed() > Duration::from_secs(40) {
                let _ = child.kill();
                let _ = child.wait();
                panic!("native intake did not finish")
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(std::fs::read(dir.path().join("verified")).unwrap(), b"ok");
        return;
    }
    let cwd = std::env::current_dir().unwrap();
    let paths = Paths::discover().unwrap();
    assert_eq!(paths.root, cwd.join("PINPIX_DATA_DIR"));
    assert!(paths.legacy.as_ref().unwrap().starts_with(&cwd));
    paths.initialize().unwrap();
    let mut settings = Settings::defaults(paths.captures());
    settings.language = "zh-CN".into();
    settings.auto_check_updates = false;
    let desk = unsafe {
        let d = CreateDesktopW(
            &HSTRING::from(format!("PinPixIntake-{}", std::process::id())),
            PCWSTR::null(),
            None,
            DESKTOP_CONTROL_FLAGS(0),
            0x1ff,
            None,
        )
        .unwrap();
        SetThreadDesktop(d).unwrap();
        d
    };
    let (tx, rx) = async_channel::unbounded();
    let session = Instant::now();
    let app = application();
    app.run(move |cx| {
        assert!(cx.graphical_environment().is_none());
        let thread_id = unsafe { GetCurrentThreadId() };
        let own = desk.0 as usize;
        let posted = std::thread::spawn(move || unsafe {
            SetThreadDesktop(HDESK(own as _)).unwrap();
            loop {
                if let Ok(h) = FindWindowW(w!("PinPix.Native.Host"), PCWSTR::null()) {
                    let mut pid = 0;
                    assert_eq!(GetWindowThreadProcessId(h, Some(&mut pid)), thread_id);
                    assert_eq!(pid, std::process::id());
                    PostMessageW(
                        Some(h),
                        WM_APP + 0x41,
                        WPARAM(0),
                        LPARAM(WM_LBUTTONUP as isize),
                    )
                    .unwrap();
                    PostMessageW(Some(h), WM_HOTKEY, WPARAM(0x1802), LPARAM(0)).unwrap();
                    break session.elapsed();
                }
                assert!(session.elapsed() < Duration::from_secs(15));
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        start(cx, paths, settings, rx, false).unwrap();
        let initialized = session.elapsed();
        assert!(cx.graphical_environment().is_some());
        let when = posted.join().unwrap();
        assert!(when < initialized);
        cx.spawn(async move |cx| {
            probe::until(cx, |cx| {
                state(cx).panel.is_some() && state(cx).toast.is_some()
            })
            .await;
            let h = cx.update(|cx| state(cx).panel.unwrap());
            h.update(cx, |_, w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
                assert!(w.viewport_size().width > px(500.));
            })
            .unwrap();
            println!(
                "PINPIX_EARLY,{},{},{}",
                when.as_nanos(),
                initialized.as_nanos(),
                session.elapsed().as_nanos()
            );
            cx.update(|cx| {
                close(Some(h), cx);
                close(state(cx).toast, cx);
            });
            probe::until(cx, |cx| cx.windows().is_empty()).await;
            tx.send(Launch {
                args: Vec::new(),
                working_dir: String::new(),
            })
            .await
            .unwrap();
            probe::until(cx, |cx| state(cx).panel.is_some()).await;
            cx.update(|cx| {
                assert_eq!(cx.windows().len(), 1);
                let h = state(cx).host.hwnd;
                unsafe { PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap() };
                std::fs::write("verified", "ok").unwrap();
            });
        })
        .detach()
    });
}
