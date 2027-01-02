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
}
