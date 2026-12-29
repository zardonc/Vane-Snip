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
