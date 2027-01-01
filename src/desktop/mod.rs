//! GPUI owns every view and this state. Worker threads only return owned
//! results. Native broadcasts and subsequent launches enter via queues.
#[cfg(test)]
mod accessibility;
#[cfg(test)]
mod control_probe;
mod copy;
#[cfg(test)]
mod exit_check;
#[cfg(test)]
mod fullscreen_contract;
mod hud;
mod icons;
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
pub(crate) mod updates;
mod vision;

use copy::{copy_color, copy_image, copy_text, copy_with_message};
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
    settings::{Hotkeys, Settings},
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
    clipboard_tail: Option<Task<()>>,
    host: Host,
    system_integration: bool,
    panel: Option<AnyWindowHandle>,
    opening: bool,
    tab: usize,
    toast: Option<AnyWindowHandle>,
    toast_hwnd: windows::Win32::Foundation::HWND,
    toast_id: u64,
    idle_id: u64,
}
impl Global for Desktop {}
// The native slot, preferences entry and menu action share one binding.
type Shortcut = (&'static str, &'static str, fn(&mut App));
const SLOTS: [usize; SHORTCUTS.len()] = [0, 1, 2, 3, 4, 5, 6];
const SHORTCUTS: [Shortcut; 7] = [
    ("hk.capture", "scan", overlay::start),
    ("hk.pin_clipboard", "pin", pins::clipboard_pin),
    ("hk.restore_pin", "rotate-ccw-clock", pins::restore),
    ("hk.scroll", "arrow-down-to-line", scroll::select),
    ("hk.record", "video", recording::select),
    ("hk.fullscreen", "monitor", fullscreen),
    ("hk.delay", "timer", overlay::countdown),
];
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
// Hand a result back to the UI only while the application is still live.
fn update_live(cx: &AsyncApp, apply: impl FnOnce(&mut App)) {
    cx.update(|cx| {
        if cx.has_global::<Desktop>() {
            apply(cx);
        }
    });
}
fn on_ready<T: 'static>(
    cx: &App,
    task: impl Future<Output = T> + 'static,
    done: impl FnOnce(&mut App, T) + 'static,
) {
    cx.spawn(async move |cx| {
        let result = task.await;
        update_live(cx, |cx| done(cx, result));
    })
    .detach()
}
// Pending work must not keep a closed view or its textures alive.
fn on_entity<V: 'static, T: 'static>(
    cx: &Context<V>,
    task: Task<T>,
    done: impl FnOnce(&mut V, T, &mut Context<V>) + 'static,
) {
    let weak = cx.weak_entity();
    on_ready(cx, task, move |cx, result| {
        let _ = weak.update(cx, |view, cx| done(view, result, cx));
    });
}
fn on_window<T: 'static>(
    cx: &App,
    handle: AnyWindowHandle,
    task: Task<T>,
    done: impl FnOnce(&mut Window, T, &mut App) + 'static,
) {
    on_ready(cx, task, move |cx, result| {
        let _ = handle.update(cx, |_, window, cx| done(window, result, cx));
    });
}
fn after(cx: &App, ms: u64, f: impl FnOnce(&mut App) + 'static) {
    let timer = cx.background_executor().timer(Duration::from_millis(ms));
    on_ready(cx, timer, move |cx, _| f(cx));
}
// Stop when the owner disappears or the callback finishes the sequence.
fn every<V: 'static>(
    cx: &Context<V>,
    ms: u64,
    mut step: impl FnMut(&mut V, &mut Context<V>) -> bool + 'static,
) {
    cx.spawn(async move |weak, cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(ms))
                .await;
            let keep = weak.update(cx, |view, cx| cx.has_global::<Desktop>() && step(view, cx));
            if !matches!(keep, Ok(true)) {
                break;
            }
        }
    })
    .detach();
}
fn close(handle: Option<AnyWindowHandle>, cx: &mut App) {
    if let Some(w) = handle {
        let _ = w.update(cx, |_, w, _| w.remove_window());
    }
}
fn close_windows(cx: &mut App, windows: Vec<AnyWindowHandle>) {
    cx.defer(move |cx| {
        for window in windows {
            close(Some(window), cx)
        }
    });
}
fn open<V: Render + 'static>(
    opts: WindowOptions,
    cx: &mut App,
    view: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) {
    open_or_else(opts, cx, |_| {}, view)
}

