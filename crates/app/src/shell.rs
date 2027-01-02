use crate::{
    desktop::{DesktopEvent, DesktopTray},
    native,
    overlay::{self, SharedCapture},
};
#[cfg(test)]
use gpui::Anchor;
use gpui::{Context, Subscription, Task, Window, div, prelude::*, px, rgb};
use gpui_kit::assets::IconName;
#[cfg(test)]
use gpui_kit::component::button::DropdownButton;
use gpui_kit::component::{
    Theme, ThemeMode,
    button::{Button, ButtonCustomVariant, ButtonVariants},
};
use std::rc::Rc;
use vane_core::{
    capture_service::CaptureMode,
    config::Preferences,
    hotkeys::ShortcutAction,
    i18n::{Catalog, Locale, LocalePreference},
    runtime::Background,
    settings::SettingsService,
    theme::{Appearance, MAX_TOP_BAR_ACTIONS, Palette, TOP_BAR_HEIGHT, ThemePreference},
};

pub struct ShellServices {
    pub background: Rc<Background>,
    pub settings: SettingsService,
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
    pub(crate) theme: ThemePreference,
    pub(crate) language: LocalePreference,
    catalog: Catalog,
    system_language: String,
    #[cfg_attr(test, allow(dead_code))]
    status: &'static str,
    pub(crate) background: Rc<Background>,
    pub(crate) settings: SettingsService,
    pub(crate) tray: DesktopTray,
    pub(crate) recording: Option<ShortcutAction>,
    pub(crate) settings_pinned: bool,
    restore_after_capture: bool,
    pub(crate) focus: gpui::FocusHandle,
    _events: Task<()>,
    capture_pending: bool,
    input_request: u64,
    active: Option<SharedCapture>,
    pub(crate) error: Option<String>,
    pub(crate) directory_error: Option<anyhow::Error>,

    pub(crate) models: crate::models_settings::ModelSettingsState,
    translation_view: Option<gpui::Entity<crate::translation::TranslationView>>,
    pub(crate) settings_state: gpui::Entity<gpui_kit::component::setting::SettingsState>,
    settings_page_ix: usize,
    _settings_state_obs: Subscription,
    _visibility: Subscription,

    pub(crate) recognition_notice: Option<String>,
    pub(crate) recognition_name_drafts: std::collections::HashMap<u64, String>,
    pub(crate) last_recognition_preset_id: u64,

    _appearance: Subscription,
    _startup: Task<()>,
    body_font: String,
    mono_font: String,
}

