//! Ephemeral text and screenshot translation workspace.
use crate::{shell::pill, windows_ocr::WindowsOcr};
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
    runtime::Background,
    settings::{ScreenshotTranslationMode, TranslationChannel},
    translation::{
        ScreenshotTranslation, ScreenshotTranslationEvent, TranslationRequest, configured_service,
    },
};

pub struct TranslationDirectory(pub PathBuf);
impl Global for TranslationDirectory {}
#[derive(Default)]
struct TranslationRegistry {
    windows: Vec<(AnyWindowHandle, WeakEntity<TranslationView>)>,
    opening: bool,
    waiting: Option<(Option<Raster>, Rc<Background>, Locale)>,
}
#[derive(Default)]
struct TranslationWindows(Rc<RefCell<TranslationRegistry>>);
impl Global for TranslationWindows {}

type Choices = SearchableVec<&'static str>;
const LANGUAGES: [&str; 10] = [
    "auto", "zh-CN", "en", "ja", "ko", "fr", "de", "es", "ru", "zh-TW",
];
const PROVIDERS: [&str; 5] = ["Google", "Microsoft", "Model", "DeepL Free", "DeepL Pro"];

enum Event {
    Source(String),
    Delta(String),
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
        let directory = self.directory.clone();
        let (send, receive) = async_channel::unbounded::<Event>();
        self.background.dispatch(async move {
            let prepare = || -> Result<_, String> {
                let db = SettingsDatabase::open(&directory).map_err(|e| e.to_string())?;
                let mut app = db.load_application().map_err(|e| e.to_string())?;
                app.translation.channel = channel;
                app.translation.source = from;
                app.translation.target = to;
                let vision = image.is_some()
                    && app.translation.screenshot_mode == ScreenshotTranslationMode::Vision;
                if vision {
                    app.translation.channel = TranslationChannel::Model;
                }
                let service = configured_service(&db, &app.translation, Duration::from_secs(90))?;
                let request = TranslationRequest {
                    text: source,
                    source: app.translation.source,
                    target: app.translation.target,
                    alternate_target: app.translation.alternate_target,
                };
                Ok((service, request, vision))
            };
            let result = match prepare() {
                Ok((service, request, vision)) => {
                    if let Some(image) = image {
                        if vision {
                            service
                                .translate_image(image, &request, cancel, &mut |text| {
                                    let _ = send.try_send(Event::Delta(text.into()));
                                })
                                .await
                                .map(|_| ())
                                .map_err(str::to_owned)
                        } else {
                            let mut session = ScreenshotTranslation::new(service);
                            let session_cancel = session.cancellation();
                            let cancellation = cancel.clone();
                            let relay = tokio::spawn(async move {
                                cancellation.cancelled().await;
                                session_cancel.cancel();
                            });
                            let result = session
                                .start_with_events(
                                    image,
                                    Arc::new(WindowsOcr),
                                    request,
                                    &mut |event| {
                                        let event = match event {
                                            ScreenshotTranslationEvent::Source(s) => {
                                                Event::Source(s)
                                            }
                                            ScreenshotTranslationEvent::Delta(s) => Event::Delta(s),
                                        };
                                        let _ = send.try_send(event);
                                    },
                                )
                                .await
                                .map(|_| ());
                            relay.abort();
                            result
                        }
                    } else {
                        service
                            .translate(request, cancel, &mut |text| {
                                let _ = send.try_send(Event::Delta(text.into()));
                            })
                            .await
                            .map(|_| ())
                            .map_err(str::to_owned)
                    }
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
                            Event::Finished(result) => {
                                view.cancellation = None;
                                view.status = result.err();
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
                            .on_click(cx.listener(|v, checked, _, cx| {
                                v.pinned = *checked;
                                cx.notify();
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        pill("translate", translate, true, p, cx)
                            .on_click(cx.listener(|v, _, w, cx| v.run(None, w, cx))),
                    )
                    .child(
                        Clipboard::new("copy-translation")
                            .label(copy)
                            .value(self.output_text.clone()),
                    ),
            )
            .when_some(self.status.clone(), |d, status| {
                d.child(div().bg(rgb(0xffede0)).p_2().child(status))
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
        return Task::ready(result.map(|_| ()));
    }
    {
        let mut state = registry.borrow_mut();
        if state.opening {
            state.waiting = Some((image, background, locale));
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
        registry
            .borrow_mut()
            .windows
            .push((handle, view.downgrade()));
        if let Some((image, background, locale)) = waiting {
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
        }
        Ok(())
    })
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
}
