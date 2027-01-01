use anyhow::{Context, ensure};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{ffi::c_void, mem::size_of, ptr};
use vane_core::capture::{Frame, PhysicalRect, pixel_bytes};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::DwmFlush, Gdi::*},
    System::Threading::CreateMutexW,
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}
pub struct SingleInstance(HANDLE);
impl SingleInstance {
    pub fn acquire() -> anyhow::Result<Option<Self>> {
        // The named mutex is retained for the entire application lifetime.
        let handle = unsafe {
            CreateMutexW(
                ptr::null(),
                0,
                wide("Local\\Vane-Snip.Application").as_ptr(),
            )
        };
        ensure!(
            !handle.is_null(),
            "Cannot establish single-instance protection: {}",
            std::io::Error::last_os_error()
        );
        let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        if existed {
            unsafe { CloseHandle(handle) };
            let window = unsafe { FindWindowW(ptr::null(), wide("Vane-Snip").as_ptr()) };
            if !window.is_null() {
                unsafe {
                    ShowWindow(window, SW_RESTORE);
                    SetForegroundWindow(window);
                }
            };
            return Ok(None);
        }
        Ok(Some(Self(handle)))
    }
}
impl Drop for SingleInstance {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

pub fn hwnd(window: &gpui::Window) -> anyhow::Result<HWND> {
    match HasWindowHandle::window_handle(window)
        .map_err(|error| anyhow::anyhow!("Window handle unavailable: {error:?}"))?
        .as_raw()
    {
        RawWindowHandle::Win32(handle) => Ok(handle.hwnd.get() as HWND),
        _ => anyhow::bail!("Expected a native Windows window"),
    }
}
pub fn hide(window: &gpui::Window) {
    if let Ok(handle) = hwnd(window) {
        unsafe { ShowWindow(handle, SW_HIDE) };
    }
}
pub fn is_visible(window: &gpui::Window) -> bool {
    hwnd(window).is_ok_and(|handle| unsafe { IsWindowVisible(handle) } != 0)
}
pub fn show(window: &gpui::Window) {
    if let Ok(handle) = hwnd(window) {
        unsafe {
            ShowWindow(handle, SW_RESTORE);
            SetForegroundWindow(handle);
        }
    }
}
pub fn capture_mouse(window: &gpui::Window) {
    if let Ok(handle) = hwnd(window) {
        unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::SetCapture(handle) };
    }
}
pub fn release_mouse() {
    unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture() };
}

pub fn position_overlay(window: &mut gpui::Window, bounds: PhysicalRect) -> anyhow::Result<()> {
    let handle = hwnd(window)?;
    // SetWindowPos uses physical coordinates on this per-monitor-aware UI thread.
    unsafe {
        SetWindowLongPtrW(handle, GWL_STYLE, (WS_POPUP | WS_VISIBLE) as isize);
        SetWindowLongPtrW(
            handle,
            GWL_EXSTYLE,
            (WS_EX_TOOLWINDOW | WS_EX_TOPMOST) as isize,
        );
        ensure!(
            SetWindowPos(
                handle,
                HWND_TOPMOST,
                bounds.x,
                bounds.y,
                bounds.width.try_into()?,
                bounds.height.try_into()?,
                SWP_FRAMECHANGED | SWP_SHOWWINDOW
            ) != 0,
            "Cannot position capture overlay: {}",
            std::io::Error::last_os_error()
        );
        let dpi = GetDpiForWindow(handle);
        ensure!(dpi > 0, "Cannot read capture window DPI");
        // GPUI consumes WM_DPICHANGED and updates its logical-to-physical scale.
    }
    Ok(())
}

pub(crate) struct PhysicalCoordinates(DPI_AWARENESS_CONTEXT);
impl PhysicalCoordinates {
    pub(crate) fn enter() -> anyhow::Result<Self> {
        let previous =
            unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        ensure!(!previous.is_null(), "Cannot enter physical-coordinate mode");
        Ok(Self(previous))
    }
}
impl Drop for PhysicalCoordinates {
    fn drop(&mut self) {
        unsafe { SetThreadDpiAwarenessContext(self.0) };
    }
}

