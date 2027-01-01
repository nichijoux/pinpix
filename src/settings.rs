use crate::{locale, storage};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct Provider {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
}

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Profile {
    pub id: String,
    pub name: String,
    #[serde(flatten)]
    pub config: Provider,
}

fn presets() -> Vec<Profile> {
    [
        (
            "openai-default",
            "OpenAI GPT-4o",
            "https://api.openai.com/v1",
            "gpt-4o-mini",
        ),
        (
            "ollama-local",
            "Ollama Local",
            "http://127.0.0.1:11434/v1",
            "qwen2.5vl:7b",
        ),
    ]
    .into_iter()
    .map(|(id, name, url, model)| Profile {
        id: id.into(),
        name: name.into(),
        config: Provider {
            base_url: url.into(),
            model: model.into(),
            ..Default::default()
        },
    })
    .collect()
}

// The settings file, registration slots and shortcut recorder all use
// this order. Keep field names and their defaults in one place.
macro_rules! hotkeys {
    ($($key:ident => $default:literal),+ $(,)?) => {
        #[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
        #[serde(default)]
        pub struct Hotkeys { $(pub $key: String,)+ }

        impl Default for Hotkeys {
            fn default() -> Self {Self { $($key: $default.into(),)+ }}
        }

        impl Hotkeys {
            pub fn entries(&self) -> [&str; 7] { [$(&self.$key,)+] }

            pub fn set(&mut self, index: usize, value: String) {
                if let Some(target) = [$(&mut self.$key,)+].into_iter().nth(index) {
                    *target = value;
                }
            }
        }
    };
}

hotkeys! {
    capture => "Ctrl+1",
    pin_clipboard => "Ctrl+2",
    restore_pin => "Ctrl+3",
    scroll => "Ctrl+Shift+L",
    record => "Ctrl+Shift+G",
    fullscreen => "Ctrl+Shift+S",
    delay_capture => "Ctrl+Shift+D",
}

