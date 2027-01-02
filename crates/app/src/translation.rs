//! Ephemeral text and screenshot translation workspace.
use crate::configured_translation::configured_service;
use crate::windows_ocr::active_text_engine;
use gpui::{
    AnyWindowHandle, App, Context, Entity, Global, Render, Task, WeakEntity, Window, div,
    prelude::*, px, rgb,
};
use gpui_kit::component::{
    IndexPath,
    button::Button,
    input::{Textarea, TextareaState},
    resizable::{h_resizable, resizable_panel},
    select::{SearchableVec, Select, SelectEvent, SelectItem, SelectState},
};
use std::{cell::RefCell, path::PathBuf, rc::Rc, sync::Arc, time::Duration};
use tokio_util::sync::CancellationToken;
use vane_core::{
    config::SettingsDatabase,
    i18n::Locale,
    ports::Raster,
    recognition::TextEngine,
    runtime::Background,
    settings::{ScreenshotTranslationMode, TranslationChannel},
    translation::{TranslationRequest, TranslationService, resolve_alternate_target},
};

pub struct TranslationDirectory(pub PathBuf);
impl Global for TranslationDirectory {}
type PendingInput = (u64, Option<Raster>, Rc<Background>, Locale);
#[derive(Default)]
struct TranslationRegistry {
    windows: Vec<(AnyWindowHandle, WeakEntity<TranslationView>)>,
    opening: bool,
    waiting: Option<PendingInput>,
}
#[derive(Default)]
struct TranslationWindows(Rc<RefCell<TranslationRegistry>>);
impl Global for TranslationWindows {}
#[derive(Default)]
struct TranslationIntent {
    generation: u64,
    target: Option<AnyWindowHandle>,
}
impl Global for TranslationIntent {}

pub(crate) fn begin_input(cx: &mut App) -> u64 {
    let target = cx.try_global::<TranslationWindows>().and_then(|registry| {
        let mut state = registry.0.borrow_mut();
        state.waiting = None;
        let live = cx.windows();
        state.windows.iter().rev().find_map(|(handle, weak)| {
            let view = weak.upgrade()?;
            (live.contains(handle) && !view.read(cx).pinned).then_some(*handle)
        })
    });
    if !cx.has_global::<TranslationIntent>() {
        cx.set_global(TranslationIntent::default());
    }
    let intent = cx.global_mut::<TranslationIntent>();
    intent.generation = intent
        .generation
        .checked_add(1)
        .expect("translation input overflow");
    intent.target = target;
    intent.generation
}

pub(crate) fn is_current_input(id: u64, cx: &App) -> bool {
    cx.try_global::<TranslationIntent>().is_some_and(|intent| {
        intent.generation == id
            && intent
                .target
                .is_none_or(|handle| cx.windows().contains(&handle))
    })
}

fn invalidate_window_input(handle: AnyWindowHandle, cx: &mut App) {
    let owns = cx
        .try_global::<TranslationIntent>()
        .is_some_and(|intent| intent.target == Some(handle));
    if owns {
        let intent = cx.global_mut::<TranslationIntent>();
        intent.generation = intent
            .generation
            .checked_add(1)
            .expect("translation input overflow");
        intent.target = None;
        if let Some(registry) = cx.try_global::<TranslationWindows>() {
            registry.0.borrow_mut().waiting = None;
        }
    }
}

fn release_pinned_target(handle: AnyWindowHandle, cx: &mut App) {
    if cx.has_global::<TranslationIntent>() {
        let intent = cx.global_mut::<TranslationIntent>();
        if intent.target == Some(handle) {
            intent.target = None;
        }
    }
}

#[derive(Clone)]
struct Choice {
    value: &'static str,
    label: String,
}
impl SelectItem for Choice {
    type Value = &'static str;
    fn title(&self) -> gpui::SharedString {
        self.label.clone().into()
    }
    fn value(&self) -> &Self::Value {
        &self.value
    }
}
type Choices = SearchableVec<Choice>;

fn channel_to_picker(channel: TranslationChannel) -> &'static str {
    match channel {
        TranslationChannel::Google => "Google",
        TranslationChannel::Microsoft => "Microsoft",
        TranslationChannel::Model => "Model",
        TranslationChannel::DeepLFree => "DeepL Free",
        TranslationChannel::DeepLPro => "DeepL Pro",
    }
}

fn picker_to_channel(value: &str) -> TranslationChannel {
    match value {
        "Microsoft" => TranslationChannel::Microsoft,
        "Model" => TranslationChannel::Model,
        "DeepL Free" => TranslationChannel::DeepLFree,
        "DeepL Pro" => TranslationChannel::DeepLPro,
        _ => TranslationChannel::Google,
    }
}

fn picker_choices(items: &[&'static str], locale: Locale) -> Choices {
    SearchableVec::new(
        items
            .iter()
            .copied()
            .map(|value| {
                let label = if LANGUAGES.contains(&value) {
                    language_label(locale, value)
                } else if value == "Model" {
                    vane_core::i18n::Catalog::global()
                        .text(locale, "translation_model")
                        .into()
                } else if value == "DeepL Free" || value == "DeepL Pro" {
                    vane_core::i18n::Catalog::global()
                        .text(
                            locale,
                            if value == "DeepL Free" {
                                "provider_deepl_free"
                            } else {
                                "provider_deepl_pro"
                            },
                        )
                        .into()
                } else {
                    value.into()
                };
                Choice { value, label }
            })
            .collect::<Vec<_>>(),
    )
}

fn channel_index(channel: TranslationChannel) -> usize {
    match channel {
        TranslationChannel::Google => 0,
        TranslationChannel::Microsoft => 1,
        TranslationChannel::Model => 2,
        TranslationChannel::DeepLFree => 3,
        TranslationChannel::DeepLPro => 4,
    }
}

fn fallback_channel_picker(db: &SettingsDatabase) -> &'static str {
    let saved = db.load_application().ok().map(|a| a.translation.channel);
    let has_model_route = db.model_routes().ok().and_then(|r| r.translation).is_some();
    match saved {
        Some(TranslationChannel::Model) if !has_model_route => "Google",
        Some(channel) => channel_to_picker(channel),
        None => "Google",
    }
}
pub(crate) struct Back;
impl gpui::EventEmitter<Back> for TranslationView {}
fn language_label(locale: Locale, code: &str) -> String {
    vane_core::i18n::Catalog::global()
        .language_name(locale, code)
        .into()
}
const LANGUAGES: [&str; 10] = [
    "auto", "zh-CN", "en", "ja", "ko", "fr", "de", "es", "ru", "zh-TW",
];
const PROVIDERS: [&str; 5] = ["Google", "Microsoft", "Model", "DeepL Free", "DeepL Pro"];

