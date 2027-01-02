//! Independent ephemeral recognition windows; entry point also accepts sanitized editor rasters.
use crate::windows_credentials::WindowsCredentials;
use crate::{shell::pill, windows_ocr::active_text_engine};
use gpui::{
    Anchor, AnyWindowHandle, App, Context, Entity, Global, Task, WeakEntity, Window, div,
    prelude::*, px, rgb,
};
use gpui_kit::component::{
    ActiveTheme,
    button::{DropdownButton, Toggle},
    clipboard::Clipboard,
    input::{Editor as SourceEditor, EditorState},
    spinner::Spinner,
    text::TextView,
};
#[cfg(test)]
use std::sync::Arc;
use std::{cell::RefCell, rc::Rc};
use vane_core::{
    i18n::{Catalog, Locale},
    ports::Raster,
    recognition::{
        OcrManager, RecognitionMode, RecognitionOutput, RecognitionRequest, postprocess_text,
        safe_web_url,
    },
    runtime::Background,
};

gpui::actions!(result_menu, [ExtractText, DecodeQr, AutoRecognize]);

pub struct RecognitionDataDirectory(pub std::path::PathBuf);
impl Global for RecognitionDataDirectory {}

#[derive(Clone, Copy, Default)]
pub(crate) struct RecognitionSettingsChanged(pub u64);
impl Global for RecognitionSettingsChanged {}

pub(crate) fn ensure_settings_revision(cx: &mut App) {
    if !cx.has_global::<RecognitionSettingsChanged>() {
        cx.set_global(RecognitionSettingsChanged(0));
    }
}

pub(crate) fn notify_settings_changed(cx: &mut App) {
    let next = cx
        .try_global::<RecognitionSettingsChanged>()
        .map_or(1, |rev| rev.0.wrapping_add(1));
    cx.set_global(RecognitionSettingsChanged(next));
}

#[derive(Debug)]
struct ContinueAiUnconfigured;
impl std::fmt::Display for ContinueAiUnconfigured {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("No AI model configured")
    }
}
impl std::error::Error for ContinueAiUnconfigured {}

pub(crate) fn configured_settings(cx: &App) -> vane_core::recognition::RecognitionSettings {
    cx.try_global::<RecognitionDataDirectory>()
        .and_then(|path| vane_core::config::SettingsDatabase::open(&path.0).ok())
        .and_then(|db| db.load_application().ok())
        .map(|settings| settings.recognition)
        .unwrap_or_default()
}

pub(crate) fn load_profiles(cx: &App) -> Vec<(String, String)> {
    cx.try_global::<RecognitionDataDirectory>()
        .and_then(|path| vane_core::config::SettingsDatabase::open(&path.0).ok())
        .and_then(|db| db.model_profiles().ok())
        .unwrap_or_default()
        .into_iter()
        .map(|p| (p.id, p.name))
        .collect()
}

pub(crate) fn recognized_type_label(
    catalog: &Catalog,
    locale: Locale,
    kind: vane_core::recognition::RecognizedType,
) -> String {
    let key = kind.catalog_key();
    catalog.text(locale, key).into()
}

pub(crate) fn preset_choices_from(
    settings: &vane_core::recognition::RecognitionSettings,
    catalog: &Catalog,
    locale: Locale,
) -> Vec<(String, RecognitionMode)> {
    use vane_core::recognition::RecognizedType as Kind;
    // Exclude Kind::Qr because all dropdowns already expose DecodeQr (RecognitionMode::Qr).
    let mut choices = [
        (Kind::Text, "preset_text"),
        (Kind::Table, "preset_table"),
        (Kind::Formula, "preset_formula"),
        (Kind::Code, "preset_code"),
        (Kind::List, "preset_list"),
        (Kind::Question, "preset_question"),
    ]
    .into_iter()
    .map(|(kind, key)| {
        (
            catalog.text(locale, key).to_owned(),
            RecognitionMode::Preset(kind),
        )
    })
    .collect::<Vec<_>>();
    choices.extend(
        settings
            .custom
            .iter()
            .map(|p| (p.name.clone(), RecognitionMode::Custom(p.id))),
    );
    choices
}

pub(crate) fn preset_choices(cx: &App, locale: Locale) -> Vec<(String, RecognitionMode)> {
    let catalog = Catalog::global();
    preset_choices_from(&configured_settings(cx), catalog, locale)
}

fn remember_mode(mode: RecognitionMode, cx: &App) {
    let result = (|| -> anyhow::Result<()> {
        let Some(path) = cx.try_global::<RecognitionDataDirectory>() else {
            return Ok(());
        };
        let db = vane_core::config::SettingsDatabase::open(&path.0)?;
        db.update_application(|settings| {
            settings.recognition.remember(mode);
            settings.recognition.validate()?;
            Ok(())
        })?;
        Ok(())
    })();
    if let Err(error) = result {
        eprintln!("Unable to save recognition choice: {error}");
    }
}

fn dark_code_highlights(
    block: &gpui_kit::base::text::CodeBlock,
) -> Vec<(std::ops::Range<usize>, gpui::HighlightStyle)> {
    use std::sync::LazyLock;
    use syntect::{
        parsing::{ParseState, ScopeStack, SyntaxSet},
        util::LinesWithEndings,
    };
    static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(two_face::syntax::extra_newlines);
    let Some(lang) = block.lang() else {
        return Vec::new();
    };
    let syntax = SYNTAXES
        .find_syntax_by_token(lang.as_ref())
        .or_else(|| SYNTAXES.find_syntax_by_extension(lang.as_ref()));
    let Some(syntax) = syntax else {
        return Vec::new();
    };
    let mut state = ParseState::new(syntax);
    let mut stack = ScopeStack::new();
    let mut spans = Vec::new();
    let mut offset = 0usize;
    let source = block.code();
    for line in LinesWithEndings::from(source.as_ref()) {
        if line.len() > 10_000 {
            offset += line.len();
            continue;
        }
        let Ok(ops) = state.parse_line(line, &SYNTAXES) else {
            offset += line.len();
            continue;
        };
        let mut cursor = 0usize;
        for (at, op) in ops {
            let at = at.min(line.len());
            if at > cursor
                && let Some(color) = dark_scope_color(&stack)
            {
                spans.push((
                    (offset + cursor)..(offset + at),
                    gpui::HighlightStyle {
                        color: Some(rgb(color).into()),
                        ..Default::default()
                    },
                ));
            }
            let _ = stack.apply(&op);
            cursor = at;
        }
        if line.len() > cursor
            && let Some(color) = dark_scope_color(&stack)
        {
            spans.push((
                (offset + cursor)..(offset + line.len()),
                gpui::HighlightStyle {
                    color: Some(rgb(color).into()),
                    ..Default::default()
                },
            ));
        }
        offset += line.len();
    }
    spans
}

fn dark_scope_color(stack: &syntect::parsing::ScopeStack) -> Option<u32> {
    for scope in stack.as_slice().iter().rev() {
        let name = scope.build_string();
        if name.starts_with("comment") {
            return Some(0x8b949e);
        }
        if name.starts_with("string") {
            return Some(0xa5d6ff);
        }
        if name.starts_with("keyword") || name.starts_with("storage") {
            return Some(0xff7b72);
        }
        if name.starts_with("constant.numeric") || name.starts_with("constant.language") {
            return Some(0x79c0ff);
        }
        if name.starts_with("entity.name.function") || name.starts_with("support.function") {
            return Some(0xd2a8ff);
        }
        if name.starts_with("entity.name.type")
            || name.starts_with("support.type")
            || name.starts_with("entity.name.struct")
        {
            return Some(0xffa657);
        }
    }
    None
}

pub(crate) fn model_error_message(error: &vane_core::llm::LlmError, locale: Locale) -> String {
    use vane_core::llm::LlmError;
    let key = match error {
        LlmError::Cancelled => "models_error_cancelled",
        LlmError::CredentialMissing => "models_error_credential_missing",
        LlmError::Unconfigured => "models_error_unconfigured",
        LlmError::CredentialUnreadable => "models_error_credential_unreadable",
        LlmError::AuthFailed => "models_error_auth_failed",
        LlmError::QuotaOrRateLimited => "models_error_quota_or_rate_limited",
        LlmError::Timeout => "models_error_timeout",
        LlmError::Network => "models_error_network",
        LlmError::ServiceUnavailable => "models_error_service_unavailable",
        LlmError::InvalidResponse => "models_error_invalid_response",
        LlmError::InvalidRequest | LlmError::DeepLChineseScriptUnsupported => {
            "models_error_invalid_request"
        }
    };
    Catalog::global().text(locale, key).into()
}

enum AutoEvent {
    Delta(String),
    Finished(
        anyhow::Result<(
            RecognitionOutput,
            Option<vane_core::recognition::RecognizedType>,
        )>,
    ),
}

type Input = (Raster, RecognitionMode, Rc<Background>, Locale);
#[derive(Default)]
struct Registry {
    windows: Vec<(AnyWindowHandle, WeakEntity<ResultWindow>)>,
    opening: bool,
    waiting: Option<(u64, Input)>,
}
#[derive(Clone, Default)]
struct RecognitionWindows(Rc<RefCell<Registry>>);
impl Global for RecognitionWindows {}

#[derive(Default)]
struct InputIntent {
    request: u64,
    target: Option<WeakEntity<ResultWindow>>,
}
impl Global for InputIntent {}

