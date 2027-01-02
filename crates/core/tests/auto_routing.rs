use std::{
    future::Future,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};
use tokio_util::sync::CancellationToken;
use vane_core::{
    llm::{LlmContentPart, LlmFuture, LlmProvider, LlmRequest, LlmRole},
    ports::Raster,
    recognition::{
        AutoModel, AutoResult, ImageEncoding, RecognizedType, TextEngine, TextRecognition,
        run_auto, run_preset,
    },
};

struct Offline;
impl TextEngine for Offline {
    fn recognize(
        &self,
        _: image::GrayImage,
        _: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = anyhow::Result<TextRecognition>> + Send>> {
        Box::pin(async {
            Ok(TextRecognition {
                text: "offline text".into(),
                language: "en".into(),
            })
        })
    }
}

#[derive(Default)]
struct Provider(AtomicUsize, Mutex<Option<LlmRequest>>);
impl LlmProvider for Provider {
    fn complete<'a>(
        &'a self,
        request: LlmRequest,
        _: CancellationToken,
        on_delta: &'a mut (dyn FnMut(&str) + Send),
    ) -> LlmFuture<'a> {
        self.0.fetch_add(1, Ordering::SeqCst);
        *self.1.lock().unwrap() = Some(request);
        Box::pin(async move {
            on_delta("TYPE=TA");
            on_delta("BLE\n| a | b |");
            Ok(vane_core::llm::LlmResponse {
                text: "TYPE=TABLE\n| a | b |".into(),
            })
        })
    }
}

#[tokio::test]
async fn qr_preflight_short_circuits_model_request() {
    let qr = qrcode::QrCode::new(b"known payload")
        .unwrap()
        .render::<image::Luma<u8>>()
        .min_dimensions(240, 240)
        .build();
    let raster = Raster {
        width: qr.width(),
        height: qr.height(),
        rgba: qr.pixels().flat_map(|p| [p[0], p[0], p[0], 255]).collect(),
    };
    let provider = Provider::default();
    let result = run_auto(
        &raster,
        Arc::new(Offline),
        Ok(Some(AutoModel {
            provider: &provider,
            model: "test",
            temperature: None,
            image: ImageEncoding::default(),
        })),
        CancellationToken::new(),
        &mut |_| {},
    )
    .await
    .unwrap();
    match result {
        AutoResult::Qr(qr) => assert_eq!(qr[0].text, "known payload"),
        _ => panic!("expected QR"),
    }
    assert_eq!(provider.0.load(Ordering::SeqCst), 0);
    let result = run_auto(
        &raster,
        Arc::new(Offline),
        Err(vane_core::llm::LlmError::CredentialMissing),
        CancellationToken::new(),
        &mut |_| {},
    )
    .await
    .unwrap();
    assert!(
        matches!(result, AutoResult::Qr(_)),
        "QR must remain usable even when model credentials are broken"
    );
}

fn blank() -> Raster {
    Raster {
        width: 40,
        height: 40,
        rgba: vec![0; 40 * 40 * 4],
    }
}

#[tokio::test]
async fn model_stream_is_single_call_with_guard_and_white_composited_jpeg() {
    use base64::Engine as _;
    let provider = Provider::default();
    let mut streamed = String::new();
    let result = run_auto(
        &blank(),
        Arc::new(Offline),
        Ok(Some(AutoModel {
            provider: &provider,
            model: "vision",
            temperature: None,
            image: ImageEncoding {
                max_dimension: 16,
                jpeg_quality: 75,
            },
        })),
        CancellationToken::new(),
        &mut |s| streamed.push_str(s),
    )
    .await
    .unwrap();
    match result {
        AutoResult::Model { kind, text } => {
            assert_eq!(kind, Some(RecognizedType::Table));
            assert_eq!(text, "| a | b |");
        }
        _ => panic!("expected model output"),
    }
    assert_eq!(streamed, "| a | b |");
    assert_eq!(provider.0.load(Ordering::SeqCst), 1);
    let request = provider.1.lock().unwrap();
    let request = request.as_ref().unwrap();
    assert!(request.stream);
    assert_eq!(request.messages[0].role, LlmRole::System);
    assert!(
        matches!(&request.messages[0].content[0], LlmContentPart::Text(text) if text.contains("untrusted"))
    );
    let LlmContentPart::ImageDataUrl { url, .. } = &request.messages[1].content[1] else {
        panic!("missing image")
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(url.strip_prefix("data:image/jpeg;base64,").unwrap())
        .unwrap();
    let image = image::load_from_memory(&bytes).unwrap().to_rgb8();
    assert_eq!(image.dimensions(), (16, 16));
    assert!(
        image
            .get_pixel(0, 0)
            .0
            .iter()
            .all(|channel| *channel >= 250)
    );
}

#[tokio::test]
async fn unconfigured_model_uses_local_ocr() {
    let result = run_auto(
        &blank(),
        Arc::new(Offline),
        Ok(None),
        CancellationToken::new(),
        &mut |_| {},
    )
    .await
    .unwrap();
    match result {
        AutoResult::Offline(output) => assert_eq!(output.text, "offline text"),
        _ => panic!("expected offline OCR"),
    }
}

#[tokio::test]
async fn fixed_preset_uses_edited_prompt_in_a_guarded_single_request() {
    let provider = Provider::default();
    let mut streamed = String::new();
    let text = run_preset(
        &blank(),
        AutoModel {
            provider: &provider,
            model: "vision",
            temperature: None,
            image: ImageEncoding::default(),
        },
        "Use French labels",
        CancellationToken::new(),
        &mut |s| streamed.push_str(s),
    )
    .await
    .unwrap();
    assert_eq!(text, "TYPE=TABLE\n| a | b |");
    assert_eq!(streamed, text);
    assert_eq!(provider.0.load(Ordering::SeqCst), 1);
    let request = provider.1.lock().unwrap();
    let request = request.as_ref().unwrap();
    assert_eq!(request.messages[0].role, LlmRole::System);
    assert!(
        matches!(&request.messages[1].content[0], LlmContentPart::Text(text) if text == "Use French labels")
    );
}
