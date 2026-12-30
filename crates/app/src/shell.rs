use crate::{
    desktop::{DesktopEvent, DesktopTray},
    native,
    overlay::{self, SharedCapture},
};
use gpui::{
    Anchor, Context, Subscription, Task, Window, WindowAppearance, div, prelude::*, px, rgb,
};
use gpui_kit::component::{
    Theme, ThemeMode,
    button::{Button, ButtonCustomVariant, ButtonVariants, DropdownButton},
};
use std::rc::Rc;
use vane_core::{
    config::{Preferences, SettingsDatabase},
    i18n::{Catalog, Locale, LocalePreference},
    runtime::Background,
    theme::{Appearance, MAX_TOP_BAR_ACTIONS, Palette, TOP_BAR_HEIGHT, ThemePreference},
};

pub struct ShellServices {
    pub background: Rc<Background>,
    pub database: SettingsDatabase,
    pub preferences: Preferences,
    pub tray: DesktopTray,
    pub events: async_channel::Receiver<DesktopEvent>,
}

gpui::actions!(
    vane,
    [
        LightTheme,
        DarkTheme,
        SystemTheme,
        ChineseLanguage,
        EnglishLanguage,
        SystemLanguage
    ]
);

pub struct Shell {
    theme: ThemePreference,
    language: LocalePreference,
    catalog: Catalog,
    system_language: String,
    status: &'static str,
    background: Rc<Background>,
    database: SettingsDatabase,
    tray: DesktopTray,
    _events: Task<()>,
    capture_pending: bool,
    active: Option<SharedCapture>,
    error: Option<String>,
    _appearance: Subscription,
    _startup: Task<()>,
    title_font: String,
    body_font: String,
    mono_font: String,
}

