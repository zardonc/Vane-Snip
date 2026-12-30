//! GPUI display boundary. Domain rasters, clipboard payloads and encoders stay straight RGBA.
use gpui::RenderImage;
use std::sync::Arc;

pub fn render_image(width: u32, height: u32, rgba: &[u8]) -> anyhow::Result<Arc<RenderImage>> {
    let mut bgra = rgba.to_vec();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let frame = image::RgbaImage::from_raw(width, height, bgra)
        .ok_or_else(|| anyhow::anyhow!("Invalid preview image"))?;
    Ok(Arc::new(RenderImage::new(vec![image::Frame::new(frame)])))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_preserves_distinct_channel_colors_and_source_alpha() {
        let source = [17, 101, 231, 255, 209, 37, 83, 128];
        let preview = render_image(2, 1, &source).unwrap();
        assert_eq!(
            preview.as_bytes(0).unwrap(),
            [231, 101, 17, 255, 83, 37, 209, 128]
        );
    }
}