enum Event {
    Source(String),
    Delta(String),
    Languages(String, String),
    Finished(anyhow::Result<()>),
}

pub struct TranslationView {
    source: Entity<TextareaState>,
    output: Entity<TextareaState>,
    from: Entity<SelectState<Choices>>,
    to: Entity<SelectState<Choices>>,
    provider: Entity<SelectState<Choices>>,
    directory: PathBuf,
    background: Rc<Background>,
    locale: Locale,
    cancellation: Option<CancellationToken>,
    generation: u64,
    output_text: String,
    status: Option<String>,
    actual_languages: Option<(String, String)>,
    pinned: bool,
    vision_image: Option<Raster>,
    last_auto_source: Option<String>,
    pub(crate) embedded: bool,
    aligned_paragraph: usize,
    options_open: bool,
}

fn picker(
    items: Vec<&'static str>,
    selected: usize,
    locale: Locale,
    window: &mut Window,
    cx: &mut App,
) -> Entity<SelectState<Choices>> {
    cx.new(|cx| {
        SelectState::new(
            picker_choices(&items, locale),
            Some(IndexPath::new(selected)),
            window,
            cx,
        )
    })
}

impl TranslationView {
    pub(crate) fn new(
        directory: PathBuf,
        background: Rc<Background>,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe_global::<crate::appearance::LiveTheme>(|_, cx| cx.notify())
            .detach();
        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();
        let (settings, effective_channel) = match SettingsDatabase::open(&directory) {
            Ok(db) => {
                let settings = db
                    .save_translation_channel(None)
                    .unwrap_or_default()
                    .translation;
                let channel = picker_to_channel(fallback_channel_picker(&db));
                (settings, channel)
            }
            Err(_) => (Default::default(), TranslationChannel::Google),
        };
        let channel = channel_index(effective_channel);
        let view = Self {
            source: cx.new(|cx| TextareaState::new(window, cx)),
            output: cx.new(|cx| TextareaState::new(window, cx)),
            from: picker(
                LANGUAGES.to_vec(),
                LANGUAGES
                    .iter()
                    .position(|v| *v == settings.source)
                    .unwrap_or(0),
                locale,
                window,
                cx,
            ),
            to: picker(
                LANGUAGES[1..].to_vec(),
                LANGUAGES[1..]
                    .iter()
                    .position(|v| *v == settings.target)
                    .unwrap_or(0),
                locale,
                window,
                cx,
            ),
            provider: picker(PROVIDERS.to_vec(), channel, locale, window, cx),
            directory,
            background,
            locale,
            cancellation: None,
            generation: 0,
            output_text: String::new(),
            status: None,
            actual_languages: None,
            pinned: false,
            vision_image: None,
            last_auto_source: None,
            embedded: false,
            aligned_paragraph: 0,
            options_open: false,
        };
        for picker in [&view.from, &view.to] {
            cx.subscribe_in(
                picker,
                window,
                |view, _, _: &SelectEvent<Choices>, _, cx| {
                    view.persist_language_selection(cx);
                    cx.notify();
                },
            )
            .detach();
        }
        cx.subscribe_in(
            &view.provider,
            window,
            |view, _, _: &SelectEvent<Choices>, window, cx| {
                view.persist_provider_selection(window, cx);
                cx.notify();
            },
        )
        .detach();
        view
    }

    fn persist_language_selection(&mut self, cx: &mut Context<Self>) {
        if self.pinned {
            return;
        }
        let from = self
            .from
            .read(cx)
            .selected_value()
            .copied()
            .unwrap_or("auto");
        let to = self
            .to
            .read(cx)
            .selected_value()
            .copied()
            .unwrap_or("zh-CN");
        match SettingsDatabase::open(&self.directory)
            .and_then(|db| db.save_translation_preferences(None, from, to))
        {
            Ok(_) => self.status = None,
            Err(error) => self.status = Some(display_error(&error, self.locale)),
        }
    }

