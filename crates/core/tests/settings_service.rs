use vane_core::hotkeys::{HotkeyRegistration, HotkeyRegistry};
use vane_core::hotkeys::{KeyModifiers, Shortcut, ShortcutAction};
use vane_core::{
    capture_service::FullscreenScope,
    config::SettingsDatabase,
    settings::{FullscreenOutput, SettingsService},
};
#[derive(Default)]
struct SystemKeys;

#[test]
fn translation_preferences_survive_reopening_settings() {
    use vane_core::settings::{ScreenshotTranslationMode, TranslationChannel, TranslationSettings};
    let root = tempfile::tempdir().unwrap();
    let mut service = SettingsService::new(SettingsDatabase::open(root.path()).unwrap()).unwrap();
    let settings = TranslationSettings {
        channel: TranslationChannel::DeepLPro,
        source: "auto".into(),
        target: "ja".into(),
        alternate_target: "de".into(),
        screenshot_mode: ScreenshotTranslationMode::Vision,
    };
    service.save_translation(settings.clone()).unwrap();
    drop(service);
    assert_eq!(
        SettingsService::new(SettingsDatabase::open(root.path()).unwrap())
            .unwrap()
            .current()
            .translation,
        settings
    );
}
impl HotkeyRegistration for SystemKeys {
    fn register(&mut self, _: &Shortcut) -> anyhow::Result<()> {
        Ok(())
    }
    fn unregister(&mut self, _: &Shortcut) -> anyhow::Result<()> {
        Ok(())
    }
}

#[derive(Clone)]
struct OccupiedKeys(std::sync::Arc<std::sync::Mutex<Vec<String>>>);
impl HotkeyRegistration for OccupiedKeys {
    fn register(&mut self, key: &Shortcut) -> anyhow::Result<()> {
        let mut keys = self.0.lock().unwrap();
        anyhow::ensure!(
            !keys.contains(&key.to_string()),
            "ERROR_HOTKEY_ALREADY_REGISTERED"
        );
        keys.push(key.to_string());
        Ok(())
    }
    fn unregister(&mut self, key: &Shortcut) -> anyhow::Result<()> {
        self.0
            .lock()
            .unwrap()
            .retain(|active| active != &key.to_string());
        Ok(())
    }
}
#[test]
fn operating_system_conflict_preserves_live_and_persisted_binding() {
    let root = tempfile::tempdir().unwrap();
    let mut settings = SettingsService::new(SettingsDatabase::open(root.path()).unwrap()).unwrap();
    let occupied = std::sync::Arc::new(std::sync::Mutex::new(vec!["F12".to_string()]));
    let mut registry = HotkeyRegistry::new(OccupiedKeys(occupied.clone()));
    let original = settings.current().binding(ShortcutAction::Region).unwrap();
    registry
        .register_initial(ShortcutAction::Region, original.clone())
        .unwrap();
    let conflict =
        Shortcut::record("F12", KeyModifiers::default(), ShortcutAction::Region).unwrap();
    let error = settings
        .change_binding(&mut registry, ShortcutAction::Region, Some(conflict))
        .unwrap_err();
    let catalog = vane_core::i18n::Catalog::bundled();
    assert_eq!(
        catalog.error(vane_core::i18n::Locale::Chinese, &error),
        "无法注册 F12，Windows 或其他应用可能正在使用此快捷键。\n系统详情: ERROR_HOTKEY_ALREADY_REGISTERED"
    );
    assert_eq!(
        catalog.error(vane_core::i18n::Locale::English, &error),
        "F12 could not be registered. Windows or another application may be using it.\nSystem details: ERROR_HOTKEY_ALREADY_REGISTERED"
    );
    assert_eq!(registry.active(ShortcutAction::Region), Some(&original));
    assert!(occupied.lock().unwrap().contains(&original.to_string()));
    drop(settings);
    assert_eq!(
        SettingsService::new(SettingsDatabase::open(root.path()).unwrap())
            .unwrap()
            .current()
            .binding(ShortcutAction::Region),
        Some(original)
    );
}
#[test]
fn persistence_failure_retains_original_os_registration_and_removes_staged_replacement() {
    let keys = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut registry = HotkeyRegistry::new(OccupiedKeys(keys.clone()));
    let original = ShortcutAction::Region.default_binding().unwrap();
    registry
        .register_initial(ShortcutAction::Region, original.clone())
        .unwrap();
    let next = Shortcut::record("F11", KeyModifiers::default(), ShortcutAction::Region).unwrap();
    assert!(
        registry
            .replace(ShortcutAction::Region, Some(next), || anyhow::bail!(
                "SQLite is read-only"
            ))
            .is_err()
    );
    assert_eq!(*keys.lock().unwrap(), vec![original.to_string()]);
    assert_eq!(registry.active(ShortcutAction::Region), Some(&original));
}
#[test]
fn locked_sqlite_rejects_binding_change_without_releasing_the_live_original() {
    let root = tempfile::tempdir().unwrap();
    let mut settings = SettingsService::new(SettingsDatabase::open(root.path()).unwrap()).unwrap();
    let keys = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut registry = HotkeyRegistry::new(OccupiedKeys(keys.clone()));
    let original = ShortcutAction::Region.default_binding().unwrap();
    registry
        .register_initial(ShortcutAction::Region, original.clone())
        .unwrap();
    let locked = rusqlite::Connection::open(root.path().join("settings.sqlite3")).unwrap();
    locked.execute_batch("BEGIN IMMEDIATE").unwrap();
    let replacement =
        Shortcut::record("F10", KeyModifiers::default(), ShortcutAction::Region).unwrap();
    assert!(
        settings
            .change_binding(&mut registry, ShortcutAction::Region, Some(replacement))
            .is_err()
    );
    assert_eq!(*keys.lock().unwrap(), vec![original.to_string()]);
    assert_eq!(
        settings.current().binding(ShortcutAction::Region),
        Some(original.clone())
    );
    drop(locked);
    drop(settings);
    assert_eq!(
        SettingsService::new(SettingsDatabase::open(root.path()).unwrap())
            .unwrap()
            .current()
            .binding(ShortcutAction::Region),
        Some(original)
    );
}
#[test]
fn cleared_bindings_and_restored_defaults_survive_sqlite_reopening() {
    let root = tempfile::tempdir().unwrap();
    let mut settings = SettingsService::new(SettingsDatabase::open(root.path()).unwrap()).unwrap();
    let mut registry = HotkeyRegistry::new(SystemKeys);
    settings
        .change_binding(&mut registry, ShortcutAction::Region, None)
        .unwrap();
    settings
        .change_binding(&mut registry, ShortcutAction::Recognize, None)
        .unwrap();
    drop(settings);
    let mut settings = SettingsService::new(SettingsDatabase::open(root.path()).unwrap()).unwrap();
    assert_eq!(settings.current().binding(ShortcutAction::Region), None);
    assert_eq!(settings.current().binding(ShortcutAction::Recognize), None);
    settings
        .change_binding(
            &mut registry,
            ShortcutAction::Region,
            ShortcutAction::Region.default_binding(),
        )
        .unwrap();
    drop(settings);
    assert_eq!(
        SettingsService::new(SettingsDatabase::open(root.path()).unwrap())
            .unwrap()
            .current()
            .binding(ShortcutAction::Region),
        ShortcutAction::Region.default_binding()
    );
}

