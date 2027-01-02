//! Independent GPUI image editor. No capture or annotated image is persisted automatically.
use crate::{
    editor_document::EditorDocument,
    native, output,
    shell::{icon_pill, pill},
};
use gpui::{
    AnyWindowHandle, App, Bounds, Context, DispatchPhase, ElementInputHandler, FocusHandle, Global,
    KeyBinding, MouseButton, RenderImage, Task, WeakEntity, Window, canvas, div, img, point,
    prelude::*, px, rgb,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    Disableable,
    button::{ButtonVariants, DropdownButton},
};
use std::{
    collections::BTreeMap,
    rc::Rc,
    sync::{Arc, Mutex},
};
use vane_core::{
    editor::{EditorLifecycle, EditorScene, Filter, Point, RasterExport, Style, Tool},
    i18n::{Catalog, Locale},
    ports::Raster,
    recognition::RecognitionMode,
    runtime::Background,
    theme::Palette,
};

gpui::actions!(
    image_editor,
    [
        Undo,
        Redo,
        DeleteSelection,
        Clear,
        CopyImage,
        SaveImage,
        FinishText,
        TextCopy,
        TextPaste,
        TextSelectAll
    ]
);
/// Final integration registers the real offline recognition implementation here.
pub type RecognitionCallback =
    fn(u64, Raster, RecognitionMode, Rc<Background>, Locale, &mut App) -> Task<anyhow::Result<()>>;
pub struct RecognitionHook(pub RecognitionCallback);
impl Global for RecognitionHook {}

struct ToolControl {
    tool: Tool,
    id: &'static str,
    label: &'static str,
    icon: &'static str,
    shortcut: &'static str,
}

const TOOL_CONTROLS: [ToolControl; 6] = [
    ToolControl {
        tool: Tool::Rectangle,
        id: "tool-rectangle",
        label: "editor_rectangle",
        icon: "▭",
        shortcut: "r",
    },
    ToolControl {
        tool: Tool::Arrow,
        id: "tool-arrow",
        label: "editor_arrow",
        icon: "↗",
        shortcut: "a",
    },
    ToolControl {
        tool: Tool::Pen,
        id: "tool-pen",
        label: "editor_pen",
        icon: "∿",
        shortcut: "p",
    },
    ToolControl {
        tool: Tool::Highlighter,
        id: "tool-highlighter",
        label: "editor_highlighter",
        icon: "━",
        shortcut: "h",
    },
    ToolControl {
        tool: Tool::Text,
        id: "tool-text",
        label: "editor_text",
        icon: "T",
        shortcut: "t",
    },
    ToolControl {
        tool: Tool::Redact,
        id: "tool-redact",
        label: "editor_redact",
        icon: "▧",
        shortcut: "m",
    },
];
struct Editors {
    lifecycle: EditorLifecycle,
    views: BTreeMap<u64, (AnyWindowHandle, WeakEntity<Editor>)>,
    pending: BTreeMap<u64, Option<(Raster, Rc<Background>, Locale)>>,
    styles: [Style; 6],
}
impl Default for Editors {
    fn default() -> Self {
        Self {
            lifecycle: EditorLifecycle::default(),
            views: BTreeMap::new(),
            pending: BTreeMap::new(),
            styles: Tool::ALL.map(Style::for_tool),
        }
    }
}
impl Global for Editors {}

