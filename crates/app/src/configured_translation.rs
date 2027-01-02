//! Windows composition root for translation ports.
use std::time::Duration;
use vane_core::llm::LlmError;
use vane_core::translation::{QuickProvider, TranslationService};
/// Keep the DeepL credential namespace physically separate from model profile IDs.
pub fn deepl_credentials(
    directory: &std::path::Path,
) -> Result<crate::windows_credentials::WindowsCredentials, String> {
    let directory = directory.join("translation-credentials");
    std::fs::create_dir_all(&directory).map_err(|_| "credential_store_unavailable")?;
    crate::windows_credentials::WindowsCredentials::new(&directory)
}

pub fn configured_service(
    database: &vane_core::config::SettingsDatabase,
    settings: &vane_core::settings::TranslationSettings,
    timeout: Duration,
) -> Result<TranslationService, LlmError> {
    use vane_core::settings::TranslationChannel;
    match settings.channel {
        TranslationChannel::Google => TranslationService::quick(QuickProvider::Google, timeout),
        TranslationChannel::Microsoft => {
            TranslationService::quick(QuickProvider::Microsoft, timeout)
        }
        TranslationChannel::DeepLFree | TranslationChannel::DeepLPro => {
            let store = deepl_credentials(database.directory())
                .map_err(|_| LlmError::CredentialUnreadable)?;
            let secret = store
                .read("deepl")
                .map_err(|_| LlmError::CredentialUnreadable)?
                .ok_or(LlmError::CredentialMissing)?;
            let mut key = zeroize::Zeroizing::new(String::new());
            key.push_str(std::str::from_utf8(&secret).map_err(|_| LlmError::CredentialUnreadable)?);
            TranslationService::deepl_with_secret(
                settings.channel == TranslationChannel::DeepLFree,
                key,
                timeout,
            )
        }
        TranslationChannel::Model => {
            let store = crate::windows_credentials::WindowsCredentials::new(database.directory())
                .map_err(|_| LlmError::CredentialUnreadable)?;
            let model = vane_core::llm::service::ModelService::new(database, &store)
                .resolve(vane_core::llm::service::TaskSlot::Translation)?;
            Ok(TranslationService::model(
                model.provider,
                model.model,
                model.temperature,
                timeout,
            ))
        }
    }
}

pub fn configured_image_service(
    database: &vane_core::config::SettingsDatabase,
    timeout: Duration,
) -> Result<TranslationService, LlmError> {
    let store = crate::windows_credentials::WindowsCredentials::new(database.directory())
        .map_err(|_| LlmError::CredentialUnreadable)?;
    let model = vane_core::llm::service::ModelService::new(database, &store)
        .resolve(vane_core::llm::service::TaskSlot::Recognition)?;
    let encoding = database
        .load_application()
        .map_err(|_| LlmError::Unconfigured)?
        .recognition
        .image;
    Ok(
        TranslationService::model(model.provider, model.model, model.temperature, timeout)
            .with_image_encoding(encoding),
    )
}

#[cfg(test)]
mod tests {
    use std::time::Duration;
    #[cfg(windows)]
    #[test]
    fn configured_deepl_uses_an_independent_credential_store() {
        use super::{configured_service, deepl_credentials};
        use crate::windows_credentials::WindowsCredentials;
        use vane_core::config::SettingsDatabase;
        use vane_core::settings::{TranslationChannel, TranslationSettings};
        let root = tempfile::tempdir().unwrap();
        let db = SettingsDatabase::open(root.path()).unwrap();
        let model_credentials = WindowsCredentials::new(root.path()).unwrap();
        model_credentials.write("deepl", b"profile-secret").unwrap();
        let deepl = deepl_credentials(root.path()).unwrap();
        deepl.write("deepl", b"translation-secret").unwrap();
        let options = TranslationSettings {
            channel: TranslationChannel::DeepLFree,
            ..Default::default()
        };
        assert!(configured_service(&db, &options, Duration::from_secs(5)).is_ok());
        assert_eq!(
            &**model_credentials.read("deepl").unwrap().unwrap(),
            b"profile-secret"
        );
        assert_eq!(
            &**deepl.read("deepl").unwrap().unwrap(),
            b"translation-secret"
        );
    }
}
