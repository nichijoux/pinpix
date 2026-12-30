//! A single read or download may be active. The tray opens About and asks
//! for a fresh check. Only the explicit Update Now button can install.
mod dialog;

use super::{kit::*, *};
use pinpix::{
    VERSION,
    export::size_text,
    task::Cancel,
    update::{self, InstallMode, Progress, Release},
};
use std::path::Path;

const STARTUP_MS: u64 = 5_000;
const INTERVAL_MS: u64 = 12 * 60 * 60 * 1000;

#[derive(Default)]
enum Phase {
    #[default]
    Idle,
    Checking,
    Downloading(Cancel, Progress),
    Launching(InstallMode),
    Failed(String),
}

#[derive(Default)]
pub(super) struct State {
    phase: Phase,
    pub(super) release: Option<Arc<Release>>,
    dialog: Option<AnyWindowHandle>,
}

impl State {
    pub(super) fn available(&self) -> bool {
        self.release.is_some()
    }

    pub(super) fn tray_label(&self, l: Language) -> String {
        match &self.release {
            Some(r) => l.format("tray.update_found", &[&r.version]),
            None => l.t("tray.check_updates"),
        }
    }

    fn active(&self) -> bool {
        !matches!(self.phase, Phase::Idle | Phase::Failed(_))
    }

    fn percent(&self) -> Option<f64> {
        match &self.phase {
            Phase::Downloading(_, progress) => Some(progress.percent),
            Phase::Launching(_) => Some(100.),
            _ => None,
        }
    }

    fn text(&self, l: Language) -> String {
        match &self.phase {
            Phase::Idle => match &self.release {
                Some(r) => match l {
                    Language::Chinese => format!("发现新版本 v{}", r.version),
                    Language::English => format!("Version {} is available", r.version),
                },
                None => l.pick("当前已是最新版本", "PinPix is up to date").into(),
            },
            Phase::Checking => l
                .pick("正在检查最新版本...", "Checking for updates…")
                .into(),
            Phase::Downloading(_, progress) => match &self.release {
                Some(r) if progress.received > 0 => format_progress(l, &r.asset.name, *progress),
                _ => l.pick("正在下载更新包...", "Downloading update…").into(),
            },
            Phase::Launching(InstallMode::Portable) => l
                .pick(
                    "校验通过，正在准备原地替换并重启...",
                    "Verified. Replacing executable and restarting…",
                )
                .into(),
            Phase::Launching(InstallMode::Installer) => l
                .pick(
                    "下载完成，正在启动安装程序...",
                    "Download complete. Starting installer…",
                )
                .into(),
            Phase::Failed(error) => error.clone(),
        }
    }
}

// Progress arrives up to 12 times a second. Pins, overlays and unrelated
// settings tabs do not display it. A click may still borrow one of the windows.
fn refresh(cx: &mut App) {
    let desk = state(cx);
    let panel = desk.panel.filter(|_| desk.tab == 4);
    let dialog = desk.updates.dialog;
    if panel.is_some() || dialog.is_some() {
        cx.defer(move |cx| {
            for handle in [panel, dialog].into_iter().flatten() {
                let _ = handle.update(cx, |_, window, _| window.refresh());
            }
        });
    }
}

pub(super) fn closed(cx: &mut App, id: WindowId) {
    let s = &mut edit(cx).updates;
    if s.dialog.is_some_and(|h| h.window_id() == id) {
        s.dialog = None;
    }
}

fn cancel_download(cx: &mut App) {
    if let Phase::Downloading(cancel, _) = &state(cx).updates.phase {
        cancel.cancel();
    }
}

pub(crate) fn schedule(cx: &App, action: update::Action) {
    // The new primary instance is initialized, so it can now remove its backup.
    if let update::Action::Cleanup { staged, backup } = action
        && update::apply::spawn_cleanup(staged, backup, &state(cx).paths.updates())
    {
        after(cx, 600, |cx| {
            let l = lang(cx);
            toast::show(
                cx,
                format!("{} v{VERSION}", l.pick("已成功更新至", "Updated to")),
            );
        });
    }
    after(cx, STARTUP_MS, scheduled);
}

