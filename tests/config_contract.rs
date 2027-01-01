use pinpix::settings::Settings;
use serde_json::{Value, json};
use std::{fs, path::Path};

fn load(raw: Value) -> Settings {
    Settings::decode(
        &serde_json::to_vec(&raw).unwrap(),
        Path::new("captures"),
        Some(Path::new(r"C:\User")),
    )
    .unwrap()
}

#[test]
fn unknown_fields_empty_bindings_and_legacy_path_lexical_relocation() {
    for (path, want) in [
        (r"C:\User\Pictures\PinPix", "captures"),
        (r"C:\User\temporary\..\Pictures\PinPix", "captures"),
        (
            r"C:\User\Pictures\PinPix\MyFiles",
            r"C:\User\Pictures\PinPix\MyFiles",
        ),
        ("", ""),
        ("custom", "custom"),
    ] {
        let s = load(
            json!({"save_dir":path,"update_repo":"no/repo","language":"en","default_format":"future","target_lang":"日本語",
            "hotkeys":{"capture":"F1","pin_clipboard":""}}),
        );
        assert_eq!(s.save_dir, Path::new(want));
        assert_eq!(s.language, "en");
        assert_eq!(s.default_format, "future");
        assert_eq!(s.target_lang, "日本語");
        assert_eq!(s.hotkeys.capture, "F1");
        assert!(s.hotkeys.pin_clipboard.is_empty());
        assert_eq!(s.hotkeys.restore_pin, "Ctrl+3");
    }
    let loaded = load(
        json!({"THEME":"dark","HOTKEYS":{"CAPTURE":"F7","PIN_CLIPBOARD":null},"AI_PROFILES":[null,{"ID":"second","MODEL":"local","API_KEY":null}],"ACTIVE_AI_PROFILE_ID":"second"}),
    );
    assert_eq!(loaded.ai_profiles[0].id, "ai-1");
    assert_eq!(loaded.theme, "dark");
    assert_eq!(loaded.ai.model, "local");
    assert!(loaded.ai.api_key.is_empty());
    assert_eq!(loaded.hotkeys.capture, "F7");
    assert_eq!(loaded.hotkeys.pin_clipboard, "Ctrl+2");
}

#[test]
fn labels_skip_taken_suffixes_and_preserve_nested_names() {
    let mut s = Settings::defaults(Default::default());
    let names = ["Work", "Work (2)", " Work ", "Work (2)", "Work (4)", "Work"];
    s.ai_profiles = names
        .into_iter()
        .map(|name| pinpix::settings::Profile {
            name: name.into(),
            ..Default::default()
        })
        .collect();
    assert_eq!(
        s.labels(),
        [
            "Work",
            "Work (2)",
            "Work (3)",
            "Work (2) (2)",
            "Work (4)",
            "Work (5)"
        ]
    );
    s.ai_profiles = vec![s.ai_profiles[0].clone(); 1024];
    let labels = s.labels();
    assert_eq!(labels.last().unwrap(), "Work (1024)");
    assert_eq!(
        labels
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        1024
    );
}

#[test]
fn imports_keep_profile_ids_unique_and_stable() {
    let mut s = load(json!({
        "active_ai_profile_id":"ai-1",
        "ai_profiles":[{},{"id":"ai-1","model":"first"},{"id":"ai-1","model":"second"},{"id":"ai-5"}]
    }));
    assert_eq!(s.ai.model, "first");
    let ids: Vec<_> = s.ai_profiles.iter().map(|p| p.id.clone()).collect();
    assert_eq!(
        ids.iter().collect::<std::collections::HashSet<_>>().len(),
        4
    );
    s.active_ai_profile_id = ids[2].clone();
    s.repair();
    assert_eq!(s.ai.model, "second");
    assert!(s.ai_profiles.iter().map(|p| &p.id).eq(&ids));
}

#[test]
fn bad_document_fully_resets_while_synced_profiles_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("settings.json");
    let defaults = serde_json::to_value(Settings::defaults("captures".into())).unwrap();
    for data in [
        "null",
        "[]",
        r#"{"language":"en","#,
        r#"{"target_lang":"English","record_fps":"bad"}"#,
        r#"{"theme":"dark","ai_profiles":[{"id":false}]}"#,
    ] {
        fs::write(&p, data).unwrap();
        assert!(Settings::try_load(&p, dir.path(), None).is_err(), "{data}");
        assert_eq!(
            serde_json::to_value(Settings::load(&p, "captures".into(), None)).unwrap(),
            defaults
        );
    }
    let mut s = load(
        json!({"ai":{"model":"old"},"ai_profiles":[{"id":"a","name":"A","model":"first"},{"id":"b","name":"B","model":"second"}],"active_ai_profile_id":"b"}),
    );
    let dotted = dir.path().join("backups.v1");
    fs::create_dir(&dotted).unwrap();
    s.sync_path = dotted.display().to_string();
    s.active_mut().config.model = "edited".into();
    s.save(&p).unwrap();
    let copy = fs::read(dotted.join("pinpix-settings.json")).unwrap();
    assert_eq!(copy, fs::read(&p).unwrap());
    let doc: Value = serde_json::from_slice(&copy).unwrap();
    assert_eq!(doc.as_object().unwrap().len(), 22);
    assert_eq!(doc["ai"]["model"], "edited");
    assert_eq!(doc["ai_profiles"][1]["model"], "edited");
    assert_eq!(doc["hotkeys"].as_object().unwrap().len(), 7);
    let mut again = Settings::load(&p, "captures".into(), None);
    assert!(!again.delete_profile("missing"));
    assert!(again.delete_profile("b"));
    assert_eq!(again.active_ai_profile_id, "a");
    assert_eq!(again.ai.model, "first");
    assert!(!again.delete_profile("a"));
}
