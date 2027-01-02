use super::{LlmContentPart, LlmError, LlmFuture, LlmProvider, LlmRequest, LlmResponse, LlmRole};
use tokio_util::sync::CancellationToken;

pub struct GeminiProvider {
    base_url: String,
    key: zeroize::Zeroizing<String>,
    timeout: std::time::Duration,
}

impl GeminiProvider {
    pub fn new(base_url: impl Into<String>, key: impl Into<String>) -> Self {
        Self::with_secret(base_url, zeroize::Zeroizing::new(key.into()))
    }

    pub(crate) fn with_secret(
        base_url: impl Into<String>,
        key: zeroize::Zeroizing<String>,
    ) -> Self {
        Self {
            base_url: base_url.into(),
            key,
            timeout: std::time::Duration::from_secs(30),
        }
    }

    pub fn with_timeout(mut self, timeout: std::time::Duration) -> Self {
        self.timeout = timeout;
        self
    }
}

impl LlmProvider for GeminiProvider {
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
            if request.model.trim().is_empty()
                || !request
                    .model
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
            {
                return Err(LlmError::InvalidRequest);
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
            let path = format!(
                "{}/v1beta/models/{}:{}",
                url.path().trim_end_matches('/'),
                request.model,
                if request.stream {
                    "streamGenerateContent"
                } else {
                    "generateContent"
                }
            );
            url.set_path(&path);
            if request.stream {
                url.set_query(Some("alt=sse"));
            }
            let mut contents = Vec::new();
            let mut system = Vec::new();
            for message in request.messages {
                let mut parts = Vec::new();
                for part in message.content {
                    match part {
                        LlmContentPart::Text(text) => parts.push(serde_json::json!({"text":text})),
                        LlmContentPart::ImageDataUrl { url, .. } => {
                            let (header, data) =
                                url.split_once(',').ok_or(LlmError::InvalidRequest)?;
                            let mime = header
                                .strip_prefix("data:")
                                .and_then(|v| v.strip_suffix(";base64"))
                                .ok_or(LlmError::InvalidRequest)?;
                            if !matches!(mime, "image/png" | "image/jpeg" | "image/webp")
                                || data.is_empty()
                            {
                                return Err(LlmError::InvalidRequest);
                            }
                            parts.push(
                                serde_json::json!({"inline_data":{"mime_type":mime,"data":data}}),
                            );
                        }
                    }
                }
                match message.role {
                    LlmRole::System => system.extend(parts),
                    LlmRole::User => {
                        contents.push(serde_json::json!({"role":"user","parts":parts}))
                    }
                    LlmRole::Assistant => {
                        contents.push(serde_json::json!({"role":"model","parts":parts}))
                    }
                }
            }
            let mut body = serde_json::json!({"contents":contents});
            if !system.is_empty() {
                body["system_instruction"] = serde_json::json!({"parts":system});
            }
            if request.response_format == super::LlmResponseFormat::JsonObject {
                body["generationConfig"]["responseMimeType"] =
                    serde_json::json!("application/json");
            }
            if let Some(t) = request.temperature {
                body["generationConfig"]["temperature"] = serde_json::json!(t);
            }
            if let Some(max) = request.max_tokens {
                body["generationConfig"]["maxOutputTokens"] = serde_json::json!(max);
            }
            let client = super::shared_http_client()?;
            let call = client
                .post(url)
                .header("x-goog-api-key", &*self.key)
                .json(&body)
                .send();
            let mut response = tokio::select! {
                _ = cancel.cancelled() => return Err(LlmError::Cancelled),
                result = tokio::time::timeout(self.timeout, call) => match result { Ok(Ok(r)) => r, Ok(Err(e)) if e.is_timeout() => return Err(LlmError::Timeout), Ok(Err(_)) => return Err(LlmError::Network), Err(_) => return Err(LlmError::Timeout) }
            };
            match response.status().as_u16() {
                200 => (),
                401 | 403 => return Err(LlmError::AuthFailed),
                429 => return Err(LlmError::QuotaOrRateLimited),
                400 | 422 => return Err(LlmError::InvalidRequest),
                _ => return Err(LlmError::InvalidResponse),
            }
            if !request.stream {
                let mut bytes = Vec::new();
                loop {
                    let chunk = tokio::select! {
                        _ = cancel.cancelled() => return Err(LlmError::Cancelled),
                        result = tokio::time::timeout(self.timeout, response.chunk()) => result.map_err(|_| LlmError::Timeout)?.map_err(|e| if e.is_timeout() { LlmError::Timeout } else { LlmError::Network })?,
                    };
                    let Some(chunk) = chunk else {
                        break;
                    };
                    bytes.extend_from_slice(&chunk);
                    if bytes.len() > 512 * 1024 {
                        return Err(LlmError::InvalidResponse);
                    }
                }
                let value: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|_| LlmError::InvalidResponse)?;
                if value.get("error").is_some()
                    || value.pointer("/candidates/0/finishReason").is_none()
                {
                    return Err(LlmError::InvalidResponse);
                }
                let parts = value
                    .pointer("/candidates/0/content/parts")
                    .and_then(|v| v.as_array())
                    .ok_or(LlmError::InvalidResponse)?;
                let output: String = parts
                    .iter()
                    .filter_map(|p| p.get("text").and_then(|v| v.as_str()))
                    .collect();
                if output.trim().is_empty() || output.len() > 128 * 1024 {
                    return Err(LlmError::InvalidResponse);
                }
                return Ok(LlmResponse { text: output });
            }
            let mut raw = Vec::new();
            let mut frame = String::new();
            let mut output = String::new();
            let mut finished = false;
            let mut total = 0usize;
            loop {
                let chunk = tokio::select! {
                    _ = cancel.cancelled() => return Err(LlmError::Cancelled),
                    result = tokio::time::timeout(self.timeout, response.chunk()) => match result { Ok(Ok(c)) => c, Ok(Err(e)) if e.is_timeout() => return Err(LlmError::Timeout), Ok(Err(_)) => return Err(LlmError::Network), Err(_) => return Err(LlmError::Timeout) }
                };
                let Some(chunk) = chunk else { break };
                total += chunk.len();
                if total > 512 * 1024 {
                    return Err(LlmError::InvalidResponse);
                }
                raw.extend_from_slice(&chunk);
                while let Some(end) = raw.iter().position(|b| *b == b'\n') {
                    let line: Vec<_> = raw.drain(..=end).collect();
                    let line = std::str::from_utf8(&line)
                        .map_err(|_| LlmError::InvalidResponse)?
                        .trim_end_matches(['\r', '\n']);
                    if let Some(data) = line.strip_prefix("data:") {
                        if !frame.is_empty() {
                            frame.push('\n');
                        }
                        frame.push_str(data.strip_prefix(' ').unwrap_or(data));
                    } else if line.is_empty() && !frame.is_empty() {
                        let value: serde_json::Value =
                            serde_json::from_str(&frame).map_err(|_| LlmError::InvalidResponse)?;
                        frame.clear();
                        if value.get("error").is_some() {
                            return Err(LlmError::InvalidResponse);
                        }
                        if let Some(parts) = value
                            .pointer("/candidates/0/content/parts")
                            .and_then(|v| v.as_array())
                        {
                            for text in parts
                                .iter()
                                .filter_map(|part| part.get("text").and_then(|v| v.as_str()))
                            {
                                output.push_str(text);
                                if output.len() > 128 * 1024 {
                                    return Err(LlmError::InvalidResponse);
                                }
                                on_delta(text);
                            }
                        }
                        if value
                            .pointer("/candidates/0/finishReason")
                            .and_then(|v| v.as_str())
                            .is_some()
                        {
                            finished = true;
                        }
                    }
                }
            }
            if !finished || output.trim().is_empty() || !raw.is_empty() || !frame.is_empty() {
                return Err(LlmError::InvalidResponse);
            }
            Ok(LlmResponse { text: output })
        })
    }
}
