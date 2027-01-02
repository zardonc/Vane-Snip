//! The persistent settings facade. Images and session data never enter this store.
use crate::feedback::Feedback;
use crate::hotkeys::{HotkeyRegistration, HotkeyRegistry};
use crate::{
    capture_service::FullscreenScope,
    config::SettingsDatabase,
    hotkeys::{Shortcut, ShortcutAction},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FullscreenOutput {
    #[default]
    Menu,
    Copy,
    Save,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TranslationChannel {
    #[default]
    Google,
    Microsoft,
    Model,
    DeepLFree,
    DeepLPro,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScreenshotTranslationMode {
    #[default]
    Ocr,
    Vision,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TranslationSettings {
    pub channel: TranslationChannel,
    pub source: String,
    pub target: String,
    pub alternate_target: String,
    pub screenshot_mode: ScreenshotTranslationMode,
}
impl Default for TranslationSettings {
    fn default() -> Self {
        Self {
            channel: TranslationChannel::Google,
            source: "auto".into(),
            target: "zh-CN".into(),
            alternate_target: "en".into(),
            screenshot_mode: ScreenshotTranslationMode::Ocr,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binding {
    pub action: ShortcutAction,
    pub shortcut: Option<Shortcut>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ApplicationSettings {
    pub fullscreen_scope: FullscreenScope,
    pub fullscreen_output: FullscreenOutput,
    pub save_directory: Option<std::path::PathBuf>,
    pub bindings: Vec<Binding>,
    pub translation: TranslationSettings,
    pub recognition: crate::recognition::RecognitionSettings,
}
impl ApplicationSettings {
    pub fn binding(&self, action: ShortcutAction) -> Option<Shortcut> {
        if let Some(binding) = self.bindings.iter().find(|b| b.action == action) {
            return binding.shortcut.clone();
        }
        let default = action.default_binding()?;
        // A changed fallback must never steal an explicitly saved binding.
        // Global registrations and local overlay actions are separate scopes.
        if self.bindings.iter().any(|binding| {
            binding.action.is_global() == action.is_global()
                && binding.shortcut.as_ref() == Some(&default)
        }) {
            return None;
        }
        Some(default)
    }
    pub fn set_binding(&mut self, action: ShortcutAction, shortcut: Option<Shortcut>) {
        self.bindings.retain(|binding| binding.action != action);
        self.bindings.push(Binding { action, shortcut });
    }
}
pub struct SettingsService {
    database: SettingsDatabase,
    current: ApplicationSettings,
}
impl SettingsService {
    pub fn new(database: SettingsDatabase) -> anyhow::Result<Self> {
        let current = database.load_application()?;
        Ok(Self { database, current })
    }
    pub fn current(&self) -> &ApplicationSettings {
        &self.current
    }
    pub fn database(&self) -> &SettingsDatabase {
        &self.database
    }
    pub fn save_translation(&mut self, translation: TranslationSettings) -> anyhow::Result<()> {
        anyhow::ensure!(
            crate::translation::valid_language(&translation.source, true)
                && crate::translation::valid_language(&translation.target, false)
                && crate::translation::valid_language(&translation.alternate_target, false),
            "Invalid translation language"
        );
        let mut next = self.database.load_application()?;
        next.translation = translation;
        self.database.save_application(&next)?;
        self.current = next;
        Ok(())
    }
    pub fn save_recognition(
        &mut self,
        recognition: crate::recognition::RecognitionSettings,
    ) -> anyhow::Result<()> {
        recognition.validate()?;
        let mut next = self.database.load_application()?;
        next.recognition = recognition;
        self.database.save_application(&next)?;
        self.current = next;
        Ok(())
    }
    pub fn save_directory(&mut self, directory: std::path::PathBuf) -> anyhow::Result<()> {
        if !directory.is_absolute() {
            return Err(Feedback::AbsoluteSaveDirectory.into());
        }
        let mut next = self.database.load_application()?;
        next.save_directory = Some(directory);
        self.database.save_application(&next)?;
        self.current = next;
        Ok(())
    }
    pub fn change_binding(
        &mut self,
        registry: &mut HotkeyRegistry<impl HotkeyRegistration>,
        action: ShortcutAction,
        key: Option<Shortcut>,
    ) -> anyhow::Result<()> {
        self.current = self.database.load_application()?;
        let key = key
            .map(|key| Shortcut::record(&key.key, key.modifiers, action))
            .transpose()?;
        if let Some(key) = &key {
            Shortcut::record(&key.key, key.modifiers, action)?;
            let actions = if action.is_global() {
                ShortcutAction::GLOBAL.as_slice()
            } else {
                ShortcutAction::LOCAL.as_slice()
            };
            if let Some(other) = actions.iter().find(|other| {
                **other != action && self.current.binding(**other).as_ref() == Some(key)
            }) {
                return Err(Feedback::DuplicateKey {
                    key: key.to_string(),
                    action: *other,
                }
                .into());
            }
        }
        let mut next = self.current.clone();
        next.set_binding(action, key.clone());
        if action.is_global() {
            if let Err(error) =
                registry.replace(action, key, || self.database.save_application(&next))
            {
                self.database.save_application(&self.current)?;
                return Err(error);
            }
        } else {
            self.database.save_application(&next)?;
        }
        self.current = next;
        Ok(())
    }
    pub fn save_capture(
        &mut self,
        scope: FullscreenScope,
        output: FullscreenOutput,
    ) -> anyhow::Result<()> {
        let mut next = self.database.load_application()?;
        next.fullscreen_scope = scope;
        next.fullscreen_output = output;
        self.database.save_application(&next)?;
        self.current = next;
        Ok(())
    }
}
