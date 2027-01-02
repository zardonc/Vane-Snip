use vane_core::recognition::{
    DefaultRecognition, RecognitionMode, RecognitionSettings, RecognizedType,
};

#[test]
fn legacy_last_used_text_stays_local_but_explicit_ai_default_is_retained() {
    let legacy: RecognitionSettings =
        serde_json::from_str(r#"{"default_action":"LastUsed","last_used":{"Builtin":"Text"}}"#)
            .unwrap();
    assert_eq!(legacy.default_mode(), RecognitionMode::Text);
    let explicit: RecognitionSettings =
        serde_json::from_str(r#"{"default_action":{"Builtin":"Text"}}"#).unwrap();
    assert_eq!(
        explicit.default_mode(),
        RecognitionMode::Preset(RecognizedType::Text)
    );
}

#[test]
fn slot_one_commits_provider_and_profile_together_and_rejects_dangling_routes() {
    use vane_core::{
        config::{ModelProfile, ModelProtocol, SettingsDatabase},
        settings::{SettingsService, TranslationChannel},
    };
    let dir = tempfile::tempdir().unwrap();
    let db = SettingsDatabase::open(dir.path()).unwrap();
    let observer = SettingsService::new(SettingsDatabase::open(dir.path()).unwrap()).unwrap();
    db.save_model_profile(&ModelProfile {
        id: "local".into(),
        name: "Local".into(),
        protocol: ModelProtocol::OpenAiCompatible,
        base_url: "http://localhost:11434/v1".into(),
        default_model: "fixture".into(),
        timeout_seconds: 2,
        temperature: None,
    })
    .unwrap();
    let mut service = SettingsService::new(db.clone()).unwrap();
    service
        .select_translation_route(TranslationChannel::Model, Some("local"))
        .unwrap();
    assert_eq!(
        observer.current().translation.channel,
        TranslationChannel::Model
    );
    assert_eq!(
        db.model_routes().unwrap().translation.unwrap().profile_id,
        "local"
    );
    for channel in [
        TranslationChannel::Google,
        TranslationChannel::Microsoft,
        TranslationChannel::DeepLFree,
        TranslationChannel::DeepLPro,
    ] {
        service.select_translation_route(channel, None).unwrap();
        assert_eq!(observer.current().translation.channel, channel);
    }
    assert!(
        service
            .select_translation_route(TranslationChannel::Model, Some("deleted"))
            .is_err()
    );
    assert_eq!(
        observer.current().translation.channel,
        TranslationChannel::DeepLPro
    );
    assert_eq!(
        db.model_routes().unwrap().translation.unwrap().profile_id,
        "local"
    );
}

#[test]
fn transactional_section_updates_preserve_concurrent_edits_and_external_commits() {
    use vane_core::config::SettingsDatabase;
    let dir = tempfile::tempdir().unwrap();
    let db = SettingsDatabase::open(dir.path()).unwrap();
    let first = db.clone();
    let second = SettingsDatabase::open(dir.path()).unwrap();
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let other = barrier.clone();
    let worker = std::thread::spawn(move || {
        other.wait();
        first
            .update_application(|s| {
                s.recognition.image.max_dimension = 777;
                Ok(())
            })
            .unwrap();
    });
    barrier.wait();
    second
        .update_application(|s| {
            s.translation.target = "fr".into();
            Ok(())
        })
        .unwrap();
    worker.join().unwrap();
    let saved = db.load_application().unwrap();
    assert_eq!(saved.recognition.image.max_dimension, 777);
    assert_eq!(saved.translation.target, "fr");
    let external = rusqlite::Connection::open(dir.path().join("settings.sqlite3")).unwrap();
    let mut changed = saved;
    changed.translation.target = "de".into();
    external
        .execute(
            "UPDATE application_settings SET value=?1 WHERE id=1",
            [serde_json::to_string(&changed).unwrap()],
        )
        .unwrap();
    assert_eq!(
        db.load_application().unwrap().translation.target,
        "de",
        "external commits must invalidate the shared cache"
    );
}

#[test]
fn last_used_retains_offline_ocr_across_persistence() {
    let mut settings = RecognitionSettings {
        default_action: DefaultRecognition::LastUsed,
        ..Default::default()
    };
    settings.remember(RecognitionMode::Text);
    let saved = serde_json::to_string(&settings).unwrap();
    let loaded: RecognitionSettings = serde_json::from_str(&saved).unwrap();
    assert_eq!(
        loaded.default_mode(),
        RecognitionMode::Text,
        "last used offline OCR must never become a remote AI preset"
    );
    settings.remember(RecognitionMode::Preset(RecognizedType::Text));
    assert_eq!(
        settings.default_mode(),
        RecognitionMode::Preset(RecognizedType::Text)
    );
}

#[test]
fn last_used_retains_offline_ocr_in_memory() {
    let mut settings = RecognitionSettings {
        default_action: DefaultRecognition::LastUsed,
        ..Default::default()
    };
    settings.remember(RecognitionMode::Text);
    assert_eq!(settings.default_mode(), RecognitionMode::Text);
}

struct ThinkingProvider;
impl vane_core::llm::LlmProvider for ThinkingProvider {
    fn complete<'a>(
        &'a self,
        request: vane_core::llm::LlmRequest,
        _: tokio_util::sync::CancellationToken,
        emit: &'a mut (dyn FnMut(&str) + Send),
    ) -> vane_core::llm::LlmFuture<'a> {
        Box::pin(async move {
            let detecting = request.messages[0].content.iter().any(|part| matches!(part,
                vane_core::llm::LlmContentPart::Text(text) if text.contains("Identify the language")));
            if detecting {
                assert!(
                    request.max_tokens.is_none_or(|n| n >= 1024),
                    "detection must leave room for reasoning"
                );
            } else {
                emit("译文");
            }
            Ok(vane_core::llm::LlmResponse {
                text: if detecting {
                    "<think>Language reasoning</think>en"
                } else {
                    "译文"
                }
                .into(),
            })
        })
    }
}

