use vane_core::{ports::Raster, recognition::decode_qr};

fn qr(text: &str, inverted: bool) -> Raster {
    let code = qrcode::QrCode::new(text.as_bytes()).unwrap();
    let image = code
        .render::<image::Luma<u8>>()
        .min_dimensions(240, 240)
        .build();
    let (width, height) = image.dimensions();
    let rgba = image
        .pixels()
        .flat_map(|p| {
            let value = if inverted { 255 - p[0] } else { p[0] };
            [value, value, value, 255]
        })
        .collect();
    Raster {
        width,
        height,
        rgba,
    }
}

#[test]
fn offline_workflow_decodes_normal_qr_payload() {
    let result = decode_qr(
        &qr("https://example.com/offline", false),
        &Default::default(),
    )
    .unwrap();
    assert_eq!(
        result.iter().map(|q| q.text.as_str()).collect::<Vec<_>>(),
        ["https://example.com/offline"]
    );
}

#[test]
fn offline_workflow_decodes_inverted_and_multiple_payloads() {
    let left = qr("https://example.com/first", false);
    let right = qr("https://example.com/second", true);
    assert_eq!(
        decode_qr(&right, &Default::default()).unwrap()[0].text,
        "https://example.com/second"
    );
    let mut multiple = Raster {
        width: left.width + right.width + 40,
        height: left.height,
        rgba: vec![255; ((left.width + right.width + 40) * left.height * 4) as usize],
    };
    for (offset, source) in [(0, &left), (left.width + 40, &right)] {
        for y in 0..source.height {
            let start = ((y * multiple.width + offset) * 4) as usize;
            let row = (y * source.width * 4) as usize;
            multiple.rgba[start..start + (source.width * 4) as usize]
                .copy_from_slice(&source.rgba[row..row + (source.width * 4) as usize]);
        }
    }
    let mut texts = decode_qr(&multiple, &Default::default())
        .unwrap()
        .into_iter()
        .map(|q| q.text)
        .collect::<Vec<_>>();
    texts.sort();
    assert_eq!(
        texts,
        ["https://example.com/first", "https://example.com/second"]
    );
}

#[test]
fn web_links_require_explicit_safe_protocol_and_valid_host() {
    use vane_core::recognition::safe_web_url;
    assert_eq!(
        safe_web_url("https://example.com/a?q=b").as_deref(),
        Some("https://example.com/a?q=b")
    );
    assert!(safe_web_url("HTTP://example.com").is_some());
    for text in [
        "javascript:alert(1)",
        "file:///C:/secret",
        "ms-settings:",
        "data:text/html,test",
        "https://",
        "https://user:pass@example.com",
        "https://example.com\nfile://secret",
        "\\\\server\\share",
    ] {
        assert!(safe_web_url(text).is_none(), "blocked: {text}");
    }
}

#[test]
fn text_pipeline_preserves_paragraphs_and_prepares_dark_small_images_without_mutation() {
    use vane_core::recognition::{postprocess_text, preprocess_text_image};
    assert_eq!(
        postprocess_text(" alpha\r\nbeta\r\n\r\ngamma\rdelta ", false),
        "alpha\nbeta\n\ngamma\ndelta"
    );
    assert_eq!(
        postprocess_text("first line\nsecond line\n\nnext paragraph", true),
        "first line second line\n\nnext paragraph"
    );
    let mut source = Raster {
        width: 40,
        height: 20,
        rgba: vec![0; 40 * 20 * 4],
    };
    for p in source.rgba.as_chunks_mut::<4>().0 {
        p[3] = 255;
    }
    source.rgba[0..4].copy_from_slice(&[255, 255, 255, 255]);
    let before = source.rgba.clone();
    let prepared = preprocess_text_image(&source, 4096).unwrap();
    assert!(prepared.inverted && prepared.scale > 1 && prepared.padding >= 8);
    assert!(prepared.image.width() > source.width && prepared.image.height() > source.height);
    assert_eq!(prepared.image.get_pixel(0, 0)[0], 255);
    assert_eq!(source.rgba, before);
    let limited = preprocess_text_image(&source, 128).unwrap();
    assert!(limited.image.width() <= 128 && limited.image.height() <= 128);
}

#[test]
fn result_session_latest_wins_reruns_same_image_and_close_releases_cache() {
    use vane_core::recognition::{OcrManager, RecognitionMode};
    let mut manager = OcrManager::new();
    let first = manager
        .start(qr("first", false), RecognitionMode::Qr)
        .unwrap();
    let source = manager.image_weak().unwrap();
    let second = manager.rerun(RecognitionMode::Text).unwrap();
    assert!(second.id() > first.id());
    assert!(first.cancellation().is_cancelled());
    assert!(!manager.is_current(first.id()));
    assert!(manager.is_current(second.id()));
    assert!(std::sync::Weak::ptr_eq(
        &source,
        &manager.image_weak().unwrap()
    ));
    manager.close();
    assert!(second.cancellation().is_cancelled());
    assert!(source.upgrade().is_none());
    assert!(!manager.is_current(second.id()));
    assert!(manager.rerun(RecognitionMode::Qr).is_err());
}

#[test]
fn cancelled_native_response_cannot_replace_a_newer_qr_result() {
    use std::{future::Future, pin::Pin, sync::Arc};
    use vane_core::recognition::{OcrManager, RecognitionMode, TextEngine, TextRecognition};
    struct DelayedOperatingSystem {
        started: std::sync::Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    }
    impl TextEngine for DelayedOperatingSystem {
        fn recognize(
            &self,
            _: image::GrayImage,
            cancel: tokio_util::sync::CancellationToken,
        ) -> Pin<Box<dyn Future<Output = anyhow::Result<TextRecognition>> + Send>> {
            if let Some(started) = self.started.lock().unwrap().take() {
                let _ = started.send(());
            }
            Box::pin(async move {
                cancel.cancelled().await;
                Ok(TextRecognition {
                    text: "late system response".into(),
                    language: "en-US".into(),
                })
            })
        }
    }
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let mut manager = OcrManager::new();
        let old = manager
            .start(qr("latest payload", false), RecognitionMode::Text)
            .unwrap();
        let (started, ready) = tokio::sync::oneshot::channel();
        let engine = Arc::new(DelayedOperatingSystem {
            started: std::sync::Mutex::new(Some(started)),
        });
        let running = tokio::spawn(old.clone().run(engine.clone()));
        ready.await.unwrap();
        let latest = manager.rerun(RecognitionMode::Qr).unwrap();
        let output = latest.clone().run(engine).await.unwrap();
        assert_eq!(output.text, "latest payload");
        assert!(running.await.unwrap().is_err());
        assert!(manager.is_current(latest.id()) && !manager.is_current(old.id()));
        manager.close();
    });
}
