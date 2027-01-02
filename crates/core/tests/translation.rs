use std::time::Duration;
use tokio_util::sync::CancellationToken;
use vane_core::translation::{QuickProvider, TranslationRequest, TranslationService};

async fn read_complete_request(socket: &mut tokio::net::TcpStream) -> Vec<u8> {
    use tokio::io::AsyncReadExt;
    let mut data = Vec::new();
    loop {
        let mut buf = [0; 4096];
        let n = socket.read(&mut buf).await.unwrap();
        assert_ne!(n, 0, "request ended before its body");
        data.extend_from_slice(&buf[..n]);
        if let Some(end) = data.windows(4).position(|v| v == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&data[..end]);
            let len = head
                .lines()
                .find_map(|line| {
                    let (key, value) = line.split_once(':')?;
                    key.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().unwrap())
                })
                .unwrap();
            if data.len() >= end + 4 + len {
                return data;
            }
        }
    }
}

#[tokio::test]
async fn traditional_chinese_is_distinct_from_simplified() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0; 8192];
        let n = socket.read(&mut buf).await.unwrap();
        assert!(String::from_utf8_lossy(&buf[..n]).contains("tl=zh-TW"));
        let body = r#"[[["繁體","简体"]],null,"zh-CN"]"#;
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
    });
    let service = TranslationService::quick_at(
        QuickProvider::Google,
        format!("http://{address}"),
        Duration::from_secs(1),
    )
    .unwrap();
    let result = service
        .translate(
            TranslationRequest {
                text: "简体".into(),
                source: "zh-Hans".into(),
                target: "zh-TW".into(),
                alternate_target: "en".into(),
            },
            CancellationToken::new(),
            &mut |_| {},
        )
        .await
        .unwrap();
    assert_eq!(result.target, "zh-TW");
    server.await.unwrap();
}

