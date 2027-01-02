use super::{LlmContentPart, LlmError, LlmMessage, LlmProvider, LlmRequest, LlmResponseFormat};
use base64::Engine as _;
use image::ImageEncoder as _;
use tokio_util::sync::CancellationToken;

/// A fixed, high contrast bitmap. Glyphs are 5x7 pixels, enlarged threefold.
pub fn vision_test_png() -> image::ImageResult<Vec<u8>> {
    letters_png([0, 1])
}

fn letters_png(letters: [usize; 2]) -> image::ImageResult<Vec<u8>> {
    let glyphs: [[u8; 7]; 8] = [
        [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        [
            0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001,
        ],
        [
            0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110,
        ],
        [
            0b01111, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b01111,
        ],
        [
            0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110,
        ],
        [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111,
        ],
        [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
    ];
    let mut image = image::GrayImage::from_pixel(64, 32, image::Luma([255]));
    for (letter, glyph_index) in letters.into_iter().enumerate() {
        let glyph = &glyphs[glyph_index];
        for (row, bits) in glyph.iter().enumerate() {
            for column in 0..5 {
                if bits & (1 << (4 - column)) != 0 {
                    for y in 0..3 {
                        for x in 0..3 {
                            image.put_pixel(
                                15 + letter as u32 * 19 + column * 3 + x,
                                5 + row as u32 * 3 + y,
                                image::Luma([0]),
                            );
                        }
                    }
                }
            }
        }
    }
    let mut output = Vec::new();
    image::codecs::png::PngEncoder::new(&mut output).write_image(
        image.as_raw(),
        64,
        32,
        image::ExtendedColorType::L8,
    )?;
    Ok(output)
}

pub struct ProbeResult {
    pub elapsed: std::time::Duration,
    pub response: String,
    pub passed: bool,
}

pub async fn run(
    provider: &dyn LlmProvider,
    model: &str,
    vision: bool,
    cancel: CancellationToken,
) -> Result<ProbeResult, LlmError> {
    let mut parts = vec![LlmContentPart::Text(
        if vision {
            "Read the letters in the image. Reply with only those letters."
        } else {
            "Reply with only OK."
        }
        .into(),
    )];
    if vision {
        let png = vision_test_png().map_err(|_| LlmError::InvalidRequest)?;
        parts.push(LlmContentPart::ImageDataUrl {
            url: format!(
                "data:image/png;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(png)
            ),
            detail: None,
        });
    }
    let request = LlmRequest {
        model: model.into(),
        messages: vec![LlmMessage::user_parts(parts)],
        temperature: None,
        max_tokens: Some(32),
        stream: true,
        response_format: LlmResponseFormat::Text,
    };
    let start = std::time::Instant::now();
    let result = provider.complete(request, cancel, &mut |_| {}).await?;
    let passed = response_matches(&result.text, "OK");
    Ok(ProbeResult {
        elapsed: start.elapsed(),
        response: result.text,
        passed,
    })
}

fn response_matches(response: &str, expected: &str) -> bool {
    response
        .trim()
        .trim_matches(['"', '\'', '.', '!', ' '])
        .eq_ignore_ascii_case(expected)
}