    fn persist_provider_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pinned {
            return;
        }
        let channel = picker_to_channel(
            self.provider
                .read(cx)
                .selected_value()
                .copied()
                .unwrap_or("Google"),
        );
        match SettingsDatabase::open(&self.directory)
            .and_then(|db| db.save_translation_channel(Some(channel)))
        {
            Ok(_) => self.status = None,
            Err(error) => {
                if let Ok(db) = SettingsDatabase::open(&self.directory) {
                    let reverted = fallback_channel_picker(&db);
                    self.provider
                        .update(cx, |s, cx| s.set_selected_value(&reverted, window, cx));
                }
                self.status = Some(display_error(&error, self.locale));
            }
        }
    }

    fn reload_from_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (settings, provider) = match SettingsDatabase::open(&self.directory) {
            Ok(db) => {
                let settings = db
                    .save_translation_channel(None)
                    .unwrap_or_default()
                    .translation;
                let provider = fallback_channel_picker(&db);
                (settings, provider)
            }
            Err(_) => (Default::default(), "Google"),
        };
        let from = LANGUAGES
            .iter()
            .copied()
            .find(|v| *v == settings.source)
            .unwrap_or("auto");
        let to = LANGUAGES[1..]
            .iter()
            .copied()
            .find(|v| *v == settings.target)
            .unwrap_or("zh-CN");
        let locale = self.locale;
        self.from.update(cx, |s, cx| {
            s.set_items(picker_choices(&LANGUAGES, locale), window, cx);
            s.set_selected_value(&from, window, cx);
        });
        self.to.update(cx, |s, cx| {
            s.set_items(picker_choices(&LANGUAGES[1..], locale), window, cx);
            s.set_selected_value(&to, window, cx);
        });
        self.provider.update(cx, |s, cx| {
            s.set_items(picker_choices(&PROVIDERS, locale), window, cx);
            s.set_selected_value(&provider, window, cx);
        });
    }

    fn run(&mut self, image: Option<Raster>, window: &mut Window, cx: &mut Context<Self>) {
        let source = self.source.read(cx).value().to_string();
        let is_new_image = image.is_some();
        if let Some(image) = &image {
            let vision = SettingsDatabase::open(&self.directory)
                .and_then(|db| db.load_application())
                .is_ok_and(|app| {
                    app.translation.screenshot_mode == ScreenshotTranslationMode::Vision
                });
            self.vision_image = vision.then(|| image.clone());
            self.last_auto_source = None;
        }
        // Only reuse the cached vision image when the user hasn't edited the source text.
        let source_edited = !is_new_image
            && self
                .last_auto_source
                .as_deref()
                .is_some_and(|s| s != source)
            || (!is_new_image && self.last_auto_source.is_none() && !source.is_empty());
        let image = if source_edited {
            None
        } else {
            image.or_else(|| self.vision_image.clone())
        };
        if let Some(cancel) = self.cancellation.take() {
            cancel.cancel();
        }
        self.generation += 1;
        let generation = self.generation;
        let cancel = CancellationToken::new();
        self.cancellation = Some(cancel.clone());
        let from = self
            .from
            .read(cx)
            .selected_value()
            .copied()
            .unwrap_or("auto")
            .to_owned();
        let to = self
            .to
            .read(cx)
            .selected_value()
            .copied()
            .unwrap_or("zh-CN")
            .to_owned();
        let channel = picker_to_channel(
            self.provider
                .read(cx)
                .selected_value()
                .copied()
                .unwrap_or("Google"),
        );
        self.output_text.clear();
        if image.is_some() {
            self.source.update(cx, |v, cx| v.set_value("", window, cx));
        }
        self.output.update(cx, |v, cx| v.set_value("", window, cx));
        self.status = None;
        self.actual_languages = None;
        let pinned = self.pinned;
        let directory = self.directory.clone();
        let (send, receive) = async_channel::unbounded::<Event>();
        self.background.dispatch(async move {
            let prepare = || -> anyhow::Result<_> {
                let db = SettingsDatabase::open(&directory)?;
                let current = db.load_application()?;
                let vision = image.is_some()
                    && current.translation.screenshot_mode == ScreenshotTranslationMode::Vision;
                let mut app = if pinned {
                    let mut app = current;
                    app.translation.alternate_target = resolve_alternate_target(
                        &to,
                        &app.translation.target,
                        &app.translation.alternate_target,
                    );
                    app.translation.channel = channel;
                    app.translation.source = from.clone();
                    app.translation.target = to.clone();
                    app
                } else {
                    // Only persist language fields from run(); provider changes are already
                    // persisted immediately by persist_provider_selection, so run() never
                    // overwrites a channel updated in Settings behind an open window.
                    db.save_translation_preferences(None, &from, &to)?
                };
                if vision {
                    app.translation.channel = TranslationChannel::Model;
                }
                let request = TranslationRequest {
                    text: source,
                    source: app.translation.source.clone(),
                    target: app.translation.target.clone(),
                    alternate_target: app.translation.alternate_target.clone(),
                };
                Ok((db, app.translation, request, vision))
            };
            let result = match prepare() {
                Ok((db, settings, request, vision)) => {
                    execute_translation(
                        image,
                        vision,
                        request,
                        cancel,
                        active_text_engine(),
                        move || {
                            if vision {
                                crate::configured_translation::configured_image_service(
                                    &db,
                                    Duration::from_secs(90),
                                )
                            } else {
                                configured_service(&db, &settings, Duration::from_secs(90))
                            }
                        },
                        &send,
                    )
                    .await
                }
                Err(error) => Err(error),
            };
            let _ = send.send(Event::Finished(result)).await;
        });
        #[cfg(test)]
        let receive = {
            // Like recognition windows, wait at the real Tokio boundary: GPUI's
            // deterministic scheduler cannot be woken from an external thread.
            let (queued, ready) = async_channel::unbounded();
            while let Ok(event) = receive.recv_blocking() {
                let finished = matches!(&event, Event::Finished(_));
                queued.try_send(event).expect("local event receiver");
                if finished {
                    break;
                }
            }
            ready
        };
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            while let Ok(event) = receive.recv().await {
                let _ = handle.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |view, cx| {
                        if view.generation != generation {
                            return;
                        }
                        match event {
                            Event::Source(text) => {
                                view.last_auto_source = Some(text.clone());
                                view.source
                                    .update(cx, |v, cx| v.set_value(text, window, cx));
                            }
                            Event::Delta(delta) => {
                                view.output_text.push_str(&delta);
                                let text = view.output_text.clone();
                                view.output
                                    .update(cx, |v, cx| v.set_value(text, window, cx));
                            }
                            Event::Languages(source, target) => {
                                view.actual_languages = Some((source, target));
                            }
                            Event::Finished(result) => {
                                view.cancellation = None;
                                view.status =
                                    result.err().map(|error| display_error(&error, view.locale));
                            }
                        }
                        cx.notify();
                    });
                });
            }
        })
        .detach();
        cx.notify();
    }
}

