use super::*;
use pinpix::native::dialog::Dialog;
#[cfg(test)]
mod files;

/// Query the actual field presentation, independent of the setting key.
trait InputPrivacy {
    fn is_masked(&self) -> bool;
}
impl InputPrivacy for InputState {
    fn is_masked(&self) -> bool {
        self.presentation().is_masked()
    }
}

fn section(label: String, p: Palette) -> Div {
    div()
        .text_color(p.sub)
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .px(px(6.))
        .child(label)
}
fn card(p: Palette) -> Div {
    col()
        .bg(p.surface)
        .rounded(px(16.))
        .px(px(17.))
        .py(px(6.))
        .mb(px(6.))
}
fn setting(
    name: impl Into<String>,
    detail: impl Into<String>,
    control: impl IntoElement,
    p: Palette,
) -> Div {
    let detail = detail.into();
    row()
        .w_full()
        .min_h(px(52.))
        .py(px(8.))
        .gap(px(12.))
        .child(
            col()
                .flex_1()
                .min_w_0()
                .gap(px(3.))
                .child(div().text_size(px(14.)).child(name.into()))
                .when(!detail.is_empty(), |el| {
                    el.child(
                        div()
                            .text_size(px(12.))
                            .text_color(p.muted)
                            .truncate()
                            .child(detail),
                    )
                }),
        )
        .child(control)
}
fn change(cx: &mut App, f: impl FnOnce(&mut Settings)) {
    f(&mut edit(cx).settings);
    save(cx);
    cx.refresh_windows();
}
fn switch(id: &'static str, flag: bool, p: Palette, cx: &App, set: fn(&mut Settings, bool)) -> Div {
    setting(
        t(cx, id),
        "",
        toggle(id, t(cx, id), flag, p, move |on, cx| {
            change(cx, |s| set(s, on))
        }),
        p,
    )
}
enum Pick {
    Folder,
    Sync,
    Import,
    Export,
}
impl Panel {
    fn pick(&mut self, kind: Pick, w: &mut Window, cx: &mut Context<Self>) {
        let s = &state(cx).settings;
        let req = match kind {
            Pick::Folder => Dialog::folder(t(cx, "gen.choose_save_dir"), s.save_dir.clone()),
            Pick::Sync => Dialog::folder(t(cx, "gen.choose_sync_dir"), PathBuf::from(&s.sync_path)),
            Pick::Export => Dialog::save(
                t(cx, "gen.export_cfg_title"),
                PathBuf::new(),
                "pinpix-settings.json".into(),
                "json",
            ),
            Pick::Import => Dialog::open(t(cx, "gen.import_cfg_title"), PathBuf::new(), "json"),
        };
        let weak = cx.weak_entity();
        dialog(w, cx, req, move |path, cx| {
            Self::accept(weak, kind, path, cx)
        })
    }
    fn accept(weak: WeakEntity<Self>, kind: Pick, path: PathBuf, cx: &mut App) {
        let msg = match kind {
            Pick::Folder => {
                edit(cx).settings.save_dir = path.clone();
                "toast.save_dir_updated"
            }
            Pick::Sync => {
                edit(cx).settings.sync_path = path.display().to_string();
                "toast.sync_path_updated"
            }
            Pick::Import => {
                // Match the post-dialog check in 1.1.1. Startup defaults
                // must never replace settings if the picked file vanished.
                if !path.is_file() {
                    return;
                }
                let loaded = Settings::load(
                    &path,
                    state(cx).paths.captures(),
                    std::env::home_dir().as_deref(),
                );
                edit(cx).settings = loaded;
                let _ = weak.update_in(cx, |panel, w, cx| {
                    panel.discard_inputs(w, cx, false);
                    panel.recorder = None;
                    cx.notify();
                });
                apply_settings(cx);
                rebind(cx);
                toast::show(cx, t(cx, "toast.config_imported"));
                return;
            }
            Pick::Export => {
                match edit(cx).settings.save(&path) {
                    Ok(()) => toast::saved(cx, t(cx, "toast.config_exported"), path),
                    Err(e) => toast::show(cx, e.to_string()),
                }
                return;
            }
        };
        if save(cx) {
            toast::saved(cx, t(cx, msg), path)
        }
        cx.refresh_windows();
    }
    fn discard_inputs(&mut self, w: &mut Window, cx: &mut Context<Self>, ai_only: bool) {
        self.inputs.retain(|key, input| {
            if ai_only && !key.starts_with("ai.") {
                return true;
            }
            if input.read(cx).focus_handle(cx).is_focused(w) {
                self.focus.focus(w, cx);
            }
            false
        });
        let _ = gpui_component::WindowExt::focused_input(w, cx);
    }
    // Mount controls when a page is selected. A GPU redraw may arrive later
    // than keyboard input, and preparing a form must not depend on a frame.
    pub(super) fn mount_inputs(&mut self, tab: usize, w: &mut Window, cx: &mut Context<Self>) {
        if tab == 1 {
            let value = state(cx).settings.watermark_text.clone();
            self.input("gen.watermark", &value, w, cx);
        }
        if tab != 3 {
            return;
        }
        let s = state(cx).settings.clone();
        if self.input_profile != s.active_ai_profile_id || self.input_language != lang(cx) {
            self.discard_inputs(w, cx, true);
            self.input_profile = s.active_ai_profile_id.clone();
            self.input_language = lang(cx);
        }
        let p = &s.ai_profiles[s.active_index()];
        for (key, val) in [
            ("ai.profile_name", &p.name),
            ("ai.base_url", &p.config.base_url),
            ("ai.api_key", &p.config.api_key),
            ("ai.model_name", &p.config.model),
            ("ai.target_lang", &s.target_lang),
            ("ai.redact_keywords", &s.redact_keywords),
        ] {
            self.input(key, val, w, cx);
        }
    }
    fn input(&mut self, key: &'static str, initial: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.inputs.entry(key).or_insert_with(|| {
            let hint = match key {
                "ai.redact_keywords" => t(cx, "ai.redact_ph"),
                "ai.model_name" => t(cx, "ai.model_input"),
                "gen.watermark" => "PinPix".to_owned(),
                "ai.profile_name" => "OpenAI GPT-4o".to_owned(),
                "ai.base_url" => "https://api.openai.com/v1".to_owned(),
                "ai.api_key" => "sk-…".to_owned(),
                _ => String::new(),
            };
            let input = cx.new(|cx| {
                InputState::new(w, cx)
                    .default_value(initial.to_string())
                    .placeholder(hint)
                    .masked(key == "ai.api_key")
            });
            debug_assert_eq!(input.read(cx).is_masked(), key == "ai.api_key");
            let owner = state(cx).settings.active_ai_profile_id.clone();
            // A selection from the model list can replace a value without
            // emitting a text-edit event. Observe the value, ignoring focus
            // and caret notifications, so both paths use the same persistence.
            let mut previous = initial.to_string();
            cx.observe(&input, move |panel, input, cx| {
                // A queued change can outlive an import, even when the new
                // config uses the same profile ID. Ignore IME preedit text.
                if panel.inputs.get(key) != Some(&input) || input.read(cx).is_composing() {
                    return;
                }
                let value = input.read(cx).value();
                if value.as_ref() == previous {
                    return;
                }
                previous = value.to_string();
                let value = previous.clone();
                let s = &mut edit(cx).settings;
                match key {
                    "gen.watermark" => s.watermark_text = value,
                    "ai.redact_keywords" => s.redact_keywords = value,
                    "ai.target_lang" => s.target_lang = value,
                    _ if owner != s.active_ai_profile_id => return,
                    "ai.profile_name" => s.active_mut().name = value,
                    "ai.base_url" => s.active_mut().config.base_url = value,
                    "ai.api_key" => s.active_mut().config.api_key = value,
                    "ai.model_name" => s.active_mut().config.model = value,
                    _ => return,
                }
                save(cx);
                cx.notify();
            })
            .detach();
            input
        });
    }
    fn field(&self, key: &'static str, cx: &App) -> Div {
        div()
            .w(px(260.))
            .child(Input::new(&self.inputs[key]).id(key).aria_label(t(cx, key)))
    }
    pub(super) fn general(&mut self, w: &mut Window, p: Palette, cx: &mut Context<Self>) -> Div {
        let l = lang(cx);
        let s = state(cx).settings.clone();
        let tr = |a: [&str; 3]| a.iter().map(|k| l.t(k)).collect::<Vec<_>>();
        let launch = toggle(
            "startup",
            l.t("gen.launch_at_startup"),
            s.launch_at_startup,
            p,
            |on, cx| {
                if state(cx).system_integration
                    && let Err(e) = autorun::update(on)
                {
                    log::error!("cannot change startup registration");
                    toast::show(cx, lang(cx).format("toast.startup_failed", &[&e]));
                    return;
                }
                change(cx, |s| s.launch_at_startup = on);
            },
        );
        let theme = segment(
            "theme-mode",
            tr(["gen.theme_auto", "gen.theme_light", "gen.theme_dark"]),
            ["system", "light", "dark"]
                .iter()
                .position(|v| *v == s.theme)
                .unwrap_or(0),
            p,
            |i, cx| {
                edit(cx).settings.theme = ["system", "light", "dark"][i].into();
                apply_settings(cx)
            },
        );
        let language = segment(
            "language",
            tr(["gen.lang_auto", "gen.lang_zh", "gen.lang_en"]),
            ["auto", "zh-CN", "en"]
                .iter()
                .position(|v| *v == s.language)
                .unwrap_or(0),
            p,
            |i, cx| {
                edit(cx).settings.language = ["auto", "zh-CN", "en"][i].into();
                apply_settings(cx)
            },
        );
        let formats = ["PNG", "JPG", "WebP", "PDF"];
        let format = segment(
            "format",
            formats.map(String::from).into(),
            formats
                .iter()
                .position(|v| s.default_format.eq_ignore_ascii_case(v))
                .unwrap_or(0),
            p,
            move |i, cx| change(cx, |s| s.default_format = formats[i].to_ascii_lowercase()),
        );
        let corner = stepper("radius", format!("{} px", s.corner_radius), p, |i, cx| {
            change(cx, |s| {
                s.corner_radius = (s.corner_radius.saturating_add(i * 4)).clamp(0, 32)
            })
        });
        let shadow = stepper("shadow", format!("{} px", s.shadow_size), p, |i, cx| {
            change(cx, |s| {
                s.shadow_size = (s.shadow_size.saturating_add(i * 4)).clamp(0, 36)
            })
        });
        let delay = stepper("delay", format!("{} s", s.delay_seconds), p, |i, cx| {
            change(cx, |s| s.delay_seconds = (s.delay_seconds + i).clamp(1, 15))
        });
        let quality = stepper("jpeg", format!("{}%", s.jpeg_quality), p, |i, cx| {
            change(cx, |s| s.jpeg_quality = (s.jpeg_quality + i).clamp(20, 100))
        });
        let save_dir = button("save-dir", l.t("gen.browse"), p, false)
            .on_click(cx.listener(|this, _, w, cx| this.pick(Pick::Folder, w, cx)));
        let sync_dir = button("sync-dir", l.t("gen.browse"), p, false)
            .on_click(cx.listener(|this, _, w, cx| this.pick(Pick::Sync, w, cx)));
        let transfer = row()
            .gap(px(8.))
            .child(
                button("write-settings", l.t("gen.export_cfg"), p, false)
                    .on_click(cx.listener(|this, _, w, cx| this.pick(Pick::Export, w, cx))),
            )
            .child(
                button("read-settings", l.t("gen.import_cfg"), p, false)
                    .on_click(cx.listener(|this, _, w, cx| this.pick(Pick::Import, w, cx))),
            );
        let fps = [10, 15, 24, 30];
        let rate = segment(
            "fps",
            fps.map(|f| f.to_string()).into(),
            fps.iter().position(|&v| v == s.record_fps).unwrap_or(1),
            p,
            move |i, cx| change(cx, |s| s.record_fps = fps[i]),
        );
        self.mount_inputs(1, w, cx);
        let watermark = self.field("gen.watermark", cx);
        col()
            .gap(px(9.))
            .child(section(l.t("gen.section_startup"), p))
            .child(
                card(p)
                    .child(setting(l.t("gen.launch_at_startup"), "", launch, p))
                    .child(setting(l.t("gen.theme"), "", theme, p))
                    .child(setting(l.t("gen.language"), "", language, p)),
            )
            .child(section(l.t("gen.section_export"), p))
            .child(
                card(p)
                    .child(setting(l.t("gen.default_format"), "", format, p))
                    .child(setting(l.pick("JPEG 质量", "JPEG quality"), "", quality, p))
                    .child(setting(l.t("gen.corner_radius"), "", corner, p))
                    .child(setting(l.t("gen.shadow_size"), "", shadow, p))
                    .child(setting(
                        l.t("gen.save_dir"),
                        s.save_dir.display().to_string(),
                        save_dir,
                        p,
                    ))
                    .child(setting(l.t("gen.watermark"), "", watermark, p)),
            )
            .child(section(l.t("gen.section_scroll_rec"), p))
            .child(
                card(p)
                    .child(setting(l.t("hk.delay"), "", delay, p))
                    .child(switch(
                        "gen.auto_crop_scroll",
                        s.auto_crop_scroll,
                        p,
                        cx,
                        |s, b| s.auto_crop_scroll = b,
                    ))
                    .child(switch(
                        "gen.record_inputs",
                        s.record_inputs,
                        p,
                        cx,
                        |s, b| s.record_inputs = b,
                    ))
                    .child(setting(l.t("gen.record_fps"), "", rate, p)),
            )
            .child(section(l.t("gen.section_sync"), p))
            .child(
                card(p)
                    .child(setting(
                        l.t("gen.sync_path"),
                        if s.sync_path.is_empty() {
                            l.t("gen.sync_path_empty")
                        } else {
                            s.sync_path
                        },
                        sync_dir,
                        p,
                    ))
                    .child(setting(l.t("gen.import_export"), "", transfer, p)),
            )
    }

    pub(super) fn ai(&mut self, w: &mut Window, p: Palette, cx: &mut Context<Self>) -> Div {
        let s = state(cx).settings.clone();
        let l = lang(cx);
        self.mount_inputs(3, w, cx);
        let labels = s.labels();
        let label = labels[s.active_index()].clone();
        let choose = button("provider", label, p, false)
            .max_w(px(225.))
            .truncate()
            .on_click(move |_, _, cx| {
                let items = labels
                    .iter()
                    .enumerate()
                    .map(|(i, name)| {
                        menu::Item::new(name, "server", move |cx| {
                            change(cx, |s| {
                                if let Some(profile) = s.ai_profiles.get(i) {
                                    s.active_ai_profile_id = profile.id.clone();
                                    s.repair()
                                }
                            });
                        })
                    })
                    .collect();
                menu::show(cx, capture::cursor(), items)
            });
        let mut profile = row().gap(px(6.)).child(choose).child(
            icon_button("add", "plus", l.t("ai.add_profile"), p, false).on_click(|_, _, cx| {
                let name = lang(cx).format(
                    "ai.new_profile_name",
                    &[&(state(cx).settings.ai_profiles.len() + 1)],
                );
                change(cx, |s| s.add_profile(&name));
                toast::show(cx, t(cx, "toast.ai_profile_added"));
            }),
        );
        if s.ai_profiles.len() > 1 {
            profile = profile.child(
                icon_button("delete", "trash", l.t("ai.delete_profile"), p, false).on_click(
                    |_, _, cx| {
                        let id = state(cx).settings.active_ai_profile_id.clone();
                        edit(cx).models.forget(&id);
                        change(cx, |s| {
                            s.delete_profile(&s.active_ai_profile_id.clone());
                        });
                        toast::show(cx, t(cx, "toast.ai_profile_deleted"));
                    },
                ),
            );
        }
        let mut vision = card(p).child(setting(
            l.t("ai.active_profile"),
            l.format("ai.profile_count", &[&s.ai_profiles.len()]),
            profile,
            p,
        ));
        for key in [
            "ai.profile_name",
            "ai.base_url",
            "ai.api_key",
            "ai.model_name",
            "ai.target_lang",
        ] {
            vision = vision.child(setting(l.t(key), "", self.field(key, cx), p));
            if key == "ai.model_name" {
                vision = vision.child(self.remote_models(p, cx))
            }
        }
        let keywords = self.field("ai.redact_keywords", cx);
        col()
            .gap(px(9.))
            .child(section(l.t("ai.section_ocr"), p))
            .child(offline_settings(cx, p).child(setting(
                l.t("ai.redact_keywords"),
                "",
                keywords,
                p,
            )))
            .child(section(l.t("ai.section_vision"), p))
            .child(vision)
    }

    pub(super) fn about(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let s = state(cx);
        let cfg = s.paths.root.display().to_string();
        let l = s.lang;
        let copy = button("copy-path", l.t("about.copy_path"), p, false).on_click(|_, _, cx| {
            copy_with_message(
                cx,
                &state(cx).paths.root.display().to_string(),
                t(cx, "toast.path_copied"),
            )
        });
        col()
            .gap(px(10.))
            .child(
                row()
                    .bg(p.surface)
                    .rounded(px(16.))
                    .gap(px(15.))
                    .p(px(18.))
                    .mb(px(7.))
                    .child(img(s.logo.clone()).size(px(42.)))
                    .child(
                        col()
                            .flex_1()
                            .gap(px(5.))
                            .child(
                                div()
                                    .text_size(px(18.))
                                    .font_weight(FontWeight::BOLD)
                                    .child("PinPix"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(p.sub)
                                    .child(l.format("app.version_prefix", &[&pinpix::VERSION])),
                            ),
                    )
                    .child(
                        div()
                            .bg(p.sidebar)
                            .rounded_full()
                            .px(px(10.))
                            .py(px(4.))
                            .text_size(px(12.))
                            .text_color(p.sub)
                            .child("Windows · D3D11"),
                    ),
            )
            .child(section(l.t("about.section_update"), p))
            .child(
                card(p)
                    .child(switch(
                        "about.auto_check",
                        s.settings.auto_check_updates,
                        p,
                        cx,
                        |s, b| s.auto_check_updates = b,
                    ))
                    .child(updates::status(cx, p)),
            )
            .child(section(l.t("about.section_data"), p))
            .child(card(p).child(setting(l.t("about.config_dir"), cfg, copy, p)))
    }
}

