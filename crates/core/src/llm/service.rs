use super::{
    LlmError, LlmProvider,
    anthropic::AnthropicProvider,
    gemini::GeminiProvider,
    openai_compatible::{OpenAiCompatibleProvider, is_loopback_base_url},
};
use crate::{
    config::{ModelProfile, ModelProtocol, SettingsDatabase},
    credentials::SecretStore,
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
    pub is_local: bool,
    pub has_key: bool,
    pub provider: Box<dyn LlmProvider>,
}

pub struct ModelService<'a> {
    database: &'a SettingsDatabase,
    credentials: &'a dyn SecretStore,
}

impl<'a> ModelService<'a> {
    pub fn new(database: &'a SettingsDatabase, credentials: &'a dyn SecretStore) -> Self {
        Self {
            database,
            credentials,
        }
    }

    pub fn resolve(&self, slot: TaskSlot) -> Result<ResolvedModel, LlmError> {
        self.resolve_slot_with_factory(slot, Self::provider)
    }

    fn resolve_slot_with_factory(
        &self,
        slot: TaskSlot,
        make_provider: impl FnOnce(&ModelProfile, zeroize::Zeroizing<String>) -> Box<dyn LlmProvider>,
    ) -> Result<ResolvedModel, LlmError> {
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
        self.resolve_with_factory(
            &route.profile_id,
            route.model_override.as_deref(),
            make_provider,
        )
    }

    pub fn resolve_profile(
        &self,
        profile_id: &str,
        model_override: Option<&str>,
    ) -> Result<ResolvedModel, LlmError> {
        self.resolve_with_factory(profile_id, model_override, Self::provider)
    }

    fn resolve_with_factory(
        &self,
        profile_id: &str,
        model_override: Option<&str>,
        make_provider: impl FnOnce(&ModelProfile, zeroize::Zeroizing<String>) -> Box<dyn LlmProvider>,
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
        let mut key = zeroize::Zeroizing::new(String::new());
        if let Some(value) = secret.as_ref() {
            key.push_str(std::str::from_utf8(value).map_err(|_| LlmError::CredentialUnreadable)?);
        }
        drop(secret);
        let has_key = !key.is_empty();
        let provider = make_provider(&profile, key);
        Ok(ResolvedModel {
            model: model_override
                .map(str::to_owned)
                .unwrap_or(profile.default_model),
            temperature: profile.temperature,
            is_local: profile.protocol == ModelProtocol::OpenAiCompatible
                && is_loopback_base_url(&profile.base_url),
            has_key,
            provider,
        })
    }

