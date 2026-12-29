//! GPUI owns every view and this state. Worker threads only return owned
//! results. Native broadcasts and subsequent launches enter via queues.
#[cfg(test)]
mod accessibility;
#[cfg(test)]
mod control_probe;
#[cfg(test)]
mod exit_check;
#[cfg(test)]
mod fullscreen_contract;
mod hud;
mod idle;
#[cfg(test)]
mod intake;
mod kit;
mod menu;
mod overlay;
mod panel;
#[cfg(all(test, feature = "performance-test"))]
mod performance;
mod pins;
mod preview;
#[cfg(test)]
mod probe;
mod recognition;
mod recording;
#[cfg(all(test, feature = "render-test"))]
mod render;
#[cfg(all(test, feature = "resource-test"))]
mod resources;
mod scroll;
#[cfg(test)]
mod tests;
mod toast;
mod updates;
mod vision;

use gpui::{prelude::*, *};
use image::RgbaImage;
use pinpix::{
    history::{self, History},
    instance::Launch,
    locale::Language,
    native::{
        autorun, capture, clipboard,
        host::{Host, Signal},
        window as win,
    },
    settings::Settings,
    storage::Paths,
    task::{Cancel, Jobs},
};
use std::{path::PathBuf, sync::Arc, time::Duration};

struct Desktop {
    menu: menu::Open,
    jobs: Jobs,
    updates: updates::State,
    recording: Option<recording::Session>,
    scroll: Option<scroll::Session>,
    models: pinpix::ai::Catalog,
    local: recognition::Local,
    pins: pins::Registry,
    capture: overlay::Group,
    paths: Paths,
    settings: Settings,
    lang: Language,
    appearance: WindowAppearance,
    history: History,
    host: Host,
    system_integration: bool,
    panel: Option<AnyWindowHandle>,
    opening: bool,
    tab: usize,
    toast: Option<AnyWindowHandle>,
    toast_hwnd: windows::Win32::Foundation::HWND,
    toast_id: u64,
    idle_id: u64,
    logo: Arc<RenderImage>,
}
impl Global for Desktop {}
fn state(cx: &App) -> &Desktop {
    cx.global::<Desktop>()
}
fn edit(cx: &mut App) -> &mut Desktop {
    cx.global_mut::<Desktop>()
}
fn lang(cx: &App) -> Language {
    state(cx).lang
}
fn t(cx: &App, key: &str) -> String {
    lang(cx).t(key)
}
fn after(cx: &App, ms: u64, f: impl FnOnce(&mut App) + 'static) {
    let timer = cx.background_executor().timer(Duration::from_millis(ms));
    cx.spawn(async move |cx| {
        timer.await;
        cx.update(|cx| {
            if cx.has_global::<Desktop>() {
                f(cx)
            }
        });
    })
    .detach();
}
fn close(handle: Option<AnyWindowHandle>, cx: &mut App) {
    if let Some(w) = handle {
        let _ = w.update(cx, |_, w, _| w.remove_window());
    }
}
fn open<V: Render + 'static>(
    opts: WindowOptions,
    cx: &mut App,
    view: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) {
    let task = cx.open_window(opts, view);
    cx.spawn(async move |cx| {
        if let Err(e) = task.await {
            log::error!("open window: {e}");
            cx.update(|cx| {
                if cx.has_global::<Desktop>() {
                    edit(cx).opening = false
                }
            });
        }
    })
    .detach()
}

fn background<T: Send + 'static>(
    cx: &App,
    cancel: Option<Cancel>,
    work: impl Future<Output = T> + Send + 'static,
) -> Task<T> {
    let lease = state(cx).jobs.start(cancel.unwrap_or_default());
    cx.background_spawn(async move {
        let _lease = lease;
        work.await
    })
}

