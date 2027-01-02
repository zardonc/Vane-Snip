use vane_core::config::{ModelProfile, ModelProtocol, ModelRoute, ModelRoutes, SettingsDatabase};

#[test]
fn model_profiles_survive_reopening_and_can_be_edited_and_deleted() {
    let root = tempfile::tempdir().unwrap();
    let db = SettingsDatabase::open(root.path()).unwrap();
    let mut profile = ModelProfile {
        id: "profile-one".into(),
        name: "Local model".into(),
        protocol: ModelProtocol::OpenAiCompatible,
        base_url: "http://127.0.0.1:11434/v1".into(),
        default_model: "vision".into(),
        timeout_seconds: 30,
        temperature: None,
    };
    db.save_model_profile(&profile).unwrap();
    drop(db);
    let db = SettingsDatabase::open(root.path()).unwrap();
    assert_eq!(db.model_profiles().unwrap(), vec![profile.clone()]);
    profile.name = "Updated".into();
    db.save_model_profile(&profile).unwrap();
    assert_eq!(db.model_profiles().unwrap(), vec![profile]);
    db.delete_model_profile("profile-one").unwrap();
    assert!(db.model_profiles().unwrap().is_empty());
}

#[test]
fn routes_persist_and_question_slot_can_follow_recognition() {
    let root = tempfile::tempdir().unwrap();
    let db = SettingsDatabase::open(root.path()).unwrap();
    let profile = ModelProfile {
        id: "one".into(),
        name: "One".into(),
        protocol: ModelProtocol::OpenAi,
        base_url: "https://api.openai.com/v1".into(),
        default_model: "vision".into(),
        timeout_seconds: 30,
        temperature: None,
    };
    db.save_model_profile(&profile).unwrap();
    let routes = ModelRoutes {
        translation: None,
        recognition: Some(ModelRoute {
            profile_id: "one".into(),
            model_override: Some("other".into()),
        }),
        question: None,
    };
    db.save_model_routes(&routes).unwrap();
    drop(db);
    let db = SettingsDatabase::open(root.path()).unwrap();
    assert_eq!(db.model_routes().unwrap(), routes);
    assert_eq!(routes.question_route(), routes.recognition.as_ref());
    assert!(db.delete_model_profile("one").is_err());
    let invalid = ModelRoutes {
        translation: Some(ModelRoute {
            profile_id: "missing".into(),
            model_override: None,
        }),
        ..routes
    };
    assert!(db.save_model_routes(&invalid).is_err());
}

#[test]
fn profiles_reject_unsafe_urls_and_invalid_settings() {
    let root = tempfile::tempdir().unwrap();
    let db = SettingsDatabase::open(root.path()).unwrap();
    let mut profile = ModelProfile {
        id: "one".into(),
        name: "Test".into(),
        protocol: ModelProtocol::OpenAiCompatible,
        base_url: "http://127.0.0.1:1234/v1".into(),
        default_model: "vision".into(),
        timeout_seconds: 30,
        temperature: None,
    };
    for url in [
        "http://example.com/v1",
        "https://user:secret@example.com/v1",
        "https://example.com/v1?key=secret",
        "http://127.0.0.2/v1",
        "file:///tmp/a",
    ] {
        profile.base_url = url.into();
        assert!(db.save_model_profile(&profile).is_err(), "accepted {url}");
    }
    profile.base_url = "https://example.com/v1".into();
    profile.timeout_seconds = 0;
    assert!(db.save_model_profile(&profile).is_err());
    profile.timeout_seconds = 30;
    profile.temperature = Some(f32::NAN);
    assert!(db.save_model_profile(&profile).is_err());
    profile.temperature = None;
    profile.timeout_seconds = u64::MAX;
    assert!(db.save_model_profile(&profile).is_err());
    assert!(db.model_profiles().unwrap().is_empty());
}

