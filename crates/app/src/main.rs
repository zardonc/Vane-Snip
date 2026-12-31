#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#[cfg(not(all(target_os = "windows", target_arch = "x86_64", target_env = "msvc")))]
compile_error!("Vane-Snip supports only x86_64-pc-windows-msvc.");
mod appearance;
mod desktop;
mod editor;
mod editor_document;
mod editor_input;
mod editor_native;
mod native;
mod output;
mod overlay;
mod preview;
mod recognition;
mod recognition_input;
mod settings_center;
mod shell;
mod window_capture;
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
            .with_assets(gpui_kit::assets::Assets)
            .run(move |cx| {
                gpui_kit::init(cx);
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
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            cx.set_global(editor::RecognitionHook(
                |request, raster, qr, background, locale, cx| {
                    recognition::recognize_input(
                        request,
                        raster,
                        if qr {
                            vane_core::recognition::RecognitionMode::Qr
                        } else {
                            vane_core::recognition::RecognitionMode::Text
                        },
                        background,
                        locale,
                        cx,
                    )
                },
            ));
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
