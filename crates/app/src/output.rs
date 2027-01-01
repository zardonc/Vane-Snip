use crate::native::wide;
use anyhow::{Context, ensure};
use std::{mem::size_of, path::PathBuf, ptr};
use vane_core::{
    imaging::{ImageFileFormat, clipboard_dibs, encode},
    ports::Raster,
};
use windows_sys::Win32::{
    Foundation::*,
    System::{
        DataExchange::*,
        Memory::*,
        Ole::{CF_DIB, CF_DIBV5},
    },
    UI::Controls::Dialogs::*,
};

struct Memory(HGLOBAL);
impl Memory {
    fn from_bytes(bytes: &[u8]) -> anyhow::Result<Self> {
        let handle = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) };
        ensure!(!handle.is_null(), "Cannot allocate clipboard memory");
        let memory = Self(handle);
        let pointer = unsafe { GlobalLock(handle) };
        ensure!(!pointer.is_null(), "Cannot lock clipboard memory");
        unsafe {
            ptr::copy_nonoverlapping(bytes.as_ptr(), pointer.cast(), bytes.len());
            GlobalUnlock(handle);
        }
        Ok(memory)
    }
    fn transfer(mut self, format: u16) -> anyhow::Result<()> {
        ensure!(
            !unsafe { SetClipboardData(u32::from(format), self.0) }.is_null(),
            "Cannot write clipboard format {format}: {}",
            std::io::Error::last_os_error()
        );
        self.0 = ptr::null_mut();
        Ok(())
    }
}
impl Drop for Memory {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { GlobalFree(self.0) };
        }
    }
}
struct Clipboard;
impl Drop for Clipboard {
    fn drop(&mut self) {
        unsafe { CloseClipboard() };
    }
}
pub fn copy(raster: &Raster, owner: HWND) -> anyhow::Result<()> {
    let (v5, dib) = clipboard_dibs(raster)?;
    let v5 = Memory::from_bytes(&v5)?;
    let dib = Memory::from_bytes(&dib)?;
    ensure!(
        unsafe { OpenClipboard(owner) } != 0,
        vane_core::feedback::Feedback::ClipboardBusy
    );
    let _clipboard = Clipboard;
    ensure!(unsafe { EmptyClipboard() } != 0, "Cannot clear clipboard");
    v5.transfer(CF_DIBV5)?;
    dib.transfer(CF_DIB)?;
    Ok(())
}
pub fn choose_save_path(owner: usize, replace_prompt: &str) -> anyhow::Result<Option<PathBuf>> {
    let mut name = vec![0u16; 32768];
    let initial = wide("Screenshot.png");
    name[..initial.len()].copy_from_slice(&initial);
    let filters =
        wide("PNG (*.png)\0*.png\0JPEG (*.jpg;*.jpeg)\0*.jpg;*.jpeg\0WebP (*.webp)\0*.webp\0");
    let extension = wide("png");
    let mut options = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner as HWND,
        lpstrFilter: filters.as_ptr(),
        nFilterIndex: 1,
        lpstrFile: name.as_mut_ptr(),
        nMaxFile: name.len() as u32,
        lpstrDefExt: extension.as_ptr(),
        Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..unsafe { std::mem::zeroed() }
    };
    if unsafe { GetSaveFileNameW(&mut options) } == 0 {
        let error = unsafe { CommDlgExtendedError() };
        ensure!(error == 0, "Save dialog failed: {error}");
        return Ok(None);
    }
    let end = name
        .iter()
        .position(|c| *c == 0)
        .context("Invalid save filename")?;
    let mut path = PathBuf::from(String::from_utf16(&name[..end])?);
    if options.nFilterIndex != 1
        && path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("png"))
    {
        path.set_extension(if options.nFilterIndex == 2 {
            "jpg"
        } else {
            "webp"
        });
        if path.exists() {
            let prompt = wide(&format!("{}\n\n{replace_prompt}", path.display()));
            let answer = unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
                    owner as HWND,
                    prompt.as_ptr(),
                    wide("Vane-Snip").as_ptr(),
                    windows_sys::Win32::UI::WindowsAndMessaging::MB_YESNO
                        | windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONQUESTION,
                )
            };
            if answer != windows_sys::Win32::UI::WindowsAndMessaging::IDYES {
                return Ok(None);
            }
        }
    }
    ensure!(
        ImageFileFormat::from_path(&path).is_some(),
        vane_core::feedback::Feedback::UnsupportedImageExtension
    );
    Ok(Some(path))
}
pub fn save(raster: &Raster, path: &std::path::Path) -> anyhow::Result<()> {
    let format = ImageFileFormat::from_path(path)
        .ok_or(vane_core::feedback::Feedback::UnsupportedImageExtension)?;
    let bytes = encode(raster, format)?;
    use std::io::Write;
    let parent = path.parent().context("Save path has no parent")?;
    let mut temporary =
        tempfile::NamedTempFile::new_in(parent).context("Cannot create image output")?;
    temporary.write_all(&bytes)?;
    temporary.as_file().sync_all()?;
    temporary
        .persist(path)
        .map_err(|error| error.error)
        .context("Cannot save image")?;
    Ok(())
}
pub fn default_save_directory() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Pictures")
        .join("Vane-Snip")
}
pub fn save_silent(raster: &Raster, directory: &std::path::Path) -> anyhow::Result<PathBuf> {
    ensure!(
        directory.is_absolute(),
        "Silent output needs an absolute directory"
    );
    std::fs::create_dir_all(directory)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let path = directory.join(format!("Screenshot-{stamp}.png"));
    save(raster, &path)?;
    Ok(path)
}