#[tokio::test]
async fn microsoft_and_deepl_distinguish_chinese_scripts_and_variants() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    // Microsoft: zh-Hans -> zh-TW stays zh-Hant; zh-HK -> zh-Hant; zh-SG -> zh-Hans.
    let ms_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ms_addr = ms_listener.local_addr().unwrap();
    let ms_server = tokio::spawn(async move {
        for (expected_from, expected_to, answer, detected) in [
            ("zh-Hans", "zh-Hant", "繁體", "zh-Hans"),
            ("zh-Hans", "zh-Hant", "繁體", "zh-Hans"),
            ("zh-Hant", "zh-Hans", "简体", "zh-Hant"),
        ] {
            let (mut socket, _) = ms_listener.accept().await.unwrap();
            let mut buf = [0; 8192];
            let n = socket.read(&mut buf).await.unwrap();
            let req = String::from_utf8_lossy(&buf[..n]);
            assert!(
                req.contains(&format!("from={expected_from}"))
                    && req.contains(&format!("to={expected_to}")),
                "unexpected Microsoft request: {req}"
            );
            let body = format!(
                r#"[{{"translations":[{{"text":"{answer}"}}],"detectedLanguage":{{"language":"{detected}"}}}}]"#
            );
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
        }
    });
    let ms = TranslationService::quick_at(
        QuickProvider::Microsoft,
        format!("http://{ms_addr}"),
        Duration::from_secs(2),
    )
    .unwrap();
    for (source, target, expected_target) in [
        ("zh-Hans", "zh-TW", "zh-TW"),
        ("zh-SG", "zh-HK", "zh-HK"),
        ("zh-Hant", "zh-CN", "zh-CN"),
    ] {
        let result = ms
            .translate(
                TranslationRequest {
                    text: "测试".into(),
                    source: source.into(),
                    target: target.into(),
                    alternate_target: "en".into(),
                },
                CancellationToken::new(),
                &mut |_| {},
            )
            .await
            .unwrap();
        assert_eq!(result.target, expected_target);
    }
    ms_server.await.unwrap();

    // DeepL: en -> zh-TW/zh-SG maps to ZH-HANT/ZH-HANS, while explicit
    // Simplified <-> Traditional Chinese conversion is rejected instead of
    // returning unchanged text.
    let dl_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dl_addr = dl_listener.local_addr().unwrap();
    let dl_server = tokio::spawn(async move {
        for expected_target in ["ZH-HANT", "ZH-HANS"] {
            let (mut socket, _) = dl_listener.accept().await.unwrap();
            let mut data = Vec::new();
            loop {
                let mut buf = [0; 4096];
                let n = socket.read(&mut buf).await.unwrap();
                assert!(n > 0);
                data.extend_from_slice(&buf[..n]);
                if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&data[..end]);
                    let len = headers
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length: ")
                                .and_then(|v| v.parse::<usize>().ok())
                        })
                        .unwrap();
                    if data.len() >= end + 4 + len {
                        break;
                    }
                }
            }
            let body_start = data.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
            let payload: serde_json::Value = serde_json::from_slice(&data[body_start..]).unwrap();
            assert_eq!(payload["source_lang"], "EN");
            assert_eq!(payload["target_lang"], expected_target);
            let body = r#"{"translations":[{"detected_source_language":"EN","text":"結果"}]}"#;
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
        }
    });
    let dl = TranslationService::deepl_at(
        format!("http://{dl_addr}"),
        "test-key".into(),
        Duration::from_secs(2),
    )
    .unwrap();
    for (source, target) in [("zh-Hans", "zh-TW"), ("zh-Hant-HK", "zh-SG")] {
        let err = dl
            .translate(
                TranslationRequest {
                    text: "测试".into(),
                    source: source.into(),
                    target: target.into(),
                    alternate_target: "en".into(),
                },
                CancellationToken::new(),
                &mut |_| {},
            )
            .await
            .unwrap_err();
        assert_eq!(err.code(), "deepl_chinese_script_unsupported");
    }
    for target in ["zh-TW", "zh-SG"] {
        let result = dl
            .translate(
                TranslationRequest {
                    text: "test".into(),
                    source: "en".into(),
                    target: target.into(),
                    alternate_target: "zh-CN".into(),
                },
                CancellationToken::new(),
                &mut |_| {},
            )
            .await
            .unwrap();
        assert_eq!(result.target, target);
    }
    dl_server.await.unwrap();
}

#[tokio::test]
async fn deepl_classifies_auth_and_quota_statuses() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        for status in [401, 403, 429, 456, 503] {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0; 4096];
            let _ = socket.read(&mut buf).await.unwrap();
            let response = format!(
                "HTTP/1.1 {status} Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            socket.write_all(response.as_bytes()).await.unwrap();
        }
    });
    let dl = TranslationService::deepl_at(
        format!("http://{addr}"),
        "test-key".into(),
        Duration::from_secs(2),
    )
    .unwrap();
    for expected in [
        "auth_failed",
        "auth_failed",
        "quota_or_rate_limited",
        "quota_or_rate_limited",
        "service_unavailable",
    ] {
        let err = dl
            .translate(
                TranslationRequest {
                    text: "hello".into(),
                    source: "en".into(),
                    target: "zh-CN".into(),
                    alternate_target: "en".into(),
                },
                CancellationToken::new(),
                &mut |_| {},
            )
            .await
            .unwrap_err();
        assert_eq!(err.code(), expected);
    }
    server.await.unwrap();
}

