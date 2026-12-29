use anyhow::Context;
use async_channel::{Receiver, Sender};
use global_hotkey::{
    GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    hotkey::{Code, HotKey, Modifiers},
};
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};
use vane_core::i18n::{Catalog, Locale};

#[derive(Clone, Copy, Debug)]
pub enum DesktopEvent {
    Capture,
    Open,
    Quit,
}
pub struct DesktopTray {
    _icon: TrayIcon,
    capture: MenuItem,
    open: MenuItem,
    quit: MenuItem,
    hotkey: Option<GlobalHotKeyManager>,
    key: HotKey,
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
        let key = HotKey::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyA);
        let key_id = key.id();
        install_hotkey_handler(send, key_id);
        let (hotkey, hotkey_error) = match GlobalHotKeyManager::new()
            .and_then(|manager| manager.register(key).map(|_| manager))
        {
            Ok(manager) => (Some(manager), None),
            Err(error) => (None, Some(format!("Ctrl + Shift + A: {error}"))),
        };
        Ok((
            Self {
                _icon: icon,
                capture,
                open,
                quit,
                hotkey,
                key,
                hotkey_error,
            },
            receive,
        ))
    }
    pub fn set_locale(&self, locale: Locale) {
        let catalog = Catalog::bundled();
        self.capture.set_text(catalog.text(locale, "capture"));
        self.open.set_text(catalog.text(locale, "open"));
        self.quit.set_text(catalog.text(locale, "quit"));
    }
}
fn install_hotkey_handler(send: Sender<DesktopEvent>, id: u32) {
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.id == id && event.state == HotKeyState::Pressed {
            let _ = send.try_send(DesktopEvent::Capture);
        }
    }));
}
impl Drop for DesktopTray {
    fn drop(&mut self) {
        if let Some(manager) = &self.hotkey {
            let _ = manager.unregister(self.key);
        }
    }
}
