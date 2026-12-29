use super::*;
use pinpix::ocr::models::{self, Progress};

pub(in crate::desktop) struct Local {
    pub service: Service,
    pub progress: Option<Progress>,
    pub cancel: Option<Cancel>,
    pub removing: bool,
    pub error: String,
}
impl Drop for Local {
    fn drop(&mut self) {
        if let Some(stop) = &self.cancel {
            stop.cancel()
        }
    }
}
impl Local {
    pub fn new(paths: &Paths) -> Self {
        Self {
            service: Service::new(paths.ocr()),
            cancel: None,
            progress: None,
            removing: false,
            error: String::new(),
        }
    }
    pub fn installed(&self) -> bool {
        models::installed(self.service.path())
    }
    pub fn detail(&self, l: Language) -> String {
        if self.removing {
            return l.pick("正在移除…", "Removing…").into();
        }
        if let Some(p) = &self.progress {
            let label = if l == Language::English {
                l.t("ai.ppocr_connecting")
            } else {
                p.stage.clone()
            };
            return format!("{label}  {:.0}%", p.percent);
        }
        if !self.error.is_empty() {
            return self.error.clone();
        }
        if self.installed() {
            let size = pinpix::export::size_text(models::usage(self.service.path()) as usize);
            l.format("ai.ppocr_ready_sub", &[&size])
        } else {
            l.t("ai.ppocr_not_ready")
        }
    }
    pub fn choose(cx: &mut App, kind: Engine) {
        if kind == Engine::Paddle && !state(cx).local.installed() {
            Self::download(cx);
            return;
        }
        edit(cx).settings.ocr_engine = kind.id().into();
        save(cx);
        cx.refresh_windows();
    }
    pub fn download(cx: &mut App) {
        if state(cx).system_integration {
            Self::download_with(cx, |dir, stop, report| models::install(dir, stop, report));
        }
    }
    fn download_with(
        cx: &mut App,
        install: impl FnOnce(&std::path::Path, &Cancel, &mut dyn FnMut(Progress)) -> anyhow::Result<()>
        + Send
        + 'static,
    ) {
        let s = state(cx);
        if s.local.cancel.is_some() || s.local.removing {
            return;
        }
        let dir = s.local.service.path().to_owned();
        let stop = Cancel::default();
        let label = t(cx, "ai.ppocr_connecting");
        let local = &mut edit(cx).local;
        local.error.clear();
        local.progress = Some(Progress {
            stage: label,
            ..Default::default()
        });
        local.cancel = Some(stop.clone());
        cx.refresh_windows();
        let (tx, rx) = async_channel::unbounded();
        let task = background(cx, Some(stop.clone()), async move {
            install(&dir, &stop, &mut |update| {
                let _ = tx.try_send(update);
            })
        });
        cx.spawn(async move |cx| {
            while let Ok(update) = rx.recv().await {
                cx.update(|cx| {
                    if cx.has_global::<Desktop>() {
                        edit(cx).local.progress = Some(update);
                        cx.refresh_windows()
                    }
                })
            }
            let result = task.await;
            cx.update(|cx| {
                if !cx.has_global::<Desktop>() {
                    return;
                }
                let l = lang(cx);
                let local = &mut edit(cx).local;
                local.progress = None;
                let stopped = local.cancel.take().is_some_and(|stop| stop.stopped());
                match result {
                    Ok(()) if local.installed() => {
                        // A successful transfer must not queue another download
                        // if a model disappears between completion and display.
                        edit(cx).settings.ocr_engine = Engine::Paddle.id().into();
                        save(cx);
                        toast::show(cx, l.t("toast.ppocr_ready"));
                    }
                    Ok(()) => local.error = l.t("ai.ppocr_not_ready"),
                    Err(e) => {
                        local.error = if stopped {
                            l.t("ai.ppocr_canceled")
                        } else {
                            e.to_string()
                        }
                    }
                }
                cx.refresh_windows();
            })
        })
        .detach()
    }
    pub fn uninstall(cx: &mut App) {
        let local = &mut edit(cx).local;
        if local.cancel.is_some() || local.removing {
            return;
        }
        local.removing = true;
        let service = local.service.clone();
        cx.refresh_windows();
        let task = background(cx, None, async move { service.uninstall() });
        cx.spawn(async move |cx| {
            let result = task.await;
            cx.update(|cx| {
                if !cx.has_global::<Desktop>() {
                    return;
                }
                edit(cx).local.removing = false;
                match result {
                    Ok(()) => {
                        edit(cx).local.error.clear();
                        Self::choose(cx, Engine::System);
                        toast::show(cx, t(cx, "toast.ppocr_removed"))
                    }
                    Err(e) => toast::show(cx, lang(cx).format("toast.ppocr_remove_failed", &[&e])),
                }
                cx.refresh_windows()
            })
        })
        .detach()
    }
}

#[cfg(test)]
mod checks;