fn offline_settings(cx: &App, p: Palette) -> Div {
    use pinpix::ocr::Engine;
    use recognition::Local;
    let s = state(cx);
    let local = &s.local;
    let options = segment(
        "ocr-eng",
        vec![t(cx, "ai.ocr_system"), t(cx, "ai.ocr_ppocr")],
        usize::from(Engine::parse(&s.settings.ocr_engine) == Engine::Paddle),
        p,
        |i, cx| {
            Local::choose(
                cx,
                if i == 0 {
                    Engine::System
                } else {
                    Engine::Paddle
                },
            )
        },
    );
    let control = if let Some(stop) = local.cancel.clone() {
        button("cancel-engine", t(cx, "ai.cancel"), p, false).on_click(move |_, _, _| stop.cancel())
    } else if local.installed() {
        button("remove-engine", t(cx, "ai.remove_model"), p, false)
            .text_color(p.danger)
            .on_click(|_, _, cx| Local::uninstall(cx))
    } else {
        button("download-engine", t(cx, "ai.download_engine"), p, true)
            .on_click(|_, _, cx| Local::download(cx))
    };
    card(p)
        .child(setting(t(cx, "ai.ocr_engine"), "", options, p))
        .child(setting(
            t(cx, "ai.ppocr_title"),
            local.detail(s.lang),
            control,
            p,
        ))
        .when_some(local.progress.as_ref(), |el, u| {
            el.child(
                div().w_full().h(px(4.)).rounded_full().bg(p.line).child(
                    div()
                        .h_full()
                        .bg(p.accent)
                        .rounded_full()
                        .w(relative((u.percent as f32 * 0.01).clamp(0., 1.))),
                ),
            )
        })
}

