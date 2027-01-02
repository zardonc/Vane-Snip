//! Password input that keeps application-owned text in a fixed, zeroizing buffer.
use crate::secret_buffer::SecretBuffer;
use gpui::{
    App, Autocapitalize, Bounds, ClipboardItem, Context, CursorStyle, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, FocusHandle, Focusable, GlobalElementId,
    KeyBinding, LayoutId, MouseButton, MouseDownEvent, PaintQuad, Pixels, Point, Role, ShapedLine,
    SharedString, Style, TextInputAction, TextInputConfiguration, TextRun, UTF16Selection, Window,
    actions, div, fill, point, prelude::*, px, relative, rgb, size,
};
use gpui_kit::base::TestSupportExt as _;
use std::ops::Range;
use zeroize::Zeroizing;

const MASK_CHAR: char = '•';

actions!(
    secret_input,
    [
        Backspace,
        Delete,
        Left,
        Right,
        SelectLeft,
        SelectRight,
        SelectAll,
        Home,
        End,
        SelectHome,
        SelectEnd,
        Paste,
        Copy,
        Cut,
    ]
);

pub(crate) fn init(cx: &mut App) {
    let context = Some("SecretInput");
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, context),
        KeyBinding::new("delete", Delete, context),
        KeyBinding::new("left", Left, context),
        KeyBinding::new("right", Right, context),
        KeyBinding::new("shift-left", SelectLeft, context),
        KeyBinding::new("shift-right", SelectRight, context),
        KeyBinding::new("ctrl-a", SelectAll, context),
        KeyBinding::new("home", Home, context),
        KeyBinding::new("end", End, context),
        KeyBinding::new("shift-home", SelectHome, context),
        KeyBinding::new("shift-end", SelectEnd, context),
        KeyBinding::new("ctrl-v", Paste, context),
        KeyBinding::new("shift-insert", Paste, context),
        KeyBinding::new("ctrl-c", Copy, context),
        KeyBinding::new("ctrl-x", Cut, context),
    ]);
}

pub(crate) struct SecretInput {
    focus: FocusHandle,
    secret: SecretBuffer,
    selection: Range<usize>,
    reversed: bool,
    marked: Option<Range<usize>>,
    layout: Option<ShapedLine>,
    bounds: Option<Bounds<Pixels>>,
    aria_label: SharedString,
}

pub(crate) struct Change;
impl gpui::EventEmitter<Change> for SecretInput {}