#[test]
fn resolve_alternate_target_keeps_target_and_fallback_recoverable() {
    use vane_core::translation::resolve_alternate_target;
    // Default settings (target=zh-CN, alternate=en) when user switches target to en:
    assert_eq!(resolve_alternate_target("en", "zh-CN", "en"), "zh-CN");
    // Default settings when target stays zh-CN:
    assert_eq!(resolve_alternate_target("zh-CN", "zh-CN", "en"), "en");
    // Script equivalence (zh-CN vs zh-Hans) still triggers fallback recovery:
    assert_eq!(resolve_alternate_target("zh-CN", "zh-CN", "zh-Hans"), "en");
    // Distinct Chinese scripts cooperate without flipping:
    assert_eq!(resolve_alternate_target("zh-TW", "zh-CN", "zh-CN"), "zh-CN");
    // Persisted equal target & alternate both English still recovers to zh-CN:
    assert_eq!(resolve_alternate_target("en", "en", "en"), "zh-CN");
    // Persisted equal target & alternate both Chinese still recovers to en:
    assert_eq!(resolve_alternate_target("zh-CN", "zh-CN", "zh-CN"), "en");
}

#[tokio::test]
async fn vision_translation_allows_simplified_and_traditional_chinese_pair() {
    use tokio::io::AsyncWriteExt;
    use vane_core::llm::openai_compatible::OpenAiCompatibleProvider;
    use vane_core::translation::translate_image_with_model;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let _ = read_complete_request(&mut socket).await;
        let body = "data: {\"choices\":[{\"delta\":{\"content\":\"繁體\"}}]}\n\ndata: [DONE]\n\n";
        socket
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .await
            .unwrap();
    });
    let provider = OpenAiCompatibleProvider::new(format!("http://{address}"), "");
    let result = translate_image_with_model(
        &provider,
        "fixture",
        None,
        vane_core::translation::ImageTranslationRequest {
            encoding: Default::default(),
            image: vane_core::ports::Raster {
                width: 2,
                height: 2,
                rgba: vec![255; 16],
            },
            source: "auto".into(),
            target: "zh-CN".into(),
            alternate_target: "zh-TW".into(),
        },
        Duration::from_secs(2),
        CancellationToken::new(),
        &mut |_| {},
    )
    .await
    .unwrap();
    assert_eq!(result, "繁體");
    server.await.unwrap();
}

#[tokio::test]
async fn explicit_same_language_uses_configured_alternate() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0; 8192];
        let n = socket.read(&mut buf).await.unwrap();
        let request = String::from_utf8_lossy(&buf[..n]);
        assert!(request.contains("tl=de"), "{request}");
        let body = r#"[[["Hallo","Hello",null,null]],null,"en"]"#;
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
    });
    let service = TranslationService::quick_at(
        QuickProvider::Google,
        format!("http://{address}"),
        Duration::from_secs(3),
    )
    .unwrap();
    let result = service
        .translate(
            TranslationRequest {
                text: "Hello".into(),
                source: "en".into(),
                target: "en".into(),
                alternate_target: "de".into(),
            },
            CancellationToken::new(),
            &mut |_| {},
        )
        .await
        .unwrap();
    assert_eq!(result.text, "Hallo");
    assert_eq!(result.target, "de");
    server.await.unwrap();
}

#[tokio::test]
async fn automatic_detection_retries_in_the_alternate_language() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        for (target, body) in [
            ("en", r#"[[["Hello","Hello"]],null,"en"]"#),
            ("ja", r#"[[["こんにちは","Hello"]],null,"en"]"#),
        ] {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0; 8192];
            let n = socket.read(&mut buf).await.unwrap();
            assert!(String::from_utf8_lossy(&buf[..n]).contains(&format!("tl={target}")));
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
        }
    });
    let service = TranslationService::quick_at(
        QuickProvider::Google,
        format!("http://{address}"),
        Duration::from_secs(3),
    )
    .unwrap();
    let mut streamed = String::new();
    let result = service
        .translate(
            TranslationRequest {
                text: "Hello".into(),
                source: "auto".into(),
                target: "en".into(),
                alternate_target: "ja".into(),
            },
            CancellationToken::new(),
            &mut |part| streamed.push_str(part),
        )
        .await
        .unwrap();
    assert_eq!(
        (
            result.text.as_str(),
            result.source.as_str(),
            result.target.as_str()
        ),
        ("こんにちは", "en", "ja")
    );
    assert_eq!(streamed, "こんにちは");
    server.await.unwrap();
}