impl Drop for TranslationView {
    fn drop(&mut self) {
        if let Some(cancel) = self.cancellation.take() {
            cancel.cancel();
        }
    }
}

async fn execute_translation(
    image: Option<Raster>,
    vision: bool,
    request: TranslationRequest,
    cancel: CancellationToken,
    engine: Arc<dyn TextEngine>,
    resolve_service: impl FnOnce() -> Result<TranslationService, vane_core::llm::LlmError>,
    send: &async_channel::Sender<Event>,
) -> anyhow::Result<()> {
    use vane_core::translation::{ScreenshotTranslation, ScreenshotTranslationEvent};
    let result = ScreenshotTranslation::run_with(
        image,
        vision,
        request,
        cancel,
        engine,
        resolve_service,
        &mut |event| {
            let event = match event {
                ScreenshotTranslationEvent::Source(text) => Event::Source(text),
                ScreenshotTranslationEvent::Delta(text) => Event::Delta(text),
            };
            let _ = send.try_send(event);
        },
    )
    .await?;
    if let Some(result) = result {
        let _ = send.try_send(Event::Languages(result.source, result.target));
    }
    Ok(())
}

fn display_error(error: &anyhow::Error, locale: Locale) -> String {
    if error.is::<crate::windows_ocr::MissingOcrLanguages>() {
        vane_core::i18n::Catalog::global()
            .text(locale, "ocr_missing_languages")
            .into()
    } else if error
        .downcast_ref::<vane_core::llm::LlmError>()
        .is_some_and(|e| matches!(e, vane_core::llm::LlmError::Unconfigured))
    {
        vane_core::i18n::Catalog::global()
            .text(locale, "translation_model_unconfigured")
            .into()
    } else {
        friendly_error(&error.to_string(), locale)
    }
}

pub(crate) fn friendly_error(error: &str, locale: Locale) -> String {
    let catalog = vane_core::i18n::Catalog::global();
    let key = format!("service_{error}");
    let text = catalog.text(locale, &key);
    if text == key {
        catalog.text(locale, "service_unknown").into()
    } else {
        text.into()
    }
}

fn normalize_detected_language(code: &str) -> &'static str {
    let lower = code.trim().to_ascii_lowercase();
    if let Some(exact) = LANGUAGES
        .iter()
        .copied()
        .find(|s| *s != "auto" && s.eq_ignore_ascii_case(&lower))
    {
        return exact;
    }
    if lower == "zh" || lower.starts_with("zh-hans") || lower == "zh-sg" {
        return "zh-CN";
    }
    if lower.starts_with("zh-hant") || lower == "zh-hk" || lower == "zh-mo" || lower == "zh-tw" {
        return "zh-TW";
    }
    let primary = lower.split('-').next().unwrap_or(&lower);
    LANGUAGES
        .iter()
        .copied()
        .find(|s| *s != "auto" && s.eq_ignore_ascii_case(primary))
        .unwrap_or("en")
}