fn fetch_models(cx: &mut App) {
    let s = state(cx);
    let p = s.settings.ai_profiles[s.settings.active_index()].clone();
    if !vision::allowed(cx, &p.config) {
        return;
    }
    let Some(request) = edit(cx).models.begin(&p) else {
        return;
    };
    cx.refresh_windows();
    let task = background(cx, None, async move {
        let result = request.execute();
        (request, result)
    });
    cx.spawn(async move |cx| {
        let (request, result) = task.await;
        cx.update(move |cx| {
            if !cx.has_global::<Desktop>() {
                return;
            }
            match &result {
                Err(e) => log::warn!("model list: {}", pinpix::diagnostics::remote_error(e)),
                Ok(list) => log::info!("model count {}", list.len()),
            }
            edit(cx).models.finish(request, result);
            cx.refresh_windows()
        });
    })
    .detach()
}
fn select_model(cx: &mut App, owner: &str, model: &str) {
    let s = state(cx);
    let p = &s.settings.ai_profiles[s.settings.active_index()];
    if p.id != owner
        || !s
            .models
            .get(p)
            .is_some_and(|l| l.models.iter().any(|m| m == model))
    {
        return;
    }
    edit(cx).settings.active_mut().config.model = model.into();
    save(cx);
    if let Some(h) = state(cx).panel {
        let _ = h.update(cx, |root, w, cx| {
            let Ok(root) = root.downcast::<Root>() else {
                return;
            };
            let Ok(view) = root.read(cx).view().clone().downcast::<Panel>() else {
                return;
            };
            if let Some(field) = view.read(cx).inputs.get("ai.model_name").cloned() {
                field.update(cx, |f, cx| f.set_value(model.to_string(), w, cx));
            }
        });
    }
    cx.refresh_windows()
}
impl Panel {
    fn remote_models(&self, p: Palette, cx: &App) -> Div {
        let s = state(cx);
        let profile = &s.settings.ai_profiles[s.settings.active_index()];
        let l = s.lang;
        let list = s.models.get(profile);
        let busy = list.is_some_and(|m| m.loading);
        let message = match list {
            Some(v) if v.loading => l.t("ai.models_loading"),
            Some(v) if !v.error.is_empty() => l.format("ai.models_error", &[&v.error]),
            Some(v) if v.fetched && v.models.is_empty() => l.t("ai.models_empty"),
            Some(v) if v.fetched => l.format("ai.models_count", &[&v.models.len()]),
            _ => String::new(),
        };
        let mut buttons = row().gap(px(8.));
        if let Some(v) = list.filter(|v| !v.models.is_empty()) {
            let label = if v.models.contains(&profile.config.model) {
                profile.config.model.clone()
            } else {
                l.t("ai.choose_model")
            };
            buttons = buttons.child(
                button("choose", label, p, false)
                    .truncate()
                    .max_w(px(165.))
                    .on_click(|_, _, cx| {
                        let s = state(cx);
                        let profile = &s.settings.ai_profiles[s.settings.active_index()];
                        if let Some(v) = s.models.get(profile) {
                            let entries = v
                                .models
                                .iter()
                                .map(|model| {
                                    let id = profile.id.clone();
                                    let value = model.clone();
                                    menu::Item::new(
                                        model,
                                        if *model == profile.config.model {
                                            "check"
                                        } else {
                                            "box"
                                        },
                                        move |cx| select_model(cx, &id, &value),
                                    )
                                })
                                .collect();
                            menu::show(cx, capture::cursor(), entries);
                        }
                    }),
            )
        }
        let key = if busy {
            "ai.models_loading"
        } else {
            "ai.fetch_models"
        };
        buttons = buttons.child(
            button("fetch", l.t(key), p, false)
                .when(busy, |el| el.opacity(0.5))
                .when(!busy, |el| el.on_click(|_, _, cx| fetch_models(cx))),
        );
        setting(l.t("ai.remote_models"), message, buttons, p)
    }
}

