#![cfg(windows)]

use vane_core::credentials::{CredentialStatus, WindowsCredentials};

#[test]
fn reading_corrupt_credentials_preserves_original_before_recovery() {
    let root = tempfile::tempdir().unwrap();
    let store = WindowsCredentials::new(root.path()).unwrap();
    let file = root.path().join("service-credentials.json");
    std::fs::write(&file, b"damaged").unwrap();
    assert_eq!(store.status("one"), CredentialStatus::Unreadable);
    let backups: Vec<_> = std::fs::read_dir(root.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(".credentials-corrupt-")
        })
        .collect();
    assert_eq!(backups.len(), 1);
    assert_eq!(std::fs::read(&backups[0]).unwrap(), b"damaged");
    assert_eq!(store.status("one"), CredentialStatus::Unreadable);
    assert_eq!(
        std::fs::read_dir(root.path())
            .unwrap()
            .filter(|entry| entry
                .as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".credentials-corrupt-"))
            .count(),
        1
    );
}

#[test]
fn model_runtime_resolves_question_fallback_and_missing_remote_key() {
    use vane_core::{
        config::{ModelProfile, ModelProtocol, ModelRoute, ModelRoutes, SettingsDatabase},
        llm::LlmError,
        llm::service::{ModelService, TaskSlot},
    };
    let root = tempfile::tempdir().unwrap();
    let db = SettingsDatabase::open(root.path()).unwrap();
    let profile = ModelProfile {
        id: "remote".into(),
        name: "Remote".into(),
        protocol: ModelProtocol::OpenAi,
        base_url: "https://api.openai.com/v1".into(),
        default_model: "base".into(),
        timeout_seconds: 30,
        temperature: None,
    };
    db.save_model_profile(&profile).unwrap();
    db.save_model_routes(&ModelRoutes {
        recognition: Some(ModelRoute {
            profile_id: "remote".into(),
            model_override: Some("vision".into()),
        }),
        ..Default::default()
    })
    .unwrap();
    let store = WindowsCredentials::new(root.path()).unwrap();
    let service = ModelService::new(&db, &store);
    assert!(matches!(
        service.resolve(TaskSlot::Question),
        Err(LlmError::CredentialMissing)
    ));
    store.write("remote", b"test-key").unwrap();
    let resolved = service.resolve(TaskSlot::Question).unwrap();
    assert_eq!(resolved.model, "vision");
    assert!(matches!(
        service.resolve(TaskSlot::Translation),
        Err(LlmError::Unconfigured)
    ));
}

#[test]
fn credentials_are_encrypted_isolated_and_recover_from_corrupt_file() {
    let root = tempfile::tempdir().unwrap();
    let store = WindowsCredentials::new(root.path()).unwrap();
    assert_eq!(store.status("one"), CredentialStatus::Missing);
    store.write("one", b"secret-one").unwrap();
    store.write("two", b"secret-two").unwrap();
    assert_eq!(store.status("one"), CredentialStatus::Configured);
    assert_eq!(&*store.read("one").unwrap().unwrap(), b"secret-one");
    let file = root.path().join("service-credentials.json");
    let bytes = std::fs::read(&file).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("secret-one"));
    let mut data: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    data["two"] = data["one"].clone();
    std::fs::write(&file, serde_json::to_vec(&data).unwrap()).unwrap();
    assert_eq!(store.status("two"), CredentialStatus::Unreadable);
    assert!(std::fs::read_dir(root.path()).unwrap().any(|item| {
        item.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".credentials-corrupt-")
    }));
    store.write("two", b"replacement").unwrap();
    assert!(std::fs::read_dir(root.path()).unwrap().any(|item| {
        item.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".credentials-corrupt-")
    }));
    assert_eq!(&*store.read("one").unwrap().unwrap(), b"secret-one");
    assert_eq!(&*store.read("two").unwrap().unwrap(), b"replacement");
    std::fs::write(&file, b"damaged").unwrap();
    assert_eq!(store.status("one"), CredentialStatus::Unreadable);
    store.write("one", b"recovered").unwrap();
    assert!(std::fs::read_dir(root.path()).unwrap().any(|item| {
        item.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".credentials-corrupt-")
    }));
    assert_eq!(&*store.read("one").unwrap().unwrap(), b"recovered");
    store.clear("one").unwrap();
    assert_eq!(store.status("one"), CredentialStatus::Missing);
}