#[tokio::test]
async fn auto_detection_accepts_reasoning_before_language_code() {
    use vane_core::translation::*;
    let output = translate_with_model(
        &ThinkingProvider,
        "test",
        None,
        TranslationRequest {
            text: "Hello".into(),
            source: "auto".into(),
            target: "zh-CN".into(),
            alternate_target: "en".into(),
        },
        std::time::Duration::from_secs(1),
        tokio_util::sync::CancellationToken::new(),
        &mut |_| {},
    )
    .await
    .unwrap();
    assert_eq!(output.text, "译文");
    assert_eq!(output.source, "en");
}

#[tokio::test]
async fn short_multiline_translation_is_one_context_preserving_request() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use vane_core::translation::*;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut data = [0; 8192];
        let n = socket.read(&mut data).await.unwrap();
        let request = String::from_utf8_lossy(&data[..n]);
        let whole_text = request.contains("q=first%0Asecond%0Athird");
        let body = r#"[[["译文","first\nsecond\nthird"]],null,"en"]"#;
        socket
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .await
            .unwrap();
        whole_text
    });
    let service = TranslationService::quick_at(
        QuickProvider::Google,
        format!("http://{address}"),
        std::time::Duration::from_secs(1),
    )
    .unwrap();
    let output = service
        .translate(
            TranslationRequest {
                text: "first\nsecond\nthird".into(),
                source: "en".into(),
                target: "zh-CN".into(),
                alternate_target: "en".into(),
            },
            tokio_util::sync::CancellationToken::new(),
            &mut |_| {},
        )
        .await;
    assert!(
        server.await.unwrap(),
        "short OCR text must be sent intact, including line breaks"
    );
    assert_eq!(output.unwrap().text, "译文");
}

