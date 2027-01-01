use super::*;
use gpui_component::{
    IndexPath,
    select::{Select, SelectEvent, SelectState},
};
use pinpix::export::Format;
use pinpix::native::dialog::Dialog;
#[cfg(test)]
mod files;

// Keep the dropdown in the panel's own focus and layout tree. Reusing the
// picker across redraws also preserves its scroll position and opening motion.
type Choices = Vec<SharedString>;
#[derive(Default)]
pub(super) struct Picker {
    labels: Choices,
    state: Option<Entity<SelectState<Choices>>>,
}
impl Picker {
    // Release the borrowed catalog before creating or updating GPUI entities.
    fn set_labels<'a>(&mut self, labels: impl Into<std::borrow::Cow<'a, [String]>>) {
        let labels = labels.into();
        if !self
            .labels
            .iter()
            .map(|s| s.as_ref())
            .eq(labels.iter().map(String::as_str))
        {
            self.labels = labels
                .into_owned()
                .into_iter()
                .map(SharedString::from)
                .collect();
            self.state = None;
        }
    }
    fn control(
        &mut self,
        selected: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Panel>,
        confirm: impl Fn(&str, &mut App) + 'static,
    ) -> Select<Choices> {
        let index = selected.map(|i| IndexPath::default().row(i));
        let state = self.state.get_or_insert_with(|| {
            let state = cx.new(|cx| SelectState::new(self.labels.clone(), index, w, cx));
            cx.subscribe(&state, move |_, _, event: &SelectEvent<Choices>, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    confirm(value, cx);
                }
            })
            .detach();
            state
        });
        if state.read(cx).selected_value() != selected.and_then(|i| self.labels.get(i)) {
            state.update(cx, |s, cx| s.set_selected_index(index, w, cx));
        }
        Select::new(state)
            .bg(palette(cx).subtle)
            .rounded(px(12.))
            .text_size(px(12.5))
            .w(px(180.))
            .menu_max_h(px(240.))
    }
}

