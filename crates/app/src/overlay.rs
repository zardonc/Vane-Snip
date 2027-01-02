use crate::{
    desktop::DesktopEvent,
    native, output,
    shell::{icon_pill, pill},
    window_capture,
};
use gpui::{
    Anchor, AnyWindowHandle, Context, DispatchPhase, FocusHandle, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, RenderImage, Task, Window, canvas, div, img, prelude::*, px, rgb,
    rgba,
};
use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::component::Disableable;
use gpui_kit::component::button::DropdownButton;
use std::{cell::RefCell, rc::Rc, sync::Arc};
use vane_core::{
    capture::{
        CaptureAction, CaptureSession, Frame, Outcome, PhysicalPoint, PhysicalRect, handles,
        outside_panel,
    },
    capture_service::{CaptureMode, CaptureService, WindowTarget},
    i18n::{Catalog, Locale},
    runtime::Background,
    settings::{ApplicationSettings, FullscreenOutput},
    theme::{Appearance, Palette},
};

gpui::actions!(
    capture_menu,
    [ExtractText, DecodeQr, AutoRecognize, TranslateScreenshot]
);
#[derive(Clone, Default)]
pub struct CaptureOptions {
    pub mode: CaptureMode,
    pub auto_recognize: bool,
    pub cursor: Option<PhysicalPoint>,
    pub preferences: ApplicationSettings,
    pub events: Option<async_channel::Sender<DesktopEvent>>,
    pub translate: bool,
}
pub struct CaptureWindows {
    pub session: CaptureSession,
    pub windows: Vec<AnyWindowHandle>,
    cursor: PhysicalPoint,
    owner: PhysicalRect,
    busy: bool,
    message: Option<String>,
    hovered: Option<WindowTarget>,
    press: Option<(PhysicalPoint, Option<WindowTarget>)>,
    options: CaptureOptions,
    feedback: bool,
    completed: bool,
}
impl CaptureWindows {
    pub fn new(frames: Vec<Frame>) -> anyhow::Result<Self> {
        let owner = frames
            .first()
            .ok_or_else(|| anyhow::anyhow!("No monitor frames"))?
            .bounds;
        Ok(Self {
            session: CaptureSession::new(frames)?,
            windows: Vec::new(),
            cursor: PhysicalPoint {
                x: owner.x,
                y: owner.y,
            },
            owner,
            busy: false,
            message: None,
            hovered: None,
            press: None,
            options: CaptureOptions::default(),
            feedback: false,
            completed: false,
        })
    }
    fn select_owner(&mut self, point: PhysicalPoint) {
        let Some(selection) = self.session.selection() else {
            return;
        };
        // Move each axis toward the selection interior, not a fixed direction.
        let interior = PhysicalPoint {
            x: point.x.clamp(selection.x, selection.right() - 1),
            y: point.y.clamp(selection.y, selection.bottom() - 1),
        };
        if let Some(frame) = self
            .session
            .frames()
            .iter()
            .find(|frame| frame.bounds.contains(interior))
        {
            self.owner = frame.bounds;
        } else if let Some((frame, _)) = self
            .session
            .frames()
            .iter()
            .filter_map(|frame| {
                frame
                    .bounds
                    .intersect(selection)
                    .map(|area| (frame, u64::from(area.width) * u64::from(area.height)))
            })
            .max_by_key(|(_, area)| *area)
        {
            self.owner = frame.bounds;
        }
    }
    fn complete(&mut self) -> Vec<AnyWindowHandle> {
        self.session.complete();
        if !self.completed {
            self.completed = true;
            if let Some(events) = &self.options.events {
                let _ = events.try_send(DesktopEvent::CaptureEnded);
            }
        }
        std::mem::take(&mut self.windows)
    }
}
pub type SharedCapture = Rc<RefCell<CaptureWindows>>;

