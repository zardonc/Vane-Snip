use crate::{capture::pixel_bytes, ports::Raster};
use anyhow::{Context, ensure};
use image::{DynamicImage, ImageFormat, RgbaImage};
use std::io::Cursor;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFileFormat {
    Png,
    Jpeg,
    WebP,
}
impl ImageFileFormat {
    pub fn from_path(path: &std::path::Path) -> Option<Self> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "png" => Some(Self::Png),
            "jpg" | "jpeg" => Some(Self::Jpeg),
            "webp" => Some(Self::WebP),
            _ => None,
        }
    }
}
pub fn encode(raster: &Raster, format: ImageFileFormat) -> anyhow::Result<Vec<u8>> {
    ensure!(
        raster.rgba.len() == pixel_bytes(raster.width, raster.height)?,
        "Invalid output pixels"
    );
    let mut rgba = raster.rgba.clone();
    if format == ImageFileFormat::Jpeg {
        for pixel in rgba.as_chunks_mut::<4>().0 {
            let alpha = u32::from(pixel[3]);
            for channel in &mut pixel[..3] {
                *channel = ((u32::from(*channel) * alpha + 255 * (255 - alpha) + 127) / 255) as u8;
            }
            pixel[3] = 255;
        }
    }
    let image = DynamicImage::ImageRgba8(
        RgbaImage::from_raw(raster.width, raster.height, rgba).context("Invalid output image")?,
    );
    let (image, format) = match format {
        ImageFileFormat::Png => (image, ImageFormat::Png),
        ImageFileFormat::WebP => (image, ImageFormat::WebP),
        ImageFileFormat::Jpeg => (DynamicImage::ImageRgb8(image.to_rgb8()), ImageFormat::Jpeg),
    };
    let mut bytes = Cursor::new(Vec::new());
    image.write_to(&mut bytes, format)?;
    Ok(bytes.into_inner())
}

/// Windows clipboard payloads: straight-alpha top-down DIBV5 and opaque bottom-up 24-bit DIB.
pub fn clipboard_dibs(raster: &Raster) -> anyhow::Result<(Vec<u8>, Vec<u8>)> {
    ensure!(
        raster.rgba.len() == pixel_bytes(raster.width, raster.height)?,
        "Invalid clipboard pixels"
    );
    let width = i32::try_from(raster.width)?;
    let height = i32::try_from(raster.height)?;
    let mut v5 = vec![0u8; 124];
    let write_u32 = |bytes: &mut Vec<u8>, offset: usize, value: u32| {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes())
    };
    write_u32(&mut v5, 0, 124);
    write_u32(&mut v5, 4, width as u32);
    write_u32(&mut v5, 8, (-height) as u32);
    v5[12..14].copy_from_slice(&1u16.to_le_bytes());
    v5[14..16].copy_from_slice(&32u16.to_le_bytes());
    write_u32(&mut v5, 16, 3);
    write_u32(&mut v5, 20, raster.rgba.len().try_into()?);
    for (offset, value) in [
        (40, 0xff0000),
        (44, 0xff00),
        (48, 0xff),
        (52, 0xff000000),
        (56, 0x73524742),
    ] {
        write_u32(&mut v5, offset, value);
    }
    v5.reserve(raster.rgba.len());
    for pixel in raster.rgba.as_chunks::<4>().0 {
        v5.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
    }
    let stride = (raster.width as usize * 3 + 3) & !3;
    let mut dib = vec![0u8; 40 + stride * raster.height as usize];
    write_u32(&mut dib, 0, 40);
    write_u32(&mut dib, 4, width as u32);
    write_u32(&mut dib, 8, height as u32);
    dib[12..14].copy_from_slice(&1u16.to_le_bytes());
    dib[14..16].copy_from_slice(&24u16.to_le_bytes());
    for y in 0..raster.height as usize {
        for x in 0..raster.width as usize {
            let source = (y * raster.width as usize + x) * 4;
            let target = 40 + (raster.height as usize - 1 - y) * stride + x * 3;
            let alpha = u32::from(raster.rgba[source + 3]);
            for (channel, offset) in [(2, 0), (1, 1), (0, 2)] {
                dib[target + offset] =
                    ((u32::from(raster.rgba[source + channel]) * alpha + 255 * (255 - alpha) + 127)
                        / 255) as u8;
            }
        }
    }
    Ok((v5, dib))
}
