use anyhow::{Context, ensure};
use std::{io::Cursor, mem::size_of, path::Path};
use vane_core::{capture::pixel_bytes, ports::Raster};
use windows_sys::Win32::UI::Controls::Dialogs::*;

/// Decode only bounded local images, without creating an app-owned persistent copy.
pub fn decode(bytes: &[u8]) -> anyhow::Result<Raster> {
    ensure!(
        bytes.len() <= 128 * 1024 * 1024,
        "Image file exceeds 128 MiB"
    );
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(32768);
    limits.max_image_height = Some(32768);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode()?.into_rgba8();
    let (width, height) = image.dimensions();
    ensure!(
        pixel_bytes(width, height)? <= 256 * 1024 * 1024,
        "Recognition image exceeds 256 MiB"
    );
    Ok(Raster {
        width,
        height,
        rgba: image.into_raw(),
    })
}
pub fn read(path: &Path) -> anyhow::Result<Raster> {
    ensure!(
        std::fs::metadata(path)?.len() <= 128 * 1024 * 1024,
        "Image file exceeds 128 MiB"
    );
    decode(&std::fs::read(path)?)
}
pub fn choose(owner: usize) -> anyhow::Result<Option<std::path::PathBuf>> {
    let filters = crate::native::wide(
        "Images (*.png;*.jpg;*.jpeg;*.webp;*.bmp)\0*.png;*.jpg;*.jpeg;*.webp;*.bmp\0",
    );
    let mut name = vec![0u16; 32768];
    let mut options = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner as _,
        lpstrFilter: filters.as_ptr(),
        lpstrFile: name.as_mut_ptr(),
        nMaxFile: name.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..unsafe { std::mem::zeroed() }
    };
    if unsafe { GetOpenFileNameW(&mut options) } == 0 {
        ensure!(
            unsafe { CommDlgExtendedError() } == 0,
            "Image open dialog failed"
        );
        return Ok(None);
    }
    let end = name
        .iter()
        .position(|c| *c == 0)
        .context("Invalid image filename")?;
    Ok(Some(std::path::PathBuf::from(String::from_utf16(
        &name[..end],
    )?)))
}
