use tokio_util::sync::CancellationToken;

#[tokio::test]
async fn all_adapters_classify_auth_rate_limit_and_bad_request() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use vane_core::llm::{LlmError, anthropic::AnthropicProvider, gemini::GeminiProvider};
    for (status, expected) in [
        (400, LlmError::InvalidRequest),
        (401, LlmError::AuthFailed),
        (403, LlmError::AuthFailed),
        (422, LlmError::InvalidRequest),
        (429, LlmError::QuotaOrRateLimited),
    ] {
        for protocol in 0..3 {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let server = tokio::spawn(async move {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = [0u8; 8192];
                let _ = socket.read(&mut request).await.unwrap();
                let body = r#"{"type":"error","error":{"type":"invalid_request_error","message":"fixture"}}"#;
                socket.write_all(format!("HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
            });
            let base = format!("http://{address}");
            let provider: Box<dyn LlmProvider> = match protocol {
                0 => Box::new(OpenAiCompatibleProvider::new(base, "key")),
                1 => Box::new(GeminiProvider::new(base, "key")),
                _ => Box::new(AnthropicProvider::new(base, "key")),
            };
            let request = LlmRequest {
                model: "test".into(),
                messages: vec![LlmMessage::user_text("hello")],
                temperature: None,
                max_tokens: None,
                stream: true,
                response_format: LlmResponseFormat::Text,
            };
            let error = provider
                .complete(request, CancellationToken::new(), &mut |_| {})
                .await
                .unwrap_err();
            assert_eq!(error, expected, "protocol {protocol}, status {status}");
            server.await.unwrap();
        }
    }
}

#[tokio::test]
async fn all_adapters_abort_a_stalled_stream_when_cancelled() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use vane_core::llm::{LlmError, anthropic::AnthropicProvider, gemini::GeminiProvider};
    for protocol in 0..3 {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 8192];
            let _ = socket.read(&mut buf).await.unwrap();
            let frame = match protocol {
                0 => "data: {\"choices\":[{\"delta\":{\"content\":\"hello\"}}]}\n\n",
                1 => {
                    "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"hello\"}]}}]}\n\n"
                }
                _ => {
                    "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"hello\"}}\n\n"
                }
            };
            socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n{:X}\r\n{frame}\r\n", frame.len()).as_bytes()).await.unwrap();
            std::future::pending::<()>().await;
        });
        let base = format!("http://{address}");
        let provider: Box<dyn LlmProvider> = match protocol {
            0 => Box::new(OpenAiCompatibleProvider::new(base, "key")),
            1 => Box::new(GeminiProvider::new(base, "key")),
            _ => Box::new(AnthropicProvider::new(base, "key")),
        };
        let request = LlmRequest {
            model: "test".into(),
            messages: vec![LlmMessage::user_text("hello")],
            temperature: None,
            max_tokens: None,
            stream: true,
            response_format: LlmResponseFormat::Text,
        };
        let token = CancellationToken::new();
        let trigger = token.clone();
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            provider.complete(request, token, &mut |_| trigger.cancel()),
        )
        .await
        .unwrap();
        assert_eq!(
            result.unwrap_err(),
            LlmError::Cancelled,
            "protocol {protocol}"
        );
        server.abort();
    }
}

#[tokio::test]
async fn adapters_do_not_follow_redirects_with_credentials() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use vane_core::llm::{anthropic::AnthropicProvider, gemini::GeminiProvider};
    for protocol in 0..3 {
        let target = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let destination = target.local_addr().unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 8192];
            let _ = socket.read(&mut buf).await.unwrap();
            socket.write_all(format!("HTTP/1.1 302 Found\r\nLocation: http://{destination}/stolen\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
        });
        let base = format!("http://{address}");
        let provider: Box<dyn LlmProvider> = match protocol {
            0 => Box::new(OpenAiCompatibleProvider::new(base, "key")),
            1 => Box::new(GeminiProvider::new(base, "key")),
            _ => Box::new(AnthropicProvider::new(base, "key")),
        };
        let request = LlmRequest {
            model: "test".into(),
            messages: vec![LlmMessage::user_text("hello")],
            temperature: None,
            max_tokens: None,
            stream: true,
            response_format: LlmResponseFormat::Text,
        };
        assert!(
            provider
                .complete(request, CancellationToken::new(), &mut |_| {})
                .await
                .is_err()
        );
        server.await.unwrap();
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(150), target.accept())
                .await
                .is_err(),
            "protocol {protocol} followed redirect"
        );
    }
}

