//! Global and in-capture key bindings, independent of the host's keyboard API.
use crate::feedback::Feedback;
use serde::{Deserialize, Serialize};
use std::fmt;

pub trait HotkeyRegistration {
    fn register(&mut self, shortcut: &Shortcut) -> anyhow::Result<()>;
    fn unregister(&mut self, shortcut: &Shortcut) -> anyhow::Result<()>;
}
pub struct HotkeyRegistry<R: HotkeyRegistration> {
    adapter: R,
    active: Vec<(ShortcutAction, Shortcut)>,
}
impl<R: HotkeyRegistration> HotkeyRegistry<R> {
    pub fn new(adapter: R) -> Self {
        Self {
            adapter,
            active: Vec::new(),
        }
    }
    pub fn active(&self, action: ShortcutAction) -> Option<&Shortcut> {
        self.active
            .iter()
            .find(|(a, _)| *a == action)
            .map(|(_, key)| key)
    }
    pub fn bindings(&self) -> &[(ShortcutAction, Shortcut)] {
        &self.active
    }
    pub fn register_initial(
        &mut self,
        action: ShortcutAction,
        key: Shortcut,
    ) -> anyhow::Result<()> {
        self.replace(action, Some(key), || Ok(()))
    }
    pub fn change(&mut self, action: ShortcutAction, key: Option<Shortcut>) -> anyhow::Result<()> {
        self.replace(action, key, || Ok(()))
    }
    /// Keep the old OS registration alive until persistence has succeeded.
    pub fn replace(
        &mut self,
        action: ShortcutAction,
        key: Option<Shortcut>,
        persist: impl FnOnce() -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        if let Some(key) = &key {
            Shortcut::record(&key.key, key.modifiers, action)?;
            if let Some((other, _)) = self
                .active
                .iter()
                .find(|(other, active)| *other != action && active == key)
            {
                return Err(Feedback::DuplicateKey {
                    key: key.to_string(),
                    action: *other,
                }
                .into());
            }
        }
        let previous = self.active(action).cloned();
        if previous == key {
            return persist();
        }
        if let Some(key) = &key {
            self.adapter
                .register(key)
                .map_err(|error| Feedback::UnavailableKey {
                    key: key.to_string(),
                    details: error.to_string(),
                })?;
        }
        if let Err(error) = persist() {
            if let Some(key) = &key {
                self.adapter.unregister(key)?;
            }
            return Err(error);
        }
        if let Some(previous) = &previous
            && let Err(error) = self.adapter.unregister(previous)
        {
            if let Some(key) = &key {
                self.adapter.unregister(key)?;
            }
            return Err(error);
        }
        self.active.retain(|(a, _)| *a != action);
        if let Some(key) = key {
            self.active.push((action, key));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyModifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortcut {
    pub modifiers: KeyModifiers,
    pub key: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShortcutAction {
    Region,
    Fullscreen,
    Window,
    Translate,
    Settings,
    CaptureRecognize,
    Copy,
    Save,
    Recognize,
    Edit,
    Cancel,
}
impl ShortcutAction {
    pub const GLOBAL: [Self; 6] = [
        Self::Region,
        Self::Fullscreen,
        Self::Window,
        Self::Translate,
        Self::Settings,
        Self::CaptureRecognize,
    ];
    pub const LOCAL: [Self; 5] = [
        Self::Copy,
        Self::Save,
        Self::Recognize,
        Self::Edit,
        Self::Cancel,
    ];
    pub fn is_global(self) -> bool {
        Self::GLOBAL.contains(&self)
    }
    pub fn default_binding(self) -> Option<Shortcut> {
        let (key, ctrl, shift) = match self {
            Self::Region => ("A", true, true),
            Self::Fullscreen => ("F", true, true),
            Self::Window => ("W", true, true),
            Self::Translate => ("T", true, true),
            Self::Settings | Self::CaptureRecognize => return None,
            Self::Copy => ("Enter", false, false),
            Self::Save => ("S", true, false),
            Self::Recognize => ("R", true, false),
            Self::Edit => ("E", false, false),
            Self::Cancel => ("Escape", false, false),
        };
        Some(Shortcut {
            key: key.into(),
            modifiers: KeyModifiers {
                ctrl,
                shift,
                ..Default::default()
            },
        })
    }
}
impl Shortcut {
    pub fn record(
        key: &str,
        modifiers: KeyModifiers,
        action: ShortcutAction,
    ) -> anyhow::Result<Self> {
        let lower = key.trim().to_ascii_lowercase();
        let canonical = match lower.as_str() {
            "printscreen" | "print-screen" | "snapshot" => "PrintScreen".into(),
            "space" | " " => "Space".into(),
            "tab" => "Tab".into(),
            "enter" | "return" => "Enter".into(),
            "escape" | "esc" => "Escape".into(),
            "backspace" => "Backspace".into(),
            "delete" => "Delete".into(),
            "insert" => "Insert".into(),
            "home" => "Home".into(),
            "end" => "End".into(),
            "pageup" => "PageUp".into(),
            "pagedown" => "PageDown".into(),
            "up" | "arrowup" => "ArrowUp".into(),
            "down" | "arrowdown" => "ArrowDown".into(),
            "left" | "arrowleft" => "ArrowLeft".into(),
            "right" | "arrowright" => "ArrowRight".into(),
            _ if lower.len() == 1 && lower.as_bytes()[0].is_ascii_alphanumeric() => {
                lower.to_ascii_uppercase()
            }
            _ if lower.starts_with('f')
                && lower[1..]
                    .parse::<u8>()
                    .is_ok_and(|n| (1..=12).contains(&n) && lower == format!("f{n}")) =>
            {
                lower.to_ascii_uppercase()
            }
            _ => return Err(Feedback::UnsupportedKey.into()),
        };
        let single =
            canonical == "PrintScreen" || canonical.starts_with('F') && canonical.len() > 1;
        if action.is_global() && !(modifiers.ctrl || modifiers.alt || modifiers.win || single) {
            return Err(Feedback::GlobalModifiers.into());
        }
        Ok(Self {
            key: canonical,
            modifiers,
        })
    }
}
impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (active, name) in [
            (self.modifiers.ctrl, "Ctrl"),
            (self.modifiers.alt, "Alt"),
            (self.modifiers.shift, "Shift"),
            (self.modifiers.win, "Win"),
        ] {
            if active {
                write!(f, "{name} + ")?;
            }
        }
        write!(f, "{}", self.key)
    }
}