impl Shell {
    pub fn new(mut services: ShellServices, window: &mut Window, cx: &mut Context<Self>) -> Self {
        services
            .tray
            .initialize_bindings(&services.settings.current());
        let focus = cx.focus_handle();
        let result = services.background.dispatch(async { "worker_ready" });
        #[cfg(test)]
        let startup = {
            let _ = result.recv_blocking();
            Task::ready(())
        };
        #[cfg(not(test))]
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
        crate::secret_input::init(cx);
        let settings_state =
            cx.new(|cx| gpui_kit::component::setting::SettingsState::new(window, cx));
        let _settings_state_obs =
            cx.observe_in(&settings_state, window, |view, state, window, cx| {
                let page_ix = state.read(cx).selected_index().page_ix;
                if view.settings_page_ix == crate::settings_center::MODELS_PAGE_IX
                    && page_ix != crate::settings_center::MODELS_PAGE_IX
                {
                    crate::models_settings::reset_all_key_inputs(view, window, cx);
                }
                view.settings_page_ix = page_ix;
            });
        let hide_view = cx.weak_entity();
        let _visibility = window.observe_window_visibility(move |visibility, window, cx| {
            if visibility == gpui::WindowVisibility::Hidden {
                let _ = hide_view.update(cx, |view, cx| {
                    crate::models_settings::reset_all_key_inputs(view, window, cx);
                });
            }
        });
        let close_view = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let _ = close_view.update(cx, |view, cx| {
                crate::models_settings::reset_all_key_inputs(view, window, cx)
            });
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
                        DesktopEvent::CaptureRecognize => {
                            view.request_capture_auto_recognize(window, cx)
                        }
                        DesktopEvent::Fullscreen => {
                            view.request_capture_mode(CaptureMode::Fullscreen, window, cx)
                        }
                        DesktopEvent::WindowCapture => {
                            view.request_capture_mode(CaptureMode::Window, window, cx)
                        }
                        DesktopEvent::TranslateCapture => {
                            view.request_capture_translation(window, cx)
                        }
                        DesktopEvent::Open => native::show(window),
                        DesktopEvent::Notice(message) => view.tray.notify(&message),
                        DesktopEvent::CaptureEnded => {
                            view.active = None;
                            if view.restore_after_capture {
                                native::show(window);
                            }
                            view.restore_after_capture = false;
                        }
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
        let model_key_input = crate::models_settings::key_input(window, cx);
        let deepl_key_input = cx.new(|cx| {
            let mut input = crate::secret_input::SecretInput::new(cx);
            input.set_aria_label(
                Catalog::global().text(
                    services
                        .preferences
                        .language
                        .resolve(&sys_locale::get_locale().unwrap_or_else(|| "en".into())),
                    "deepl_key",
                ),
            );
            input
        });
        let view = Self {
            theme: services.preferences.theme,
            language: services.preferences.language,
            catalog: Catalog::bundled(),
            system_language: sys_locale::get_locale().unwrap_or_else(|| "en".into()),
            status: "loading",
            background: services.background,
            settings: services.settings,
            error: services.tray.hotkey_error.clone(),
            directory_error: None,
            models: crate::models_settings::ModelSettingsState {
                model_draft: None,
                model_timeout_text: "30".into(),
                model_temperature_text: String::new(),
                model_key_input,
                deepl_key_input,
                model_notice: None,
                model_notice_is_error: false,
                model_probe_notice: None,
                model_probe_failed: false,
                model_probe_generation: 0,
                model_probe_cancel: None,
            },
            translation_view: None,
            settings_state,
            settings_page_ix: 0,
            _settings_state_obs,
            _visibility,
            recognition_notice: None,
            recognition_name_drafts: Default::default(),
            last_recognition_preset_id: 0,
            tray: services.tray,
            recording: None,
            settings_pinned: false,
            restore_after_capture: false,
            focus,
            _events: event_task,
            capture_pending: false,
            input_request: 0,
            active: None,
            _appearance: appearance,
            _startup: startup,
            body_font: select_font(vane_core::theme::BODY_FONTS),
            mono_font: select_font(vane_core::theme::MONO_FONTS),
        };
        view.apply_theme(window, cx);
        view.apply_language();
        view
    }
    pub(crate) fn locale(&self) -> Locale {
        self.language.resolve(&self.system_language)
    }
    pub(crate) fn text(&self, key: &'static str) -> String {
        self.catalog.text(self.locale(), key).into()
    }
    pub(crate) fn catalog_error(&self, error: &anyhow::Error) -> String {
        self.catalog.error(self.locale(), error)
    }
    pub(crate) fn appearance(&self, window: &Window) -> Appearance {
        crate::appearance::resolve(self.theme, window)
    }
    fn apply_theme(&self, window: &mut Window, cx: &mut Context<Self>) {
        cx.set_global(crate::appearance::LiveTheme(self.theme));
        let mode = match self.appearance(window) {
            Appearance::Light => ThemeMode::Light,
            Appearance::Dark => ThemeMode::Dark,
        };
        Theme::change(mode, Some(window), cx);
        Theme::update(cx, |theme| {
            theme.font_family = self.body_font.clone().into();
            theme.mono_font_family = self.mono_font.clone().into();
            configure_primary_buttons(theme, Palette::for_appearance(self.appearance(window)));
            let palette = Palette::for_appearance(self.appearance(window));
            theme.colors.sidebar = rgb(palette.canvas).into();
            theme.colors.sidebar_accent = rgb(0x000000).into();
            theme.colors.sidebar_accent_foreground = rgb(0xffffff).into();
        });
    }
    fn apply_language(&self) {
        gpui_kit::component::set_locale(match self.locale() {
            Locale::Chinese => "zh-CN",
            Locale::English => "en",
        });
        self.tray.set_locale(self.locale());
    }
    pub(crate) fn set_theme(
        &mut self,
        theme: ThemePreference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Err(error) = self.settings.database().save(&Preferences {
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
    pub(crate) fn set_language(&mut self, language: LocalePreference, cx: &mut Context<Self>) {
        if let Err(error) = self.settings.database().save(&Preferences {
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
        self.request_capture_mode(CaptureMode::Region, window, cx);
    }
    pub(crate) fn request_capture_mode(
        &mut self,
        mode: CaptureMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.request_capture_with_options(mode, false, false, window, cx);
    }
    fn request_capture_translation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.request_capture_with_options(CaptureMode::Region, false, true, window, cx);
    }
    pub(crate) fn request_capture_auto_recognize(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.request_capture_with_options(CaptureMode::Region, true, false, window, cx);
    }
    fn request_capture_with_options(
        &mut self,
        mode: CaptureMode,
        auto_recognize: bool,
        translate: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.capture_pending
            || self
                .active
                .as_ref()
                .is_some_and(|state| state.borrow().session.has_snapshot())
        {
            return;
        }
        let cursor = crate::window_capture::cursor().ok();
        self.restore_after_capture = !self.settings_pinned && native::is_visible(window);
        if !self.settings_pinned {
            crate::models_settings::reset_all_key_inputs(self, window, cx);
            native::hide(window);
        }
        self.capture_pending = true;
        self.error = None;
        let frames = self.background.dispatch(async { native::freeze_desktop() });
        let background = self.background.clone();
        let locale = self.locale();
        let main_window = window.window_handle();
        let options = overlay::CaptureOptions {
            mode,
            auto_recognize,
            cursor,
            preferences: self.settings.current().clone(),
            events: Some(self.tray.sender()),
            translate,
        };
        cx.spawn(async move |this, cx| {
            let result = match frames.recv().await {
                Ok(Ok(frames)) => {
                    let pending = cx.update(|cx| {
                        overlay::launch_with_options(frames, background, locale, options, cx)
                    });
                    pending.await
                }
                Ok(Err(error)) => Err(error),
                Err(error) => Err(anyhow::anyhow!(error.to_string())),
            };
            if result.is_err() {
                let _ = main_window.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |view, _| {
                        if view.restore_after_capture {
                            native::show(window);
                        }
                        view.restore_after_capture = false;
                    });
                });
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
    pub(crate) fn capture_window(&self) -> Option<gpui::AnyWindowHandle> {
        self.active.as_ref()?.borrow().windows.first().copied()
    }
    fn choose_image_path(
        &self,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> anyhow::Result<Option<std::path::PathBuf>> {
        #[cfg(test)]
        if _cx.has_global::<tests::FileChoice>() {
            return _cx.global_mut::<tests::FileChoice>().0.take().unwrap();
        }
        native::hwnd(window)
            .and_then(|owner| crate::recognition_input::choose(owner as usize, self.locale()))
    }
    fn open_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = self.choose_image_path(window, cx);
        match path {
            Ok(Some(path)) => {
                let request = self.begin_input(cx);
                let image = self
                    .background
                    .dispatch(async move { crate::recognition_input::read(&path) });
                self.recognize_input(request, image, cx);
            }
            Ok(None) => {}
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
            }
        }
    }
    fn paste_image(&mut self, cx: &mut Context<Self>) {
        let request = self.begin_input(cx);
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
                if !crate::recognition::is_current_input(request, cx) {
                    return;
                }
                if let Some(bytes) = bytes {
                    let image = background
                        .dispatch(async move { crate::recognition_input::decode(&bytes) });
                    view.recognize_input(request, image, cx);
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
        request: u64,
        image: async_channel::Receiver<anyhow::Result<vane_core::ports::Raster>>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let result = image.recv().await.unwrap_or_else(|error| Err(error.into()));
            let pending = this
                .update(cx, |view, cx| view.accept_input(request, result, cx))
                .ok()
                .flatten();
            if let Some(pending) = pending
                && let Err(error) = pending.await
            {
                let _ = this.update(cx, |view, cx| {
                    if crate::recognition::is_current_input(request, cx) {
                        view.error = Some(error.to_string());
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }
    fn begin_input(&mut self, cx: &mut Context<Self>) -> u64 {
        self.input_request = crate::recognition::begin_input(cx);
        self.error = None;
        self.input_request
    }
    fn accept_input(
        &mut self,
        request: u64,
        result: anyhow::Result<vane_core::ports::Raster>,
        cx: &mut Context<Self>,
    ) -> Option<Task<anyhow::Result<()>>> {
        if !crate::recognition::is_current_input(request, cx) {
            return None;
        }
        match result {
            Ok(image) => Some(crate::recognition::recognize_input(
                request,
                image,
                crate::recognition::configured_settings(cx).default_mode(),
                self.background.clone(),
                self.locale(),
                cx,
            )),
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
                None
            }
        }
    }
}

pub(crate) fn configure_primary_buttons(theme: &mut Theme, palette: Palette) {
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
    style_pill(Button::new(id).label(label), primary, palette, cx)
}

pub(crate) fn icon_pill(
    id: &'static str,
    icon: IconName,
    label: impl Into<gpui::SharedString>,
    palette: Palette,
    cx: &gpui::App,
) -> Button {
    let label = label.into();
    style_pill(
        Button::new(id)
            .icon(icon)
            .accessibility_label(label.clone())
            .tooltip(label),
        false,
        palette,
        cx,
    )
}

pub(crate) fn active_icon_pill(
    id: &'static str,
    icon: IconName,
    label: impl Into<gpui::SharedString>,
    palette: Palette,
    cx: &gpui::App,
) -> Button {
    let label = label.into();
    Button::new(id)
        .rounded_full()
        .icon(icon)
        .accessibility_label(label.clone())
        .tooltip(label)
        .bg(rgb(palette.active_tab))
        .custom(
            gpui_kit::component::button::ButtonCustomVariant::new(cx)
                .color(rgb(palette.active_tab).into())
                .foreground(rgb(palette.active_ink).into())
                .hover(rgb(0x202020).into())
                .active(rgb(0x202020).into())
                .shadow(false),
        )
}

pub(crate) fn style_pill(
    button: Button,
    primary: bool,
    palette: Palette,
    cx: &gpui::App,
) -> Button {
    let button = button.rounded(px(999.));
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

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_appearance(self.appearance(window));
        if let Some(view) = self.translation_view.clone() {
            return div()
                .size_full()
                .bg(rgb(p.canvas))
                .text_color(rgb(p.ink))
                .child(view)
                .into_any_element();
        }
        let actions = vec![
            div()
                .child(
                    pill(
                        "open-translation",
                        self.text("models_text_translation"),
                        false,
                        p,
                        cx,
                    )
                    .on_click(cx.listener(|v, _, window, cx| {
                        crate::models_settings::reset_all_key_inputs(v, window, cx);
                        let directory = v.settings.database().directory().to_path_buf();
                        let background = v.background.clone();
                        let locale = v.locale();
                        let translation = cx.new(|cx| {
                            crate::translation::TranslationView::new(
                                directory, background, locale, window, cx,
                            )
                        });
                        translation.update(cx, |view, _| view.embedded = true);
                        cx.subscribe(&translation, |view, _, _: &crate::translation::Back, cx| {
                            view.translation_view = None;
                            cx.notify();
                        })
                        .detach();
                        v.translation_view = Some(translation);
                        cx.notify();
                    })),
                )
                .into_any_element(),
            div()
                .debug_selector(|| "open-local-image-action".into())
                .child(
                    pill("open-local-image", self.text("open_image"), false, p, cx)
                        .on_click(cx.listener(|v, _, w, cx| v.open_image(w, cx))),
                )
                .into_any_element(),
            div()
                .debug_selector(|| "paste-image-action".into())
                .child(
                    pill("paste-image", self.text("paste_image"), false, p, cx)
                        .on_click(cx.listener(|v, _, _, cx| v.paste_image(cx))),
                )
                .into_any_element(),
        ];
        crate::settings_center::render_with_actions(self, window, cx, actions).into_any_element()
    }
}
#[cfg(test)]
pub(crate) use tests::FileChoice;
#[cfg(test)]
mod tests {
    use super::*;
    pub(crate) struct FileChoice(pub(crate) Option<anyhow::Result<Option<std::path::PathBuf>>>);
    impl gpui::Global for FileChoice {}
    use gpui::{Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, VisualTestContext, point};
    use vane_core::theme::ColorContrast;
    #[gpui::test]
    fn older_decode_success_and_error_cannot_replace_new_input(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_kit::init);
        let root = tempfile::tempdir().unwrap();
        let database = vane_core::config::SettingsDatabase::open(root.path()).unwrap();
        let preferences = database.load().unwrap();
        let settings = SettingsService::new(database).unwrap();
        let (tray, events) = DesktopTray::new(Locale::English).unwrap();
        let services = ShellServices {
            background: Rc::new(Background::new().unwrap()),
            settings,
            preferences,
            tray,
            events,
        };
        let (view, cx) = cx.add_window_view(move |window, cx| Shell::new(services, window, cx));
        let (slow_sender, slow_receiver) = async_channel::bounded(1);
        let (fast_sender, fast_receiver) = async_channel::bounded(1);
        view.update(cx, |v, cx| {
            let old = v.begin_input(cx);
            v.recognize_input(old, slow_receiver, cx);
            let new = v.begin_input(cx);
            v.recognize_input(new, fast_receiver, cx);
        });
        let raster = |value| vane_core::ports::Raster {
            width: 2,
            height: 2,
            rgba: vec![value; 16],
        };
        fast_sender.try_send(Ok(raster(200))).unwrap();
        cx.run_until_parked();
        assert_eq!(
            cx.update(|_, cx| crate::recognition::latest_input(cx).unwrap().1.rgba[0]),
            200
        );
        slow_sender.try_send(Ok(raster(10))).unwrap();
        cx.run_until_parked();
        assert_eq!(
            cx.update(|_, cx| crate::recognition::latest_input(cx).unwrap().1.rgba[0]),
            200
        );
        view.update(cx, |v, cx| {
            let old = v.input_request - 1;
            assert!(
                v.accept_input(old, Err(anyhow::anyhow!("old decode failed")), cx)
                    .is_none()
            );
            assert!(v.error.is_none());
            let current = v.begin_input(cx);
            assert!(
                v.accept_input(current, Err(anyhow::anyhow!("current decode failed")), cx)
                    .is_none()
            );
            assert_eq!(v.error.as_deref(), Some("current decode failed"));
        });
    }

    #[gpui::test]
    fn review_capture_recognition_must_invalidate_pending_local_decode(
        cx: &mut gpui::TestAppContext,
    ) {
        cross_entry_input(cx, NewerInput::Submission, false);
    }
    #[gpui::test]
    fn cross_entry_stale_decode_error_is_ignored(cx: &mut gpui::TestAppContext) {
        cross_entry_input(cx, NewerInput::Submission, true);
    }
    #[gpui::test]
    fn closing_result_invalidates_pending_acquisition(cx: &mut gpui::TestAppContext) {
        cross_entry_input(cx, NewerInput::Close, false);
    }
    #[gpui::test]
    fn mode_rerun_invalidates_pending_acquisition(cx: &mut gpui::TestAppContext) {
        cross_entry_input(cx, NewerInput::Rerun, false);
    }
    enum NewerInput {
        Submission,
        Close,
        Rerun,
    }
    fn cross_entry_input(cx: &mut gpui::TestAppContext, newer: NewerInput, decode_error: bool) {
        cx.update(gpui_kit::init);
        let root = tempfile::tempdir().unwrap();
        let database = vane_core::config::SettingsDatabase::open(root.path()).unwrap();
        let preferences = database.load().unwrap();
        let settings = SettingsService::new(database).unwrap();
        let (tray, events) = DesktopTray::new(Locale::English).unwrap();
        let background = Rc::new(Background::new().unwrap());
        let services = ShellServices {
            background: background.clone(),
            settings,
            preferences,
            tray,
            events,
        };
        let (view, cx) = cx.add_window_view(move |window, cx| Shell::new(services, window, cx));
        let (mut sender, receiver) = async_channel::bounded(1);
        view.update(cx, |v, cx| {
            let old = v.begin_input(cx);
            v.recognize_input(old, receiver, cx);
        });
        let raster = |value| vane_core::ports::Raster {
            width: 2,
            height: 2,
            rgba: vec![value; 16],
        };
        cx.update(|_, cx| {
            crate::recognition::recognize(
                raster(200),
                vane_core::recognition::RecognitionMode::Qr,
                background,
                Locale::English,
                cx,
            )
            .detach();
        });
        cx.run_until_parked();
        assert_eq!(
            cx.update(|_, cx| crate::recognition::latest_input(cx).unwrap().1.rgba[0]),
            200
        );
        if !matches!(newer, NewerInput::Submission) {
            // Start after B opened so close/rerun must invalidate this acquisition.
            let (next_sender, receiver) = async_channel::bounded(1);
            view.update(cx, |v, cx| {
                let request = v.begin_input(cx);
                v.recognize_input(request, receiver, cx);
            });
            sender = next_sender;
            let result = *cx.windows().last().unwrap();
            let mut result_cx = VisualTestContext::from_window(result, cx);
            match newer {
                NewerInput::Close => assert!(result_cx.simulate_close()),
                NewerInput::Rerun => result_cx.dispatch_action(crate::recognition::DecodeQr),
                NewerInput::Submission => unreachable!(),
            }
            drop(result_cx);
            if matches!(newer, NewerInput::Close) {
                cx.update(|_, cx| result.update(cx, |_, window, _| window.remove_window()))
                    .unwrap();
            }
        }
        sender
            .try_send(if decode_error {
                Err(anyhow::anyhow!("obsolete decode error"))
            } else {
                Ok(raster(10))
            })
            .unwrap();
        cx.run_until_parked();
        assert!(view.read_with(cx, |v, _| v.error.is_none()));
        if matches!(newer, NewerInput::Close) {
            assert_eq!(cx.windows().len(), 1, "old decode reopened a closed result");
            return;
        }
        let actual = cx.update(|_, cx| crate::recognition::latest_input(cx).unwrap().1.rgba[0]);
        eprintln!("newer screenshot source=200, source after old decode={actual}");
        assert_eq!(
            actual, 200,
            "old local decode replaced newer capture recognition"
        );
    }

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
