//! GPUI routes this handler to Windows IMM32; caret bounds come from the physical raster shaper.
use crate::editor::Editor;
use gpui::{Bounds, Context, EntityInputHandler, Pixels, UTF16Selection, Window, point, px, size};
use std::ops::Range;
impl Editor {
    pub(super) fn replace_text(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        marked: bool,
        selection: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(edit) = self.editing.as_mut() {
            edit.buffer.replace(range, text, marked, selection);
            edit.anchor = None;
            edit.caret_affinity = None;
            if let Some(node) = self.document.scene.node_mut(edit.id) {
                node.text = edit.buffer.text.clone();
            }
        }
        window.notify_text_input_changed(&self.focus);
        window.notify_text_selection_changed(&self.focus);
        self.changed(cx);
    }
    pub(super) fn text_key(
        &mut self,
        key: &str,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let visual = self.editing.as_ref().and_then(|edit| {
            if !matches!(key, "left" | "right") || edit.buffer.marked.is_some() {
                return None;
            }
            let selection = &edit.buffer.selection;
            let anchor = if shift {
                edit.anchor.unwrap_or(selection.start)
            } else {
                selection.start
            };
            let active = if shift && anchor == selection.end {
                selection.start
            } else {
                selection.end
            };
            if !shift && !selection.is_empty() {
                let a = (selection.start, self.caret(selection.start));
                let b = (selection.end, self.caret(selection.end));
                let order =
                    a.1.y
                        .total_cmp(&b.1.y)
                        .then_with(|| a.1.x.total_cmp(&b.1.x));
                return Some(if (key == "left") == order.is_lt() {
                    a
                } else {
                    b
                });
            }
            let current = self.active_caret(active);
            let right = key == "right";
            self.carets
                .iter()
                .copied()
                .filter(|(_, p)| {
                    let order =
                        p.y.total_cmp(&current.y)
                            .then_with(|| p.x.total_cmp(&current.x));
                    if right { order.is_gt() } else { order.is_lt() }
                })
                .min_by(|(a_index, a), (b_index, b)| {
                    let order = a.y.total_cmp(&b.y).then_with(|| a.x.total_cmp(&b.x));
                    let order = if right { order } else { order.reverse() };
                    order.then_with(|| a_index.abs_diff(active).cmp(&b_index.abs_diff(active)))
                })
                .or(Some((active, current)))
        });
        let visual_anchor = self.editing.as_ref().and_then(|edit| {
            if !shift || !edit.buffer.selection.is_empty() {
                return None;
            }
            let (next, _) = visual?;
            let current = self.active_caret(edit.buffer.selection.start);
            self.carets
                .iter()
                .filter(|(_, p)| (p.x - current.x).abs() < 0.01 && (p.y - current.y).abs() < 0.01)
                .map(|(byte, _)| *byte)
                .filter(|byte| {
                    let range = (*byte).min(next)..(*byte).max(next);
                    edit.buffer
                        .text
                        .get(range)
                        .is_some_and(|s| s.chars().count() == 1)
                })
                .min_by_key(|byte| byte.abs_diff(edit.buffer.selection.start))
        });
        let Some(edit) = self.editing.as_mut() else {
            return false;
        };
        if edit.buffer.marked.is_some() {
            return false;
        }
        let selected = edit.buffer.selection.clone();
        let text = &edit.buffer.text;
        match key {
            "backspace" | "delete" => {
                let range = if selected.is_empty() {
                    if key == "backspace" {
                        text[..selected.start]
                            .char_indices()
                            .last()
                            .map(|(i, _)| i)
                            .unwrap_or(0)..selected.end
                    } else {
                        selected.start
                            ..text[selected.end..]
                                .chars()
                                .next()
                                .map(|c| selected.end + c.len_utf8())
                                .unwrap_or(selected.end)
                    }
                } else {
                    selected
                };
                let range = edit.buffer.to_utf16(range);
                self.replace_text(Some(range), "", false, None, window, cx);
                true
            }
            "left" | "right" | "home" | "end" => {
                let anchor = if shift {
                    if selected.is_empty()
                        && let Some(visual_anchor) = visual_anchor
                    {
                        edit.anchor = Some(visual_anchor);
                    }
                    *edit
                        .anchor
                        .get_or_insert(visual_anchor.unwrap_or(selected.start))
                } else {
                    edit.anchor = None;
                    selected.start
                };
                let active = if shift && anchor == selected.end {
                    selected.start
                } else {
                    selected.end
                };
                let pos = match key {
                    "left" | "right" => visual.map(|(byte, _)| byte).unwrap_or(active),
                    "home" => 0,
                    _ => text.len(),
                };
                edit.caret_affinity = visual.filter(|_| matches!(key, "left" | "right"));
                edit.buffer.selection = if shift {
                    anchor.min(pos)..anchor.max(pos)
                } else {
                    pos..pos
                };
                window.notify_text_selection_changed(&self.focus);
                cx.notify();
                true
            }
            "enter" => {
                self.replace_text(None, "\n", false, None, window, cx);
                true
            }
            _ => false,
        }
    }
    pub(super) fn caret(&self, index: usize) -> vane_core::editor::Point {
        self.carets
            .iter()
            .filter(|(byte, _)| *byte <= index)
            .max_by_key(|(byte, _)| *byte)
            .map(|(_, p)| *p)
            .or_else(|| {
                self.editing
                    .as_ref()
                    .and_then(|e| self.document.scene.node(e.id))
                    .map(|n| vane_core::editor::Point {
                        x: n.bounds().x,
                        y: n.bounds().y,
                    })
            })
            .unwrap_or_default()
    }
    pub(super) fn active_caret(&self, index: usize) -> vane_core::editor::Point {
        self.editing
            .as_ref()
            .and_then(|edit| edit.caret_affinity)
            .filter(|(byte, point)| {
                *byte == index
                    && self
                        .carets
                        .iter()
                        .any(|(i, p)| i == byte && p.x == point.x && p.y == point.y)
            })
            .map(|(_, point)| point)
            .unwrap_or_else(|| self.caret(index))
    }
    pub(super) fn text_hit(
        &self,
        point: vane_core::editor::Point,
    ) -> Option<(usize, vane_core::editor::Point)> {
        let line_height = self
            .editing
            .as_ref()
            .and_then(|edit| self.document.scene.node(edit.id))
            .map(|node| node.style.font_size * 1.25)
            .unwrap_or(0.);
        self.carets.iter().copied().min_by(|(_, a), (_, b)| {
            (a.y + line_height / 2. - point.y)
                .abs()
                .total_cmp(&(b.y + line_height / 2. - point.y).abs())
                .then_with(|| b.y.total_cmp(&a.y))
                .then_with(|| (a.x - point.x).abs().total_cmp(&(b.x - point.x).abs()))
        })
    }
}
impl EntityInputHandler for Editor {
    fn accepts_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool {
        self.editing.is_some()
    }
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let buffer = &self.editing.as_ref()?.buffer;
        let bytes = buffer.from_utf16(range);
        *adjusted = Some(buffer.to_utf16(bytes.clone()));
        Some(buffer.text[bytes].to_owned())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let buffer = &self.editing.as_ref()?.buffer;
        Some(UTF16Selection {
            range: buffer.to_utf16(buffer.selection.clone()),
            reversed: self.editing.as_ref().is_some_and(|edit| {
                edit.anchor == Some(buffer.selection.end) && !buffer.selection.is_empty()
            }),
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let buffer = &self.editing.as_ref()?.buffer;
        buffer.marked.clone().map(|r| buffer.to_utf16(r))
    }
    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(edit) = self.editing.as_mut() {
            edit.buffer.marked = None;
        }
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }
    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace_text(range, text, false, None, window, cx);
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace_text(range, text, true, selected, window, cx);
    }
    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let edit = self.editing.as_ref()?;
        let bytes = edit.buffer.from_utf16(range);
        let p = self.active_caret(bytes.start);
        let font = self.document.scene.node(edit.id)?.style.font_size;
        Some(Bounds::new(
            self.stage.origin + point(px(p.x * self.zoom), px(p.y * self.zoom)),
            size(px(1.), px(font * 1.25 * self.zoom)),
        ))
    }
    fn character_index_for_point(
        &mut self,
        p: gpui::Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let edit = self.editing.as_ref()?;
        let p = self.physical(p);
        let byte = self.text_hit(p).map(|(byte, _)| byte).unwrap_or(0);
        Some(edit.buffer.to_utf16(byte..byte).start)
    }
    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(edit) = self.editing.as_mut() {
            let selection = edit.buffer.from_utf16(range);
            if selection != edit.buffer.selection || !selection.is_empty() {
                edit.caret_affinity = None;
            }
            edit.buffer.selection = selection;
            edit.anchor = None;
        }
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.editing.as_ref()?.buffer.text.encode_utf16().count())
    }
}
