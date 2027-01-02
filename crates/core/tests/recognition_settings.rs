use vane_core::{
    config::SettingsDatabase,
    recognition::{CustomPreset, RecognizedType},
    settings::SettingsService,
};

#[test]
fn prompts_and_image_options_persist_and_builtins_can_be_restored() {
    let dir = tempfile::tempdir().unwrap();
    let database = SettingsDatabase::open(dir.path()).unwrap();
    let mut service = SettingsService::new(database).unwrap();
    let mut recognition = service.current().recognition.clone();
    let original = recognition.prompt(RecognizedType::Table).to_owned();
    recognition.set_prompt(RecognizedType::Table, "A custom table instruction".into());
    recognition.custom.push(CustomPreset {
        id: 1,
        name: "Project".into(),
        prompt: "Summarize".into(),
    });
    recognition.image.max_dimension = 1024;
    service.save_recognition(recognition).unwrap();
    drop(service);
    let service = SettingsService::new(SettingsDatabase::open(dir.path()).unwrap()).unwrap();
    let mut loaded = service.current().recognition.clone();
    assert_eq!(
        loaded.prompt(RecognizedType::Table),
        "A custom table instruction"
    );
    assert_eq!(loaded.custom[0].name, "Project");
    assert_eq!(loaded.image.max_dimension, 1024);
    loaded.restore_prompt(RecognizedType::Table);
    assert_eq!(loaded.prompt(RecognizedType::Table), original);
}

#[test]
fn updating_other_settings_preserves_recognition_changes_from_another_window() {
    let dir = tempfile::tempdir().unwrap();
    let database = SettingsDatabase::open(dir.path()).unwrap();
    let mut first = SettingsService::new(database).unwrap();
    let mut second = SettingsService::new(SettingsDatabase::open(dir.path()).unwrap()).unwrap();
    let mut recognition = second.current().recognition.clone();
    recognition.set_prompt(RecognizedType::Text, "Keep this edit".into());
    second.save_recognition(recognition).unwrap();
    assert_eq!(
        first.current().recognition.prompt(RecognizedType::Text),
        "Keep this edit",
        "all settings consumers must see the latest committed snapshot"
    );
    first.save_directory(dir.path().to_owned()).unwrap();
    let saved = SettingsDatabase::open(dir.path())
        .unwrap()
        .load_application()
        .unwrap();
    assert_eq!(
        saved.recognition.prompt(RecognizedType::Text),
        "Keep this edit"
    );
}
