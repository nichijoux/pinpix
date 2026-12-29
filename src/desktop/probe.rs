//! Runs live GPUI cases in short-lived processes on private, non-input desktops.
use super::*;
use std::{process::Command, time::Instant};
use windows::{
    Win32::System::StationsAndDesktops::*,
    core::{HSTRING, PCWSTR},
};

pub(super) fn run(case: impl AsyncFnOnce(&mut AsyncApp) + 'static) {
    let flag = "PINPIX_UI_PROBE";
    let test = std::thread::current().name().unwrap().to_owned();
    if std::env::var(flag).ok().as_ref() != Some(&test) {
        let dir = tempfile::tempdir().unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap());
        child
            .args(["--exact", &test, "--nocapture"])
            .env(flag, test)
            .current_dir(dir.path())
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
            let path = dir.path().join(key);
            std::fs::create_dir_all(&path).unwrap();
            child.env(key, path);
        }
        let mut process = child.spawn().unwrap();
        let start = Instant::now();
        loop {
            if let Some(status) = process.try_wait().unwrap() {
                assert!(status.success(), "{status}");
                break;
            }
            if start.elapsed() > Duration::from_secs(100) {
                let _ = process.kill();
                let _ = process.wait();
                panic!("desktop test stalled");
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        assert!(
            dir.path().join("ok").exists(),
            "test never reached its last check"
        );
        return;
    }
    let base = std::env::current_dir().unwrap();
    let paths = Paths::discover().unwrap();
    assert_eq!(paths.root, base.join("PINPIX_DATA_DIR"));
    assert!(paths.legacy.as_ref().unwrap().starts_with(&base));
    paths.initialize().unwrap();
    let desktop = unsafe {
        CreateDesktopW(
            &HSTRING::from(format!("PinPixProbe-{}", std::process::id())),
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
    settings.language = "zh-CN".to_string();
    settings.auto_check_updates = false;
    gpui_platform::application()
        .with_assets(gpui_kit_assets::AllAssets)
        .run(move |cx| {
            let (_, rx) = async_channel::unbounded();
            start(cx, paths, settings, rx, false).unwrap();
            cx.spawn(async move |cx| {
                case(cx).await;
                cx.update(|cx| {
                    std::fs::write("ok", "ok").unwrap();
                    cx.quit();
                })
            })
            .detach();
        });
}

pub(super) async fn until(cx: &AsyncApp, ready: impl Fn(&App) -> bool) {
    for _ in 0..400 {
        cx.background_executor()
            .timer(Duration::from_millis(15))
            .await;
        if cx.update(|cx| ready(cx)) {
            return;
        }
    }
    panic!("expected GPUI transition did not occur")
}
pub(super) async fn tick(cx: &AsyncApp) {
    cx.background_executor()
        .timer(Duration::from_millis(90))
        .await;
}
pub(super) fn click(w: &mut Window, cx: &mut App, x: f32, y: f32) {
    let position = point(px(x), px(y));
    let button = MouseButton::Left;
    w.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            button,
            position,
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        }),
        cx,
    );
    w.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            button,
            position,
            modifiers: Modifiers::default(),
            click_count: 1,
        }),
        cx,
    );
}

pub(super) fn root<V: Render + 'static>(handle: AnyWindowHandle, cx: &mut App) -> Entity<V> {
    handle
        .update(cx, |root, _, cx| {
            root.downcast::<gpui_component::Root>()
                .ok()
                .unwrap()
                .read(cx)
                .view()
                .clone()
                .downcast::<V>()
                .ok()
                .unwrap()
        })
        .unwrap()
}
#[cfg(feature = "winrt-test")]
pub(super) fn printed() -> RgbaImage {
    image::load_from_memory(include_bytes!("../../testdata/behavior/ocr-zh-en.png"))
        .unwrap()
        .to_rgba8()
}