pub fn launch_with_options(
    frames: Vec<Frame>,
    background: Rc<Background>,
    locale: Locale,
    options: CaptureOptions,
    cx: &mut gpui::App,
) -> Task<anyhow::Result<SharedCapture>> {
    let state = CaptureWindows::new(frames).and_then(|mut state| {
        if options.mode == CaptureMode::Fullscreen {
            let cursor = options
                .cursor
                .map(Ok)
                .unwrap_or_else(window_capture::cursor)?;
            let selected = CaptureService::fullscreen(
                &mut state.session,
                options.preferences.fullscreen_scope,
                cursor,
            )?;
            state.cursor = cursor;
            state.owner = state
                .session
                .frames()
                .iter()
                .find(|frame| frame.bounds.contains(cursor))
                .map_or(selected, |frame| frame.bounds);
            state.feedback = true;
        }
        state.options = options;
        Ok(state)
    });
    cx.spawn(async move |cx| {
        let state = Rc::new(RefCell::new(state?));
        let frames = state.borrow().session.frames().to_vec();
        let mut first = None;
        for frame in frames {
            let bounds = frame.bounds;
            let image = match crate::preview::render_image(bounds.width, bounds.height, &frame.rgba)
            {
                Ok(image) => image,
                Err(error) => {
                    close_all(&state, cx);
                    return Err(error);
                }
            };
            let state_for_window = state.clone();
            let runtime = background.clone();
            let pending = cx.update(|cx| {
                gpui_kit::open_window(
                    gpui::WindowOptions {
                        kind: gpui::WindowKind::PopUp,
                        titlebar: None,
                        window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(
                            gpui::point(px(bounds.x as f32), px(bounds.y as f32)),
                            gpui::size(px(bounds.width as f32), px(bounds.height as f32)),
                        ))),
                        ..Default::default()
                    },
                    cx,
                    move |window, cx| {
                        cx.new(|cx| {
                            Overlay::new(
                                state_for_window,
                                runtime,
                                bounds,
                                image,
                                locale,
                                window,
                                cx,
                            )
                        })
                    },
                )
            });
            match pending.await {
                Ok((handle, view)) => {
                    state.borrow_mut().windows.push(handle);
                    let positioned = handle
                        .update(cx, |_, window, _| native::position_overlay(window, bounds))
                        .and_then(|result| result);
                    if let Err(error) = positioned {
                        close_all(&state, cx);
                        return Err(error);
                    }
                    if first.is_none() {
                        first = Some((handle, view));
                    }
                }
                Err(error) => {
                    close_all(&state, cx);
                    return Err(error);
                }
            }
        }
        if state.borrow().feedback {
            let feedback_state = state.clone();
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(250))
                    .await;
                let action = {
                    let mut state = feedback_state.borrow_mut();
                    state.feedback = false;
                    if !state.session.has_snapshot() {
                        return;
                    }
                    match state.options.preferences.fullscreen_output {
                        FullscreenOutput::Menu => None,
                        FullscreenOutput::Copy => Some(CaptureAction::Copy),
                        FullscreenOutput::Save => Some(CaptureAction::Save),
                    }
                };
                if let (Some(action), Some((handle, view))) = (action, first) {
                    let _ = handle.update(cx, |_, window, cx| {
                        view.update(cx, |view, cx| view.perform(action, window, cx));
                    });
                }
                cx.update(|cx| cx.refresh_windows());
            })
            .detach();
        }
        Ok(state)
    })
}
pub fn close_all<C: gpui::AppContext>(state: &SharedCapture, cx: &mut C) {
    native::release_mouse();
    let handles = state.borrow_mut().complete();
    for handle in handles {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    }
}

