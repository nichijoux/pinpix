//! Test the result of accepting a path separately from the native picker.
use super::*;
use std::prelude::v1::test;

#[test]
fn imported_fields_supersede_late_edits_and_keep_local_and_mirror_in_sync() {
    probe::run(async |cx| {
        cx.update(|cx| show(cx, 1));
        probe::until(cx, |cx| state(cx).panel.is_some()).await;
        let (h, v, local, exported, mirror) = cx.update(|cx| {
            let h = state(cx).panel.unwrap();
            let v = probe::root::<Panel>(h, cx);
            let paths = &state(cx).paths;
            (
                h,
                v,
                paths.settings(),
                paths.root.join("测试 settings.json"),
                paths.root.join("mirror"),
            )
        });
        probe::until(cx, |cx| v.read(cx).inputs.contains_key("gen.watermark")).await;
        let prior = cx.update(|cx| {
            let field = v.read(cx).inputs["gen.watermark"].clone();
            h.update(cx, |_, w, cx| {
                field.update(cx, |input, cx| {
                    input.focus(w, cx);
                    input.replace_and_mark_text_in_range(None, "shui", Some(4..4), w, cx);
                })
            })
            .unwrap();
            field
        });
        probe::tick(cx).await;
        cx.update(|cx| {
            assert!(state(cx).settings.watermark_text.is_empty());
            assert!(!local.exists());
            h.update(cx, |_, w, cx| {
                prior.update(cx, |input, cx| {
                    input.replace_text_in_range(None, "水印", w, cx);
                })
            })
            .unwrap();
        });
        probe::until(cx, |cx| state(cx).settings.watermark_text == "水印").await;
        let bytes = fs::read(&local).unwrap();
        cx.update(|cx| {
            let toast = state(cx).toast_id;
            assert!(!exported.exists());
            Panel::accept(v.downgrade(), Pick::Import, exported.clone(), cx);
            assert_eq!(fs::read(&local).unwrap(), bytes);
            assert_eq!(state(cx).toast_id, toast);
            assert_eq!(v.read(cx).inputs["gen.watermark"], prior);
            for data in [
                "{broken",
                "{}",
                r#"{"otherApp":true}"#,
                r#"{"ai":{"unknown":null}}"#,
            ] {
                fs::write(&exported, data).unwrap();
                Panel::accept(v.downgrade(), Pick::Import, exported.clone(), cx);
                assert_eq!(state(cx).settings.watermark_text, "水印");
                assert_eq!(fs::read(&local).unwrap(), bytes);
                assert_eq!(v.read(cx).inputs["gen.watermark"], prior);
            }
        });
        probe::until(cx, |cx| state(cx).toast.is_some()).await;
        cx.update(|cx| {
            assert_ne!(toast::contents(cx).0, t(cx, "toast.config_imported"));
            Panel::accept(v.downgrade(), Pick::Export, exported.clone(), cx);
            assert_eq!(fs::read(&exported).unwrap(), bytes);
        });
        probe::until(cx, |cx| state(cx).toast.is_some()).await;
        cx.update(|cx| {
            let mut incoming = state(cx).settings.clone();
            incoming.language = "en".into();
            incoming.theme = "dark".into();
            incoming.watermark_text = "new value".into();
            incoming.hotkeys.capture = "F9".into();
            incoming.launch_at_startup = true;
            incoming.sync_path = mirror.display().to_string();
            incoming.active_mut().config.model = "offline-fixture".into();
            fs::write(&exported, serde_json::to_vec_pretty(&incoming).unwrap()).unwrap();
            Panel::accept(v.downgrade(), Pick::Import, exported.clone(), cx);
            assert_eq!(lang(cx), Language::English);
            assert!(palette(cx).dark);
            assert_eq!(state(cx).settings.hotkeys.capture, "F9");
            assert!(state(cx).settings.launch_at_startup);
            assert_eq!(state(cx).settings.ai.model, "offline-fixture");
            assert_eq!(toast::contents(cx).0, t(cx, "toast.config_imported"));
            assert!(state(cx).history.entries().is_empty());
            assert!(!state(cx).system_integration);
            h.update(cx, |_, w, cx| {
                prior.update(cx, |old, cx| old.set_value("stale", w, cx))
            })
            .unwrap();
        });
        let weak = prior.downgrade();
        drop(prior);
        probe::until(cx, |cx| {
            v.read(cx)
                .inputs
                .get("gen.watermark")
                .is_some_and(|fresh| fresh.read(cx).value().as_ref() == "new value")
                && weak.upgrade().is_none()
        })
        .await;
        let copy = fs::read(mirror.join("pinpix-settings.json")).unwrap();
        assert_eq!(copy, fs::read(&local).unwrap());
        let saved: serde_json::Value = serde_json::from_slice(&copy).unwrap();
        assert_eq!(saved["watermark_text"], "new value");
        assert_eq!(saved["ai"]["model"], "offline-fixture");
    })
}

#[test]
fn provider_and_language_switch_retire_the_input_registry() {
    probe::run(async |cx| {
        cx.update(|cx| show(cx, 3));
        probe::until(cx, |cx| state(cx).panel.is_some()).await;
        let (h, v) = cx.update(|cx| {
            let h = state(cx).panel.unwrap();
            (h, probe::root::<Panel>(h, cx))
        });
        probe::until(cx, |cx| v.read(cx).inputs.contains_key("ai.model_name")).await;
        for switch_provider in [true, false] {
            let old = cx.update(|cx| {
                let panel = v.read(cx);
                assert!(
                    panel.inputs["ai.api_key"]
                        .read(cx)
                        .presentation()
                        .is_masked()
                );
                let field = panel.inputs["ai.model_name"].clone();
                h.update(cx, |_, w, cx| {
                    field.update(cx, |input, cx| input.focus(w, cx));
                })
                .unwrap();
                field
            });
            probe::tick(cx).await;
            let weak = old.downgrade();
            drop(old);
            cx.update(|cx| {
                if switch_provider {
                    change(cx, |s| s.add_profile("second"));
                } else {
                    edit(cx).settings.language = "en".into();
                    apply_settings(cx);
                }
            });
            probe::until(cx, |cx| {
                let view = v.read(cx);
                view.input_language == lang(cx)
                    && view.input_profile == state(cx).settings.active_ai_profile_id
                    && weak.upgrade().is_none()
            })
            .await;
        }
    });
}