fn image(raster: &Raster) -> anyhow::Result<Arc<RenderImage>> {
    crate::preview::render_image(raster.width, raster.height, &raster.rgba)
}
pub fn launch(
    raster: Raster,
    background: Rc<Background>,
    locale: Locale,
    cx: &mut App,
) -> Task<anyhow::Result<()>> {
    let preview = match image(&raster) {
        Ok(preview) => preview,
        Err(error) => return Task::ready(Err(error)),
    };
    if !cx.has_global::<Editors>() {
        cx.set_global(Editors::default());
    }
    gpui_kit::component::Theme::update(cx, |theme| {
        crate::shell::configure_primary_buttons(
            theme,
            Palette::for_appearance(vane_core::theme::Appearance::Light),
        );
    });
    let stale: Vec<_> = cx
        .global::<Editors>()
        .views
        .iter()
        .filter(|(_, (_, view))| view.upgrade().is_none())
        .map(|(&id, _)| id)
        .collect();
    for id in stale {
        let registry = cx.global_mut::<Editors>();
        registry.views.remove(&id);
        registry.lifecycle.close(id);
    }
    let (id, reused) = cx.global_mut::<Editors>().lifecycle.open();
    if reused && cx.global::<Editors>().pending.contains_key(&id) {
        cx.global_mut::<Editors>()
            .pending
            .insert(id, Some((raster, background, locale)));
        return Task::ready(Ok(()));
    }
    if reused
        && let Some((handle, weak)) = cx.global::<Editors>().views.get(&id).cloned()
        && let Some(view) = weak.upgrade()
    {
        let result = handle.update(cx, |_, window, cx| {
            view.update(cx, |view, cx| view.replace(raster, locale, window, cx));
            native::show(window);
        });
        return Task::ready(result);
    }
    cx.bind_keys([
        KeyBinding::new("ctrl-z", Undo, Some("ImageEditor")),
        KeyBinding::new("ctrl-shift-z", Redo, Some("ImageEditor")),
        KeyBinding::new("ctrl-y", Redo, Some("ImageEditor")),
        KeyBinding::new(
            "delete",
            DeleteSelection,
            Some("ImageEditor && !TextEditing"),
        ),
        KeyBinding::new(
            "ctrl-shift-delete",
            Clear,
            Some("ImageEditor && !TextEditing"),
        ),
        KeyBinding::new("ctrl-c", CopyImage, Some("ImageEditor && !TextEditing")),
        KeyBinding::new("ctrl-s", SaveImage, Some("ImageEditor")),
        KeyBinding::new("escape", FinishText, Some("TextEditing")),
        KeyBinding::new("ctrl-c", TextCopy, Some("TextEditing")),
        KeyBinding::new("ctrl-v", TextPaste, Some("TextEditing")),
        KeyBinding::new("ctrl-a", TextSelectAll, Some("TextEditing")),
    ]);
    cx.global_mut::<Editors>().pending.insert(id, None);
    cx.spawn(async move |cx| {
        let pending = cx.update(|cx| {
            let bounds = Bounds::centered(None, gpui::size(px(1100.), px(760.)), cx);
            gpui_kit::open_window(
                gpui::WindowOptions {
                    window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
                    window_min_size: Some(gpui::size(px(1020.), px(600.))),
                    titlebar: Some(gpui::TitlebarOptions {
                        title: Some("Vane-Snip".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
                move |window, cx| {
                    cx.new(|cx| Editor::new(id, raster, preview, background, locale, window, cx))
                },
            )
        });
        match pending.await {
            Ok((handle, view)) => {
                cx.update(|cx| {
                    if let Some(Some((raster, background, locale))) =
                        cx.global_mut::<Editors>().pending.remove(&id)
                    {
                        let _ = handle.update(cx, |_, window, cx| {
                            view.update(cx, |view, cx| {
                                view.background = background;
                                view.replace(raster, locale, window, cx);
                            });
                        });
                    }
                    cx.global_mut::<Editors>()
                        .views
                        .insert(id, (handle, view.downgrade()));
                });
                Ok(())
            }
            Err(error) => {
                cx.update(|cx| {
                    let registry = cx.global_mut::<Editors>();
                    registry.pending.remove(&id);
                    registry.lifecycle.close(id);
                });
                Err(error)
            }
        }
    })
}

#[derive(Clone, Copy)]
enum DragKind {
    Draw,
    Move,
    Resize(usize),
}
struct Drag {
    before: EditorScene,
    id: u64,
    start: Point,
    kind: DragKind,
}
pub(super) struct TextEditing {
    pub id: u64,
    pub before: EditorScene,
    pub buffer: vane_core::editor::TextBuffer,
    pub anchor: Option<usize>,
    pub caret_affinity: Option<(usize, Point)>,
    pub visual_selection: Option<VisualSelection>,
}
pub(super) struct VisualSelection {
    pub anchor: (usize, Point),
    pub active: (usize, Point),
    pub ranges: Vec<std::ops::Range<usize>>,
}
impl TextEditing {
    pub(super) fn selected_ranges(&self) -> Vec<std::ops::Range<usize>> {
        self.visual_selection
            .as_ref()
            .map(|s| s.ranges.clone())
            .unwrap_or_else(|| vec![self.buffer.selection.clone()])
    }
    pub(super) fn active_index(&self) -> usize {
        self.visual_selection
            .as_ref()
            .map(|s| s.active.0)
            .unwrap_or_else(|| {
                if self.anchor == Some(self.buffer.selection.end) {
                    self.buffer.selection.start
                } else {
                    self.buffer.selection.end
                }
            })
    }
}
#[derive(Clone, Copy)]
enum ExportAction {
    Copy,
    Save,
    Recognize(RecognitionMode),
    Translate,
}
pub struct Editor {
    id: u64,
    pub(super) document: EditorDocument,
    source: Arc<Raster>,
    background: Rc<Background>,
    renderer: Arc<Mutex<RasterExport>>,
    locale: Locale,
    catalog: Catalog,
    preview: Arc<RenderImage>,
    pub(super) focus: FocusHandle,
    pub(super) editing: Option<TextEditing>,
    selected: Option<u64>,
    tool: Tool,
    styles: [Style; 6],
    drag: Option<Drag>,
    text_drag: Option<(usize, Point)>,
    pub(super) stage: Bounds<gpui::Pixels>,
    pub(super) zoom: f32,
    zoom_adjust: f32,
    revision: u64,
    rendering: bool,
    busy: bool,
    error: Option<String>,
    fonts: Vec<String>,
    pub(super) carets: Vec<(usize, Point)>,
    ignore_annotations: bool,
    show_styles: bool,
    preset_choices: Vec<(String, RecognitionMode)>,
}
impl Editor {
    fn new(
        id: u64,
        raster: Raster,
        preview: Arc<RenderImage>,
        background: Rc<Background>,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        crate::recognition::ensure_settings_revision(cx);
        cx.observe_global::<crate::appearance::LiveTheme>(|_, cx| cx.notify())
            .detach();
        cx.observe_global::<crate::recognition::RecognitionSettingsChanged>(|view, cx| {
            view.preset_choices = crate::recognition::preset_choices(cx, view.locale);
            cx.notify();
        })
        .detach();
        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();
        window.focus(&focus, cx);
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            if let Some(view) = weak.upgrade() {
                let id = view.read(cx).id;
                let registry = cx.global_mut::<Editors>();
                registry.views.remove(&id);
                registry.lifecycle.close(id);
            }
            true
        });
        cx.on_release(move |view, cx| {
            if cx.has_global::<Editors>() {
                let registry = cx.global_mut::<Editors>();
                registry.views.remove(&view.id);
                registry.lifecycle.close(view.id);
            }
        })
        .detach();
        let mut view = Self {
            id,
            document: EditorDocument::default(),
            source: Arc::new(raster),
            background,
            renderer: Arc::new(Mutex::new(RasterExport::default())),
            locale,
            catalog: Catalog::bundled(),
            preview,
            focus,
            editing: None,
            selected: None,
            tool: Tool::Rectangle,
            styles: cx.global::<Editors>().styles.clone(),
            drag: None,
            text_drag: None,
            stage: Bounds::default(),
            zoom: 1.,
            zoom_adjust: 1.,
            revision: 0,
            rendering: false,
            busy: false,
            error: None,
            fonts: vec!["Segoe UI".into()],
            carets: Vec::new(),
            ignore_annotations: false,
            show_styles: false,
            preset_choices: crate::recognition::preset_choices(cx, locale),
        };
        view.discover_fonts(cx);
        view
    }
    fn replace(
        &mut self,
        raster: Raster,
        locale: Locale,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match image(&raster) {
            Ok(preview) => {
                self.source = Arc::new(raster);
                self.preview = preview;
                self.document = EditorDocument::default();
                self.locale = locale;
                self.preset_choices = crate::recognition::preset_choices(cx, locale);
                self.styles = cx.global::<Editors>().styles.clone();
                self.selected = None;
                self.editing = None;
                self.drag = None;
                self.revision += 1;
                self.busy = false;
                self.error = None;
                self.zoom_adjust = 1.;
                self.ignore_annotations = false;
                self.show_styles = false;
                window.focus(&self.focus, cx);
                cx.notify();
            }
            Err(error) => self.error = Some(error.to_string()),
        }
    }
    fn text(&self, key: &str) -> String {
        self.catalog.text(self.locale, key).to_owned()
    }
    fn discover_fonts(&mut self, cx: &mut Context<Self>) {
        let renderer = self.renderer.clone();
        let result = cx.background_executor().spawn(async move {
            renderer
                .lock()
                .map_err(|_| anyhow::anyhow!("Font cache unavailable"))
                .map(|mut r| r.font_families())
        });
        cx.spawn(async move |this, cx| {
            if let Ok(fonts) = result.await {
                let _ = this.update(cx, |view, cx| {
                    view.fonts = fonts;
                    cx.notify();
                });
            }
        })
        .detach();
    }
    pub(super) fn changed(&mut self, cx: &mut Context<Self>) {
        self.revision += 1;
        self.error = None;
        self.carets = self
            .editing
            .as_ref()
            .and_then(|e| self.document.scene.node(e.id))
            .map(|node| node.text_carets())
            .unwrap_or_default();
        self.render_preview(cx);
        cx.notify();
    }
    fn render_preview(&mut self, cx: &mut Context<Self>) {
        if self.rendering {
            return;
        }
        self.rendering = true;
        let revision = self.revision;
        let scene = self.document.scene.clone();
        let source = self.source.clone();
        let renderer = self.renderer.clone();
        let editing = self.editing.as_ref().map(|e| e.id);
        let result = cx.background_executor().spawn(async move {
            let mut renderer = renderer
                .lock()
                .map_err(|_| anyhow::anyhow!("Raster cache unavailable"))?;
            let raster = renderer.render(&source, &scene, true)?;
            let carets = editing
                .and_then(|id| scene.node(id))
                .map(|n| renderer.text_carets(n))
                .unwrap_or_default();
            Ok::<_, anyhow::Error>((raster, carets))
        });
        cx.spawn(async move |this, cx| {
            let result = result.await;
            let _ = this.update(cx, |view, cx| {
                view.rendering = false;
                if view.revision == revision {
                    match result {
                        Ok((raster, carets)) => match image(&raster) {
                            Ok(preview) => {
                                view.preview = preview;
                                view.carets = carets;
                            }
                            Err(error) => view.error = Some(error.to_string()),
                        },
                        Err(error) => view.error = Some(error.to_string()),
                    }
                } else {
                    view.render_preview(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn physical(&self, p: gpui::Point<gpui::Pixels>) -> Point {
        Point {
            x: ((f32::from(p.x - self.stage.origin.x)) / self.zoom)
                .clamp(0., self.source.width as f32),
            y: ((f32::from(p.y - self.stage.origin.y)) / self.zoom)
                .clamp(0., self.source.height as f32),
        }
    }
    fn choose_tool(&mut self, tool: Tool, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_text(window, cx);
        self.selected = None;
        self.tool = tool;
        self.styles[tool.index()] = cx.global::<Editors>().styles[tool.index()].clone();
        cx.notify();
    }
    fn down(&mut self, event: &gpui::MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.button != MouseButton::Left || self.busy {
            return;
        }
        window.focus(&self.focus, cx);
        let p = self.physical(event.position);
        if self.editing.is_none()
            && let Some(id) = self.selected
            && let Some(node) = self.document.scene.node(id)
            && let Some(handle) = node
                .handles()
                .iter()
                .position(|h| h.distance(p) < 8. / self.zoom)
        {
            self.finish_text(window, cx);
            self.drag = Some(Drag {
                before: self.document.scene.clone(),
                id,
                start: p,
                kind: DragKind::Resize(handle),
            });
            native::capture_mouse(window);
            return;
        }
        if let Some(edit) = &self.editing
            && self
                .document
                .scene
                .node(edit.id)
                .is_some_and(|node| node.bounds().contains(p, 0.))
        {
            let (byte, position) = self.text_hit(p).unwrap_or((0, p));
            if let Some(edit) = self.editing.as_mut() {
                edit.buffer.selection = byte..byte;
                edit.anchor = None;
                edit.caret_affinity = Some((byte, position));
                edit.visual_selection = None;
            }
            self.text_drag = Some((byte, position));
            native::capture_mouse(window);
            window.notify_text_selection_changed(&self.focus);
            cx.notify();
            return;
        }
        if let Some(id) = self.document.scene.hit_test(p, 5. / self.zoom) {
            if event.click_count >= 2
                && self
                    .document
                    .scene
                    .node(id)
                    .is_some_and(|n| n.tool == Tool::Text)
            {
                self.begin_text(id, window, cx);
                return;
            }
            self.finish_text(window, cx);
            self.selected = Some(id);
            self.tool = self.document.scene.node(id).unwrap().tool;
            self.styles[self.tool.index()] = self.document.scene.node(id).unwrap().style.clone();
            self.drag = Some(Drag {
                before: self.document.scene.clone(),
                id,
                start: p,
                kind: DragKind::Move,
            });
            native::capture_mouse(window);
            cx.notify();
            return;
        }
        self.finish_text(window, cx);
        let before = self.document.scene.clone();
        let style = self.styles[self.tool.index()].clone();
        let second = if self.tool == Tool::Text {
            Point {
                x: (p.x + 320.).min(self.source.width as f32),
                y: p.y + style.font_size * 1.25,
            }
        } else {
            p
        };
        let points = if matches!(self.tool, Tool::Pen | Tool::Highlighter) {
            vec![p]
        } else {
            vec![p, second]
        };
        let id = self
            .document
            .scene
            .insert(self.tool, points, style, String::new());
        self.selected = Some(id);
        if self.tool == Tool::Text {
            self.editing = Some(TextEditing {
                id,
                before,
                buffer: vane_core::editor::TextBuffer::default(),
                anchor: None,
                caret_affinity: None,
                visual_selection: None,
            });
            window.notify_text_input_changed(&self.focus);
            self.changed(cx);
        } else {
            self.drag = Some(Drag {
                before,
                id,
                start: p,
                kind: DragKind::Draw,
            });
            native::capture_mouse(window);
        }
    }
    fn moved(&mut self, event: &gpui::MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let p = self.physical(event.position);
        if let Some(anchor) = self.text_drag {
            let active = self.text_hit(p).unwrap_or(anchor);
            self.select_visual(anchor, active);
            window.notify_text_selection_changed(&self.focus);
            cx.notify();
            return;
        }
        let Some(drag) = &self.drag else {
            return;
        };
        let id = drag.id;
        match drag.kind {
            DragKind::Draw => {
                if let Some(n) = self.document.scene.node_mut(id) {
                    if matches!(n.tool, Tool::Pen | Tool::Highlighter) {
                        if n.points.last().is_none_or(|last| last.distance(p) >= 0.5) {
                            n.points.push(p);
                        }
                    } else {
                        n.points[1] = p;
                    }
                }
            }
            DragKind::Move => {
                self.document.scene = drag.before.clone();
                self.document.scene.translate(
                    id,
                    Point {
                        x: p.x - drag.start.x,
                        y: p.y - drag.start.y,
                    },
                );
            }
            DragKind::Resize(handle) => {
                self.document.scene = drag.before.clone();
                self.document.scene.resize(id, handle, p);
            }
        }
        self.changed(cx);
    }
    fn up(&mut self, event: &gpui::MouseUpEvent, cx: &mut Context<Self>) {
        if event.button == MouseButton::Left && self.text_drag.take().is_some() {
            native::release_mouse();
        }
        if event.button == MouseButton::Left
            && let Some(drag) = self.drag.take()
        {
            native::release_mouse();
            self.document.commit(drag.before);
            if let Some(node) = self.document.scene.node(drag.id) {
                self.styles[node.tool.index()] = node.style.clone();
            }
            self.changed(cx);
        }
    }
    fn begin_text(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_text(window, cx);
        self.selected = Some(id);
        self.tool = Tool::Text;
        let node = self.document.scene.node(id).unwrap();
        self.styles[Tool::Text.index()] = node.style.clone();
        self.editing = Some(TextEditing {
            id,
            before: self.document.scene.clone(),
            buffer: vane_core::editor::TextBuffer::new(node.text.clone()),
            anchor: None,
            caret_affinity: None,
            visual_selection: None,
        });
        window.notify_text_input_changed(&self.focus);
        self.changed(cx);
    }
    pub(super) fn finish_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.text_drag.take().is_some() {
            native::release_mouse();
        }
        if let Some(drag) = self.drag.take() {
            native::release_mouse();
            self.document.commit(drag.before);
        }
        if let Some(edit) = self.editing.take() {
            if self
                .document
                .scene
                .node(edit.id)
                .is_some_and(|n| n.text.is_empty())
            {
                self.document.scene.delete(edit.id);
                self.selected = None;
            }
            self.document.commit(edit.before);
            window.notify_text_input_changed(&self.focus);
            self.changed(cx);
        }
    }
    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing.is_some() {
            return;
        }
        self.finish_text(window, cx);
        if let Some(id) = self.selected.take() {
            self.document.edit(|s| s.delete(id));
            self.changed(cx);
        }
    }
    fn style_change(&mut self, change: impl FnOnce(&mut Style), cx: &mut Context<Self>) {
        let mut style = self.styles[self.tool.index()].clone();
        change(&mut style);
        style = style.normalized();
        self.styles[self.tool.index()] = style.clone();
        cx.global_mut::<Editors>().styles[self.tool.index()] = style.clone();
        if let Some(id) = self.selected {
            if self.editing.is_some() {
                self.document.scene.set_style(id, style);
            } else {
                self.document.edit(|s| s.set_style(id, style));
            }
        }
        self.changed(cx);
    }
    fn pin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pinned = !cx.global::<Editors>().lifecycle.is_pinned(self.id);
        match set_topmost(window, pinned) {
            Ok(()) => {
                cx.global_mut::<Editors>().lifecycle.pin(self.id, pinned);
                cx.notify();
            }
            Err(error) => self.error = Some(error.to_string()),
        }
    }
    fn export(&mut self, action: ExportAction, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let request = if matches!(action, ExportAction::Recognize(_)) {
            Some(crate::recognition::begin_input(cx))
        } else {
            None
        };
        let translation_request =
            matches!(action, ExportAction::Translate).then(|| crate::translation::begin_input(cx));
        self.finish_text(window, cx);
        if let Some(drag) = self.drag.take() {
            native::release_mouse();
            self.document.commit(drag.before);
        }
        let owner = if matches!(action, ExportAction::Recognize(_) | ExportAction::Translate) {
            0
        } else {
            match native::hwnd(window) {
                Ok(owner) => owner as usize,
                Err(error) => {
                    self.error = Some(error.to_string());
                    return;
                }
            }
        };
        self.busy = true;
        self.error = None;
        let source = self.source.clone();
        let scene = self.document.scene.clone();
        let renderer = self.renderer.clone();
        let visible = !matches!(action, ExportAction::Recognize(_) | ExportAction::Translate)
            || !self.ignore_annotations;
        let replace_prompt = self.text("replace_image");
        let result = self.background.dispatch(async move {
            let raster = renderer
                .lock()
                .map_err(|_| anyhow::anyhow!("Raster cache unavailable"))?
                .render(&source, &scene, visible)?;
            match action {
                ExportAction::Copy => {
                    output::copy(&raster, owner as windows_sys::Win32::Foundation::HWND)?;
                    Ok::<_, anyhow::Error>(None)
                }
                ExportAction::Save => {
                    if let Some(path) = output::choose_save_path(owner, &replace_prompt)? {
                        output::save(&raster, &path)?;
                    }
                    Ok(None)
                }
                ExportAction::Recognize(_) => Ok(Some(raster)),
                ExportAction::Translate => Ok(Some(raster)),
            }
        });
        #[cfg(test)]
        let result = if cx.has_global::<tests::ReviewExportGate>() {
            let gate = cx.global_mut::<tests::ReviewExportGate>();
            if let Some(delivery) = gate.delivery.take() {
                gate.worker = Some(result);
                delivery
            } else {
                result
            }
        } else {
            result
        };
        cx.spawn(async move |this, cx| {
            let result = result.recv().await;
            let _ = this.update(cx, |view, cx| {
                view.busy = false;
                if request.is_some_and(|request| !crate::recognition::is_current_input(request, cx))
                    || translation_request
                        .is_some_and(|request| !crate::translation::is_current_input(request, cx))
                {
                    cx.notify();
                    return;
                }
                match result {
                    Ok(Ok(Some(raster))) => {
                        if matches!(action, ExportAction::Translate) {
                            crate::translation::open_input(
                                translation_request.expect("translation request"),
                                Some(raster),
                                view.background.clone(),
                                view.locale,
                                cx,
                            )
                            .detach_and_log_err(cx);
                            cx.notify();
                            return;
                        }
                        if let (ExportAction::Recognize(mode), Some(request)) = (action, request) {
                            if let Some(hook) = cx.try_global::<RecognitionHook>().map(|h| h.0) {
                                let task = hook(
                                    request,
                                    raster,
                                    mode,
                                    view.background.clone(),
                                    view.locale,
                                    cx,
                                );
                                cx.spawn(async move |this, cx| {
                                    if let Err(error) = task.await {
                                        let _ = this.update(cx, |view, cx| {
                                            if crate::recognition::is_current_input(request, cx) {
                                                view.error = Some(error.to_string());
                                                cx.notify();
                                            }
                                        });
                                    }
                                })
                                .detach();
                            } else {
                                view.error = Some(view.text("editor_recognition_unavailable"));
                            }
                        }
                    }
                    Ok(Ok(None)) => {}
                    Ok(Err(error)) => view.error = Some(view.catalog.error(view.locale, &error)),
                    Err(error) => view.error = Some(error.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
fn set_topmost(window: &Window, pinned: bool) -> anyhow::Result<()> {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let hwnd = native::hwnd(window)?;
    anyhow::ensure!(
        unsafe {
            SetWindowPos(
                hwnd,
                if pinned { HWND_TOPMOST } else { HWND_NOTOPMOST },
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )
        } != 0,
        "Cannot change editor pin state: {}",
        std::io::Error::last_os_error()
    );
    Ok(())
}

/// Opt-in native acceptance harness; fixtures and captures stay in ignored evidence storage.
pub fn smoke(background: Rc<Background>, locale: Locale, cx: &mut App) -> Task<anyhow::Result<()>> {
    fn fixture(width: u32, height: u32) -> Raster {
        let mut rgba = vec![255; (width * height * 4) as usize];
        for y in 0..height {
            for x in 0..width {
                let i = ((y * width + x) * 4) as usize;
                let shade = if x > width * 2 / 3 {
                    if (x / 8 + y / 8) % 2 == 0 { 40 } else { 225 }
                } else {
                    250
                };
                rgba[i..i + 3].fill(shade);
            }
        }
        Raster {
            width,
            height,
            rgba,
        }
    }
    let first = launch(fixture(640, 360), background.clone(), locale, cx);
    let queued = launch(fixture(800, 420), background.clone(), locale, cx);
    cx.spawn(async move|cx|{
        queued.await?;first.await?;
        cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
        let (id,handle,view)=cx.update(|cx|{
            anyhow::ensure!(cx.windows().len()==1,"Concurrent unpinned launches opened multiple native windows");
            let registry=cx.global::<Editors>();let (&id,(handle,weak))=registry.views.iter().next().ok_or_else(||anyhow::anyhow!("Editor registry is empty"))?;
            let view=weak.upgrade().ok_or_else(||anyhow::anyhow!("Editor view was released early"))?;
            anyhow::ensure!(view.read(cx).source.width==800,"Queued capture did not replace the reusable editor");
            Ok::<_,anyhow::Error>((id,*handle,view))
        })?;
        cx.update(|cx|handle.update(cx,|_,window,cx|{
            view.update(cx,|v,cx|{
                v.document.edit(|scene|{
                    scene.insert(Tool::Rectangle,vec![Point{x:60.,y:70.},Point{x:240.,y:190.}],Style::default(),String::new());
                    scene.insert(Tool::Arrow,vec![Point{x:290.,y:80.},Point{x:490.,y:160.}],Style{color:[41,204,87,255],width:6.,..Style::default()},String::new());
                    scene.insert(Tool::Pen,vec![Point{x:70.,y:250.},Point{x:100.,y:220.},Point{x:190.,y:270.},Point{x:220.,y:230.}],Style{color:[32,126,235,255],width:6.,..Style::default()},String::new());
                    scene.insert(Tool::Highlighter,vec![Point{x:300.,y:240.},Point{x:470.,y:240.},Point{x:385.,y:190.},Point{x:385.,y:300.}],Style::for_tool(Tool::Highlighter),String::new());
                    scene.insert(Tool::Text,vec![Point{x:50.,y:330.},Point{x:760.,y:400.}],Style{color:[0,0,0,255],font_size:28.,..Style::default()},"Vane-Snip · 你好 😀".into());
                    scene.insert(Tool::Redact,vec![Point{x:560.,y:60.},Point{x:730.,y:140.}],Style{block:16,..Style::default()},String::new());
                    scene.insert(Tool::Redact,vec![Point{x:560.,y:180.},Point{x:730.,y:260.}],Style{filter:Filter::Blur,radius:8.,..Style::default()},String::new());
                });v.style_change(|s|s.color=[20,60,200,255],cx);v.choose_tool(Tool::Highlighter,window,cx);v.style_change(|s|s.opacity=0.45,cx);v.pin(window,cx);v.changed(cx);
            });
            let hwnd=native::hwnd(window)?;
            anyhow::ensure!(unsafe{windows_sys::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd,windows_sys::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE)} & windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_TOPMOST as isize !=0,"Pinned native editor lacks WS_EX_TOPMOST");
            Ok::<_,anyhow::Error>(())
        }))??;
        cx.update(|cx|launch(fixture(480,270),background.clone(),locale,cx)).await?;
        cx.update(|cx|{anyhow::ensure!(cx.windows().len()==2,"Pin did not preserve the first native editor");anyhow::ensure!(cx.global::<Editors>().lifecycle.is_pinned(id),"Pinned session lost state");let other=cx.global::<Editors>().views.iter().find(|(other,_)|**other!=id).and_then(|(_,(_,v))|v.upgrade()).ok_or_else(||anyhow::anyhow!("New editor is missing"))?;anyhow::ensure!(other.read(cx).styles[Tool::Rectangle.index()].color==[20,60,200,255]&&other.read(cx).styles[Tool::Highlighter.index()].opacity==0.45,"Per-tool styles were not remembered across windows");Ok::<_,anyhow::Error>(())})?;
        cx.background_executor().timer(std::time::Duration::from_millis(1500)).await;
        let (source,scene,renderer,source_weak)=cx.update(|cx|{let v=view.read(cx);(v.source.clone(),v.document.scene.clone(),v.renderer.clone(),Arc::downgrade(&v.source))});
        let result=background.dispatch(async move{let raster=renderer.lock().map_err(|_|anyhow::anyhow!("Raster cache unavailable"))?.render(&source,&scene,true)?;anyhow::ensure!(raster.width==800&&raster.height==420,"Native editor export changed physical dimensions");output::save(&raster,std::path::Path::new("target/implementation-evidence/editor-original-size.png"))});
        result.recv().await??;
        cx.update(|cx|handle.update(cx,|_,window,_|{let hwnd=native::hwnd(window)?;anyhow::ensure!(unsafe{windows_sys::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd,windows_sys::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE)} & windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_TOPMOST as isize !=0,"Native pin was lost after opening the second editor");native::show(window);Ok::<_,anyhow::Error>(())}))??;
        cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
        let (capture,scale,stage,zoom)=cx.update(|cx|handle.update(cx,|_,window,cx|crate::editor_native::capture_client(window).map(|capture|(capture,window.scale_factor(),view.read(cx).stage,view.read(cx).zoom))))??;
        output::save(&capture,std::path::Path::new("target/implementation-evidence/editor-native.png"))?;
        let pen_left=(f32::from(stage.origin.x)+65.*zoom)*scale;
        let pen_right=(f32::from(stage.origin.x)+225.*zoom)*scale;
        let pen_top=(f32::from(stage.origin.y)+215.*zoom)*scale;
        let pen_bottom=(f32::from(stage.origin.y)+280.*zoom)*scale;
        eprintln!("Native color ROI {pen_left}..{pen_right}, {pen_top}..{pen_bottom}; stage {stage:?}; scale {scale}, zoom {zoom}");
        anyhow::ensure!(capture.rgba.as_chunks::<4>().0.iter().enumerate().any(|(i,p)|{let x=(i%capture.width as usize)as f32;let y=(i/capture.width as usize)as f32;x>=pen_left&&x<=pen_right&&y>=pen_top&&y<=pen_bottom&&p[0].abs_diff(32)<=2&&p[1].abs_diff(126)<=2&&p[2].abs_diff(235)<=2}),"Native canvas changed blue pen into another color");
        anyhow::ensure!(capture.rgba.as_chunks::<4>().0.iter().take(capture.width as usize*(52.*scale).ceil() as usize).any(|p|p[0].abs_diff(41)<=2&&p[1].abs_diff(204)<=2&&p[2].abs_diff(87)<=2),"Native editor header primary capsule did not paint action green");
        for (name, preference) in [("light", vane_core::theme::ThemePreference::Light), ("dark", vane_core::theme::ThemePreference::Dark), ("system", vane_core::theme::ThemePreference::System)] {
            cx.update(|cx| cx.set_global(crate::appearance::LiveTheme(preference)));
            cx.background_executor().timer(std::time::Duration::from_millis(200)).await;
            let (capture, scale, system) = cx.update(|cx| handle.update(cx, |_, window, _| {
                crate::editor_native::capture_client(window).map(|capture| (capture, window.scale_factor(), window.appearance()))
            }))??;
            let dark = preference == vane_core::theme::ThemePreference::Dark || preference == vane_core::theme::ThemePreference::System && matches!(system, gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark);
            let expected = if dark { [16, 18, 20] } else { [255, 255, 255] };
            let pixels = capture.width as usize * (52. * scale).floor() as usize;
            anyhow::ensure!(capture.rgba.as_chunks::<4>().0.iter().take(pixels).filter(|p| p[..3].iter().zip(expected).all(|(a,b)| a.abs_diff(b) <= 2)).count() > pixels / 4, "Native editor {name} header did not follow the shared preference");
            output::save(&capture, std::path::Path::new(&format!("target/implementation-evidence/editor-theme-{name}.png")))?;
            eprintln!("Native editor theme {name} passed; actual system {system:?}");
        }
        let frame_bounds = vane_core::capture::PhysicalRect::new(0, 0, 600, 400)?;
        let frame = vane_core::capture::Frame::new(frame_bounds, [17,101,231,255].repeat(600*400).into())?;
        let overlays = cx.update(|cx| crate::overlay::launch_with_options(vec![frame],background.clone(),locale,crate::overlay::CaptureOptions::default(),cx)).await?;
        cx.update(|cx| {overlays.borrow_mut().session.select(frame_bounds)?;cx.refresh_windows();Ok::<_,anyhow::Error>(())})?;
        cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
        let overlay_handle=overlays.borrow().windows[0];
        let overlay_capture=cx.update(|cx|overlay_handle.update(cx,|_,window,_|crate::editor_native::capture_client(window)))??;
        output::save(&overlay_capture,std::path::Path::new("target/implementation-evidence/capture-native-color.png"))?;
        let center=((overlay_capture.height/2*overlay_capture.width+overlay_capture.width/2)*4)as usize;
        anyhow::ensure!(overlay_capture.rgba[center..center+3].iter().zip([17,101,231]).all(|(actual,expected)|actual.abs_diff(expected)<=2),"Capture preview swapped source color channels: {:?}",&overlay_capture.rgba[center..center+4]);
        anyhow::ensure!(overlays.borrow().session.crop()?.rgba[..4]==[17,101,231,255],"Preview conversion changed capture output pixels");
        cx.update(|cx|crate::overlay::close_all(&overlays,cx));
        drop(overlays);
        cx.update(|cx|{let handles:Vec<_>=cx.global::<Editors>().views.values().map(|(h,_)|*h).collect();for handle in handles{let _=handle.update(cx,|_,window,_|window.remove_window());}});
        drop(view);
        cx.background_executor().timer(std::time::Duration::from_millis(200)).await;
        cx.update(|cx|{anyhow::ensure!(cx.windows().is_empty(),"Closing editors left native windows alive");anyhow::ensure!(cx.global::<Editors>().lifecycle.count()==0,"Closing editors retained scene sessions");Ok::<_,anyhow::Error>(())})?;
        anyhow::ensure!(source_weak.upgrade().is_none(),"Closing editor retained original screenshot memory");
        eprintln!("Native editor: coalesced reuse, pin WS_EX_TOPMOST, new window, seven objects / six tools, original-size export, native paint, close/release verified");
        Ok(())
    })
}

fn editor_button(
    id: &'static str,
    label: impl Into<gpui::SharedString>,
    active: bool,
    palette: Palette,
    cx: &App,
) -> gpui_kit::component::button::Button {
    let button = pill(id, label, false, palette, cx);
    if active {
        button.bg(rgb(palette.active_tab)).custom(
            gpui_kit::component::button::ButtonCustomVariant::new(cx)
                .color(rgb(palette.active_tab).into())
                .foreground(rgb(palette.active_ink).into())
                .hover(rgb(0x202020).into())
                .active(rgb(0x202020).into())
                .shadow(false),
        )
    } else {
        button
    }
}
impl Editor {
    fn styles_bar(&self, palette: Palette, cx: &Context<Self>) -> gpui::Div {
        use gpui_kit::component::{
            button::Button,
            menu::{DropdownMenu, PopupMenuItem},
        };
        let style = &self.styles[self.tool.index()];
        let mut bar = div()
            .debug_selector(|| "editor-style-popover".into())
            .occlude()
            .flex()
            .items_center()
            .gap_1()
            .px_3()
            .py_2()
            .rounded_full()
            .bg(rgb(palette.canvas))
            .border_1()
            .border_color(rgb(palette.border))
            .shadow_md();
        if self.tool != Tool::Redact {
            for (index, color) in [
                [238, 64, 64, 255],
                [41, 204, 87, 255],
                [32, 126, 235, 255],
                [255, 211, 44, 255],
                [0, 0, 0, 255],
                [255, 255, 255, 255],
            ]
            .into_iter()
            .enumerate()
            {
                let c = u32::from(color[0]) << 16 | u32::from(color[1]) << 8 | u32::from(color[2]);
                bar = bar.child(
                    Button::new(("editor-color", index))
                        .label("●")
                        .text_color(rgb(c))
                        .rounded_full()
                        .on_click(
                            cx.listener(move |v, _, _, cx| v.style_change(|s| s.color = color, cx)),
                        ),
                );
            }
        }
        if matches!(
            self.tool,
            Tool::Rectangle | Tool::Arrow | Tool::Pen | Tool::Highlighter
        ) {
            bar = bar
                .child(
                    editor_button("width-less", "−", false, palette, cx)
                        .on_click(cx.listener(|v, _, _, cx| v.style_change(|s| s.width -= 1., cx))),
                )
                .child(div().text_sm().child(format!(
                    "{} {:.0}px",
                    self.text("editor_width"),
                    style.width
                )))
                .child(
                    editor_button("width-more", "+", false, palette, cx)
                        .on_click(cx.listener(|v, _, _, cx| v.style_change(|s| s.width += 1., cx))),
                );
        }
        if self.tool == Tool::Highlighter {
            bar = bar
                .child(
                    editor_button("opacity-less", "−", false, palette, cx).on_click(
                        cx.listener(|v, _, _, cx| v.style_change(|s| s.opacity -= 0.05, cx)),
                    ),
                )
                .child(
                    div()
                        .text_sm()
                        .child(format!("{:.0}%", style.opacity * 100.)),
                )
                .child(
                    editor_button("opacity-more", "+", false, palette, cx).on_click(
                        cx.listener(|v, _, _, cx| v.style_change(|s| s.opacity += 0.05, cx)),
                    ),
                );
        }
        if self.tool == Tool::Text {
            let families = self.fonts.clone();
            let weak = cx.weak_entity();
            bar = bar
                .child(
                    editor_button("editor-font", style.font.clone(), false, palette, cx)
                        .dropdown_menu(move |mut menu, _, _| {
                            menu = menu.scrollable(true).max_h(px(320.));
                            for font in &families {
                                let weak = weak.clone();
                                let name = font.clone();
                                menu = menu.item(PopupMenuItem::new(font.clone()).on_click(
                                    move |_, _, cx| {
                                        let _ = weak.update(cx, |view, cx| {
                                            view.style_change(|s| s.font = name.clone(), cx)
                                        });
                                    },
                                ));
                            }
                            menu
                        }),
                )
                .child(
                    editor_button("font-less", "−", false, palette, cx).on_click(
                        cx.listener(|v, _, _, cx| v.style_change(|s| s.font_size -= 2., cx)),
                    ),
                )
                .child(div().text_sm().child(format!("{:.0}px", style.font_size)))
                .child(
                    editor_button("font-more", "+", false, palette, cx).on_click(
                        cx.listener(|v, _, _, cx| v.style_change(|s| s.font_size += 2., cx)),
                    ),
                );
        }
        if self.tool == Tool::Redact {
            bar = bar
                .child(
                    editor_button(
                        "mosaic-mode",
                        self.text("editor_mosaic"),
                        style.filter == Filter::Mosaic,
                        palette,
                        cx,
                    )
                    .on_click(
                        cx.listener(|v, _, _, cx| {
                            v.style_change(|s| s.filter = Filter::Mosaic, cx)
                        }),
                    ),
                )
                .child(
                    editor_button(
                        "blur-mode",
                        self.text("editor_blur"),
                        style.filter == Filter::Blur,
                        palette,
                        cx,
                    )
                    .on_click(
                        cx.listener(|v, _, _, cx| v.style_change(|s| s.filter = Filter::Blur, cx)),
                    ),
                );
            let value = if style.filter == Filter::Mosaic {
                style.block as f32
            } else {
                style.radius
            };
            bar = bar
                .child(
                    editor_button("filter-less", "−", false, palette, cx).on_click(cx.listener(
                        |v, _, _, cx| {
                            v.style_change(
                                |s| {
                                    if s.filter == Filter::Mosaic {
                                        s.block = s.block.saturating_sub(2)
                                    } else {
                                        s.radius -= 1.
                                    }
                                },
                                cx,
                            )
                        },
                    )),
                )
                .child(div().text_sm().child(format!(
                    "{} {:.0}px",
                    self.text(if style.filter == Filter::Mosaic {
                        "editor_block"
                    } else {
                        "editor_radius"
                    }),
                    value
                )))
                .child(
                    editor_button("filter-more", "+", false, palette, cx).on_click(cx.listener(
                        |v, _, _, cx| {
                            v.style_change(
                                |s| {
                                    if s.filter == Filter::Mosaic {
                                        s.block += 2
                                    } else {
                                        s.radius += 1.
                                    }
                                },
                                cx,
                            )
                        },
                    )),
                );
        }
        bar
    }
}
impl Editor {
    fn recognition_menu(&self, palette: Palette, cx: &Context<Self>) -> DropdownButton {
        use gpui_kit::component::menu::PopupMenuItem;
        let menu_weak = cx.weak_entity();
        let ignore = self.ignore_annotations;
        let recognize_text = self.text("editor_recognize_text");
        let recognize_qr = self.text("editor_recognize_qr");
        let recognize_auto = self.text("recognition_auto");
        let choices = self.preset_choices.clone();
        let translate = self.text("key_translate");
        let ignore_label = self.text("editor_ignore_annotations");
        DropdownButton::new("editor-recognition-dropdown")
            .button(
                pill(
                    "editor-recognize",
                    self.text("editor_recognize"),
                    true,
                    palette,
                    cx,
                )
                .disabled(self.busy)
                .on_click(cx.listener(|v, _, w, cx| {
                    let mode = crate::recognition::configured_settings(cx).default_mode();
                    v.export(ExportAction::Recognize(mode), w, cx)
                })),
            )
            .dropdown_menu(move |menu, _, _| {
                let text = menu_weak.clone();
                let auto = menu_weak.clone();
                let qr = menu_weak.clone();
                let toggle = menu_weak.clone();
                let translation = menu_weak.clone();
                let mut menu = menu
                    .item(
                        PopupMenuItem::new(recognize_auto.clone()).on_click(move |_, w, cx| {
                            let _ = auto.update(cx, |v, cx| {
                                v.export(ExportAction::Recognize(RecognitionMode::Auto), w, cx)
                            });
                        }),
                    )
                    .item(
                        PopupMenuItem::new(recognize_text.clone()).on_click(move |_, w, cx| {
                            let _ = text.update(cx, |v, cx| {
                                v.export(ExportAction::Recognize(RecognitionMode::Text), w, cx)
                            });
                        }),
                    )
                    .item(
                        PopupMenuItem::new(recognize_qr.clone()).on_click(move |_, w, cx| {
                            let _ = qr.update(cx, |v, cx| {
                                v.export(ExportAction::Recognize(RecognitionMode::Qr), w, cx)
                            });
                        }),
                    );
                for (label, mode) in &choices {
                    let choice = menu_weak.clone();
                    let mode = *mode;
                    menu =
                        menu.item(PopupMenuItem::new(label.clone()).on_click(move |_, w, cx| {
                            let _ = choice
                                .update(cx, |v, cx| v.export(ExportAction::Recognize(mode), w, cx));
                        }));
                }
                menu.item(
                    PopupMenuItem::new(translate.clone()).on_click(move |_, w, cx| {
                        let _ = translation
                            .update(cx, |v, cx| v.export(ExportAction::Translate, w, cx));
                    }),
                )
                .separator()
                .item(
                    PopupMenuItem::new(ignore_label.clone())
                        .checked(ignore)
                        .on_click(move |_, _, cx| {
                            let _ = toggle.update(cx, |v, cx| {
                                v.ignore_annotations = !v.ignore_annotations;
                                cx.notify();
                            });
                        }),
                )
            })
    }

    fn toolbar(&self, window: &Window, palette: Palette, cx: &Context<Self>) -> gpui::Div {
        use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
        let weak = cx.weak_entity();
        let mut dock = div()
            .debug_selector(|| "editor-tool-dock".into())
            .occlude()
            .relative()
            .flex()
            .items_center()
            .gap_1()
            .p_2()
            .rounded_full()
            .bg(rgb(palette.canvas))
            .border_1()
            .border_color(rgb(palette.border))
            .shadow_lg();
        for control in &TOOL_CONTROLS {
            let tool = control.tool;
            let hint = format!(
                "{} · {}",
                self.text(control.label),
                control.shortcut.to_uppercase()
            );
            dock = dock.child(
                editor_button(control.id, control.icon, self.tool == tool, palette, cx)
                    .tooltip(hint)
                    .disabled(self.busy)
                    .on_click(cx.listener(move |v, _, w, cx| v.choose_tool(tool, w, cx))),
            );
        }
        let zoom_view = weak.clone();
        let more_view = weak.clone();
        let delete_label = self.text("editor_delete");
        let clear_label = self.text("editor_clear");
        let can_delete = self.selected.is_some() && self.editing.is_none();
        let can_clear = !self.document.scene.nodes.is_empty();
        let zoom_label = self.text("editor_fit");
        let actions = div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                editor_button("editor-undo", "↶", false, palette, cx)
                    .disabled(!self.document.can_undo())
                    .on_click(cx.listener(|v, _, w, cx| {
                        v.finish_text(w, cx);
                        v.document.undo();
                        v.selected = None;
                        v.changed(cx);
                    })),
            )
            .child(
                editor_button("editor-redo", "↷", false, palette, cx)
                    .disabled(!self.document.can_redo())
                    .on_click(cx.listener(|v, _, w, cx| {
                        v.finish_text(w, cx);
                        v.document.redo();
                        v.selected = None;
                        v.changed(cx);
                    })),
            )
            .child(
                div().debug_selector(|| "editor-zoom-menu".into()).child(
                    editor_button(
                        "editor-zoom",
                        format!("{:.0}% ▾", self.zoom * window.scale_factor() * 100.),
                        false,
                        palette,
                        cx,
                    )
                    .dropdown_menu(move |menu, _, _| {
                        let out = zoom_view.clone();
                        let fit = zoom_view.clone();
                        let zoom_in = zoom_view.clone();
                        menu.item(PopupMenuItem::new("−").on_click(move |_, _, cx| {
                            let _ = out.update(cx, |v, cx| {
                                v.zoom_adjust = (v.zoom_adjust / 1.2).max(0.2);
                                cx.notify();
                            });
                        }))
                        .item(
                            PopupMenuItem::new(zoom_label.clone()).on_click(move |_, _, cx| {
                                let _ = fit.update(cx, |v, cx| {
                                    v.zoom_adjust = 1.;
                                    cx.notify();
                                });
                            }),
                        )
                        .item(PopupMenuItem::new("+").on_click(move |_, _, cx| {
                            let _ = zoom_in.update(cx, |v, cx| {
                                v.zoom_adjust = (v.zoom_adjust * 1.2).min(4.);
                                cx.notify();
                            });
                        }))
                    }),
                ),
            )
            .child(
                div().debug_selector(|| "editor-more-menu".into()).child(
                    editor_button(
                        "editor-more",
                        format!("{} ▾", self.text("editor_more")),
                        false,
                        palette,
                        cx,
                    )
                    .dropdown_menu(move |menu, _, _| {
                        let delete = more_view.clone();
                        let clear = more_view.clone();
                        menu.item(
                            PopupMenuItem::new(delete_label.clone())
                                .disabled(!can_delete)
                                .on_click(move |_, w, cx| {
                                    let _ = delete.update(cx, |v, cx| v.delete(w, cx));
                                }),
                        )
                        .item(
                            PopupMenuItem::new(clear_label.clone())
                                .disabled(!can_clear)
                                .on_click(move |_, w, cx| {
                                    let _ = clear.update(cx, |v, cx| {
                                        v.finish_text(w, cx);
                                        v.document.edit(EditorScene::clear);
                                        v.selected = None;
                                        v.changed(cx);
                                    });
                                }),
                        )
                    }),
                ),
            );
        dock = dock
            .child(
                div().debug_selector(|| "editor-style-toggle".into()).child(
                    editor_button(
                        "editor-styles",
                        self.text("editor_styles"),
                        self.show_styles,
                        palette,
                        cx,
                    )
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.show_styles = !v.show_styles;
                        cx.notify();
                    })),
                ),
            )
            .child(actions)
            .when(self.show_styles, |dock| {
                dock.child(
                    div()
                        .absolute()
                        .bottom(px(64.))
                        .left_0()
                        .child(self.styles_bar(palette, cx)),
                )
            });
        dock
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        let fit = ((f32::from(viewport.width) - 80.) / self.source.width as f32)
            .min((f32::from(viewport.height) - 180.) / self.source.height as f32)
            .max(0.01);
        self.zoom = (fit * self.zoom_adjust).max(0.01);
        let zoom = self.zoom;
        let canvas_width = self.source.width as f32 * zoom;
        let canvas_height = self.source.height as f32 * zoom;
        let pinned = cx.global::<Editors>().lifecycle.is_pinned(self.id);
        let palette = crate::appearance::palette(window, cx);
        let weak = cx.weak_entity();
        let recognition = self.recognition_menu(palette, cx);
        let top = div()
            .flex()
            .h(px(52.))
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .px_4()
            .bg(rgb(palette.canvas))
            .border_b_1()
            .border_color(rgb(palette.border))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .font_family("Georgia")
                            .text_lg()
                            .child(self.text("editor_title")),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(if self.document.scene.has_redaction() {
                                palette.sage_ink
                            } else {
                                palette.muted
                            }))
                            .child(self.text(if self.document.scene.has_redaction() {
                                "editor_sanitized"
                            } else {
                                "editor_privacy"
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        editor_button(
                            "editor-pin",
                            self.text(if pinned {
                                "editor_pinned"
                            } else {
                                "editor_pin"
                            }),
                            pinned,
                            palette,
                            cx,
                        )
                        .on_click(cx.listener(|v, _, w, cx| v.pin(w, cx))),
                    )
                    .child(
                        icon_pill(
                            "editor-copy",
                            IconName::Copy,
                            self.text("copy"),
                            palette,
                            cx,
                        )
                        .disabled(self.busy)
                        .on_click(cx.listener(|v, _, w, cx| v.export(ExportAction::Copy, w, cx))),
                    )
                    .child(
                        icon_pill(
                            "editor-save",
                            IconName::Save,
                            self.text("save"),
                            palette,
                            cx,
                        )
                        .disabled(self.busy)
                        .on_click(cx.listener(|v, _, w, cx| v.export(ExportAction::Save, w, cx))),
                    )
                    .child(recognition),
            );
        let grid = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let width = f32::from(bounds.size.width);
                let height = f32::from(bounds.size.height);
                let mut path = gpui::PathBuilder::stroke(px(0.6));
                for offset in (-height as i32..(width + height) as i32).step_by(48) {
                    let x = offset as f32;
                    path.move_to(bounds.origin + point(px(x), px(0.)));
                    path.line_to(bounds.origin + point(px(x + height * 1.732), px(height)));
                    path.move_to(bounds.origin + point(px(x), px(0.)));
                    path.line_to(bounds.origin + point(px(x - height * 1.732), px(height)));
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, rgb(palette.grid));
                }
            },
        )
        .absolute()
        .size_full();
        let paint_weak = weak.clone();
        let prepaint_weak = weak.clone();
        let focus = self.focus.clone();
        let mut stage = div()
            .debug_selector(|| "editor-stage".into())
            .relative()
            .flex_shrink_0()
            .w(px(canvas_width))
            .h(px(canvas_height))
            .bg(rgb(palette.canvas))
            .shadow_lg()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, e, w, cx| v.down(e, w, cx)),
            )
            .child(
                img(self.preview.clone())
                    .w(px(canvas_width))
                    .h(px(canvas_height)),
            )
            .child(
                canvas(
                    move |bounds, _, cx| {
                        let _ = prepaint_weak.update(cx, |view, _| view.stage = bounds);
                    },
                    move |bounds, _, window, cx| {
                        let move_weak = paint_weak.clone();
                        window.on_mouse_event(
                            move |event: &gpui::MouseMoveEvent, phase, window, cx| {
                                if phase == DispatchPhase::Bubble {
                                    let _ = move_weak
                                        .update(cx, |view, cx| view.moved(event, window, cx));
                                }
                            },
                        );
                        let up_weak = paint_weak.clone();
                        window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble {
                                let _ = up_weak.update(cx, |view, cx| view.up(event, cx));
                            }
                        });
                        if let Some(view) = paint_weak.upgrade() {
                            window.handle_input(
                                &focus,
                                ElementInputHandler::new(bounds, view.clone()),
                                cx,
                            );
                            let view = view.read(cx);
                            if let Some(edit) = &view.editing {
                                let active = edit.active_index();
                                let pos = view.active_caret(active);
                                let h = view
                                    .document
                                    .scene
                                    .node(edit.id)
                                    .map(|n| n.style.font_size * 1.25)
                                    .unwrap_or(24.);
                                if let Some(node) = view.document.scene.node(edit.id) {
                                    for rect in edit
                                        .selected_ranges()
                                        .into_iter()
                                        .flat_map(|range| node.text_selection(range))
                                    {
                                        window.paint_quad(gpui::fill(
                                            Bounds::new(
                                                bounds.origin
                                                    + point(px(rect.x * zoom), px(rect.y * zoom)),
                                                gpui::size(
                                                    px(rect.width * zoom),
                                                    px(rect.height * zoom),
                                                ),
                                            ),
                                            gpui::rgba(0x4788ff55),
                                        ));
                                    }
                                }
                                window.paint_quad(gpui::fill(
                                    Bounds::new(
                                        bounds.origin + point(px(pos.x * zoom), px(pos.y * zoom)),
                                        gpui::size(px(1.), px(h * zoom)),
                                    ),
                                    rgb(palette.ink),
                                ));
                            }
                        }
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );
        if let Some(node) = self.selected.and_then(|id| self.document.scene.node(id)) {
            let r = node.bounds();
            stage = stage.child(
                div()
                    .absolute()
                    .left(px(r.x * zoom))
                    .top(px(r.y * zoom))
                    .w(px(r.width * zoom))
                    .h(px(r.height * zoom))
                    .border_1()
                    .border_color(rgb(0x207eeb)),
            );
            for p in node
                .handles()
                .into_iter()
                .filter(|_| self.editing.is_none())
            {
                stage = stage.child(
                    div()
                        .absolute()
                        .left(px(p.x * zoom - 4.))
                        .top(px(p.y * zoom - 4.))
                        .size(px(8.))
                        .bg(rgb(palette.canvas))
                        .border_1()
                        .border_color(rgb(0x207eeb)),
                );
            }
        }
        let dock = self.toolbar(window, palette, cx);
        let bottom = div()
            .absolute()
            .bottom(px(12.))
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .child(dock)
            .child(
                div()
                    .occlude()
                    .px_3()
                    .py_1()
                    .rounded_full()
                    .bg(rgb(palette.canvas))
                    .border_1()
                    .border_color(rgb(palette.border))
                    .child(
                        gpui_kit::component::button::Toggle::new("editor-ignore-annotations")
                            .label(self.text("editor_ignore_annotations"))
                            .checked(self.ignore_annotations)
                            .on_click(cx.listener(|v, checked: &bool, _, cx| {
                                v.ignore_annotations = *checked;
                                cx.notify();
                            })),
                    ),
            );
        let mut bench = div()
            .flex_1()
            .pt(px(16.))
            .pb(px(80.))
            .min_h_0()
            .relative()
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(palette.surface))
            .child(grid)
            .child(stage)
            .child(bottom);
        if let Some(error) = &self.error {
            bench = bench.child(
                div()
                    .absolute()
                    .top(px(12.))
                    .px_4()
                    .py_2()
                    .rounded_full()
                    .bg(rgb(palette.peach))
                    .text_color(rgb(palette.peach_ink))
                    .child(error.clone()),
            );
        }
        let text_context = if self.editing.is_some() {
            "ImageEditor TextEditing"
        } else {
            "ImageEditor Tools"
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(palette.canvas))
            .font_family("Segoe UI")
            .text_color(rgb(palette.ink))
            .track_focus(&self.focus)
            .key_context(text_context)
            .on_action(cx.listener(|v, _: &Undo, w, cx| {
                v.finish_text(w, cx);
                v.document.undo();
                v.selected = None;
                v.changed(cx);
            }))
            .on_action(cx.listener(|v, _: &Redo, w, cx| {
                v.finish_text(w, cx);
                v.document.redo();
                v.selected = None;
                v.changed(cx);
            }))
            .on_action(cx.listener(|v, _: &DeleteSelection, w, cx| v.delete(w, cx)))
            .on_action(cx.listener(|v, _: &Clear, w, cx| {
                v.finish_text(w, cx);
                v.document.edit(EditorScene::clear);
                v.selected = None;
                v.changed(cx);
            }))
            .on_action(cx.listener(|v, _: &CopyImage, w, cx| v.export(ExportAction::Copy, w, cx)))
            .on_action(cx.listener(|v, _: &SaveImage, w, cx| v.export(ExportAction::Save, w, cx)))
            .on_action(cx.listener(|v, _: &FinishText, w, cx| v.finish_text(w, cx)))
            .on_action(cx.listener(|v, _: &TextSelectAll, w, cx| {
                if let Some(edit) = v.editing.as_mut() {
                    edit.buffer.selection = 0..edit.buffer.text.len();
                    edit.anchor = Some(0);
                    edit.caret_affinity = None;
                    edit.visual_selection = None;
                    w.notify_text_selection_changed(&v.focus);
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|v, _: &TextCopy, _, cx| {
                if let Some(edit) = &v.editing {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                        edit.selected_ranges()
                            .iter()
                            .map(|range| &edit.buffer.text[range.clone()])
                            .collect::<String>(),
                    ));
                }
            }))
            .on_action(cx.listener(|v, _: &TextPaste, w, cx| {
                if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    v.replace_text(None, &text, false, None, w, cx);
                }
            }))
            .on_key_down(cx.listener(|v, e: &gpui::KeyDownEvent, w, cx| {
                if v.editing.is_some() {
                    if v.text_key(&e.keystroke.key, e.keystroke.modifiers.shift, w, cx) {
                        cx.stop_propagation();
                    }
                    return;
                }
                if e.keystroke.modifiers.control || e.keystroke.modifiers.alt {
                    return;
                }
                let tool = TOOL_CONTROLS
                    .iter()
                    .find(|control| control.shortcut == e.keystroke.key.as_str())
                    .map(|control| control.tool);
                if let Some(tool) = tool {
                    v.choose_tool(tool, w, cx);
                    cx.stop_propagation();
                }
            }))
            .child(top)
            .child(bench)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Modifiers;
    use gpui_kit::test::TestWindowExt;

    pub(super) struct ReviewExportGate {
        pub(super) delivery: Option<async_channel::Receiver<anyhow::Result<Option<Raster>>>>,
        pub(super) worker: Option<async_channel::Receiver<anyhow::Result<Option<Raster>>>>,
    }
    impl gpui::Global for ReviewExportGate {}

    #[gpui::test]
    fn review_editor_export_must_preserve_newer_recognition(cx: &mut gpui::TestAppContext) {
        delayed_editor_export(cx, ExportSupersession::NewInput, false);
    }
    #[gpui::test]
    fn delayed_editor_export_cannot_reopen_closed_result(cx: &mut gpui::TestAppContext) {
        delayed_editor_export(cx, ExportSupersession::Close, false);
    }
    #[gpui::test]
    fn delayed_editor_export_is_invalidated_by_mode_rerun(cx: &mut gpui::TestAppContext) {
        delayed_editor_export(cx, ExportSupersession::Rerun, false);
    }
    #[gpui::test]
    fn delayed_editor_export_error_is_ignored_after_new_input(cx: &mut gpui::TestAppContext) {
        delayed_editor_export(cx, ExportSupersession::NewInput, true);
    }
    #[gpui::test]
    fn current_editor_export_submits_its_original_request(cx: &mut gpui::TestAppContext) {
        delayed_editor_export(cx, ExportSupersession::None, false);
    }
    enum ExportSupersession {
        NewInput,
        Close,
        Rerun,
        PinnedClose,
        PinnedRerun,
        PinDuringClose,
        PinDuringRerun,
        UnpinDuringClose,
        UnpinDuringRerun,
        UnpinDuringDelivery,
        UnpinOlderClose,
        UnpinOlderRerun,
        None,
    }
    #[gpui::test]
    fn pr13_race_pinned_close_keeps_another_windows_editor_export(cx: &mut gpui::TestAppContext) {
        delayed_editor_export(cx, ExportSupersession::PinnedClose, false);
    }
    #[gpui::test]
    fn pr13_race_pinned_mode_change_keeps_another_windows_editor_export(
        cx: &mut gpui::TestAppContext,
    ) {
        delayed_editor_export(cx, ExportSupersession::PinnedRerun, false);
    }
    #[gpui::test]
    fn pr13_new_pin_after_export_then_close_preserves_input(cx: &mut gpui::TestAppContext) {
        delayed_editor_export(cx, ExportSupersession::PinDuringClose, false);
    }
    #[gpui::test]
    fn pr13_new_pin_after_export_then_mode_change_preserves_input(cx: &mut gpui::TestAppContext) {
        delayed_editor_export(cx, ExportSupersession::PinDuringRerun, false);
    }
    #[gpui::test]
    fn pr13_unpin_close_discards_pending_export(cx: &mut gpui::TestAppContext) {
        delayed_editor_export(cx, ExportSupersession::UnpinDuringClose, false);
    }
    #[gpui::test]
    fn pr13_unpin_mode_change_discards_pending_export(cx: &mut gpui::TestAppContext) {
        delayed_editor_export(cx, ExportSupersession::UnpinDuringRerun, false);
    }
    #[gpui::test]
    fn pr13_unpin_alone_preserves_pending_export(cx: &mut gpui::TestAppContext) {
        delayed_editor_export(cx, ExportSupersession::UnpinDuringDelivery, false);
    }
    #[gpui::test]
    fn pr13_unpin_older_close_preserves_newer_windows_export(cx: &mut gpui::TestAppContext) {
        delayed_editor_export(cx, ExportSupersession::UnpinOlderClose, false);
    }
    #[gpui::test]
    fn pr13_unpin_older_mode_change_preserves_newer_windows_export(cx: &mut gpui::TestAppContext) {
        delayed_editor_export(cx, ExportSupersession::UnpinOlderRerun, false);
    }
    fn delayed_editor_export(
        cx: &mut gpui::TestAppContext,
        supersession: ExportSupersession,
        fail: bool,
    ) {
        let (view, cx) = editor_window(cx);
        let (sender, receiver) = async_channel::bounded(1);
        cx.update(|_, cx| {
            cx.set_global(ReviewExportGate {
                delivery: Some(receiver),
                worker: None,
            });
            cx.set_global(RecognitionHook(crate::recognition::recognize_input));
        });
        let background = view.read_with(cx, |v, _| v.background.clone());
        let submit_new = |cx: &mut gpui::VisualTestContext| {
            cx.update(|_, cx| {
                crate::recognition::recognize(
                    Raster {
                        width: 2,
                        height: 2,
                        rgba: vec![200; 16],
                    },
                    vane_core::recognition::RecognitionMode::Qr,
                    background.clone(),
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
        };
        if matches!(
            supersession,
            ExportSupersession::Close
                | ExportSupersession::Rerun
                | ExportSupersession::PinnedClose
                | ExportSupersession::PinnedRerun
                | ExportSupersession::PinDuringClose
                | ExportSupersession::PinDuringRerun
                | ExportSupersession::UnpinDuringClose
                | ExportSupersession::UnpinDuringRerun
                | ExportSupersession::UnpinDuringDelivery
                | ExportSupersession::UnpinOlderClose
                | ExportSupersession::UnpinOlderRerun
        ) {
            submit_new(cx);
        }
        let pinned = if matches!(
            supersession,
            ExportSupersession::PinnedClose
                | ExportSupersession::PinnedRerun
                | ExportSupersession::UnpinOlderClose
                | ExportSupersession::UnpinOlderRerun
        ) {
            let result = *cx.windows().last().unwrap();
            cx.update(|_, cx| {
                result.update(cx, |_, window, cx| {
                    window.render_frame(cx);
                    window.click("pin-result", cx);
                })
            })
            .unwrap();
            submit_new(cx);
            assert_eq!(cx.windows().len(), 3, "editor plus pinned A and reusable B");
            Some(result)
        } else {
            None
        };
        cx.update(|window, cx| {
            view.update(cx, |v, cx| {
                v.export(ExportAction::Recognize(RecognitionMode::Qr), window, cx)
            });
        });
        assert!(view.read_with(cx, |v, _| v.busy));
        if matches!(
            supersession,
            ExportSupersession::UnpinOlderClose | ExportSupersession::UnpinOlderRerun
        ) {
            cx.update(|_, cx| {
                pinned.unwrap().update(cx, |_, window, cx| {
                    window.render_frame(cx);
                    window.click("pin-result", cx);
                })
            })
            .unwrap();
        }
        if matches!(
            supersession,
            ExportSupersession::PinDuringClose
                | ExportSupersession::PinDuringRerun
                | ExportSupersession::UnpinDuringClose
                | ExportSupersession::UnpinDuringRerun
                | ExportSupersession::UnpinDuringDelivery
        ) {
            let result = *cx.windows().last().unwrap();
            cx.update(|_, cx| {
                result.update(cx, |_, window, cx| {
                    window.render_frame(cx);
                    window.click("pin-result", cx);
                    if matches!(
                        supersession,
                        ExportSupersession::UnpinDuringClose
                            | ExportSupersession::UnpinDuringRerun
                            | ExportSupersession::UnpinDuringDelivery
                    ) {
                        window.render_frame(cx);
                        window.click("pin-result", cx);
                    }
                })
            })
            .unwrap();
        }
        match supersession {
            ExportSupersession::NewInput => submit_new(cx),
            ExportSupersession::Close
            | ExportSupersession::Rerun
            | ExportSupersession::PinnedClose
            | ExportSupersession::PinnedRerun
            | ExportSupersession::PinDuringClose
            | ExportSupersession::PinDuringRerun
            | ExportSupersession::UnpinDuringClose
            | ExportSupersession::UnpinDuringRerun
            | ExportSupersession::UnpinOlderClose
            | ExportSupersession::UnpinOlderRerun => {
                let result = pinned.unwrap_or_else(|| *cx.windows().last().unwrap());
                let mut result_cx = gpui::VisualTestContext::from_window(result, cx);
                if matches!(
                    supersession,
                    ExportSupersession::Close
                        | ExportSupersession::PinnedClose
                        | ExportSupersession::PinDuringClose
                        | ExportSupersession::UnpinDuringClose
                        | ExportSupersession::UnpinOlderClose
                ) {
                    assert!(result_cx.simulate_close());
                    drop(result_cx);
                    cx.update(|_, cx| result.update(cx, |_, window, _| window.remove_window()))
                        .unwrap();
                } else if matches!(
                    supersession,
                    ExportSupersession::PinnedRerun
                        | ExportSupersession::PinDuringRerun
                        | ExportSupersession::UnpinDuringRerun
                        | ExportSupersession::UnpinOlderRerun
                ) {
                    result_cx.dispatch_action(crate::recognition::ExtractText);
                    result_cx.update(|window, cx| {
                        use gpui_kit::test::TestWindowExt;
                        window.render_frame(cx);
                        assert!(window.try_find("merge-lines").is_some());
                    });
                } else {
                    result_cx.dispatch_action(crate::recognition::DecodeQr);
                }
            }
            ExportSupersession::None | ExportSupersession::UnpinDuringDelivery => {}
        }
        let worker = cx.update(|_, cx| cx.global_mut::<ReviewExportGate>().worker.take().unwrap());
        let old_export = worker.recv_blocking().unwrap();
        assert_eq!(old_export.as_ref().unwrap().as_ref().unwrap().rgba[0], 255);
        sender
            .try_send(if fail {
                Err(anyhow::anyhow!("obsolete editor export failed"))
            } else {
                old_export
            })
            .unwrap();
        cx.run_until_parked();
        assert!(!view.read_with(cx, |v, _| v.busy));
        assert!(view.read_with(cx, |v, _| v.error.is_none()));
        if matches!(
            supersession,
            ExportSupersession::Close | ExportSupersession::UnpinDuringClose
        ) {
            assert_eq!(cx.windows().len(), 1, "obsolete export reopened the result");
            return;
        }
        let actual = cx.update(|_, cx| crate::recognition::latest_input(cx).unwrap().1.rgba[0]);
        if matches!(supersession, ExportSupersession::UnpinDuringRerun) {
            assert_eq!(
                cx.update(|_, cx| crate::recognition::latest_input(cx).unwrap().0),
                RecognitionMode::Text,
                "obsolete export changed the user's rerun mode"
            );
        }
        eprintln!("newer recognition source=200; source after older editor export={actual}");
        assert_eq!(
            actual,
            if matches!(
                supersession,
                ExportSupersession::None
                    | ExportSupersession::PinnedClose
                    | ExportSupersession::PinnedRerun
                    | ExportSupersession::PinDuringClose
                    | ExportSupersession::PinDuringRerun
                    | ExportSupersession::UnpinDuringDelivery
                    | ExportSupersession::UnpinOlderClose
                    | ExportSupersession::UnpinOlderRerun
            ) {
                255
            } else {
                200
            },
            "older editor export replaced newer recognition"
        );
    }

    fn editor_window(
        cx: &mut gpui::TestAppContext,
    ) -> (gpui::Entity<Editor>, &mut gpui::VisualTestContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            let mut r = Editors::default();
            r.lifecycle.open();
            cx.set_global(r);
            // Direct window construction needs the text actions installed by launch.
            cx.bind_keys([
                KeyBinding::new("escape", FinishText, Some("TextEditing")),
                KeyBinding::new("ctrl-c", TextCopy, Some("TextEditing")),
                KeyBinding::new("ctrl-v", TextPaste, Some("TextEditing")),
                KeyBinding::new("ctrl-a", TextSelectAll, Some("TextEditing")),
            ]);
        });
        let background = Rc::new(Background::new().unwrap());
        cx.add_window_view(move |window, cx| {
            let raster = Raster {
                width: 800,
                height: 400,
                rgba: vec![255; 800 * 400 * 4],
            };
            let preview = image(&raster).unwrap();
            Editor::new(1, raster, preview, background, Locale::English, window, cx)
        })
    }
    #[gpui::test]
    fn rectangle_then_redact_interior_drag_preserves_rectangle_and_history(
        cx: &mut gpui::TestAppContext,
    ) {
        let (view, cx) = editor_window(cx);
        let rectangle = view.update(cx, |v, cx| {
            let id = v.document.scene.insert(
                Tool::Rectangle,
                vec![Point { x: 10., y: 10. }, Point { x: 190., y: 150. }],
                Style::default(),
                String::new(),
            );
            cx.notify();
            id
        });
        let original = view.read_with(cx, |v, _| v.document.scene.node(rectangle).unwrap().clone());
        cx.update(|window, cx| view.update(cx, |v, cx| v.choose_tool(Tool::Redact, window, cx)));
        let (start, end) = view.read_with(cx, |v, _| {
            (
                v.stage.origin + point(px(60. * v.zoom), px(60. * v.zoom)),
                v.stage.origin + point(px(120. * v.zoom), px(100. * v.zoom)),
            )
        });
        cx.simulate_mouse_move(start, None, Modifiers::default());
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::default());
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
        view.update(cx, |v, _| {
            assert_eq!(v.tool, Tool::Redact);
            assert_eq!(v.document.scene.node(rectangle), Some(&original));
            assert_eq!(v.document.scene.nodes.len(), 2);
            assert_eq!(v.document.scene.nodes[1].tool, Tool::Redact);
            v.document.undo();
            assert_eq!(v.document.scene.nodes.len(), 1);
            assert_eq!(v.document.scene.node(rectangle), Some(&original));
        });
    }
    #[gpui::test]
    fn editor_styles_are_disclosed_on_request(cx: &mut gpui::TestAppContext) {
        let (view, cx) = editor_window(cx);
        assert!(
            cx.debug_bounds("editor-style-popover").is_none(),
            "styles must not form a permanent second toolbar"
        );
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.click("editor-styles", cx);
        });
        assert!(cx.debug_bounds("editor-style-popover").is_some());
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.click("width-more", cx);
        });
        view.read_with(cx, |v, _| {
            assert_eq!(v.styles[Tool::Rectangle.index()].width, 5.)
        });
        cx.update(|window, cx| {
            window.click("editor-styles", cx);
        });
        assert!(cx.debug_bounds("editor-style-popover").is_none());
        let dock = cx.debug_bounds("editor-tool-dock").unwrap();
        for selector in [
            "editor-style-toggle",
            "editor-zoom-menu",
            "editor-more-menu",
        ] {
            let bounds = cx.debug_bounds(selector).unwrap();
            assert!(
                bounds.top() >= dock.top() && bounds.bottom() <= dock.bottom(),
                "controls share one dock row"
            );
        }
    }
    #[gpui::test]
    fn dock_actions_preserve_selected_style_history_delete_clear_and_zoom(
        cx: &mut gpui::TestAppContext,
    ) {
        let (view, cx) = editor_window(cx);
        for (id, tool) in [
            ("tool-rectangle", Tool::Rectangle),
            ("tool-arrow", Tool::Arrow),
            ("tool-pen", Tool::Pen),
            ("tool-highlighter", Tool::Highlighter),
            ("tool-text", Tool::Text),
            ("tool-redact", Tool::Redact),
            ("tool-rectangle", Tool::Rectangle),
        ] {
            cx.update(|w, cx| {
                w.render_frame(cx);
                w.click(id, cx);
            });
            view.read_with(cx, |v, _| assert_eq!(v.tool, tool));
        }
        let stage = cx.debug_bounds("editor-stage").unwrap();
        let start = stage.origin + point(px(100.), px(100.));
        let end = start + point(px(120.), px(80.));
        cx.simulate_mouse_move(start, None, Modifiers::default());
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::default());
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
        view.read_with(cx, |v, _| {
            assert_eq!(v.document.scene.nodes.len(), 1);
            assert!(v.selected.is_some());
        });
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.click("editor-styles", cx);
        });
        assert!(cx.debug_bounds("editor-style-popover").is_some());
        cx.update(|w, cx| {
            w.render_frame(cx);
            w.click("width-more", cx);
        });
        view.read_with(cx, |v, _| {
            assert_eq!(v.document.scene.nodes[0].style.width, 5.)
        });
        cx.update(|w, cx| w.click("editor-undo", cx));
        view.read_with(cx, |v, _| {
            assert_eq!(v.document.scene.nodes[0].style.width, 4.)
        });
        cx.update(|w, cx| w.click("editor-redo", cx));
        view.read_with(cx, |v, _| {
            assert_eq!(v.document.scene.nodes[0].style.width, 5.)
        });
        cx.update(|w, cx| w.click("editor-styles", cx));
        cx.simulate_click(start + point(px(60.), px(0.)), Modifiers::default());
        cx.update(|w, cx| w.click("editor-more", cx));
        cx.simulate_keystrokes("home enter");
        view.read_with(cx, |v, _| assert!(v.document.scene.nodes.is_empty()));
        cx.update(|w, cx| w.click("editor-undo", cx));
        cx.update(|w, cx| w.click("editor-more", cx));
        cx.simulate_keystrokes("end enter");
        view.read_with(cx, |v, _| assert!(v.document.scene.nodes.is_empty()));
        cx.update(|w, cx| w.click("editor-undo", cx));
        view.read_with(cx, |v, _| assert_eq!(v.document.scene.nodes.len(), 1));
        cx.update(|w, cx| w.click("editor-zoom", cx));
        cx.simulate_keystrokes("end enter");
        view.read_with(cx, |v, _| assert!((v.zoom_adjust - 1.2).abs() < 0.001));
        cx.update(|w, cx| w.click("editor-zoom", cx));
        cx.simulate_keystrokes("home down enter");
        view.read_with(cx, |v, _| assert_eq!(v.zoom_adjust, 1.));
        cx.update(|w, cx| w.click("editor-zoom", cx));
        cx.simulate_keystrokes("home enter");
        view.read_with(cx, |v, _| assert!(v.zoom_adjust < 1.));
    }
    #[gpui::test]
    fn click_and_native_hit_test_stay_on_the_short_visual_line(cx: &mut gpui::TestAppContext) {
        use gpui::EntityInputHandler;
        let (view, cx) = editor_window(cx);
        cx.simulate_keystrokes("t");
        let stage = cx.debug_bounds("editor-stage").unwrap();
        cx.simulate_click(stage.origin + point(px(40.), px(30.)), Modifiers::default());
        cx.simulate_input("abcdefghijklmnopqrstuvwx\nx");
        let click = view.read_with(cx, |v, _| {
            let last = v.carets.iter().find(|(i, _)| *i == 26).unwrap().1;
            stage.origin + point(px((last.x + 150.) * v.zoom), px((last.y + 3.) * v.zoom))
        });
        cx.simulate_click(click, Modifiers::default());
        cx.update(|window, cx| {
            view.update(cx, |v, cx| {
                assert_eq!(v.editing.as_ref().unwrap().buffer.selection, 26..26);
                assert_eq!(v.character_index_for_point(click, window, cx), Some(26));
            })
        });
    }
    #[gpui::test]
    fn clicking_the_end_of_a_wrapped_line_places_native_caret_there(cx: &mut gpui::TestAppContext) {
        use gpui::EntityInputHandler;
        let (view, cx) = editor_window(cx);
        cx.simulate_keystrokes("t");
        let stage = cx.debug_bounds("editor-stage").unwrap();
        cx.simulate_click(stage.origin + point(px(40.), px(30.)), Modifiers::default());
        cx.simulate_input(
            "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz",
        );
        let (boundary, previous_end, zoom) = view.read_with(cx, |v, _| {
            let (index, p) = v
                .carets
                .iter()
                .copied()
                .find(|(i, p)| *i > 0 && v.carets.iter().any(|(j, q)| i == j && q.y > p.y + 1.))
                .unwrap();
            (index, p, v.zoom)
        });
        let click =
            stage.origin + point(px(previous_end.x * zoom), px((previous_end.y + 3.) * zoom));
        cx.simulate_click(click, Modifiers::default());
        cx.update(|window, cx| {
            view.update(cx, |v, cx| {
                assert_eq!(
                    v.editing.as_ref().unwrap().buffer.selection,
                    boundary..boundary
                );
                let actual = v
                    .bounds_for_range(boundary..boundary, v.stage, window, cx)
                    .unwrap();
                assert!(
                    (f32::from(actual.origin.y - stage.origin.y) - previous_end.y * zoom).abs()
                        < 0.1
                );
                let utf16 = v
                    .editing
                    .as_ref()
                    .unwrap()
                    .buffer
                    .to_utf16(boundary..boundary);
                v.set_selected_text_range(utf16.clone(), window, cx);
                let repeated = v.bounds_for_range(utf16, v.stage, window, cx).unwrap();
                assert!(
                    (f32::from(repeated.origin.y - stage.origin.y) - previous_end.y * zoom).abs()
                        < 0.1
                );
            })
        });
        let next_start = view.read_with(cx, |v, _| {
            v.carets
                .iter()
                .find(|(i, p)| *i == boundary && p.y > previous_end.y + 1.)
                .unwrap()
                .1
        });
        let next_click =
            stage.origin + point(px(next_start.x * zoom), px((next_start.y + 3.) * zoom));
        cx.simulate_click(next_click, Modifiers::default());
        cx.update(|window, cx| {
            view.update(cx, |v, cx| {
                assert_eq!(
                    v.editing.as_ref().unwrap().buffer.selection,
                    boundary..boundary
                );
                let actual = v
                    .bounds_for_range(boundary..boundary, v.stage, window, cx)
                    .unwrap();
                assert!(
                    (f32::from(actual.origin.y - stage.origin.y) - next_start.y * zoom).abs() < 0.1
                );
            })
        });
    }
    #[gpui::test]
    fn shift_selection_from_latin_into_rtl_selects_visual_characters(
        cx: &mut gpui::TestAppContext,
    ) {
        let (view, cx) = editor_window(cx);
        cx.simulate_keystrokes("t");
        let stage = cx.debug_bounds("editor-stage").unwrap();
        cx.simulate_click(stage.origin + point(px(40.), px(30.)), Modifiers::default());
        cx.simulate_input("abc אבג xyz");
        cx.simulate_keystrokes("home shift-right shift-right shift-right shift-right shift-right");
        view.read_with(cx, |v, _| {
            assert_eq!(
                v.editing.as_ref().unwrap().selected_ranges(),
                vec![0..4, 8..10]
            );
        });
        cx.simulate_keystrokes("ctrl-c");
        cx.update(|_, cx| {
            assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), "abc ג");
        });
        cx.simulate_keystrokes("backspace");
        view.read_with(cx, |v, _| {
            let edit = v.editing.as_ref().unwrap();
            assert_eq!(edit.buffer.text, "אב xyz");
        });
    }
    #[gpui::test]
    fn mixed_selection_shrinks_reverses_and_replaces_only_visible_text(
        cx: &mut gpui::TestAppContext,
    ) {
        let (view, cx) = editor_window(cx);
        cx.simulate_keystrokes("t");
        let stage = cx.debug_bounds("editor-stage").unwrap();
        cx.simulate_click(stage.origin + point(px(40.), px(30.)), Modifiers::default());
        cx.simulate_input("abc אבג xyz");
        cx.simulate_keystrokes(
            "home shift-right shift-right shift-right shift-right shift-right shift-left",
        );
        view.read_with(cx, |v, _| {
            assert_eq!(v.editing.as_ref().unwrap().selected_ranges(), vec![0..4])
        });
        cx.simulate_keystrokes("shift-right shift-right");
        view.read_with(cx, |v, _| {
            assert_eq!(
                v.editing.as_ref().unwrap().selected_ranges(),
                vec![0..4, 6..10]
            )
        });
        cx.simulate_input("Q");
        view.read_with(cx, |v, _| {
            assert_eq!(v.editing.as_ref().unwrap().buffer.text, "Qא xyz")
        });
        cx.simulate_keystrokes("end shift-home shift-end");
        view.read_with(cx, |v, _| {
            assert!(v.editing.as_ref().unwrap().buffer.selection.is_empty())
        });
        cx.simulate_keystrokes("shift-left");
        cx.simulate_input("!");
        view.read_with(cx, |v, _| {
            assert_eq!(v.editing.as_ref().unwrap().buffer.text, "Qא xy!")
        });
    }
    #[gpui::test]
    fn mixed_text_mouse_drag_and_ime_replace_preserve_unselected_characters(
        cx: &mut gpui::TestAppContext,
    ) {
        let (view, cx) = editor_window(cx);
        cx.simulate_keystrokes("t");
        let stage = cx.debug_bounds("editor-stage").unwrap();
        cx.simulate_click(stage.origin + point(px(40.), px(30.)), Modifiers::default());
        cx.simulate_input("abc אבג xyz");
        let (start, end) = view.read_with(cx, |v, _| {
            let p = |byte, left: bool| {
                let p = v
                    .carets
                    .iter()
                    .filter(|(i, _)| *i == byte)
                    .min_by(|(_, a), (_, b)| {
                        if left {
                            a.x.total_cmp(&b.x)
                        } else {
                            b.x.total_cmp(&a.x)
                        }
                    })
                    .unwrap()
                    .1;
                stage.origin + point(px(p.x * v.zoom), px((p.y + 3.) * v.zoom))
            };
            (p(0, true), p(8, true))
        });
        cx.simulate_mouse_move(start, None, Modifiers::default());
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::default());
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
        cx.update(|window, cx| {
            view.update(cx, |v, cx| {
                use gpui::EntityInputHandler;
                assert_eq!(
                    v.editing.as_ref().unwrap().selected_ranges(),
                    vec![0..4, 8..10]
                );
                let range = v.selected_text_range(false, window, cx).unwrap().range;
                v.set_selected_text_range(range.clone(), window, cx);
                v.replace_and_mark_text_in_range(Some(range), "中", Some(1..1), window, cx);
                assert_eq!(v.editing.as_ref().unwrap().buffer.text, "中אב xyz");
                v.replace_text_in_range(None, "文", window, cx);
                assert_eq!(v.editing.as_ref().unwrap().buffer.text, "文אב xyz");
            })
        });
    }
    #[gpui::test]
    fn shift_selects_combining_grapheme_and_contracts_back_to_anchor(
        cx: &mut gpui::TestAppContext,
    ) {
        let (view, cx) = editor_window(cx);
        cx.simulate_keystrokes("t");
        let stage = cx.debug_bounds("editor-stage").unwrap();
        cx.simulate_click(stage.origin + point(px(40.), px(30.)), Modifiers::default());
        cx.simulate_input("e\u{301}x");
        cx.simulate_keystrokes("home shift-right");
        view.read_with(cx, |v, _| {
            assert_eq!(v.editing.as_ref().unwrap().selected_ranges(), vec![0..3])
        });
        cx.simulate_keystrokes("shift-left");
        view.read_with(cx, |v, _| {
            assert!(v.editing.as_ref().unwrap().buffer.selection.is_empty())
        });
        cx.simulate_keystrokes("shift-right delete");
        view.read_with(cx, |v, _| {
            assert_eq!(v.editing.as_ref().unwrap().buffer.text, "x")
        });
    }
    #[gpui::test]
    fn shift_selection_across_bidi_boundary_matches_the_visible_character(
        cx: &mut gpui::TestAppContext,
    ) {
        let (view, cx) = editor_window(cx);
        cx.simulate_keystrokes("t");
        let stage = cx.debug_bounds("editor-stage").unwrap();
        cx.simulate_click(stage.origin + point(px(40.), px(30.)), Modifiers::default());
        cx.simulate_input("abc אבג xyz");
        let p = view.read_with(cx, |v, _| {
            let p = v
                .carets
                .iter()
                .filter(|(byte, _)| *byte == 10)
                .min_by(|(_, a), (_, b)| a.x.total_cmp(&b.x))
                .unwrap()
                .1;
            stage.origin + point(px(p.x * v.zoom), px((p.y + 3.) * v.zoom))
        });
        cx.simulate_click(p, Modifiers::default());
        // A drag ending at its starting position leaves an anchor on an empty selection.
        view.update(cx, |v, _| {
            let edit = v.editing.as_mut().unwrap();
            edit.anchor = Some(edit.buffer.selection.start);
        });
        cx.simulate_keystrokes("shift-right");
        view.read_with(cx, |v, _| {
            let edit = v.editing.as_ref().unwrap();
            assert_eq!(&edit.buffer.text[edit.buffer.selection.clone()], "ג");
        });
        cx.simulate_keystrokes("backspace");
        view.read_with(cx, |v, _| {
            assert_eq!(v.editing.as_ref().unwrap().buffer.text, "abc אב xyz")
        });
    }
    #[gpui::test]
    fn arrows_visit_each_character_in_a_ligature_candidate(cx: &mut gpui::TestAppContext) {
        let (view, cx) = editor_window(cx);
        cx.simulate_keystrokes("t");
        let stage = cx.debug_bounds("editor-stage").unwrap();
        cx.simulate_click(stage.origin + point(px(40.), px(30.)), Modifiers::default());
        cx.simulate_input("office");
        cx.simulate_keystrokes("home");
        for offset in 1..=6 {
            cx.simulate_keystrokes("right");
            view.read_with(cx, |v, _| {
                assert_eq!(v.editing.as_ref().unwrap().buffer.selection, offset..offset)
            });
        }
    }
    #[gpui::test]
    fn arrow_keys_follow_visual_direction_in_right_to_left_and_mixed_text(
        cx: &mut gpui::TestAppContext,
    ) {
        let (view, cx) = editor_window(cx);
        cx.simulate_keystrokes("t");
        let stage = cx.debug_bounds("editor-stage").unwrap();
        cx.simulate_click(stage.origin + point(px(40.), px(30.)), Modifiers::default());
        cx.simulate_input("אב");
        cx.simulate_keystrokes("right");
        view.read_with(cx, |v, _| {
            assert_eq!(v.editing.as_ref().unwrap().buffer.selection, 2..2)
        });
        cx.simulate_keystrokes("right left shift-left");
        view.read_with(cx, |v, _| {
            assert_eq!(v.editing.as_ref().unwrap().buffer.selection, 2..4)
        });
        cx.update(|window, cx| {
            view.update(cx, |v, cx| {
                use gpui::EntityInputHandler;
                let len = v.text_length_utf16(window, cx).unwrap();
                v.replace_text_in_range(Some(0..len), "abc אבג xyz", window, cx);
                v.set_selected_text_range(6..6, window, cx);
            })
        });
        cx.simulate_keystrokes("right");
        view.read_with(cx, |v, _| {
            assert_eq!(v.editing.as_ref().unwrap().buffer.selection, 6..6)
        });
    }
    #[gpui::test]
    fn right_to_left_text_has_directional_carets_and_selection(cx: &mut gpui::TestAppContext) {
        let (view, cx) = editor_window(cx);
        cx.simulate_keystrokes("t");
        let stage = cx.debug_bounds("editor-stage").unwrap();
        cx.simulate_click(stage.origin + point(px(40.), px(30.)), Modifiers::default());
        cx.simulate_input("א");
        view.update(cx, |v, cx| {
            assert!(
                v.caret(0).x > v.caret("א".len()).x,
                "logical RTL start must be to the right of its end"
            );
            v.editing.as_mut().unwrap().buffer.selection = 0.."א".len();
            cx.notify();
        });
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            assert!(window.painted_quads().iter().any(|q| q.background
                == gpui::solid_background(gpui::rgba(0x4788ff55))
                && q.bounds.size.width.0 > 0.));
        });
    }
    #[gpui::test]
    fn mixed_direction_selection_highlights_only_the_selected_character(
        cx: &mut gpui::TestAppContext,
    ) {
        let (view, cx) = editor_window(cx);
        cx.simulate_keystrokes("t");
        let stage = cx.debug_bounds("editor-stage").unwrap();
        cx.simulate_click(stage.origin + point(px(40.), px(30.)), Modifiers::default());
        cx.simulate_input("abc אבג xyz");
        let (left, width, zoom) = view.update(cx, |v, cx| {
            let start = v.caret(6);
            let end = v.caret(8);
            assert!(start.x > end.x);
            v.editing.as_mut().unwrap().buffer.selection = 6..8;
            cx.notify();
            (end.x, start.x - end.x, v.zoom)
        });
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            let scale = window.scale_factor();
            let selected: Vec<_> = window
                .painted_quads()
                .into_iter()
                .filter(|q| q.background == gpui::solid_background(gpui::rgba(0x4788ff55)))
                .collect();
            assert_eq!(selected.len(), 1);
            assert!(
                (selected[0].bounds.origin.x.0 - (f32::from(stage.origin.x) + left * zoom) * scale)
                    .abs()
                    < 1.
            );
            assert!((selected[0].bounds.size.width.0 - width * zoom * scale).abs() < 1.);
        });
    }
    #[gpui::test]
    fn selection_highlights_the_character_before_a_soft_wrap(cx: &mut gpui::TestAppContext) {
        let (view, cx) = editor_window(cx);
        cx.simulate_keystrokes("t");
        let stage = cx.debug_bounds("editor-stage").unwrap();
        cx.simulate_click(stage.origin + point(px(40.), px(30.)), Modifiers::default());
        cx.simulate_input(
            "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz",
        );
        let (start, end, zoom) = view.update(cx, |v, cx| {
            let (boundary, line_end) = v
                .carets
                .iter()
                .copied()
                .find(|(byte, p)| {
                    *byte > 0
                        && v.carets
                            .iter()
                            .any(|(other, q)| other == byte && q.y > p.y + 1.)
                })
                .expect("text must wrap onto a second visual line");
            let start = v
                .carets
                .iter()
                .find(|(byte, p)| *byte == boundary - 1 && (p.y - line_end.y).abs() < 1.)
                .unwrap()
                .1;
            v.editing.as_mut().unwrap().buffer.selection = boundary - 1..boundary;
            cx.notify();
            (start, line_end, v.zoom)
        });
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            let scale = window.scale_factor();
            assert!(window.painted_quads().iter().any(|q| {
                q.background == gpui::solid_background(gpui::rgba(0x4788ff55))
                    && (q.bounds.origin.x.0 - (f32::from(stage.origin.x) + start.x * zoom) * scale).abs() < 1.
                    && (q.bounds.size.width.0 - (end.x - start.x) * zoom * scale).abs() < 1.
            }), "selected character at the end of the wrapped line should be highlighted: start={start:?}, end={end:?}, stage={stage:?}, zoom={zoom}, scale={scale}, quads={:?}", window.painted_quads().iter().filter(|q| q.background == gpui::solid_background(gpui::rgba(0x4788ff55))).collect::<Vec<_>>());
        });
    }
    #[gpui::test]
    fn dragging_over_text_selects_and_replaces_it(cx: &mut gpui::TestAppContext) {
        let (view, cx) = editor_window(cx);
        cx.simulate_keystrokes("t");
        let stage = cx.debug_bounds("editor-stage").unwrap();
        cx.simulate_click(stage.origin + point(px(40.), px(30.)), Modifiers::default());
        cx.simulate_input("abc");
        let (start, end) = view.read_with(cx, |v, _| {
            let point_for = |i| {
                let p = v.carets.iter().find(|(byte, _)| *byte == i).unwrap().1;
                stage.origin + point(px(p.x * v.zoom), px((p.y + 3.) * v.zoom))
            };
            (point_for(0), point_for(3))
        });
        cx.simulate_mouse_move(start, None, Modifiers::default());
        cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::default());
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
        view.read_with(cx, |v, _| {
            assert_eq!(v.editing.as_ref().unwrap().buffer.selection, 0..3)
        });
        cx.simulate_mouse_down(end, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(start, Some(MouseButton::Left), Modifiers::default());
        cx.simulate_mouse_up(start, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(end, None, Modifiers::default());
        view.read_with(cx, |v, _| {
            assert_eq!(v.editing.as_ref().unwrap().buffer.selection, 0..3)
        });
        cx.simulate_input("x");
        view.read_with(cx, |v, _| {
            assert_eq!(v.editing.as_ref().unwrap().buffer.text, "x")
        });
    }
    #[gpui::test]
    fn text_selection_expands_shrinks_and_replaces(cx: &mut gpui::TestAppContext) {
        let (view, cx) = editor_window(cx);
        cx.simulate_keystrokes("t");
        let stage = cx.debug_bounds("editor-stage").unwrap();
        cx.simulate_click(stage.origin + point(px(40.), px(30.)), Modifiers::default());
        cx.simulate_input("abc");
        cx.simulate_keystrokes("shift-left shift-left");
        view.read_with(cx, |v, _| {
            assert_eq!(v.editing.as_ref().unwrap().buffer.selection, 1..3)
        });
        cx.simulate_keystrokes("shift-right");
        view.read_with(cx, |v, _| {
            assert_eq!(v.editing.as_ref().unwrap().buffer.selection, 2..3)
        });
        cx.simulate_input("x");
        view.read_with(cx, |v, _| {
            assert_eq!(v.editing.as_ref().unwrap().buffer.text, "abx")
        });
    }
    #[gpui::test]
    fn multiline_text_can_move_reopen_and_caret_click_on_its_second_line(
        cx: &mut gpui::TestAppContext,
    ) {
        let (view, cx) = editor_window(cx);
        cx.simulate_keystrokes("t");
        let stage = cx.debug_bounds("editor-stage").unwrap();
        cx.simulate_click(stage.origin + point(px(40.), px(30.)), Modifiers::default());
        cx.simulate_input("A\nB");
        cx.simulate_keystrokes("escape");
        let (id, origin, zoom) = view.read_with(cx, |v, _| {
            let n = &v.document.scene.nodes[0];
            (n.id, n.bounds(), v.zoom)
        });
        let second = stage.origin + point(px((origin.x + 6.) * zoom), px((origin.y + 45.) * zoom));
        view.read_with(cx, |v, _| {
            assert!(v.editing.is_none(), "Escape finished text before moving")
        });
        cx.simulate_mouse_move(second, None, Modifiers::default());
        cx.simulate_mouse_down(second, MouseButton::Left, Modifiers::default());
        view.read_with(cx, |v, _| {
            assert!(v.drag.is_some(), "second-line click starts a native drag")
        });
        let moved = second + point(px(20. * zoom), px(12. * zoom));
        cx.simulate_mouse_move(moved, Some(MouseButton::Left), Modifiers::default());
        cx.simulate_mouse_up(moved, MouseButton::Left, Modifiers::default());
        view.read_with(cx, |v, _| {
            assert_eq!(v.document.scene.nodes.len(), 1);
            assert_eq!(v.selected, Some(id));
            let b = v.document.scene.node(id).unwrap().bounds();
            assert!(
                (b.x - origin.x - 20.).abs() < 0.01 && (b.y - origin.y - 12.).abs() < 0.01,
                "before={origin:?}, after={b:?}, zoom={zoom}, current={}, stage={:?}",
                v.zoom,
                v.stage
            );
        });
        cx.simulate_event(gpui::MouseDownEvent {
            position: moved,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 2,
            first_mouse: false,
        });
        cx.simulate_event(gpui::MouseUpEvent {
            position: moved,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 2,
        });
        view.read_with(cx, |v, _| {
            assert_eq!(v.editing.as_ref().unwrap().buffer.text, "A\nB")
        });
        let click = stage.origin + point(px((origin.x + 21.) * zoom), px((origin.y + 47.) * zoom));
        cx.simulate_click(click, Modifiers::default());
        view.read_with(cx, |v, _| {
            assert_eq!(v.editing.as_ref().unwrap().buffer.selection, 2..2)
        });
    }
    #[gpui::test]
    fn empty_line_native_bounds_follow_current_utf16_selection(cx: &mut gpui::TestAppContext) {
        use gpui::EntityInputHandler;
        let (view, cx) = editor_window(cx);
        cx.simulate_keystrokes("t");
        let bounds = cx.debug_bounds("editor-stage").unwrap();
        cx.simulate_click(
            bounds.origin + point(px(40.), px(30.)),
            Modifiers::default(),
        );
        for (text, index, line) in [
            ("A\n", 2, 1),
            ("A\n\n", 3, 2),
            ("\n", 1, 1),
            ("\n\n", 2, 2),
            ("A\n\nB", 2, 1),
            ("你😀\n\n", 5, 2),
        ] {
            cx.update(|window, cx| {
                view.update(cx, |v, cx| {
                    let length = v.text_length_utf16(window, cx).unwrap();
                    v.replace_text_in_range(Some(0..length), text, window, cx);
                    v.set_selected_text_range(index..index, window, cx);
                    let actual = v
                        .bounds_for_range(index..index, v.stage, window, cx)
                        .unwrap();
                    let n = v
                        .document
                        .scene
                        .node(v.editing.as_ref().unwrap().id)
                        .unwrap();
                    let expected = v.stage.origin
                        + point(
                            px(n.bounds().x * v.zoom),
                            px((n.bounds().y + 30. * line as f32) * v.zoom),
                        );
                    assert_eq!(
                        actual.origin, expected,
                        "current native bounds for {text:?}"
                    );
                    assert_eq!(
                        v.character_index_for_point(expected, window, cx),
                        Some(index)
                    );
                })
            });
            cx.run_until_parked();
            cx.update(|window, cx| {
                let caret = view.update(cx, |v, cx| {
                    v.bounds_for_range(index..index, v.stage, window, cx)
                        .unwrap()
                });
                window.draw(cx).clear(cx);
                let scale = window.scale_factor();
                assert!(
                    window.painted_quads().iter().any(|q| (q.bounds.origin.x.0
                        - f32::from(caret.origin.x) * scale)
                        .abs()
                        < 0.01
                        && (q.bounds.origin.y.0 - f32::from(caret.origin.y) * scale).abs() < 0.01
                        && (q.bounds.size.width.0 - scale).abs() < 0.01),
                    "the painted caret matches native input bounds"
                );
            });
        }
    }
    #[gpui::test]
    fn composition_on_empty_paragraph_preserves_utf16_and_native_bounds(
        cx: &mut gpui::TestAppContext,
    ) {
        use gpui::EntityInputHandler;
        let (view, cx) = editor_window(cx);
        cx.simulate_keystrokes("t");
        let stage = cx.debug_bounds("editor-stage").unwrap();
        cx.simulate_click(stage.origin + point(px(40.), px(30.)), Modifiers::default());
        cx.update(|window, cx| {
            view.update(cx, |v, cx| {
                v.replace_text_in_range(None, "你😀\n\n", window, cx);
                assert_eq!(
                    v.text_for_range(1..3, &mut None, window, cx).as_deref(),
                    Some("😀")
                );
                v.replace_and_mark_text_in_range(Some(5..5), "汉", Some(0..0), window, cx);
                assert_eq!(v.marked_text_range(window, cx), Some(5..6));
                assert_eq!(
                    v.selected_text_range(false, window, cx).unwrap().range,
                    5..5
                );
                let actual = v.bounds_for_range(5..5, v.stage, window, cx).unwrap();
                let b = v
                    .document
                    .scene
                    .node(v.editing.as_ref().unwrap().id)
                    .unwrap()
                    .bounds();
                assert_eq!(
                    actual.origin,
                    v.stage.origin + point(px(b.x * v.zoom), px((b.y + 60.) * v.zoom))
                );
                v.unmark_text(window, cx);
                v.set_selected_text_range(0..0, window, cx);
                let back = v.bounds_for_range(0..0, v.stage, window, cx).unwrap();
                assert_eq!(
                    back.origin,
                    v.stage.origin + point(px(b.x * v.zoom), px(b.y * v.zoom))
                );
            })
        });
    }
    #[gpui::test]
    fn independent_editor_tracks_forced_and_system_theme_changes(cx: &mut gpui::TestAppContext) {
        let (_, cx) = editor_window(cx);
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
                let (canvas, surface, border) = if dark {
                    (0x101214, 0x1c2023, 0x444a50)
                } else {
                    (0xffffff, 0xf5f3f1, 0xe4e4e4)
                };
                assert!(
                    quads
                        .iter()
                        .any(|q| q.background == gpui::solid_background(rgb(canvas)))
                );
                assert!(
                    quads
                        .iter()
                        .any(|q| q.background == gpui::solid_background(rgb(surface)))
                );
                assert!(quads.iter().any(|q| q.border_color == rgb(border).into()));
            });
        }
    }
    #[gpui::test]
    fn independent_editor_renders_live_dark_preference(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            let mut registry = Editors::default();
            registry.lifecycle.open();
            cx.set_global(registry);
            cx.set_global(crate::appearance::LiveTheme(
                vane_core::theme::ThemePreference::Dark,
            ));
        });
        let background = Rc::new(Background::new().unwrap());
        let (_, cx) = cx.add_window_view(move |window, cx| {
            let raster = Raster {
                width: 800,
                height: 400,
                rgba: vec![255; 800 * 400 * 4],
            };
            let preview = image(&raster).unwrap();
            Editor::new(1, raster, preview, background, Locale::English, window, cx)
        });
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
            assert!(
                window
                    .painted_quads()
                    .iter()
                    .any(|q| q.background == gpui::solid_background(rgb(0x101214))),
                "the real editor root/header must use the dark canvas"
            );
        });
    }
    #[gpui::test]
    fn delayed_translate_export_ignores_stale_success_error_and_closed_window(
        cx: &mut gpui::TestAppContext,
    ) {
        let directory = tempfile::tempdir().unwrap();
        let (view, cx) = editor_window(cx);
        let background = view.read_with(cx, |v, _| v.background.clone());
        let (sender, receiver) = async_channel::bounded(1);
        cx.update(|_, cx| {
            cx.set_global(crate::translation::TranslationDirectory(
                directory.path().to_path_buf(),
            ));
            cx.set_global(ReviewExportGate {
                delivery: Some(receiver),
                worker: None,
            });
        });
        let initial = cx.update(|_, cx| {
            crate::translation::open(None, background.clone(), Locale::English, cx)
        });
        cx.run_until_parked();
        drop(initial);
        assert_eq!(cx.windows().len(), 2);

        // Start a delayed translate export A, then supersede it with B before A delivers.
        view.update_in(cx, |v, window, cx| {
            v.export(ExportAction::Translate, window, cx)
        });
        let worker = cx.update(|_, cx| cx.global_mut::<ReviewExportGate>().worker.take().unwrap());
        let old_rendered = worker.recv_blocking().unwrap();
        let newer = cx.update(|_, cx| {
            crate::translation::open(None, background.clone(), Locale::Chinese, cx)
        });
        cx.run_until_parked();
        drop(newer);
        sender.try_send(old_rendered).unwrap();
        cx.run_until_parked();
        assert!(!view.read_with(cx, |v, _| v.busy));
        assert!(view.read_with(cx, |v, _| v.error.is_none()));
        assert_eq!(cx.windows().len(), 2);
        assert_eq!(
            cx.update(|_, cx| crate::translation::latest_locale_for_test(cx)),
            Some(Locale::Chinese)
        );

        // Start another delayed translate export, then supersede it and fail A: error is ignored.
        let (sender, receiver) = async_channel::bounded(1);
        cx.update(|_, cx| {
            cx.set_global(ReviewExportGate {
                delivery: Some(receiver),
                worker: None,
            });
        });
        view.update_in(cx, |v, window, cx| {
            v.export(ExportAction::Translate, window, cx)
        });
        let _worker = cx.update(|_, cx| cx.global_mut::<ReviewExportGate>().worker.take().unwrap());
        let _ = cx.update(|_, cx| crate::translation::begin_input(cx));
        sender
            .try_send(Err(anyhow::anyhow!("stale translate export failed")))
            .unwrap();
        cx.run_until_parked();
        assert!(!view.read_with(cx, |v, _| v.busy));
        assert!(view.read_with(cx, |v, _| v.error.is_none()));
        assert_eq!(cx.windows().len(), 2);

        // Closing the reused translation window invalidates a delayed translate export targeting it.
        let (sender, receiver) = async_channel::bounded(1);
        cx.update(|_, cx| {
            cx.set_global(ReviewExportGate {
                delivery: Some(receiver),
                worker: None,
            });
        });
        view.update_in(cx, |v, window, cx| {
            v.export(ExportAction::Translate, window, cx)
        });
        let worker = cx.update(|_, cx| cx.global_mut::<ReviewExportGate>().worker.take().unwrap());
        let rendered = worker.recv_blocking().unwrap();
        cx.update(|_, cx| {
            crate::translation::close_all_for_test(cx);
        });
        cx.run_until_parked();
        assert_eq!(cx.windows().len(), 1);
        sender.try_send(rendered).unwrap();
        cx.run_until_parked();
        assert!(!view.read_with(cx, |v, _| v.busy));
        assert!(view.read_with(cx, |v, _| v.error.is_none()));
        assert_eq!(cx.windows().len(), 1);
    }

    #[gpui::test]
    fn text_editing_blocks_tool_shortcuts_and_click_sets_caret(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            let mut registry = Editors::default();
            registry.lifecycle.open();
            cx.set_global(registry);
        });
        let background = Rc::new(Background::new().unwrap());
        let (view, cx) = cx.add_window_view(move |window, cx| {
            let raster = Raster {
                width: 800,
                height: 400,
                rgba: vec![255; 800 * 400 * 4],
            };
            let preview = image(&raster).unwrap();
            Editor::new(1, raster, preview, background, Locale::English, window, cx)
        });
        cx.simulate_keystrokes("t");
        let bounds = cx.debug_bounds("editor-stage").unwrap();
        let start = bounds.origin + point(px(40.), px(30.));
        cx.simulate_click(start, Modifiers::default());
        cx.simulate_keystrokes("r a p h m");
        view.read_with(cx, |v, _| {
            assert_eq!(v.tool, Tool::Text);
            assert!(v.editing.is_some());
            assert!(!v.editing.as_ref().unwrap().buffer.text.is_empty());
        });
        // A click inside an active annotation should keep native input active and set the insertion caret.
        cx.simulate_click(start + point(px(1.), px(8.)), Modifiers::default());
        view.read_with(cx, |v, _| {
            assert!(
                v.editing.is_some(),
                "Clicking editable text keeps native input active"
            );
            assert_eq!(v.editing.as_ref().unwrap().buffer.selection, 0..0);
        });
    }
}
