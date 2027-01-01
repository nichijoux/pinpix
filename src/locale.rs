use std::{collections::BTreeMap, fmt::Write, sync::LazyLock};
use windows::Win32::Globalization::{GetUserDefaultLocaleName, GetUserDefaultUILanguage};
use windows_registry::CURRENT_USER;

static CATALOG: LazyLock<BTreeMap<String, [String; 2]>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../resources/strings.json")).expect("embedded catalog")
});

pub fn normalize(value: &str) -> &'static str {
    let value = value.trim().to_ascii_lowercase();
    match value.as_str() {
        "auto" | "system" | "" => "auto",
        v if v.starts_with("zh") => "zh-CN",
        _ => "en",
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Language {
    Chinese,
    English,
}

impl Language {
    pub fn resolve(setting: &str) -> Self {
        let pref = normalize(setting);
        if pref != "auto" {
            return Self::from_code(pref);
        }
        if let Ok(lang) = CURRENT_USER
            .open(r"Software\PinPix")
            .and_then(|k| k.get_string("InstallerLocale"))
            && normalize(&lang) != "auto"
        {
            return Self::from_code(&lang);
        }
        let id = unsafe { GetUserDefaultUILanguage() };
        if id != 0 {
            return if id & 0x3ff == 4 {
                Self::Chinese
            } else {
                Self::English
            };
        }
        let mut buf = [0; 85];
        let n = unsafe { GetUserDefaultLocaleName(&mut buf) }.max(0) as usize;
        Self::from_code(&String::from_utf16_lossy(&buf[..n]))
    }
    pub fn from_code(code: &str) -> Self {
        if normalize(code) == "zh-CN" {
            Self::Chinese
        } else {
            Self::English
        }
    }
    pub fn code(self) -> &'static str {
        self.pick("zh-CN", "en")
    }
    pub fn pick<'a>(self, zh: &'a str, en: &'a str) -> &'a str {
        if self == Self::Chinese { zh } else { en }
    }
    /// Static keys can flow straight into GPUI's shared strings.
    pub fn text(self, key: &str) -> &str {
        CATALOG
            .get(key)
            .map(|pair| self.pick(&pair[0], &pair[1]))
            .unwrap_or(key)
    }
    pub fn t(self, key: &str) -> String {
        self.text(key).to_owned()
    }
    pub fn format(self, key: &str, args: &[&dyn std::fmt::Display]) -> String {
        let mut rest = self.text(key);
        let mut result = String::with_capacity(rest.len());
        for arg in args {
            let Some(i) = rest.find('%') else { break };
            result.push_str(&rest[..i]);
            rest = &rest[i..];
            let Some(fmt) = ["%s", "%d", "%.1f", "%.0f"]
                .into_iter()
                .find(|s| rest.starts_with(s))
            else {
                break;
            };
            let _ = match fmt {
                "%.1f" => write!(result, "{arg:.1}"),
                "%.0f" => write!(result, "{arg:.0}"),
                _ => write!(result, "{arg}"),
            };
            rest = &rest[fmt.len()..];
        }
        result.push_str(rest);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_catalog_and_printf() {
        let expected: BTreeMap<String, [String; 2]> =
            serde_json::from_str(include_str!("../testdata/behavior/catalog.json")).unwrap();
        assert_eq!(*CATALOG, expected);
        assert_eq!(expected.len(), 315);
        assert_eq!(Language::English.t("other"), "other");
        assert_eq!(
            Language::Chinese.format("record.frames_meta", &[&32, &54, &15, &1.75, &26]),
            "32×54 · 15 FPS · 1.8s (26 帧)"
        );
        for (s, t) in [
            ("zh-Hant", "zh-CN"),
            ("eN-us", "en"),
            ("", "auto"),
            ("SYStem", "auto"),
            ("fr", "en"),
        ] {
            assert_eq!(normalize(s), t)
        }
    }
}