#[tokio::test]
async fn a_stalled_request_obeys_timeout_and_cancellation() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                let _socket = socket;
                std::future::pending::<()>().await;
            });
        }
    });
    let service = TranslationService::quick_at(
        QuickProvider::Google,
        format!("http://{address}"),
        Duration::from_millis(50),
    )
    .unwrap();
    let request = || TranslationRequest {
        text: "hello".into(),
        source: "en".into(),
        target: "fr".into(),
        alternate_target: "de".into(),
    };
    assert_eq!(
        service
            .translate(request(), CancellationToken::new(), &mut |_| {})
            .await
            .unwrap_err()
            .code(),
        "timeout"
    );
    let cancel = CancellationToken::new();
    let cancelling = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(10)).await;
        cancelling.cancel();
    });
    assert_eq!(
        service
            .translate(request(), cancel, &mut |_| {})
            .await
            .unwrap_err()
            .code(),
        "cancelled"
    );
    server.abort();
}

#[tokio::test]
async fn microsoft_chunks_unicode_and_preserves_paragraph_boundaries() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        for (index, answer) in ["一", "二", "三"].into_iter().enumerate() {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0; 32768];
            let n = socket.read(&mut buf).await.unwrap();
            let request = String::from_utf8_lossy(&buf[..n]);
            assert!(request.contains("to=ja"));
            if index == 1 {
                assert!(
                    request.contains("é"),
                    "second chunk lost trailing UTF-8 char"
                );
            }
            if index == 2 {
                assert!(
                    request.contains("最後"),
                    "third chunk missing final paragraph"
                );
            }
            let body = format!(
                r#"[{{"translations":[{{"text":"{answer}"}}],"detectedLanguage":{{"language":"en"}}}}]"#
            );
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
        }
    });
    let service = TranslationService::quick_at(
        QuickProvider::Microsoft,
        format!("http://{address}"),
        Duration::from_secs(3),
    )
    .unwrap();
    let result = service
        .translate(
            TranslationRequest {
                text: format!(
                    "{}\n\n{}\n\n{}",
                    "é".repeat(1001),
                    "à".repeat(600),
                    "最後".repeat(200)
                ),
                source: "auto".into(),
                target: "ja".into(),
                alternate_target: "de".into(),
            },
            CancellationToken::new(),
            &mut |_| {},
        )
        .await
        .unwrap();
    assert_eq!(result.text, "一二\n\n三");
    server.await.unwrap();
}

#[tokio::test]
async fn deepl_detects_source_and_retries_to_the_configured_alternate() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        for answer in ["Hello", "Bonjour"] {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0; 8192];
            let n = socket.read(&mut buf).await.unwrap();
            assert!(
                String::from_utf8_lossy(&buf[..n])
                    .to_ascii_lowercase()
                    .contains("authorization: deepl-auth-key test-key")
            );
            let body = format!(
                r#"{{"translations":[{{"detected_source_language":"EN","text":"{answer}"}}]}}"#
            );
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
        }
    });
    let service = TranslationService::deepl_at(
        format!("http://{address}"),
        "test-key".into(),
        Duration::from_secs(3),
    )
    .unwrap();
    let result = service
        .translate(
            TranslationRequest {
                text: "Hello".into(),
                source: "auto".into(),
                target: "en".into(),
                alternate_target: "fr".into(),
            },
            CancellationToken::new(),
            &mut |_| {},
        )
        .await
        .unwrap();
    assert_eq!(
        (result.text.as_str(), result.target.as_str()),
        ("Bonjour", "fr")
    );
    server.await.unwrap();
}

