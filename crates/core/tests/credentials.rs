#![cfg(windows)]

use vane_core::credentials::{CredentialStatus, WindowsCredentials};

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