pub fn freeze_desktop() -> anyhow::Result<Vec<Frame>> {
    let _physical = PhysicalCoordinates::enter()?;
    // Complete composition after hiding our own window, before any overlays exist.
    unsafe { DwmFlush() };
    let mut rectangles = Vec::<RECT>::new();
    unsafe extern "system" fn collect(_: HMONITOR, _: HDC, rect: *mut RECT, data: LPARAM) -> i32 {
        // EnumDisplayMonitors invokes this synchronously with our live Vec pointer.
        unsafe { (&mut *(data as *mut Vec<RECT>)).push(*rect) };
        1
    }
    ensure!(
        unsafe {
            EnumDisplayMonitors(
                ptr::null_mut(),
                ptr::null(),
                Some(collect),
                &mut rectangles as *mut _ as LPARAM,
            )
        } != 0,
        "Cannot enumerate displays"
    );
    rectangles
        .into_iter()
        .map(|rect| {
            let bounds = PhysicalRect::new(
                rect.left,
                rect.top,
                (i64::from(rect.right) - i64::from(rect.left)).try_into()?,
                (i64::from(rect.bottom) - i64::from(rect.top)).try_into()?,
            )?;
            capture_frame(bounds)
        })
        .collect()
}

pub(crate) struct ScreenDc(pub(crate) HDC);
impl Drop for ScreenDc {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { ReleaseDC(ptr::null_mut(), self.0) };
        }
    }
}
pub(crate) struct MemoryDc(pub(crate) HDC);
impl Drop for MemoryDc {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { DeleteDC(self.0) };
        }
    }
}
pub(crate) struct Bitmap(pub(crate) HBITMAP);
impl Drop for Bitmap {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { DeleteObject(self.0) };
        }
    }
}

/// Owns capture resources during both partial setup and pixel acquisition.
pub(crate) struct CaptureDc {
    // After restoring the selected object, fields drop in this order.
    pub(crate) bitmap: Bitmap,
    pub(crate) memory: MemoryDc,
    pub(crate) screen: ScreenDc,
    previous: HGDIOBJ,
}
impl CaptureDc {
    pub(crate) fn new() -> Self {
        Self {
            bitmap: Bitmap(ptr::null_mut()),
            memory: MemoryDc(ptr::null_mut()),
            screen: ScreenDc(unsafe { GetDC(ptr::null_mut()) }),
            previous: ptr::null_mut(),
        }
    }
    pub(crate) fn select_bitmap(&mut self) -> HGDIOBJ {
        self.previous = unsafe { SelectObject(self.memory.0, self.bitmap.0) };
        self.previous
    }
    pub(crate) fn restore_bitmap(&mut self) {
        if !self.previous.is_null() && self.previous as isize != -1 {
            unsafe { SelectObject(self.memory.0, self.previous) };
        }
        self.previous = ptr::null_mut();
    }
}
impl Drop for CaptureDc {
    fn drop(&mut self) {
        self.restore_bitmap();
    }
}
fn capture_frame(bounds: PhysicalRect) -> anyhow::Result<Frame> {
    let mut rgba = vec![0; pixel_bytes(bounds.width, bounds.height)?];
    let screen = ScreenDc(unsafe { GetDC(ptr::null_mut()) });
    ensure!(!screen.0.is_null(), "Cannot access screen DC");
    let memory = MemoryDc(unsafe { CreateCompatibleDC(screen.0) });
    ensure!(!memory.0.is_null(), "Cannot create capture DC");
    let width = i32::try_from(bounds.width)?;
    let height = i32::try_from(bounds.height)?;
    let bitmap = Bitmap(unsafe { CreateCompatibleBitmap(screen.0, width, height) });
    ensure!(!bitmap.0.is_null(), "Cannot allocate capture bitmap");
    let previous = unsafe { SelectObject(memory.0, bitmap.0) };
    ensure!(
        !previous.is_null() && previous as isize != -1,
        "Cannot select capture bitmap"
    );
    let copied = unsafe {
        BitBlt(
            memory.0,
            0,
            0,
            width,
            height,
            screen.0,
            bounds.x,
            bounds.y,
            SRCCOPY | CAPTUREBLT,
        )
    };
    let capture_error = std::io::Error::last_os_error();
    unsafe { SelectObject(memory.0, previous) };
    ensure!(copied != 0, "Desktop capture failed: {capture_error}");
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..unsafe { std::mem::zeroed() }
        },
        ..unsafe { std::mem::zeroed() }
    };
    let lines = unsafe {
        GetDIBits(
            screen.0,
            bitmap.0,
            0,
            bounds.height,
            rgba.as_mut_ptr().cast::<c_void>(),
            &mut info,
            DIB_RGB_COLORS,
        )
    };
    ensure!(
        lines == height,
        "Cannot read all captured pixels: {}",
        std::io::Error::last_os_error()
    );
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    Frame::new(bounds, rgba.into()).context("Invalid captured frame")
}
