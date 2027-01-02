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