#[tokio::test]
async fn screenshot_ocr_automatically_translates_and_edited_text_can_be_retranslated() {
    use std::sync::Arc;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use vane_core::recognition::{TextEngine, TextRecognition};
    use vane_core::translation::ScreenshotTranslation;
    struct SystemOcr;
    impl TextEngine for SystemOcr {
        fn recognize(
            &self,
            _: image::GrayImage,
            _: CancellationToken,
        ) -> std::pin::Pin<
            Box<dyn std::future::Future<Output = anyhow::Result<TextRecognition>> + Send>,
        > {
            Box::pin(async {
                Ok(TextRecognition {
                    text: "helo".into(),
                    language: "en".into(),
                })
            })
        }
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        for answer in ["bonjour?", "bonjour"] {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0; 8192];
            let _ = socket.read(&mut buf).await.unwrap();
            let body = format!(r#"[[["{answer}","source"]],null,"en"]"#);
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
        }
    });
    let service = TranslationService::quick_at(
        QuickProvider::Google,
        format!("http://{address}"),
        Duration::from_secs(3),
    )
    .unwrap();
    let mut session = ScreenshotTranslation::new(service);
    let image = vane_core::ports::Raster {
        width: 2,
        height: 2,
        rgba: vec![255; 16],
    };
    let options = TranslationRequest {
        text: String::new(),
        source: "auto".into(),
        target: "fr".into(),
        alternate_target: "de".into(),
    };
    let result = session
        .start(image, Arc::new(SystemOcr), options, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(
        (
            result.source_text.as_str(),
            result.translation.text.as_str()
        ),
        ("helo", "bonjour?")
    );
    let result = session
        .retranslate("hello".into(), &mut |_| {})
        .await
        .unwrap();
    assert_eq!(
        (
            result.source_text.as_str(),
            result.translation.text.as_str()
        ),
        ("hello", "bonjour")
    );
    server.await.unwrap();
}

#[tokio::test]
async fn model_translation_streams_without_exposing_thinking() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use vane_core::llm::openai_compatible::OpenAiCompatibleProvider;
    use vane_core::translation::translate_with_model;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0; 8192];
        let _ = socket.read(&mut buf).await.unwrap();
        let body = "data: {\"choices\":[{\"delta\":{\"content\":\"<think>private</think>Bonjour\"}}]}\n\ndata: [DONE]\n\n";
        socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
    });
    let provider = OpenAiCompatibleProvider::new(format!("http://{address}"), "");
    let mut streamed = String::new();
    let result = translate_with_model(
        &provider,
        "fixture",
        None,
        TranslationRequest {
            text: "Hello".into(),
            source: "en".into(),
            target: "fr".into(),
            alternate_target: "de".into(),
        },
        Duration::from_secs(3),
        CancellationToken::new(),
        &mut |part| streamed.push_str(part),
    )
    .await
    .unwrap();
    assert_eq!(result.text, "Bonjour");
    assert_eq!(streamed, "Bonjour");
    server.await.unwrap();
}

#[tokio::test]
async fn deepl_maps_regional_chinese_to_its_documented_codes() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut data = Vec::new();
        loop {
            let mut buf = [0; 4096];
            let n = socket.read(&mut buf).await.unwrap();
            assert!(n > 0);
            data.extend_from_slice(&buf[..n]);
            if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                let headers = String::from_utf8_lossy(&data[..end]);
                let len = headers
                    .lines()
                    .find_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length: ")
                            .and_then(|v| v.parse::<usize>().ok())
                    })
                    .unwrap();
                if data.len() >= end + 4 + len {
                    break;
                }
            }
        }
        let body_start = data.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
        let payload: serde_json::Value = serde_json::from_slice(&data[body_start..]).unwrap();
        assert_eq!(payload["source_lang"], "EN");
        assert_eq!(payload["target_lang"], "ZH-HANS");
        let body = r#"{"translations":[{"detected_source_language":"EN","text":"你好"}]}"#;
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
    });
    let service = TranslationService::deepl_at(
        format!("http://{address}"),
        "test-key".into(),
        Duration::from_secs(3),
    )
    .unwrap();
    let result = service
        .translate(
            TranslationRequest {
                text: "Hello".into(),
                source: "en-US".into(),
                target: "zh-CN".into(),
                alternate_target: "fr".into(),
            },
            CancellationToken::new(),
            &mut |_| {},
        )
        .await
        .unwrap();
    assert_eq!(result.text, "你好");
    server.await.unwrap();
}

