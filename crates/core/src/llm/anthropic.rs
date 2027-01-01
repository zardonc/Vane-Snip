use super::{LlmContentPart, LlmError, LlmFuture, LlmProvider, LlmRequest, LlmResponse, LlmRole};
use anthropic::types::messages::{
    Base64ImageSourceMediaType, ContentBlockDelta, ContentBlockParam, ImageBlockParamSource,
    MessageContentParam, MessageCreateParams, MessageParam, MessageStreamEvent,
};
use tokio_util::sync::CancellationToken;

pub struct AnthropicProvider {
    base_url: String,
    key: zeroize::Zeroizing<String>,
    timeout: std::time::Duration,
}

impl AnthropicProvider {
    pub fn new(base_url: impl Into<String>, key: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into(),
            key: zeroize::Zeroizing::new(key.into()),
            timeout: std::time::Duration::from_secs(30),
        }
    }
    pub fn with_timeout(mut self, timeout: std::time::Duration) -> Self {
        self.timeout = timeout;
        self
    }
}

fn call_error(error: anthropic::CallError) -> LlmError {
    match error {
        anthropic::CallError::Api(error) => match error.status().as_u16() {
            401 | 403 => LlmError::AuthFailed,
            429 => LlmError::QuotaOrRateLimited,
            400 | 422 => LlmError::InvalidRequest,
            _ => LlmError::InvalidResponse,
        },
        anthropic::CallError::Timeout(_) => LlmError::Timeout,
        anthropic::CallError::Connection(_) => LlmError::NetworkOrTimeout,
        anthropic::CallError::Request(_) => LlmError::InvalidRequest,
        _ => LlmError::InvalidResponse,
    }
}

impl LlmProvider for AnthropicProvider {
    fn complete<'a>(
        &'a self,
        request: LlmRequest,
        cancel: CancellationToken,
        on_delta: &'a mut (dyn FnMut(&str) + Send),
    ) -> LlmFuture<'a> {
        Box::pin(async move {
            if cancel.is_cancelled() {
                return Err(LlmError::Cancelled);
            }
            if self.key.is_empty() {
                return Err(LlmError::CredentialMissing);
            }
            let mut url =
                reqwest::Url::parse(&self.base_url).map_err(|_| LlmError::InvalidRequest)?;
            if url.host_str().is_none()
                || !url.username().is_empty()
                || url.password().is_some()
                || url.query().is_some()
                || url.fragment().is_some()
                || !(url.scheme() == "https"
                    || (url.scheme() == "http"
                        && super::openai_compatible::is_loopback_base_url(&self.base_url)))
            {
                return Err(LlmError::InvalidRequest);
            }
            // The SDK appends /v1/messages. Accept either an SDK-style base or
            // a base ending in /v1, without dropping any preceding proxy path.
            let path = url.path().trim_end_matches('/');
            if let Some(prefix) = path.strip_suffix("/v1") {
                let prefix = prefix.to_owned();
                url.set_path(&prefix);
            }
            if request.model.trim().is_empty() {
                return Err(LlmError::Unconfigured);
            }
            let mut messages = Vec::new();
            let mut system = Vec::new();
            for message in request.messages {
                if message.role == LlmRole::System {
                    for part in message.content {
                        match part {
                            LlmContentPart::Text(text) => system.push(text),
                            _ => return Err(LlmError::InvalidRequest),
                        }
                    }
                    continue;
                }
                let mut parts = Vec::new();
                for part in message.content {
                    match part {
                        LlmContentPart::Text(text) => parts.push(ContentBlockParam::text(text)),
                        LlmContentPart::ImageDataUrl { url, .. } => {
                            let (header, data) =
                                url.split_once(',').ok_or(LlmError::InvalidRequest)?;
                            let mime = header
                                .strip_prefix("data:")
                                .and_then(|h| h.strip_suffix(";base64"))
                                .ok_or(LlmError::InvalidRequest)?;
                            if !matches!(
                                mime,
                                "image/png" | "image/jpeg" | "image/webp" | "image/gif"
                            ) || data.is_empty()
                            {
                                return Err(LlmError::InvalidRequest);
                            }
                            let media = match mime {
                                "image/png" => Base64ImageSourceMediaType::Png,
                                "image/jpeg" => Base64ImageSourceMediaType::Jpeg,
                                "image/webp" => Base64ImageSourceMediaType::WebP,
                                _ => Base64ImageSourceMediaType::Gif,
                            };
                            parts.push(ContentBlockParam::image(ImageBlockParamSource::base64(
                                data, media,
                            )));
                        }
                    }
                }
                match message.role {
                    LlmRole::System => return Err(LlmError::InvalidRequest),
                    LlmRole::User => {
                        messages.push(MessageParam::user(MessageContentParam::Blocks(parts)))
                    }
                    LlmRole::Assistant => {
                        messages.push(MessageParam::assistant(MessageContentParam::Blocks(parts)))
                    }
                }
            }
            let mut params = MessageCreateParams::new(
                request.model,
                messages,
                i64::from(request.max_tokens.unwrap_or(1024)),
            );
            if !system.is_empty() {
                params = params.system(system.join("\n"));
            }
            if let Some(value) = request.temperature {
                params = params.extra_field("temperature", f64::from(value));
            }
            let http = super::shared_http_client()?;
            let client = anthropic::Client::builder()
                .api_key(self.key.to_string())
                .base_url(url.as_str())
                .http_client(http)
                .timeout(self.timeout)
                .read_timeout(self.timeout)
                .max_retries(0)
                .max_redirects(0)
                .build()
                .map_err(|_| LlmError::InvalidRequest)?;
            let mut stream = tokio::select! { _ = cancel.cancelled() => return Err(LlmError::Cancelled), result = client.messages().create_stream(params) => result.map_err(call_error)? };
            let mut output = String::new();
            let mut finished = false;
            loop {
                let event = tokio::select! { _ = cancel.cancelled() => return Err(LlmError::Cancelled), result = stream.try_next() => result.map_err(|error| match error { anthropic::error::StreamError::Timeout(_) => LlmError::Timeout, anthropic::error::StreamError::Connection(_) => LlmError::NetworkOrTimeout, _ => LlmError::InvalidResponse })? };
                let Some(event) = event else { break };
                match event {
                    MessageStreamEvent::ContentBlockDelta(event) => {
                        if let ContentBlockDelta::Text(text) = event.delta {
                            output.push_str(&text.text);
                            if output.len() > 128 * 1024 {
                                return Err(LlmError::InvalidResponse);
                            }
                            on_delta(&text.text);
                        }
                    }
                    MessageStreamEvent::MessageStop(_) => {
                        finished = true;
                        break;
                    }
                    _ => (),
                }
            }
            if !finished || output.trim().is_empty() {
                return Err(LlmError::InvalidResponse);
            }
            Ok(LlmResponse { text: output })
        })
    }
}
