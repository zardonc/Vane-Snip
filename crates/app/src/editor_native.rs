//! Native smoke evidence captures only the editor's own client rectangle.
use crate::native::CaptureDc;
use anyhow::ensure;
use std::mem::size_of;
use vane_core::ports::Raster;
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*};
pub fn capture_client(window: &gpui::Window) -> anyhow::Result<Raster> {
    let hwnd = crate::native::hwnd(window)?;
    let mut rect = RECT::default();
    let mut origin = POINT::default();
    ensure!(
        unsafe { GetClientRect(hwnd, &mut rect) } != 0,
        "Cannot read editor client bounds"
    );
    ensure!(
        unsafe { ClientToScreen(hwnd, &mut origin) } != 0,
        "Cannot locate editor window"
    );
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    ensure!(width > 0 && height > 0, "Empty editor client");
    let mut capture = CaptureDc::new();
    ensure!(!capture.screen.0.is_null(), "Cannot access display pixels");
    capture.memory.0 = unsafe { CreateCompatibleDC(capture.screen.0) };
    ensure!(
        !capture.memory.0.is_null(),
        "Cannot allocate editor capture DC"
    );
    capture.bitmap.0 = unsafe { CreateCompatibleBitmap(capture.screen.0, width, height) };
    ensure!(
        !capture.bitmap.0.is_null(),
        "Cannot allocate editor capture bitmap"
    );
    capture.select_bitmap();
    ensure!(
        unsafe {
            BitBlt(
                capture.memory.0,
                0,
                0,
                width,
                height,
                capture.screen.0,
                origin.x,
                origin.y,
                SRCCOPY | CAPTUREBLT,
            )
        } != 0,
        "Cannot capture editor pixels"
    );
    capture.restore_bitmap();
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut rgba = vec![0; vane_core::capture::pixel_bytes(width as u32, height as u32)?];
    ensure!(
        unsafe {
            GetDIBits(
                capture.memory.0,
                capture.bitmap.0,
                0,
                height as u32,
                rgba.as_mut_ptr().cast(),
                &mut info,
                DIB_RGB_COLORS,
            )
        } == height,
        "Incomplete editor evidence capture"
    );
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    Ok(Raster {
        width: width as u32,
        height: height as u32,
        rgba,
    })
}