fn open_or_else<V: Render + 'static>(
    opts: WindowOptions,
    cx: &mut App,
    failed: impl FnOnce(&mut App) + 'static,
    view: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) {
    let task = cx.open_window(opts, view);
    on_ready(cx, task, move |cx, result| {
        if let Err(e) = result {
            log::error!("open window: {e}");
            failed(cx)
        }
    })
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

// Serialize related requests without blocking GPUI or holding a worker
// lease while waiting for an earlier UI callback.
fn in_order(
    cx: &mut App,
    tail: fn(&mut Desktop) -> &mut Option<Task<()>>,
    action: impl AsyncFnOnce(&mut AsyncApp) + 'static,
) {
    let previous = tail(edit(cx)).take();
    let task = cx.spawn(async move |cx| {
        if let Some(previous) = previous {
            previous.await;
        }
        if cx.update(|cx| cx.has_global::<Desktop>()) {
            action(cx).await;
        }
    });
    *tail(edit(cx)) = Some(task);
}

fn run_background<T: Send + 'static>(
    cx: &App,
    work: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(&mut App, T) + 'static,
) {
    on_ready(cx, background(cx, None, async move { work() }), done)
}

fn on_events<T: 'static>(
    cx: &App,
    events: async_channel::Receiver<T>,
    handle: impl Fn(&mut App, T) + 'static,
) -> Task<()> {
    cx.spawn(async move |cx| {
        while let Ok(event) = events.recv().await {
            update_live(cx, |cx| handle(cx, event));
        }
    })
}

/// A slow UI only needs the newest progress value. Drain it before
/// delivering the result so a late update cannot revive a finished job.
fn with_progress<P: Send + 'static, T: Send + 'static>(
    cx: &App,
    cancel: Cancel,
    work: impl FnOnce(&Cancel, &mut dyn FnMut(P)) -> T + Send + 'static,
    report: impl Fn(&mut App, P) + 'static,
) -> impl Future<Output = T> + 'static {
    let (tx, rx) = async_channel::bounded(1);
    let worker = background(cx, Some(cancel.clone()), async move {
        work(&cancel, &mut |p| {
            let _ = tx.force_send(p);
        })
    });
    let events = on_events(cx, rx, report);
    async move {
        events.await;
        worker.await
    }
}

// Use the window-capable platform including its real DirectWrite system.
// Delay attaching D3D only until the shell and hotkey message queue exists.
// A first capture should never have to wake up a cold renderer.
pub fn application() -> Application {
    gpui_platform::application()
        .with_assets(crate::desktop::icons::Assets)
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
        host.bind(&settings.hotkeys, &SLOTS);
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
        clipboard_tail: None,
        system_integration,
        opening: false,
        panel: None,
        tab: 0,
        toast: None,
        toast_hwnd: Default::default(),
        toast_id: 0,
        idle_id: 0,
    });
    kit::apply_theme(cx);
    on_events(cx, rx, |cx, event| match event {
        Signal::Open => panel::show(cx, 0),
        Signal::Menu => menu::tray(cx),
        Signal::Shortcut(i) => {
            if let Some((_, _, action)) = SHORTCUTS.get(i) {
                action(cx)
            }
        }
        Signal::Recreate if state(cx).system_integration => {
            if edit(cx).host.attach_tray().is_err() {
                log::warn!("could not recreate tray icon")
            }
        }
        Signal::Quit => cx.quit(),
        Signal::MotionChanged => cx.set_reduce_motion(win::reduce_motion()),
        Signal::AppearanceChanged => kit::refresh_appearance(cx),
        _ => {}
    })
    .detach();
    on_events(cx, launches, |cx, _| panel::show(cx, 0)).detach();
    cx.on_window_closed(|cx, id| {
        if !cx.has_global::<Desktop>() {
            return;
        }
        overlay::closed(cx, id);
        let s = state(cx);
        let stop = s
            .scroll
            .as_ref()
            .and_then(|v| v.group.on_close(id))
            .or_else(|| s.recording.as_ref().and_then(|v| v.group.on_close(id)));
        if let Some(stop) = stop {
            stop(cx)
        }
        updates::closed(cx, id);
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
        run_background(cx, grab, |cx, result| match result {
            Ok(img) => copy_image(cx, Arc::new(img), Some(t(cx, "home.fullscreen"))),
            Err(e) => {
                log::warn!("primary capture: {e}");
                toast::show(cx, t(cx, "toast.fullscreen_failed"))
            }
        })
    });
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

fn rebind(cx: &mut App) -> Vec<usize> {
    let s = edit(cx);
    bind(s.system_integration, &mut s.host, &s.settings.hotkeys)
}
fn bind(enabled: bool, host: &mut Host, keys: &Hotkeys) -> Vec<usize> {
    if enabled {
        host.bind(keys, &SLOTS)
    } else {
        vec![]
    }
}
fn binding_notice(cx: &mut App, failures: Vec<usize>, success: &str) {
    if failures.is_empty() {
        toast::show(cx, t(cx, success));
    } else {
        toast::show(
            cx,
            lang(cx).pick(
                "部分全局快捷键不可用，请检查快捷键设置",
                "Some global shortcuts are unavailable. Check shortcut settings.",
            ),
        );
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
fn apply_settings(cx: &mut App) -> bool {
    edit(cx).lang = Language::resolve(&state(cx).settings.language);
    kit::apply_theme(cx);
    save(cx)
}
