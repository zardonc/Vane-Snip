//! Ephemeral text and screenshot translation workspace.
use crate::{shell::pill, windows_ocr::active_text_engine};
use gpui::{
    AnyWindowHandle, App, Context, Entity, Global, Render, Task, WeakEntity, Window, div,
    prelude::*, px, rgb,
};
use gpui_kit::component::{
    IndexPath,
    button::Toggle,
    clipboard::Clipboard,
    input::{Textarea, TextareaState},
    resizable::{h_resizable, resizable_panel},
    select::{SearchableVec, Select, SelectState},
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
    translation::{
        TranslationRequest, TranslationService, configured_service, resolve_alternate_target,
    },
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

type Choices = SearchableVec<&'static str>;
const LANGUAGES: [&str; 10] = [
    "auto", "zh-CN", "en", "ja", "ko", "fr", "de", "es", "ru", "zh-TW",
];
const PROVIDERS: [&str; 5] = ["Google", "Microsoft", "Model", "DeepL Free", "DeepL Pro"];

enum Event {
    Source(String),
    Delta(String),
    Languages(String, String),
    Finished(Result<(), String>),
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
}

fn picker(
    items: Vec<&'static str>,
    selected: usize,
    window: &mut Window,
    cx: &mut App,
) -> Entity<SelectState<Choices>> {
    cx.new(|cx| {
        SelectState::new(
            SearchableVec::new(items),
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
        let settings = SettingsDatabase::open(&directory)
            .and_then(|db| db.load_application())
            .unwrap_or_default()
            .translation;
        let channel = match settings.channel {
            TranslationChannel::Google => 0,
            TranslationChannel::Microsoft => 1,
            TranslationChannel::Model => 2,
            TranslationChannel::DeepLFree => 3,
            TranslationChannel::DeepLPro => 4,
        };
        Self {
            source: cx.new(|cx| TextareaState::new(window, cx)),
            output: cx.new(|cx| TextareaState::new(window, cx)),
            from: picker(
                LANGUAGES.to_vec(),
                LANGUAGES
                    .iter()
                    .position(|v| *v == settings.source)
                    .unwrap_or(0),
                window,
                cx,
            ),
            to: picker(
                LANGUAGES[1..].to_vec(),
                LANGUAGES[1..]
                    .iter()
                    .position(|v| *v == settings.target)
                    .unwrap_or(0),
                window,
                cx,
            ),
            provider: picker(PROVIDERS.to_vec(), channel, window, cx),
            directory,
            background,
            locale,
            cancellation: None,
            generation: 0,
            output_text: String::new(),
            status: None,
            actual_languages: None,
            pinned: false,
        }
    }

    fn run(&mut self, image: Option<Raster>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(cancel) = self.cancellation.take() {
            cancel.cancel();
        }
        self.generation += 1;
        let generation = self.generation;
        let cancel = CancellationToken::new();
        self.cancellation = Some(cancel.clone());
        let source = self.source.read(cx).value().to_string();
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
        let provider = self
            .provider
            .read(cx)
            .selected_value()
            .copied()
            .unwrap_or("Google");
        let channel = match provider {
            "Microsoft" => TranslationChannel::Microsoft,
            "Model" => TranslationChannel::Model,
            "DeepL Free" => TranslationChannel::DeepLFree,
            "DeepL Pro" => TranslationChannel::DeepLPro,
            _ => TranslationChannel::Google,
        };
        self.output_text.clear();
        if image.is_some() {
            self.source.update(cx, |v, cx| v.set_value("", window, cx));
        }
        self.output.update(cx, |v, cx| v.set_value("", window, cx));
        self.status = None;
        self.actual_languages = None;
        let directory = self.directory.clone();
        let (send, receive) = async_channel::unbounded::<Event>();
        self.background.dispatch(async move {
            let prepare = || -> Result<_, String> {
                let db = SettingsDatabase::open(&directory).map_err(|e| e.to_string())?;
                let mut app = db.load_application().map_err(|e| e.to_string())?;
                app.translation.alternate_target = resolve_alternate_target(
                    &to,
                    &app.translation.target,
                    &app.translation.alternate_target,
                );
                app.translation.channel = channel;
                app.translation.source = from;
                app.translation.target = to;
                let vision = image.is_some()
                    && app.translation.screenshot_mode == ScreenshotTranslationMode::Vision;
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
                        move || configured_service(&db, &settings, Duration::from_secs(90)),
                        &send,
                    )
                    .await
                }
                Err(error) => Err(error),
            };
            let _ = send.send(Event::Finished(result)).await;
        });
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            while let Ok(event) = receive.recv().await {
                let _ = handle.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |view, cx| {
                        if view.generation != generation {
                            return;
                        }
                        match event {
                            Event::Source(text) => view
                                .source
                                .update(cx, |v, cx| v.set_value(text, window, cx)),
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
                                view.status = result
                                    .err()
                                    .map(|error| friendly_error(&error, view.locale));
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
    mut request: TranslationRequest,
    cancel: CancellationToken,
    engine: Arc<dyn TextEngine>,
    resolve_service: impl FnOnce() -> Result<TranslationService, String>,
    send: &async_channel::Sender<Event>,
) -> Result<(), String> {
    if let Some(image) = image {
        if vision {
            let service = resolve_service()?;
            return service
                .translate_image(image, &request, cancel, &mut |text| {
                    let _ = send.try_send(Event::Delta(text.into()));
                })
                .await
                .map(|_| ())
                .map_err(str::to_owned);
        }
        let mut ocr = vane_core::recognition::OcrManager::new();
        let ocr_request = ocr
            .start(image, vane_core::recognition::RecognitionMode::Text)
            .map_err(|error| error.to_string())?;
        let output = tokio::select! {
            biased;
            _ = cancel.cancelled() => Err("cancelled".to_owned()),
            result = ocr_request.run(engine) => result.map_err(|error| error.to_string()),
        };
        ocr.close();
        let output = output?;
        request.text = output.text.clone();
        let _ = send.try_send(Event::Source(output.text));
        if cancel.is_cancelled() {
            return Err("cancelled".to_owned());
        }
    }
    let service = resolve_service()?;
    service
        .translate(request, cancel, &mut |text| {
            let _ = send.try_send(Event::Delta(text.into()));
        })
        .await
        .map(|result| {
            let _ = send.try_send(Event::Languages(result.source, result.target));
        })
        .map_err(str::to_owned)
}

fn friendly_error(error: &str, locale: Locale) -> String {
    let zh = locale == Locale::Chinese;
    let message = match error {
        "cancelled" => (
            "已取消翻译。可修改内容后重试。",
            "Translation cancelled. You can edit and retry.",
        ),
        "credential_missing" | "unconfigured" => (
            "请先在设置中配置翻译渠道或模型，然后重试。",
            "Configure the translation provider or model in Settings, then retry.",
        ),
        "credential_unreadable" => (
            "翻译密钥无法读取，请在设置中重新保存。",
            "The translation key cannot be read. Save it again in Settings.",
        ),
        "credential_store_unavailable" => (
            "系统凭据存储不可用，请检查 Windows 凭据权限后重试。",
            "Credential storage is unavailable. Check Windows permissions and retry.",
        ),
        "auth_failed" => (
            "翻译鉴权失败，请检查密钥和渠道配置后重试。",
            "Translation authentication failed. Check your key and provider settings, then retry.",
        ),
        "quota_or_rate_limited" => (
            "翻译额度不足或请求过于频繁，请稍后重试或更换渠道。",
            "Translation quota exceeded or rate limited. Retry later or switch providers.",
        ),
        "timeout" => (
            "翻译超时，请检查网络后重试。",
            "Translation timed out. Check your connection and retry.",
        ),
        "network_error" | "service_unavailable" => (
            "翻译服务不可用，请检查网络或更换渠道。",
            "Translation service unavailable. Check your connection or choose another provider.",
        ),
        "invalid_response" => (
            "翻译服务返回了无效结果，请重试或更换渠道。",
            "The translation service returned an invalid response. Retry or switch providers.",
        ),
        "invalid_request" => (
            "请检查原文及目标语种设置后重试。",
            "Check the source text and target language settings, then retry.",
        ),
        "deepl_chinese_script_unsupported" => (
            "DeepL 不支持简繁中文互转，请切换为 Google、Microsoft 或模型渠道。",
            "DeepL does not support Simplified/Traditional Chinese conversion. Switch to Google, Microsoft, or a model provider.",
        ),
        _ => (
            "识别或翻译失败，请检查设置后重试。",
            "Recognition or translation failed. Check settings and retry.",
        ),
    };
    if zh { message.0 } else { message.1 }.into()
}

impl Render for TranslationView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = crate::appearance::palette(window, cx);
        let zh = self.locale == Locale::Chinese;
        let translate = if zh { "重译" } else { "Translate" };
        let copy = if zh {
            "复制译文"
        } else {
            "Copy translation"
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(p.canvas))
            .text_color(rgb(p.ink))
            .child(
                div()
                    .h(px(56.))
                    .px_4()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(Select::new(&self.from).w(px(115.)))
                    .child("→")
                    .child(Select::new(&self.to).w(px(115.)))
                    .child(Select::new(&self.provider).w(px(150.)))
                    .child(
                        Toggle::new("pin-translation")
                            .label(if zh { "钉住" } else { "Pin" })
                            .checked(self.pinned)
                            .on_click(cx.listener(|v, checked, window, cx| {
                                v.pinned = *checked;
                                if v.pinned {
                                    release_pinned_target(window.window_handle(), cx);
                                }
                                cx.notify();
                            })),
                    )
                    .child(div().flex_1())
                    .when(self.cancellation.is_some(), |d| {
                        d.child(
                            pill(
                                "cancel-translation",
                                if zh { "取消" } else { "Cancel" },
                                false,
                                p,
                                cx,
                            )
                            .tooltip(if zh {
                                "取消当前翻译"
                            } else {
                                "Cancel current translation"
                            })
                            .on_click(cx.listener(|v, _, _, cx| {
                                if let Some(cancel) = &v.cancellation {
                                    cancel.cancel();
                                }
                                cx.notify();
                            })),
                        )
                    })
                    .child(
                        pill("translate", translate, true, p, cx).on_click(cx.listener(
                            |v, _, w, cx| {
                                invalidate_window_input(w.window_handle(), cx);
                                v.run(None, w, cx);
                            },
                        )),
                    )
                    .child(
                        Clipboard::new("copy-translation")
                            .label(copy)
                            .value(self.output_text.clone()),
                    ),
            )
            .when_some(self.status.clone(), |d, status| {
                d.child(
                    div()
                        .debug_selector(|| "translation-status".into())
                        .bg(rgb(0xffede0))
                        .text_color(rgb(0xb43414))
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
                        .child(format!("{source} → {target}")),
                )
            })
            .child(
                div().flex_1().min_h_0().child(
                    h_resizable("translation-panels")
                        .child(
                            resizable_panel()
                                .bg(rgb(0xffffff))
                                .p_4()
                                .child(Textarea::new(&self.source).h_full()),
                        )
                        .child(
                            resizable_panel()
                                .bg(rgb(0xeaf7f6))
                                .p_4()
                                .child(Textarea::new(&self.output).readonly(true).h_full()),
                        ),
                ),
            )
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
            || Err("credential_missing".to_owned()),
            &send,
        ));
        assert_eq!(result.unwrap_err(), "credential_missing");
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
                    Err("unconfigured".to_owned())
                },
                &send,
            )
            .await
        });
        assert_eq!(result.unwrap_err(), "cancelled");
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
                    .map_err(str::to_owned)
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
}