#[test]
fn switching_translation_slot_away_from_model_unlocks_profile_deletion() {
    use vane_core::settings::TranslationChannel;
    let root = tempfile::tempdir().unwrap();
    let db = SettingsDatabase::open(root.path()).unwrap();
    let profile = ModelProfile {
        id: "slot-one".into(),
        name: "Slot One".into(),
        protocol: ModelProtocol::OpenAi,
        base_url: "https://api.openai.com/v1".into(),
        default_model: "gpt-4o-mini".into(),
        timeout_seconds: 30,
        temperature: None,
    };
    db.save_model_profile(&profile).unwrap();
    db.select_translation_route(TranslationChannel::Model, Some("slot-one"))
        .unwrap();
    let mut routes = db.model_routes().unwrap();
    routes.translation.as_mut().unwrap().model_override = Some("custom-model".into());
    db.save_model_routes(&routes).unwrap();
    db.select_translation_route(TranslationChannel::Model, Some("slot-one"))
        .unwrap();
    assert_eq!(
        db.model_routes()
            .unwrap()
            .translation
            .unwrap()
            .model_override
            .as_deref(),
        Some("custom-model")
    );
    assert!(db.delete_model_profile("slot-one").is_err());
    // Inactive Slot 1 binding (e.g. switched temporarily in TranslationView)
    // must not block profile deletion in Settings.
    db.update_application(|app| {
        app.translation.channel = TranslationChannel::Google;
        Ok(())
    })
    .unwrap();
    db.delete_model_profile("slot-one").unwrap();
    assert!(db.model_routes().unwrap().translation.is_none());
    assert!(db.model_profiles().unwrap().is_empty());

    // Re-create and verify explicit Settings Slot 1 switch also clears it.
    db.save_model_profile(&profile).unwrap();
    db.select_translation_route(TranslationChannel::Model, Some("slot-one"))
        .unwrap();
    assert!(db.delete_model_profile("slot-one").is_err());
    db.select_translation_route(TranslationChannel::Google, None)
        .unwrap();
    assert!(db.model_routes().unwrap().translation.is_none());
    db.delete_model_profile("slot-one").unwrap();
    assert!(db.model_profiles().unwrap().is_empty());
}
#[test]
fn round8_legacy_translation_execution_repairs_channel() {
    let directory = tempfile::tempdir().unwrap();
    let db = vane_core::config::SettingsDatabase::open(directory.path()).unwrap();
    db.update_application(|app| {
        app.translation.channel = vane_core::settings::TranslationChannel::Model;
        Ok(())
    })
    .unwrap();
    // This is the same transaction used by an unpinned TranslationView::run.
    let app = db
        .save_translation_preferences(None, "auto", "zh-CN")
        .unwrap();
    assert_eq!(
        app.translation.channel,
        vane_core::settings::TranslationChannel::Google
    );
    assert_eq!(
        db.load_application().unwrap().translation.channel,
        app.translation.channel
    );
}

#[test]
fn round8_invalid_languages_do_not_change_settings() {
    let directory = tempfile::tempdir().unwrap();
    let db = vane_core::config::SettingsDatabase::open(directory.path()).unwrap();
    let before = db.load_application().unwrap();
    assert!(
        db.save_translation_preferences(None, "auto", "invalid")
            .is_err()
    );
    assert!(
        db.save_translation_preferences(None, "invalid", "zh-CN")
            .is_err()
    );
    assert_eq!(db.load_application().unwrap(), before);
}

#[test]
fn round8_channel_only_preserves_default_languages_and_typed_rejection() {
    use vane_core::settings::TranslationChannel;
    let directory = tempfile::tempdir().unwrap();
    let db = vane_core::config::SettingsDatabase::open(directory.path()).unwrap();
    db.save_translation_preferences(None, "fr", "ja").unwrap();
    let app = db
        .save_translation_channel(Some(TranslationChannel::Microsoft))
        .unwrap();
    assert_eq!(app.translation.source, "fr");
    assert_eq!(app.translation.target, "ja");
    let error = db
        .save_translation_channel(Some(TranslationChannel::Model))
        .unwrap_err();
    assert!(matches!(
        error.downcast_ref::<vane_core::llm::LlmError>(),
        Some(vane_core::llm::LlmError::Unconfigured)
    ));
    assert_eq!(db.load_application().unwrap(), app);
}