    fn provider(profile: &ModelProfile, key: zeroize::Zeroizing<String>) -> Box<dyn LlmProvider> {
        let timeout = std::time::Duration::from_secs(profile.timeout_seconds);
        match profile.protocol {
            ModelProtocol::OpenAi => Box::new(
                OpenAiCompatibleProvider::official_with_secret(profile.base_url.clone(), key)
                    .with_timeout(timeout),
            ),
            ModelProtocol::OpenAiCompatible => Box::new(
                OpenAiCompatibleProvider::with_secret(profile.base_url.clone(), key)
                    .with_timeout(timeout),
            ),
            ModelProtocol::Anthropic => Box::new(
                AnthropicProvider::with_secret(profile.base_url.clone(), key).with_timeout(timeout),
            ),
            ModelProtocol::Gemini => Box::new(
                GeminiProvider::with_secret(profile.base_url.clone(), key).with_timeout(timeout),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::llm::{
        CancellationToken, LlmContentPart, LlmMessage, LlmRequest, LlmResponseFormat,
    };
    use crate::{
        config::{ModelProfile, ModelProtocol, SettingsDatabase},
        llm::service::*,
    };
    #[derive(Default)]
    struct MemorySecrets(std::cell::RefCell<std::collections::BTreeMap<String, Vec<u8>>>);
    impl MemorySecrets {
        fn new(_: &std::path::Path) -> Result<Self, String> {
            Ok(Self::default())
        }
        fn write(&self, slot: &str, secret: &[u8]) -> Result<(), String> {
            self.0.borrow_mut().insert(slot.into(), secret.to_vec());
            Ok(())
        }
    }
    impl crate::credentials::SecretStore for MemorySecrets {
        fn read(&self, slot: &str) -> Result<Option<zeroize::Zeroizing<Vec<u8>>>, String> {
            Ok(self
                .0
                .borrow()
                .get(slot)
                .cloned()
                .map(zeroize::Zeroizing::new))
        }
    }
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn saved_profiles_and_dpapi_credentials_drive_all_four_wire_adapters() {
        let root = tempfile::tempdir().unwrap();
        let db = SettingsDatabase::open(root.path()).unwrap();
        let credentials = MemorySecrets::new(root.path()).unwrap();
        for (index, protocol, case, path) in [
            ModelProtocol::OpenAi,
            ModelProtocol::Anthropic,
            ModelProtocol::Gemini,
            ModelProtocol::OpenAiCompatible,
        ]
        .into_iter()
        .enumerate()
        .flat_map(|(index, protocol)| {
            [
                "/",
                "/v1",
                "/custom/prefix/",
                "/custom/prefix/v1/",
                "/custom/v10",
                "/custom/a%2Fb/v1",
            ]
            .into_iter()
            .enumerate()
            .map(move |(case, path)| (index, protocol.clone(), case, path))
        }) {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let mut profile = ModelProfile {
                id: format!("profile-{index}-{case}"),
                name: "Test".into(),
                protocol: protocol.clone(),
                base_url: format!("{base}{path}"),
                default_model: "model".into(),
                timeout_seconds: 10,
                temperature: None,
            };
            if protocol != ModelProtocol::OpenAiCompatible {
                assert!(db.save_model_profile(&profile).is_err());
                profile.base_url = format!("https://example.com{path}");
            }
            db.save_model_profile(&profile).unwrap();
            db.save_model_routes(&crate::config::ModelRoutes {
                translation: Some(crate::config::ModelRoute {
                    profile_id: profile.id.clone(),
                    model_override: Some("slot-model".into()),
                }),
                ..Default::default()
            })
            .unwrap();
            let service = ModelService::new(&db, &credentials);
            if protocol != ModelProtocol::OpenAiCompatible {
                assert!(matches!(
                    service.resolve_profile(&profile.id, None),
                    Err(LlmError::CredentialMissing)
                ));
                credentials.write(&profile.id, b"fixture-key").unwrap();
            }
            let resolved = if protocol == ModelProtocol::OpenAiCompatible {
                service.resolve(TaskSlot::Translation)
            } else {
                service.resolve_slot_with_factory(TaskSlot::Translation, |saved, key| {
                    let mut transport = saved.clone();
                    // Swap only the origin for the fixture, retaining the persisted path.
                    let saved_url = reqwest::Url::parse(&saved.base_url).unwrap();
                    assert_eq!(saved_url.path(), path);
                    transport.base_url = format!("{base}{}", saved_url.path());
                    ModelService::provider(&transport, key)
                })
            }
            .unwrap();
            let server = tokio::spawn(async move {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                loop {
                    let mut buf = [0u8; 4096];
                    let n = socket.read(&mut buf).await.unwrap();
                    assert_ne!(n, 0);
                    request.extend_from_slice(&buf[..n]);
                    if let Some(end) = request.windows(4).position(|x| x == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&request[..end]);
                        let length: usize = head
                            .lines()
                            .find_map(|s| {
                                s.to_ascii_lowercase()
                                    .strip_prefix("content-length: ")
                                    .and_then(|s| s.parse().ok())
                            })
                            .unwrap();
                        if request.len() >= end + 4 + length {
                            break;
                        }
                    }
                }
                let frame = match index {
                    1 => {
                        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"hello\"}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
                    }
                    2 => {
                        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"hello\"}]},\"finishReason\":\"STOP\"}]}\n\n"
                    }
                    _ => {
                        "data: {\"choices\":[{\"delta\":{\"content\":\"hello\"}}]}\n\ndata: [DONE]\n\n"
                    }
                };
                socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{frame}", frame.len()).as_bytes()).await.unwrap();
                String::from_utf8(request).unwrap()
            });
            assert_eq!(resolved.model, "slot-model");
            let request = LlmRequest {
                model: resolved.model,
                messages: vec![LlmMessage::user_parts(vec![
                    LlmContentPart::Text("read".into()),
                    LlmContentPart::ImageDataUrl {
                        url: "data:image/png;base64,YWJj".into(),
                        detail: None,
                    },
                ])],
                temperature: None,
                max_tokens: Some(32),
                stream: true,
                response_format: LlmResponseFormat::Text,
            };
            let result = resolved
                .provider
                .complete(request, CancellationToken::new(), &mut |_| {})
                .await
                .unwrap();
            assert_eq!(result.text, "hello");
            let sent = server.await.unwrap();
            let (head, body) = sent.split_once("\r\n\r\n").unwrap();
            let head = head.to_ascii_lowercase();
            let body: serde_json::Value = serde_json::from_str(body).unwrap();
            let prefix = path.trim_end_matches('/').to_ascii_lowercase();
            match protocol {
                ModelProtocol::OpenAi | ModelProtocol::OpenAiCompatible => {
                    assert!(
                        head.starts_with(&format!("post {prefix}/chat/completions ")),
                        "{head}"
                    );
                    assert_eq!(
                        body.pointer("/messages/0/content/1/image_url/url")
                            .and_then(|v| v.as_str()),
                        Some("data:image/png;base64,YWJj")
                    );
                }
                ModelProtocol::Anthropic => {
                    let expected = match path {
                        "/" | "/v1" => "/v1/messages",
                        "/custom/prefix/" | "/custom/prefix/v1/" => "/custom/prefix/v1/messages",
                        "/custom/v10" => "/custom/v10/v1/messages",
                        "/custom/a%2Fb/v1" => "/custom/a%2fb/v1/messages",
                        _ => unreachable!(),
                    };
                    assert!(head.starts_with(&format!("post {expected} ")), "{head}");
                    assert!(head.contains("authorization: bearer fixture-key"));
                    assert!(
                        head.lines()
                            .any(|line| line == "anthropic-version: 2026-10-21"),
                        "{head}"
                    );
                    assert_eq!(
                        body.pointer("/messages/0/content/1/source/data")
                            .and_then(|v| v.as_str()),
                        Some("YWJj")
                    );
                }
                ModelProtocol::Gemini => {
                    assert!(
                        head.starts_with(&format!(
                            "post {prefix}/v1beta/models/slot-model:streamgeneratecontent?alt=sse "
                        )),
                        "{head}"
                    );
                    assert!(head.contains("x-goog-api-key: fixture-key"));
                    assert_eq!(
                        body.pointer("/contents/0/parts/1/inline_data/data")
                            .and_then(|v| v.as_str()),
                        Some("YWJj")
                    );
                }
            }
            if index == 3 {
                assert!(!head.contains("authorization:"));
            } else if index == 0 {
                assert!(head.contains("authorization: bearer fixture-key"));
            }
        }
    }

    #[tokio::test]
    async fn anthropic_rejects_empty_trailing_segments_and_preserves_internal_double_slash() {
        let root = tempfile::tempdir().unwrap();
        let db = SettingsDatabase::open(root.path()).unwrap();
        for bad in [
            "https://example.com/proxy//",
            "https://example.com/proxy//v1",
            "https://example.com/proxy//v1/",
            "https://example.com//v1",
            "https://example.com/proxy/v1//",
        ] {
            let err = AnthropicProvider::new(bad, "fixture-key")
                .complete(
                    LlmRequest {
                        model: "model".into(),
                        messages: vec![LlmMessage::user_text("hi")],
                        temperature: None,
                        max_tokens: Some(8),
                        stream: true,
                        response_format: LlmResponseFormat::Text,
                    },
                    CancellationToken::new(),
                    &mut |_| {},
                )
                .await
                .unwrap_err();
            assert_eq!(err, LlmError::InvalidRequest, "{bad}");

            let profile = ModelProfile {
                id: "bad-anthropic".into(),
                name: "Bad".into(),
                protocol: ModelProtocol::Anthropic,
                base_url: bad.into(),
                default_model: "model".into(),
                timeout_seconds: 10,
                temperature: None,
            };
            let err = db.save_model_profile(&profile).unwrap_err().to_string();
            assert!(err.contains("empty path segments"), "{bad}: {err}");
        }

        // Encoded slash and internal double slash before a final /v1 are preserved verbatim.
        for (path, expected) in [
            ("/proxy//nested/v1", "/proxy//nested/v1/messages"),
            ("/proxy/a%2Fb/v1/", "/proxy/a%2fb/v1/messages"),
            ("/proxy/v1/v1", "/proxy/v1/v1/messages"),
        ] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let server = tokio::spawn(async move {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                loop {
                    let mut buf = [0u8; 4096];
                    let n = socket.read(&mut buf).await.unwrap();
                    assert_ne!(n, 0);
                    request.extend_from_slice(&buf[..n]);
                    if let Some(end) = request.windows(4).position(|x| x == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&request[..end]);
                        let length: usize = head
                            .lines()
                            .find_map(|s| {
                                s.to_ascii_lowercase()
                                    .strip_prefix("content-length: ")
                                    .and_then(|s| s.parse().ok())
                            })
                            .unwrap();
                        if request.len() >= end + 4 + length {
                            break;
                        }
                    }
                }
                let frame = "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"ok\"}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n";
                socket
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{frame}",
                            frame.len()
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
                String::from_utf8(request).unwrap()
            });
            let result = AnthropicProvider::new(format!("{base}{path}"), "fixture-key")
                .complete(
                    LlmRequest {
                        model: "model".into(),
                        messages: vec![LlmMessage::user_text("hi")],
                        temperature: None,
                        max_tokens: Some(8),
                        stream: true,
                        response_format: LlmResponseFormat::Text,
                    },
                    CancellationToken::new(),
                    &mut |_| {},
                )
                .await
                .unwrap();
            assert_eq!(result.text, "ok");
            let sent = server.await.unwrap();
            let head = sent.split_once("\r\n\r\n").unwrap().0.to_ascii_lowercase();
            assert!(head.starts_with(&format!("post {expected} ")), "{head}");
            assert!(head.contains("authorization: bearer fixture-key"), "{head}");
        }
    }