fn scheduled(cx: &mut App) {
    if state(cx).settings.auto_check_updates {
        check(cx, true);
    }
    after(cx, INTERVAL_MS, scheduled);
}
pub(super) fn from_tray(cx: &mut App) {
    panel::show(cx, 4);
    check(cx, false);
}
fn check(cx: &mut App, silent: bool) {
    if state(cx).system_integration {
        check_with(cx, silent, update::latest);
    }
}
fn check_with(
    cx: &mut App,
    silent: bool,
    request: impl FnOnce(&Cancel) -> anyhow::Result<Option<Release>> + Send + 'static,
) {
    let s = &mut edit(cx).updates;
    if s.active() {
        return;
    }
    s.phase = Phase::Checking;
    refresh(cx);
    let cancel = Cancel::default();
    let worker = background(cx, Some(cancel.clone()), async move { request(&cancel) });
    cx.spawn(async move |cx| {
        let result = worker.await;
        cx.update(move |cx| {
            if !cx.has_global::<Desktop>() {
                return;
            }
            let l = lang(cx);
            let desk = edit(cx);
            let s = &mut desk.updates;
            match result {
                Err(err) => {
                    // A transient failure must not discard an earlier offer.
                    log::warn!(
                        "update check failed: {}",
                        pinpix::diagnostics::remote_error(&err)
                    );
                    s.phase = Phase::Failed(format!("{err:#}"));
                }
                Ok(None) => {
                    s.phase = Phase::Idle;
                    s.release = None;
                    let dialog = s.dialog.take();
                    close(dialog, cx);
                    if !silent {
                        toast::show(cx, format!("{} v{VERSION}", state(cx).updates.text(l)));
                    }
                }
                Ok(Some(release)) => {
                    let prompt = desk.system_integration
                        && s.release
                            .as_ref()
                            .is_none_or(|old| old.version != release.version);
                    s.phase = Phase::Idle;
                    s.release = Some(Arc::new(release));
                    let text = s.text(l);
                    toast::show(
                        cx,
                        match l {
                            Language::Chinese => format!("{text}，可在「关于」中下载升级"),
                            Language::English => format!("{text}. Open About to update."),
                        },
                    );
                    if prompt {
                        dialog::show(cx);
                    }
                }
            }
            refresh(cx);
        })
    })
    .detach()
}

fn format_progress(l: Language, file: &str, p: Progress) -> String {
    let base = format!(
        "{} {file} ({:.0}%)",
        l.pick("正在下载", "Downloading"),
        p.percent
    );
    let bytes = if p.total > 0 {
        format!(
            "{} / {}",
            size_text(p.received as usize),
            size_text(p.total as usize)
        )
    } else {
        size_text(p.received as usize)
    };
    if p.speed_bps > 0 {
        format!("{base} · {bytes} · {}/s", size_text(p.speed_bps as usize))
    } else {
        format!("{base} · {bytes}")
    }
}

fn install(cx: &mut App) {
    if state(cx).system_integration {
        install_with(
            cx,
            |r, dir, cancel, progress| r.download(dir, cancel, progress),
            update::launch_upgrade,
            |cx| cx.quit(),
        );
    }
}

