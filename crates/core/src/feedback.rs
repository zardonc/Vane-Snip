//! Expected user-correctable failures retain context until the UI selects a locale.
use crate::hotkeys::ShortcutAction;

#[derive(Clone, Debug)]
pub enum Feedback {
    UnsupportedKey,
    GlobalModifiers,
    DuplicateKey { key: String, action: ShortcutAction },
    UnavailableKey { key: String, details: String },
    AbsoluteSaveDirectory,
    ClipboardBusy,
    UnsupportedImageExtension,
}
impl std::fmt::Display for Feedback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for Feedback {}
