use super::*;

#[gpui::test]
fn theme_and_channel_selection_survive_reopening(cx: &mut gpui::TestAppContext) {
    cx.update(gpui_kit::init);
    let directory = tempfile::tempdir().unwrap();
    let db = SettingsDatabase::open(directory.path()).unwrap();
    let path = directory.path().to_owned();
    let (view, visual) = cx.add_window_view(move |w, cx| {
        TranslationView::new(
            path,
            Rc::new(Background::new().unwrap()),
            Locale::English,
            w,
            cx,
        )
    });
    for preference in [
        vane_core::theme::ThemePreference::Dark,
        vane_core::theme::ThemePreference::Light,
        vane_core::theme::ThemePreference::System,
    ] {
        visual.update(|_, cx| cx.set_global(crate::appearance::LiveTheme(preference)));
        visual.run_until_parked();
        visual.update(|w, cx| {
            w.draw(cx).clear(cx);
            let palette = crate::appearance::palette(w, cx);
            for color in [palette.canvas, palette.aqua] {
                assert!(
                    w.painted_quads()
                        .iter()
                        .any(|q| q.background == gpui::solid_background(rgb(color))),
                    "translation pane must follow live appearance"
                );
            }
        });
    }
    // Selecting Model without a bound Slot 1 profile is rejected instead of
    // persisting a dangling channel = Model / routes.translation = None state.
    visual.update(|window, cx| {
        view.update(cx, |v, cx| {
            v.provider.update(cx, |state, cx| {
                state.set_selected_value(&"Model", window, cx);
                cx.emit(SelectEvent::<Choices>::Confirm(Some("Model")));
            });
        })
    });
    visual.run_until_parked();
    assert_eq!(
        db.load_application().unwrap().translation.channel,
        TranslationChannel::Google
    );
    visual.update(|_, cx| {
        assert!(view.read(cx).status.is_some());
        assert_eq!(
            view.read(cx).provider.read(cx).selected_value(),
            Some(&"Google")
        );
    });

    // Once a model profile is bound to Slot 1, Model selection persists across reopening.
    db.save_model_profile(&vane_core::config::ModelProfile {
        id: "local".into(),
        name: "Local".into(),
        protocol: vane_core::config::ModelProtocol::OpenAiCompatible,
        base_url: "http://127.0.0.1:11434/v1".into(),
        default_model: "model".into(),
        timeout_seconds: 30,
        temperature: None,
    })
    .unwrap();
    db.select_translation_route(TranslationChannel::Model, Some("local"))
        .unwrap();
    visual.update(|window, cx| {
        view.update(cx, |v, cx| {
            v.provider.update(cx, |state, cx| {
                state.set_selected_value(&"Model", window, cx);
                cx.emit(SelectEvent::<Choices>::Confirm(Some("Model")));
            });
        })
    });
    visual.run_until_parked();
    assert_eq!(
        db.load_application().unwrap().translation.channel,
        TranslationChannel::Model
    );
    visual.update(|_, cx| assert!(view.read(cx).status.is_none()));
    let path = directory.path().to_owned();
    let (reopened, next) = cx.add_window_view(move |w, cx| {
        TranslationView::new(
            path,
            Rc::new(Background::new().unwrap()),
            Locale::Chinese,
            w,
            cx,
        )
    });
    next.update(|_, cx| {
        assert_eq!(
            reopened.read(cx).provider.read(cx).selected_value(),
            Some(&"Model")
        )
    });
    assert_eq!(language_label(Locale::Chinese, "fr"), "法语");

    // Round-trip Model -> Google -> Model inside TranslationView preserves Slot 1
    // binding and model_override instead of acting as a one-way trapdoor.
    let mut routes = db.model_routes().unwrap();
    routes.translation.as_mut().unwrap().model_override = Some("custom-model".into());
    db.save_model_routes(&routes).unwrap();
    for channel in ["Google", "Model"] {
        next.update(|window, cx| {
            reopened.update(cx, |v, cx| {
                v.provider.update(cx, |state, cx| {
                    state.set_selected_value(&channel, window, cx);
                    cx.emit(SelectEvent::<Choices>::Confirm(Some(channel)));
                });
            });
        });
        next.run_until_parked();
    }
    assert_eq!(
        db.load_application().unwrap().translation.channel,
        TranslationChannel::Model
    );
    let saved_route = db.model_routes().unwrap().translation.unwrap();
    assert_eq!(saved_route.profile_id, "local");
    assert_eq!(saved_route.model_override.as_deref(), Some("custom-model"));
    next.update(|_, cx| assert!(reopened.read(cx).status.is_none()));

    // Changing only target language after Settings switched channel must not
    // overwrite channel back to the open window's stale provider selection.
    db.update_application(|app| {
        app.translation.channel = TranslationChannel::DeepLFree;
        Ok(())
    })
    .unwrap();
    next.update(|window, cx| {
        reopened.update(cx, |v, cx| {
            v.to.update(cx, |state, cx| {
                state.set_selected_value(&"ja", window, cx);
                cx.emit(SelectEvent::<Choices>::Confirm(Some("ja")));
            });
        });
    });
    next.run_until_parked();
    let app = db.load_application().unwrap();
    assert_eq!(app.translation.target, "ja");
    assert_eq!(app.translation.channel, TranslationChannel::DeepLFree);

    // Legacy DB with channel == Model and routes.translation == None must open
    // TranslationView with Google fallback matching Settings Slot 1.
    let legacy_dir = tempfile::tempdir().unwrap();
    let legacy_db = SettingsDatabase::open(legacy_dir.path()).unwrap();
    legacy_db
        .update_application(|app| {
            app.translation.channel = TranslationChannel::Model;
            Ok(())
        })
        .unwrap();
    let legacy_path = legacy_dir.path().to_owned();
    let (legacy_view, legacy_cx) = cx.add_window_view(move |w, cx| {
        TranslationView::new(
            legacy_path,
            Rc::new(Background::new().unwrap()),
            Locale::English,
            w,
            cx,
        )
    });
    legacy_cx.update(|_, cx| {
        assert_eq!(
            legacy_view.read(cx).provider.read(cx).selected_value(),
            Some(&"Google")
        );
    });
    for _ in 0..2 {
        // Simulate a legacy external write after opening, then exercise run()
        // and Retranslate. Empty input keeps this independent of the network.
        legacy_db
            .update_application(|app| {
                app.translation.channel = TranslationChannel::Model;
                Ok(())
            })
            .unwrap();
        legacy_cx.update(|window, cx| legacy_view.update(cx, |v, cx| v.run(None, window, cx)));
        legacy_cx.run_until_parked();
        assert_eq!(
            legacy_db.load_application().unwrap().translation.channel,
            TranslationChannel::Google
        );
        legacy_cx.update(|_, cx| {
            assert_ne!(
                legacy_view.read(cx).status.as_deref(),
                Some(
                    vane_core::i18n::Catalog::global()
                        .text(Locale::English, "translation_model_unconfigured")
                )
            );
        });
    }
}
#[gpui::test]
fn round8_translation_controls_fit_720_and_center_selects(cx: &mut gpui::TestAppContext) {
    use gpui_kit::test::TestWindowExt;
    cx.update(gpui_kit::init);
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().to_owned();
    let (view, visual) = cx.add_window_view(move |w, cx| {
        TranslationView::new(
            path,
            Rc::new(Background::new().unwrap()),
            Locale::English,
            w,
            cx,
        )
    });
    let handle = visual.update(|w, _| w.window_handle());
    visual.simulate_window_resize(handle, gpui::size(px(720.), px(620.)));
    for embedded in [false, true] {
        visual.update(|w, cx| {
            view.update(cx, |v, cx| {
                v.embedded = embedded;
                v.options_open = true;
                cx.notify();
            });
            w.render_frame(cx);
            for id in [
                if embedded {
                    "translation-back"
                } else {
                    "pin-translation"
                },
                "translation-options",
                "translate",
                "copy-translation",
                "translation-from",
                "translation-to",
                "swap-languages",
            ] {
                let bounds = w.find(id).bounds();
                assert!(
                    bounds.origin.x >= px(0.) && bounds.right() <= px(720.),
                    "{id}: {bounds:?}"
                );
            }
            let from = w.find("translation-from").bounds();
            let to = w.find("translation-to").bounds();
            let swap = w.find("swap-languages").bounds();
            assert_eq!(from.size, gpui::size(px(224.), px(32.)));
            assert_eq!(from.center().y, to.center().y);
            assert_eq!(from.center().y, swap.center().y);
        });
    }
}