#[test]
fn schema_one_preferences_migrate_without_losing_language_or_theme() {
    let root = tempfile::tempdir().unwrap();
    let connection = rusqlite::Connection::open(root.path().join("settings.sqlite3")).unwrap();
    connection.execute_batch("CREATE TABLE preferences (id INTEGER PRIMARY KEY CHECK(id = 1), value TEXT NOT NULL); INSERT INTO preferences VALUES (1,'{\"theme\":\"Dark\",\"language\":\"English\"}'); PRAGMA user_version=1;").unwrap();
    drop(connection);
    let db = SettingsDatabase::open(root.path()).unwrap();
    // Use the public facade to verify the independent old configuration still exists.
    assert_eq!(
        db.load().unwrap().theme,
        vane_core::theme::ThemePreference::Dark
    );
    assert_eq!(
        db.load().unwrap().language,
        vane_core::i18n::LocalePreference::English
    );
    let mut settings = SettingsService::new(db).unwrap();
    settings
        .save_capture(FullscreenScope::VirtualDesktop, FullscreenOutput::Save)
        .unwrap();
    drop(settings);
    assert_eq!(
        SettingsService::new(SettingsDatabase::open(root.path()).unwrap())
            .unwrap()
            .current()
            .fullscreen_output,
        FullscreenOutput::Save
    );
}
#[test]
fn duplicate_action_binding_reports_conflict_and_preserves_the_effective_original() {
    let root = tempfile::tempdir().unwrap();
    let mut settings = SettingsService::new(SettingsDatabase::open(root.path()).unwrap()).unwrap();
    let mut registry = HotkeyRegistry::new(SystemKeys);
    for action in ShortcutAction::GLOBAL {
        if let Some(key) = settings.current().binding(action) {
            registry.register_initial(action, key).unwrap();
        }
    }
    let original = settings.current().binding(ShortcutAction::Fullscreen);
    let duplicate = settings.current().binding(ShortcutAction::Region);
    let error = settings
        .change_binding(&mut registry, ShortcutAction::Fullscreen, duplicate)
        .unwrap_err();
    let catalog = vane_core::i18n::Catalog::bundled();
    assert_eq!(
        catalog.error(vane_core::i18n::Locale::Chinese, &error),
        "Ctrl + Shift + A 已分配给“区域截图”。"
    );
    assert_eq!(
        catalog.error(vane_core::i18n::Locale::English, &error),
        "Ctrl + Shift + A is already assigned to Region capture."
    );
    assert_eq!(
        settings.current().binding(ShortcutAction::Fullscreen),
        original
    );
    assert_eq!(
        registry.active(ShortcutAction::Fullscreen),
        original.as_ref()
    );
    drop(settings);
    assert_eq!(
        SettingsService::new(SettingsDatabase::open(root.path()).unwrap())
            .unwrap()
            .current()
            .binding(ShortcutAction::Fullscreen),
        original
    );
}

