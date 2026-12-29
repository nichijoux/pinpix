//! A single read or download may be active. The tray opens About and asks
//! for a fresh check. Only the explicit Update Now button can install.
use super::{kit::*, *};
use pinpix::{
    VERSION,
    task::Cancel,
    update::{self, Asset, Check, Progress, Release},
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
    downloaded: Option<PathBuf>,
    cancel: Cancel,
}
impl Drop for State {
    fn drop(&mut self) {
        self.cancel.cancel();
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
pub(super) fn schedule(cx: &App) {
    if state(cx).system_integration {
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
            cx.refresh_windows();
        })
    })
    .detach()
}

fn install(cx: &mut App) {
    if !state(cx).system_integration {
        return;
    }
    install_with(
        cx,
        |asset, dir, cancel, progress| update::download(asset, dir, cancel, progress),
        |path| {
            std::process::Command::new(path).spawn()?;
            Ok(())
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
    s.downloading = true;
    s.percent = 0.;
    s.error.clear();
    s.status = l.pick("正在下载更新包...", "Downloading update…").into();
    let cancel = s.cancel.clone();
    cx.refresh_windows();
    let (tx, rx) = async_channel::bounded(1);
    let worker = background(cx, Some(cancel.clone()), async move {
        let mut forward = |p| {
            let _ = tx.force_send(p);
        };
        transfer(&release.asset, &dir, &cancel, &mut forward)
    });
    cx.spawn(async move |cx| {
        while let Ok(Progress { percent, .. }) = rx.recv().await {
            cx.update(|cx| {
                if !cx.has_global::<Desktop>() {
                    return;
                }
                let l = lang(cx);
                let s = &mut edit(cx).updates;
                s.percent = percent;
                let file = &s.release.as_ref().unwrap().asset.name;
                s.status = format!(
                    "{} {file} ({percent:.0}%)",
                    l.pick("正在下载", "Downloading")
                );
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
                    s.status = l
                        .pick(
                            "下载完成，正在启动安装程序...",
                            "Download complete. Starting installer…",
                        )
                        .into();
                    Some((path, s.cancel.clone()))
                }
                Err(err) => {
                    log::error!(
                        "update download failed: {}",
                        pinpix::diagnostics::remote_error(&err)
                    );
                    s.error = format!("{err:#}");
                    s.downloading = false;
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
            match opened {
                Ok(()) => {
                    log::info!("update installer started");
                    toast::show(
                        cx,
                        l.pick(
                            "已启动新版安装程序，即将退出当前实例",
                            "Installer started. PinPix will quit.",
                        ),
                    );
                    after(cx, 800, quit);
                }
                Err(err) => {
                    log::error!("could not launch installer: {err}");
                    s.error = format!(
                        "{} {err}",
                        l.pick("启动安装程序失败", "Could not start the installer")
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
        .when(s.newer && !s.downloading, |el| {
            el.child(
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
