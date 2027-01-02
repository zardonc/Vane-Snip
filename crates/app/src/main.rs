#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#[cfg(not(all(target_os = "windows", target_arch = "x86_64", target_env = "msvc")))]
compile_error!("Vane-Snip supports only x86_64-pc-windows-msvc.");
mod appearance;
mod assets;
mod configured_translation;
mod desktop;
mod editor;
mod editor_document;
mod editor_input;
mod editor_native;
mod models_settings;
mod native;
mod output;
mod overlay;
mod preview;
mod recognition;
mod recognition_input;
mod recognition_settings;
mod secret_buffer;
mod secret_input;
mod settings_center;
mod shell;
mod text_highlighting;
mod translation;
mod window_capture;
mod windows_credentials;
mod windows_ocr;
use gpui::prelude::*;
use std::{path::PathBuf, rc::Rc};
use vane_core::config::{SettingsDatabase, resolve_data_directory};
fn main() -> anyhow::Result<()> {
    let arguments = std::env::args().collect::<Vec<_>>();
    if let Some(index) = arguments
        .iter()
        .position(|arg| arg == "--recognition-smoke")
    {
        let path = arguments
            .get(index + 1)
            .ok_or_else(|| anyhow::anyhow!("Native recognition smoke requires a fixture path"))?;
        return windows_ocr::smoke(std::path::Path::new(path));
    }
    if let Some(index) = arguments
        .iter()
        .position(|arg| arg == "--recognition-window-smoke")
    {
        let path = arguments
            .get(index + 1)
            .ok_or_else(|| anyhow::anyhow!("Native result smoke requires a fixture path"))?;
        let raster = recognition_input::read(std::path::Path::new(path))?;
        gpui_kit::application()
            .with_assets(assets::AppAssets)
            .run(move |cx| {
                gpui_kit::init(cx);
                text_highlighting::init(cx);
                let result = recognition::native_smoke(raster, cx);
                cx.spawn(async move |cx| match result.await {
                    Ok(()) => cx.update(|cx| cx.quit()),
                    Err(error) => {
                        eprintln!("Native recognition result failed: {error:#}");
                        std::process::exit(1);
                    }
                })
                .detach();
            });
        return Ok(());
    }
    let smoke_test = std::env::args().any(|arg| arg == "--smoke-test");
    let editor_smoke_test = std::env::args().any(|arg| arg == "--editor-smoke-test");
    let Some(_instance) = native::SingleInstance::acquire()? else {
        return Ok(());
    };
    let data = if smoke_test || editor_smoke_test {
        let path =
            std::env::current_dir()?.join("target/implementation-evidence/native-smoke-data");
        std::fs::create_dir_all(&path)?;
        path
    } else {
        let system = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        resolve_data_directory(&std::env::current_exe()?, system.as_deref())?.path
    };
    let database = SettingsDatabase::open(&data)?;
    let preferences = database.load()?;
    let settings = vane_core::settings::SettingsService::new(database)?;
    let locale = preferences
        .language
        .resolve(&sys_locale::get_locale().unwrap_or_else(|| "en".into()));
    let background = Rc::new(vane_core::runtime::Background::new()?);
    gpui_kit::application()
        .with_assets(assets::AppAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            text_highlighting::init(cx);
            cx.set_global(recognition::RecognitionDataDirectory(data.clone()));
            cx.set_global(translation::TranslationDirectory(data.clone()));
            cx.set_global(editor::RecognitionHook(recognition::recognize_input));
            if editor_smoke_test {
                cx.set_quit_mode(gpui::QuitMode::Explicit);
                let task = editor::smoke(background.clone(), locale, cx);
                cx.spawn(async move |cx| match task.await {
                    Ok(()) => {
                        eprintln!("Native editor smoke passed");
                        cx.update(|cx| cx.quit());
                    }
                    Err(error) => {
                        eprintln!("Native editor smoke failed: {error:#}");
                        std::process::exit(1)
                    }
                })
                .detach();
                return;
            }
            let (tray, events) = match desktop::DesktopTray::new(locale) {
                Ok(result) => result,
                Err(error) => {
                    eprintln!("Tray initialization failed: {error:#}");
                    std::process::exit(1)
                }
            };
            let services = shell::ShellServices {
                background,
                settings,
                preferences,
                tray,
                events,
            };
            let bounds =
                gpui::Bounds::centered(None, gpui::size(gpui::px(940.), gpui::px(640.)), cx);
            let pending = gpui_kit::open_window(
                gpui::WindowOptions {
                    window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
                    window_min_size: Some(gpui::size(gpui::px(720.), gpui::px(480.))),
                    titlebar: Some(gpui::TitlebarOptions {
                        title: Some("Vane-Snip".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
                move |window, cx| cx.new(|cx| shell::Shell::new(services, window, cx)),
            );
            if smoke_test {
                cx.spawn(async move |cx| {
                    let (handle, view) = match pending.await {
                        Ok(result) => result,
                        Err(error) => {
                            eprintln!("Window startup failed: {error:#}");
                            std::process::exit(1)
                        }
                    };
                    eprintln!("Native GPUI + Kit window and tray opened");
                    let _ = handle.update(cx, |_, window, cx| {
                        // A hidden smoke-process startup must not make restoration opt out.
                        native::show(window);
                        view.update(cx, |view, cx| view.request_capture(window, cx))
                    });
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(3))
                        .await;
                    let count = view.read_with(cx, |view, _| view.capture_window_count());
                    if count == 0 {
                        eprintln!("Capture overlays failed to open");
                        std::process::exit(1)
                    }
                    eprintln!("{count} physical-monitor capture overlays opened");
                    let overlay = view.read_with(cx, |view, _| view.capture_window()).unwrap();
                    let closed = overlay.update(cx, |_, window, _| {
                        let hwnd = native::hwnd(window)?;
                        anyhow::ensure!(unsafe {
                            windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                                hwnd,
                                windows_sys::Win32::UI::WindowsAndMessaging::WM_CLOSE,
                                0,
                                0,
                            )
                        } != 0, "Cannot post native overlay close");
                        Ok::<_, anyhow::Error>(())
                    }).and_then(|result| result);
                    if let Err(error) = closed {
                        eprintln!("Native capture close failed: {error:#}");
                        std::process::exit(1)
                    }
                    cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
                    let removed = cx.update(|cx| !cx.windows().contains(&overlay));
                    if !removed || view.read_with(cx, |view, _| view.capture_window_count()) != 0 {
                        eprintln!("Native close retained capture overlays or active state");
                        std::process::exit(1)
                    }
                    let restored = handle.update(cx, |_, window, _| native::is_visible(window)).unwrap_or(false);
                    if !restored {
                        eprintln!("Native capture close did not restore Settings");
                        std::process::exit(1)
                    }
                    let _ = handle.update(cx, |_, window, cx| {
                        view.update(cx, |view, cx| view.request_capture(window, cx))
                    });
                    cx.background_executor().timer(std::time::Duration::from_secs(3)).await;
                    if view.read_with(cx, |view, _| view.capture_window_count()) == 0 {
                        eprintln!("Capture after native close failed to reopen");
                        std::process::exit(1)
                    }
                    eprintln!("Native WM_CLOSE released capture, restored Settings, and allowed another capture");
                    view.update(cx, |view, cx| view.cancel_capture(cx));
                    cx.update(|cx| cx.quit());
                })
                .detach();
            } else {
                pending.detach_and_log_err(cx);
            }
        });
    Ok(())
}