/// Keep acquisition ownership and eventual delivery on the same newest unpinned window.
/// A pin callback already mutably borrows its view, so use its new state directly.
fn reusable_window(
    cx: &App,
    pin_change: Option<(&Entity<ResultWindow>, bool)>,
) -> Option<(AnyWindowHandle, Entity<ResultWindow>)> {
    let registry = cx.try_global::<RecognitionWindows>()?.0.borrow();
    let live = cx.windows();
    registry.windows.iter().rev().find_map(|(handle, weak)| {
        if !live.contains(handle) {
            return None;
        }
        let view = weak.upgrade()?;
        let pinned = match pin_change {
            Some((changed, pinned)) if *changed == view => pinned,
            _ => view.read(cx).pinned,
        };
        (!pinned).then_some((*handle, view))
    })
}

/// Reserve identity before acquisition, or when a capture/editor submits pixels.
pub(crate) fn begin_input(cx: &mut App) -> u64 {
    if !cx.has_global::<InputIntent>() {
        cx.set_global(InputIntent::default());
    }
    let intent = cx.global_mut::<InputIntent>();
    intent.request = intent
        .request
        .checked_add(1)
        .expect("Input request overflow");
    intent.target = None;
    let request = intent.request;
    if cx.has_global::<RecognitionWindows>() {
        cx.global::<RecognitionWindows>().0.borrow_mut().waiting = None;
        if let Some((_, view)) = reusable_window(cx, None) {
            cx.global_mut::<InputIntent>().target = Some(view.downgrade());
            view.update(cx, |view, cx| {
                view.input_request = request;
                view.manager.cancel();
                // Pinning during acquisition can still redirect the new image to another window.
                // Keep completed output until replace starts recognition on this window.
                view.error = None;
                view.pending = false;
                view.copied = false;
                cx.notify();
            });
        }
    }
    request
}

pub(crate) fn is_current_input(request: u64, cx: &App) -> bool {
    cx.has_global::<InputIntent>() && cx.global::<InputIntent>().request == request
}

fn owns_window_input(view: &Entity<ResultWindow>, cx: &App) -> bool {
    cx.try_global::<InputIntent>().is_some_and(|intent| {
        intent
            .target
            .as_ref()
            .and_then(WeakEntity::upgrade)
            .is_some_and(|target| target == *view)
    })
}

/// Closing/rerunning A only supersedes acquisition destined for A, never B's input.
fn invalidate_window_input(view: &Entity<ResultWindow>, cx: &mut App) {
    if owns_window_input(view, cx) {
        let intent = cx.global_mut::<InputIntent>();
        intent.request = intent
            .request
            .checked_add(1)
            .expect("Input request overflow");
        intent.target = None;
        cx.global::<RecognitionWindows>().0.borrow_mut().waiting = None;
    }
}

#[cfg(test)]
pub(crate) fn latest_input(cx: &App) -> Option<(RecognitionMode, Arc<Raster>)> {
    let registry = cx.global::<RecognitionWindows>().0.borrow();
    let view = registry.windows.last()?.1.upgrade()?;
    let view = view.read(cx);
    let cache = view.manager.image_weak()?.upgrade()?;
    let image = cache.lock().ok()?.as_ref()?.clone();
    Some((view.mode, image))
}

/// Default single-window refresh; pinned windows keep their own source. No raster is persisted.
pub fn recognize(
    raster: Raster,
    mode: RecognitionMode,
    background: Rc<Background>,
    locale: Locale,
    cx: &mut App,
) -> Task<anyhow::Result<()>> {
    let request = begin_input(cx);
    recognize_input(request, raster, mode, background, locale, cx)
}

/// Submit an acquired image without making an obsolete acquisition current again.
pub(crate) fn recognize_input(
    request: u64,
    raster: Raster,
    mode: RecognitionMode,
    background: Rc<Background>,
    locale: Locale,
    cx: &mut App,
) -> Task<anyhow::Result<()>> {
    if !is_current_input(request, cx) {
        return Task::ready(Ok(()));
    }
    remember_mode(mode, cx);
    if !cx.has_global::<RecognitionWindows>() {
        cx.set_global(RecognitionWindows::default());
    }
    let registry = cx.global::<RecognitionWindows>().0.clone();
    {
        let mut state = registry.borrow_mut();
        let live_windows = cx.windows();
        state
            .windows
            .retain(|(handle, view)| live_windows.contains(handle) && view.upgrade().is_some());
    }
    if let Some((handle, view)) = reusable_window(cx, None) {
        let result = handle.update(cx, |_, window, cx| {
            view.update(cx, |view, cx| {
                view.replace(request, (raster, mode, background, locale), cx)
            });
            window.activate_window();
        });
        cx.global_mut::<InputIntent>().target = Some(view.downgrade());
        return Task::ready(result.map(|_| ()));
    }
    {
        let mut state = registry.borrow_mut();
        if state.opening {
            state.waiting = Some((request, (raster, mode, background, locale)));
            return Task::ready(Ok(()));
        }
        state.opening = true;
    }
    let bounds = gpui::Bounds::centered(None, gpui::size(px(900.), px(620.)), cx);
    let pending = gpui_kit::open_window(
        gpui::WindowOptions {
            window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
            window_min_size: Some(gpui::size(px(720.), px(440.))),
            titlebar: Some(gpui::TitlebarOptions {
                title: Some("Vane-Snip".into()),
                ..Default::default()
            }),
            ..Default::default()
        },
        cx,
        move |window, cx| {
            cx.new(|cx| ResultWindow::new(request, (raster, mode, background, locale), window, cx))
        },
    );
    cx.spawn(async move |cx| {
        let result = pending.await;
        registry.borrow_mut().opening = false;
        match result {
            Ok((handle, view)) => {
                let waiting = registry.borrow_mut().waiting.take();
                let current = cx.update(|cx| is_current_input(request, cx));
                if let Some((ticket, (raster, mode, background, locale))) = waiting {
                    if cx.update(|cx| is_current_input(ticket, cx)) {
                        view.update(cx, |view, cx| {
                            view.replace(ticket, (raster, mode, background, locale), cx)
                        });
                    } else {
                        handle.update(cx, |_, window, _| window.remove_window())?;
                        return Ok(());
                    }
                } else if !current {
                    handle.update(cx, |_, window, _| window.remove_window())?;
                    return Ok(());
                }
                registry
                    .borrow_mut()
                    .windows
                    .push((handle, view.downgrade()));
                cx.update(|cx| {
                    cx.global_mut::<InputIntent>().target = Some(view.downgrade());
                });
                Ok(())
            }
            Err(error) => {
                registry.borrow_mut().waiting = None;
                Err(error)
            }
        }
    })
}