// Deliberately no Debug implementation: a complete dump would contain secrets.
#[derive(Clone, Serialize, Deserialize)]
pub struct Settings {
    pub theme: String,
    pub language: String,
    pub launch_at_startup: bool,
    pub save_dir: PathBuf,
    pub default_format: String,
    pub jpeg_quality: i32,
    pub corner_radius: i32,
    pub shadow_size: i32,
    pub watermark_text: String,
    pub delay_seconds: i32,
    pub record_fps: i32,
    pub record_inputs: bool,
    pub auto_crop_scroll: bool,
    pub auto_check_updates: bool,
    pub ocr_engine: String,
    pub redact_keywords: String,
    pub sync_path: String,
    pub target_lang: String,
    pub hotkeys: Hotkeys,
    pub ai: Provider,
    pub ai_profiles: Vec<Profile>,
    pub active_ai_profile_id: String,
}
impl Settings {
    pub fn defaults(captures: PathBuf) -> Self {
        let profiles = presets();
        Self {
            theme: "system".into(),
            language: "auto".into(),
            launch_at_startup: false,
            save_dir: captures,
            default_format: "png".into(),
            jpeg_quality: 92,
            corner_radius: 0,
            shadow_size: 0,
            watermark_text: String::new(),
            delay_seconds: 3,
            record_fps: 15,
            record_inputs: true,
            auto_crop_scroll: true,
            auto_check_updates: true,
            ocr_engine: "system".into(),
            redact_keywords: String::new(),
            sync_path: String::new(),
            target_lang: "简体中文".into(),
            hotkeys: Hotkeys::default(),
            ai: profiles[0].config.clone(),
            active_ai_profile_id: profiles[0].id.clone(),
            ai_profiles: profiles,
        }
    }
    pub fn load(path: &Path, captures: PathBuf, home: Option<&Path>) -> Self {
        match Self::try_load(path, &captures, home) {
            Ok(s) => return s,
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                log::error!("settings unreadable: {:?}", e.kind())
            }
            _ => {}
        }
        Self::defaults(captures)
    }
    /// Interactive import must propagate errors instead of saving startup defaults.
    pub fn try_load(path: &Path, captures: &Path, home: Option<&Path>) -> io::Result<Self> {
        let (settings, recognized) = Self::read_document(&fs::read(path)?, captures, home)?;
        if !recognized {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "no PinPix settings found",
            ));
        }
        Ok(settings)
    }
    pub fn decode(data: &[u8], captures: &Path, home: Option<&Path>) -> serde_json::Result<Self> {
        Self::read_document(data, captures, home).map(|(settings, _)| settings)
    }
    fn read_document(
        data: &[u8],
        captures: &Path,
        home: Option<&Path>,
    ) -> serde_json::Result<(Self, bool)> {
        // Go decodes a partial document into the existing defaults. Structs
        // merge recursively, while the profile array replaces the whole list.
        use serde_json::Value;
        fn overlay(dst: &mut Value, v: Value) -> bool {
            match (dst, v) {
                (Value::Object(old), Value::Object(new)) => {
                    let mut found = false;
                    for (key, v) in new {
                        if let Some(target) = old.get_mut(&key.to_ascii_lowercase()) {
                            found |= overlay(target, v);
                        }
                    }
                    found
                }
                // encoding/json matches struct tags ignoring case and keeps
                // zero-value fields for null elements in a profile list.
                (Value::Array(profiles), Value::Array(list)) => {
                    for entry in list {
                        let mut profile =
                            serde_json::to_value(Profile::default()).expect("string fields");
                        overlay(&mut profile, entry);
                        profiles.push(profile);
                    }
                    true
                }
                (_, Value::Null) => false,
                (dst, v) => {
                    *dst = v;
                    true
                }
            }
        }
        let mut default = Self::defaults(captures.into());
        default.ai_profiles.clear();
        let mut value = serde_json::to_value(&default)?;
        let recognized = overlay(&mut value, Value::Object(serde_json::from_slice(data)?));
        let mut s: Self = serde_json::from_value(value)?;
        if home.is_some_and(|h| {
            let old = h.join("Pictures").join("PinPix");
            // Match the legacy lexical clean even when ".." refers to a
            // directory that no longer exists. Never inspect user exports.
            s.save_dir == old
                || (s.save_dir.is_absolute()
                    && old.is_absolute()
                    && std::path::absolute(&s.save_dir).is_ok_and(|p| p == old))
        }) {
            s.save_dir = default.save_dir;
        }
        if !(20..=100).contains(&s.jpeg_quality) {
            s.jpeg_quality = default.jpeg_quality
        }
        if !(1..=15).contains(&s.delay_seconds) {
            s.delay_seconds = default.delay_seconds
        }
        if !(5..=30).contains(&s.record_fps) {
            s.record_fps = default.record_fps
        }
        if s.default_format.trim().is_empty() {
            s.default_format = default.default_format
        }
        if s.target_lang.trim().is_empty() {
            s.target_lang = default.target_lang
        }
        if s.hotkeys.capture.trim().is_empty() {
            s.hotkeys = default.hotkeys
        }
        s.language = locale::normalize(&s.language).to_owned();
        s.repair();
        Ok((s, recognized))
    }
    pub fn repair(&mut self) {
        if self.ai_profiles.is_empty() {
            self.ai_profiles = presets();
            if [&self.ai.base_url, &self.ai.api_key, &self.ai.model]
                .iter()
                .any(|s| !s.trim().is_empty())
            {
                self.ai_profiles[0].config = self.ai.clone();
            }
        }
        // Reserve explicit IDs before assigning any missing ones. A duplicate
        // would silently select the first provider with the same ID.
        let mut ids = HashSet::with_capacity(self.ai_profiles.len());
        for p in &mut self.ai_profiles {
            if !ids.insert(p.id.clone()) {
                p.id.clear();
            }
        }
        let mut next = self.ai_profiles.len() + 1;
        for (idx, p) in self.ai_profiles.iter_mut().enumerate() {
            if p.id.trim().is_empty() {
                p.id = format!("ai-{}", idx + 1);
                while !ids.insert(p.id.clone()) {
                    p.id = format!("ai-{next}");
                    next += 1;
                }
            }
            if p.name.trim().is_empty() {
                p.name = format!("AI {}", idx + 1)
            }
        }
        let p = &self.ai_profiles[self.active_index()];
        self.active_ai_profile_id.clone_from(&p.id);
        if self.ai != p.config {
            self.ai = p.config.clone();
        }
    }
    pub fn active_index(&self) -> usize {
        self.ai_profiles
            .iter()
            .position(|p| p.id == self.active_ai_profile_id)
            .unwrap_or(0)
    }
    pub fn active(&self) -> &Profile {
        &self.ai_profiles[self.active_index()]
    }
    pub fn active_mut(&mut self) -> &mut Profile {
        let i = self.active_index();
        &mut self.ai_profiles[i]
    }
    pub fn labels(&self) -> Vec<String> {
        let mut labels: Vec<_> = self
            .ai_profiles
            .iter()
            .map(|p| p.name.trim().to_owned())
            .collect();
        // Ordinary short lists need only the result strings.
        if labels.len() <= 16
            && labels
                .iter()
                .enumerate()
                .all(|(i, name)| !labels[..i].contains(name))
        {
            return labels;
        }
        // Label strings stay in place while we index them. Explicit suffixes
        // such as "Work (2)" must also occupy their own slot.
        let mut used = HashMap::with_capacity(labels.len());
        for (profile, label) in self.ai_profiles.iter().zip(&mut labels) {
            while used.contains_key(label.as_str()) {
                let name = profile.name.trim();
                let suffix = used.get_mut(name).unwrap();
                *suffix += 1;
                *label = format!("{name} ({suffix})");
            }
            used.insert(label.as_str(), 1usize);
        }
        labels
    }
    pub fn add_profile(&mut self, name: &str) {
        let id = format!(
            "ai-{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
        );
        self.active_ai_profile_id = id.clone();
        self.ai_profiles.push(Profile {
            id,
            name: name.trim().into(),
            config: presets().remove(0).config,
        });
        self.repair();
    }
    pub fn delete_profile(&mut self, id: &str) -> bool {
        if self.ai_profiles.len() < 2 {
            return false;
        }
        let Some(i) = self.ai_profiles.iter().position(|p| p.id == id) else {
            return false;
        };
        self.ai_profiles.remove(i);
        self.repair();
        true
    }
    pub fn save(&mut self, path: &Path) -> io::Result<()> {
        self.repair();
        let data = serde_json::to_vec_pretty(self)?;
        storage::save(path, &data)?;
        let target = Path::new(self.sync_path.trim());
        if target != path && !target.as_os_str().is_empty() {
            let mirror = if target.is_dir() || target.extension().is_none() {
                target.join("pinpix-settings.json")
            } else {
                target.into()
            };
            storage::save(&mirror, &data).map_err(|e| {
                io::Error::new(
                    e.kind(),
                    format!("settings saved locally but sync failed: {e}"),
                )
            })?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wire_defaults_and_legacy_sync() {
        let settings = Settings::defaults("$CAPTURES".into());
        let reference: serde_json::Value =
            serde_json::from_str(include_str!("../testdata/behavior/default-settings.json"))
                .unwrap();
        assert_eq!(serde_json::to_value(settings).unwrap(), reference);
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("settings.json");
        let mut s = Settings::decode(
            include_bytes!("../testdata/behavior/legacy-settings.json"),
            d.path(),
            None,
        )
        .unwrap();
        assert_eq!(s.hotkeys.pin_clipboard, "Ctrl+2");
        assert_eq!(s.hotkeys.restore_pin, "");
        assert_eq!(s.language, "zh-CN");
        assert_eq!(s.ai_profiles[0].config.model, "fixture-vision");
        assert_eq!(s.ai_profiles[0].config.api_key, "synthetic-only");
        for mirror in ["mirror", "copy.json"] {
            let to = d.path().join(mirror);
            s.sync_path = to.to_string_lossy().into_owned();
            s.save(&path).unwrap();
            let mirror = if to.is_dir() {
                to.join("pinpix-settings.json")
            } else {
                to
            };
            assert_eq!(fs::read(mirror).unwrap(), fs::read(&path).unwrap());
            let loaded = Settings::load(&path, d.path().into(), None);
            assert_eq!(
                serde_json::to_value(&s).unwrap(),
                serde_json::to_value(loaded).unwrap()
            );
        }
        s.sync_path = path.join("blocked.json").display().to_string();
        s.record_fps = 7;
        assert!(
            s.save(&path)
                .unwrap_err()
                .to_string()
                .contains("saved locally")
        );
        assert_eq!(Settings::load(&path, d.path().into(), None).record_fps, 7);
    }
    #[test]
    fn repairs_limits_and_profiles() {
        let load = |s: &str| {
            Settings::decode(s.as_bytes(), Path::new("captures"), Some(Path::new("home"))).unwrap()
        };
        for (q, d, f, r) in [
            (19, 0, 4, (92, 3, 15)),
            (20, 1, 5, (20, 1, 5)),
            (100, 15, 30, (100, 15, 30)),
            (101, 16, 31, (92, 3, 15)),
            (57, 8, 7, (57, 8, 7)),
        ] {
            let s = load(&format!(
                r#"{{"jpeg_quality":{q},"delay_seconds":{d},"record_fps":{f}}}"#
            ));
            assert_eq!((s.jpeg_quality, s.delay_seconds, s.record_fps), r)
        }
        let s = load(
            r#"{"save_dir":"home/Pictures/PinPix","hotkeys":{"capture":" ","pin_clipboard":"F6"},"target_lang":" ","default_format":" "}"#,
        );
        assert_eq!(s.save_dir, Path::new("captures"));
        assert_eq!(s.hotkeys.pin_clipboard, "Ctrl+2");
        assert_eq!(
            (s.target_lang.as_str(), s.default_format.as_str()),
            ("简体中文", "png")
        );
        let mut s = load(
            r#"{"save_dir":"custom","ai":{"model":"stale"},"active_ai_profile_id":"missing","ai_profiles":[{"id":" ","name":"","model":"first"},{"id":"b","name":"Same","model":"second"},{"id":"c","name":" Same ","model":"third"}]}"#,
        );
        assert_eq!(s.save_dir, Path::new("custom"));
        assert_eq!(s.labels(), ["AI 1", "Same", "Same (2)"]);
        assert_eq!(s.active_ai_profile_id, "ai-1");
        s.active_ai_profile_id = "c".into();
        s.active_mut().config.model = "edited".into();
        assert!(s.delete_profile("b"));
        assert_eq!(s.ai.model, "edited");
        assert!(s.delete_profile("c"));
        assert_eq!(s.ai.model, "first");
        assert!(!s.delete_profile("ai-1"));
        s.add_profile("named");
        assert_eq!(s.active_mut().name, "named");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad");
        for raw in ["!", "{\"record_fps\":\"bad\",\"theme\":\"dark\"}"] {
            fs::write(&path, raw).unwrap();
            assert_eq!(
                Settings::load(&path, dir.path().into(), None).theme,
                "system"
            );
        }
    }
}