#[cfg(test)]
mod model_tests {
    use super::*;
    use std::prelude::v1::test;
    use vision::mock::{Server, reply};
    #[test]
    fn native_models_manual_refresh_and_selection() {
        probe::run(async |cx| {
            let server = Server::new(|i, r| {
                assert!(r.head.starts_with("GET /v1/models HTTP/1.1") && r.body.is_empty());
                if i == 0 {
                    reply(200, r#"{"data":[{"id":"a"},{"id":"b"}]}"#)
                } else {
                    reply(401, "synthetic")
                }
            });
            let id = cx.update(|cx| {
                let s = &mut edit(cx).settings;
                s.active_mut().config.base_url = format!("{}/v1", server.url());
                let id = s.active_ai_profile_id.clone();
                show(cx, 3);
                id
            });
            probe::until(cx, |cx| state(cx).panel.is_some()).await;
            let (h, v) = cx.update(|cx| {
                let h = state(cx).panel.unwrap();
                (h, probe::root::<Panel>(h, cx))
            });
            probe::until(cx, |cx| v.read(cx).inputs.contains_key("ai.model_name")).await;
            let field = cx.update(|cx| v.read(cx).inputs["ai.model_name"].clone());
            cx.update(|cx| {
                h.update(cx, |_, w, cx| {
                    field.update(cx, |f, cx| f.set_value("custom-manual-model", w, cx))
                })
                .unwrap()
            });
            probe::until(cx, |cx| {
                state(cx).settings.ai.model == "custom-manual-model"
            })
            .await;
            cx.update(|cx| {
                fetch_models(cx);
                fetch_models(cx);
            });
            probe::until(cx, |cx| {
                state(cx)
                    .models
                    .get(&state(cx).settings.ai_profiles[0])
                    .is_some_and(|s| s.fetched)
            })
            .await;
            assert_eq!(server.requests().len(), 1);
            cx.update(|cx| {
                assert_eq!(state(cx).settings.ai.model, "custom-manual-model");
                select_model(cx, &id, "b");
            });
            probe::until(cx, |cx| field.read(cx).value().as_ref() == "b").await;
            cx.update(|cx| {
                let s = state(cx);
                assert_eq!(
                    Settings::load(&s.paths.settings(), s.paths.captures(), None)
                        .ai
                        .model,
                    "b"
                );
                h.update(cx, |_, w, cx| {
                    field.update(cx, |f, cx| f.set_value("another-model", w, cx))
                })
                .unwrap();
            });
            probe::until(cx, |cx| state(cx).settings.ai.model == "another-model").await;
            cx.update(fetch_models);
            probe::until(cx, |cx| {
                state(cx)
                    .models
                    .get(&state(cx).settings.ai_profiles[0])
                    .is_some_and(|v| v.error.contains("401"))
            })
            .await;
            cx.update(|cx| {
                assert_eq!(state(cx).settings.ai.model, "another-model");
                assert_eq!(
                    state(cx)
                        .models
                        .get(&state(cx).settings.ai_profiles[0])
                        .unwrap()
                        .models,
                    ["a", "b"]
                );
                close(Some(h), cx);
            });
        })
    }
}
