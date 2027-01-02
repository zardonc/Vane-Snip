use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locale {
    Chinese,
    English,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LocalePreference {
    Chinese,
    English,
    #[default]
    System,
}

impl LocalePreference {
    pub fn resolve(self, system: &str) -> Locale {
        match self {
            Self::Chinese => Locale::Chinese,
            Self::English => Locale::English,
            Self::System if system.to_ascii_lowercase().starts_with("zh") => Locale::Chinese,
            Self::System => Locale::English,
        }
    }
}

pub struct Catalog {
    english: BTreeMap<String, String>,
    chinese: BTreeMap<String, String>,
}

impl Catalog {
    pub fn global() -> &'static Self {
        static CATALOG: std::sync::OnceLock<Catalog> = std::sync::OnceLock::new();
        CATALOG.get_or_init(Self::bundled)
    }
    pub fn language_name<'a>(&'a self, locale: Locale, code: &'a str) -> &'a str {
        let lower = code.trim().to_ascii_lowercase();
        let key = if lower == "auto" {
            "language_auto"
        } else if lower == "zh"
            || lower.starts_with("zh-hans")
            || lower == "zh-sg"
            || lower == "zh-cn"
        {
            "language_zh-CN"
        } else if lower.starts_with("zh-hant")
            || lower == "zh-hk"
            || lower == "zh-mo"
            || lower == "zh-tw"
        {
            "language_zh-TW"
        } else {
            match lower.split('-').next().unwrap_or(&lower) {
                "en" => "language_en",
                "ja" => "language_ja",
                "ko" => "language_ko",
                "fr" => "language_fr",
                "de" => "language_de",
                "es" => "language_es",
                "ru" => "language_ru",
                _ => return code,
            }
        };
        self.text(locale, key)
    }
    /// Format configuration failures without exposing internal SQLite/OS messages.
    pub fn configuration_error(&self, locale: Locale, detail: &str) -> String {
        if let Some((key, _)) = self
            .english
            .iter()
            .find(|(_, value)| value.as_str() == detail)
        {
            return self.text(locale, key).into();
        }
        if self.chinese.values().any(|value| value == detail) {
            return detail.into();
        }
        let key = format!("service_{detail}");
        if self.english.contains_key(&key) {
            return self.text(locale, &key).into();
        }
        self.text(locale, "models_configuration_failed").into()
    }

    pub fn shortcut_label(&self, locale: Locale, action: crate::hotkeys::ShortcutAction) -> &str {
        use crate::hotkeys::ShortcutAction::*;
        let key = match action {
            Region => "key_region",
            Fullscreen => "key_fullscreen",
            Window => "key_window",
            Translate => "key_translate",
            Settings => "settings",
            CaptureRecognize => "key_capture_recognize",
            Copy => "copy",
            Save => "save",
            Recognize => "recognize",
            Edit => "annotate",
            Cancel => "cancel",
        };
        self.text(locale, key)
    }
    /// Format operation feedback at the presentation boundary using the active locale.
    pub fn error(&self, locale: Locale, error: &anyhow::Error) -> String {
        use crate::feedback::Feedback;
        match error.downcast_ref::<Feedback>() {
            Some(Feedback::UnsupportedKey) => self.text(locale, "error_supported_key").into(),
            Some(Feedback::GlobalModifiers) => self.text(locale, "error_global_modifiers").into(),
            Some(Feedback::AbsoluteSaveDirectory) => {
                self.text(locale, "error_absolute_directory").into()
            }
            Some(Feedback::ClipboardBusy) => self.text(locale, "error_clipboard_busy").into(),
            Some(Feedback::UnsupportedImageExtension) => {
                self.text(locale, "error_image_extension").into()
            }
            Some(Feedback::DuplicateKey { key, action }) => self
                .text(locale, "error_duplicate_key")
                .replace("{key}", key)
                .replace("{action}", self.shortcut_label(locale, *action)),
            Some(Feedback::UnavailableKey { key, details }) => format!(
                "{}\n{}: {details}",
                self.text(locale, "error_unavailable_key")
                    .replace("{key}", key),
                self.text(locale, "error_details")
            ),
            None => error.to_string(),
        }
    }
    pub fn from_json(english: &str, chinese: &str) -> Result<Self, serde_json::Error> {
        Ok(Self {
            english: serde_json::from_str(english)?,
            chinese: serde_json::from_str(chinese)?,
        })
    }
    pub fn bundled() -> Self {
        Self::from_json(
            include_str!("../locales/en.json"),
            include_str!("../locales/zh-CN.json"),
        )
        .expect("bundled locale resources must be valid JSON")
    }
    pub fn text<'a>(&'a self, locale: Locale, key: &'a str) -> &'a str {
        let selected = match locale {
            Locale::Chinese => &self.chinese,
            Locale::English => &self.english,
        };
        selected
            .get(key)
            .or_else(|| self.english.get(key))
            .map(String::as_str)
            .unwrap_or(key)
    }
}
