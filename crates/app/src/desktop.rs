use anyhow::Context;
use async_channel::{Receiver, Sender};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};
use vane_core::i18n::{Catalog, Locale};
use vane_core::{
    hotkeys::{HotkeyRegistration, HotkeyRegistry, Shortcut, ShortcutAction},
    settings::ApplicationSettings,
};

#[derive(Clone, Debug)]
pub enum DesktopEvent {
    Capture,
    CaptureRecognize,
    Fullscreen,
    WindowCapture,
    TranslateCapture,
    Open,
    Quit,
    CaptureEnded,
    Notice(String),
}
pub struct NativeHotkeys {
    manager: Option<GlobalHotKeyManager>,
    registered: Vec<HotKey>,
}
pub fn native_key(shortcut: &Shortcut) -> anyhow::Result<HotKey> {
    let mut parts = Vec::new();
    for (active, name) in [
        (shortcut.modifiers.ctrl, "Ctrl"),
        (shortcut.modifiers.alt, "Alt"),
        (shortcut.modifiers.shift, "Shift"),
        (shortcut.modifiers.win, "Super"),
    ] {
        if active {
            parts.push(name);
        }
    }
    parts.push(&shortcut.key);
    Ok(parts.join("+").parse()?)
}
impl HotkeyRegistration for NativeHotkeys {
    fn register(&mut self, shortcut: &Shortcut) -> anyhow::Result<()> {
        let manager = self
            .manager
            .as_ref()
            .context("Windows hotkey manager is unavailable")?;
        let key = native_key(shortcut)?;
        manager.register(key)?;
        self.registered.push(key);
        Ok(())
    }
    fn unregister(&mut self, shortcut: &Shortcut) -> anyhow::Result<()> {
        let key = native_key(shortcut)?;
        self.manager
            .as_ref()
            .context("Windows hotkey manager is unavailable")?
            .unregister(key)?;
        self.registered.retain(|active| active.id() != key.id());
        Ok(())
    }
}
impl Drop for NativeHotkeys {
    fn drop(&mut self) {
        if let Some(manager) = &self.manager {
            for key in &self.registered {
                let _ = manager.unregister(*key);
            }
        }
    }
}
const TRAY_GUID: u128 = 0x693d76de_f9a1_4c6d_b3d1_982843921371;
pub struct DesktopTray {
    _icon: TrayIcon,
    capture: MenuItem,
    open: MenuItem,
    quit: MenuItem,
    pub registry: HotkeyRegistry<NativeHotkeys>,
    pub conflicts: Vec<(ShortcutAction, Arc<anyhow::Error>)>,
    sender: Sender<DesktopEvent>,
    recording: Arc<AtomicBool>,
    pub hotkey_error: Option<String>,
}
impl DesktopTray {
    pub fn new(locale: Locale) -> anyhow::Result<(Self, Receiver<DesktopEvent>)> {
        let catalog = Catalog::bundled();
        let menu = Menu::new();
        let capture = MenuItem::new(catalog.text(locale, "capture"), true, None);
        let open = MenuItem::new(catalog.text(locale, "open"), true, None);
        let quit = MenuItem::new(catalog.text(locale, "quit"), true, None);
        menu.append_items(&[&capture, &open, &PredefinedMenuItem::separator(), &quit])?;
        let mut rgba = vec![0; 32 * 32 * 4];
        for y in 4..28 {
            for x in 4..28 {
                let index = (y * 32 + x) * 4;
                let corner = !(9..=22).contains(&x) && !(9..=22).contains(&y);
                rgba[index..index + 4].copy_from_slice(if corner {
                    &[0, 33, 7, 255]
                } else {
                    &[41, 204, 87, 255]
                });
            }
        }
        let icon = TrayIconBuilder::new()
            .with_guid(TRAY_GUID)
            .with_menu(Box::new(menu))
            .with_tooltip("Vane-Snip")
            .with_icon(Icon::from_rgba(rgba, 32, 32)?)
            .build()
            .context("Cannot create system tray icon")?;
        let (send, receive) = async_channel::bounded(32);
        let ids = (capture.id().clone(), open.id().clone(), quit.id().clone());
        let menu_send = send.clone();
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
            let action = if event.id == ids.0 {
                Some(DesktopEvent::Capture)
            } else if event.id == ids.1 {
                Some(DesktopEvent::Open)
            } else if event.id == ids.2 {
                Some(DesktopEvent::Quit)
            } else {
                None
            };
            if let Some(action) = action {
                let _ = menu_send.try_send(action);
            }
        })));
        let tray_send = send.clone();
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if matches!(event, TrayIconEvent::DoubleClick { .. }) {
                let _ = tray_send.try_send(DesktopEvent::Open);
            }
        }));
        let (manager, hotkey_error) = match GlobalHotKeyManager::new() {
            Ok(manager) => (Some(manager), None),
            Err(error) => (None, Some(error.to_string())),
        };
        Ok((
            Self {
                _icon: icon,
                capture,
                open,
                quit,
                registry: HotkeyRegistry::new(NativeHotkeys {
                    manager,
                    registered: Vec::new(),
                }),
                conflicts: Vec::new(),
                sender: send,
                recording: Arc::new(AtomicBool::new(false)),
                hotkey_error,
            },
            receive,
        ))
    }
    pub fn initialize_bindings(&mut self, settings: &ApplicationSettings) {
        for action in ShortcutAction::GLOBAL {
            if let Some(key) = settings.binding(action)
                && let Err(error) = self.registry.register_initial(action, key)
            {
                self.conflicts.push((action, Arc::new(error)));
            }
        }
        self.refresh_bindings();
    }
    pub fn refresh_bindings(&self) {
        let bindings = self
            .registry
            .bindings()
            .iter()
            .filter_map(|(action, key)| native_key(key).ok().map(|key| (key.id(), *action)))
            .collect::<Vec<_>>();
        let send = self.sender.clone();
        let recording = self.recording.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.state != HotKeyState::Pressed || recording.load(Ordering::Acquire) {
                return;
            }
            if let Some((_, action)) = bindings.iter().find(|(id, _)| *id == event.id) {
                let event = match action {
                    ShortcutAction::Region => DesktopEvent::Capture,
                    ShortcutAction::CaptureRecognize => DesktopEvent::CaptureRecognize,
                    ShortcutAction::Fullscreen => DesktopEvent::Fullscreen,
                    ShortcutAction::Window => DesktopEvent::WindowCapture,
                    ShortcutAction::Translate => DesktopEvent::TranslateCapture,
                    ShortcutAction::Settings => DesktopEvent::Open,
                    _ => return,
                };
                let _ = send.try_send(event);
            }
        }));
    }
    pub fn set_recording(&self, active: bool) {
        self.recording.store(active, Ordering::Release);
    }
    pub fn sender(&self) -> Sender<DesktopEvent> {
        self.sender.clone()
    }
    pub fn notify(&self, message: &str) {
        use windows_sys::Win32::UI::Shell::*;
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self._icon.window_handle(),
            uFlags: NIF_INFO | NIF_GUID,
            guidItem: windows_sys::core::GUID::from_u128(TRAY_GUID),
            dwInfoFlags: NIIF_INFO | NIIF_NOSOUND,
            ..unsafe { std::mem::zeroed() }
        };
        for (to, from) in data.szInfoTitle.iter_mut().zip("Vane-Snip".encode_utf16()) {
            *to = from;
        }
        for (to, from) in data.szInfo.iter_mut().take(255).zip(message.encode_utf16()) {
            *to = from;
        }
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
        let _ = self
            ._icon
            .set_tooltip(Some(format!("Vane-Snip · {message}")));
    }
    pub fn set_locale(&self, locale: Locale) {
        let catalog = Catalog::bundled();
        self.capture.set_text(catalog.text(locale, "capture"));
        self.open.set_text(catalog.text(locale, "open"));
        self.quit.set_text(catalog.text(locale, "quit"));
    }
}
