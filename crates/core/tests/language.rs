use vane_core::i18n::{Catalog, Locale, LocalePreference};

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
