//! Real GPUI shutdown on a private desktop. No tray, system shortcuts,
//! startup key, clipboard, or external network is touched by this child.
use super::*;
use pinpix::instance::{Instance, production_path};
use std::{
    fs,
    prelude::v1::test,
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};
use windows::{
    Win32::{
        Foundation::{LPARAM, WPARAM},
        System::StationsAndDesktops::*,
        UI::WindowsAndMessaging::*,
    },
    core::{HSTRING, PCWSTR},
};
#[test]
fn hidden_host_close_saves_bounds_and_drains_before_unlock() {
    let key = "PINPIX_ISOLATED_EXIT";
    if std::env::var_os(key).is_none() {
        let d = tempfile::tempdir().unwrap();
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.args([
            "--exact",
            std::thread::current().name().unwrap(),
            "--nocapture",
        ])
        .env(key, "1")
        .env("XDG_RUNTIME_DIR", ".")
        .current_dir(d.path());
        for k in [
            "APPDATA",
            "LOCALAPPDATA",
            "PINPIX_DATA_DIR",
            "USERPROFILE",
            "HOME",
            "TEMP",
            "TMP",
        ] {
            let path = d.path().join(k);
            fs::create_dir(&path).unwrap();
            cmd.env(k, path);
        }
        let mut child = cmd.spawn().unwrap();
        let now = Instant::now();
        loop {
            if let Some(code) = child.try_wait().unwrap() {
                assert!(code.success(), "{code}");
                break;
            }
            if now.elapsed() > Duration::from_secs(45) {
                let _ = child.kill();
                let _ = child.wait();
                panic!("exit stalled");
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(fs::read(d.path().join("finished")).unwrap(), b"ok");
        return;
    }
    let cwd = std::env::current_dir().unwrap();
    let socket = production_path();
    assert!(socket.parent().unwrap().as_os_str().is_empty());
    let paths = Paths::discover().unwrap();
    assert_eq!(paths.root, cwd.join("PINPIX_DATA_DIR"));
    assert!(paths.legacy.as_ref().unwrap().starts_with(&cwd));
    assert!(std::env::temp_dir().starts_with(&cwd));
    paths.initialize().unwrap();
    let desktop = unsafe {
        CreateDesktopW(
            &HSTRING::from(format!("PinPix-Exit-{}", std::process::id())),
            PCWSTR::null(),
            None,
            DESKTOP_CONTROL_FLAGS(0),
            0x1ff,
            None,
        )
        .unwrap()
    };
    unsafe {
        SetThreadDesktop(desktop).unwrap();
    }
    let mut settings = Settings::defaults(paths.captures());
    settings.language = "zh-CN".into();
    settings.auto_check_updates = false;
    let mut instance = Instance::acquire(socket.clone(), Launch::current())
        .unwrap()
        .unwrap();
    let launches = instance.launches.clone();
    let signal = instance.stop_signal();
    let jobs = Jobs::default();
    let active = jobs.clone();
    let done = Arc::new(AtomicBool::new(false));
    let flag = done.clone();
    gpui_platform::application()
        .with_assets(crate::desktop::icons::Assets)
        .run(move |cx| {
            cx.on_app_quit(move |_| {
                signal();
                async {}
            })
            .detach();
            start_with_jobs(cx, paths, settings, launches, false, active).unwrap();
            assert!(cx.windows().is_empty());
            assert!(
                Instance::acquire(production_path(), Launch::current())
                    .unwrap()
                    .is_none()
            );
            let cancel = Cancel::default();
            let (tx, rx) = async_channel::bounded(1);
            background(cx, Some(cancel.clone()), async move {
                tx.try_send(()).unwrap();
                cancel.wait(Duration::from_secs(10)).unwrap_err();
                // Longer than the GPUI shutdown allowance.
                std::thread::sleep(Duration::from_millis(350));
                flag.store(true, Ordering::Release);
            })
            .detach();
            cx.spawn(async move |cx| {
                rx.recv().await.unwrap();
                probe::until(cx, |cx| state(cx).panel.is_some()).await;
                cx.update(|cx| preview::show(cx, Arc::new(RgbaImage::new(600, 380)), &[]));
                probe::until(cx, |cx| cx.windows().len() >= 2).await;
                probe::tick(cx).await;
                cx.update(|cx| {
                    assert!(!state(cx).jobs.idle());
                    unsafe {
                        PostMessageW(Some(state(cx).host.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0))
                            .unwrap();
                    }
                });
            })
            .detach();
        });
    instance.stop_accepting();
    jobs.wait();
    assert!(jobs.idle() && done.load(Ordering::Acquire));
    assert!(!socket.exists());
    let placement: serde_json::Value =
        serde_json::from_slice(&fs::read(cwd.join("PINPIX_DATA_DIR/window-state.json")).unwrap())
            .unwrap();
    assert!(placement["pinpix.main.panel"]["width"].as_i64().unwrap() >= 700);
    assert_eq!(
        fs::read_dir(cwd.join("PINPIX_DATA_DIR/temp"))
            .unwrap()
            .count(),
        0
    );
    drop(instance);
    assert!(
        Instance::acquire(socket, Launch::current())
            .unwrap()
            .is_some()
    );
    fs::write(cwd.join("finished"), b"ok").unwrap();
}
