use vane_core::theme::{Appearance, ColorContrast, Palette, ThemePreference};

#[test]
fn system_theme_tracks_changes_while_an_explicit_choice_stays_fixed() {
    assert_eq!(
        ThemePreference::System.resolve(Appearance::Dark),
        Appearance::Dark
    );
    assert_eq!(
        ThemePreference::Light.resolve(Appearance::Dark),
        Appearance::Light
    );
    let light = Palette::for_appearance(Appearance::Light);
    let dark = Palette::for_appearance(Appearance::Dark);
    assert_eq!(light.canvas, 0xffffff);
    assert_ne!(dark.canvas, light.canvas);
    assert!(light.action.contrast(light.action_ink) >= 7.0);
    for stage in [light.sage, light.aqua, light.ice, light.peach] {
        assert!(stage.contrast(light.switch_border) >= 3.0);
    }
    assert!(light.switch_off.contrast(0xffffff) >= 3.0);
}