#[tokio::test]
async fn screenshot_cancellation_interrupts_pending_ocr() {
    use std::sync::Arc;
    use vane_core::recognition::{TextEngine, TextRecognition};
    use vane_core::translation::ScreenshotTranslation;
    struct SlowOcr;
    impl TextEngine for SlowOcr {
        fn recognize(
            &self,
            _: image::GrayImage,
            _: CancellationToken,
        ) -> std::pin::Pin<
            Box<dyn std::future::Future<Output = anyhow::Result<TextRecognition>> + Send>,
        > {
            Box::pin(std::future::pending())
        }
    }
    let service = TranslationService::quick(QuickProvider::Google, Duration::from_secs(3)).unwrap();
    let mut session = ScreenshotTranslation::new(service);
    let cancel = session.cancellation();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(15)).await;
        cancel.cancel();
    });
    let image = vane_core::ports::Raster {
        width: 2,
        height: 2,
        rgba: vec![255; 16],
    };
    let options = TranslationRequest {
        text: String::new(),
        source: "auto".into(),
        target: "fr".into(),
        alternate_target: "de".into(),
    };
    let outcome = tokio::time::timeout(
        Duration::from_secs(1),
        session.start(image, Arc::new(SlowOcr), options, &mut |_| {}),
    )
    .await
    .expect("cancellation must interrupt OCR");
    assert!(outcome.is_err());
}

#[tokio::test]
async fn configured_model_can_be_used_through_the_common_translation_service() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use vane_core::llm::openai_compatible::OpenAiCompatibleProvider;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0; 8192];
        let _ = socket.read(&mut buf).await.unwrap();
        let body =
            "data: {\"choices\":[{\"delta\":{\"content\":\"Bonjour\"}}]}\n\ndata: [DONE]\n\n";
        socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
    });
    let provider = Box::new(OpenAiCompatibleProvider::new(
        format!("http://{address}"),
        "",
    ));
    let service =
        TranslationService::model(provider, "fixture".into(), None, Duration::from_secs(3));
    let result = service
        .translate(
            TranslationRequest {
                text: "Hello".into(),
                source: "en".into(),
                target: "fr".into(),
                alternate_target: "de".into(),
            },
            CancellationToken::new(),
            &mut |_| {},
        )
        .await
        .unwrap();
    assert_eq!(result.text, "Bonjour");
    server.await.unwrap();
}

