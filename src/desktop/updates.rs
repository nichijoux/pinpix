//! A single read or download may be active. The tray opens About and asks
//! for a fresh check. Only the explicit Update Now button can install.
mod dialog;

use super::{kit::*, *};
use pinpix::{
    VERSION,
    export::size_text,
    task::Cancel,
    update::{self, Asset, Check, InstallMode, Progress, Release},
};
use std::{path::Path, time::SystemTime};

const STARTUP_MS: u64 = 5_000;
const INTERVAL_MS: u64 = 12 * 60 * 60 * 1000;
#[derive(Default)]
pub(super) struct State {
    pub checking: bool,
    pub downloading: bool,
    pub newer: bool,
    pub latest: String,
    error: String,
    status: String,
    release: Option<Arc<Release>>,
    checked_at: Option<SystemTime>,
    percent: f64,
    received: u64,
    total: u64,
    speed_bps: u64,
    downloaded: Option<PathBuf>,
    cancel: Cancel,
    download_cancel: Option<Cancel>,
    prompted_version: Option<String>,
    pub dialog: Option<AnyWindowHandle>,
}
impl Drop for State {
    fn drop(&mut self) {
        self.cancel.cancel();
        if let Some(token) = &self.download_cancel {
            token.cancel();
        }
    }
}
impl State {
    fn active(&self) -> bool {
        self.checking || self.downloading
    }
    fn checked(&mut self, res: anyhow::Result<Check>, silent: bool, l: Language) -> Option<String> {
        self.checking = false;
        match res {
            Err(err) => {
                log::warn!(
                    "update check failed: {}",
                    pinpix::diagnostics::remote_error(&err)
                );
                self.checked_at = None;
                self.error = format!("{err:#}");
                self.status.clear();
                None
            }
            Ok(check) => {
                self.checked_at = Some(check.checked_at);
                self.release = check.release.map(Arc::new);
                self.newer = check.newer && self.release.is_some();
                if self.newer {
                    self.latest = self.release.as_ref().unwrap().version.clone();
                    self.status = match l {
                        Language::Chinese => format!("发现新版本 v{}", self.latest),
                        Language::English => format!("Version {} is available", self.latest),
                    };
                    Some(match l {
                        Language::Chinese => format!("{}，可在「关于」中下载升级", self.status),
                        Language::English => format!("{}. Open About to update.", self.status),
                    })
                } else {
                    self.latest = VERSION.into();
                    self.status = l.pick("当前已是最新版本", "PinPix is up to date").into();
                    (!silent).then(|| format!("{} v{VERSION}", self.status))
                }
            }
        }
    }
    pub fn tray_label(&self, l: Language) -> String {
        if self.newer {
            l.format("tray.update_found", &[&self.latest])
        } else {
            l.t("tray.check_updates")
        }
    }
}

pub(super) fn closed(cx: &mut App, id: WindowId) {
    let s = &mut edit(cx).updates;
    if s.dialog.is_some_and(|h| h.window_id() == id) {
        s.dialog = None;
    }
}

pub(super) fn show_dialog(cx: &mut App) {
    dialog::show(cx);
}

pub(super) fn cancel_download(cx: &mut App) {
    if let Some(token) = state(cx).updates.download_cancel.clone() {
        token.cancel();
    }
}

