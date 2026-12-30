//! Win32 acquisition adapter. DWM coordinates stay in physical pixels throughout.
use anyhow::ensure;
use std::{
    mem::size_of,
    ptr,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};
use vane_core::{
    capture::{Frame, PhysicalPoint, PhysicalRect, pixel_bytes},
    capture_service::{WindowAcquirer, WindowTarget},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    Storage::Xps::PrintWindow,
    UI::WindowsAndMessaging::*,
};

pub fn cursor() -> anyhow::Result<PhysicalPoint> {
    let mut point = POINT { x: 0, y: 0 };
    ensure!(
        unsafe { GetPhysicalCursorPos(&mut point) } != 0,
        "Cannot read cursor position"
    );
    Ok(PhysicalPoint {
        x: point.x,
        y: point.y,
    })
}
pub fn pressed_keys() -> Vec<u16> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    [
        0x08, 0x09, 0x0d, 0x1b, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x2c, 0x2d,
        0x2e,
    ]
    .into_iter()
    .chain(0x30..=0x39)
    .chain(0x41..=0x5a)
    .chain(0x70..=0x7b)
    .filter(|key| unsafe { GetAsyncKeyState(i32::from(*key)) } < 0)
    .collect()
}
pub fn recorded_key(key: u16) -> (String, vane_core::hotkeys::KeyModifiers) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    let down = |key| unsafe { GetAsyncKeyState(key) } < 0;
    let modifiers = vane_core::hotkeys::KeyModifiers {
        ctrl: down(0x11),
        alt: down(0x12),
        shift: down(0x10),
        win: down(0x5b) || down(0x5c),
    };
    let name = match key {
        0x08 => "Backspace".into(),
        0x09 => "Tab".into(),
        0x0d => "Enter".into(),
        0x1b => "Escape".into(),
        0x20 => "Space".into(),
        0x21 => "PageUp".into(),
        0x22 => "PageDown".into(),
        0x23 => "End".into(),
        0x24 => "Home".into(),
        0x25 => "ArrowLeft".into(),
        0x26 => "ArrowUp".into(),
        0x27 => "ArrowRight".into(),
        0x28 => "ArrowDown".into(),
        0x2c => "PrintScreen".into(),
        0x2d => "Insert".into(),
        0x2e => "Delete".into(),
        0x70..=0x7b => format!("F{}", key - 0x70 + 1),
        _ => char::from_u32(u32::from(key)).unwrap_or('?').to_string(),
    };
    (name, modifiers)
}
fn visible_bounds(handle: HWND) -> Option<PhysicalRect> {
    let mut rect = RECT::default();
    let result = unsafe {
        DwmGetWindowAttribute(
            handle,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&mut rect as *mut RECT).cast(),
            size_of::<RECT>() as u32,
        )
    };
    if result < 0 {
        return None;
    }
    PhysicalRect::new(
        rect.left,
        rect.top,
        (rect.right - rect.left).try_into().ok()?,
        (rect.bottom - rect.top).try_into().ok()?,
    )
    .ok()
}
/// EnumWindows supplies the actual top-to-bottom Z-order, rather than an HWND point guess.
pub fn targets() -> Vec<WindowTarget> {
    unsafe extern "system" fn collect(handle: HWND, data: LPARAM) -> i32 {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(handle, &mut pid) };
        let visible = unsafe { IsWindowVisible(handle) } != 0;
        let minimized = unsafe { IsIconic(handle) } != 0;
        let mut cloaked: u32 = 0;
        let cloak_status = unsafe {
            DwmGetWindowAttribute(
                handle,
                DWMWA_CLOAKED as u32,
                (&mut cloaked as *mut u32).cast(),
                size_of::<u32>() as u32,
            )
        };
        let mut class = [0u16; 256];
        let class_len = unsafe { GetClassNameW(handle, class.as_mut_ptr(), class.len() as i32) }
            .max(0) as usize;
        let class = String::from_utf16_lossy(&class[..class_len]);
        let excluded = pid == std::process::id()
            || matches!(
                class.as_str(),
                "Progman"
                    | "WorkerW"
                    | "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "tooltips_class32"
            );
        if !visible || minimized || cloaked != 0 || cloak_status < 0 || excluded {
            return 1;
        }
        if let Some(bounds) = visible_bounds(handle) {
            let mut title = [0u16; 512];
            let len = unsafe { GetWindowTextW(handle, title.as_mut_ptr(), title.len() as i32) }
                .max(0) as usize;
            let target = WindowTarget {
                id: handle as usize,
                bounds,
                title: String::from_utf16_lossy(&title[..len]),
                visible,
                minimized,
                cloaked: false,
                excluded,
            };
            unsafe { (&mut *(data as *mut Vec<WindowTarget>)).push(target) };
        }
        1
    }
    let mut windows = Vec::new();
    unsafe { EnumWindows(Some(collect), &mut windows as *mut _ as LPARAM) };
    windows
}