// Use the window-capable platform including its real DirectWrite system.
// Delay attaching D3D only until the shell and hotkey message queue exists.
// A first capture should never have to wake up a cold renderer.
pub fn application() -> Application {
    gpui_platform::application()
        .with_assets(gpui_kit_assets::AllAssets)
        .with_windowing(WindowingRequest::Headless)
}
#[cfg(test)]
pub fn start(
    cx: &mut App,
    paths: Paths,
    settings: Settings,
    launches: async_channel::Receiver<Launch>,
    system_integration: bool,
) -> anyhow::Result<()> {
    start_with_jobs(
        cx,
        paths,
        settings,
        launches,
        system_integration,
        Jobs::default(),
    )
}
pub fn start_with_jobs(
    cx: &mut App,
    paths: Paths,
    mut settings: Settings,
    launches: async_channel::Receiver<Launch>,
    system_integration: bool,
    jobs: Jobs,
) -> anyhow::Result<()> {
    cx.set_quit_mode(QuitMode::Explicit);
    cx.set_reduce_motion(win::reduce_motion());
    let (tx, rx) = async_channel::unbounded();
    let mut host = Host::new(tx)?;
    let mut tray_error = false;
    if system_integration {
        if let Ok(enabled) = autorun::enabled() {
            settings.launch_at_startup = enabled;
        }
        if let Err(e) = host.attach_tray() {
            log::error!("tray: {e}");
            tray_error = true;
        }
        host.bind(&settings.hotkeys, &[0, 1, 2, 3, 4, 5, 6]);
    }
    if cx.graphical_environment().is_none() {
        // GPUI 0.3's Windows backend attaches synchronously. Never wait on
        // the UI thread for an operation requiring a future message pump.
        let attach =
            cx.request_windowing(WindowingRequest::Windowed(GraphicalEnvironment::detect()));
        anyhow::ensure!(
            attach.is_ready(),
            "asynchronous GPU attachment is unsupported"
        );
        futures_lite::future::block_on(attach)?;
    }
    gpui_component::init(cx);
    let logo = image::load_from_memory(include_bytes!("../../resources/icon.png"))?
        .thumbnail(96, 96)
        .into_rgba8();
    let lang = Language::resolve(&settings.language);
    cx.set_global(Desktop {
        menu: Default::default(),
        jobs,
        updates: Default::default(),
        recording: None,
        scroll: None,
        models: Default::default(),
        local: recognition::Local::new(&paths),
        pins: Default::default(),
        capture: Default::default(),
        paths,
        settings,
        lang,
        appearance: cx.window_appearance(),
        host,
        history: History::default(),
        system_integration,
        opening: false,
        panel: None,
        tab: 0,
        toast: None,
        toast_hwnd: Default::default(),
        toast_id: 0,
        idle_id: 0,
        logo: kit::render_image(logo),
    });
    kit::apply_theme(cx);
    updates::schedule(cx);
    cx.spawn(async move |cx| {
        while let Ok(event) = rx.recv().await {
            cx.update(|cx| {
                if !cx.has_global::<Desktop>() {
                    return;
                }
                match event {
                    Signal::Open => panel::show(cx, 0),
                    Signal::Menu => menu::tray(cx),
                    Signal::Shortcut(0) => overlay::start(cx),
                    Signal::Shortcut(1) => pins::clipboard_pin(cx),
                    Signal::Shortcut(2) => pins::restore(cx),
                    Signal::Shortcut(3) => scroll::select(cx),
                    Signal::Shortcut(4) => recording::select(cx),
                    Signal::Shortcut(5) => fullscreen(cx),
                    Signal::Shortcut(6) => overlay::countdown(cx),
                    Signal::Recreate if state(cx).system_integration => {
                        if edit(cx).host.attach_tray().is_err() {
                            log::warn!("could not recreate tray icon")
                        }
                    }
                    Signal::Quit => cx.quit(),
                    Signal::MotionChanged => cx.set_reduce_motion(win::reduce_motion()),
                    Signal::AppearanceChanged => kit::refresh_appearance(cx),
                    _ => {}
                }
            });
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        while launches.recv().await.is_ok() {
            cx.update(|cx| {
                if cx.has_global::<Desktop>() {
                    panel::show(cx, 0)
                }
            });
        }
    })
    .detach();
    cx.on_window_closed(|cx, id| {
        if !cx.has_global::<Desktop>() {
            return;
        }
        overlay::closed(cx, id);
        scroll::closed(cx, id);
        recording::closed(cx, id);
        menu::closed(cx, id);
        toast::closed(cx, id);
        let s = edit(cx);
        if s.panel.is_some_and(|h| h.window_id() == id) {
            s.panel = None;
        }
        idle::on_close(cx);
    })
    .detach();
    cx.on_app_quit(|cx| {
        if cx.has_global::<Desktop>() {
            state(cx).jobs.close();
            panel::save_placement(cx);
            cx.remove_global::<Desktop>();
        }
        async {}
    })
    .detach();
    if tray_error {
        panel::show(cx, 0);
    }
    Ok(())
}

fn fullscreen(cx: &mut App) {
    if state(cx).system_integration {
        schedule_fullscreen(cx, capture::primary);
    }
}
fn schedule_fullscreen(
    cx: &App,
    grab: impl FnOnce() -> anyhow::Result<RgbaImage> + Send + 'static,
) {
    after(cx, 120, move |cx| {
        let frame = background(cx, None, async move { grab() });
        cx.spawn(async move |cx| {
            let img = frame.await;
            cx.update(|cx| {
                if !cx.has_global::<Desktop>() {
                    return;
                }
                match img {
                    Ok(img) => copy_image(cx, Arc::new(img), Some(t(cx, "home.fullscreen"))),
                    Err(e) => {
                        log::warn!("primary capture: {e}");
                        toast::show(cx, t(cx, "toast.fullscreen_failed"))
                    }
                }
            });
        })
        .detach()
    });
}

fn copy_image(cx: &mut App, img: Arc<RgbaImage>, title: Option<String>) {
    let worker = background(
        cx,
        None,
        async move { history::PreparedCopy::new(img, title) },
    );
    cx.spawn(async move |cx| {
        let prepared = worker.await;
        cx.update(move |cx| {
            if !cx.has_global::<Desktop>() {
                return;
            }
            let s = edit(cx);
            let result = prepared.map_err(anyhow::Error::from).and_then(|copy| {
                copy.publish(&mut s.history, |img, bytes| {
                    if s.system_integration {
                        clipboard::write_image(s.host.hwnd, img, bytes)?;
                    }
                    Ok(())
                })
            });
            match result {
                Ok(()) => {
                    toast::show(cx, t(cx, "toast.copied"));
                    cx.refresh_windows();
                }
                Err(e) => toast::show(cx, lang(cx).format("toast.copy_failed", &[&e])),
            }
        });
    })
    .detach()
}
fn copy_text(cx: &mut App, text: &str) {
    copy_with_message(cx, text, t(cx, "toast.copied_text"))
}
fn copy_color(cx: &mut App, value: &str) {
    copy_with_message(cx, value, lang(cx).format("toast.copied_color", &[&value]))
}
fn copy_with_message(cx: &mut App, text: &str, message: String) {
    let s = state(cx);
    if s.system_integration
        && let Err(e) = clipboard::write_text(s.host.hwnd, text)
    {
        toast::show(cx, s.lang.format("toast.copy_failed", &[&e]));
        return;
    }
    toast::show(cx, message);
}
fn explore(path: &std::path::Path) {
    let mut cmd = std::process::Command::new("explorer.exe");
    if path.is_file() {
        cmd.arg(format!("/select,{}", path.display()));
    } else if path.exists() {
        cmd.arg(path);
    } else if let Some(parent) = path.parent() {
        cmd.arg(parent);
    }
    let _ = cmd.spawn();
}

fn rebind(cx: &mut App) {
    let s = edit(cx);
    if s.system_integration {
        s.host.bind(&s.settings.hotkeys, &[0, 1, 2, 3, 4, 5, 6]);
    }
}
fn save(cx: &mut App) -> bool {
    let s = edit(cx);
    let result = s.settings.save(&s.paths.settings());
    if let Err(e) = result {
        log::warn!("settings persistence: {:?}", e.kind());
        toast::show(cx, e.to_string());
        return false;
    }
    true
}
fn apply_settings(cx: &mut App) {
    edit(cx).lang = Language::resolve(&state(cx).settings.language);
    kit::apply_theme(cx);
    save(cx);
}