impl Shell {
    pub fn new(services: ShellServices, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let result = services.background.dispatch(async { "worker_ready" });
        let startup = cx.spawn(async move |this, cx| {
            if let Ok(status) = result.recv().await {
                let _ = this.update(cx, |view, cx| {
                    view.status = status;
                    cx.notify();
                });
            }
        });
        let appearance = cx.observe_window_appearance(window, |view, window, cx| {
            view.apply_theme(window, cx);
            cx.notify();
        });
        window.on_window_should_close(cx, |window, _| {
            native::hide(window);
            false
        });
        let handle = window.window_handle();
        let events = services.events;
        let event_task = cx.spawn(async move |this, cx| {
            while let Ok(event) = events.recv().await {
                let _ = handle.update(cx, |_, window, cx| {
                    this.update(cx, |view, cx| match event {
                        DesktopEvent::Capture => view.request_capture(window, cx),
                        DesktopEvent::Open => native::show(window),
                        DesktopEvent::Quit => {
                            view.cancel_capture(cx);
                            cx.quit();
                        }
                    })
                });
            }
        });
        let fonts = cx.text_system().all_font_names();
        let select_font = |candidates: &[&str]| {
            candidates
                .iter()
                .find(|candidate| {
                    fonts
                        .iter()
                        .any(|font| font.eq_ignore_ascii_case(candidate))
                })
                .unwrap_or(&".SystemUIFont")
                .to_string()
        };
        let view = Self {
            theme: services.preferences.theme,
            language: services.preferences.language,
            catalog: Catalog::bundled(),
            system_language: sys_locale::get_locale().unwrap_or_else(|| "en".into()),
            status: "loading",
            background: services.background,
            database: services.database,
            error: services.tray.hotkey_error.clone(),
            tray: services.tray,
            _events: event_task,
            capture_pending: false,
            active: None,
            _appearance: appearance,
            _startup: startup,
            title_font: select_font(vane_core::theme::TITLE_FONTS),
            body_font: select_font(vane_core::theme::BODY_FONTS),
            mono_font: select_font(vane_core::theme::MONO_FONTS),
        };
        view.apply_theme(window, cx);
        view.apply_language();
        view
    }
    fn locale(&self) -> Locale {
        self.language.resolve(&self.system_language)
    }
    fn text(&self, key: &'static str) -> String {
        self.catalog.text(self.locale(), key).into()
    }
    fn appearance(&self, window: &Window) -> Appearance {
        let system = match window.appearance() {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Appearance::Dark,
            _ => Appearance::Light,
        };
        self.theme.resolve(system)
    }
    fn apply_theme(&self, window: &mut Window, cx: &mut Context<Self>) {
        let mode = match self.appearance(window) {
            Appearance::Light => ThemeMode::Light,
            Appearance::Dark => ThemeMode::Dark,
        };
        Theme::change(mode, Some(window), cx);
        Theme::update(cx, |theme| {
            theme.font_family = self.body_font.clone().into();
            theme.mono_font_family = self.mono_font.clone().into();
            configure_primary_buttons(theme, Palette::for_appearance(self.appearance(window)));
        });
    }
    fn apply_language(&self) {
        gpui_kit::component::set_locale(match self.locale() {
            Locale::Chinese => "zh-CN",
            Locale::English => "en",
        });
        self.tray.set_locale(self.locale());
    }
    fn set_theme(&mut self, theme: ThemePreference, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(error) = self.database.save(&Preferences {
            theme,
            language: self.language,
        }) {
            self.error = Some(error.to_string());
            cx.notify();
            return;
        }
        self.theme = theme;
        self.apply_theme(window, cx);
        cx.notify();
    }
    fn set_language(&mut self, language: LocalePreference, cx: &mut Context<Self>) {
        if let Err(error) = self.database.save(&Preferences {
            theme: self.theme,
            language,
        }) {
            self.error = Some(error.to_string());
            cx.notify();
            return;
        }
        self.language = language;
        self.apply_language();
        cx.notify();
    }
    pub fn request_capture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.capture_pending
            || self
                .active
                .as_ref()
                .is_some_and(|state| state.borrow().session.has_snapshot())
        {
            return;
        }
        native::hide(window);
        self.capture_pending = true;
        self.error = None;
        let frames = self.background.dispatch(async { native::freeze_desktop() });
        let background = self.background.clone();
        let locale = self.locale();
        let main_window = window.window_handle();
        cx.spawn(async move |this, cx| {
            let result = match frames.recv().await {
                Ok(Ok(frames)) => {
                    let pending = cx.update(|cx| overlay::launch(frames, background, locale, cx));
                    pending.await
                }
                Ok(Err(error)) => Err(error),
                Err(error) => Err(anyhow::anyhow!(error.to_string())),
            };
            if result.is_err() {
                let _ = main_window.update(cx, |_, window, _| native::show(window));
            }
            let _ = this.update(cx, |view, cx| {
                view.capture_pending = false;
                match result {
                    Ok(state) => view.active = Some(state),
                    Err(error) => view.error = Some(error.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub fn cancel_capture(&mut self, cx: &mut gpui::App) {
        if let Some(state) = self.active.take() {
            overlay::close_all(&state, cx);
        }
    }
    pub fn capture_window_count(&self) -> usize {
        self.active
            .as_ref()
            .map_or(0, |state| state.borrow().windows.len())
    }
    fn open_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path =
            native::hwnd(window).and_then(|owner| crate::recognition_input::choose(owner as usize));
        match path {
            Ok(Some(path)) => {
                let image = self
                    .background
                    .dispatch(async move { crate::recognition_input::read(&path) });
                self.recognize_input(image, cx);
            }
            Ok(None) => {}
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
            }
        }
    }
    fn paste_image(&mut self, cx: &mut Context<Self>) {
        let background = self.background.clone();
        let clipboard = cx.read_from_clipboard_async();
        cx.spawn(async move |this, cx| {
            let bytes = clipboard.await.ok().flatten().and_then(|item| {
                item.into_entries().find_map(|entry| match entry {
                    gpui::ClipboardEntry::Image(image) => Some(image.bytes().to_vec()),
                    _ => None,
                })
            });
            let _ = this.update(cx, |view, cx| {
                if let Some(bytes) = bytes {
                    let image = background
                        .dispatch(async move { crate::recognition_input::decode(&bytes) });
                    view.recognize_input(image, cx);
                } else {
                    view.error = Some(view.text("clipboard_no_image"));
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn recognize_input(
        &mut self,
        image: async_channel::Receiver<anyhow::Result<vane_core::ports::Raster>>,
        cx: &mut Context<Self>,
    ) {
        let background = self.background.clone();
        let locale = self.locale();
        cx.spawn(async move |this, cx| {
            let result = match image.recv().await {
                Ok(Ok(image)) => {
                    cx.update(|cx| {
                        crate::recognition::recognize(
                            image,
                            vane_core::recognition::RecognitionMode::Text,
                            background,
                            locale,
                            cx,
                        )
                    })
                    .await
                }
                Ok(Err(error)) => Err(error),
                Err(error) => Err(anyhow::anyhow!(error.to_string())),
            };
            if let Err(error) = result {
                let _ = this.update(cx, |view, cx| {
                    view.error = Some(error.to_string());
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

fn configure_primary_buttons(theme: &mut Theme, palette: Palette) {
    theme.colors.button_primary = rgb(palette.action).into();
    theme.colors.button_primary_foreground = rgb(palette.action_ink).into();
    theme.colors.button_primary_hover = rgb(0x28c554).into();
    theme.colors.button_primary_active = rgb(0x27c252).into();
}

pub fn pill(
    id: &'static str,
    label: impl Into<gpui::SharedString>,
    primary: bool,
    palette: Palette,
    cx: &gpui::App,
) -> Button {
    let button = Button::new(id).label(label).rounded(px(999.));
    if primary {
        // The primary variant also gives a split button's menu trigger the same opaque fill.
        button.primary()
    } else {
        button.custom(
            ButtonCustomVariant::new(cx)
                .color(rgb(palette.canvas).into())
                .foreground(rgb(palette.ink).into())
                .hover(rgb(palette.surface).into())
                .shadow(false),
        )
    }
}

pub fn top_bar(actions: Vec<gpui::AnyElement>, palette: Palette) -> gpui::Div {
    assert!(
        actions.len() <= MAX_TOP_BAR_ACTIONS,
        "top bar action budget exceeded"
    );
    div()
        .flex()
        .h(px(TOP_BAR_HEIGHT))
        .items_center()
        .justify_between()
        .px_6()
        .border_b_1()
        .border_color(rgb(palette.border))
        .child(div().font_family("Georgia").text_lg().child("Vane-Snip"))
        .child(div().flex().items_center().gap_2().children(actions))
}

fn badge(label: String, color: u32, palette: Palette) -> gpui::Div {
    div()
        .rounded_full()
        .px_3()
        .py_1()
        .bg(rgb(color))
        .text_sm()
        .text_color(rgb(palette.ink))
        .child(label)
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_appearance(self.appearance(window));
        let theme_labels = (self.text("light"), self.text("dark"), self.text("system"));
        let language_labels = (
            self.text("chinese"),
            self.text("english"),
            self.text("system"),
        );
        let actions = vec![
            DropdownButton::new("theme-menu")
                .button(pill("theme", self.text("theme"), false, p, cx))
                .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                    menu.menu(theme_labels.0.clone(), Box::new(LightTheme))
                        .menu(theme_labels.1.clone(), Box::new(DarkTheme))
                        .menu(theme_labels.2.clone(), Box::new(SystemTheme))
                })
                .into_any_element(),
            DropdownButton::new("language-menu")
                .button(pill("language", self.text("language"), false, p, cx))
                .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                    menu.menu(language_labels.0.clone(), Box::new(ChineseLanguage))
                        .menu(language_labels.1.clone(), Box::new(EnglishLanguage))
                        .menu(language_labels.2.clone(), Box::new(SystemLanguage))
                })
                .into_any_element(),
        ];
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(p.canvas))
            .text_color(rgb(p.ink))
            .font_family(self.body_font.clone())
            .on_action(
                cx.listener(|v, _: &LightTheme, w, cx| v.set_theme(ThemePreference::Light, w, cx)),
            )
            .on_action(
                cx.listener(|v, _: &DarkTheme, w, cx| v.set_theme(ThemePreference::Dark, w, cx)),
            )
            .on_action(
                cx.listener(|v, _: &SystemTheme, w, cx| {
                    v.set_theme(ThemePreference::System, w, cx)
                }),
            )
            .on_action(cx.listener(|v, _: &ChineseLanguage, _, cx| {
                v.set_language(LocalePreference::Chinese, cx)
            }))
            .on_action(cx.listener(|v, _: &EnglishLanguage, _, cx| {
                v.set_language(LocalePreference::English, cx)
            }))
            .on_action(cx.listener(|v, _: &SystemLanguage, _, cx| {
                v.set_language(LocalePreference::System, cx)
            }))
            .child(top_bar(actions, p))
            .when_some(self.error.clone(), |view, error| {
                view.child(
                    div()
                        .px_6()
                        .py_2()
                        .bg(rgb(p.peach))
                        .text_color(rgb(p.ink))
                        .child(error),
                )
            })
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap_6()
                    .p_10()
                    .child(
                        div()
                            .font_family(self.title_font.clone())
                            .text_3xl()
                            .child(self.text("title")),
                    )
                    .child(div().text_color(rgb(p.muted)).child(self.text("subtitle")))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                pill("open-local-image", self.text("open_image"), false, p, cx)
                                    .on_click(cx.listener(|v, _, w, cx| v.open_image(w, cx))),
                            )
                            .child(
                                pill("paste-image", self.text("paste_image"), false, p, cx)
                                    .on_click(cx.listener(|v, _, _, cx| v.paste_image(cx))),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(badge(self.text("offline"), p.sage, p))
                            .child(badge(self.text("private"), p.aqua, p))
                            .child(badge(self.text("remote"), p.peach, p)),
                    )
                    .child(
                        div()
                            .rounded(px(28.))
                            .p_6()
                            .bg(rgb(p.surface))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(self.text(self.status))
                                    .child(
                                        div()
                                            .font_family(self.mono_font.clone())
                                            .text_sm()
                                            .child(self.text("hotkey")),
                                    ),
                            )
                            .child(pill("capture", self.text("start"), true, p, cx).on_click(
                                cx.listener(|v, _, w, cx| {
                                    v.request_capture(w, cx);
                                }),
                            )),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, VisualTestContext, point};
    use vane_core::theme::ColorContrast;

    struct PrimaryCapsuleHarness {
        appearance: Appearance,
    }

    impl Render for PrimaryCapsuleHarness {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let palette = Palette::for_appearance(self.appearance);
            div()
                .size_full()
                .bg(rgb(palette.canvas))
                .flex()
                .flex_col()
                .items_start()
                .gap_4()
                .child(
                    div()
                        .debug_selector(|| "primary-color".into())
                        .w(px(160.))
                        .h(px(40.))
                        .child(
                            pill("capture-button", "Capture", true, palette, cx)
                                .w(px(160.))
                                .h(px(40.)),
                        ),
                )
                .child(
                    div().debug_selector(|| "split-primary".into()).child(
                        DropdownButton::new("recognize-dropdown")
                            .button(pill("recognize-button", "Recognize", true, palette, cx))
                            .dropdown_menu_with_anchor(Anchor::TopLeft, |menu, _, _| {
                                menu.menu("Recognize", Box::new(crate::overlay::ExtractText))
                            }),
                    ),
                )
        }
    }

    fn assert_painted_primary(
        cx: &mut VisualTestContext,
        selector: &'static str,
        expected: &[u32],
    ) {
        let bounds = cx
            .debug_bounds(selector)
            .expect("primary capsule is visible");
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            let scale = window.scale_factor();
            let mut fills = window
                .painted_quads()
                .into_iter()
                .filter(|quad| {
                    quad.background.as_solid().is_some_and(|color| color.a > 0.)
                        && quad.bounds.origin.x.0 >= f32::from(bounds.origin.x) * scale - 0.01
                        && quad.bounds.origin.y.0 >= f32::from(bounds.origin.y) * scale - 0.01
                        && quad.bounds.origin.x.0 + quad.bounds.size.width.0
                            <= f32::from(bounds.right()) * scale + 0.01
                        && quad.bounds.origin.y.0 + quad.bounds.size.height.0
                            <= f32::from(bounds.bottom()) * scale + 0.01
                        && (quad.bounds.size.height.0 - f32::from(bounds.size.height) * scale).abs()
                            < 0.01
                })
                .collect::<Vec<_>>();
            fills.sort_by(|left, right| left.bounds.origin.x.0.total_cmp(&right.bounds.origin.x.0));
            // Rounded fills can use several quads with different clipping masks.
            fills.dedup_by(|left, right| {
                left.bounds == right.bounds && left.background == right.background
            });
            assert_eq!(
                fills.len(),
                expected.len(),
                "{selector}: each capsule half is painted"
            );
            for (fill, expected) in fills.iter().zip(expected) {
                let color = fill
                    .background
                    .as_solid()
                    .expect("primary fill is solid")
                    .to_rgb();
                assert_eq!(color.a, 1.0, "primary fill must be opaque");
                let actual = ((color.r * 255.).round() as u32) << 16
                    | ((color.g * 255.).round() as u32) << 8
                    | (color.b * 255.).round() as u32;
                assert_eq!(actual, *expected);
                assert!(actual.contrast(0x002107) >= 7.0);
            }
        });
    }

    #[gpui::test]
    fn primary_capsule_paints_opaque_accessible_colors_in_both_themes(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(gpui_kit::init);
        let (view, cx) = cx.add_window_view(|_, _| PrimaryCapsuleHarness {
            appearance: Appearance::Light,
        });
        for appearance in [Appearance::Light, Appearance::Dark] {
            cx.update(|window, cx| {
                Theme::change(
                    if appearance == Appearance::Light {
                        ThemeMode::Light
                    } else {
                        ThemeMode::Dark
                    },
                    Some(window),
                    cx,
                );
                Theme::update(cx, |theme| {
                    configure_primary_buttons(theme, Palette::for_appearance(appearance))
                });
            });
            view.update(cx, |view, cx| {
                view.appearance = appearance;
                cx.notify();
            });
            for (selector, half, count) in [
                ("primary-color", 0, 1),
                ("split-primary", 0, 2),
                ("split-primary", 1, 2),
            ] {
                cx.simulate_mouse_move(point(px(200.), px(180.)), None, Modifiers::default());
                let mut expected = vec![0x29cc57; count];
                assert_painted_primary(cx, selector, &expected);
                let bounds = cx.debug_bounds(selector).unwrap();
                let position = point(
                    if half == 0 {
                        bounds.origin.x + px(20.)
                    } else {
                        bounds.right() - px(10.)
                    },
                    bounds.center().y,
                );
                cx.simulate_mouse_move(position, None, Modifiers::default());
                expected[half] = 0x28c554;
                assert_painted_primary(cx, selector, &expected);
                cx.simulate_event(MouseDownEvent {
                    button: MouseButton::Left,
                    position,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                    first_mouse: false,
                });
                expected[half] = 0x27c252;
                assert_painted_primary(cx, selector, &expected);
                cx.simulate_event(MouseUpEvent {
                    button: MouseButton::Left,
                    position,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                });
                cx.simulate_keystrokes("escape");
            }
        }
    }
}
