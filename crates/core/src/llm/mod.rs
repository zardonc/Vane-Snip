// Adapted from Lexique at 9460380edfcbbd7a6e2d95f3f9918464436f8ebb (MIT).
pub mod anthropic;
pub mod gemini;
pub mod openai_compatible;
pub mod probe;
pub mod service;
pub mod thinking;

use std::{fmt, future::Future, pin::Pin};

fn shared_http_client() -> Result<reqwest::Client, LlmError> {
    static CLIENT: std::sync::OnceLock<Result<reqwest::Client, ()>> = std::sync::OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .user_agent(concat!("Vane-Snip/", env!("CARGO_PKG_VERSION")))
                .connect_timeout(std::time::Duration::from_secs(10))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|_| ())
        })
        .clone()
        .map_err(|_| LlmError::Network)
}
pub use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LlmRole {
    System,
    User,
    Assistant,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LlmContentPart {
    Text(String),
    ImageDataUrl { url: String, detail: Option<String> },
}

impl LlmContentPart {
    pub fn image_data_url_high(url: impl Into<String>) -> Self {
        Self::ImageDataUrl {
            url: url.into(),
            detail: Some("high".into()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LlmMessage {
    pub role: LlmRole,
    pub content: Vec<LlmContentPart>,
}

impl LlmMessage {
    pub fn system(text: impl Into<String>) -> Self {
        Self {
            role: LlmRole::System,
            content: vec![LlmContentPart::Text(text.into())],
        }
    }

    pub fn user_text(text: impl Into<String>) -> Self {
        Self {
            role: LlmRole::User,
            content: vec![LlmContentPart::Text(text.into())],
        }
    }

    pub fn user_parts(parts: Vec<LlmContentPart>) -> Self {
        Self {
            role: LlmRole::User,
            content: parts,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LlmResponseFormat {
    #[default]
    Text,
    #[allow(dead_code)]
    JsonObject,
}

#[derive(Debug, Clone)]
pub struct LlmRequest {
    pub model: String,
    pub messages: Vec<LlmMessage>,
    pub temperature: Option<f32>,
    pub max_tokens: Option<u32>,
    pub stream: bool,
    pub response_format: LlmResponseFormat,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LlmResponse {
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LlmError {
    Unconfigured,
    CredentialMissing,
    CredentialUnreadable,
    InvalidRequest,
    AuthFailed,
    QuotaOrRateLimited,
    Timeout,
    Network,
    InvalidResponse,
    Cancelled,
    ServiceUnavailable,
    DeepLChineseScriptUnsupported,
}

impl LlmError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unconfigured => "unconfigured",
            Self::CredentialMissing => "credential_missing",
            Self::CredentialUnreadable => "credential_unreadable",
            Self::InvalidRequest => "invalid_request",
            Self::AuthFailed => "auth_failed",
            Self::QuotaOrRateLimited => "quota_or_rate_limited",
            Self::Timeout => "timeout",
            Self::Network => "network_error",
            Self::InvalidResponse => "invalid_response",
            Self::Cancelled => "cancelled",
            Self::ServiceUnavailable => "service_unavailable",
            Self::DeepLChineseScriptUnsupported => "deepl_chinese_script_unsupported",
        }
    }
}

impl fmt::Display for LlmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for LlmError {}

pub type LlmFuture<'a> = Pin<Box<dyn Future<Output = Result<LlmResponse, LlmError>> + Send + 'a>>;

pub trait LlmProvider: Send + Sync {
    fn complete<'a>(
        &'a self,
        request: LlmRequest,
        cancel: CancellationToken,
        on_delta: &'a mut (dyn FnMut(&str) + Send),
    ) -> LlmFuture<'a>;
}

/// Provider-independent streamed text with bounded reasoning-prefix handling.
pub async fn complete_visible(
    provider: &dyn LlmProvider,
    request: LlmRequest,
    cancel: CancellationToken,
    emit: &mut (dyn FnMut(&str) + Send),
) -> Result<String, LlmError> {
    let mut filter = thinking::ThinkStripper::new();
    let mut text = String::new();
    let mut failure = None;
    let mut received = false;
    let response = provider
        .complete(request, cancel, &mut |part| {
            received = true;
            match filter.push(part) {
                Ok(delta) => {
                    text.push_str(&delta);
                    emit(&delta);
                }
                Err(error) => {
                    failure = Some(error);
                }
            }
        })
        .await?;
    if let Some(error) = failure {
        return Err(error);
    }
    // Also accept a non-streaming provider that returns only its final response.
    if !received {
        let delta = filter.push(&response.text)?;
        text.push_str(&delta);
        emit(&delta);
    }
    let delta = filter.finish()?;
    text.push_str(&delta);
    emit(&delta);
    if text.trim().is_empty() {
        return Err(LlmError::InvalidResponse);
    }
    Ok(text)
}
