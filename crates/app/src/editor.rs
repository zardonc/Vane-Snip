//! Independent GPUI image editor. No capture or annotated image is persisted automatically.
use crate::{editor_document::EditorDocument, native, output, shell::pill};
use gpui::{
    AnyWindowHandle, App, Bounds, Context, DispatchPhase, ElementInputHandler, FocusHandle, Global,
    KeyBinding, MouseButton, RenderImage, Task, WeakEntity, Window, canvas, div, img, point,
    prelude::*, px, rgb,
};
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
    runtime::Background,
    theme::{Appearance, Palette},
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
    fn(Raster, bool, Rc<Background>, Locale, &mut App) -> Task<anyhow::Result<()>>;
pub struct RecognitionHook(pub RecognitionCallback);
impl Global for RecognitionHook {}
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
        theme.colors.button_primary = rgb(0x29cc57).into();
        theme.colors.button_primary_foreground = rgb(0x002107).into();
        theme.colors.button_primary_hover = rgb(0x28c554).into();
        theme.colors.button_primary_active = rgb(0x27c252).into();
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
}
#[derive(Clone, Copy)]
enum ExportAction {
    Copy,
    Save,
    Recognize(bool),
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
                self.styles = cx.global::<Editors>().styles.clone();
                self.selected = None;
                self.editing = None;
                self.drag = None;
                self.revision += 1;
                self.busy = false;
                self.error = None;
                self.zoom_adjust = 1.;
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
            let byte = self
                .carets
                .iter()
                .min_by(|(_, a), (_, b)| a.distance(p).total_cmp(&b.distance(p)))
                .map(|(byte, _)| *byte)
                .unwrap_or(0);
            if let Some(edit) = self.editing.as_mut() {
                edit.buffer.selection = byte..byte;
            }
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
    fn moved(&mut self, event: &gpui::MouseMoveEvent, cx: &mut Context<Self>) {
        let p = self.physical(event.position);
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
        });
        window.notify_text_input_changed(&self.focus);
        self.changed(cx);
    }
    pub(super) fn finish_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
        self.finish_text(window, cx);
        if let Some(drag) = self.drag.take() {
            native::release_mouse();
            self.document.commit(drag.before);
        }
        let owner = match native::hwnd(window) {
            Ok(owner) => owner as usize,
            Err(error) => {
                self.error = Some(error.to_string());
                return;
            }
        };
        self.busy = true;
        self.error = None;
        let source = self.source.clone();
        let scene = self.document.scene.clone();
        let renderer = self.renderer.clone();
        let visible = !matches!(action, ExportAction::Recognize(_)) || !self.ignore_annotations;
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
            }
        });
        cx.spawn(async move |this, cx| {
            let result = result.recv().await;
            let _ = this.update(cx, |view, cx| {
                view.busy = false;
                match result {
                    Ok(Ok(Some(raster))) => {
                        if let ExportAction::Recognize(qr) = action {
                            if let Some(hook) = cx.try_global::<RecognitionHook>().map(|h| h.0) {
                                let task =
                                    hook(raster, qr, view.background.clone(), view.locale, cx);
                                cx.spawn(async move |this, cx| {
                                    if let Err(error) = task.await {
                                        let _ = this.update(cx, |view, cx| {
                                            view.error = Some(error.to_string());
                                            cx.notify();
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
                    Ok(Err(error)) => view.error = Some(error.to_string()),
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
    cx: &App,
) -> gpui_kit::component::button::Button {
    let button = pill(
        id,
        label,
        false,
        Palette::for_appearance(Appearance::Light),
        cx,
    );
    if active {
        button.bg(rgb(0)).custom(
            gpui_kit::component::button::ButtonCustomVariant::new(cx)
                .color(rgb(0).into())
                .foreground(rgb(0xffffff).into())
                .hover(rgb(0x202020).into())
                .active(rgb(0x202020).into())
                .shadow(false),
        )
    } else {
        button
    }
}
impl Editor {
    fn styles_bar(&self, cx: &Context<Self>) -> gpui::Div {
        use gpui_kit::component::{button::Button, menu::PopupMenuItem};
        let style = &self.styles[self.tool.index()];
        let mut bar = div()
            .flex()
            .items_center()
            .gap_1()
            .px_3()
            .py_2()
            .rounded_full()
            .bg(rgb(0xffffff))
            .border_1()
            .border_color(rgb(0xe4e4e4))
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
                    editor_button("width-less", "−", false, cx)
                        .on_click(cx.listener(|v, _, _, cx| v.style_change(|s| s.width -= 1., cx))),
                )
                .child(div().text_sm().child(format!(
                    "{} {:.0}px",
                    self.text("editor_width"),
                    style.width
                )))
                .child(
                    editor_button("width-more", "+", false, cx)
                        .on_click(cx.listener(|v, _, _, cx| v.style_change(|s| s.width += 1., cx))),
                );
        }
        if self.tool == Tool::Highlighter {
            bar = bar
                .child(
                    editor_button("opacity-less", "−", false, cx).on_click(
                        cx.listener(|v, _, _, cx| v.style_change(|s| s.opacity -= 0.05, cx)),
                    ),
                )
                .child(
                    div()
                        .text_sm()
                        .child(format!("{:.0}%", style.opacity * 100.)),
                )
                .child(editor_button("opacity-more", "+", false, cx).on_click(
                    cx.listener(|v, _, _, cx| v.style_change(|s| s.opacity += 0.05, cx)),
                ));
        }
        if self.tool == Tool::Text {
            let families = self.fonts.clone();
            let weak = cx.weak_entity();
            bar = bar
                .child(
                    DropdownButton::new("editor-font-dropdown")
                        .button(editor_button("editor-font", style.font.clone(), false, cx))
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
                    editor_button("font-less", "−", false, cx).on_click(
                        cx.listener(|v, _, _, cx| v.style_change(|s| s.font_size -= 2., cx)),
                    ),
                )
                .child(div().text_sm().child(format!("{:.0}px", style.font_size)))
                .child(editor_button("font-more", "+", false, cx).on_click(
                    cx.listener(|v, _, _, cx| v.style_change(|s| s.font_size += 2., cx)),
                ));
        }
        if self.tool == Tool::Redact {
            bar = bar
                .child(
                    editor_button(
                        "mosaic-mode",
                        self.text("editor_mosaic"),
                        style.filter == Filter::Mosaic,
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
                    editor_button("filter-less", "−", false, cx).on_click(cx.listener(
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
                    editor_button("filter-more", "+", false, cx).on_click(cx.listener(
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
impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::component::menu::PopupMenuItem;
        let viewport = window.viewport_size();
        let fit = ((f32::from(viewport.width) - 80.) / self.source.width as f32)
            .min((f32::from(viewport.height) - 280.) / self.source.height as f32)
            .max(0.01);
        self.zoom = (fit * self.zoom_adjust).max(0.01);
        let zoom = self.zoom;
        let canvas_width = self.source.width as f32 * zoom;
        let canvas_height = self.source.height as f32 * zoom;
        let pinned = cx.global::<Editors>().lifecycle.is_pinned(self.id);
        let palette = Palette::for_appearance(Appearance::Light);
        let weak = cx.weak_entity();
        let menu_weak = weak.clone();
        let ignore = self.ignore_annotations;
        let recognize_text = self.text("editor_recognize_text");
        let recognize_qr = self.text("editor_recognize_qr");
        let ignore_label = self.text("editor_ignore_annotations");
        let recognition = DropdownButton::new("editor-recognition-dropdown")
            .button(
                pill(
                    "editor-recognize",
                    self.text("editor_recognize"),
                    true,
                    palette,
                    cx,
                )
                .disabled(self.busy)
                .on_click(
                    cx.listener(|v, _, w, cx| v.export(ExportAction::Recognize(false), w, cx)),
                ),
            )
            .dropdown_menu(move |menu, _, _| {
                let text = menu_weak.clone();
                let qr = menu_weak.clone();
                let toggle = menu_weak.clone();
                menu.item(
                    PopupMenuItem::new(recognize_text.clone()).on_click(move |_, w, cx| {
                        let _ = text
                            .update(cx, |v, cx| v.export(ExportAction::Recognize(false), w, cx));
                    }),
                )
                .item(
                    PopupMenuItem::new(recognize_qr.clone()).on_click(move |_, w, cx| {
                        let _ =
                            qr.update(cx, |v, cx| v.export(ExportAction::Recognize(true), w, cx));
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
            });
        let top = div()
            .flex()
            .h(px(52.))
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .px_4()
            .bg(rgb(0xffffff))
            .border_b_1()
            .border_color(rgb(0xe4e4e4))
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
                                0x1a7a3a
                            } else {
                                0x666666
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
                            cx,
                        )
                        .on_click(cx.listener(|v, _, w, cx| v.pin(w, cx))),
                    )
                    .child(
                        pill("editor-copy", self.text("copy"), false, palette, cx)
                            .disabled(self.busy)
                            .on_click(
                                cx.listener(|v, _, w, cx| v.export(ExportAction::Copy, w, cx)),
                            ),
                    )
                    .child(
                        pill("editor-save", self.text("save"), false, palette, cx)
                            .disabled(self.busy)
                            .on_click(
                                cx.listener(|v, _, w, cx| v.export(ExportAction::Save, w, cx)),
                            ),
                    )
                    .child(recognition),
            );
        let grid = canvas(
            |_, _, _| {},
            |bounds, _, window, _| {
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
                    window.paint_path(path, rgb(0xebe8e5));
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
            .bg(rgb(0xffffff))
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
                        window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble {
                                let _ = move_weak.update(cx, |view, cx| view.moved(event, cx));
                            }
                        });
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
                                let pos = view.caret(edit.buffer.selection.end);
                                let h = view
                                    .document
                                    .scene
                                    .node(edit.id)
                                    .map(|n| n.style.font_size * 1.25)
                                    .unwrap_or(24.);
                                window.paint_quad(gpui::fill(
                                    Bounds::new(
                                        bounds.origin + point(px(pos.x * zoom), px(pos.y * zoom)),
                                        gpui::size(px(1.), px(h * zoom)),
                                    ),
                                    rgb(0),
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
                        .bg(rgb(0xffffff))
                        .border_1()
                        .border_color(rgb(0x207eeb)),
                );
            }
        }
        let mut dock = div()
            .flex()
            .items_center()
            .gap_1()
            .p_2()
            .rounded_full()
            .bg(rgb(0xffffff))
            .border_1()
            .border_color(rgb(0xe4e4e4))
            .shadow_lg();
        for (tool, id, key) in [
            (Tool::Rectangle, "tool-rectangle", "editor_rectangle"),
            (Tool::Arrow, "tool-arrow", "editor_arrow"),
            (Tool::Pen, "tool-pen", "editor_pen"),
            (Tool::Highlighter, "tool-highlighter", "editor_highlighter"),
            (Tool::Text, "tool-text", "editor_text"),
            (Tool::Redact, "tool-redact", "editor_redact"),
        ] {
            dock = dock.child(
                editor_button(id, self.text(key), self.tool == tool, cx)
                    .disabled(self.busy)
                    .on_click(cx.listener(move |v, _, w, cx| v.choose_tool(tool, w, cx))),
            );
        }
        let actions = div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                editor_button("editor-undo", "↶", false, cx)
                    .disabled(!self.document.can_undo())
                    .on_click(cx.listener(|v, _, w, cx| {
                        v.finish_text(w, cx);
                        v.document.undo();
                        v.selected = None;
                        v.changed(cx);
                    })),
            )
            .child(
                editor_button("editor-redo", "↷", false, cx)
                    .disabled(!self.document.can_redo())
                    .on_click(cx.listener(|v, _, w, cx| {
                        v.finish_text(w, cx);
                        v.document.redo();
                        v.selected = None;
                        v.changed(cx);
                    })),
            )
            .child(
                editor_button("editor-delete", self.text("editor_delete"), false, cx)
                    .disabled(self.selected.is_none() || self.editing.is_some())
                    .on_click(cx.listener(|v, _, w, cx| v.delete(w, cx))),
            )
            .child(
                editor_button("editor-clear", self.text("editor_clear"), false, cx)
                    .disabled(self.document.scene.nodes.is_empty())
                    .on_click(cx.listener(|v, _, w, cx| {
                        v.finish_text(w, cx);
                        v.document.edit(EditorScene::clear);
                        v.selected = None;
                        v.changed(cx);
                    })),
            )
            .child(
                editor_button("editor-zoom-out", "−", false, cx).on_click(cx.listener(
                    |v, _, _, cx| {
                        v.zoom_adjust = (v.zoom_adjust / 1.2).max(0.2);
                        cx.notify();
                    },
                )),
            )
            .child(
                editor_button(
                    "editor-fit",
                    format!("{:.0}%", self.zoom * window.scale_factor() * 100.),
                    false,
                    cx,
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    v.zoom_adjust = 1.;
                    cx.notify();
                })),
            )
            .child(
                editor_button("editor-zoom-in", "+", false, cx).on_click(cx.listener(
                    |v, _, _, cx| {
                        v.zoom_adjust = (v.zoom_adjust * 1.2).min(4.);
                        cx.notify();
                    },
                )),
            );
        let bottom = div()
            .absolute()
            .bottom(px(16.))
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .child(self.styles_bar(cx))
            .child(dock)
            .child(actions);
        let mut bench = div()
            .flex_1()
            .pt(px(16.))
            .pb(px(180.))
            .min_h_0()
            .relative()
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(0xf5f3f1))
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
                    .bg(rgb(0xffede0))
                    .text_color(rgb(0xb43414))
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
            .font_family("Segoe UI")
            .text_color(rgb(0))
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
                    w.notify_text_selection_changed(&v.focus);
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|v, _: &TextCopy, _, cx| {
                if let Some(edit) = &v.editing {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                        edit.buffer.text[edit.buffer.selection.clone()].to_owned(),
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
                let tool = match e.keystroke.key.as_str() {
                    "r" => Some(Tool::Rectangle),
                    "a" => Some(Tool::Arrow),
                    "p" => Some(Tool::Pen),
                    "h" => Some(Tool::Highlighter),
                    "t" => Some(Tool::Text),
                    "m" => Some(Tool::Redact),
                    _ => None,
                };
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
