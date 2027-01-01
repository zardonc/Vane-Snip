use vane_core::config::{ModelProfile, ModelProtocol, SettingsDatabase};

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
