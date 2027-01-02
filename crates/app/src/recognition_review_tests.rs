use super::*;
use vane_core::config::{ModelProfile, ModelProtocol, ModelRoute, ModelRoutes, SettingsDatabase};

#[gpui::test]
fn qr_model_menu_bypasses_real_decoder_and_question_reaches_provider(
    cx: &mut gpui::TestAppContext,
) {
    use std::io::{Read, Write};
    cx.update(gpui_kit::init);
    let directory = tempfile::tempdir().unwrap();
    let db = SettingsDatabase::open(directory.path()).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(12);
        let mut requests = vec![];
        while requests.len() < 4 && std::time::Instant::now() < deadline {
            let Ok((mut socket, _)) = listener.accept() else {
                std::thread::sleep(std::time::Duration::from_millis(5));
                continue;
            };
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(std::time::Duration::from_secs(2)))
                .unwrap();
            let mut data = vec![];
            loop {
                let mut buf = [0; 4096];
                let n = socket.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                data.extend_from_slice(&buf[..n]);
                if let Some(end) = data.windows(4).position(|v| v == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&data[..end]);
                    let len = headers
                        .lines()
                        .find_map(|line| {
                            let (key, value) = line.split_once(':')?;
                            key.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse::<usize>().unwrap())
                        })
                        .unwrap();
                    if data.len() >= end + 4 + len {
                        break;
                    }
                }
            }
            requests.push(String::from_utf8(data).unwrap());
            let body = "data: {\"choices\":[{\"delta\":{\"content\":\"TYPE: text\\nModel answer\"}}]}\n\ndata: [DONE]\n\n";
            socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes()).unwrap();
        }
        requests
    });
    db.save_model_profile(&ModelProfile {
        id: "fixture".into(),
        name: "Fixture".into(),
        protocol: ModelProtocol::OpenAiCompatible,
        base_url: format!("http://{address}"),
        default_model: "vision".into(),
        timeout_seconds: 2,
        temperature: None,
    })
    .unwrap();
    db.save_model_routes(&ModelRoutes {
        recognition: Some(ModelRoute {
            profile_id: "fixture".into(),
            model_override: None,
        }),
        ..Default::default()
    })
    .unwrap();
    cx.set_global(RecognitionDataDirectory(directory.path().into()));
    let code = qrcode::QrCode::new("https://example.com/review").unwrap();
    let image = code
        .render::<image::Luma<u8>>()
        .min_dimensions(192, 192)
        .build();
    let image = image::DynamicImage::ImageLuma8(image).into_rgba8();
    let raster = Raster {
        width: image.width(),
        height: image.height(),
        rgba: image.into_raw(),
    };
    assert_eq!(
        vane_core::recognition::decode_qr(&raster, &Default::default())
            .unwrap()
            .len(),
        1
    );
    let background = Rc::new(Background::new().unwrap());
    let (view, visual) = cx.add_window_view(move |window, cx| {
        ResultWindow::new(
            0,
            (raster, RecognitionMode::Auto, background, Locale::English),
            window,
            cx,
        )
    });
    visual.run_until_parked();
    visual.update(|_, cx| {
        assert_eq!(
            view.read(cx).output.as_ref().unwrap().mode,
            RecognitionMode::Qr
        );
        view.update(cx, |v, cx| v.select_model(Some("fixture".into()), cx));
    });
    visual.run_until_parked();
    visual.update(|_, cx| {
        assert!(
            view.read(cx)
                .output
                .as_ref()
                .unwrap()
                .text
                .contains("Model answer")
        );
        view.update(cx, |v, cx| v.select_model(None, cx));
    });
    visual.run_until_parked();
    visual.update(|_, cx| {
        view.update(cx, |v, cx| {
            v.rerun(
                RecognitionMode::Preset(vane_core::recognition::RecognizedType::Question),
                cx,
            )
        })
    });
    visual.run_until_parked();
    visual.update(|window, cx| {
        view.update(cx, |v, cx| {
            v.question.update(cx, |input, cx| {
                input.set_value("Explain the chart's trend", window, cx)
            });
            v.rerun(v.mode, cx);
        })
    });
    visual.run_until_parked();
    let requests = server.join().unwrap();
    assert_eq!(
        requests.len(),
        4,
        "both model-menu choices must bypass QR and Q&A must rerun"
    );
    assert!(
        requests
            .last()
            .unwrap()
            .contains("Explain the chart's trend")
    );
}
#[test]
fn round8_code_stage_inline_code_and_links_have_aa_contrast() {
    use vane_core::theme::ColorContrast;
    let style = code_stage_style();
    let color = |c: gpui::Hsla| u32::from(gpui::Rgba::from(c)) >> 8;
    let inline = style.inline_code();
    let inline_bg = color(inline.background_color.unwrap_or(style.code_background()));
    let inline_ink = color(inline.color.unwrap_or(style.foreground()));
    assert!(
        inline_ink.contrast(inline_bg) >= 4.5,
        "inline code contrast"
    );
    assert!(
        color(style.link()).contrast(vane_core::theme::CODE_STAGE_BG) >= 4.5,
        "link contrast"
    );
}

