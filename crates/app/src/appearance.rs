//! One live preference shared by Settings and every independent window.
use gpui::{App, Global, Window, WindowAppearance};
use vane_core::theme::{Appearance, Palette, ThemePreference};

#[derive(Default)]
pub struct LiveTheme(pub ThemePreference);
impl Global for LiveTheme {}

pub fn resolve(preference: ThemePreference, window: &Window) -> Appearance {
    preference.resolve(match window.appearance() {
        WindowAppearance::Dark | WindowAppearance::VibrantDark => Appearance::Dark,
        _ => Appearance::Light,
    })
}
pub fn palette(window: &Window, cx: &App) -> Palette {
    let preference = cx
        .try_global::<LiveTheme>()
        .map(|t| t.0)
        .unwrap_or_default();
    Palette::for_appearance(resolve(preference, window))
}
