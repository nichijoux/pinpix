use super::{kit::*, *};
#[cfg(test)]
mod delivery;
use gpui_component::{
    Root,
    input::{Textarea, TextareaState},
};
use pinpix::{
    ai::{self, LANGUAGES, Vision},
    documents::Format,
    settings::Provider,
    task::Cancel,
};

pub(super) fn allowed(cx: &App, cfg: &Provider) -> bool {
    // Non-integrated probe windows only communicate with loopback fixtures.
    state(cx).system_integration
        || reqwest::Url::parse(cfg.base_url.trim())
            .is_ok_and(|u| matches!(u.host_str(), Some("127.0.0.1" | "[::1]")))
}

pub(super) fn show(cx: &mut App, img: Arc<RgbaImage>, task: Vision) {
    let opt = tool_options(
        cx,
        format!("PinPix · {}", t(cx, task.title())),
        660.,
        460.,
        540.,
        380.,
    );
    let mut target = state(cx).settings.target_lang.clone();
    if target.is_empty() {
        target = LANGUAGES[0].into()
    }
    open(opt, cx, move |w, cx| {
        let view = cx.new(|cx: &mut Context<Analysis>| {
            let result = cx.new(|cx| TextareaState::new(w, cx));
            cx.observe(&result, |_, _, cx| cx.notify()).detach();
            cx.on_release(|this, _| this.stop.cancel()).detach();
            let mut this = Analysis {
                img,
                task,
                target,
                result,
                handle: w.window_handle(),
                stop: Cancel::default(),
                loading: false,
                error: String::new(),
            };
            this.run(cx);
            this
        });
        cx.new(|cx| Root::new(view, w, cx))
    });
}
struct Analysis {
    img: Arc<RgbaImage>,
    task: Vision,
    target: String,
    result: Entity<TextareaState>,
    handle: AnyWindowHandle,
    stop: Cancel,
    loading: bool,
    error: String,
}
enum Selection {
    Profile(String),
    Language(&'static str),
}
impl Analysis {
    fn run(&mut self, cx: &mut Context<Self>) {
        let settings = &state(cx).settings;
        let cfg = settings.ai_profiles[settings.active_index()].config.clone();
        if !allowed(cx, &cfg) {
            return;
        }
        self.loading = true;
        self.error.clear();
        cx.notify();
        let (task, img, target, token) = (
            self.task,
            self.img.clone(),
            self.target.clone(),
            self.stop.clone(),
        );
        let handle = self.handle;
        let work = background(cx, Some(token.clone()), async move {
            ai::vision(&cfg, &img, task, &target, &token)
        });
        cx.spawn(async move |weak, cx| {
            let answer = work.await;
            // Preserve the baseline's completion order for overlapping vision
            // requests. A response never writes back a captured profile.
            let _ = handle.update(cx, move |_, w, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.loading = false;
                    match answer {
                        Ok(text) => this
                            .result
                            .update(cx, |field, cx| field.set_value(text, w, cx)),
                        Err(e) => {
                            log::warn!(
                                "vision {:?}: {}",
                                task,
                                pinpix::diagnostics::remote_error(&e)
                            );
                            this.error = format!("{e:#}");
                        }
                    }
                    cx.notify()
                });
            });
        })
        .detach()
    }
    fn choose(&mut self, selection: Selection, cx: &mut Context<Self>) {
        let s = &mut edit(cx).settings;
        match selection {
            Selection::Profile(id) => {
                if !s.ai_profiles.iter().any(|p| p.id == id) {
                    return;
                }
                s.active_ai_profile_id = id;
                s.repair();
            }
            Selection::Language(language) => {
                self.target = language.into();
                s.target_lang = self.target.clone();
            }
        }
        save(cx);
        cx.refresh_windows();
        self.run(cx)
    }
    fn profiles(&self, cx: &mut Context<Self>) {
        let s = &state(cx).settings;
        let items = s
            .labels()
            .into_iter()
            .zip(&s.ai_profiles)
            .map(|(name, p)| {
                let weak = cx.weak_entity();
                let id = p.id.clone();
                menu::Item::new(
                    name,
                    if s.active_ai_profile_id == p.id {
                        "check"
                    } else {
                        "server"
                    },
                    move |cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.choose(Selection::Profile(id.clone()), cx)
                        });
                    },
                )
            })
            .collect();
        menu::show(cx, capture::cursor(), items)
    }
    fn languages(&self, cx: &mut Context<Self>) {
        let items = LANGUAGES
            .iter()
            .map(|&lang| {
                let weak = cx.weak_entity();
                menu::Item::new(
                    lang,
                    if self.target == lang {
                        "check"
                    } else {
                        "languages"
                    },
                    move |cx| {
                        let _ =
                            weak.update(cx, |this, cx| this.choose(Selection::Language(lang), cx));
                    },
                )
            })
            .collect();
        menu::show(cx, capture::cursor(), items)
    }
    fn export(&self, kind: Format, w: &mut Window, cx: &mut Context<Self>) {
        let text = self.result.read(cx).value().to_string();
        if text.is_empty() {
            return;
        }
        let job = background(cx, None, async move { kind.encode(&text) });
        cx.spawn_in(w, async move |_, cx| {
            let result = job.await;
            let _ = cx.update(|w, cx| {
                if !cx.has_global::<Desktop>() {
                    return;
                }
                match result {
                    Ok(data) => {
                        let mut request = save_dialog(cx, kind.extension());
                        request.filename = kind.filename();
                        dialog(w, cx, request, move |path, cx| {
                            save_bytes(cx, path, data.into(), None)
                        })
                    }
                    Err(e) => toast::show(cx, lang(cx).format("toast.export_failed", &[&e])),
                }
            });
        })
        .detach();
    }

    fn footer(&self, w: &Window, p: Palette, cx: &Context<Self>) -> Div {
        let result = self.result.read(cx).value();
        let mut left = row().gap(px(6.));
        let formats = match self.task {
            Vision::Document => Some([
                ("ai.export_docx", Format::Docx),
                ("ai.export_md", Format::Markdown),
            ]),
            Vision::Table => Some([
                ("ai.export_xlsx", Format::Xlsx),
                ("ai.export_csv", Format::Csv),
            ]),
            _ => None,
        };
        if !result.is_empty()
            && let Some(formats) = formats
        {
            for (key, format) in formats {
                let label = if w.viewport_size().width < px(610.) {
                    format.extension().to_uppercase()
                } else {
                    t(cx, key)
                };
                left = left.child(
                    button(key, label, p, false)
                        .on_click(cx.listener(move |this, _, w, cx| this.export(format, w, cx))),
                )
            }
        }
        row().justify_between().gap(px(6.)).child(left).child(
            row()
                .gap(px(7.))
                .child(
                    button("rerun", t(cx, "ai.rerun"), p, false)
                        .when(self.loading, |v| v.opacity(0.45))
                        .when(!self.loading, |v| {
                            v.on_click(cx.listener(|this, _, _, cx| this.run(cx)))
                        }),
                )
                .child(
                    button("copy", t(cx, "ai.copy_result"), p, true)
                        .when(result.is_empty(), |v| v.opacity(0.45))
                        .when(!result.is_empty(), |v| {
                            v.on_click(move |_, _, cx| copy_text(cx, &result))
                        }),
                ),
        )
    }
}
impl Render for Analysis {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let s = &state(cx).settings;
        let profile = s.labels()[s.active_index()].clone();
        let mut controls = row().gap(px(8.)).child(
            button("provider", profile, p, false)
                .max_w(px(157.))
                .truncate()
                .child(icon("chevron-down", p.sub, 13.))
                .on_click(cx.listener(|this, _, _, cx| this.profiles(cx))),
        );
        if self.task == Vision::Translate {
            controls = controls.child(
                button("target", self.target.clone(), p, false)
                    .max_w(px(125.))
                    .truncate()
                    .child(icon("chevron-down", p.sub, 13.))
                    .on_click(cx.listener(|this, _, _, cx| this.languages(cx))),
            )
        }
        let body = col()
            .flex_1()
            .min_h_0()
            .bg(p.surface)
            .rounded(px(12.))
            .overflow_hidden();
        let body = if self.loading {
            body.justify_center()
                .items_center()
                .gap(px(10.))
                .text_color(p.sub)
                .child(icon("sparkles", p.accent, 24.))
                .child(t(cx, "ai.analyzing"))
        } else if !self.error.is_empty() {
            body.p(px(16.))
                .gap(px(12.))
                .child(
                    div()
                        .id("failure")
                        .overflow_y_scroll()
                        .min_h_0()
                        .text_color(p.danger)
                        .child(self.error.clone()),
                )
                .child(
                    row()
                        .gap(px(8.))
                        .child(
                            button("settings", t(cx, "ai.goto_settings"), p, false)
                                .on_click(|_, _, cx| panel::show(cx, 3)),
                        )
                        .child(
                            button("retry", t(cx, "ai.retry"), p, false)
                                .on_click(cx.listener(|this, _, _, cx| this.run(cx))),
                        ),
                )
        } else {
            body.child(
                Textarea::new(&self.result)
                    .aria_label(t(cx, self.task.title()))
                    .w_full()
                    .h(relative(1.)),
            )
        };
        col()
            .size_full()
            .p(px(20.))
            .gap(px(14.))
            .bg(p.bg)
            .text_size(px(14.))
            .text_color(p.text)
            .child(
                row()
                    .justify_between()
                    .child(
                        row()
                            .gap(px(8.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(15.))
                            .child(icon("sparkles", p.accent, 21.))
                            .child(t(cx, self.task.title())),
                    )
                    .child(controls),
            )
            .child(body)
            .child(self.footer(w, p, cx))
    }
}