#[tokio::test]
async fn oversized_multi_paragraph_text_packs_paragraphs_per_limit() {
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let requests = Arc::new(Mutex::new(Vec::<String>::new()));
    let captured = requests.clone();
    let server = tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let mut buf = vec![0; 16384];
            let n = socket.read(&mut buf).await.unwrap();
            if n == 0 {
                continue;
            }
            captured
                .lock()
                .unwrap()
                .push(String::from_utf8_lossy(&buf[..n]).to_string());
            let body = r#"[{"translations":[{"text":"ok"}],"detectedLanguage":{"language":"en"}}]"#;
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
            if captured.lock().unwrap().len() >= 2 {
                break;
            }
        }
    });
    let paragraphs: Vec<String> = (0..20)
        .map(|i| format!("Paragraph {i:02} content filler text here for packing."))
        .collect();
    // ~1,040 chars total -> must fit in 2 Microsoft chunks (limit 1,000), not 20!
    let text = paragraphs.join("\n\n");
    assert!(text.len() > 1000 && text.len() < 1200);
    let ms = TranslationService::quick_at(
        QuickProvider::Microsoft,
        format!("http://{address}"),
        Duration::from_secs(3),
    )
    .unwrap();
    let result = ms
        .translate(
            TranslationRequest {
                text,
                source: "en".into(),
                target: "zh-CN".into(),
                alternate_target: "en".into(),
            },
            CancellationToken::new(),
            &mut |_| {},
        )
        .await
        .unwrap();
    assert!(!result.text.is_empty());
    server.await.unwrap();
    assert_eq!(requests.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn screenshot_session_publishes_source_before_streaming_translation() {
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use vane_core::recognition::{TextEngine, TextRecognition};
    use vane_core::translation::{ScreenshotTranslation, ScreenshotTranslationEvent};
    struct Ocr;
    impl TextEngine for Ocr {
        fn recognize(
            &self,
            _: image::GrayImage,
            _: CancellationToken,
        ) -> std::pin::Pin<
            Box<dyn std::future::Future<Output = anyhow::Result<TextRecognition>> + Send>,
        > {
            Box::pin(async {
                Ok(TextRecognition {
                    text: "Hello".into(),
                    language: "en".into(),
                })
            })
        }
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut bytes = [0; 4096];
        let _ = socket.read(&mut bytes).await.unwrap();
        let body = r#"[[["Bonjour","Hello"]],null,"en"]"#;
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
    });
    let service = TranslationService::quick_at(
        QuickProvider::Google,
        format!("http://{address}"),
        Duration::from_secs(3),
    )
    .unwrap();
    let mut session = ScreenshotTranslation::new(service);
    let events = Arc::new(Mutex::new(Vec::new()));
    let observed = events.clone();
    session
        .start_with_events(
            vane_core::ports::Raster {
                width: 2,
                height: 2,
                rgba: vec![255; 16],
            },
            Arc::new(Ocr),
            TranslationRequest {
                text: String::new(),
                source: "auto".into(),
                target: "fr".into(),
                alternate_target: "en".into(),
            },
            &mut move |event| observed.lock().unwrap().push(event),
        )
        .await
        .unwrap();
    assert_eq!(
        *events.lock().unwrap(),
        vec![
            ScreenshotTranslationEvent::Source("Hello".into()),
            ScreenshotTranslationEvent::Delta("Bonjour".into())
        ]
    );
    server.await.unwrap();
}

#[tokio::test]
async fn vision_translation_sends_the_image_and_streams_the_answer() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use vane_core::llm::openai_compatible::OpenAiCompatibleProvider;
    use vane_core::translation::translate_image_with_model;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        loop {
            let mut bytes = [0; 4096];
            let n = socket.read(&mut bytes).await.unwrap();
            assert_ne!(n, 0);
            request.extend_from_slice(&bytes[..n]);
            if let Some(end) = request.windows(4).position(|v| v == b"\r\n\r\n") {
                let headers = String::from_utf8_lossy(&request[..end]);
                let length = headers
                    .lines()
                    .find_map(|line| {
                        let (key, value) = line.split_once(':')?;
                        key.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().unwrap())
                    })
                    .unwrap();
                if request.len() >= end + 4 + length {
                    break;
                }
            }
        }
        assert!(String::from_utf8_lossy(&request).contains("data:image/jpeg;base64,"));
        let body =
            "data: {\"choices\":[{\"delta\":{\"content\":\"Bonjour\"}}]}\n\ndata: [DONE]\n\n";
        socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
    });
    let provider = OpenAiCompatibleProvider::new(format!("http://{address}"), "");
    let image = vane_core::ports::Raster {
        width: 2,
        height: 2,
        rgba: vec![255; 16],
    };
    let mut streamed = String::new();
    let result = translate_image_with_model(
        &provider,
        "fixture",
        None,
        vane_core::translation::ImageTranslationRequest {
            encoding: Default::default(),
            image,
            source: "auto".into(),
            target: "fr".into(),
            alternate_target: "en".into(),
        },
        Duration::from_secs(3),
        CancellationToken::new(),
        &mut |s| streamed.push_str(s),
    )
    .await
    .unwrap();
    assert_eq!(result, "Bonjour");
    assert_eq!(streamed, "Bonjour");
    server.await.unwrap();
}