    #[tokio::test]
    async fn openai_compatible_sends_saved_dpapi_bearer_key() {
        let root = tempfile::tempdir().unwrap();
        let db = SettingsDatabase::open(root.path()).unwrap();
        let credentials = MemorySecrets::new(root.path()).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/custom/v1", listener.local_addr().unwrap());
        let profile = ModelProfile {
            id: "compat-auth".into(),
            name: "Compat Auth".into(),
            protocol: ModelProtocol::OpenAiCompatible,
            base_url: base,
            default_model: "local-model".into(),
            timeout_seconds: 10,
            temperature: None,
        };
        db.save_model_profile(&profile).unwrap();
        credentials.write(&profile.id, b"compat-secret").unwrap();
        let resolved = ModelService::new(&db, &credentials)
            .resolve_profile(&profile.id, None)
            .unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            loop {
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.unwrap();
                assert_ne!(n, 0);
                request.extend_from_slice(&buf[..n]);
                if let Some(end) = request.windows(4).position(|x| x == b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&request[..end]);
                    let length: usize = head
                        .lines()
                        .find_map(|s| {
                            s.to_ascii_lowercase()
                                .strip_prefix("content-length: ")
                                .and_then(|s| s.parse().ok())
                        })
                        .unwrap();
                    if request.len() >= end + 4 + length {
                        break;
                    }
                }
            }
            let frame =
                "data: {\"choices\":[{\"delta\":{\"content\":\"ok\"}}]}\n\ndata: [DONE]\n\n";
            socket
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{frame}",
                        frame.len()
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
            String::from_utf8(request).unwrap()
        });
        let result = resolved
            .provider
            .complete(
                LlmRequest {
                    model: resolved.model,
                    messages: vec![LlmMessage::user_text("hi")],
                    temperature: None,
                    max_tokens: Some(8),
                    stream: true,
                    response_format: LlmResponseFormat::Text,
                },
                CancellationToken::new(),
                &mut |_| {},
            )
            .await
            .unwrap();
        assert_eq!(result.text, "ok");
        let sent = server.await.unwrap();
        let head = sent.split_once("\r\n\r\n").unwrap().0.to_ascii_lowercase();
        assert!(
            head.starts_with("post /custom/v1/chat/completions "),
            "{head}"
        );
        assert!(
            head.contains("authorization: bearer compat-secret"),
            "{head}"
        );
    }
}