impl Render for TranslationView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = crate::appearance::palette(window, cx);
        let catalog = vane_core::i18n::Catalog::global();
        let text = |key| catalog.text(self.locale, key).to_owned();
        let source_paragraphs: Vec<String> = self
            .source
            .read(cx)
            .value()
            .split("\n\n")
            .map(str::to_owned)
            .collect();
        let output_paragraphs: Vec<String> =
            self.output_text.split("\n\n").map(str::to_owned).collect();
        let paragraph_count = source_paragraphs.len().max(output_paragraphs.len());
        let selected = self
            .aligned_paragraph
            .min(paragraph_count.saturating_sub(1));
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(p.canvas))
            .text_color(rgb(p.ink))
            .child(
                div()
                    .h(px(56.))
                    .flex_shrink_0()
                    .debug_selector(|| "translation-header".into())
                    .px_4()
                    .flex()
                    .items_center()
                    .gap_2()
                    .border_b_1()
                    .border_color(rgb(p.border))
                    .child(
                        if self.embedded {
                            crate::shell::icon_pill(
                                "translation-back",
                                gpui_kit::assets::IconName::ArrowLeft,
                                text("back"),
                                p,
                                cx,
                            )
                        } else if self.pinned {
                            crate::shell::active_icon_pill(
                                "pin-translation",
                                gpui_kit::assets::IconName::Pin,
                                text("pinned"),
                                p,
                                cx,
                            )
                        } else {
                            crate::shell::icon_pill(
                                "pin-translation",
                                gpui_kit::assets::IconName::Pin,
                                text("translation_pin"),
                                p,
                                cx,
                            )
                        }
                        .on_click(cx.listener(|v, _, window, cx| {
                            if v.embedded {
                                cx.emit(Back);
                            } else {
                                v.pinned = !v.pinned;
                                if v.pinned {
                                    release_pinned_target(window.window_handle(), cx);
                                }
                            }
                            cx.notify();
                        })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_sm()
                            .child(format!(
                                "{} → {}",
                                language_label(
                                    self.locale,
                                    self.from
                                        .read(cx)
                                        .selected_value()
                                        .copied()
                                        .unwrap_or("auto")
                                ),
                                language_label(
                                    self.locale,
                                    self.to
                                        .read(cx)
                                        .selected_value()
                                        .copied()
                                        .unwrap_or("zh-CN")
                                )
                            )),
                    )
                    .child(
                        crate::shell::icon_pill(
                            "translation-options",
                            gpui_kit::assets::IconName::Settings,
                            text("translation_options"),
                            p,
                            cx,
                        )
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.options_open = !v.options_open;
                            cx.notify();
                        })),
                    )
                    .when(self.cancellation.is_some(), |v| {
                        v.child(
                            crate::shell::icon_pill(
                                "cancel-translation",
                                gpui_kit::assets::IconName::X,
                                text("cancel"),
                                p,
                                cx,
                            )
                            .on_click(cx.listener(|v, _, _, cx| {
                                if let Some(cancel) = &v.cancellation {
                                    cancel.cancel();
                                }
                                cx.notify();
                            })),
                        )
                    })
                    .when(self.cancellation.is_none(), |v| {
                        v.child(
                            crate::shell::icon_pill(
                                "translate",
                                gpui_kit::assets::IconName::RefreshCw,
                                text("translate_again"),
                                p,
                                cx,
                            )
                            .on_click(cx.listener(|v, _, w, cx| {
                                invalidate_window_input(w.window_handle(), cx);
                                v.run(None, w, cx);
                            })),
                        )
                    })
                    .child(
                        crate::shell::active_icon_pill(
                            "copy-translation",
                            gpui_kit::assets::IconName::Copy,
                            text("copy_translation"),
                            p,
                            cx,
                        )
                        .on_click(cx.listener(|v, _, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                v.output_text.clone(),
                            ));
                        })),
                    ),
            )
            .when(self.options_open, |v| {
                v.child(
                    div()
                        .p_4()
                        .flex_shrink_0()
                        .debug_selector(|| "translation-options-panel".into())
                        .bg(rgb(p.surface))
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(text("translation_options"))
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .items_center()
                                .child(language_select("translation-from", &self.from))
                                .child(
                                    crate::shell::icon_pill(
                                        "swap-languages",
                                        gpui_kit::assets::IconName::ArrowLeftRight,
                                        text("swap_languages"),
                                        p,
                                        cx,
                                    )
                                    .on_click(cx.listener(
                                        |v, _, w, cx| {
                                            let source = v
                                                .from
                                                .read(cx)
                                                .selected_value()
                                                .copied()
                                                .unwrap_or("auto");
                                            let target =
                                                v.to.read(cx)
                                                    .selected_value()
                                                    .copied()
                                                    .unwrap_or("zh-CN");
                                            let source = if source == "auto" {
                                                v.actual_languages
                                                    .as_ref()
                                                    .map(|(s, _)| s.as_str())
                                                    .unwrap_or("en")
                                            } else {
                                                source
                                            };
                                            let mut source = normalize_detected_language(source);
                                            if source == target {
                                                source =
                                                    if target == "en" { "zh-CN" } else { "en" };
                                            }
                                            v.from.update(cx, |s, cx| {
                                                s.set_selected_value(&target, w, cx)
                                            });
                                            v.to.update(cx, |s, cx| {
                                                s.set_selected_value(&source, w, cx)
                                            });
                                            v.persist_language_selection(cx);
                                            cx.notify();
                                        },
                                    )),
                                )
                                .child(language_select("translation-to", &self.to)),
                        )
                        .child(
                            div()
                                .w(px(240.))
                                .h(px(32.))
                                .flex_shrink_0()
                                .child(Select::new(&self.provider).menu_width(px(240.))),
                        ),
                )
            })
            .when_some(self.status.clone(), |d, status| {
                d.child(
                    div()
                        .debug_selector(|| "translation-status".into())
                        .bg(rgb(p.peach))
                        .text_color(rgb(p.peach_ink))
                        .p_2()
                        .child(status),
                )
            })
            .when_some(self.actual_languages.clone(), |d, (source, target)| {
                d.child(
                    div()
                        .debug_selector(|| "actual-languages".into())
                        .px_4()
                        .py_1()
                        .text_xs()
                        .text_color(rgb(p.muted))
                        .child(format!(
                            "{} → {}",
                            language_label(self.locale, &source),
                            language_label(self.locale, &target)
                        )),
                )
            })
            .child(
                div().flex_1().min_h_0().child(
                    h_resizable("translation-panels")
                        .child(
                            resizable_panel()
                                .bg(rgb(p.canvas))
                                .p_4()
                                .child(Textarea::new(&self.source).h_full()),
                        )
                        .child(
                            resizable_panel()
                                .bg(rgb(p.aqua))
                                .p_4()
                                .child(Textarea::new(&self.output).readonly(true).h_full()),
                        ),
                ),
            )
            .when(paragraph_count > 1, |v| {
                v.child(
                    div()
                        .id("paragraph-alignment")
                        .max_h(px(180.))
                        .overflow_y_scroll()
                        .p_3()
                        .border_t_1()
                        .border_color(rgb(p.border))
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_2()
                                .children((0..paragraph_count).map(|index| {
                                    Button::new(("paragraph", index))
                                        .rounded_full()
                                        .label(format!("¶ {}", index + 1))
                                        .on_click(cx.listener(move |v, _, _, cx| {
                                            v.aligned_paragraph = index;
                                            cx.notify();
                                        }))
                                })),
                        )
                        .child(
                            div()
                                .flex()
                                .gap_3()
                                .child(
                                    div()
                                        .flex_1()
                                        .p_2()
                                        .rounded_lg()
                                        .bg(rgb(p.peach))
                                        .text_color(rgb(p.peach_ink))
                                        .child(
                                            source_paragraphs
                                                .get(selected)
                                                .cloned()
                                                .unwrap_or_default(),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .p_2()
                                        .rounded_lg()
                                        .bg(rgb(p.peach))
                                        .text_color(rgb(p.peach_ink))
                                        .child(
                                            output_paragraphs
                                                .get(selected)
                                                .cloned()
                                                .unwrap_or_default(),
                                        ),
                                ),
                        ),
                )
            })
    }
}

pub(crate) fn open(
    image: Option<Raster>,
    background: Rc<Background>,
    locale: Locale,
    cx: &mut App,
) -> Task<anyhow::Result<()>> {
    let request = begin_input(cx);
    open_input(request, image, background, locale, cx)
}