#[test]
fn vision_fixture_is_a_deterministic_64_by_32_png() {
    let first = vane_core::llm::probe::vision_test_png().unwrap();
    assert_eq!(first, vane_core::llm::probe::vision_test_png().unwrap());
    let decoded = image::load_from_memory(&first).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (64, 32));
    assert!(decoded.to_luma8().pixels().any(|p| p.0[0] == 0));
    assert!(decoded.to_luma8().pixels().any(|p| p.0[0] == 255));
}

#[tokio::test]
async fn vision_probe_sends_fixture_and_checks_the_model_answer() {
    use base64::Engine as _;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use vane_core::llm::{gemini::GeminiProvider, probe};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        loop {
            let mut buf = [0; 4096];
            let n = socket.read(&mut buf).await.unwrap();
            if n == 0 {
                break;
            }
            request.extend_from_slice(&buf[..n]);
            if let Some(i) = request.windows(4).position(|x| x == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&request[..i]);
                let length: usize = head
                    .lines()
                    .find_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length: ")
                            .and_then(|v| v.parse().ok())
                    })
                    .unwrap();
                if request.len() >= i + 4 + length {
                    break;
                }
            }
        }
        let end = request.windows(4).position(|x| x == b"\r\n\r\n").unwrap() + 4;
        let sent: serde_json::Value = serde_json::from_slice(&request[end..]).unwrap();
        let data = sent
            .pointer("/contents/0/parts/2/inline_data/data")
            .unwrap()
            .as_str()
            .unwrap();
        let png = base64::engine::general_purpose::STANDARD
            .decode(data)
            .unwrap();
        let image = image::load_from_memory(&png).unwrap().to_luma8();
        let letter = |x: u32| {
            let rows: Vec<u8> = (0..7)
                .map(|y| {
                    (0..5).fold(0, |bits, col| {
                        (bits << 1) | u8::from(image.get_pixel(x + col * 3, 5 + y * 3).0[0] == 0)
                    })
                })
                .collect();
            match rows.as_slice() {
                [14, 17, 17, 17, 17, 17, 14] => 'O',
                [17, 18, 20, 24, 20, 18, 17] => 'K',
                [14, 17, 17, 31, 17, 17, 17] => 'A',
                [30, 17, 17, 30, 17, 17, 30] => 'B',
                [15, 16, 16, 16, 16, 16, 15] => 'C',
                [30, 17, 17, 17, 17, 17, 30] => 'D',
                [31, 16, 16, 30, 16, 16, 31] => 'E',
                [31, 16, 16, 30, 16, 16, 16] => 'F',
                _ => panic!("unknown glyph"),
            }
        };
        let answer = format!("OK {}{}", letter(15), letter(34));
        assert_ne!(
            answer, "OK OK",
            "the challenge must differ from the fixed fixture"
        );
        let body = format!(
            "data: {{\"candidates\":[{{\"content\":{{\"parts\":[{{\"text\":\"{answer}\"}}]}},\"finishReason\":\"STOP\"}}]}}\n\n"
        );
        socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
        request
    });
    let provider = GeminiProvider::new(format!("http://{address}"), "key");
    let result = probe::run(&provider, "test", true, CancellationToken::new())
        .await
        .unwrap();
    assert!(result.passed);
    let request = server.await.unwrap();
    let end = request.windows(4).position(|x| x == b"\r\n\r\n").unwrap() + 4;
    let body: serde_json::Value = serde_json::from_slice(&request[end..]).unwrap();
    let data = body
        .pointer("/contents/0/parts/1/inline_data/data")
        .unwrap()
        .as_str()
        .unwrap();
    let png = base64::engine::general_purpose::STANDARD
        .decode(data)
        .unwrap();
    assert_eq!(png, probe::vision_test_png().unwrap());
    let image = image::load_from_memory(&png).unwrap();
    assert_eq!((image.width(), image.height()), (64, 32));
}

#[tokio::test]
async fn anthropic_rejects_remote_plaintext_before_sending_key() {
    use vane_core::llm::anthropic::AnthropicProvider;
    let provider = AnthropicProvider::new("http://example.com", "secret");
    let request = LlmRequest {
        model: "claude-test".into(),
        messages: vec![LlmMessage::user_text("hello")],
        temperature: None,
        max_tokens: None,
        stream: true,
        response_format: LlmResponseFormat::Text,
    };
    assert!(
        provider
            .complete(request, CancellationToken::new(), &mut |_| {})
            .await
            .is_err()
    );
}