impl SecretInput {
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            secret: SecretBuffer::new(),
            selection: 0..0,
            reversed: false,
            marked: None,
            layout: None,
            bounds: None,
            aria_label: "API key".into(),
        }
    }

    pub(crate) fn value(&self) -> &str {
        self.secret.as_str()
    }

    pub(crate) fn set_aria_label(&mut self, label: impl Into<SharedString>) {
        self.aria_label = label.into();
    }

    pub(crate) fn clear(&mut self, window: &Window, cx: &mut Context<Self>) {
        let had_content = !self.secret.is_empty() || self.marked.is_some();
        let had_selection = !self.selection.is_empty() || self.selection.start != 0;
        self.secret.clear();
        self.selection = 0..0;
        self.marked = None;
        self.reversed = false;
        if had_content {
            window.notify_text_input_changed(&self.focus);
            cx.emit(Change);
            cx.notify();
        } else if had_selection {
            window.notify_text_selection_changed(&self.focus);
            cx.notify();
        }
    }

    fn cursor(&self) -> usize {
        if self.reversed {
            self.selection.start
        } else {
            self.selection.end
        }
    }

    fn previous(&self, offset: usize) -> usize {
        self.value()[..offset]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i)
    }

    fn next(&self, offset: usize) -> usize {
        self.value()[offset..]
            .chars()
            .next()
            .map_or(offset, |c| offset + c.len_utf8())
    }

    fn set_cursor(&mut self, offset: usize, select: bool, window: &Window, cx: &mut Context<Self>) {
        if select {
            let anchor = if self.reversed {
                self.selection.end
            } else {
                self.selection.start
            };
            self.selection = anchor.min(offset)..anchor.max(offset);
            self.reversed = offset < anchor;
        } else {
            self.selection = offset..offset;
            self.reversed = false;
        }
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn left(&mut self, _: &Left, w: &mut Window, cx: &mut Context<Self>) {
        let n = if self.selection.is_empty() {
            self.previous(self.cursor())
        } else {
            self.selection.start
        };
        self.set_cursor(n, false, w, cx);
    }

    fn right(&mut self, _: &Right, w: &mut Window, cx: &mut Context<Self>) {
        let n = if self.selection.is_empty() {
            self.next(self.cursor())
        } else {
            self.selection.end
        };
        self.set_cursor(n, false, w, cx);
    }

    fn select_left(&mut self, _: &SelectLeft, w: &mut Window, cx: &mut Context<Self>) {
        self.set_cursor(self.previous(self.cursor()), true, w, cx);
    }

    fn select_right(&mut self, _: &SelectRight, w: &mut Window, cx: &mut Context<Self>) {
        self.set_cursor(self.next(self.cursor()), true, w, cx);
    }

    fn select_all(&mut self, _: &SelectAll, w: &mut Window, cx: &mut Context<Self>) {
        self.selection = 0..self.value().len();
        self.reversed = false;
        w.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn home(&mut self, _: &Home, w: &mut Window, cx: &mut Context<Self>) {
        self.set_cursor(0, false, w, cx);
    }

    fn end(&mut self, _: &End, w: &mut Window, cx: &mut Context<Self>) {
        self.set_cursor(self.value().len(), false, w, cx);
    }

    fn select_home(&mut self, _: &SelectHome, w: &mut Window, cx: &mut Context<Self>) {
        self.set_cursor(0, true, w, cx);
    }

    fn select_end(&mut self, _: &SelectEnd, w: &mut Window, cx: &mut Context<Self>) {
        self.set_cursor(self.value().len(), true, w, cx);
    }

    fn backspace(&mut self, _: &Backspace, w: &mut Window, cx: &mut Context<Self>) {
        let range = if self.selection.is_empty() {
            self.previous(self.cursor())..self.cursor()
        } else {
            self.selection.clone()
        };
        if self.replace(range, "", w, cx) {
            self.marked = None;
        }
    }

    fn delete(&mut self, _: &Delete, w: &mut Window, cx: &mut Context<Self>) {
        let range = if self.selection.is_empty() {
            self.cursor()..self.next(self.cursor())
        } else {
            self.selection.clone()
        };
        if self.replace(range, "", w, cx) {
            self.marked = None;
        }
    }

    fn paste_item(&mut self, item: ClipboardItem, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = item.text() {
            let text = Zeroizing::new(text);
            if text.contains(['\r', '\n']) {
                w.play_system_bell();
                return;
            }
            self.replace_text_in_range(None, &text, w, cx);
        }
    }

    fn paste_action(&mut self, _: &Paste, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(item) = cx.read_from_clipboard() {
            self.paste_item(item, w, cx);
        }
    }

    fn block_clipboard(&mut self, w: &mut Window) {
        w.play_system_bell();
    }

    fn offset_from_utf16(&self, n: usize) -> usize {
        let mut count = 0;
        for (i, c) in self.value().char_indices() {
            if count >= n {
                return i;
            }
            count += c.len_utf16();
        }
        self.value().len()
    }

    fn to_utf16(&self, n: usize) -> usize {
        self.value()[..n].encode_utf16().count()
    }

    fn range_from_utf16(&self, r: Range<usize>) -> Range<usize> {
        let start = self.offset_from_utf16(r.start.min(r.end));
        let end = self.offset_from_utf16(r.start.max(r.end));
        start..end
    }

    fn to_range(&self, r: Range<usize>) -> Range<usize> {
        self.to_utf16(r.start)..self.to_utf16(r.end)
    }

    fn replace(
        &mut self,
        range: Range<usize>,
        text: &str,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if text.contains(['\r', '\n']) {
            w.play_system_bell();
            return false;
        }
        if range.is_empty() && text.is_empty() {
            return true;
        }
        let end = range.start + text.len();
        if !self.secret.replace(range, text) {
            w.play_system_bell();
            return false;
        }
        self.selection = end..end;
        self.reversed = false;
        w.notify_text_input_changed(&self.focus);
        cx.emit(Change);
        cx.notify();
        true
    }

    fn mask_offset(&self, byte: usize) -> usize {
        self.value()[..byte].chars().count() * MASK_CHAR.len_utf8()
    }

    fn mouse_down(&mut self, e: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        w.focus(&self.focus, cx);
        w.request_virtual_keyboard();
        let pos = match (&self.layout, self.bounds) {
            (Some(line), Some(bounds)) => {
                line.closest_index_for_x(e.position.x - bounds.left()) / MASK_CHAR.len_utf8()
            }
            _ => 0,
        };
        let offset = self
            .value()
            .char_indices()
            .nth(pos)
            .map_or(self.value().len(), |(i, _)| i);
        self.set_cursor(offset, e.modifiers.shift, w, cx);
    }
}

impl Focusable for SecretInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl EntityInputHandler for SecretInput {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(range);
        let range_utf16 = self.to_range(range);
        let utf16_len = range_utf16.len();
        *actual = Some(range_utf16);
        // Never expose plaintext back out to platform/IME/accessibility queries.
        Some(MASK_CHAR.to_string().repeat(utf16_len))
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.to_range(self.selection.clone()),
            reversed: self.reversed,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selection = self.range_from_utf16(range);
        self.reversed = false;
        w.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.value().encode_utf16().count())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.clone().map(|r| self.to_range(r))
    }

    fn unmark_text(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.marked.take().is_some() {
            w.notify_text_input_changed(&self.focus);
            cx.notify();
        }
    }

    fn paste(&mut self, item: ClipboardItem, w: &mut Window, cx: &mut Context<Self>) {
        self.paste_item(item, w, cx);
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range
            .map(|r| self.range_from_utf16(r))
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.selection.clone());
        if self.replace(range, text, w, cx) {
            self.marked = None;
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range
            .map(|r| self.range_from_utf16(r))
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.selection.clone());
        let start = range.start;
        if self.replace(range, text, w, cx) {
            self.marked = if text.is_empty() {
                None
            } else {
                Some(start..start + text.len())
            };
            if let Some(sel) = selected {
                let base = self.to_utf16(start);
                let len = text.encode_utf16().count();
                let s = sel.start.min(sel.end).min(len);
                let e = sel.start.max(sel.end).min(len);
                self.selection = self.range_from_utf16(base + s..base + e);
                self.reversed = false;
                w.notify_text_selection_changed(&self.focus);
            }
        }
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let r = self.range_from_utf16(range);
        let line = self.layout.as_ref()?;
        Some(Bounds::from_corners(
            point(
                bounds.left() + line.x_for_index(self.mask_offset(r.start)),
                bounds.top(),
            ),
            point(
                bounds.left() + line.x_for_index(self.mask_offset(r.end)),
                bounds.bottom(),
            ),
        ))
    }

    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let x = p.x - self.bounds?.left();
        let n = self.layout.as_ref()?.closest_index_for_x(x) / MASK_CHAR.len_utf8();
        let byte = self
            .value()
            .char_indices()
            .nth(n)
            .map_or(self.value().len(), |(i, _)| i);
        Some(self.to_utf16(byte))
    }

    fn text_input_configuration(
        &mut self,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> TextInputConfiguration {
        TextInputConfiguration {
            autocorrect: false,
            autocapitalize: Autocapitalize::None,
            suggestions: false,
            input_action: TextInputAction::Done,
        }
    }
}

