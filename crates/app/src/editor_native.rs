//! Native smoke evidence captures only the editor's own client rectangle.
use anyhow::ensure;
use std::{mem::size_of, ptr};
use vane_core::ports::Raster;
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*};
struct Capture {
    screen: HDC,
    memory: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
}
impl Drop for Capture {
    fn drop(&mut self) {
        unsafe {
            if !self.old.is_null() {
                SelectObject(self.memory, self.old);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            if !self.memory.is_null() {
                DeleteDC(self.memory);
            }
            if !self.screen.is_null() {
                ReleaseDC(ptr::null_mut(), self.screen);
            }
        }
    }
}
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
    let mut capture = Capture {
        screen: unsafe { GetDC(ptr::null_mut()) },
        memory: ptr::null_mut(),
        bitmap: ptr::null_mut(),
        old: ptr::null_mut(),
    };
    ensure!(!capture.screen.is_null(), "Cannot access display pixels");
    capture.memory = unsafe { CreateCompatibleDC(capture.screen) };
    ensure!(
        !capture.memory.is_null(),
        "Cannot allocate editor capture DC"
    );
    capture.bitmap = unsafe { CreateCompatibleBitmap(capture.screen, width, height) };
    ensure!(
        !capture.bitmap.is_null(),
        "Cannot allocate editor capture bitmap"
    );
    capture.old = unsafe { SelectObject(capture.memory, capture.bitmap) };
    ensure!(
        unsafe {
            BitBlt(
                capture.memory,
                0,
                0,
                width,
                height,
                capture.screen,
                origin.x,
                origin.y,
                SRCCOPY | CAPTUREBLT,
            )
        } != 0,
        "Cannot capture editor pixels"
    );
    unsafe { SelectObject(capture.memory, capture.old) };
    capture.old = ptr::null_mut();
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
                capture.memory,
                capture.bitmap,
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