fn install_with(
    cx: &mut App,
    transfer: impl FnOnce(&Release, &Path, &Cancel, &mut dyn FnMut(Progress)) -> anyhow::Result<PathBuf>
    + Send
    + 'static,
    launch: impl FnOnce(&Path, InstallMode) -> anyhow::Result<()> + Send + 'static,
    quit: impl FnOnce(&mut App) + 'static,
) {
    let s = &mut edit(cx).updates;
    if s.active() {
        return;
    }
    let Some(release) = s.release.clone() else {
        return;
    };
    let mode = release.mode;
    let cancel = Cancel::default();
    s.phase = Phase::Downloading(cancel.clone(), Progress::default());
    refresh(cx);

    let dir = state(cx).paths.updates();
    let (tx, rx) = async_channel::bounded(1);
    let worker = background(cx, Some(cancel.clone()), async move {
        transfer(&release, &dir, &cancel, &mut |p| {
            let _ = tx.force_send(p);
        })
    });
    cx.spawn(async move |cx| {
        while let Ok(p) = rx.recv().await {
            cx.update(|cx| {
                if cx.has_global::<Desktop>()
                    && let Phase::Downloading(cancel, progress) = &mut edit(cx).updates.phase
                    && !cancel.stopped()
                {
                    *progress = p;
                    refresh(cx);
                }
            });
        }
        let result = worker.await;
        let launch_task = cx.update(move |cx| {
            if !cx.has_global::<Desktop>() {
                return None;
            }
            let l = lang(cx);
            let s = &mut edit(cx).updates;
            let Phase::Downloading(cancel, _) = &s.phase else {
                return None;
            };
            // A cancel click still vetoes a file already saved by the worker.
            if cancel.stopped() {
                s.phase = Phase::Idle;
                toast::show(cx, l.pick("已取消下载更新", "Update download cancelled"));
                refresh(cx);
                return None;
            }
            let path = match result {
                Ok(path) => path,
                Err(err) => {
                    log::error!(
                        "update download failed: {}",
                        pinpix::diagnostics::remote_error(&err)
                    );
                    s.phase = Phase::Failed(format!("{err:#}"));
                    refresh(cx);
                    return None;
                }
            };
            let cancel = cancel.clone();
            s.phase = Phase::Launching(mode);
            refresh(cx);
            Some(background(cx, Some(cancel.clone()), async move {
                cancel.check()?;
                launch(&path, mode)
            }))
        });
        let Some(task) = launch_task else { return };
        let opened = task.await;
        cx.update(move |cx| {
            if !cx.has_global::<Desktop>() {
                return;
            }
            let l = lang(cx);
            let s = &mut edit(cx).updates;
            match opened {
                Ok(()) => {
                    log::info!("update launcher started ({mode:?})");
                    s.release = None;
                    let dialog = s.dialog.take();
                    close(dialog, cx);
                    let notice = match mode {
                        InstallMode::Portable => l.pick(
                            "正在应用新版更新并自动重启...",
                            "Applying update and restarting PinPix…",
                        ),
                        InstallMode::Installer => l.pick(
                            "已启动新版安装程序，即将退出当前实例",
                            "Installer started. PinPix will quit.",
                        ),
                    };
                    toast::show(cx, notice);
                    after(cx, 800, quit);
                }
                Err(err) => {
                    log::error!("could not launch updater: {err}");
                    s.phase = Phase::Failed(format!(
                        "{} {err}",
                        l.pick("启动更新程序失败", "Could not start the updater")
                    ));
                }
            }
            refresh(cx);
        });
    })
    .detach();
}

fn progress_bar(p: Palette, percent: f64, height: f32) -> Div {
    div()
        .h(px(height))
        .w_full()
        .bg(p.line)
        .rounded_full()
        .child(
            div()
                .h_full()
                .w(relative((percent / 100.).clamp(0., 1.) as f32))
                .rounded_full()
                .bg(p.accent),
        )
}

pub(super) fn status(cx: &App, p: Palette) -> Div {
    let s = &state(cx).updates;
    let l = lang(cx);
    let color = match s.phase {
        Phase::Failed(_) => p.danger,
        _ if s.available() => p.accent,
        _ => p.sub,
    };
    let checking = matches!(s.phase, Phase::Checking);
    let percent = s.percent();
    let actions = row()
        .gap(px(8.))
        .when(matches!(s.phase, Phase::Downloading(..)), |el| {
            el.child(
                button("cancel-update", l.pick("取消", "Cancel"), p, false)
                    .text_color(p.danger)
                    .on_click(|_, _, cx| cancel_download(cx)),
            )
        })
        .when(s.available() && percent.is_none(), |el| {
            el.child(
                button("view-update-notes", l.pick("查看详情", "Details"), p, false)
                    .on_click(|_, _, cx| dialog::show(cx)),
            )
            .child(
                button("install-update", l.t("about.update_now"), p, true)
                    .when(checking, |b| b.opacity(0.6).cursor_default())
                    .on_click(|_, _, cx| install(cx)),
            )
        })
        .child(
            labeled_button(
                "check-updates",
                "rotate-cw",
                l.t(if checking {
                    "about.checking"
                } else {
                    "about.check_updates"
                }),
                p,
                false,
            )
            .when(s.active(), |b| b.opacity(0.6).cursor_default())
            .on_click(|_, _, cx| check(cx, false)),
        );
    col()
        .px(px(18.))
        .py(px(14.))
        .gap(px(9.))
        .child(
            row()
                .w_full()
                .gap(px(12.))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(3.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(l.t("about.version_status")),
                        )
                        .child(
                            div()
                                .text_color(color)
                                .text_size(px(11.5))
                                .truncate()
                                .child(s.text(l)),
                        ),
                )
                .child(actions),
        )
        .when_some(percent, |el, value| el.child(progress_bar(p, value, 4.)))
}

#[cfg(test)]
mod checks;
