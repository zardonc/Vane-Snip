use vane_core::i18n::{Catalog, Locale, LocalePreference};

#[test]
fn image_output_feedback_uses_the_active_language() {
    use vane_core::feedback::Feedback;
    let catalog = Catalog::bundled();
    for (feedback, chinese, english) in [
        (
            Feedback::ClipboardBusy,
            "剪贴板正被占用，请重试。",
            "Clipboard is currently in use; try again.",
        ),
        (
            Feedback::UnsupportedImageExtension,
            "请选择 PNG、JPEG 或 WebP 文件名。",
            "Choose a PNG, JPEG or WebP filename.",
        ),
    ] {
        let error = anyhow::Error::new(feedback);
        assert_eq!(catalog.error(Locale::Chinese, &error), chinese);
        assert_eq!(catalog.error(Locale::English, &error), english);
    }
}

#[test]
fn locale_follows_chinese_system_tags_and_missing_keys_fall_back_to_english() {
    assert_eq!(
        LocalePreference::System.resolve("zh-Hans-CN"),
        Locale::Chinese
    );
    assert_eq!(LocalePreference::System.resolve("fr-FR"), Locale::English);
    assert_eq!(LocalePreference::English.resolve("zh-CN"), Locale::English);
    let catalog = Catalog::from_json(
        r#"{"capture":"Capture", "only_en":"Fallback"}"#,
        r#"{"capture":"截图"}"#,
    )
    .unwrap();
    assert_eq!(catalog.text(Locale::Chinese, "capture"), "截图");
    assert_eq!(catalog.text(Locale::Chinese, "only_en"), "Fallback");
    assert_eq!(catalog.text(Locale::Chinese, "unknown"), "unknown");
}

#[test]
fn image_replacement_confirmation_is_available_in_both_languages() {
    let catalog = Catalog::bundled();
    assert_eq!(
        catalog.text(Locale::Chinese, "replace_image"),
        "是否替换现有图片？"
    );
    assert_eq!(
        catalog.text(Locale::English, "replace_image"),
        "Replace this existing image?"
    );
}
#[test]
fn invalid_global_key_feedback_uses_the_active_catalog() {
    use vane_core::hotkeys::{KeyModifiers, Shortcut, ShortcutAction};
    use vane_core::i18n::{Catalog, Locale};
    let error = Shortcut::record("A", KeyModifiers::default(), ShortcutAction::Region).unwrap_err();
    let catalog = Catalog::bundled();
    assert_eq!(
        catalog.error(Locale::Chinese, &error),
        "全局快捷键需要 Ctrl、Alt 或 Win，PrintScreen 和 F1–F12 除外。"
    );
    assert_eq!(
        catalog.error(Locale::English, &error),
        "Global shortcuts require Ctrl, Alt or Win, except PrintScreen and F1–F12."
    );
}

#[test]
fn modifier_only_keys_and_relative_save_folder_have_bilingual_feedback() {
    use vane_core::{
        config::SettingsDatabase,
        hotkeys::{KeyModifiers, Shortcut, ShortcutAction},
        i18n::{Catalog, Locale},
        settings::SettingsService,
    };
    let catalog = Catalog::bundled();
    let error = Shortcut::record(
        "Ctrl",
        KeyModifiers {
            ctrl: true,
            ..Default::default()
        },
        ShortcutAction::Region,
    )
    .unwrap_err();
    assert_eq!(
        catalog.error(Locale::Chinese, &error),
        "请按下一个支持的按键；不能只使用修饰键。"
    );
    assert_eq!(
        catalog.error(Locale::English, &error),
        "Press one supported key; modifier-only shortcuts are invalid."
    );
    let root = tempfile::tempdir().unwrap();
    let mut settings = SettingsService::new(SettingsDatabase::open(root.path()).unwrap()).unwrap();
    let error = settings
        .save_directory("relative/folder".into())
        .unwrap_err();
    assert_eq!(
        catalog.error(Locale::Chinese, &error),
        "请选择绝对路径的保存目录。"
    );
    assert_eq!(
        catalog.error(Locale::English, &error),
        "Choose an absolute save folder."
    );
    assert_eq!(settings.current().save_directory, None);
}

#[test]
fn language_name_matches_deepl_and_microsoft_codes_case_insensitively() {
    let catalog = Catalog::global();
    assert_eq!(catalog.language_name(Locale::English, "EN"), "English");
    assert_eq!(
        catalog.language_name(Locale::English, "ZH"),
        "Simplified Chinese"
    );
    assert_eq!(
        catalog.language_name(Locale::Chinese, "zh-Hans"),
        "简体中文"
    );
    assert_eq!(
        catalog.language_name(Locale::Chinese, "zh-Hant"),
        "繁体中文"
    );
    assert_eq!(catalog.language_name(Locale::English, "FR"), "French");
    assert_eq!(catalog.language_name(Locale::Chinese, "DE"), "德语");
}