#[gpui::test]
fn round8_code_stage_does_not_open_untrusted_links(cx: &mut gpui::TestAppContext) {
    use gpui_kit::test::TestWindowExt;
    cx.update(gpui_kit::init);
    let background = Rc::new(Background::new().unwrap());
    let (view, visual) = cx.add_window_view(move |window, cx| {
        ResultWindow::new(
            0,
            (
                Raster {
                    width: 2,
                    height: 2,
                    rgba: vec![255; 16],
                },
                RecognitionMode::Qr,
                background,
                Locale::English,
            ),
            window,
            cx,
        )
    });
    visual.run_until_parked();
    for (preference, url) in [
        (
            vane_core::theme::ThemePreference::Light,
            "file:///C:/untrusted.txt",
        ),
        (
            vane_core::theme::ThemePreference::Dark,
            "file:///C:/untrusted.txt",
        ),
        (
            vane_core::theme::ThemePreference::Light,
            "vane-untrusted:payload",
        ),
        (
            vane_core::theme::ThemePreference::Dark,
            "vane-untrusted:payload",
        ),
        (
            vane_core::theme::ThemePreference::Light,
            "https://example.com/",
        ),
        (
            vane_core::theme::ThemePreference::Dark,
            "https://example.com/",
        ),
    ] {
        visual.update(|window, cx| {
            cx.set_global(crate::appearance::LiveTheme(preference));
            view.update(cx, |v, cx| {
                v.output = Some(RecognitionOutput {
                    text: format!("[UNTRUSTED LINK]({url})"),
                    qr: vec![],
                    engine: "fixture".into(),
                    mode: RecognitionMode::Auto,
                    produced_by_model: true,
                    elapsed: std::time::Duration::ZERO,
                });
                v.detected_type = Some(vane_core::recognition::RecognizedType::Code);
                cx.notify();
            });
            window.render_frame(cx);
        });
        let position = visual.update(|window, _| {
            window.find("code-stage-markdown").bounds().origin + gpui::point(px(12.), px(12.))
        });
        visual.simulate_click(position, gpui::Modifiers::default());
        assert!(
            visual.opened_url().is_none(),
            "untrusted link opened: {url}"
        );
    }
}

#[test]
fn round8_dark_highlighter_keeps_cache_identity() {
    let first = dark_code_highlighter();
    let second = dark_code_highlighter();
    assert!(Arc::ptr_eq(&first, &second));
    let block =
        gpui_kit::base::text::CodeBlock::from_code("fn main() { let value = 42; }", Some("rust"));
    assert_eq!(first(&block), second(&block));
    assert!(!first(&block).is_empty());
}
