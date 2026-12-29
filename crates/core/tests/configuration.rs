use vane_core::config::{DataMode, Preferences, SettingsDatabase, resolve_data_directory};
use vane_core::{i18n::LocalePreference, theme::ThemePreference};

#[test]
fn writable_portable_directory_wins_and_preferences_survive_reopening() {
    let root = tempfile::tempdir().unwrap();
    let executable = root.path().join("Vane-Snip.exe");
    std::fs::create_dir(root.path().join("portable")).unwrap();
    let data = resolve_data_directory(&executable, Some(&root.path().join("system"))).unwrap();
    assert_eq!(data.mode, DataMode::Portable);
    assert_eq!(data.path, root.path().join("portable"));
    let preferences = Preferences {
        theme: ThemePreference::Dark,
        language: LocalePreference::English,
    };
    let db = SettingsDatabase::open(&data.path).unwrap();
    db.save(&preferences).unwrap();
    drop(db);
    assert_eq!(
        SettingsDatabase::open(&data.path).unwrap().load().unwrap(),
        preferences
    );
}

#[test]
fn absent_or_invalid_portable_directory_falls_back_without_leaving_probe_files() {
    let root = tempfile::tempdir().unwrap();
    let executable = root.path().join("Vane-Snip.exe");
    let system = root.path().join("local");
    let data = resolve_data_directory(&executable, Some(&system)).unwrap();
    assert_eq!(data.mode, DataMode::System);
    assert_eq!(data.path, system.join("Vane-Snip"));
    assert_eq!(std::fs::read_dir(&data.path).unwrap().count(), 0);
    std::fs::write(
        root.path().join("portable"),
        "file is not a portable directory",
    )
    .unwrap();
    assert_eq!(
        resolve_data_directory(&executable, Some(&system))
            .unwrap()
            .mode,
        DataMode::System
    );
    assert!(resolve_data_directory(&executable, None).is_err());
}

#[test]
fn newer_schema_is_rejected_without_rewriting_its_data() {
    let root = tempfile::tempdir().unwrap();
    let connection = rusqlite::Connection::open(root.path().join("settings.sqlite3")).unwrap();
    connection.pragma_update(None, "user_version", 99).unwrap();
    drop(connection);
    assert!(SettingsDatabase::open(root.path()).is_err());
    let connection = rusqlite::Connection::open(root.path().join("settings.sqlite3")).unwrap();
    assert_eq!(
        connection
            .pragma_query_value(None, "user_version", |row| row.get::<_, u32>(0))
            .unwrap(),
        99
    );
}