fn section(label: &'static str, p: Palette) -> Div {
    caption(12., p.muted)
        .line_height(px(16.))
        .font_weight(FontWeight::MEDIUM)
        .px(px(6.))
        .child(label)
}
fn card(p: Palette) -> Div {
    col()
        .bg(p.surface)
        .rounded(px(18.))
        .overflow_hidden()
        .mb(px(10.))
}
fn setting(
    name: &'static str,
    detail: impl Into<String>,
    control: impl IntoElement,
    p: Palette,
) -> Div {
    let detail = detail.into();
    row()
        .w_full()
        .px(px(18.))
        .py(px(14.))
        .gap(px(16.))
        .border_b_1()
        .border_color(p.divider)
        .child(
            expanding_column()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(13.5))
                        .line_height(px(18.))
                        .font_weight(FontWeight::MEDIUM)
                        .truncate()
                        .child(name),
                )
                .when(!detail.is_empty(), |el| {
                    el.child(
                        caption(11.5, p.muted)
                            .line_height(px(15.))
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
// Bind the read and write sides to a single settings field.
macro_rules! switch {
    ($cx:expr, $p:expr, $key:literal, $field:ident) => {{
        let label = lang($cx).text($key);
        let on = state($cx).settings.$field;
        let control = toggle($key, label, on, $p, |on, cx| change(cx, |s| s.$field = on));
        setting(label, "", control, $p)
    }};
}
#[derive(Clone, Copy)]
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
                let Ok(loaded) = Settings::try_load(
                    &path,
                    &state(cx).paths.captures(),
                    std::env::home_dir().as_deref(),
                ) else {
                    toast::show(
                        cx,
                        lang(cx).pick(
                            "无法导入配置，请检查文件内容和读取权限",
                            "Cannot import settings. Check the file contents and read access.",
                        ),
                    );
                    return;
                };
                edit(cx).settings = loaded;
                let _ = weak.update_in(cx, |panel, w, cx| {
                    panel.discard_inputs(w, cx, false);
                    panel.recorder = None;
                    cx.notify();
                });
                let failures = rebind(cx);
                if apply_settings(cx) {
                    binding_notice(cx, failures, "toast.config_imported");
                }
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
        if tab == 1 && !self.inputs.contains_key("gen.watermark") {
            self.input(
                "gen.watermark",
                state(cx).settings.watermark_text.clone(),
                w,
                cx,
            );
        }
        if tab != 3 {
            return;
        }
        let s = &state(cx).settings;
        if self.input_profile != s.active_ai_profile_id || self.input_language != lang(cx) {
            self.input_profile.clone_from(&s.active_ai_profile_id);
            self.input_language = lang(cx);
            self.model_picker = Default::default();
            self.discard_inputs(w, cx, true);
        } else if self.inputs.contains_key("ai.profile_name") {
            return;
        }
        // AI fields are mounted and discarded together. Only copy their initial
        // values when mounting, never the other profiles or their API keys.
        let s = &state(cx).settings;
        let p = s.active();
        for (key, val) in [
            ("ai.profile_name", p.name.clone()),
            ("ai.base_url", p.config.base_url.clone()),
            ("ai.api_key", p.config.api_key.clone()),
            ("ai.model_name", p.config.model.clone()),
            ("ai.target_lang", s.target_lang.clone()),
            ("ai.redact_keywords", s.redact_keywords.clone()),
        ] {
            self.input(key, val, w, cx);
        }
    }
    fn input(
        &mut self,
        key: &'static str,
        initial: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hint = match key {
            "ai.redact_keywords" => lang(cx).text("ai.redact_ph"),
            "ai.model_name" => lang(cx).text("ai.model_input"),
            "gen.watermark" => "PinPix",
            "ai.profile_name" => "OpenAI GPT-4o",
            "ai.base_url" => "https://api.openai.com/v1",
            "ai.api_key" => "sk-…",
            _ => "",
        };
        let mut previous = SharedString::from(initial);
        let input = cx.new(|cx| {
            InputState::new(w, cx)
                .default_value(previous.clone())
                .placeholder(hint)
                .masked(key == "ai.api_key")
        });
        debug_assert_eq!(
            input.read(cx).presentation().is_masked(),
            key == "ai.api_key"
        );
        let owner = state(cx).settings.active_ai_profile_id.clone();
        // A selection from the model list can replace a value without
        // emitting a text-edit event. Observe the value, ignoring focus
        // and caret notifications, so both paths use the same persistence.
        cx.observe(&input, move |panel, input, cx| {
            // A queued change can outlive an import, even when the new
            // config uses the same profile ID. Ignore IME preedit text.
            if panel.inputs.get(key) != Some(&input) || input.read(cx).is_composing() {
                return;
            }
            let field = input.read(cx);
            if field.text() == previous.as_ref() {
                return;
            }
            previous = field.value();
            let value = previous.to_string();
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
        self.inputs.insert(key, input);
    }
    fn field(&self, key: &'static str, cx: &App) -> Div {
        div()
            .w(px(224.))
            .bg(palette(cx).subtle)
            .rounded(px(12.))
            .child(
                Input::new(&self.inputs[key])
                    .appearance(false)
                    .bordered(false)
                    .px(px(12.))
                    .py(px(7.))
                    .text_size(px(12.5))
                    .id(key)
                    .aria_label(lang(cx).text(key)),
            )
    }
    pub(super) fn general(&mut self, w: &mut Window, p: Palette, cx: &mut Context<Self>) -> Div {
        let l = lang(cx);
        self.mount_inputs(1, w, cx);
        let s = &state(cx).settings;
        let launch = toggle(
            "startup",
            l.text("gen.launch_at_startup"),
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
        let choice = |id,
                      keys: [&'static str; 3],
                      options: [&'static str; 3],
                      current: &str,
                      set: fn(&mut Settings, String)| {
            let active = options.iter().position(|v| *v == current).unwrap_or(0);
            segment(id, keys.map(|k| l.text(k)), active, cx, move |_, i, cx| {
                set(&mut edit(cx).settings, options[i].into());
                apply_settings(cx);
            })
        };
        let theme = choice(
            "theme-mode",
            ["gen.theme_auto", "gen.theme_light", "gen.theme_dark"],
            ["system", "light", "dark"],
            &s.theme,
            |s, t| s.theme = t,
        );
        let language = choice(
            "language",
            ["gen.lang_auto", "gen.lang_zh", "gen.lang_en"],
            ["auto", "zh-CN", "en"],
            &s.language,
            |s, l| s.language = l,
        );
        let mut formats = Format::LABELS;
        formats[Format::Jpeg as usize] = "JPG";
        let format = segment(
            "format",
            formats,
            Format::parse(&s.default_format) as usize,
            cx,
            |_, i, cx| change(cx, |s| s.default_format = Format::VALUES[i].ext().into()),
        );
        macro_rules! number {
            ($id:literal, $field:ident, $unit:literal, $step:literal, $min:literal..=$max:literal) => {
                stepper(
                    $id,
                    format!(concat!("{}", $unit), s.$field),
                    p,
                    |delta, cx| {
                        change(cx, |s| {
                            s.$field = s.$field.saturating_add(delta * $step).clamp($min, $max)
                        })
                    },
                )
            };
        }
        let corner = number!("radius", corner_radius, " px", 4, 0..=32);
        let shadow = number!("shadow", shadow_size, " px", 4, 0..=36);
        let delay = number!("delay", delay_seconds, " s", 1, 1..=15);
        let quality = number!("jpeg", jpeg_quality, "%", 1, 20..=100);
        let browse = |id: &'static str, kind| {
            labeled_button(id, "folder", l.text("gen.browse"), p, false)
                .on_click(cx.listener(move |this, _, w, cx| this.pick(kind, w, cx)))
        };
        let transfer = row().gap(px(8.)).children(
            [
                ("write-settings", "gen.export_cfg", Pick::Export),
                ("read-settings", "gen.import_cfg", Pick::Import),
            ]
            .map(|(id, key, kind)| {
                button(id, l.text(key), p, false)
                    .on_click(cx.listener(move |this, _, w, cx| this.pick(kind, w, cx)))
            }),
        );
        let fps = [10, 15, 24, 30];
        let rate = segment(
            "fps",
            fps.map(|f| f.to_string()),
            fps.iter().position(|&v| v == s.record_fps).unwrap_or(1),
            cx,
            move |_, i, cx| change(cx, |s| s.record_fps = fps[i]),
        );
        let folder = s.save_dir.display().to_string();
        let sync = if s.sync_path.is_empty() {
            l.text("gen.sync_path_empty")
        } else {
            &s.sync_path
        };
        col()
            .gap(px(9.))
            .child(section(l.text("gen.section_startup"), p))
            .child(card(p).children([
                setting(l.text("gen.launch_at_startup"), "", launch, p),
                setting(l.text("gen.theme"), "", theme, p),
                setting(l.text("gen.language"), "", language, p),
            ]))
            .child(section(l.text("gen.section_export"), p))
            .child(card(p).children([
                setting(l.text("gen.default_format"), "", format, p),
                setting(l.text("gen.corner_radius"), "", corner, p),
                setting(l.text("gen.shadow_size"), "", shadow, p),
                setting(
                    l.text("gen.save_dir"),
                    folder,
                    browse("save-dir", Pick::Folder),
                    p,
                ),
                setting(
                    l.text("gen.watermark"),
                    "",
                    self.field("gen.watermark", cx),
                    p,
                ),
                setting(l.pick("JPEG 质量", "JPEG quality"), "", quality, p),
            ]))
            .child(section(l.text("gen.section_scroll_rec"), p))
            .child(card(p).children([
                setting(l.text("hk.delay"), "", delay, p),
                switch!(cx, p, "gen.auto_crop_scroll", auto_crop_scroll),
                switch!(cx, p, "gen.record_inputs", record_inputs),
                setting(l.text("gen.record_fps"), "", rate, p),
            ]))
            .child(section(l.text("gen.section_sync"), p))
            .child(card(p).children([
                setting(
                    l.text("gen.sync_path"),
                    sync,
                    browse("sync-dir", Pick::Sync),
                    p,
                ),
                setting(l.text("gen.import_export"), "", transfer, p),
            ]))
    }

    pub(super) fn ai(&mut self, w: &mut Window, p: Palette, cx: &mut Context<Self>) -> Div {
        let l = lang(cx);
        self.mount_inputs(3, w, cx);
        let s = &state(cx).settings;
        let count = s.ai_profiles.len();
        self.provider_picker.set_labels(s.labels());
        let selected = Some(s.active_index());
        let choose = self
            .provider_picker
            .control(selected, w, cx, |name, cx| {
                change(cx, |s| {
                    if let Some(i) = s.labels().iter().position(|label| label == name) {
                        s.active_ai_profile_id = s.ai_profiles[i].id.clone();
                        s.repair()
                    }
                });
            })
            .id("provider")
            .accessibility_label(l.text("ai.active_profile"));
        let mut profile = row().gap(px(6.)).child(choose).child(
            labeled_button("add", "plus", l.text("ai.add_profile"), p, false).on_click(
                |_, _, cx| {
                    let name = lang(cx).format(
                        "ai.new_profile_name",
                        &[&(state(cx).settings.ai_profiles.len() + 1)],
                    );
                    change(cx, |s| s.add_profile(&name));
                    toast::show(cx, t(cx, "toast.ai_profile_added"));
                },
            ),
        );
        if count > 1 {
            profile = profile.child(
                labeled_button("delete", "trash", l.text("ai.delete_profile"), p, false)
                    .text_color(p.danger)
                    .bg(Rgba {
                        a: 0.10,
                        ..p.danger
                    })
                    .on_click(|_, _, cx| {
                        let id = state(cx).settings.active_ai_profile_id.clone();
                        edit(cx).models.forget(&id);
                        change(cx, |s| {
                            s.delete_profile(&id);
                        });
                        toast::show(cx, t(cx, "toast.ai_profile_deleted"));
                    }),
            );
        }
        let mut vision = card(p).child(setting(
            l.text("ai.active_profile"),
            l.format("ai.profile_count", &[&count]),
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
            vision = vision.child(setting(l.text(key), "", self.field(key, cx), p));
            if key == "ai.model_name" {
                vision = vision.child(self.remote_models(w, p, cx))
            }
        }
        let keywords = self.field("ai.redact_keywords", cx);
        col()
            .gap(px(9.))
            .child(section(l.text("ai.section_ocr"), p))
            .child(offline_settings(cx, p).child(setting(
                l.text("ai.redact_keywords"),
                "",
                keywords,
                p,
            )))
            .child(section(l.text("ai.section_vision"), p))
            .child(vision)
    }

    pub(super) fn about(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let s = state(cx);
        let cfg = s.paths.root.display().to_string();
        let l = s.lang;
        let copy = labeled_button("copy-path", "copy", l.text("about.copy_path"), p, false)
            .on_click(|_, _, cx| {
                copy_with_message(
                    cx,
                    state(cx).paths.root.display().to_string(),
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
                    .px(px(20.))
                    .py(px(18.))
                    .mb(px(7.))
                    .child(brand(p, 42., 24.))
                    .child(
                        col()
                            .flex_1()
                            .gap(px(5.))
                            .child(
                                div()
                                    .text_size(px(17.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("PinPix"),
                            )
                            .child(
                                mono(11., p.muted)
                                    .child(l.format("app.version_prefix", &[&pinpix::VERSION])),
                            ),
                    )
                    .child(
                        mono(10.5, p.sub)
                            .bg(p.sidebar)
                            .rounded_full()
                            .px(px(10.))
                            .py(px(4.))
                            .child("Windows · D3D11"),
                    ),
            )
            .child(section(l.text("about.section_update"), p))
            .child(
                card(p)
                    .child(switch!(cx, p, "about.auto_check", auto_check_updates))
                    .child(updates::status(cx, p)),
            )
            .child(section(l.text("about.section_data"), p))
            .child(card(p).child(setting(l.text("about.config_dir"), cfg, copy, p)))
    }
}

fn offline_settings(cx: &Context<Panel>, p: Palette) -> Div {
    use pinpix::ocr::Engine;
    use recognition::Local;
    let s = state(cx);
    let local = &s.local;
    let options = segment(
        "ocr-eng",
        [s.lang.text("ai.ocr_system"), s.lang.text("ai.ocr_ppocr")],
        usize::from(Engine::parse(&s.settings.ocr_engine) == Engine::Paddle),
        cx,
        |_, i, cx| Local::choose(cx, [Engine::System, Engine::Paddle][i]),
    );
    let control = if let Some(stop) = local.cancel.clone() {
        button("cancel-engine", s.lang.text("ai.cancel"), p, false)
            .on_click(move |_, _, _| stop.cancel())
    } else if local.installed() {
        button("remove-engine", s.lang.text("ai.remove_model"), p, false)
            .text_color(p.danger)
            .on_click(|_, _, cx| Local::uninstall(cx))
    } else {
        labeled_button(
            "download-engine",
            "download",
            s.lang.text("ai.download_engine"),
            p,
            true,
        )
        .on_click(|_, _, cx| Local::download(cx))
    };
    card(p)
        .child(setting(s.lang.text("ai.ocr_engine"), "", options, p))
        .child(setting(
            s.lang.text("ai.ppocr_title"),
            local.detail(s.lang),
            control,
            p,
        ))
        .when_some(local.progress.as_ref(), |el, u| {
            el.child(progress_bar(p, u.percent, 4.))
        })
}

fn fetch_models(cx: &mut App) {
    if !vision::allowed(cx, &state(cx).settings.active().config) {
        return;
    }
    let s = edit(cx);
    let Some(request) = s.models.begin(s.settings.active()) else {
        return;
    };
    cx.refresh_windows();
    run_background(
        cx,
        move || {
            let result = request.execute();
            (request, result)
        },
        |cx, (request, result)| {
            match &result {
                Err(e) => log::warn!("model list: {}", pinpix::diagnostics::remote_error(e)),
                Ok(list) => log::info!("model count {}", list.len()),
            }
            edit(cx).models.finish(request, result);
            cx.refresh_windows()
        },
    )
}
fn select_model(cx: &mut App, owner: &str, model: &str) {
    let s = state(cx);
    let p = s.settings.active();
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
    with_panel(cx, |panel, w, cx| {
        if let Some(field) = panel.read(cx).inputs.get("ai.model_name").cloned() {
            field.update(cx, |f, cx| f.set_value(model.to_string(), w, cx));
        }
    });
    cx.refresh_windows()
}
impl Panel {
    fn remote_models(&mut self, w: &mut Window, p: Palette, cx: &mut Context<Self>) -> Div {
        let s = state(cx);
        let profile = s.settings.active();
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
            let selected = v
                .models
                .iter()
                .position(|name| name == &profile.config.model);
            let id = profile.id.clone();
            self.model_picker.set_labels(v.models.as_slice());
            let picker = self
                .model_picker
                .control(selected, w, cx, move |model, cx| {
                    let id = id.clone();
                    let model = model.to_owned();
                    cx.defer(move |cx| select_model(cx, &id, &model));
                });
            buttons = buttons.child(
                picker
                    .id("choose")
                    .menu_width(px(260.))
                    .accessibility_label(l.text("ai.remote_models"))
                    .placeholder(l.text("ai.choose_model")),
            )
        } else {
            self.model_picker = Default::default();
        }
        let key = if busy {
            "ai.models_loading"
        } else {
            "ai.fetch_models"
        };
        buttons = buttons.child(
            labeled_button("fetch", "download", l.text(key), p, false)
                .when(busy, |el| el.opacity(0.5))
                .when(!busy, |el| el.on_click(|_, _, cx| fetch_models(cx))),
        );
        setting(l.text("ai.remote_models"), message, buttons, p)
    }
}

#[cfg(test)]
mod model_tests {
    use super::*;
    use std::prelude::v1::test;
    use vision::mock::{Server, reply};
    #[test]
    fn provider_dropdown_reopens_in_place_and_accepts_keyboard_selection() {
        probe::run(async |cx| {
            cx.update(|cx| {
                cx.set_reduce_motion(false);
                show(cx, 3);
            });
            probe::until(cx, |cx| state(cx).panel.is_some()).await;
            let h = cx.update(|cx| state(cx).panel.unwrap());
            let panel = cx.update(|cx| probe::root::<Panel>(h, cx));
            probe::until(cx, |cx| panel.read(cx).provider_picker.state.is_some()).await;
            probe::tick(cx).await;
            let key = |cx: &mut App, key: &'static str| {
                h.update(cx, |_, w, cx| {
                    w.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
                })
                .unwrap();
            };
            for confirm in [false, true] {
                cx.update(|cx| {
                    h.update(cx, |_, w, cx| {
                        let x =
                            f32::from(w.viewport_size().width) - if confirm { 225. } else { 340. };
                        probe::click(w, cx, x, 350.);
                    })
                    .unwrap();
                });
                probe::tick(cx).await;
                probe::tick(cx).await;
                cx.update(|cx| {
                    assert_eq!(cx.windows(), vec![h]);
                    #[cfg(feature = "render-test")]
                    h.update(cx, |_, w, cx| {
                        crate::desktop::render::readback("ai-provider-open", w, cx);
                    })
                    .unwrap();
                    if confirm {
                        key(cx, "down");
                        key(cx, "enter");
                    } else {
                        key(cx, "escape");
                    }
                });
                probe::until(cx, |cx| {
                    let s = &state(cx).settings;
                    s.active_index() == usize::from(confirm)
                        && panel.read(cx).input_profile == s.active_ai_profile_id
                })
                .await;
                // Finish the focus and layout transition before the next click,
                // even when the private desktop isn't receiving compositor frames.
                cx.update(|cx| {
                    h.update(cx, |_, w, cx| {
                        w.refresh();
                        w.draw(cx).clear(cx);
                    })
                    .unwrap()
                });
            }
        });
    }
    #[test]
    fn native_models_manual_refresh_and_selection() {
        probe::run(async |cx| {
            let server = Server::new(|i, r| {
                assert!(r.head.starts_with("GET /v1/models HTTP/1.1") && r.body.is_empty());
                if i == 0 {
                    reply(
                        200,
                        r#"{"data":[{"id":"a"},{"id":"a2"},{"id":"a3"},{"id":"a4"},{"id":"a5"},{"id":"b"}]}"#,
                    )
                } else {
                    reply(401, "synthetic")
                }
            });
            cx.update(|cx| {
                let s = &mut edit(cx).settings;
                s.active_mut().config.base_url = format!("{}/v1", server.url());
                show(cx, 3);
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
            probe::until(cx, |cx| v.read(cx).model_picker.state.is_some()).await;
            cx.update(|cx| {
                assert_eq!(state(cx).settings.ai.model, "custom-manual-model");
                h.update(cx, |_, w, cx| {
                    w.dispatch_event(
                        PlatformInput::Scroll(ScrollEvent {
                            position: point(px(355.), px(394.)),
                            delta: ScrollDelta::Lines(point(0., -30.)),
                            ..Default::default()
                        }),
                        cx,
                    );
                })
                .unwrap();
            });
            probe::tick(cx).await;
            cx.update(|cx| {
                let picker = v.read(cx).model_picker.state.clone().unwrap();
                h.update(cx, |_, w, cx| {
                    picker.update(cx, |select, cx| select.focus(w, cx));
                    w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
                })
                .unwrap();
            });
            probe::tick(cx).await;
            probe::tick(cx).await;
            cx.update(|cx| {
                assert_eq!(cx.windows(), vec![h]);
                h.update(cx, |_, w, cx| {
                    #[cfg(feature = "render-test")]
                    crate::desktop::render::readback("ai-model-open", w, cx);
                    w.dispatch_keystroke(Keystroke::parse("end").unwrap(), cx);
                    w.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
                })
                .unwrap();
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
                    ["a", "a2", "a3", "a4", "a5", "b"]
                );
                close(Some(h), cx);
            });
        })
    }
}
