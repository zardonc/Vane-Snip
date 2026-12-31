//! Ephemeral, local recognition. Raster pixels never enter a history store.
use crate::ports::Raster;
use anyhow::{Context, ensure};
use image::{DynamicImage, GrayImage, RgbaImage};
use std::sync::{
    Arc, Mutex, Weak,
    atomic::{AtomicU64, Ordering},
};
pub use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RecognitionMode {
    #[default]
    Text,
    Qr,
}

static NEXT_REQUEST: AtomicU64 = AtomicU64::new(1);
pub type ImageCache = Mutex<Option<Arc<Raster>>>;

/// Tickets hold only a weak cache reference. Cancellation/close clears the source even if a ticket survives.
#[derive(Clone)]
pub struct RecognitionRequest {
    id: u64,
    mode: RecognitionMode,
    cancel: CancellationToken,
    image: Weak<ImageCache>,
}
impl RecognitionRequest {
    pub fn id(&self) -> u64 {
        self.id
    }
    pub fn mode(&self) -> RecognitionMode {
        self.mode
    }
    pub fn cancellation(&self) -> &CancellationToken {
        &self.cancel
    }
    pub fn with_image<T>(
        &self,
        work: impl FnOnce(&Raster) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        ensure!(!self.cancel.is_cancelled(), "Recognition cancelled");
        let image = self.image.upgrade().context("Recognition window closed")?;
        let locked = image
            .lock()
            .map_err(|_| anyhow::anyhow!("Recognition cache unavailable"))?;
        let raster = locked
            .as_ref()
            .context("Recognition window closed")?
            .clone();
        drop(locked);
        drop(image);
        let result = work(&raster)?;
        ensure!(!self.cancel.is_cancelled(), "Recognition cancelled");
        Ok(result)
    }
}

#[derive(Default)]
pub struct OcrManager {
    image: Option<Arc<ImageCache>>,
    current: Option<RecognitionRequest>,
}
impl OcrManager {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn start(
        &mut self,
        image: Raster,
        mode: RecognitionMode,
    ) -> anyhow::Result<RecognitionRequest> {
        ensure!(
            image.width > 0
                && image.height > 0
                && image.rgba.len() == crate::capture::pixel_bytes(image.width, image.height)?,
            "Invalid recognition pixels"
        );
        self.close();
        self.image = Some(Arc::new(Mutex::new(Some(Arc::new(image)))));
        self.rerun(mode)
    }
    pub fn rerun(&mut self, mode: RecognitionMode) -> anyhow::Result<RecognitionRequest> {
        let image = self.image.as_ref().context("Recognition window closed")?;
        if let Some(request) = &self.current {
            request.cancel.cancel();
        }
        let request = RecognitionRequest {
            id: NEXT_REQUEST.fetch_add(1, Ordering::Relaxed),
            mode,
            cancel: CancellationToken::new(),
            image: Arc::downgrade(image),
        };
        self.current = Some(request.clone());
        Ok(request)
    }
    pub fn is_current(&self, id: u64) -> bool {
        self.current
            .as_ref()
            .is_some_and(|r| r.id == id && !r.cancel.is_cancelled())
    }
    pub fn image_weak(&self) -> Option<Weak<ImageCache>> {
        self.image.as_ref().map(Arc::downgrade)
    }
    /// Cancel in-flight recognition while retaining the source for a mode rerun.
    pub fn cancel(&mut self) {
        if let Some(request) = self.current.take() {
            request.cancel.cancel();
        }
    }
    pub fn close(&mut self) {
        self.cancel();
        if let Some(image) = self.image.take()
            && let Ok(mut image) = image.lock()
        {
            *image = None;
        }
    }
}
impl Drop for OcrManager {
    fn drop(&mut self) {
        self.close();
    }
}

pub struct TextRecognition {
    pub text: String,
    pub language: String,
}
/// Operating-system boundary. Test substitutes do not establish native OCR acceptance.
pub trait TextEngine: Send + Sync + 'static {
    fn max_dimension(&self) -> u32 {
        4096
    }
    fn recognize(
        &self,
        image: GrayImage,
        cancel: CancellationToken,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = anyhow::Result<TextRecognition>> + Send>>;
}

pub struct RecognitionOutput {
    pub text: String,
    pub qr: Vec<QrResult>,
    pub engine: String,
    pub mode: RecognitionMode,
    pub elapsed: std::time::Duration,
}

