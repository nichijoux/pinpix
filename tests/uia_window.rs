//! Keep the time-bounded Control View query in its own test executable.
//! The provider is a standalone GPUI app with one synthetic List and Pane.
//! Even under parallel cargo test it never competes with the suite's other
//! client processes for the desktop-wide Windows UI Automation service.
use gpui::{prelude::*, *};
#[cfg(feature = "winrt-test")]
use image::RgbaImage;
use pinpix::{
    instance::Launch,
    locale::Language,
    native::{host::Host, window as win},
    settings::Settings,
    storage::Paths,
};
use std::{path::PathBuf, time::Duration};

// Shared private desktop and UIA bootstrap. The test does not need the
// printed OCR fixture, the Root downcast helper or a scripted file dialog.
#[path = "../src/desktop/control_probe.rs"]
#[allow(dead_code)]
mod control_probe;
#[path = "../src/desktop/icons.rs"]
mod icons;
#[path = "../src/desktop/probe.rs"]
#[allow(dead_code)]
mod probe;
#[path = "support/snap_probe.rs"]
mod snap_probe;

struct Provider {
    system_integration: bool,
    paths: Paths,
    language: Language,
    _host: Host,
}
impl Global for Provider {}
fn state(cx: &App) -> &Provider {
    cx.global::<Provider>()
}
fn t(cx: &App, key: &str) -> String {
    state(cx).language.t(key)
}

fn start(
    cx: &mut App,
    paths: Paths,
    settings: Settings,
    _: async_channel::Receiver<Launch>,
    system_integration: bool,
) -> anyhow::Result<()> {
    assert!(!system_integration && !settings.auto_check_updates);
    assert_eq!(paths.root, std::env::current_dir()?.join("PINPIX_DATA_DIR"));
    cx.set_quit_mode(QuitMode::Explicit);
    cx.set_reduce_motion(win::reduce_motion());
    gpui_component::init(cx);
    let (tx, _) = async_channel::unbounded();
    cx.set_global(Provider {
        system_integration,
        paths,
        language: Language::from_code(&settings.language),
        _host: Host::new(tx)?,
    });
    cx.on_app_quit(|cx| {
        cx.remove_global::<Provider>();
        async {}
    })
    .detach();
    Ok(())
}

fn open<V: Render + 'static>(
    opts: WindowOptions,
    cx: &mut App,
    view: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) {
    let task = cx.open_window(opts, view);
    cx.spawn(async move |_| {
        task.await.unwrap();
    })
    .detach()
}
fn close(h: Option<AnyWindowHandle>, cx: &mut App) {
    h.unwrap().update(cx, |_, w, _| w.remove_window()).unwrap();
}
mod kit {
    use super::*;
    pub(super) fn tool_options(
        cx: &App,
        title: &str,
        width: f32,
        height: f32,
        min_w: f32,
        min_h: f32,
    ) -> WindowOptions {
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(width), px(height)),
                cx,
            ))),
            window_min_size: Some(size(px(min_w), px(min_h))),
            titlebar: Some(TitlebarOptions {
                title: Some(title.to_owned().into()),
                ..Default::default()
            }),
            app_id: Some(pinpix::ID.into()),
            ..Default::default()
        }
    }
}