pub struct ResultWindow {
    input_request: u64,
    manager: OcrManager,
    background: Rc<Background>,
    locale: Locale,
    catalog: &'static Catalog,
    pinned: bool,
    mode: RecognitionMode,
    focus: gpui::FocusHandle,
    output: Option<RecognitionOutput>,
    error: Option<anyhow::Error>,
    pending: bool,
    merge_lines: bool,
    copied: bool,
    detected_type: Option<vane_core::recognition::RecognizedType>,
    profile_override: Option<String>,
    remote_model: bool,
    local_model_has_key: bool,
    source_view: bool,
    source_editor: Entity<EditorState>,
    question: Entity<gpui_kit::component::input::TextareaState>,
    reset_question: bool,
    output_revision: u64,
    synced_source: Option<(u64, String)>,
    skip_qr_once: bool,
    preset_choices: Vec<(String, RecognitionMode)>,
    profiles: Vec<(String, String)>,
}
pub fn native_smoke(raster: Raster, cx: &mut App) -> Task<anyhow::Result<()>> {
    let background = match Background::new() {
        Ok(runtime) => Rc::new(runtime),
        Err(error) => return Task::ready(Err(error.into())),
    };
    let open = recognize(
        raster,
        RecognitionMode::Text,
        background,
        Locale::English,
        cx,
    );
    cx.spawn(async move |cx| {
        open.await?;
        cx.background_executor().timer(std::time::Duration::from_secs(2)).await;
        let registry=cx.update(|cx|cx.global::<RecognitionWindows>().0.clone());
        let (handle,view)={let registry=registry.borrow();let (handle,view)=&registry.windows[0];(*handle,view.upgrade().ok_or_else(||anyhow::anyhow!("Native result closed"))?)};
        let text=view.read_with(cx,|view,_|view.output.as_ref().map(|o|o.text.clone())).ok_or_else(||anyhow::anyhow!("Native result did not complete"))?;
        anyhow::ensure!(text.contains("VANE") && text.contains("123"),"Native result text did not match fixture");
        handle.update(cx,|_,window,cx| {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
            view.update(cx,|view,cx|view.rerun(RecognitionMode::Qr,cx));
            window.activate_window();
        })?;
        let actual=cx.update(|cx|cx.read_from_clipboard_async()).await?.and_then(|item|item.text());
        anyhow::ensure!(actual.as_deref()==Some(text.as_str()),"Native clipboard text round-trip failed");
        cx.background_executor().timer(std::time::Duration::from_millis(300)).await;
        anyhow::ensure!(view.read_with(cx,|view,_|view.mode==RecognitionMode::Qr && view.output.as_ref().is_some_and(|o|o.mode==RecognitionMode::Qr)),"Native mode rerun failed");
        for (name, preference) in [("light", vane_core::theme::ThemePreference::Light), ("dark", vane_core::theme::ThemePreference::Dark), ("system", vane_core::theme::ThemePreference::System)] {
            cx.update(|cx| cx.set_global(crate::appearance::LiveTheme(preference)));
            handle.update(cx, |_, window, _| crate::native::show(window))?;
            cx.background_executor().timer(std::time::Duration::from_millis(200)).await;
            let (capture, scale, system) = handle.update(cx, |_, window, _| {
                crate::editor_native::capture_client(window).map(|capture| (capture, window.scale_factor(), window.appearance()))
            })??;
            let dark = preference == vane_core::theme::ThemePreference::Dark || preference == vane_core::theme::ThemePreference::System && matches!(system, gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark);
            let expected = if dark { [16,18,20] } else { [255,255,255] };
            let start = capture.width as usize * (80. * scale).floor() as usize;
            let pixels = capture.width as usize * (120. * scale).floor() as usize;
            crate::output::save(&capture, std::path::Path::new(&format!("target/implementation-evidence/result-theme-{name}.png")))?;
            anyhow::ensure!(capture.rgba.as_chunks::<4>().0.iter().skip(start).take(pixels).filter(|p| p[..3].iter().zip(expected).all(|(a,b)| a.abs_diff(b) <= 2)).count() > pixels / 2, "Native result {name} reading surface did not follow the shared preference");
            eprintln!("Native result theme {name} passed; actual system {system:?}");
        }
        handle.update(cx,|_,window,cx| {view.update(cx,|view,_|view.close());window.remove_window();})?;
        eprintln!("Native independent result rendered, Windows OCR completed, clipboard round-trip and mode rerun passed");
        Ok(())
    })
}
impl ResultWindow {
    fn new(input_request: u64, input: Input, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (raster, mode, background, locale) = input;
        let weak = cx.entity().downgrade();
        let focus = cx.focus_handle();
        let source_editor = cx.new(|cx| EditorState::new(window, cx).language("markdown"));
        ensure_settings_revision(cx);
        cx.observe_global::<crate::appearance::LiveTheme>(|_, cx| cx.notify())
            .detach();
        cx.observe_global::<RecognitionSettingsChanged>(|view, cx| {
            view.refresh_cache(cx);
            cx.notify();
        })
        .detach();
        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();
        window.focus(&focus, cx);
        window.on_window_should_close(cx, move |_, cx| {
            if let Some(view) = weak.upgrade() {
                invalidate_window_input(&view, cx);
                view.update(cx, |view, _| view.close());
            }
            true
        });
        let catalog = Catalog::global();
        let settings = configured_settings(cx);
        let preset_choices = preset_choices_from(&settings, catalog, locale);
        let profiles = load_profiles(cx);
        let mut view = Self {
            input_request,
            manager: OcrManager::new(),
            background,
            locale,
            catalog,
            pinned: false,
            mode,
            focus,
            output: None,
            error: None,
            pending: false,
            merge_lines: false,
            copied: false,
            detected_type: None,
            profile_override: None,
            remote_model: false,
            local_model_has_key: false,
            source_view: false,
            source_editor,
            question: cx.new(|cx| gpui_kit::component::input::TextareaState::new(window, cx)),
            reset_question: false,
            output_revision: 0,
            synced_source: None,
            skip_qr_once: false,
            preset_choices,
            profiles,
        };
        match view.manager.start(raster, mode) {
            Ok(request) => view.submit(request, cx),
            Err(error) => view.error = Some(error),
        }
        view
    }
    fn refresh_cache(&mut self, cx: &App) {
        let settings = configured_settings(cx);
        self.preset_choices = preset_choices_from(&settings, self.catalog, self.locale);
        self.profiles = load_profiles(cx);
    }
    fn resolve_continue_ai_mode(
        &self,
        cx: &App,
    ) -> Result<RecognitionMode, ContinueAiUnconfigured> {
        use vane_core::{
            config::SettingsDatabase,
            llm::service::{ModelService, TaskSlot},
        };
        let Some(path) = cx.try_global::<RecognitionDataDirectory>() else {
            return Err(ContinueAiUnconfigured);
        };
        let Ok(database) = SettingsDatabase::open(&path.0) else {
            return Err(ContinueAiUnconfigured);
        };
        let Ok(credentials) = WindowsCredentials::new(&path.0) else {
            return Err(ContinueAiUnconfigured);
        };
        let service = ModelService::new(&database, &credentials);
        let resolved = if let Some(profile) = &self.profile_override {
            service.resolve_profile(profile, None)
        } else {
            service.resolve(TaskSlot::Recognition)
        };
        match resolved {
            Ok(_) => Ok(RecognitionMode::Auto),
            Err(vane_core::llm::LlmError::Unconfigured) => Err(ContinueAiUnconfigured),
            Err(_) => Ok(RecognitionMode::Auto),
        }
    }
    fn continue_ai_from_qr(&mut self, cx: &mut Context<Self>) {
        match self.resolve_continue_ai_mode(cx) {
            Ok(mode) => {
                self.skip_qr_once = true;
                self.rerun(mode, cx);
            }
            Err(error) => {
                self.error = Some(error.into());
                cx.notify();
            }
        }
    }
    fn source_language(&self, source: &str) -> String {
        if self.detected_type == Some(vane_core::recognition::RecognizedType::Code)
            || self.mode == RecognitionMode::Preset(vane_core::recognition::RecognizedType::Code)
        {
            vane_core::recognition::detect_code_language(source)
                .unwrap_or("text")
                .to_owned()
        } else if self.detected_type == Some(vane_core::recognition::RecognizedType::Formula)
            || self.mode == RecognitionMode::Preset(vane_core::recognition::RecognizedType::Formula)
        {
            "latex".to_owned()
        } else {
            "markdown".to_owned()
        }
    }
    fn text(&self, key: &'static str) -> String {
        self.catalog.text(self.locale, key).into()
    }
    fn close(&mut self) {
        self.manager.close();
        self.output = None;
        self.error = None;
        self.pending = false;
        self.synced_source = None;
    }
    fn replace(&mut self, input_request: u64, input: Input, cx: &mut Context<Self>) {
        let (raster, mode, background, locale) = input;
        self.input_request = input_request;
        self.background = background;
        self.locale = locale;
        self.mode = mode;
        self.merge_lines = false;
        self.skip_qr_once = false;
        self.reset_question = true;
        self.refresh_cache(cx);
        match self.manager.start(raster, mode) {
            Ok(request) => self.submit(request, cx),
            Err(error) => {
                self.error = Some(error);
                cx.notify();
            }
        }
    }
    fn rerun(&mut self, mode: RecognitionMode, cx: &mut Context<Self>) {
        invalidate_window_input(&cx.entity(), cx);
        remember_mode(mode, cx);
        self.mode = mode;
        self.refresh_cache(cx);
        match self.manager.rerun(mode) {
            Ok(request) => self.submit(request, cx),
            Err(error) => {
                self.error = Some(error);
                cx.notify();
            }
        }
    }
    fn select_model(&mut self, profile: Option<String>, cx: &mut Context<Self>) {
        self.profile_override = profile;
        // A deliberate model selection must bypass the local QR shortcut.
        self.skip_qr_once = true;
        let mode = if self.mode == RecognitionMode::Qr {
            RecognitionMode::Auto
        } else {
            self.mode
        };
        self.rerun(mode, cx);
    }
    fn submit(&mut self, request: RecognitionRequest, cx: &mut Context<Self>) {
        let skip_qr = std::mem::take(&mut self.skip_qr_once);
        self.pending = true;
        self.output = None;
        self.output_revision = self.output_revision.wrapping_add(1);
        self.synced_source = None;
        self.error = None;
        self.copied = false;
        self.detected_type = None;
        if matches!(
            request.mode(),
            RecognitionMode::Auto | RecognitionMode::Preset(_) | RecognitionMode::Custom(_)
        ) {
            self.submit_auto(request, skip_qr, cx);
            return;
        }
        let id = request.id();
        let input_request = self.input_request;
        let receiver = self.background.dispatch(request.run(active_text_engine()));
        #[cfg(test)]
        {
            // GPUI's deterministic scheduler forbids a real Tokio worker waking its local task.
            // Core tests exercise async races; UI tests wait at this external executor boundary.
            if let Ok(result) = receiver.recv_blocking() {
                self.accept(input_request, id, result, cx);
            }
        }
        #[cfg(not(test))]
        cx.spawn(async move |this, cx| {
            if let Ok(result) = receiver.recv().await {
                let _ = this.update(cx, |view, cx| {
                    view.accept(input_request, id, result, cx);
                });
            }
        })
        .detach();
        cx.notify();
    }
    fn submit_auto(&mut self, request: RecognitionRequest, skip_qr: bool, cx: &mut Context<Self>) {
        use vane_core::{
            config::SettingsDatabase,
            llm::{
                LlmError,
                service::{ModelService, TaskSlot},
            },
        };
        let mode = request.mode();
        let offline_label = self.text("offline_ocr_fallback");
        let resolved = (|| -> anyhow::Result<_> {
            let Some(path) = cx.try_global::<RecognitionDataDirectory>() else {
                return Ok((Ok(None), Default::default(), None));
            };
            let database = SettingsDatabase::open(&path.0)?;
            let settings = database.load_application()?.recognition;
            let prompt = match mode {
                RecognitionMode::Preset(kind) => {
                    let mut prompt = settings.prompt(kind).to_owned();
                    if kind == vane_core::recognition::RecognizedType::Question {
                        let question = self.question.read(cx).value();
                        if !self.reset_question && !question.trim().is_empty() {
                            prompt.push_str("\nUser question: ");
                            prompt.push_str(&question);
                        }
                    }
                    Some(prompt)
                }
                RecognitionMode::Custom(id) => Some(
                    settings
                        .custom
                        .iter()
                        .find(|p| p.id == id)
                        .ok_or_else(|| anyhow::anyhow!("Preset no longer exists"))?
                        .prompt
                        .clone(),
                ),
                _ => None,
            };
            let model = WindowsCredentials::new(&path.0)
                .map_err(|_| LlmError::CredentialUnreadable)
                .and_then(|credentials| {
                    let slot = if matches!(
                        mode,
                        RecognitionMode::Preset(vane_core::recognition::RecognizedType::Question)
                            | RecognitionMode::Custom(_)
                    ) {
                        TaskSlot::Question
                    } else {
                        TaskSlot::Recognition
                    };
                    let service = ModelService::new(&database, &credentials);
                    let resolved = if let Some(profile) = &self.profile_override {
                        service.resolve_profile(profile, None)
                    } else {
                        service.resolve(slot)
                    };
                    match resolved {
                        Ok(model) => Ok(Some(model)),
                        Err(LlmError::Unconfigured) => Ok(None),
                        Err(error) => Err(error),
                    }
                });
            Ok((model, settings.image, prompt))
        })();
        let (model, image_options, prompt) = match resolved {
            Ok(value) => value,
            Err(error) => {
                self.pending = false;
                self.error = Some(error);
                cx.notify();
                return;
            }
        };
        let id = request.id();
        let input_request = self.input_request;
        self.remote_model = model
            .as_ref()
            .ok()
            .and_then(|m| m.as_ref())
            .is_some_and(|m| !m.is_local);
        self.local_model_has_key = model
            .as_ref()
            .ok()
            .and_then(|m| m.as_ref())
            .is_some_and(|m| m.is_local && m.has_key);
        let (send, receive) = async_channel::unbounded();
        let _completion = self.background.dispatch(async move {
            let started = std::time::Instant::now();
            let result = async {
                let raster = request.with_image(|image| {
                    Ok(Raster {
                        width: image.width,
                        height: image.height,
                        rgba: image.rgba.clone(),
                    })
                })?;
                let cancel = request.cancellation().clone();
                let auto_model = model
                    .as_ref()
                    .map(|model| {
                        model
                            .as_ref()
                            .map(|model| vane_core::recognition::AutoModel {
                                provider: model.provider.as_ref(),
                                model: &model.model,
                                temperature: model.temperature,
                                image: image_options,
                            })
                    })
                    .map_err(Clone::clone);
                let output = if mode == RecognitionMode::Auto {
                    if skip_qr {
                        vane_core::recognition::run_auto_classify(
                            &raster,
                            crate::windows_ocr::active_text_engine(),
                            auto_model,
                            cancel.clone(),
                            &mut |chunk| {
                                let _ = send.try_send(AutoEvent::Delta(chunk.into()));
                            },
                        )
                        .await?
                    } else {
                        vane_core::recognition::run_auto(
                            &raster,
                            crate::windows_ocr::active_text_engine(),
                            auto_model,
                            cancel.clone(),
                            &mut |chunk| {
                                let _ = send.try_send(AutoEvent::Delta(chunk.into()));
                            },
                        )
                        .await?
                    }
                } else {
                    let model = auto_model?.ok_or(LlmError::Unconfigured)?;
                    let text = vane_core::recognition::run_preset(
                        &raster,
                        model,
                        prompt.as_deref().unwrap_or_default(),
                        cancel,
                        &mut |chunk| {
                            let _ = send.try_send(AutoEvent::Delta(chunk.into()));
                        },
                    )
                    .await?;
                    let kind = match mode {
                        RecognitionMode::Preset(kind) => Some(kind),
                        _ => None,
                    };
                    vane_core::recognition::AutoResult::Model { kind, text }
                };
                let produced_by_model =
                    matches!(&output, vane_core::recognition::AutoResult::Model { .. });
                let requested_mode = mode;
                let (text, qr, engine, mode, kind) = match output {
                    vane_core::recognition::AutoResult::Qr(qr) => (
                        qr.iter()
                            .map(|q| q.text.as_str())
                            .collect::<Vec<_>>()
                            .join("\n\n"),
                        qr,
                        "rqrr · dual grayscale".to_owned(),
                        RecognitionMode::Qr,
                        None,
                    ),
                    vane_core::recognition::AutoResult::Offline(result) => (
                        result.text,
                        Vec::new(),
                        format!("{offline_label} · {}", result.language),
                        RecognitionMode::Text,
                        None,
                    ),
                    vane_core::recognition::AutoResult::Model { kind, text } => (
                        text,
                        Vec::new(),
                        format!(
                            "AI · {}",
                            model
                                .as_ref()
                                .ok()
                                .and_then(|m| m.as_ref())
                                .map(|m| m.model.as_str())
                                .unwrap_or_default()
                        ),
                        requested_mode,
                        kind,
                    ),
                };
                Ok((
                    RecognitionOutput {
                        text,
                        qr,
                        engine,
                        mode,
                        produced_by_model,
                        elapsed: started.elapsed(),
                    },
                    kind,
                ))
            }
            .await;
            let _ = send.send(AutoEvent::Finished(result)).await;
        });
        #[cfg(test)]
        while let Ok(event) = receive.recv_blocking() {
            if self.accept_auto(input_request, id, event, cx) {
                break;
            }
        }
        #[cfg(not(test))]
        cx.spawn(async move |this, cx| {
            while let Ok(event) = receive.recv().await {
                let finished = this
                    .update(cx, |view, cx| {
                        view.accept_auto(input_request, id, event, cx)
                    })
                    .unwrap_or(true);
                if finished {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }
    fn accept_auto(
        &mut self,
        input_request: u64,
        id: u64,
        event: AutoEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.input_request != input_request || !self.manager.is_current(id) {
            return true;
        }
        match event {
            AutoEvent::Delta(delta) => {
                let output = self.output.get_or_insert_with(|| RecognitionOutput {
                    text: String::new(),
                    qr: Vec::new(),
                    engine: "AI".into(),
                    mode: self.mode,
                    produced_by_model: true,
                    elapsed: Default::default(),
                });
                output.text.push_str(&delta);
                self.output_revision = self.output_revision.wrapping_add(1);
                cx.notify();
                false
            }
            AutoEvent::Finished(result) => {
                self.pending = false;
                match result {
                    Ok((output, kind)) => {
                        self.output = Some(output);
                        self.output_revision = self.output_revision.wrapping_add(1);
                        self.detected_type = kind;
                    }
                    Err(error) => self.error = Some(error),
                }
                cx.notify();
                true
            }
        }
    }
    fn accept(
        &mut self,
        input_request: u64,
        id: u64,
        result: anyhow::Result<RecognitionOutput>,
        cx: &mut Context<Self>,
    ) {
        if self.input_request != input_request || !self.manager.is_current(id) {
            return;
        }
        self.pending = false;
        match result {
            Ok(output) => {
                self.output = Some(output);
                self.output_revision = self.output_revision.wrapping_add(1);
            }
            Err(error) => self.error = Some(error),
        }
        cx.notify();
    }
    fn display_text(&self) -> String {
        self.output.as_ref().map_or_else(String::new, |o| {
            if o.mode == RecognitionMode::Text {
                postprocess_text(&o.text, self.merge_lines)
            } else {
                o.text.clone()
            }
        })
    }
    fn error_message(&self, error: &anyhow::Error) -> String {
        if error.is::<crate::windows_ocr::MissingOcrLanguages>() {
            self.text("ocr_missing_languages")
        } else if error.is::<ContinueAiUnconfigured>() {
            self.text("continue_ai_unconfigured")
        } else if let Some(error) = error.downcast_ref::<vane_core::llm::LlmError>() {
            model_error_message(error, self.locale)
        } else {
            self.text("recognition_failed")
        }
    }
}
impl Drop for ResultWindow {
    fn drop(&mut self) {
        self.close();
    }
}
impl Render for ResultWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.reset_question) {
            self.question
                .update(cx, |input, cx| input.set_value("", window, cx));
        }
        let copied_view = cx.entity().downgrade();
        let p = crate::appearance::palette(window, cx);
        let text_label = self.text("extract_text");
        let qr_label = self.text("decode_qr");
        let auto_label = self.text("recognition_auto");
        let header_label = match self.mode {
            RecognitionMode::Text => text_label.clone(),
            RecognitionMode::Qr => qr_label.clone(),
            RecognitionMode::Auto => auto_label.clone(),
            RecognitionMode::Preset(_) | RecognitionMode::Custom(_) => self
                .preset_choices
                .iter()
                .find(|(_, mode)| *mode == self.mode)
                .map(|(label, _)| label.clone())
                .unwrap_or_else(|| auto_label.clone()),
        };
        let engine = self
            .output
            .as_ref()
            .map(|o| format!("{} · {} ms", o.engine, o.elapsed.as_millis()));
        let pin = Toggle::new("pin-result")
            .label(self.text(if self.pinned { "pinned" } else { "pin" }))
            .checked(self.pinned)
            .on_click(cx.listener(|view, checked, _, cx| {
                view.pinned = *checked;
                if cx.has_global::<InputIntent>() {
                    let target = reusable_window(cx, Some((&cx.entity(), view.pinned)));
                    cx.global_mut::<InputIntent>().target =
                        target.map(|(_, view)| view.downgrade());
                }
                cx.notify();
            }));
        let choices = self.preset_choices.clone();
        let profiles = self.profiles.clone();
        let show_model_menu = !matches!(self.mode, RecognitionMode::Text | RecognitionMode::Qr);
        let show_source_toggle = self.output.as_ref().is_some_and(|o| o.produced_by_model);
        let profile_label = self
            .profile_override
            .as_ref()
            .and_then(|id| profiles.iter().find(|(pid, _)| pid == id))
            .map(|(_, name)| name.clone())
            .unwrap_or_else(|| self.text("default_model"));
        let profile_view = cx.weak_entity();
        let default_label = self.text("default_model");
        let model_menu = DropdownButton::new("result-model")
            .button(pill("result-model-label", profile_label, false, p, cx))
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                let view = profile_view.clone();
                let mut menu = menu.item(
                    gpui_kit::component::menu::PopupMenuItem::new(default_label.clone()).on_click(
                        move |_, _, cx| {
                            let _ = view.update(cx, |view, cx| {
                                view.select_model(None, cx);
                            });
                        },
                    ),
                );
                for (id, name) in &profiles {
                    let view = profile_view.clone();
                    let id = id.clone();
                    menu = menu.item(
                        gpui_kit::component::menu::PopupMenuItem::new(name.clone()).on_click(
                            move |_, _, cx| {
                                let id = id.clone();
                                let _ = view.update(cx, |view, cx| {
                                    view.select_model(Some(id), cx);
                                });
                            },
                        ),
                    );
                }
                menu
            });
        let choice_view = cx.weak_entity();
        let mode = DropdownButton::new("result-mode")
            .button(pill("mode", header_label, false, p, cx))
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                let mut menu = menu
                    .menu(auto_label.clone(), Box::new(AutoRecognize))
                    .menu(text_label.clone(), Box::new(ExtractText))
                    .menu(qr_label.clone(), Box::new(DecodeQr));
                for (label, mode) in &choices {
                    let view = choice_view.clone();
                    let mode = *mode;
                    menu = menu.item(
                        gpui_kit::component::menu::PopupMenuItem::new(label.clone()).on_click(
                            move |_, _, cx| {
                                let _ = view.update(cx, |view, cx| view.rerun(mode, cx));
                            },
                        ),
                    );
                }
                menu
            });
        let showing_source =
            self.source_view && self.output.as_ref().is_some_and(|o| o.produced_by_model);
        let mut reading = div()
            .id("recognition-reading")
            .flex_1()
            .min_h_0()
            .when(showing_source, |v| v.flex().flex_col())
            .when(!showing_source, |v| v.overflow_y_scroll())
            .p_8()
            .bg(rgb(p.canvas))
            .text_color(rgb(p.ink));
        if self.pending {
            reading = reading.child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(Spinner::new())
                    .child(self.text("recognizing")),
            );
        }
        if let Some(error) = &self.error {
            let message = self.error_message(error);
            reading = reading.child(
                div()
                    .rounded(px(16.))
                    .p_4()
                    .bg(rgb(p.peach))
                    .text_color(rgb(p.peach_ink))
                    .child(message),
            );
        }
        if let Some(output) = &self.output {
            if output.text.is_empty() {
                reading = reading.child(self.text(if output.mode == RecognitionMode::Qr {
                    "no_qr"
                } else {
                    "no_text"
                }));
            }
            if self.source_view && output.produced_by_model {
                let source = output.text.clone();
                let language = self.source_language(&source);
                let sync_key = (self.output_revision, language.clone());
                if self.synced_source.as_ref() != Some(&sync_key) {
                    if self.source_editor.read(cx).language_name().as_str() != language {
                        self.source_editor =
                            cx.new(|cx| EditorState::new(window, cx).language(language));
                    }
                    self.source_editor
                        .update(cx, |editor, cx| editor.set_value(source, window, cx));
                    self.synced_source = Some(sync_key);
                }
                reading = reading.child(
                    SourceEditor::new(&self.source_editor)
                        .readonly(true)
                        .flex_1()
                        .min_h(px(160.)),
                );
            } else if output.produced_by_model {
                use vane_core::recognition::RecognizedType;
                let code = self.detected_type == Some(RecognizedType::Code)
                    || self.mode == RecognitionMode::Preset(RecognizedType::Code);
                let stage = match self.detected_type {
                    Some(RecognizedType::Table) => p.sage,
                    Some(RecognizedType::Formula) => p.ice,
                    Some(RecognizedType::Code) => vane_core::theme::CODE_STAGE_BG,
                    _ if code => vane_core::theme::CODE_STAGE_BG,
                    _ => p.surface,
                };
                reading = reading.child(
                    div()
                        .p_4()
                        .rounded(px(24.))
                        .bg(rgb(stage))
                        .text_color(rgb(if code {
                            vane_core::theme::CODE_STAGE_INK
                        } else {
                            p.ink
                        }))
                        .when(code, |v| v.font_family(cx.theme().mono_font_family.clone()))
                        .child(
                            div()
                                .p_4()
                                .rounded(px(16.))
                                .when(self.detected_type == Some(RecognizedType::Table), |v| {
                                    v.bg(rgb(p.canvas))
                                })
                                .child(if code {
                                    let mut code_block = gpui::StyleRefinement::default()
                                        .bg(rgb(0x1f2329))
                                        .text_color(rgb(vane_core::theme::CODE_STAGE_INK));
                                    code_block.corner_radii.top_left = Some(px(12.).into());
                                    code_block.corner_radii.top_right = Some(px(12.).into());
                                    code_block.corner_radii.bottom_left = Some(px(12.).into());
                                    code_block.corner_radii.bottom_right = Some(px(12.).into());
                                    let style = gpui_kit::base::TextViewStyle::default()
                                        .with_foreground(
                                            rgb(vane_core::theme::CODE_STAGE_INK).into(),
                                        )
                                        .with_muted_foreground(rgb(0x9aa2ac).into())
                                        .with_code_background(rgb(0x1f2329).into())
                                        .with_border(rgb(0x2d323b).into())
                                        .with_code_block(code_block)
                                        .with_dark(true);
                                    gpui_kit::base::TextView::markdown(
                                        "recognized-ai",
                                        output.text.clone(),
                                    )
                                    .style(style)
                                    .code_block_highlighter(dark_code_highlights)
                                    .selectable(true)
                                    .into_any_element()
                                } else {
                                    TextView::markdown("recognized-ai", output.text.clone())
                                        .selectable(true)
                                        .on_link_click(|_, _, _, _| {})
                                        .into_any_element()
                                }),
                        ),
                );
            } else if output.mode == RecognitionMode::Text {
                let mut escaped = String::new();
                for ch in self.display_text().chars() {
                    if ch == '\n' {
                        escaped.push_str("  \n");
                        continue;
                    }
                    if "\\`*_{}[]<>()#+-.!|".contains(ch) {
                        escaped.push('\\');
                    }
                    escaped.push(ch);
                }
                reading = reading.child(
                    TextView::markdown("recognized-text", escaped)
                        .selectable(true)
                        .on_link_click(|_, _, _, _| {}),
                );
            } else {
                for (index, qr) in output.qr.iter().enumerate() {
                    let text = qr.text.clone();
                    let link = safe_web_url(&text);
                    let mut row = div()
                        .mb_4()
                        .rounded(px(16.))
                        .border_1()
                        .border_color(rgb(p.border))
                        .p_4()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(text.clone());
                    let mut actions = div().flex().items_center().gap_2().child(
                        Clipboard::new(("qr-copy", index))
                            .label(self.text("copy"))
                            .value(text),
                    );
                    if let Some(link) = link {
                        actions = actions.child(
                            pill("open-link", self.text("open_web"), false, p, cx).on_click(
                                move |_, _, cx| {
                                    if let Some(url) = safe_web_url(&link) {
                                        cx.open_url(&url);
                                    }
                                },
                            ),
                        );
                    }
                    row = row.child(actions);
                    reading = reading.child(row);
                }
                if !output.qr.is_empty() {
                    reading = reading.child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                pill("continue-ai", self.text("continue_ai"), false, p, cx)
                                    .on_click(cx.listener(|v, _, _, cx| v.continue_ai_from_qr(cx))),
                            )
                            .child(
                                pill("continue-ocr", self.text("continue_ocr"), false, p, cx)
                                    .on_click(cx.listener(|v, _, _, cx| {
                                        v.rerun(RecognitionMode::Text, cx)
                                    })),
                            ),
                    );
                }
            }
        }
        let copy_text = self.display_text();
        let table_tsv = (self.detected_type == Some(vane_core::recognition::RecognizedType::Table))
            .then(|| vane_core::recognition::markdown_table_to_tsv(&copy_text))
            .flatten();
        let formula = (self.detected_type == Some(vane_core::recognition::RecognizedType::Formula))
            .then(|| vane_core::recognition::extract_formula_body(&copy_text))
            .flatten();
        div()
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(p.canvas))
            .text_color(rgb(p.ink))
            .on_action(cx.listener(|v, _: &ExtractText, _, cx| v.rerun(RecognitionMode::Text, cx)))
            .on_action(cx.listener(|v, _: &DecodeQr, _, cx| v.rerun(RecognitionMode::Qr, cx)))
            .on_action(
                cx.listener(|v, _: &AutoRecognize, _, cx| v.rerun(RecognitionMode::Auto, cx)),
            )
            .child(
                div()
                    .h(px(56.))
                    .px_6()
                    .border_b_1()
                    .border_color(rgb(p.border))
                    .flex()
                    .items_center()
                    .gap_3()
                    .child({
                        let is_model_output = show_source_toggle;
                        let is_remote = is_model_output && self.remote_model;
                        let badge_bg = if is_remote { p.peach } else { p.sage };
                        let badge_fg = if is_remote { p.peach_ink } else { p.sage_ink };
                        let badge_text = if let Some(kind) = self.detected_type {
                            let name = recognized_type_label(self.catalog, self.locale, kind);
                            if is_model_output {
                                let scope = self.text(if self.remote_model {
                                    "remote_badge_tag"
                                } else {
                                    "local_badge_tag"
                                });
                                format!("{name} · {scope}")
                            } else {
                                name
                            }
                        } else if is_model_output {
                            self.text(if self.remote_model {
                                "recognition_ai"
                            } else if self.local_model_has_key {
                                "local_keyed"
                            } else {
                                "local_keyless"
                            })
                        } else {
                            self.text("offline")
                        };
                        div()
                            .px_3()
                            .py_1()
                            .rounded_full()
                            .bg(rgb(badge_bg))
                            .text_color(rgb(badge_fg))
                            .text_sm()
                            .child(badge_text)
                    })
                    .when_some(engine, |v, label| {
                        v.child(div().text_xs().text_color(rgb(p.muted)).child(label))
                    })
                    .child(div().flex_1())
                    .when(show_source_toggle, |v| {
                        v.child(
                            pill(
                                "source-toggle",
                                self.text(if self.source_view {
                                    "preview"
                                } else {
                                    "source"
                                }),
                                false,
                                p,
                                cx,
                            )
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.source_view = !v.source_view;
                                cx.notify();
                            })),
                        )
                    })
                    .child(mode)
                    .when(show_model_menu, |v| v.child(model_menu))
                    .child(pin),
            )
            .when(self.mode == RecognitionMode::Preset(vane_core::recognition::RecognizedType::Question), |v| {
                v.child(div().px_6().py_2().child(self.text("image_question"))
                    .child(gpui_kit::component::input::Textarea::new(&self.question).h(px(72.)))
                    .child(pill("ask-image", self.text("ask_image"), false, p, cx)
                        .on_click(cx.listener(|v, _, _, cx| v.rerun(v.mode, cx)))))
            })
            .child(reading)
            .child(
                div()
                    .h(px(56.))
                    .px_6()
                    .border_t_1()
                    .border_color(rgb(p.border))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_sm().text_color(rgb(p.muted)).child(self.text(
                        if self.copied {
                            "copied"
                        } else {
                            "result_private"
                        },
                    )))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .when(self.mode == RecognitionMode::Text, |v| {
                                v.child(
                                    Toggle::new("merge-lines")
                                        .label(self.text("merge_lines"))
                                        .checked(self.merge_lines)
                                        .on_click(cx.listener(|v, b, _, cx| {
                                            v.merge_lines = *b;
                                            cx.notify();
                                        })),
                                )
                            })
                            .when(!copy_text.is_empty(), |v| {
                                let text = copy_text.clone();
                                let label = self.text(if show_source_toggle { "copy_markdown" } else { "copy_result" });
                                let primary = pill("copy-result", label, true, p, cx)
                                    .on_click(move |_, _, cx| {
                                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
                                        if let Some(view) = copied_view.upgrade() {
                                            view.update(cx, |v, cx| { v.copied = true; cx.notify(); });
                                        }
                                    });
                                let mut formats = Vec::new();
                                if let Some(table) = &table_tsv {
                                    formats.push((self.text("copy_table_tsv"), table.clone()));
                                }
                                if let Some(formula) = &formula {
                                    formats.push((self.text("copy_formula_inline"), format!("${formula}$")));
                                    formats.push((self.text("copy_formula_display"), format!("$${formula}$$")));
                                }
                                if formats.is_empty() {
                                    v.child(primary)
                                } else {
                                    let menu_copied = cx.weak_entity();
                                    v.child(
                                        DropdownButton::new("copy-formats")
                                            .button(primary)
                                            .dropdown_menu_with_anchor(Anchor::BottomRight, move |mut menu, _, _| {
                                                for (label, text) in &formats {
                                                    let text = text.clone();
                                                    let copied = menu_copied.clone();
                                                    menu = menu.item(
                                                        gpui_kit::component::menu::PopupMenuItem::new(label.clone())
                                                            .on_click(move |_, _, cx| {
                                                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
                                                                if let Some(view) = copied.upgrade() {
                                                                    view.update(cx, |v, cx| { v.copied = true; cx.notify(); });
                                                                }
                                                            }),
                                                    );
                                                }
                                                menu
                                            }),
                                    )
                                }
                            }),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[gpui::test]
    fn review_copy_preserves_ai_source_indentation(cx: &mut gpui::TestAppContext) {
        let (view, _) = pending_recognition(cx);
        let source = "def hello():\n    if True:\n        print('hello')\n\n  - nested item\n";
        view.update(cx, |view, _| {
            for mode in [
                RecognitionMode::Auto,
                RecognitionMode::Preset(vane_core::recognition::RecognizedType::Code),
                RecognitionMode::Custom(1),
            ] {
                view.output = Some(RecognitionOutput {
                    text: source.into(),
                    qr: vec![],
                    engine: "test".into(),
                    mode,
                    produced_by_model: false,
                    elapsed: std::time::Duration::ZERO,
                });
                assert_eq!(view.display_text(), source);
            }
        });
    }
    use gpui_kit::test::TestWindowExt;
    use std::future::Future;
    #[gpui::test]
    fn pr13_race_new_acquisition_cancels_old_recognition(cx: &mut gpui::TestAppContext) {
        let (view, old) = pending_recognition(cx);
        let cache = cx.read(|cx| view.read(cx).manager.image_weak().unwrap());
        cx.update(begin_input);
        assert!(
            old.cancellation().is_cancelled(),
            "old recognition still runs while B decodes"
        );
        assert!(!cx.read(|cx| view.read(cx).manager.is_current(old.id())));
        view.update(cx, |view, _| {
            let rerun = view.manager.rerun(RecognitionMode::Qr).unwrap();
            assert!(view.manager.is_current(rerun.id()));
            assert!(
                std::sync::Weak::ptr_eq(&cache, &view.manager.image_weak().unwrap()),
                "cancelling acquisition released the image needed for a mode rerun"
            );
        });
    }
    #[gpui::test]
    fn pr13_race_new_input_preserves_pinned_windows_recognition(cx: &mut gpui::TestAppContext) {
        let (view, old) = pending_recognition(cx);
        let input = cx.read(|cx| view.read(cx).input_request);
        let (handle, _) = window(cx, 0);
        cx.update(|cx| {
            handle.update(cx, |_, window, cx| {
                window.render_frame(cx);
                window.click("pin-result", cx);
            })
        })
        .unwrap();
        cx.update(begin_input);
        assert!(
            !old.cancellation().is_cancelled(),
            "another input cancelled pinned A"
        );
        view.update(cx, |view, cx| {
            view.accept(
                input,
                old.id(),
                Ok(RecognitionOutput {
                    text: "pinned OCR A".into(),
                    qr: vec![],
                    engine: "controlled worker".into(),
                    mode: RecognitionMode::Text,
                    produced_by_model: false,
                    elapsed: std::time::Duration::ZERO,
                }),
                cx,
            );
            assert_eq!(view.display_text(), "pinned OCR A");
        });
    }
    #[gpui::test]
    fn pin_during_export_keeps_completed_text_and_routes_new_image_separately(
        cx: &mut gpui::TestAppContext,
    ) {
        let (view, old) = pending_recognition(cx);
        view.update(cx, |view, cx| {
            view.accept(
                view.input_request,
                old.id(),
                Ok(RecognitionOutput {
                    text: "completed OCR A".into(),
                    qr: vec![],
                    engine: "controlled worker".into(),
                    mode: RecognitionMode::Text,
                    produced_by_model: false,
                    elapsed: std::time::Duration::ZERO,
                }),
                cx,
            );
            assert_eq!(view.display_text(), "completed OCR A");
        });
        let request = cx.update(begin_input);
        let (handle, _) = window(cx, 0);
        cx.update(|cx| {
            handle.update(cx, |_, window, cx| {
                window.render_frame(cx);
                window.click("pin-result", cx);
            })
        })
        .unwrap();
        finish(
            cx.update(|cx| {
                recognize_input(
                    request,
                    raster(200),
                    RecognitionMode::Qr,
                    view.read(cx).background.clone(),
                    Locale::English,
                    cx,
                )
            }),
            cx,
        )
        .unwrap();
        assert_eq!(cx.windows().len(), 2);
        assert_eq!(
            cx.read(|cx| view.read(cx).display_text()),
            "completed OCR A"
        );
        assert_eq!(cx.read(|cx| latest_input(cx).unwrap().1.rgba[0]), 200);
    }
    #[gpui::test]
    fn pr13_race_old_success_is_discarded_while_new_image_decodes(cx: &mut gpui::TestAppContext) {
        let (view, old) = pending_recognition(cx);
        let input = cx.read(|cx| view.read(cx).input_request);
        cx.update(begin_input);
        view.update(cx, |view, cx| {
            view.accept(
                input,
                old.id(),
                Ok(RecognitionOutput {
                    text: "old OCR A".into(),
                    qr: vec![],
                    engine: "controlled worker".into(),
                    mode: RecognitionMode::Text,
                    produced_by_model: false,
                    elapsed: std::time::Duration::ZERO,
                }),
                cx,
            );
            assert!(
                view.output.is_none(),
                "old OCR A filled the result while B decodes"
            );
        });
    }
    #[gpui::test]
    fn pr13_race_old_error_is_discarded_after_new_acquisition(cx: &mut gpui::TestAppContext) {
        let (view, old) = pending_recognition(cx);
        let input = cx.read(|cx| view.read(cx).input_request);
        cx.update(begin_input);
        view.update(cx, |view, cx| {
            view.accept(
                input,
                old.id(),
                Err(anyhow::anyhow!("old OCR A failed")),
                cx,
            );
            assert!(
                view.error.is_none(),
                "old OCR error filled the result while B decodes"
            );
        });
    }
    #[gpui::test]
    fn pr13_race_result_requires_its_windows_input_identity(cx: &mut gpui::TestAppContext) {
        let (view, current) = pending_recognition(cx);
        view.update(cx, |view, cx| {
            assert!(view.manager.is_current(current.id()));
            view.accept(
                view.input_request + 1,
                current.id(),
                Err(anyhow::anyhow!("another input failed")),
                cx,
            );
            assert!(
                view.error.is_none(),
                "task identity alone accepted another input's response"
            );
        });
    }
    fn pending_recognition(
        cx: &mut gpui::TestAppContext,
    ) -> (gpui::Entity<ResultWindow>, RecognitionRequest) {
        cx.update(gpui_kit::init);
        finish(
            cx.update(|cx| {
                recognize(
                    raster(100),
                    RecognitionMode::Qr,
                    Rc::new(Background::new().unwrap()),
                    Locale::English,
                    cx,
                )
            }),
            cx,
        )
        .unwrap();
        let (_, view) = window(cx, 0);
        let request = view.update(cx, |view, _| {
            view.output = None;
            view.error = None;
            view.pending = true;
            view.manager.rerun(RecognitionMode::Text).unwrap()
        });
        (view, request)
    }
    #[gpui::test]
    fn superseded_window_open_drops_old_input(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_kit::init);
        let background = Rc::new(Background::new().unwrap());
        let pending = cx.update(|cx| {
            recognize(
                raster(10),
                RecognitionMode::Qr,
                background.clone(),
                Locale::English,
                cx,
            )
        });
        let request = cx.update(begin_input);
        finish(pending, cx).unwrap();
        assert!(cx.windows().is_empty());
        finish(
            cx.update(|cx| {
                recognize_input(
                    request,
                    raster(200),
                    RecognitionMode::Qr,
                    background,
                    Locale::English,
                    cx,
                )
            }),
            cx,
        )
        .unwrap();
        assert_eq!(cx.read(|cx| latest_input(cx).unwrap().1.rgba[0]), 200);
    }
    #[gpui::test]
    fn queued_window_open_keeps_only_latest_request(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_kit::init);
        let background = Rc::new(Background::new().unwrap());
        let pending = cx.update(|cx| {
            recognize(
                raster(10),
                RecognitionMode::Qr,
                background.clone(),
                Locale::English,
                cx,
            )
        });
        let replaced = cx.update(|cx| {
            recognize(
                raster(100),
                RecognitionMode::Qr,
                background.clone(),
                Locale::English,
                cx,
            )
        });
        let latest = cx.update(|cx| {
            recognize(
                raster(200),
                RecognitionMode::Qr,
                background,
                Locale::English,
                cx,
            )
        });
        finish(pending, cx).unwrap();
        finish(replaced, cx).unwrap();
        finish(latest, cx).unwrap();
        assert_eq!(cx.windows().len(), 1);
        assert_eq!(cx.read(|cx| latest_input(cx).unwrap().1.rgba[0]), 200);
    }
    #[gpui::test]
    fn independent_results_track_forced_and_system_theme_changes(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_kit::init);
        let background = Rc::new(Background::new().unwrap());
        let (_, cx) = cx.add_window_view(move |w, cx| {
            ResultWindow::new(
                0,
                (
                    raster(255),
                    RecognitionMode::Qr,
                    background,
                    Locale::English,
                ),
                w,
                cx,
            )
        });
        use vane_core::theme::ThemePreference::{Dark, Light, System};
        for preference in [Dark, Light, System, Dark, System, Light] {
            cx.update(|_, cx| cx.set_global(crate::appearance::LiveTheme(preference)));
            cx.run_until_parked();
            cx.update(|w, cx| {
                w.draw(cx).clear(cx);
                let quads = w.painted_quads();
                let dark = preference == Dark
                    || preference == System
                        && matches!(
                            w.appearance(),
                            gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
                        );
                let (canvas, sage, border) = if dark {
                    (0x101214, 0x243228, 0x444a50)
                } else {
                    (0xffffff, 0xe7eee2, 0xe4e4e4)
                };
                assert!(
                    quads
                        .iter()
                        .any(|q| q.background == gpui::solid_background(rgb(canvas)))
                );
                assert!(
                    quads
                        .iter()
                        .any(|q| q.background == gpui::solid_background(rgb(sage)))
                );
                assert!(quads.iter().any(|q| q.border_color == rgb(border).into()));
            });
        }
    }
    fn raster(value: u8) -> Raster {
        Raster {
            width: 80,
            height: 40,
            rgba: vec![value; 80 * 40 * 4],
        }
    }
    fn finish<T: 'static>(task: Task<T>, cx: &gpui::TestAppContext) -> T {
        cx.run_until_parked();
        let mut task = std::pin::pin!(task);
        match task
            .as_mut()
            .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()))
        {
            std::task::Poll::Ready(result) => result,
            std::task::Poll::Pending => panic!("window task remains pending"),
        }
    }
    #[gpui::test]
    fn pr13_new_cancel_file_choice_preserves_result_and_pending_ocr(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_kit::init);
        let root = tempfile::tempdir().unwrap();
        let database = vane_core::config::SettingsDatabase::open(root.path()).unwrap();
        let preferences = database.load().unwrap();
        let settings = vane_core::settings::SettingsService::new(database).unwrap();
        let (tray, events) = crate::desktop::DesktopTray::new(Locale::English).unwrap();
        let services = crate::shell::ShellServices {
            background: Rc::new(Background::new().unwrap()),
            settings,
            preferences,
            tray,
            events,
        };
        let (_, visual) =
            cx.add_window_view(move |window, cx| crate::shell::Shell::new(services, window, cx));
        let shell = visual.update(|window, _| window.window_handle());
        let (view, request) = pending_recognition(cx);
        let input = cx.read(|cx| view.read(cx).input_request);
        view.update(cx, |view, cx| {
            view.accept(
                input,
                request.id(),
                Ok(RecognitionOutput {
                    text: "existing OCR".into(),
                    qr: vec![],
                    engine: "test".into(),
                    mode: RecognitionMode::Text,
                    produced_by_model: false,
                    elapsed: std::time::Duration::ZERO,
                }),
                cx,
            );
        });
        cx.set_global(crate::shell::FileChoice(Some(Ok(None))));
        cx.update(|cx| {
            shell.update(cx, |_, window, cx| {
                use gpui_kit::test::TestWindowExt;
                window.render_frame(cx);
                window.click("open-local-image", cx);
            })
        })
        .unwrap();
        view.update(cx, |view, _| {
            assert_eq!(view.display_text(), "existing OCR")
        });
        let pending = view.update(cx, |view, _| {
            view.pending = true;
            view.manager.rerun(RecognitionMode::Text).unwrap()
        });
        cx.set_global(crate::shell::FileChoice(Some(Ok(None))));
        cx.update(|cx| {
            shell.update(cx, |_, window, cx| {
                use gpui_kit::test::TestWindowExt;
                window.render_frame(cx);
                window.click("open-local-image", cx);
            })
        })
        .unwrap();
        view.update(cx, |view, _| {
            assert!(view.pending);
            assert!(view.manager.is_current(pending.id()));
            assert_eq!(view.input_request, input);
        });
    }
    fn window(
        cx: &gpui::TestAppContext,
        index: usize,
    ) -> (AnyWindowHandle, gpui::Entity<ResultWindow>) {
        cx.read_global::<RecognitionWindows, _>(|registry, _| {
            let registry = registry.0.borrow();
            let (handle, view) = &registry.windows[index];
            (*handle, view.upgrade().unwrap())
        })
    }
    #[gpui::test]
    fn reusable_and_pinned_result_windows_release_their_own_images(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_kit::init);
        let background = Rc::new(Background::new().unwrap());
        finish(
            cx.update(|cx| {
                recognize(
                    raster(255),
                    RecognitionMode::Qr,
                    background.clone(),
                    Locale::English,
                    cx,
                )
            }),
            cx,
        )
        .unwrap();
        let (first, view) = window(cx, 0);
        let weak = cx.read(|cx| view.read(cx).manager.image_weak().unwrap());
        finish(
            cx.update(|cx| {
                recognize(
                    raster(100),
                    RecognitionMode::Qr,
                    background.clone(),
                    Locale::English,
                    cx,
                )
            }),
            cx,
        )
        .unwrap();
        assert_eq!(cx.windows().len(), 1);
        assert!(weak.upgrade().is_none());
        cx.update(|cx| {
            first.update(cx, |_, window, cx| {
                window.render_frame(cx);
                window.click("pin-result", cx);
            })
        })
        .unwrap();
        finish(
            cx.update(|cx| {
                recognize(
                    raster(255),
                    RecognitionMode::Qr,
                    background.clone(),
                    Locale::Chinese,
                    cx,
                )
            }),
            cx,
        )
        .unwrap();
        assert_eq!(cx.windows().len(), 2);
        let (_, second_view) = window(cx, 1);
        let first_cache = cx.read(|cx| view.read(cx).manager.image_weak().unwrap());
        let second_cache = cx.read(|cx| second_view.read(cx).manager.image_weak().unwrap());
        let mut visual = gpui::VisualTestContext::from_window(first, cx);
        assert!(visual.simulate_close());
        drop(visual);
        cx.update(|cx| first.update(cx, |_, w, _| w.remove_window()))
            .unwrap();
        drop(view);
        cx.run_until_parked();
        assert!(first_cache.upgrade().is_none());
        assert!(second_cache.upgrade().is_some());
    }
    #[gpui::test]
    fn mode_change_cancels_running_request_and_keeps_image(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_kit::init);
        finish(
            cx.update(|cx| {
                recognize(
                    raster(255),
                    RecognitionMode::Qr,
                    Rc::new(Background::new().unwrap()),
                    Locale::English,
                    cx,
                )
            }),
            cx,
        )
        .unwrap();
        let (handle, view) = window(cx, 0);
        let cache = cx.read(|cx| view.read(cx).manager.image_weak().unwrap());
        let mut visual = gpui::VisualTestContext::from_window(handle, cx);
        visual.dispatch_action(ExtractText);
        drop(visual);
        cx.run_until_parked();
        assert_eq!(cx.read(|cx| view.read(cx).mode), RecognitionMode::Text);
        assert!(std::sync::Weak::ptr_eq(
            &cache,
            &cx.read(|cx| view.read(cx).manager.image_weak().unwrap())
        ));
    }
    #[gpui::test]
    fn missing_language_context_keeps_localized_help(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_kit::init);
        finish(
            cx.update(|cx| {
                recognize(
                    raster(255),
                    RecognitionMode::Qr,
                    Rc::new(Background::new().unwrap()),
                    Locale::English,
                    cx,
                )
            }),
            cx,
        )
        .unwrap();
        let (_, view) = window(cx, 0);
        view.update(cx, |v, _| {
            let error = anyhow::Error::new(crate::windows_ocr::MissingOcrLanguages)
                .context("Request wrapper");
            for locale in [Locale::English, Locale::Chinese] {
                v.locale = locale;
                assert_eq!(v.error_message(&error), v.text("ocr_missing_languages"));
                assert_ne!(
                    v.error_message(&anyhow::anyhow!("ocr_missing_languages")),
                    v.text("ocr_missing_languages")
                );
            }
        });
    }
    #[test]
    fn preset_choices_exclude_duplicate_qr_and_disambiguate_text_labels() {
        let catalog = Catalog::global();
        let mut settings = vane_core::recognition::RecognitionSettings::default();
        settings.custom.push(vane_core::recognition::CustomPreset {
            id: 7,
            name: "Custom summary".into(),
            prompt: "Summarize".into(),
        });
        for locale in [Locale::English, Locale::Chinese] {
            let choices = preset_choices_from(&settings, catalog, locale);
            assert!(
                choices.iter().all(|(_, mode)| *mode != RecognitionMode::Qr),
                "preset choices must not duplicate top-level DecodeQr"
            );
            let ai_text_label = choices
                .iter()
                .find(|(_, mode)| {
                    *mode == RecognitionMode::Preset(vane_core::recognition::RecognizedType::Text)
                })
                .map(|(label, _)| label.as_str())
                .expect("AI text preset present");
            assert_ne!(
                ai_text_label,
                catalog.text(locale, "extract_text"),
                "AI text preset must be distinct from offline OCR"
            );
            assert_ne!(
                ai_text_label,
                catalog.text(locale, "editor_recognize_text"),
                "AI text preset must be distinct from editor offline OCR"
            );
            assert!(
                choices.iter().any(|(label, mode)| label == "Custom summary"
                    && *mode == RecognitionMode::Custom(7))
            );
        }
    }
    #[test]
    fn recognized_type_header_labels_are_localized() {
        use vane_core::recognition::RecognizedType as Kind;
        let catalog = Catalog::global();
        for kind in [
            Kind::Text,
            Kind::Table,
            Kind::Formula,
            Kind::Code,
            Kind::List,
            Kind::Qr,
            Kind::Question,
        ] {
            let en = recognized_type_label(catalog, Locale::English, kind);
            let zh = recognized_type_label(catalog, Locale::Chinese, kind);
            assert!(!en.is_empty());
            assert!(!zh.is_empty());
            assert_ne!(en, zh, "expected localized label for {kind:?}");
        }
    }
    #[gpui::test]
    fn continue_ai_from_qr_hints_when_unconfigured_and_routes_to_auto_when_configured(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(gpui_kit::init);
        let root = tempfile::tempdir().unwrap();
        let db = vane_core::config::SettingsDatabase::open(root.path()).unwrap();
        cx.set_global(RecognitionDataDirectory(root.path().to_path_buf()));
        finish(
            cx.update(|cx| {
                recognize(
                    raster(255),
                    RecognitionMode::Qr,
                    Rc::new(Background::new().unwrap()),
                    Locale::English,
                    cx,
                )
            }),
            cx,
        )
        .unwrap();
        let (_, view) = window(cx, 0);
        // Without any configured model, continue_ai surfaces a localized hint and keeps QR mode.
        view.update(cx, |v, cx| {
            v.continue_ai_from_qr(cx);
            assert_eq!(v.mode, RecognitionMode::Qr);
            let err = v.error.as_ref().expect("unconfigured hint error");
            assert_eq!(v.error_message(err), v.text("continue_ai_unconfigured"));
        });
        // Configure a profile and route Recognition to it -> resolves to Auto (not Preset(Text)).
        let profile = vane_core::config::ModelProfile {
            id: "demo-vision".into(),
            name: "Demo".into(),
            protocol: vane_core::config::ModelProtocol::OpenAiCompatible,
            base_url: "http://127.0.0.1:11434/v1".into(),
            default_model: "demo-model".into(),
            timeout_seconds: 30,
            temperature: None,
        };
        db.save_model_profile(&profile).unwrap();
        db.save_model_routes(&vane_core::config::ModelRoutes {
            recognition: Some(vane_core::config::ModelRoute {
                profile_id: profile.id.clone(),
                model_override: None,
            }),
            question: None,
            translation: None,
        })
        .unwrap();
        view.update(cx, |v, cx| {
            assert_eq!(
                v.resolve_continue_ai_mode(cx).unwrap(),
                RecognitionMode::Auto
            );
        });
    }
    #[test]
    fn capture_recognize_global_hotkey_is_optional_and_localized() {
        use vane_core::hotkeys::ShortcutAction;
        assert!(ShortcutAction::GLOBAL.contains(&ShortcutAction::CaptureRecognize));
        assert!(ShortcutAction::CaptureRecognize.is_global());
        assert_eq!(ShortcutAction::CaptureRecognize.default_binding(), None);
        let catalog = Catalog::global();
        assert_eq!(
            catalog.shortcut_label(Locale::English, ShortcutAction::CaptureRecognize),
            "Capture & recognize"
        );
        assert_eq!(
            catalog.shortcut_label(Locale::Chinese, ShortcutAction::CaptureRecognize),
            "截图并识别"
        );
    }

    #[test]
    fn model_error_messages_do_not_use_translation_copy() {
        use vane_core::llm::LlmError;
        let unknown_en = Catalog::global().text(Locale::English, "models_error_unknown");
        let unknown_zh = Catalog::global().text(Locale::Chinese, "models_error_unknown");
        for error in [
            LlmError::Cancelled,
            LlmError::CredentialMissing,
            LlmError::Unconfigured,
            LlmError::CredentialUnreadable,
            LlmError::AuthFailed,
            LlmError::QuotaOrRateLimited,
            LlmError::Timeout,
            LlmError::Network,
            LlmError::ServiceUnavailable,
            LlmError::InvalidResponse,
            LlmError::InvalidRequest,
            LlmError::DeepLChineseScriptUnsupported,
        ] {
            let en = model_error_message(&error, Locale::English);
            let zh = model_error_message(&error, Locale::Chinese);
            assert_ne!(en, unknown_en, "{error:?} fell back to unknown");
            assert_ne!(zh, unknown_zh, "{error:?} fell back to unknown");
            assert!(
                !en.is_empty() && !en.to_ascii_lowercase().contains("translation"),
                "{error:?}: {en}"
            );
            assert!(!zh.is_empty() && !zh.contains("翻译"), "{error:?}: {zh}");
        }
    }

    #[test]
    fn dark_code_highlights_colors_rust_syntax() {
        let block = gpui_kit::base::text::CodeBlock::from_code(
            "// comment\nfn main() { let s = \"hi\"; }\n".to_owned(),
            Some("rust".to_owned()),
        );
        let spans = dark_code_highlights(&block);
        assert!(
            spans.len() >= 3,
            "expected syntect highlight spans for rust code, got {spans:?}"
        );
    }
}

#[cfg(test)]
#[path = "recognition_review_tests.rs"]
mod review_tests;