fn complete_window_capture<C: gpui::AppContext>(
    state: &SharedCapture,
    window: &mut Window,
    cx: &mut C,
) {
    native::release_mouse();
    let current = window.window_handle();
    let handles = state.borrow_mut().complete();
    for handle in handles {
        if handle != current {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
    }
}

struct WindowPreview {
    bounds: PhysicalRect,
    pixels: std::sync::Weak<[u8]>,
    image: Arc<RenderImage>,
}

pub struct Overlay {
    state: SharedCapture,
    background: Rc<Background>,
    monitor: PhysicalRect,
    image: Arc<RenderImage>,
    window_preview: Option<WindowPreview>,
    locale: Locale,
    catalog: Catalog,
    focus: FocusHandle,
    preset_choices: Vec<(String, vane_core::recognition::RecognitionMode)>,
}
impl Overlay {
    fn new(
        state: SharedCapture,
        background: Rc<Background>,
        monitor: PhysicalRect,
        image: Arc<RenderImage>,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let closing_state = state.clone();
        window.on_window_should_close(cx, move |window, cx| {
            complete_window_capture(&closing_state, window, cx);
            true
        });
        let preset_choices = crate::recognition::preset_choices(cx, locale);
        Self {
            state,
            background,
            monitor,
            image,
            window_preview: None,
            locale,
            catalog: Catalog::bundled(),
            focus,
            preset_choices,
        }
    }
    fn text(&self, key: &'static str) -> String {
        self.catalog.text(self.locale, key).into()
    }
    fn notice(&self, key: &'static str) {
        let state = self.state.borrow();
        if state.options.mode == CaptureMode::Fullscreen
            && state.options.preferences.fullscreen_output != FullscreenOutput::Menu
            && let Some(events) = &state.options.events
        {
            let _ = events.try_send(DesktopEvent::Notice(self.text(key)));
        }
    }
    fn point(&self, position: gpui::Point<gpui::Pixels>, window: &Window) -> PhysicalPoint {
        PhysicalPoint {
            x: (f32::from(position.x) * window.scale_factor()).round() as i32 + self.monitor.x,
            y: (f32::from(position.y) * window.scale_factor()).round() as i32 + self.monitor.y,
        }
    }
    fn down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.button == MouseButton::Right {
            self.perform(CaptureAction::Cancel, window, cx);
            return;
        }
        if event.button != MouseButton::Left || self.state.borrow().busy {
            return;
        }
        let point = self.point(event.position, window);
        // Kit buttons prevent focus changes but still bubble their mouse press.
        // The window-level selection handler must leave the capsule menu alone.
        {
            let state = self.state.borrow();
            if state.session.is_selected()
                && state.owner == self.monitor
                && state.session.selection().is_some_and(|selection| {
                    self.menu_rect(selection, window.scale_factor())
                        .contains(point)
                })
            {
                return;
            }
        }
        if event.click_count >= 2
            && self.state.borrow().session.is_selected()
            && self
                .state
                .borrow()
                .session
                .selection()
                .is_some_and(|r| r.contains(point))
        {
            self.perform(CaptureAction::Copy, window, cx);
            return;
        }
        let radius = (8. * window.scale_factor()).ceil() as i32;
        if !self.state.borrow().session.is_selected() {
            let target = CaptureService::hover(&window_capture::targets(), point);
            self.state.borrow_mut().press = Some((point, target));
            self.state.borrow_mut().hovered = None;
        }
        self.state.borrow_mut().session.begin_adjust(point, radius);
        native::capture_mouse(window);
        cx.refresh_windows();
    }
    fn moved(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let point = self.point(event.position, window);
        {
            let mut state = self.state.borrow_mut();
            state.cursor = point;
            if state.session.is_dragging() {
                state.session.drag_to(point);
            } else if !state.session.is_selected() && !state.busy {
                state.hovered = CaptureService::hover(&window_capture::targets(), point);
            }
        }
        cx.refresh_windows();
    }
    fn up(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.button != MouseButton::Left || !self.state.borrow().session.is_dragging() {
            return;
        }
        let point = self.point(event.position, window);
        native::release_mouse();
        let pressed = self.state.borrow_mut().press.take();
        if let Some((start, Some(target))) = pressed
            && (i64::from(point.x) - i64::from(start.x)).abs() <= 3
            && (i64::from(point.y) - i64::from(start.y)).abs() <= 3
        {
            let state = self.state.clone();
            let frozen = CaptureSession::new(state.borrow().session.frames().to_vec());
            self.state.borrow_mut().busy = true;
            let result = self.background.dispatch(async move {
                let result = CaptureService::window(
                    &frozen?,
                    &target,
                    &window_capture::NativeWindowAcquirer,
                )?;
                Frame::new(result.bounds, result.image.rgba.into())
            });
            let monitor = self.monitor;
            let handle = window.window_handle();
            cx.spawn(async move |this, cx| {
                if let Ok(result) = result.recv().await {
                    let (should_recognize, should_translate) = {
                        let mut capture = state.borrow_mut();
                        capture.busy = false;
                        if !capture.session.has_snapshot() {
                            return;
                        }
                        match result {
                            Ok(frame) => {
                                capture.session.select_window_frame(frame);
                                capture.owner = monitor;
                                capture.hovered = None;
                                (
                                    capture.options.auto_recognize,
                                    capture.options.translate && capture.session.is_selected(),
                                )
                            }
                            Err(error) => {
                                capture.message = Some(error.to_string());
                                (false, false)
                            }
                        }
                    };
                    if should_recognize {
                        let _ = handle.update(cx, |_, window, cx| {
                            let _ = this.update(cx, |view, cx| {
                                view.perform(CaptureAction::Recognize, window, cx)
                            });
                        });
                        return;
                    }
                    if should_translate {
                        let _ = handle.update(cx, |_, window, cx| {
                            let _ =
                                this.update(cx, |view, cx| view.translate_screenshot(window, cx));
                        });
                        return;
                    }
                    cx.update(|cx| cx.refresh_windows());
                }
            })
            .detach();
            cx.refresh_windows();
            return;
        }
        let should_recognize = {
            let mut state = self.state.borrow_mut();
            state.session.drag_to(point);
            let ok = state.session.finish_drag().is_ok();
            state.select_owner(point);
            ok && state.options.auto_recognize && state.session.is_selected()
        };
        if should_recognize {
            self.perform(CaptureAction::Recognize, window, cx);
            return;
        }
        if self.state.borrow().options.translate && self.state.borrow().session.is_selected() {
            self.translate_screenshot(window, cx);
            return;
        }
        cx.refresh_windows();
    }
    fn perform(&mut self, action: CaptureAction, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.borrow().busy && action != CaptureAction::Cancel {
            return;
        }
        let outcome = self.state.borrow_mut().session.route(action);
        match outcome {
            Ok(Outcome::Cancelled) => self.close(window, cx),
            Ok(Outcome::RecognitionPlaceholder) => {
                let mode = crate::recognition::configured_settings(cx).default_mode();
                self.recognize(mode, window, cx);
            }
            Ok(Outcome::AnnotationPlaceholder) => {
                let raster = self.state.borrow().session.crop();
                match raster {
                    Ok(raster) => {
                        let background = self.background.clone();
                        let locale = self.locale;
                        self.close(window, cx);
                        crate::editor::launch(raster, background, locale, cx)
                            .detach_and_log_err(cx);
                    }
                    Err(error) => {
                        self.state.borrow_mut().message = Some(error.to_string());
                        cx.refresh_windows();
                    }
                }
            }
            Ok(Outcome::Copy) => {
                let result = self
                    .state
                    .borrow()
                    .session
                    .crop()
                    .and_then(|image| output::copy(&image, native::hwnd(window)?));
                match result {
                    Ok(()) => {
                        self.notice("copied");
                        self.close(window, cx);
                    }
                    Err(error) => {
                        self.state.borrow_mut().message =
                            Some(Catalog::bundled().error(self.locale, &error));
                        cx.refresh_windows();
                    }
                }
            }
            Ok(Outcome::Save) => self.save(window, cx),
            Err(error) => {
                self.state.borrow_mut().message = Some(error.to_string());
                cx.refresh_windows();
            }
        }
    }
    fn recognize(
        &mut self,
        mode: vane_core::recognition::RecognitionMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.state.borrow().busy {
            return;
        }
        let raster = self.state.borrow().session.crop();
        match raster {
            Ok(raster) => {
                let task = crate::recognition::recognize(
                    raster,
                    mode,
                    self.background.clone(),
                    self.locale,
                    cx,
                );
                self.close(window, cx);
                task.detach_and_log_err(cx);
            }
            Err(error) => {
                self.state.borrow_mut().message = Some(error.to_string());
                cx.refresh_windows();
            }
        }
    }
    fn translate_screenshot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.borrow().busy {
            return;
        }
        let raster = self.state.borrow().session.crop();
        match raster {
            Ok(raster) => {
                let task = crate::translation::open(
                    Some(raster),
                    self.background.clone(),
                    self.locale,
                    cx,
                );
                self.close(window, cx);
                task.detach_and_log_err(cx);
            }
            Err(error) => {
                self.state.borrow_mut().message = Some(error.to_string());
                cx.refresh_windows();
            }
        }
    }
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        complete_window_capture(&self.state, window, cx);
        window.remove_window();
    }
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let result = self
            .state
            .borrow()
            .session
            .crop()
            .and_then(|image| Ok((image, native::hwnd(window)? as usize)));
        let (image, owner) = match result {
            Ok(result) => result,
            Err(error) => {
                self.state.borrow_mut().message = Some(error.to_string());
                return;
            }
        };
        self.state.borrow_mut().busy = true;
        let replace_prompt = Catalog::bundled()
            .text(self.locale, "replace_image")
            .to_owned();
        let silent_directory = {
            let state = self.state.borrow();
            (state.options.mode == CaptureMode::Fullscreen
                && state.options.preferences.fullscreen_output == FullscreenOutput::Save)
                .then(|| {
                    state
                        .options
                        .preferences
                        .save_directory
                        .clone()
                        .unwrap_or_else(output::default_save_directory)
                })
        };
        let result = self.background.dispatch(async move {
            if let Some(directory) = silent_directory {
                output::save_silent(&image, &directory)?;
                return Ok(true);
            }
            output::choose_save_path(owner, &replace_prompt).and_then(|path| {
                if let Some(path) = path {
                    output::save(&image, &path)?;
                    Ok(true)
                } else {
                    Ok(false)
                }
            })
        });
        let state = self.state.clone();
        let locale = self.locale;
        cx.spawn(async move |_, cx| {
            if let Ok(result) = result.recv().await {
                cx.update(|cx| {
                    state.borrow_mut().busy = false;
                    match result {
                        Ok(true) => {
                            if state.borrow().options.mode == CaptureMode::Fullscreen
                                && state.borrow().options.preferences.fullscreen_output
                                    == FullscreenOutput::Save
                                && let Some(events) = &state.borrow().options.events
                            {
                                let _ = events.try_send(DesktopEvent::Notice(
                                    Catalog::bundled().text(locale, "saved").into(),
                                ));
                            }
                            close_all(&state, cx)
                        }
                        Ok(false) => {}
                        Err(error) => {
                            state.borrow_mut().message =
                                Some(Catalog::bundled().error(locale, &error))
                        }
                    }
                    cx.refresh_windows();
                });
            }
        })
        .detach();
    }
    fn acquired_window_preview(&mut self) -> Option<(PhysicalRect, Arc<RenderImage>)> {
        let frame = self.state.borrow().session.window_frame().cloned();
        let Some(frame) = frame.filter(|frame| frame.bounds.intersect(self.monitor).is_some())
        else {
            self.window_preview = None;
            return None;
        };
        let cached = self.window_preview.as_ref().is_some_and(|preview| {
            preview.bounds == frame.bounds
                && preview
                    .pixels
                    .upgrade()
                    .is_some_and(|pixels| Arc::ptr_eq(&pixels, &frame.rgba))
        });
        if !cached {
            match crate::preview::render_image(frame.bounds.width, frame.bounds.height, &frame.rgba)
            {
                Ok(image) => {
                    self.window_preview = Some(WindowPreview {
                        bounds: frame.bounds,
                        pixels: Arc::downgrade(&frame.rgba),
                        image,
                    })
                }
                Err(error) => {
                    self.window_preview = None;
                    self.state.borrow_mut().message = Some(error.to_string());
                    return None;
                }
            }
        }
        Some((frame.bounds, self.window_preview.as_ref()?.image.clone()))
    }
    fn rectangle(&self, rect: PhysicalRect, scale: f32) -> gpui::Div {
        div()
            .absolute()
            .left(px(
                (i64::from(rect.x) - i64::from(self.monitor.x)) as f32 / scale
            ))
            .top(px(
                (i64::from(rect.y) - i64::from(self.monitor.y)) as f32 / scale
            ))
            .w(px(rect.width as f32 / scale))
            .h(px(rect.height as f32 / scale))
    }
    fn menu_rect(&self, selection: PhysicalRect, scale: f32) -> PhysicalRect {
        outside_panel(
            selection,
            self.monitor,
            (460. * scale).round() as u32,
            (48. * scale).round() as u32,
            (8. * scale).round() as i32,
        )
        .unwrap_or_else(|| PhysicalRect {
            x: self.monitor.x + 8,
            y: self.monitor.y + 8,
            width: (460. * scale).round() as u32,
            height: (48. * scale).round() as u32,
        })
    }
}
impl Render for Overlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = window.scale_factor();
        let window_preview = self.acquired_window_preview();
        let palette = Palette::for_appearance(Appearance::Light);
        let (selection, selected, owner, cursor, message, busy) = {
            let state = self.state.borrow();
            (
                state.session.selection(),
                state.session.is_selected(),
                state.owner,
                state.cursor,
                state.message.clone(),
                state.busy,
            )
        };
        let weak = cx.weak_entity();
        let mut root = div()
            .size_full()
            .relative()
            .overflow_hidden()
            .track_focus(&self.focus)
            .on_action(cx.listener(|v, _: &ExtractText, w, cx| {
                v.recognize(vane_core::recognition::RecognitionMode::Text, w, cx)
            }))
            .on_action(cx.listener(|v, _: &AutoRecognize, w, cx| {
                v.recognize(vane_core::recognition::RecognitionMode::Auto, w, cx)
            }))
            .on_action(cx.listener(|v, _: &DecodeQr, w, cx| {
                v.recognize(vane_core::recognition::RecognitionMode::Qr, w, cx)
            }))
            .on_action(
                cx.listener(|v, _: &TranslateScreenshot, w, cx| v.translate_screenshot(w, cx)),
            )
            .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, cx| {
                let modifiers = event.keystroke.modifiers;
                let modifiers = vane_core::hotkeys::KeyModifiers {
                    ctrl: modifiers.control,
                    alt: modifiers.alt,
                    shift: modifiers.shift,
                    win: modifiers.platform,
                };
                let action = vane_core::hotkeys::ShortcutAction::LOCAL
                    .into_iter()
                    .find(|action| {
                        vane_core::hotkeys::Shortcut::record(
                            &event.keystroke.key,
                            modifiers,
                            *action,
                        )
                        .ok()
                        .is_some_and(|key| {
                            view.state
                                .borrow()
                                .options
                                .preferences
                                .binding(*action)
                                .as_ref()
                                == Some(&key)
                        })
                    });
                if let Some(action) = action {
                    use vane_core::hotkeys::ShortcutAction;
                    let action = match action {
                        ShortcutAction::Copy => CaptureAction::Copy,
                        ShortcutAction::Save => CaptureAction::Save,
                        ShortcutAction::Recognize => CaptureAction::Recognize,
                        ShortcutAction::Edit => CaptureAction::Annotate,
                        _ => CaptureAction::Cancel,
                    };
                    view.perform(action, window, cx);
                }
            }))
            .child(
                img(self.image.clone())
                    .size_full()
                    .object_fit(gpui::ObjectFit::Fill),
            )
            .when_some(window_preview, |root, (bounds, image)| {
                root.child(
                    self.rectangle(bounds, scale)
                        .id("captured-window-preview")
                        .test_support()
                        .child(img(image).size_full().object_fit(gpui::ObjectFit::Fill)),
                )
            })
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, window, _| {
                        let down = weak.clone();
                        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                            if phase == DispatchPhase::Bubble {
                                let _ = down.update(cx, |view, cx| view.down(event, window, cx));
                            }
                        });
                        let moved = weak.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase == DispatchPhase::Bubble {
                                let _ = moved.update(cx, |view, cx| view.moved(event, window, cx));
                            }
                        });
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                            if phase == DispatchPhase::Bubble {
                                let _ = weak.update(cx, |view, cx| view.up(event, window, cx));
                            }
                        });
                    },
                )
                .absolute()
                .size_full(),
            );
        if selection.is_none()
            && let Some(target) = self.state.borrow().hovered.clone()
        {
            root = root.child(
                self.rectangle(target.bounds, scale)
                    .border_2()
                    .border_color(rgb(0x29cc57)),
            );
            if let Some(bounds) = target.bounds.intersect(self.monitor) {
                root = root.child(
                    div()
                        .absolute()
                        .left(px((bounds.x - self.monitor.x) as f32 / scale))
                        .top(px(
                            ((bounds.y - self.monitor.y) as f32 / scale - 28.).max(4.)
                        ))
                        .rounded_full()
                        .px_3()
                        .py_1()
                        .bg(rgb(0x002107))
                        .text_color(rgb(0xffffff))
                        .text_sm()
                        .child(target.title),
                );
            }
        }
        if let Some(rect) = selection {
            if let Some(clipped) = rect.intersect(self.monitor) {
                for dim in [
                    PhysicalRect::new(
                        self.monitor.x,
                        self.monitor.y,
                        self.monitor.width,
                        (clipped.y - self.monitor.y) as u32,
                    )
                    .ok(),
                    PhysicalRect::new(
                        self.monitor.x,
                        clipped.bottom(),
                        self.monitor.width,
                        (self.monitor.bottom() - clipped.bottom()) as u32,
                    )
                    .ok(),
                    PhysicalRect::new(
                        self.monitor.x,
                        clipped.y,
                        (clipped.x - self.monitor.x) as u32,
                        clipped.height,
                    )
                    .ok(),
                    PhysicalRect::new(
                        clipped.right(),
                        clipped.y,
                        (self.monitor.right() - clipped.right()) as u32,
                        clipped.height,
                    )
                    .ok(),
                ]
                .into_iter()
                .flatten()
                {
                    root = root.child(self.rectangle(dim, scale).bg(rgba(0x00000055)));
                }
                root = root.child(
                    self.rectangle(rect, scale)
                        .border_1()
                        .border_color(rgb(0x29cc57)),
                );
                for handle in handles(rect) {
                    root = root.child(
                        div()
                            .absolute()
                            .left(px((i64::from(handle.x) - i64::from(self.monitor.x)) as f32
                                / scale
                                - 4.))
                            .top(px((i64::from(handle.y) - i64::from(self.monitor.y)) as f32
                                / scale
                                - 4.))
                            .size(px(8.))
                            .bg(rgb(0x29cc57))
                            .border_1()
                            .border_color(rgb(0x002107)),
                    );
                }
                root = root.child(
                    div()
                        .absolute()
                        .left(px((clipped.x - self.monitor.x) as f32 / scale))
                        .top(px(
                            ((clipped.y - self.monitor.y) as f32 / scale - 28.).max(4.)
                        ))
                        .rounded_full()
                        .px_3()
                        .py_1()
                        .bg(rgb(0x002107))
                        .text_color(rgb(0xffffff))
                        .font_family("Consolas")
                        .text_sm()
                        .child(format!("{} × {} px", rect.width, rect.height)),
                );
            } else {
                root = root.child(div().absolute().size_full().bg(rgba(0x00000055)));
            }
            let show_menu = {
                let state = self.state.borrow();
                !state.feedback
                    && (state.options.mode != CaptureMode::Fullscreen
                        || state.options.preferences.fullscreen_output == FullscreenOutput::Menu)
            };
            if selected && owner == self.monitor && show_menu {
                let menu_rect = self.menu_rect(rect, scale);
                let recognition = self.text("recognize");
                let text_label = self.text("extract_text");
                let qr_label = self.text("decode_qr");
                let auto_label = self.text("recognition_auto");
                let translate_label = self.text("key_translate");
                let choices = self.preset_choices.clone();
                let choice_view = cx.weak_entity();
                let menu = div()
                    .absolute()
                    .left(px((menu_rect.x - self.monitor.x) as f32 / scale))
                    .top(px((menu_rect.y - self.monitor.y) as f32 / scale))
                    .h(px(48.))
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .rounded_full()
                    .bg(rgb(0xffffff))
                    .border_1()
                    .border_color(rgb(0xe4e4e4))
                    .shadow_lg()
                    .child(
                        div().debug_selector(|| "recognition-menu".into()).child(
                            DropdownButton::new("recognize-dropdown")
                                .button(
                                    pill("recognize", recognition.clone(), true, palette, cx)
                                        .disabled(busy)
                                        .on_click(cx.listener(|v, _, w, cx| {
                                            v.perform(CaptureAction::Recognize, w, cx)
                                        })),
                                )
                                .dropdown_menu_with_anchor(
                                    Anchor::BottomLeft,
                                    move |menu, _, _| {
                                        let mut menu = menu
                                            .menu(auto_label.clone(), Box::new(AutoRecognize))
                                            .menu(text_label.clone(), Box::new(ExtractText))
                                            .menu(qr_label.clone(), Box::new(DecodeQr));
                                        for (label, mode) in &choices {
                                            let view = choice_view.clone();
                                            let mode = *mode;
                                            menu = menu.item(
                                                gpui_kit::component::menu::PopupMenuItem::new(
                                                    label.clone(),
                                                )
                                                .on_click(move |_, window, cx| {
                                                    let _ = view.update(cx, |view, cx| {
                                                        view.recognize(mode, window, cx)
                                                    });
                                                }),
                                            );
                                        }
                                        menu.menu(
                                            translate_label.clone(),
                                            Box::new(TranslateScreenshot),
                                        )
                                    },
                                ),
                        ),
                    )
                    .child(
                        pill("annotate", self.text("annotate"), false, palette, cx)
                            .disabled(busy)
                            .on_click(
                                cx.listener(|v, _, w, cx| {
                                    v.perform(CaptureAction::Annotate, w, cx)
                                }),
                            ),
                    )
                    .child(
                        icon_pill("copy", IconName::Copy, self.text("copy"), palette, cx)
                            .disabled(busy)
                            .on_click(
                                cx.listener(|v, _, w, cx| v.perform(CaptureAction::Copy, w, cx)),
                            ),
                    )
                    .child(
                        icon_pill("save", IconName::Save, self.text("save"), palette, cx)
                            .disabled(busy)
                            .on_click(
                                cx.listener(|v, _, w, cx| v.perform(CaptureAction::Save, w, cx)),
                            ),
                    )
                    .child(pill("cancel", "×", false, palette, cx).on_click(
                        cx.listener(|v, _, w, cx| v.perform(CaptureAction::Cancel, w, cx)),
                    ));
                root = root.child(menu);
            }
        } else {
            root = root.child(div().absolute().size_full().bg(rgba(0x00000033)));
        }
        if self.monitor.contains(cursor) && !busy {
            let reference = selection.unwrap_or(PhysicalRect {
                x: cursor.x,
                y: cursor.y,
                width: 1,
                height: 1,
            });
            let avoid = selection
                .filter(|_| selected && owner == self.monitor)
                .map(|rect| self.menu_rect(rect, scale));
            if let Some(panel) = vane_core::capture::outside_panel_avoiding(
                reference,
                self.monitor,
                (176. * scale) as u32,
                (132. * scale) as u32,
                (12. * scale) as i32,
                avoid,
            ) {
                let mut magnifier = magnifier_panel()
                    .absolute()
                    .left(px((panel.x - self.monitor.x) as f32 / scale))
                    .top(px((panel.y - self.monitor.y) as f32 / scale));
                for dy in -4..=4 {
                    let mut row = div().flex().justify_center();
                    for dx in -4..=4 {
                        let p = PhysicalPoint {
                            x: cursor.x.saturating_add(dx),
                            y: cursor.y.saturating_add(dy),
                        };
                        let color = self
                            .state
                            .borrow()
                            .session
                            .pixel(p)
                            .unwrap_or([0, 0, 0, 255]);
                        let value = (u32::from(color[0]) << 16)
                            | (u32::from(color[1]) << 8)
                            | u32::from(color[2]);
                        let mut cell = div().size(px(7.)).bg(rgb(value));
                        if dx == 0 && dy == 0 {
                            cell = cell.border_1().border_color(rgb(0x29cc57));
                        }
                        row = row.child(cell);
                    }
                    magnifier = magnifier.child(row);
                }
                if let Some(color) = self.state.borrow().session.pixel(cursor) {
                    magnifier = magnifier
                        .child(format!("{}, {}", cursor.x, cursor.y))
                        .child(format!(
                            "#{:02X}{:02X}{:02X} · {},{},{}",
                            color[0], color[1], color[2], color[0], color[1], color[2]
                        ));
                }
                root = root.child(magnifier);
            }
        }
        if let Some(message) = message {
            root = root.child(
                div()
                    .absolute()
                    .left_4()
                    .bottom_4()
                    .px_4()
                    .py_2()
                    .rounded_full()
                    .bg(rgb(0xffffff))
                    .text_color(rgb(0x002107))
                    .child(message),
            );
        }
        root
    }
}