#[test]
fn capture_preferences_survive_a_real_sqlite_close_and_reopen() {
    let root = tempfile::tempdir().unwrap();
    let mut settings = SettingsService::new(SettingsDatabase::open(root.path()).unwrap()).unwrap();
    settings
        .save_capture(FullscreenScope::VirtualDesktop, FullscreenOutput::Copy)
        .unwrap();
    drop(settings);
    let reopened = SettingsService::new(SettingsDatabase::open(root.path()).unwrap()).unwrap();
    assert_eq!(
        reopened.current().fullscreen_scope,
        FullscreenScope::VirtualDesktop
    );
    assert_eq!(reopened.current().fullscreen_output, FullscreenOutput::Copy);
}

#[test]
fn recorder_accepts_printscreen_and_function_keys_but_rejects_bare_letters_and_modifiers() {
    assert!(Shortcut::record("a", KeyModifiers::default(), ShortcutAction::Region).is_err());
    assert!(
        Shortcut::record(
            "ctrl",
            KeyModifiers {
                ctrl: true,
                ..Default::default()
            },
            ShortcutAction::Region
        )
        .is_err()
    );
    assert_eq!(
        Shortcut::record(
            "printscreen",
            KeyModifiers::default(),
            ShortcutAction::Fullscreen
        )
        .unwrap()
        .to_string(),
        "PrintScreen"
    );
    for index in 1..=12 {
        assert!(
            Shortcut::record(
                &format!("f{index}"),
                KeyModifiers::default(),
                ShortcutAction::Window
            )
            .is_ok()
        );
    }
    assert!(Shortcut::record("f13", KeyModifiers::default(), ShortcutAction::Region).is_err());
    assert!(Shortcut::record("f01", KeyModifiers::default(), ShortcutAction::Region).is_err());
    assert_eq!(
        Shortcut::record(
            "a",
            KeyModifiers {
                ctrl: true,
                alt: true,
                win: true,
                ..Default::default()
            },
            ShortcutAction::Region
        )
        .unwrap()
        .to_string(),
        "Ctrl + Alt + Win + A"
    );
}
#[test]
fn default_enter_copies_capture_and_recognition_has_a_distinct_binding() {
    let settings = vane_core::settings::ApplicationSettings::default();
    let enter = vane_core::hotkeys::Shortcut::record(
        "Enter",
        vane_core::hotkeys::KeyModifiers::default(),
        ShortcutAction::Copy,
    )
    .unwrap();
    assert_eq!(settings.binding(ShortcutAction::Copy), Some(enter.clone()));
    assert_ne!(settings.binding(ShortcutAction::Recognize), Some(enter));
}

#[test]
fn restored_explicit_bindings_win_over_new_defaults() {
    use vane_core::settings::ApplicationSettings;
    for (action, key, modifiers, disabled) in [
        (
            ShortcutAction::Cancel,
            "Enter",
            KeyModifiers::default(),
            Some(ShortcutAction::Recognize),
        ),
        (
            ShortcutAction::Edit,
            "Enter",
            KeyModifiers::default(),
            Some(ShortcutAction::Recognize),
        ),
        (
            ShortcutAction::Copy,
            "R",
            KeyModifiers {
                ctrl: true,
                ..Default::default()
            },
            None,
        ),
    ] {
        let root = tempfile::tempdir().unwrap();
        let database = SettingsDatabase::open(root.path()).unwrap();
        let mut saved = ApplicationSettings::default();
        let key = Shortcut::record(key, modifiers, action).unwrap();
        saved.set_binding(action, Some(key.clone()));
        if let Some(disabled) = disabled {
            saved.set_binding(disabled, None);
        }
        database.save_application(&saved).unwrap();
        drop(database);
        let mut settings =
            SettingsService::new(SettingsDatabase::open(root.path()).unwrap()).unwrap();
        assert_eq!(settings.current().bindings, saved.bindings);
        // Overlay dispatch uses this same order and effective binding lookup.
        let matches: Vec<_> = ShortcutAction::LOCAL
            .into_iter()
            .filter(|candidate| settings.current().binding(*candidate).as_ref() == Some(&key))
            .collect();
        assert_eq!(matches, vec![action]);
        assert_eq!(
            settings.current().binding(ShortcutAction::Save),
            ShortcutAction::Save.default_binding()
        );
        settings
            .change_binding(&mut HotkeyRegistry::new(SystemKeys), action, None)
            .unwrap();
        let fallback = if action == ShortcutAction::Copy {
            ShortcutAction::Recognize
        } else {
            ShortcutAction::Copy
        };
        assert_eq!(settings.current().binding(fallback), Some(key));
        assert_eq!(settings.current().binding(action), None);
    }
    let mut settings = ApplicationSettings::default();
    settings.set_binding(
        ShortcutAction::Region,
        ShortcutAction::Recognize.default_binding(),
    );
    assert_eq!(
        settings.binding(ShortcutAction::Recognize),
        ShortcutAction::Recognize.default_binding()
    );
}
