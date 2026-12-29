#[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
compile_error!("Vane-Snip supports only x86_64-pc-windows-msvc.");

mod shell;
use gpui::prelude::*;

fn main() -> anyhow::Result<()> {
    let smoke_test = std::env::args().any(|arg| arg == "--smoke-test");
    let background = vane_core::runtime::Background::new()?;
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            let bounds =
                gpui::Bounds::centered(None, gpui::size(gpui::px(940.), gpui::px(640.)), cx);
            let window = gpui_kit::open_window(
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
                move |window, cx| cx.new(|cx| shell::Shell::new(background, window, cx)),
            );
            if smoke_test {
                cx.spawn(async move |cx| {
                    match window.await {
                        Ok(_) => eprintln!("Native GPUI + Kit window opened"),
                        Err(error) => {
                            eprintln!("Window startup failed: {error:#}");
                            std::process::exit(1);
                        }
                    }
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(2))
                        .await;
                    let _ = cx.update(|cx| cx.quit());
                })
                .detach();
            } else {
                window.detach_and_log_err(cx);
            }
        });
    Ok(())
}