fn magnifier_panel() -> gpui::Div {
    div()
        .w(px(176.))
        .h(px(132.))
        .p_2()
        .rounded_lg()
        .bg(rgb(0xffffff))
        .text_color(rgb(0x002107))
        .border_1()
        .border_color(rgb(0xe4e4e4))
        .flex()
        .flex_col()
        .gap_1()
        .font_family("Consolas")
        .text_xs()
}

#[cfg(test)]
mod regressions;

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{
        base::Root,
        component::{Theme, ThemeMode},
    };
    use std::cell::Cell;
    use vane_core::theme::ColorContrast;
    #[test]
    fn menu_owner_tracks_secondary_outer_edges_and_monitor_seams() {
        let primary = PhysicalRect::new(0, 0, 100, 100).unwrap();
        let secondary = PhysicalRect::new(-100, 0, 100, 100).unwrap();
        for (start, end, expected) in [
            ((-80, 40), (-60, 0), secondary),
            ((-60, 0), (-80, 40), secondary),
            ((-60, 40), (-100, 20), secondary),
            ((-100, 20), (-60, 40), secondary),
            ((-30, 20), (0, 40), secondary),
            ((0, 20), (30, 40), primary),
            ((-30, 20), (30, 40), primary),
            ((30, 40), (-30, 20), secondary),
        ] {
            let mut state = CaptureWindows::new(
                vec![primary, secondary]
                    .into_iter()
                    .map(|bounds| Frame::new(bounds, vec![255; 100 * 100 * 4].into()).unwrap())
                    .collect(),
            )
            .unwrap();
            let point = |(x, y)| PhysicalPoint { x, y };
            state.session.begin(point(start));
            state.session.drag_to(point(end));
            state.session.finish_drag().unwrap();
            state.select_owner(point(end));
            assert_eq!(state.owner, expected, "{start:?}->{end:?}");
            assert!(
                state
                    .owner
                    .intersect(state.session.selection().unwrap())
                    .is_some()
            );
        }
    }

    struct MagnifierHarness {
        text_color: Rc<Cell<Option<gpui::Hsla>>>,
    }

    impl Render for MagnifierHarness {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let text_color = self.text_color.clone();
            magnifier_panel()
                .child("20, 30")
                .child("#123456 · 18,52,86")
                .child(
                    canvas(
                        |_, _, _| (),
                        move |_, _, window, _| {
                            text_color.set(Some(window.text_style().color));
                        },
                    )
                    .size(px(1.)),
                )
        }
    }

    #[gpui::test]
    fn magnifier_labels_remain_readable_under_kit_root_in_both_themes(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(gpui_kit::init);
        let text_color = Rc::new(Cell::new(None));
        let observed = text_color.clone();
        let (_, cx) = cx.add_window_view(move |window, cx| {
            let view = cx.new(|_| MagnifierHarness {
                text_color: observed,
            });
            Root::new(view, window, cx)
        });
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            cx.update(|window, cx| Theme::change(mode, Some(window), cx));
            text_color.set(None);
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let color = text_color
                .get()
                .expect("magnifier label text style was painted")
                .to_rgb();
            let actual = ((color.r * 255.).round() as u32) << 16
                | ((color.g * 255.).round() as u32) << 8
                | (color.b * 255.).round() as u32;
            assert_eq!(color.a, 1.0);
            assert!(
                actual.contrast(0xffffff) >= 7.0,
                "{mode:?} magnifier text #{actual:06X} on white"
            );
        }
    }

    fn fixture() -> (
        SharedCapture,
        PhysicalRect,
        Arc<RenderImage>,
        Rc<Background>,
    ) {
        let monitor = PhysicalRect::new(0, 0, 600, 400).unwrap();
        let state = Rc::new(RefCell::new(
            CaptureWindows::new(vec![
                Frame::new(monitor, vec![255; 600 * 400 * 4].into()).unwrap(),
            ])
            .unwrap(),
        ));
        state
            .borrow_mut()
            .session
            .select(PhysicalRect::new(20, 20, 100, 80).unwrap())
            .unwrap();
        let image = Arc::new(RenderImage::new(vec![image::Frame::new(
            image::RgbaImage::from_pixel(600, 400, image::Rgba([255, 255, 255, 255])),
        )]));
        (state, monitor, image, Rc::new(Background::new().unwrap()))
    }

    #[gpui::test]
    fn recognition_action_releases_the_frozen_capture(cx: &mut gpui::TestAppContext) {
        assert_window_capture_recognition(cx, vane_core::recognition::RecognitionMode::Text);
    }

    #[gpui::test]
    fn qr_action_hands_off_window_pixels_and_completes_capture(cx: &mut gpui::TestAppContext) {
        assert_window_capture_recognition(cx, vane_core::recognition::RecognitionMode::Qr);
    }
    #[gpui::test]
    fn external_capture_completion_releases_snapshot_and_emits_once(cx: &mut gpui::TestAppContext) {
        let (state, _, _, _) = fixture();
        let (sender, events) = async_channel::unbounded();
        state.borrow_mut().options.events = Some(sender);
        assert!(state.borrow().session.has_snapshot());
        cx.update(|cx| {
            close_all(&state, cx);
            close_all(&state, cx);
        });
        assert!(!state.borrow().session.has_snapshot());
        assert!(state.borrow().windows.is_empty());
        assert!(matches!(events.try_recv(), Ok(DesktopEvent::CaptureEnded)));
        assert!(events.try_recv().is_err());
    }

    fn assert_window_capture_recognition(
        cx: &mut gpui::TestAppContext,
        mode: vane_core::recognition::RecognitionMode,
    ) {
        cx.update(gpui_kit::init);
        let (state, monitor, image, background) = fixture();
        let bounds = PhysicalRect::new(20, 20, 100, 80).unwrap();
        let pixels = vane_core::ports::Raster {
            width: 100,
            height: 80,
            rgba: [17, 34, 51, 255].repeat(100 * 80),
        };
        state
            .borrow_mut()
            .session
            .select_window_frame(Frame::new(bounds, pixels.rgba.clone().into()).unwrap());
        let (events, ended) = async_channel::unbounded();
        state.borrow_mut().options.events = Some(events);
        let state_for_window = state.clone();
        let (_, cx) = cx.add_window_view(move |window, cx| {
            Overlay::new(
                state_for_window,
                background,
                monitor,
                image,
                Locale::English,
                window,
                cx,
            )
        });
        state.borrow_mut().busy = true;
        match mode {
            vane_core::recognition::RecognitionMode::Text => cx.dispatch_action(ExtractText),
            vane_core::recognition::RecognitionMode::Qr => cx.dispatch_action(DecodeQr),
            vane_core::recognition::RecognitionMode::Auto => cx.dispatch_action(AutoRecognize),
            _ => panic!("test helper supports built-in local actions only"),
        }
        assert!(state.borrow().session.has_snapshot());
        assert!(ended.try_recv().is_err());
        state.borrow_mut().busy = false;
        match mode {
            vane_core::recognition::RecognitionMode::Text => cx.dispatch_action(ExtractText),
            vane_core::recognition::RecognitionMode::Qr => cx.dispatch_action(DecodeQr),
            vane_core::recognition::RecognitionMode::Auto => cx.dispatch_action(AutoRecognize),
            _ => panic!("test helper supports built-in local actions only"),
        }
        cx.run_until_parked();
        assert!(!state.borrow().session.has_snapshot());
        assert!(matches!(ended.try_recv(), Ok(DesktopEvent::CaptureEnded)));
        let (actual_mode, actual_pixels) = cx
            .cx
            .update(|cx| crate::recognition::latest_input(cx))
            .expect("real result window owns the captured image");
        assert_eq!(actual_mode, mode);
        assert_eq!((actual_pixels.width, actual_pixels.height), (100, 80));
        assert_eq!(actual_pixels.rgba, pixels.rgba);
        cx.cx.update(|cx| close_all(&state, cx));
        assert!(
            ended.try_recv().is_err(),
            "direct completion plus external close emits one event"
        );
    }

    #[gpui::test]
    fn clicking_the_primary_menu_button_does_not_restart_selection(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_kit::init);
        let (state, monitor, image, background) = fixture();
        let state_for_window = state.clone();
        let (_, cx) = cx.add_window_view(move |window, cx| {
            Overlay::new(
                state_for_window,
                background,
                monitor,
                image,
                Locale::English,
                window,
                cx,
            )
        });
        let bounds = cx
            .debug_bounds("recognition-menu")
            .expect("recognition menu is visible");
        let position = gpui::point(bounds.origin.x + px(20.), bounds.center().y);
        cx.simulate_mouse_move(position, None, gpui::Modifiers::default());
        cx.simulate_click(position, gpui::Modifiers::default());
        assert!(
            !state.borrow().session.has_snapshot(),
            "click at {position:?} in {bounds:?} hands off the image and releases capture"
        );
    }
}