static PRINT_BUSY: AtomicBool = AtomicBool::new(false);
pub struct NativeWindowAcquirer;
impl WindowAcquirer for NativeWindowAcquirer {
    fn acquire(&self, target: &WindowTarget) -> anyhow::Result<Frame> {
        ensure!(
            !PRINT_BUSY.swap(true, Ordering::AcqRel),
            "A previous application has not answered window acquisition"
        );
        let target = target.clone();
        let (send, receive) = mpsc::sync_channel(1);
        let spawned = std::thread::Builder::new()
            .name("vane-print-window".into())
            .spawn(move || {
                struct Guard;
                impl Drop for Guard {
                    fn drop(&mut self) {
                        PRINT_BUSY.store(false, Ordering::Release);
                    }
                }
                let _guard = Guard;
                let _ = send.send(print_window(&target));
            });
        if spawned.is_err() {
            PRINT_BUSY.store(false, Ordering::Release);
            anyhow::bail!("Cannot start window acquisition");
        }
        // PrintWindow asks the target application to paint synchronously. One bounded
        // helper prevents a hung foreign process from freezing GPUI or spawning more helpers.
        receive
            .recv_timeout(Duration::from_millis(350))
            .map_err(|_| anyhow::anyhow!("Window capture timed out; using frozen desktop"))?
    }
}

struct CaptureDc {
    screen: HDC,
    memory: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
}
impl Drop for CaptureDc {
    fn drop(&mut self) {
        unsafe {
            if !self.previous.is_null() {
                SelectObject(self.memory, self.previous);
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
fn print_window(target: &WindowTarget) -> anyhow::Result<Frame> {
    let _physical = crate::native::PhysicalCoordinates::enter()?;
    let handle = target.id as HWND;
    ensure!(
        visible_bounds(handle) == Some(target.bounds),
        "Window moved before acquisition"
    );
    let mut outer = RECT::default();
    ensure!(
        unsafe { GetWindowRect(handle, &mut outer) } != 0,
        "Cannot read window buffer bounds"
    );
    let width: u32 = (outer.right - outer.left).try_into()?;
    let height: u32 = (outer.bottom - outer.top).try_into()?;
    let bytes = pixel_bytes(width, height)?;
    let mut dc = CaptureDc {
        screen: unsafe { GetDC(ptr::null_mut()) },
        memory: ptr::null_mut(),
        bitmap: ptr::null_mut(),
        previous: ptr::null_mut(),
    };
    ensure!(!dc.screen.is_null(), "Cannot acquire screen device context");
    dc.memory = unsafe { CreateCompatibleDC(dc.screen) };
    ensure!(
        !dc.memory.is_null(),
        "Cannot allocate window device context"
    );
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width.try_into()?,
            biHeight: -i32::try_from(height)?,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..unsafe { std::mem::zeroed() }
        },
        ..unsafe { std::mem::zeroed() }
    };
    let mut pixels = ptr::null_mut();
    dc.bitmap = unsafe {
        CreateDIBSection(
            dc.screen,
            &info,
            DIB_RGB_COLORS,
            &mut pixels,
            ptr::null_mut(),
            0,
        )
    };
    ensure!(
        !dc.bitmap.is_null() && !pixels.is_null(),
        "Cannot allocate window buffer"
    );
    unsafe { ptr::write_bytes(pixels.cast::<u8>(), 0, bytes) };
    dc.previous = unsafe { SelectObject(dc.memory, dc.bitmap) };
    ensure!(
        !dc.previous.is_null() && dc.previous as isize != -1,
        "Cannot select window bitmap"
    );
    ensure!(
        unsafe { PrintWindow(handle, dc.memory, PW_RENDERFULLCONTENT) } != 0,
        "Application does not support direct window capture"
    );
    unsafe { GdiFlush() };
    ensure!(
        visible_bounds(handle) == Some(target.bounds),
        "Window moved during acquisition"
    );
    let x: u32 = (target.bounds.x - outer.left).try_into()?;
    let y: u32 = (target.bounds.y - outer.top).try_into()?;
    ensure!(
        x + target.bounds.width <= width && y + target.bounds.height <= height,
        "DWM bounds exceed window buffer"
    );
    let source = unsafe { std::slice::from_raw_parts(pixels.cast::<u8>(), bytes) };
    let mut rgba = vec![0; pixel_bytes(target.bounds.width, target.bounds.height)?];
    for row in 0..target.bounds.height as usize {
        let start = ((row + y as usize) * width as usize + x as usize) * 4;
        let dst = row * target.bounds.width as usize * 4;
        let count = target.bounds.width as usize * 4;
        rgba[dst..dst + count].copy_from_slice(&source[start..start + count]);
    }
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    Frame::new(target.bounds, rgba.into())
}