struct TextElement(Entity<SecretInput>);

struct PaintState {
    line: Option<ShapedLine>,
    cursor: Option<PaintQuad>,
    selection: Option<PaintQuad>,
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = PaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        w: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut s = Style::default();
        s.size.width = relative(1.).into();
        s.size.height = w.line_height().into();
        (w.request_layout(s, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        b: Bounds<Pixels>,
        _: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) -> PaintState {
        let palette = crate::appearance::palette(w, cx);
        let input = self.0.read(cx);
        let mask = MASK_CHAR.to_string().repeat(input.value().chars().count());
        let style = w.text_style();
        let run = TextRun {
            len: mask.len(),
            font: style.font(),
            color: style.color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = w.text_system().shape_line(
            mask.into(),
            style.font_size.to_pixels(w.rem_size()),
            &[run],
            None,
        );
        let x = |byte| b.left() + line.x_for_index(input.mask_offset(byte));
        let (selection, cursor) = if input.selection.is_empty() {
            (
                None,
                Some(fill(
                    Bounds::new(
                        point(x(input.cursor()), b.top()),
                        size(px(2.), b.size.height),
                    ),
                    rgb(palette.ink),
                )),
            )
        } else {
            (
                Some(fill(
                    Bounds::from_corners(
                        point(x(input.selection.start), b.top()),
                        point(x(input.selection.end), b.bottom()),
                    ),
                    rgb(palette.peach),
                )),
                None,
            )
        };
        PaintState {
            line: Some(line),
            cursor,
            selection,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        b: Bounds<Pixels>,
        _: &mut (),
        s: &mut PaintState,
        w: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.0.read(cx).focus.clone();
        w.handle_input(&focus, ElementInputHandler::new(b, self.0.clone()), cx);
        if let Some(q) = s.selection.take() {
            w.paint_quad(q);
        }
        let line = s.line.take().unwrap();
        let _ = line.paint(
            b.origin,
            w.line_height(),
            gpui::TextAlign::Left,
            None,
            w,
            cx,
        );
        if focus.is_focused(w)
            && let Some(q) = s.cursor.take()
        {
            w.paint_quad(q);
        }
        self.0.update(cx, |input, _| {
            input.layout = Some(line);
            input.bounds = Some(b);
        });
    }
}

impl Render for SecretInput {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = crate::appearance::palette(w, cx);
        div()
            .id("secret-input")
            .test_support()
            .key_context("SecretInput")
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .role(Role::PasswordInput)
            .aria_label(self.aria_label.clone())
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::select_end))
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::paste_action))
            .on_action(cx.listener(|this, _: &Copy, w, _| this.block_clipboard(w)))
            .on_action(cx.listener(|this, _: &Cut, w, _| this.block_clipboard(w)))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .flex_1()
            .min_w(px(160.))
            .p(px(6.))
            .bg(rgb(palette.canvas))
            .border_1()
            .border_color(rgb(palette.border))
            .rounded_md()
            .line_height(px(24.))
            .child(TextElement(cx.entity()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secret_buffer::MAX_KEY_BYTES;
    use gpui::TestAppContext;

    #[gpui::test]
    fn edit_paste_ime_and_masking_behave_safely(cx: &mut TestAppContext) {
        cx.update(init);
        let (input, cx) = cx.add_window_view(|_, cx| SecretInput::new(cx));
        cx.update(|window, cx| {
            let focus = input.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        });
        cx.simulate_input("sk-é🙂");
        cx.run_until_parked();
        cx.update(|window, cx| {
            input.update(cx, |input, cx| {
                assert_eq!(input.value(), "sk-é🙂");
                // text_for_range must never return plaintext.
                let mut actual = None;
                let range_text = input.text_for_range(0..6, &mut actual, window, cx);
                assert_eq!(actual, Some(0..6));
                assert_eq!(range_text.as_deref(), Some("••••••"));
                assert!(!range_text.unwrap().contains("sk"));
                // text_input_configuration disables assistance.
                let config = input.text_input_configuration(window, cx);
                assert!(!config.autocorrect);
                assert!(!config.suggestions);
                assert_eq!(config.autocapitalize, Autocapitalize::None);
                assert_eq!(config.input_action, TextInputAction::Done);
                // IME composition marks and replaces inside SecretBuffer.
                input.replace_and_mark_text_in_range(None, "拼", Some(0..1), window, cx);
                assert_eq!(input.value(), "sk-é🙂拼");
                assert!(input.marked_text_range(window, cx).is_some());
                input.replace_text_in_range(None, "A", window, cx);
                assert_eq!(input.value(), "sk-é🙂A");
                assert!(input.marked_text_range(window, cx).is_none());
                // Multiline text and EntityInputHandler::paste reject newlines.
                input.paste(ClipboardItem::new_string("line1\nline2".into()), window, cx);
                assert_eq!(input.value(), "sk-é🙂A");
                input.replace_text_in_range(None, "bad\r\ntext", window, cx);
                assert_eq!(input.value(), "sk-é🙂A");
                // Valid paste works.
                input.paste(ClipboardItem::new_string("99".into()), window, cx);
                assert_eq!(input.value(), "sk-é🙂A99");
                // Oversized paste is rejected without losing existing text.
                input.paste(
                    ClipboardItem::new_string("x".repeat(MAX_KEY_BYTES)),
                    window,
                    cx,
                );
                assert_eq!(input.value(), "sk-é🙂A99");
            });
        });

        // Copy and Cut must not place plaintext on the clipboard or modify input.
        cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("keep".into())));
        cx.simulate_keystrokes("ctrl-a");
        cx.simulate_keystrokes("ctrl-c");
        cx.simulate_keystrokes("ctrl-x");
        cx.run_until_parked();
        assert_eq!(
            cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text())),
            Some("keep".into())
        );
        assert_eq!(
            cx.update(|_, cx| input.read(cx).value().to_string()),
            "sk-é🙂A99"
        );

        // Selection movement (home/end/shift-home/shift-end/backspace/delete).
        cx.simulate_keystrokes("home");
        cx.simulate_keystrokes("delete");
        assert_eq!(
            cx.update(|_, cx| input.read(cx).value().to_string()),
            "k-é🙂A99"
        );
        cx.simulate_keystrokes("end");
        cx.simulate_keystrokes("backspace");
        assert_eq!(
            cx.update(|_, cx| input.read(cx).value().to_string()),
            "k-é🙂A9"
        );
        cx.simulate_keystrokes("shift-home");
        cx.simulate_input("z");
        assert_eq!(cx.update(|_, cx| input.read(cx).value().to_string()), "z");
    }

    #[gpui::test]
    fn clear_on_non_empty_emits_change_and_empty_clear_does_not(cx: &mut TestAppContext) {
        let (input, cx) = cx.add_window_view(|_, cx| SecretInput::new(cx));
        let count = std::rc::Rc::new(std::cell::Cell::new(0usize));
        let counter = count.clone();
        let _sub = cx.update(|_, cx| {
            cx.subscribe(&input, move |_, _: &Change, _| {
                counter.set(counter.get() + 1);
            })
        });
        // Clearing an already-empty buffer must not emit Change.
        cx.update(|window, cx| input.update(cx, |i, cx| i.clear(window, cx)));
        assert_eq!(count.get(), 0);
        // Typing emits Change, clearing non-empty emits Change, clearing again does not.
        cx.update(|window, cx| {
            input.update(cx, |i, cx| i.replace_text_in_range(None, "abc", window, cx))
        });
        assert_eq!(count.get(), 1);
        cx.update(|window, cx| input.update(cx, |i, cx| i.clear(window, cx)));
        assert_eq!(count.get(), 2);
        assert_eq!(cx.update(|_, cx| input.read(cx).value().to_string()), "");
        cx.update(|window, cx| input.update(cx, |i, cx| i.clear(window, cx)));
        assert_eq!(count.get(), 2);
    }

    #[gpui::test]
    fn exposes_password_role_and_localized_label(cx: &mut TestAppContext) {
        let (input, cx) = cx.add_window_view(|_, cx| {
            let mut input = SecretInput::new(cx);
            input.set_aria_label("API 密钥");
            input
        });
        cx.simulate_resize(gpui::size(px(400.), px(100.)));
        cx.run_until_parked();
        let snapshot = cx.update(|window, _| {
            gpui_kit::base::test_support::snapshots(window)
                .into_iter()
                .find(|el| el.role() == Some(Role::PasswordInput))
                .expect("password input accessibility node")
        });
        assert_eq!(snapshot.label(), Some("API 密钥"));
        drop(input);
    }
}