#[tokio::test]
async fn anthropic_sdk_sends_image_and_streams_text() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use vane_core::llm::anthropic::AnthropicProvider;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        loop {
            let mut buf = [0; 4096];
            let n = socket.read(&mut buf).await.unwrap();
            if n == 0 {
                break;
            }
            request.extend_from_slice(&buf[..n]);
            if let Some(i) = request.windows(4).position(|x| x == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&request[..i]);
                let length: usize = head
                    .lines()
                    .find_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length: ")
                            .and_then(|v| v.parse().ok())
                    })
                    .unwrap();
                if request.len() >= i + 4 + length {
                    break;
                }
            }
        }
        let body = "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"hello\"}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n";
        socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
        String::from_utf8(request).unwrap()
    });
    let provider = AnthropicProvider::new(format!("http://{address}"), "key");
    let request = LlmRequest {
        model: "claude-test".into(),
        messages: vec![LlmMessage::user_parts(vec![
            LlmContentPart::Text("read".into()),
            LlmContentPart::ImageDataUrl {
                url: "data:image/png;base64,YWJj".into(),
                detail: None,
            },
        ])],
        temperature: None,
        max_tokens: None,
        stream: true,
        response_format: LlmResponseFormat::Text,
    };
    let mut deltas = String::new();
    let response = provider
        .complete(request, CancellationToken::new(), &mut |part| {
            deltas.push_str(part)
        })
        .await
        .unwrap();
    assert_eq!(response.text, "hello");
    assert_eq!(deltas, "hello");
    let sent = server.await.unwrap();
    assert!(sent.starts_with("POST /v1/messages "));
    assert!(
        sent.to_ascii_lowercase()
            .contains("authorization: bearer key")
    );
    assert!(sent.contains("YWJj"));
    assert!(sent.contains("image/png"));
}

#[tokio::test]
async fn gemini_sends_multimodal_request_and_streams_text() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use vane_core::llm::gemini::GeminiProvider;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        loop {
            let mut buf = [0; 4096];
            let n = socket.read(&mut buf).await.unwrap();
            if n == 0 {
                break;
            }
            request.extend_from_slice(&buf[..n]);
            if let Some(i) = request.windows(4).position(|x| x == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&request[..i]);
                let length: usize = head
                    .lines()
                    .find_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length: ")
                            .and_then(|v| v.parse().ok())
                    })
                    .unwrap();
                if request.len() >= i + 4 + length {
                    break;
                }
            }
        }
        let body = "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"hello\"}]},\"finishReason\":\"STOP\"}]}\n\n";
        socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
        String::from_utf8(request).unwrap()
    });
    let provider = GeminiProvider::new(format!("http://{address}"), "key");
    let request = LlmRequest {
        model: "gemini-test".into(),
        messages: vec![LlmMessage::user_parts(vec![
            LlmContentPart::Text("read".into()),
            LlmContentPart::ImageDataUrl {
                url: "data:image/png;base64,YWJj".into(),
                detail: None,
            },
        ])],
        temperature: None,
        max_tokens: None,
        stream: true,
        response_format: LlmResponseFormat::Text,
    };
    let mut deltas = String::new();
    let response = provider
        .complete(request, CancellationToken::new(), &mut |part| {
            deltas.push_str(part)
        })
        .await
        .unwrap();
    assert_eq!(response.text, "hello");
    assert_eq!(deltas, "hello");
    let sent = server.await.unwrap();
    assert!(sent.starts_with("POST /v1beta/models/gemini-test:streamGenerateContent?alt=sse "));
    assert!(sent.to_ascii_lowercase().contains("x-goog-api-key: key"));
    assert!(sent.contains("inline_data"));
    assert!(sent.contains("YWJj"));
}
use vane_core::llm::{
    LlmContentPart, LlmMessage, LlmProvider, LlmRequest, LlmResponseFormat,
    openai_compatible::OpenAiCompatibleProvider,
};

#[tokio::test]
async fn compatible_endpoint_rejects_remote_http_before_sending_key() {
    let provider = OpenAiCompatibleProvider::new("http://example.com/v1", "secret");
    let request = LlmRequest {
        model: "vision".into(),
        messages: vec![LlmMessage::user_parts(vec![LlmContentPart::Text(
            "hello".into(),
        )])],
        temperature: None,
        max_tokens: None,
        stream: true,
        response_format: LlmResponseFormat::Text,
    };
    let mut callback = |_: &str| {};
    assert!(
        provider
            .complete(request, CancellationToken::new(), &mut callback)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn official_openai_requires_a_key_even_on_loopback() {
    use vane_core::llm::LlmError;
    let provider = OpenAiCompatibleProvider::official("http://127.0.0.1:9/v1", "");
    let request = LlmRequest {
        model: "test".into(),
        messages: vec![LlmMessage::user_text("hello")],
        temperature: None,
        max_tokens: None,
        stream: true,
        response_format: LlmResponseFormat::Text,
    };
    assert_eq!(
        provider
            .complete(request, CancellationToken::new(), &mut |_| {})
            .await
            .unwrap_err(),
        LlmError::CredentialMissing
    );
}