pub(crate) fn open_input(
    request: u64,
    image: Option<Raster>,
    background: Rc<Background>,
    locale: Locale,
    cx: &mut App,
) -> Task<anyhow::Result<()>> {
    if !is_current_input(request, cx) {
        return Task::ready(Ok(()));
    }
    if !cx.has_global::<TranslationWindows>() {
        cx.set_global(TranslationWindows::default());
    }
    let registry = cx.global::<TranslationWindows>().0.clone();
    let live = cx.windows();
    let reusable = {
        let mut state = registry.borrow_mut();
        state
            .windows
            .retain(|(handle, weak)| live.contains(handle) && weak.upgrade().is_some());
        state.windows.iter().rev().find_map(|(handle, weak)| {
            let view = weak.upgrade()?;
            (!view.read(cx).pinned).then_some((*handle, view))
        })
    };
    if let Some((handle, view)) = reusable {
        let result = handle.update(cx, |_, window, cx| {
            view.update(cx, |view, cx| {
                view.locale = locale;
                view.background = background;
                view.reload_from_settings(window, cx);
                if let Some(image) = image {
                    view.run(Some(image), window, cx);
                }
            });
            window.activate_window();
        });
        cx.global_mut::<TranslationIntent>().target = Some(handle);
        return Task::ready(result.map(|_| ()));
    }
    {
        let mut state = registry.borrow_mut();
        if state.opening {
            state.waiting = Some((request, image, background, locale));
            return Task::ready(Ok(()));
        }
        state.opening = true;
    }
    let Some(directory) = cx.try_global::<TranslationDirectory>().map(|v| v.0.clone()) else {
        registry.borrow_mut().opening = false;
        return Task::ready(Err(anyhow::anyhow!(
            "Translation configuration is unavailable"
        )));
    };
    let bounds = gpui::Bounds::centered(None, gpui::size(px(900.), px(620.)), cx);
    let pending = gpui_kit::open_window(
        gpui::WindowOptions {
            window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
            window_min_size: Some(gpui::size(px(720.), px(480.))),
            titlebar: Some(gpui::TitlebarOptions {
                title: Some("Vane-Snip".into()),
                ..Default::default()
            }),
            ..Default::default()
        },
        cx,
        move |window, cx| {
            cx.new(|cx| {
                let mut view = TranslationView::new(directory, background, locale, window, cx);
                if image.is_some() {
                    view.run(image, window, cx);
                }
                view
            })
        },
    );
    cx.spawn(async move |cx| {
        let result = pending.await;
        let waiting = {
            let mut state = registry.borrow_mut();
            state.opening = false;
            state.waiting.take()
        };
        let (handle, view) = result?;
        let current = cx.update(|cx| is_current_input(request, cx));
        if let Some((ticket, image, background, locale)) = waiting {
            if cx.update(|cx| is_current_input(ticket, cx)) {
                handle.update(cx, |_, window, cx| {
                    view.update(cx, |view, cx| {
                        view.locale = locale;
                        view.background = background;
                        view.reload_from_settings(window, cx);
                        if let Some(image) = image {
                            view.run(Some(image), window, cx);
                        }
                    });
                    window.activate_window();
                })?;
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
            cx.global_mut::<TranslationIntent>().target = Some(handle);
        });
        Ok(())
    })
}

#[cfg(test)]
pub(crate) fn latest_locale_for_test(cx: &App) -> Option<Locale> {
    let registry = cx.try_global::<TranslationWindows>()?.0.borrow();
    let view = registry.windows.last()?.1.upgrade()?;
    Some(view.read(cx).locale)
}

