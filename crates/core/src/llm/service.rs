use super::{
    LlmError, LlmProvider,
    anthropic::AnthropicProvider,
    gemini::GeminiProvider,
    openai_compatible::{OpenAiCompatibleProvider, is_loopback_base_url},
};
use crate::{
    config::{ModelProtocol, SettingsDatabase},
    credentials::WindowsCredentials,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskSlot {
    Translation,
    Recognition,
    Question,
}

pub struct ResolvedModel {
    pub model: String,
    pub temperature: Option<f32>,
    pub provider: Box<dyn LlmProvider>,
}

pub struct ModelService<'a> {
    database: &'a SettingsDatabase,
    credentials: &'a WindowsCredentials,
}

impl<'a> ModelService<'a> {
    pub fn new(database: &'a SettingsDatabase, credentials: &'a WindowsCredentials) -> Self {
        Self {
            database,
            credentials,
        }
    }

    pub fn resolve(&self, slot: TaskSlot) -> Result<ResolvedModel, LlmError> {
        let routes = self
            .database
            .model_routes()
            .map_err(|_| LlmError::Unconfigured)?;
        let route = match slot {
            TaskSlot::Translation => routes.translation.as_ref(),
            TaskSlot::Recognition => routes.recognition.as_ref(),
            TaskSlot::Question => routes.question_route(),
        }
        .ok_or(LlmError::Unconfigured)?;
        self.resolve_profile(&route.profile_id, route.model_override.as_deref())
    }

    pub fn resolve_profile(
        &self,
        profile_id: &str,
        model_override: Option<&str>,
    ) -> Result<ResolvedModel, LlmError> {
        let profile = self
            .database
            .model_profiles()
            .map_err(|_| LlmError::Unconfigured)?
            .into_iter()
            .find(|p| p.id == profile_id)
            .ok_or(LlmError::Unconfigured)?;
        let secret = self
            .credentials
            .read(&profile.id)
            .map_err(|_| LlmError::CredentialUnreadable)?;
        if secret.is_none()
            && !(profile.protocol == ModelProtocol::OpenAiCompatible
                && is_loopback_base_url(&profile.base_url))
        {
            return Err(LlmError::CredentialMissing);
        }
        let key = match secret.as_ref() {
            Some(value) => std::str::from_utf8(value)
                .map_err(|_| LlmError::CredentialUnreadable)?
                .to_owned(),
            None => String::new(),
        };
        let timeout = std::time::Duration::from_secs(profile.timeout_seconds);
        let provider: Box<dyn LlmProvider> = match profile.protocol {
            ModelProtocol::OpenAi => Box::new(
                OpenAiCompatibleProvider::official(profile.base_url, key).with_timeout(timeout),
            ),
            ModelProtocol::OpenAiCompatible => {
                Box::new(OpenAiCompatibleProvider::new(profile.base_url, key).with_timeout(timeout))
            }
            ModelProtocol::Anthropic => {
                Box::new(AnthropicProvider::new(profile.base_url, key).with_timeout(timeout))
            }
            ModelProtocol::Gemini => {
                Box::new(GeminiProvider::new(profile.base_url, key).with_timeout(timeout))
            }
        };
        Ok(ResolvedModel {
            model: model_override
                .map(str::to_owned)
                .unwrap_or(profile.default_model),
            temperature: profile.temperature,
            provider,
        })
    }
}
