//! Real Windows OCR. No weights or inference runtime are shipped with the application.
use anyhow::{Context, ensure};
use image::GrayImage;
use std::{future::Future, pin::Pin};
use vane_core::recognition::CancellationToken;
use vane_core::recognition::{TextEngine, TextRecognition};
use windows::{
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::Streams::DataWriter,
    Win32::System::Com::CoIncrementMTAUsage,
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
};

#[derive(Debug)]
pub struct MissingOcrLanguages;
impl std::fmt::Display for MissingOcrLanguages {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("No Windows OCR languages are installed")
    }
}
impl std::error::Error for MissingOcrLanguages {}
pub struct WindowsOcr;
/// The sole available OCR engine. Both recognition and translation resolve it
/// here until a configurable engine registry is introduced.
pub(crate) fn active_text_engine() -> std::sync::Arc<dyn TextEngine> {
    std::sync::Arc::new(WindowsOcr)
}
struct Apartment;
impl Apartment {
    fn new() -> anyhow::Result<Self> {
        // Activation factories are cached across workers. Keep their MTA alive for the process.
        static MTA: std::sync::OnceLock<Result<usize, String>> = std::sync::OnceLock::new();
        MTA.get_or_init(|| {
            unsafe { CoIncrementMTAUsage() }
                .map(|cookie| cookie.0 as usize)
                .map_err(|error| error.to_string())
        })
        .as_ref()
        .map_err(|error| anyhow::anyhow!(error.clone()))?;
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }
            .context("Cannot initialize Windows OCR apartment")?;
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}

impl TextEngine for WindowsOcr {
    fn max_dimension(&self) -> u32 {
        if std::env::var_os("VANE_OCR_TRACE").is_some() {
            eprintln!("OCR max dimension begin");
        }
        Apartment::new()
            .and_then(|_apartment| Ok(OcrEngine::MaxImageDimension()?))
            .unwrap_or(4096)
    }
    fn recognize(
        &self,
        image: GrayImage,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = anyhow::Result<TextRecognition>> + Send>> {
        Box::pin(async move {
            tokio::task::spawn_blocking(move || recognize_native(image, cancel)).await?
        })
    }
}

pub fn installed_languages() -> anyhow::Result<Vec<String>> {
    let _apartment = Apartment::new()?;
    let languages = OcrEngine::AvailableRecognizerLanguages()?;
    (0..languages.Size()?)
        .map(|i| Ok(languages.GetAt(i)?.LanguageTag()?.to_string()))
        .collect()
}

pub fn smoke(path: &std::path::Path) -> anyhow::Result<()> {
    let languages = installed_languages()?;
    eprintln!("Installed Windows OCR languages: {}", languages.join(", "));
    if languages.is_empty() {
        return Err(MissingOcrLanguages.into());
    }
    let source = crate::recognition_input::read(path)?;
    let mut manager = vane_core::recognition::OcrManager::new();
    let request = manager.start(source, vane_core::recognition::RecognitionMode::Text)?;
    let runtime = tokio::runtime::Runtime::new()?;
    let result = runtime.block_on(request.run(std::sync::Arc::new(WindowsOcr)))?;
    eprintln!(
        "Native OCR {} ({} ms): {:?}",
        result.engine,
        result.elapsed.as_millis(),
        result.text
    );
    ensure!(
        result.text.contains("VANE") && result.text.contains("123"),
        "Native OCR did not recover the known fixture text"
    );
    manager.close();
    Ok(())
}

fn recognize_native(
    image: GrayImage,
    cancel: CancellationToken,
) -> anyhow::Result<TextRecognition> {
    let _apartment = Apartment::new()?;
    ensure!(!cancel.is_cancelled(), "Recognition cancelled");
    let trace = std::env::var_os("VANE_OCR_TRACE").is_some();
    if trace {
        eprintln!("OCR apartment ready");
    }
    let languages = OcrEngine::AvailableRecognizerLanguages()?;
    if languages.Size()? == 0 {
        return Err(MissingOcrLanguages.into());
    }
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        .or_else(|_| OcrEngine::TryCreateFromLanguage(&languages.GetAt(0)?))?;
    if trace {
        eprintln!("OCR engine ready");
    }
    let max = OcrEngine::MaxImageDimension()?;
    ensure!(
        image.width() <= max && image.height() <= max,
        "Image exceeds Windows OCR limit"
    );
    let writer = DataWriter::new()?;
    writer.WriteBytes(image.as_raw())?;
    if trace {
        eprintln!("OCR buffer ready");
    }
    let buffer = writer.DetachBuffer()?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &buffer,
        BitmapPixelFormat::Gray8,
        image.width() as i32,
        image.height() as i32,
    )?;
    if trace {
        eprintln!("OCR bitmap ready");
    }
    let operation = engine.RecognizeAsync(&bitmap)?;
    if trace {
        eprintln!("OCR operation started");
    }
    while operation.Status()?.0 == 0 {
        if cancel.is_cancelled() {
            let _ = operation.Cancel();
            anyhow::bail!("Recognition cancelled");
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    ensure!(!cancel.is_cancelled(), "Recognition cancelled");
    let result = operation.GetResults()?;
    if trace {
        eprintln!("OCR operation completed");
    }
    let lines = result.Lines()?;
    let mut text = String::new();
    let mut previous_bottom: Option<f32> = None;
    let mut previous_height = 0_f32;
    for i in 0..lines.Size()? {
        let line = lines.GetAt(i)?;
        let words = line.Words()?;
        let mut top = f32::MAX;
        let mut bottom = 0_f32;
        for j in 0..words.Size()? {
            let rect = words.GetAt(j)?.BoundingRect()?;
            top = top.min(rect.Y);
            bottom = bottom.max(rect.Y + rect.Height);
        }
        if !text.is_empty() {
            text.push('\n');
            if previous_bottom.is_some_and(|last| top - last > previous_height * 0.8) {
                text.push('\n');
            }
        }
        text.push_str(&line.Text()?.to_string());
        previous_bottom = Some(bottom);
        previous_height = (bottom - top).max(1.);
    }
    Ok(TextRecognition {
        text,
        language: engine.RecognizerLanguage()?.LanguageTag()?.to_string(),
    })
}

#[cfg(test)]
mod error_tests {
    use super::*;
    #[test]
    fn missing_languages_retains_type_through_context() {
        let error = anyhow::Error::new(MissingOcrLanguages)
            .context("Decode request")
            .context("Recognition worker");
        assert!(error.is::<MissingOcrLanguages>());
        assert_eq!(error.to_string(), "Recognition worker");
        assert!(
            !anyhow::anyhow!("No Windows OCR languages are installed").is::<MissingOcrLanguages>()
        );
    }
}