#[cfg(test)]
pub(crate) fn close_all_for_test(cx: &mut App) {
    let handles: Vec<_> = cx
        .try_global::<TranslationWindows>()
        .map(|registry| {
            registry
                .0
                .borrow()
                .windows
                .iter()
                .map(|(handle, _)| *handle)
                .collect()
        })
        .unwrap_or_default();
    for handle in handles {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::Future;

    #[test]
    fn typed_missing_ocr_languages_selects_localized_installation_help() {
        let error = anyhow::Error::new(crate::windows_ocr::MissingOcrLanguages)
            .context("native adapter context");
        let catalog = vane_core::i18n::Catalog::global();
        for locale in [Locale::English, Locale::Chinese] {
            assert_eq!(
                display_error(&error, locale),
                catalog.text(locale, "ocr_missing_languages")
            );
        }
        assert_ne!(
            display_error(&anyhow::anyhow!("native adapter context"), Locale::Chinese),
            catalog.text(Locale::Chinese, "ocr_missing_languages")
        );
    }

    #[gpui::test]
    fn review_vision_retranslate_reuses_image_and_visual_route(cx: &mut gpui::TestAppContext) {
        use std::io::{Read, Write};
        use vane_core::config::{ModelProfile, ModelProtocol, ModelRoute, ModelRoutes};
        cx.update(gpui_kit::init);
        let directory = tempfile::tempdir().unwrap();
        let db = SettingsDatabase::open(directory.path()).unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let mut requests = Vec::new();
            for _ in 0..2 {
                let (mut socket, _) = listener.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut data = Vec::new();
                loop {
                    let mut buf = [0; 4096];
                    let n = socket.read(&mut buf).unwrap();
                    if n == 0 {
                        return requests;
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
                let body = "data: {\"choices\":[{\"delta\":{\"content\":\"Bonjour\"}}]}\n\ndata: [DONE]\n\n";
                socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).unwrap();
            }
            requests
        });
        db.save_model_profile(&ModelProfile {
            id: "vision".into(),
            name: "Vision".into(),
            protocol: ModelProtocol::OpenAiCompatible,
            base_url: format!("http://{address}"),
            default_model: "visual-model".into(),
            timeout_seconds: 2,
            temperature: None,
        })
        .unwrap();
        db.save_model_routes(&ModelRoutes {
            recognition: Some(ModelRoute {
                profile_id: "vision".into(),
                model_override: None,
            }),
            ..Default::default()
        })
        .unwrap();
        let mut settings = db.load_application().unwrap();
        settings.translation.screenshot_mode = ScreenshotTranslationMode::Vision;
        settings.recognition.image.max_dimension = 32;
        db.save_application(&settings).unwrap();
        let path = directory.path().to_path_buf();
        let (view, visual) = cx.add_window_view(move |window, cx| {
            TranslationView::new(
                path,
                Rc::new(Background::new().unwrap()),
                Locale::English,
                window,
                cx,
            )
        });
        visual.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.run(
                    Some(Raster {
                        width: 100,
                        height: 2,
                        rgba: vec![0; 100 * 2 * 4],
                    }),
                    window,
                    cx,
                )
            })
        });
        visual.run_until_parked();
        let first = visual.update(|_, cx| view.read(cx).output_text.clone());
        visual.update(|window, cx| view.update(cx, |view, cx| view.run(None, window, cx)));
        visual.run_until_parked();
        let second = visual.update(|_, cx| view.read(cx).output_text.clone());
        // Release the fixture server even if the bug prevented a second request.
        drop(std::net::TcpStream::connect(address));
        let requests = server.join().unwrap();
        assert_eq!(
            first, "Bonjour",
            "first screenshot translation must use the visual slot"
        );
        assert_eq!(
            second, "Bonjour",
            "retranslate must reuse the screenshot when OCR source is empty"
        );
        assert_eq!(requests.len(), 2);
        for request in requests {
            assert!(request.contains("\"model\":\"visual-model\""));
            assert!(request.contains("data:image/jpeg;base64,"));
        }
    }

    fn finish<T: 'static>(task: Task<T>, cx: &gpui::TestAppContext) -> T {
        cx.run_until_parked();
        let mut task = std::pin::pin!(task);
        match task
            .as_mut()
            .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()))
        {
            std::task::Poll::Ready(value) => value,
            std::task::Poll::Pending => panic!("window task did not finish"),
        }
    }

    #[gpui::test]
    fn concurrent_open_reuses_window_and_pin_creates_another(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_kit::init);
        let directory = tempfile::tempdir().unwrap();
        cx.update(|cx| cx.set_global(TranslationDirectory(directory.path().to_path_buf())));
        let background = Rc::new(Background::new().unwrap());
        let first = cx.update(|cx| open(None, background.clone(), Locale::English, cx));
        let second = cx.update(|cx| open(None, background.clone(), Locale::Chinese, cx));
        finish(first, cx).unwrap();
        finish(second, cx).unwrap();
        assert_eq!(cx.windows().len(), 1);
        let view = cx.read(|cx| {
            cx.global::<TranslationWindows>().0.borrow().windows[0]
                .1
                .upgrade()
                .unwrap()
        });
        assert_eq!(view.read_with(cx, |view, _| view.locale), Locale::Chinese);
        view.update(cx, |view, _| view.pinned = true);
        let next = cx.update(|cx| open(None, background, Locale::English, cx));
        finish(next, cx).unwrap();
        assert_eq!(cx.windows().len(), 2);
    }

    #[gpui::test]
    fn stale_export_cannot_replace_newer_input_or_reopen_a_closed_result(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(gpui_kit::init);
        let directory = tempfile::tempdir().unwrap();
        cx.update(|cx| cx.set_global(TranslationDirectory(directory.path().to_path_buf())));
        let background = Rc::new(Background::new().unwrap());
        let initial = cx.update(|cx| open(None, background.clone(), Locale::English, cx));
        finish(initial, cx).unwrap();
        let old = cx.update(begin_input);
        let new = cx.update(begin_input);
        assert!(!cx.read(|cx| is_current_input(old, cx)));
        assert!(cx.read(|cx| is_current_input(new, cx)));
        let obsolete =
            cx.update(|cx| open_input(old, None, background.clone(), Locale::Chinese, cx));
        finish(obsolete, cx).unwrap();
        assert_eq!(cx.windows().len(), 1);
        let view = cx.read(|cx| {
            cx.global::<TranslationWindows>().0.borrow().windows[0]
                .1
                .upgrade()
                .unwrap()
        });
        assert_eq!(view.read_with(cx, |view, _| view.locale), Locale::English);
        let handle = cx.read(|cx| cx.global::<TranslationWindows>().0.borrow().windows[0].0);
        handle
            .update(cx, |_, window, _| window.remove_window())
            .unwrap();
        cx.run_until_parked();
        let late = cx.update(|cx| open_input(new, None, background, Locale::English, cx));
        finish(late, cx).unwrap();
        assert!(cx.windows().is_empty());
    }

    #[gpui::test]
    fn opening_window_ignores_superseded_waiting_request(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_kit::init);
        let directory = tempfile::tempdir().unwrap();
        cx.update(|cx| cx.set_global(TranslationDirectory(directory.path().to_path_buf())));
        let background = Rc::new(Background::new().unwrap());
        let first = cx.update(|cx| open(None, background.clone(), Locale::English, cx));
        let second = cx.update(|cx| open(None, background.clone(), Locale::Chinese, cx));
        let third_id = cx.update(begin_input);
        assert!(cx.read(|cx| is_current_input(third_id, cx)));
        finish(first, cx).unwrap();
        finish(second, cx).unwrap();
        assert!(cx.windows().is_empty());
    }

    #[test]
    fn ocr_runs_before_provider_resolution_and_emits_source_on_missing_key() {
        struct FixedOcr;
        impl TextEngine for FixedOcr {
            fn recognize(
                &self,
                _: image::GrayImage,
                _: CancellationToken,
            ) -> std::pin::Pin<
                Box<
                    dyn std::future::Future<
                            Output = anyhow::Result<vane_core::recognition::TextRecognition>,
                        > + Send,
                >,
            > {
                Box::pin(async {
                    Ok(vane_core::recognition::TextRecognition {
                        text: "Captured text".into(),
                        language: "en".into(),
                    })
                })
            }
        }
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (send, receive) = async_channel::unbounded();
        let result = runtime.block_on(execute_translation(
            Some(Raster {
                width: 2,
                height: 2,
                rgba: vec![255; 16],
            }),
            false,
            TranslationRequest {
                text: String::new(),
                source: "auto".into(),
                target: "zh-CN".into(),
                alternate_target: "en".into(),
            },
            CancellationToken::new(),
            Arc::new(FixedOcr),
            || Err(vane_core::llm::LlmError::CredentialMissing),
            &send,
        ));
        assert_eq!(result.unwrap_err().to_string(), "credential_missing");
        let events: Vec<_> = std::iter::from_fn(|| receive.try_recv().ok()).collect();
        assert_eq!(events.len(), 1);
        assert!(matches!(&events[0], Event::Source(text) if text == "Captured text"));
    }

    #[test]
    fn cancel_interrupts_ocr_without_resolving_provider() {
        struct PendingOcr;
        impl TextEngine for PendingOcr {
            fn recognize(
                &self,
                _: image::GrayImage,
                _: CancellationToken,
            ) -> std::pin::Pin<
                Box<
                    dyn std::future::Future<
                            Output = anyhow::Result<vane_core::recognition::TextRecognition>,
                        > + Send,
                >,
            > {
                Box::pin(std::future::pending())
            }
        }
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (send, receive) = async_channel::unbounded();
        let cancel = CancellationToken::new();
        let cancelling = cancel.clone();
        let resolved = std::sync::atomic::AtomicBool::new(false);
        let result = runtime.block_on(async {
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(15)).await;
                cancelling.cancel();
            });
            execute_translation(
                Some(Raster {
                    width: 2,
                    height: 2,
                    rgba: vec![255; 16],
                }),
                false,
                TranslationRequest {
                    text: String::new(),
                    source: "auto".into(),
                    target: "zh-CN".into(),
                    alternate_target: "en".into(),
                },
                cancel,
                Arc::new(PendingOcr),
                || {
                    resolved.store(true, std::sync::atomic::Ordering::SeqCst);
                    Err(vane_core::llm::LlmError::Unconfigured)
                },
                &send,
            )
            .await
        });
        assert_eq!(result.unwrap_err().to_string(), "cancelled");
        assert!(!resolved.load(std::sync::atomic::Ordering::SeqCst));
        assert!(receive.try_recv().is_err());
    }

    #[test]
    fn execute_translation_propagates_auto_avoided_languages() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let server = tokio::spawn(async move {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = [0; 4096];
                let n = socket.read(&mut buf).await.unwrap();
                assert!(String::from_utf8_lossy(&buf[..n]).contains("tl=zh-CN"));
                let body = r#"[[["你好","Hello"]],null,"en"]"#;
                socket
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
            });
            let (send, receive) = async_channel::unbounded();
            let alternate = resolve_alternate_target("en", "zh-CN", "en");
            let result = execute_translation(
                None,
                false,
                TranslationRequest {
                    text: "Hello".into(),
                    source: "en".into(),
                    target: "en".into(),
                    alternate_target: alternate,
                },
                CancellationToken::new(),
                active_text_engine(),
                || {
                    TranslationService::quick_at(
                        vane_core::translation::QuickProvider::Google,
                        format!("http://{address}"),
                        Duration::from_secs(2),
                    )
                },
                &send,
            )
            .await;
            assert!(result.is_ok());
            server.await.unwrap();
            let events: Vec<_> = std::iter::from_fn(|| receive.try_recv().ok()).collect();
            assert!(events.iter().any(|event| matches!(
                event,
                Event::Languages(source, target) if source == "en" && target == "zh-CN"
            )));
        });
    }

    #[test]
    fn friendly_error_localizes_all_known_codes_without_leaking_raw_identifiers() {
        for code in [
            "cancelled",
            "credential_missing",
            "unconfigured",
            "credential_unreadable",
            "credential_store_unavailable",
            "auth_failed",
            "quota_or_rate_limited",
            "timeout",
            "network_error",
            "service_unavailable",
            "invalid_response",
            "invalid_request",
            "deepl_chinese_script_unsupported",
        ] {
            for locale in [Locale::Chinese, Locale::English] {
                let message = friendly_error(code, locale);
                assert!(!message.is_empty());
                assert_ne!(message, code, "returned raw code {code}");
                if code.contains('_') {
                    assert!(!message.contains(code), "leaked raw code {code}: {message}");
                }
                if locale == Locale::Chinese {
                    assert!(
                        !message.contains(code),
                        "leaked English code {code}: {message}"
                    );
                }
            }
        }
    }

    #[test]
    fn normalize_detected_language_maps_deepl_and_microsoft_codes() {
        assert_eq!(normalize_detected_language("ZH"), "zh-CN");
        assert_eq!(normalize_detected_language("zh-Hans"), "zh-CN");
        assert_eq!(normalize_detected_language("zh-SG"), "zh-CN");
        assert_eq!(normalize_detected_language("zh-Hant"), "zh-TW");
        assert_eq!(normalize_detected_language("zh-HK"), "zh-TW");
        assert_eq!(normalize_detected_language("FR"), "fr");
        assert_eq!(normalize_detected_language("EN-US"), "en");
        assert_eq!(normalize_detected_language("JA"), "ja");
    }
}

#[cfg(test)]
#[path = "translation_review_tests.rs"]
mod review_tests;

fn language_select(id: &'static str, state: &Entity<SelectState<Choices>>) -> impl IntoElement {
    let element = div()
        .id(id)
        .debug_selector(move || id.into())
        .w(px(224.))
        .h(px(32.))
        .flex_shrink_0()
        .child(Select::new(state).menu_width(px(256.)));
    #[cfg(test)]
    let element = {
        use gpui_kit::test::TestSupportExt;
        element.test_support()
    };
    element
}