impl RecognitionRequest {
    pub async fn run(self, engine: Arc<dyn TextEngine>) -> anyhow::Result<RecognitionOutput> {
        let started = std::time::Instant::now();
        let work = self.clone();
        let max_dimension = engine.max_dimension();
        enum Prepared {
            Qr(Vec<QrResult>),
            Text(GrayImage),
        }
        let prepare = tokio::task::spawn_blocking(move || {
            work.with_image(|image| match work.mode {
                RecognitionMode::Qr => decode_qr(image, &work.cancel).map(Prepared::Qr),
                RecognitionMode::Text => {
                    preprocess_text_image(image, max_dimension).map(|p| Prepared::Text(p.image))
                }
            })
        });
        let prepared = tokio::select! {
            _ = self.cancel.cancelled() => anyhow::bail!("Recognition cancelled"),
            result = prepare => result??,
        };
        let (text, qr, engine_label) = match prepared {
            Prepared::Qr(qr) => (
                qr.iter()
                    .map(|q| q.text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n\n"),
                qr,
                "rqrr · dual grayscale".into(),
            ),
            Prepared::Text(image) => {
                let result = tokio::select! {
                    _ = self.cancel.cancelled() => anyhow::bail!("Recognition cancelled"),
                    result = engine.recognize(image, self.cancel.clone()) => result?,
                };
                (
                    postprocess_text(&result.text, false),
                    Vec::new(),
                    format!("Windows.Media.Ocr · {}", result.language),
                )
            }
        };
        ensure!(!self.cancel.is_cancelled(), "Recognition cancelled");
        Ok(RecognitionOutput {
            text,
            qr,
            engine: engine_label,
            mode: self.mode,
            elapsed: started.elapsed(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QrResult {
    pub text: String,
    pub bounds: [(i32, i32); 4],
}

fn grayscale(raster: &Raster) -> anyhow::Result<GrayImage> {
    ensure!(
        raster.width > 0 && raster.height > 0,
        "Empty recognition image"
    );
    let mut image = RgbaImage::from_raw(raster.width, raster.height, raster.rgba.clone())
        .context("Invalid recognition image")?;
    for pixel in image.pixels_mut() {
        let alpha = u32::from(pixel[3]);
        for channel in &mut pixel.0[..3] {
            *channel = ((u32::from(*channel) * alpha + 255 * (255 - alpha)) / 255) as u8;
        }
        pixel[3] = 255;
    }
    Ok(DynamicImage::ImageRgba8(image).to_luma8())
}

pub fn decode_qr(raster: &Raster, cancel: &CancellationToken) -> anyhow::Result<Vec<QrResult>> {
    let gray = grayscale(raster)?;
    let mut results = Vec::new();
    for inverted in [false, true] {
        ensure!(!cancel.is_cancelled(), "Recognition cancelled");
        let mut channel = gray.clone();
        if inverted {
            image::imageops::invert(&mut channel);
        }
        let mut prepared = rqrr::PreparedImage::prepare(channel);
        for grid in prepared.detect_grids() {
            ensure!(!cancel.is_cancelled(), "Recognition cancelled");
            if let Ok((_, text)) = grid.decode() {
                let bounds = grid.bounds.map(|p| (p.x, p.y));
                if !results
                    .iter()
                    .any(|q: &QrResult| q.text == text && q.bounds == bounds)
                {
                    results.push(QrResult { text, bounds });
                }
            }
        }
    }
    Ok(results)
}

/// Validate again at click time. Decoded payloads never trigger an automatic action.
pub fn safe_web_url(text: &str) -> Option<String> {
    if text.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let url = url::Url::parse(text).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    Some(url.into())
}

pub struct PreparedTextImage {
    pub image: GrayImage,
    pub inverted: bool,
    pub scale: u32,
    pub padding: u32,
}

/// Bicubic small-image enlargement, adaptive quiet border and dark-background inversion.
pub fn preprocess_text_image(
    raster: &Raster,
    max_dimension: u32,
) -> anyhow::Result<PreparedTextImage> {
    ensure!(max_dimension >= 32, "OCR engine image limit is too small");
    let mut gray = grayscale(raster)?;
    let dark = gray.pixels().filter(|p| p[0] < 128).count();
    let inverted = dark > gray.as_raw().len() / 2;
    if inverted {
        image::imageops::invert(&mut gray);
    }
    let longest = gray.width().max(gray.height());
    let desired_scale = if longest < 600 {
        (600 / longest).clamp(2, 4)
    } else {
        1
    };
    let padding = (longest / 50).clamp(8, 32).min(max_dimension / 8);
    let available = max_dimension - 2 * padding;
    let scale = desired_scale.min((available / longest).max(1));
    let factor = (f64::from(available) / f64::from(longest)).min(f64::from(scale));
    let width = (f64::from(gray.width()) * factor).round().max(1.) as u32;
    let height = (f64::from(gray.height()) * factor).round().max(1.) as u32;
    let resized = image::imageops::resize(
        &gray,
        width,
        height,
        image::imageops::FilterType::CatmullRom,
    );
    let mut image = GrayImage::from_pixel(
        width + 2 * padding,
        height + 2 * padding,
        image::Luma([255]),
    );
    image::imageops::replace(&mut image, &resized, i64::from(padding), i64::from(padding));
    Ok(PreparedTextImage {
        image,
        inverted,
        scale,
        padding,
    })
}

/// Preserve paragraph boundaries by default; optional joining affects only adjacent nonblank lines.
pub fn postprocess_text(text: &str, merge_line_breaks: bool) -> String {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut output = String::new();
    let mut previous_nonblank = false;
    for line in normalized.trim().lines() {
        let line = line.trim();
        if !output.is_empty() {
            output.push(
                if merge_line_breaks && previous_nonblank && !line.is_empty() {
                    ' '
                } else {
                    '\n'
                },
            );
        }
        output.push_str(line);
        previous_nonblank = !line.is_empty();
    }
    output
}