pub(super) fn schedule(cx: &App) {
    if state(cx).system_integration {
        if matches!(
            pinpix::update::apply::parse_args(std::env::args_os()),
            pinpix::update::Action::Cleanup { .. }
        ) {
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
    request: impl FnOnce(&Cancel) -> anyhow::Result<Check> + Send + 'static,
) {
    let l = lang(cx);
    let s = &mut edit(cx).updates;
    if s.active() {
        return;
    }
    s.checking = true;
    s.error.clear();
    s.status = l
        .pick("正在检查最新版本...", "Checking for updates…")
        .into();
    let cancel = s.cancel.clone();
    cx.refresh_windows();
    log::info!("checking for updates, silent={silent}");
    let worker = background(cx, Some(cancel.clone()), async move { request(&cancel) });
    cx.spawn(async move |cx| {
        let res = worker.await;
        cx.update(move |cx| {
            if !cx.has_global::<Desktop>() {
                return;
            }
            let l = lang(cx);
            if let Some(message) = edit(cx).updates.checked(res, silent, l) {
                toast::show(cx, message);
            }
            let should_prompt = {
                let desk = state(cx);
                desk.system_integration
                    && desk.updates.newer
                    && desk.updates.prompted_version.as_deref()
                        != Some(desk.updates.latest.as_str())
            };
            if should_prompt {
                let ver = state(cx).updates.latest.clone();
                edit(cx).updates.prompted_version = Some(ver);
                dialog::show(cx);
            }
            cx.refresh_windows();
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
    if p.total == 0 && p.received == 0 {
        return base;
    }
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
    if !state(cx).system_integration {
        return;
    }
    let Some(release) = state(cx).updates.release.clone() else {
        return;
    };
    let checksum = release.checksum.clone();
    let asset_kind = release.asset_kind;
    install_with(
        cx,
        move |asset, dir, cancel, progress| {
            update::download_verified(asset, checksum.as_ref(), dir, cancel, progress)
        },
        move |path| {
            let exe = std::env::current_exe()?;
            update::launch_upgrade(path, asset_kind, &exe, std::process::id())
        },
        |cx| cx.quit(),
    )
}

fn install_with(
    cx: &mut App,
    transfer: impl FnOnce(&Asset, &Path, &Cancel, &mut dyn FnMut(Progress)) -> anyhow::Result<PathBuf>
    + Send
    + 'static,
    launch: impl FnOnce(&Path) -> anyhow::Result<()> + Send + 'static,
    quit: impl FnOnce(&mut App) + 'static,
) {
    let l = lang(cx);
    let dir = state(cx).paths.updates();
    let s = &mut edit(cx).updates;
    if s.active() || !s.newer {
        return;
    }
    let Some(release) = s.release.clone() else {
        return;
    };
    let asset_kind = release.asset_kind;
    let task_cancel = Cancel::default();
    s.download_cancel = Some(task_cancel.clone());
    s.downloading = true;
    s.percent = 0.;
    s.received = 0;
    s.total = release.asset.size;
    s.speed_bps = 0;
    s.error.clear();
    s.status = l.pick("正在下载更新包...", "Downloading update…").into();
    cx.refresh_windows();
    let (tx, rx) = async_channel::bounded(1);
    let worker_cancel = task_cancel.clone();
    let worker = background(cx, Some(worker_cancel.clone()), async move {
        let mut forward = |p| {
            let _ = tx.force_send(p);
        };
        transfer(&release.asset, &dir, &worker_cancel, &mut forward)
    });
    cx.spawn(async move |cx| {
        while let Ok(p) = rx.recv().await {
            cx.update(|cx| {
                if !cx.has_global::<Desktop>() {
                    return;
                }
                let l = lang(cx);
                let s = &mut edit(cx).updates;
                s.percent = p.percent;
                s.received = p.received;
                s.total = p.total;
                s.speed_bps = p.speed_bps;
                let file = s
                    .release
                    .as_ref()
                    .map(|r| r.asset.name.as_str())
                    .unwrap_or_default();
                s.status = format_progress(l, file, p);
                cx.refresh_windows();
            });
        }
        let result = worker.await;
        let approval = cx.update(|cx| {
            if !cx.has_global::<Desktop>() {
                return None;
            }
            let l = lang(cx);
            let s = &mut edit(cx).updates;
            let ready = match result {
                Ok(path) => {
                    s.percent = 100.;
                    s.downloaded = Some(path.clone());
                    s.status = match asset_kind {
                        InstallMode::Portable => l.pick(
                            "校验通过，正在准备原地替换并重启...",
                            "Verified. Replacing executable and restarting…",
                        ),
                        InstallMode::Installer => l.pick(
                            "下载完成，正在启动安装程序...",
                            "Download complete. Starting installer…",
                        ),
                    }
                    .into();
                    Some((path, task_cancel.clone()))
                }
                Err(_) if task_cancel.stopped() => {
                    s.downloading = false;
                    s.download_cancel = None;
                    s.percent = 0.;
                    s.speed_bps = 0;
                    s.error.clear();
                    s.status = match l {
                        Language::Chinese => format!("发现新版本 v{}", s.latest),
                        Language::English => format!("Version {} is available", s.latest),
                    };
                    toast::show(cx, l.pick("已取消下载更新", "Update download cancelled"));
                    None
                }
                Err(err) => {
                    log::error!(
                        "update download failed: {}",
                        pinpix::diagnostics::remote_error(&err)
                    );
                    s.error = format!("{err:#}");
                    s.downloading = false;
                    s.download_cancel = None;
                    None
                }
            };
            cx.refresh_windows();
            ready
        });
        let Some((path, token)) = approval else {
            return;
        };
        let opened = cx
            .update(move |cx| {
                background(cx, Some(token.clone()), async move {
                    token.check()?;
                    launch(&path)
                })
            })
            .await;
        cx.update(move |cx| {
            if !cx.has_global::<Desktop>() {
                return;
            }
            let l = lang(cx);
            let s = &mut edit(cx).updates;
            s.downloading = false;
            s.download_cancel = None;
            match opened {
                Ok(()) => {
                    log::info!("update launcher started ({asset_kind:?})");
                    let dialog = s.dialog.take();
                    close(dialog, cx);
                    let notice = match asset_kind {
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
                    s.error = format!(
                        "{} {err}",
                        l.pick("启动更新程序失败", "Could not start the updater")
                    );
                }
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

pub(super) fn status(cx: &App, p: Palette) -> Div {
    let s = &state(cx).updates;
    let l = lang(cx);
    let (text, color) = if !s.error.is_empty() {
        (s.error.clone(), p.danger)
    } else if !s.status.is_empty() {
        (s.status.clone(), if s.newer { p.accent } else { p.sub })
    } else if s.newer {
        (l.format("about.update_found", &[&s.latest]), p.accent)
    } else {
        (l.t("about.up_to_date"), p.muted)
    };
    let actions = row()
        .gap(px(8.))
        .when(s.downloading, |el| {
            el.child(
                button("cancel-update", l.pick("取消", "Cancel"), p, false)
                    .text_color(p.danger)
                    .on_click(|_, _, cx| cancel_download(cx)),
            )
        })
        .when(s.newer && !s.downloading, |el| {
            el.child(
                button("view-update-notes", l.pick("查看详情", "Details"), p, false)
                    .on_click(|_, _, cx| show_dialog(cx)),
            )
            .child(
                button("install-update", l.t("about.update_now"), p, true)
                    .when(s.checking, |b| b.opacity(0.6).cursor_default())
                    .on_click(|_, _, cx| install(cx)),
            )
        })
        .child(
            labeled_button(
                "check-updates",
                "rotate-cw",
                l.t(if s.checking {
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
                                .child(text),
                        ),
                )
                .child(actions),
        )
        .when(s.downloading, |el| {
            el.child(
                div().h(px(4.)).w_full().bg(p.line).rounded_full().child(
                    div()
                        .h_full()
                        .w(relative((s.percent / 100.).clamp(0., 1.) as f32))
                        .rounded_full()
                        .bg(p.accent),
                ),
            )
        })
}

#[cfg(test)]
mod checks;