#[cfg(test)]
#[path = "../http/mock.rs"]
pub(super) mod mock;

#[cfg(test)]
mod checks {
    use super::*;
    use mock::{Server, reply};
    use std::{prelude::v1::test, sync::mpsc};

    #[test]
    fn native_profile_switch_and_late_document() {
        probe::run(async |cx| {
            let (tx, rx) = mpsc::channel();
            let old = "first result\n".repeat(12);
            let response = serde_json::json!({"choices":[{"message":{"content":old}}]}).to_string();
            let a = Server::new(move |_, _| {
                let _ = rx.recv_timeout(Duration::from_secs(15));
                reply(200, &response)
            });
            let b = Server::new(|_, _| {
                reply(
                    200,
                    r#"{"choices":[{"message":{"content":"second result"}}]}"#,
                )
            });
            let pixels = Arc::new(RgbaImage::from_pixel(
                72,
                64,
                image::Rgba([16, 33, 65, 255]),
            ));
            let weak = Arc::downgrade(&pixels);
            cx.update(|cx| {
                let s = &mut edit(cx).settings;
                s.ai_profiles[0].config.base_url = a.url();
                s.ai_profiles[1].config.base_url = b.url();
                s.repair();
                show(cx, pixels, Vision::Document)
            });
            probe::until(cx, |cx| {
                !cx.windows().is_empty() && !a.requests().is_empty()
            })
            .await;
            let (h, view) = cx.update(|cx| {
                let h = cx.windows()[0];
                (h, probe::root::<Analysis>(h, cx))
            });
            probe::tick(cx).await;
            cx.update(|cx| {
                assert!(view.read(cx).loading);
                h.update(cx, |_, w, cx| {
                    probe::click(w, cx, f32::from(w.viewport_size().width) - 65., 36.)
                })
                .unwrap()
            });
            probe::until(cx, |cx| cx.windows().len() == 2).await;
            probe::tick(cx).await;
            cx.update(|cx| {
                let menu = cx.windows().into_iter().find(|other| *other != h).unwrap();
                menu.update(cx, |_, w, cx| {
                    w.dispatch_keystroke(Keystroke::parse("end").unwrap(), cx);
                    w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
                })
                .unwrap();
            });
            probe::until(cx, |cx| {
                view.read(cx).result.read(cx).value().as_ref() == "second result"
            })
            .await;
            assert_eq!(b.requests().len(), 1);
            tx.send(()).unwrap();
            probe::until(cx, |cx| {
                view.read(cx).result.read(cx).value().as_ref() == old.trim()
            })
            .await;
            let stop = cx.update(|cx| {
                let s = state(cx);
                assert_eq!(s.settings.active_index(), 1);
                let saved = Settings::load(&s.paths.settings(), s.paths.captures(), None);
                assert_eq!(saved.ai.base_url, b.url());
                assert_eq!(saved.active_index(), 1);
                let analysis = view.read(cx);
                assert!(!analysis.loading && analysis.error.is_empty());
                let input = analysis.result.clone();
                let stop = analysis.stop.clone();
                h.update(cx, |_, w, cx| {
                    input.update(cx, |f, cx| f.set_value("# edited 结果", w, cx))
                })
                .unwrap();
                assert_eq!(
                    Format::Markdown.encode(&input.read(cx).value()).unwrap(),
                    "# edited 结果".as_bytes()
                );
                close(Some(h), cx);
                stop
            });
            drop(view);
            probe::until(cx, |_| weak.upgrade().is_none() && stop.stopped()).await;
        })
    }
}