struct ImageProvider;
impl vane_core::llm::LlmProvider for ImageProvider {
    fn complete<'a>(
        &'a self,
        request: vane_core::llm::LlmRequest,
        _: tokio_util::sync::CancellationToken,
        emit: &'a mut (dyn FnMut(&str) + Send),
    ) -> vane_core::llm::LlmFuture<'a> {
        Box::pin(async move {
            use base64::Engine as _;
            let urls: Vec<_> = request
                .messages
                .iter()
                .flat_map(|m| &m.content)
                .filter_map(|p| match p {
                    vane_core::llm::LlmContentPart::ImageDataUrl { url, .. } => Some(url),
                    _ => None,
                })
                .collect();
            assert_eq!(
                urls.len(),
                1,
                "single-image model must receive exactly one image"
            );
            if request.messages.len() > 1 {
                assert!(
                    urls[0].starts_with("data:image/jpeg;base64,"),
                    "screenshot translation must use the bounded recognition encoder"
                );
                let data = base64::engine::general_purpose::STANDARD
                    .decode(urls[0].split_once(',').unwrap().1)
                    .unwrap();
                let image = image::load_from_memory(&data).unwrap().to_rgb8();
                assert!(image.width() <= 2048 && image.height() <= 2048);
                assert!(
                    image.get_pixel(0, 0).0.iter().all(|v| *v > 245),
                    "transparent pixels must be white"
                );
            }
            emit("OK");
            Ok(vane_core::llm::LlmResponse { text: "OK".into() })
        })
    }
}

#[tokio::test]
async fn vision_probe_supports_single_image_models() {
    let result = vane_core::llm::probe::run(
        &ImageProvider,
        "test",
        true,
        tokio_util::sync::CancellationToken::new(),
    )
    .await
    .unwrap();
    assert!(result.passed);
}

#[tokio::test]
async fn screenshot_translation_bounds_and_mattes_its_upload() {
    use vane_core::translation::*;
    let output = translate_image_with_model(
        &ImageProvider,
        "test",
        None,
        ImageTranslationRequest {
            encoding: Default::default(),
            image: vane_core::ports::Raster {
                width: 2100,
                height: 2,
                rgba: vec![0; 2100 * 2 * 4],
            },
            source: "en".into(),
            target: "zh-CN".into(),
            alternate_target: "en".into(),
        },
        std::time::Duration::from_secs(2),
        tokio_util::sync::CancellationToken::new(),
        &mut |_| {},
    )
    .await
    .unwrap();
    assert_eq!(output, "OK");
}

#[derive(Debug)]
struct MissingLanguages;
impl std::fmt::Display for MissingLanguages {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("missing languages")
    }
}
impl std::error::Error for MissingLanguages {}
struct MissingLanguageEngine;
impl vane_core::recognition::TextEngine for MissingLanguageEngine {
    fn recognize(
        &self,
        _: image::GrayImage,
        _: tokio_util::sync::CancellationToken,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<
                    Output = anyhow::Result<vane_core::recognition::TextRecognition>,
                > + Send,
        >,
    > {
        Box::pin(async { Err(anyhow::Error::new(MissingLanguages).context("native OCR wrapper")) })
    }
}

#[tokio::test]
async fn screenshot_translation_retains_typed_ocr_failures() {
    use vane_core::translation::*;
    let service = TranslationService::quick_at(
        QuickProvider::Google,
        "http://127.0.0.1:1".into(),
        std::time::Duration::from_secs(1),
    )
    .unwrap();
    let mut screenshot = ScreenshotTranslation::new(service);
    let error = screenshot
        .start(
            vane_core::ports::Raster {
                width: 2,
                height: 2,
                rgba: vec![255; 16],
            },
            std::sync::Arc::new(MissingLanguageEngine),
            TranslationRequest {
                text: String::new(),
                source: "auto".into(),
                target: "zh-CN".into(),
                alternate_target: "en".into(),
            },
            &mut |_| {},
        )
        .await
        .err()
        .expect("OCR must fail");
    let typed = (&error as &dyn std::any::Any)
        .downcast_ref::<anyhow::Error>()
        .expect("OCR failures must retain their error type until presentation");
    assert!(typed.is::<MissingLanguages>());
}
