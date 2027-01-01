//! GPUI routes this handler to Windows IMM32; caret bounds come from the physical raster shaper.
use crate::editor::{Editor, VisualSelection};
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
            let replaces_selection = edit.buffer.marked.is_none()
                && edit.visual_selection.is_some()
                && range
                    .as_ref()
                    .is_none_or(|r| edit.buffer.from_utf16(r.clone()) == edit.buffer.selection);
            if replaces_selection && !edit.buffer.selection.is_empty() {
                let ranges = edit.selected_ranges();
                let start = ranges
                    .first()
                    .map(|r| r.start)
                    .unwrap_or(edit.buffer.selection.start);
                for selected in ranges.into_iter().rev() {
                    edit.buffer.text.replace_range(selected, "");
                }
                edit.buffer.selection = start..start;
                edit.buffer.replace(None, text, marked, selection);
            } else {
                edit.buffer.replace(range, text, marked, selection);
            }
            edit.anchor = None;
            edit.caret_affinity = None;
            edit.visual_selection = None;
            if let Some(node) = self.document.scene.node_mut(edit.id) {
                node.text = edit.buffer.text.clone();
            }
        }
        window.notify_text_input_changed(&self.focus);
        window.notify_text_selection_changed(&self.focus);
        self.changed(cx);
    }
    pub(super) fn select_visual(
        &mut self,
        anchor: (usize, vane_core::editor::Point),
        active: (usize, vane_core::editor::Point),
    ) {
        let Some(edit) = self.editing.as_mut() else {
            return;
        };
        let ranges = self
            .document
            .scene
            .node(edit.id)
            .map(|node| node.text_selection_between(anchor.1, active.1))
            .unwrap_or_default();
        edit.buffer.selection = ranges
            .first()
            .zip(ranges.last())
            .map(|(first, last)| first.start..last.end)
            .unwrap_or(active.0..active.0);
        edit.anchor = Some(anchor.0);
        edit.caret_affinity = Some(active);
        edit.visual_selection = Some(VisualSelection {
            anchor,
            active,
            ranges,
        });
    }
    pub(super) fn text_key(
        &mut self,
        key: &str,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(edit) = self.editing.as_ref() else {
            return false;
        };
        if edit.buffer.marked.is_some() {
            return false;
        }
        let selected = edit.buffer.selection.clone();
        if matches!(key, "backspace" | "delete") {
            if !selected.is_empty() {
                self.replace_text(None, "", false, None, window, cx);
            } else {
                let text = &edit.buffer.text;
                let range = if key == "backspace" {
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
                };
                let range = edit.buffer.to_utf16(range);
                self.replace_text(Some(range), "", false, None, window, cx);
            }
            return true;
        }
        if matches!(key, "left" | "right" | "home" | "end") {
            let active = edit.active_index();
            let current = self.active_caret(active);
            let anchor = edit
                .visual_selection
                .as_ref()
                .map(|s| s.anchor)
                .unwrap_or_else(|| {
                    let byte = edit.anchor.unwrap_or(selected.start);
                    (
                        byte,
                        if selected.is_empty() {
                            current
                        } else {
                            self.caret(byte)
                        },
                    )
                });
            let next = match key {
                "home" => (0, self.caret(0)),
                "end" => (edit.buffer.text.len(), self.caret(edit.buffer.text.len())),
                _ if !shift && !selected.is_empty() => {
                    let endpoints = edit
                        .visual_selection
                        .as_ref()
                        .map(|s| (s.anchor, s.active))
                        .unwrap_or((
                            (selected.start, self.caret(selected.start)),
                            (selected.end, self.caret(selected.end)),
                        ));
                    let order = endpoints
                        .0
                        .1
                        .y
                        .total_cmp(&endpoints.1.1.y)
                        .then_with(|| endpoints.0.1.x.total_cmp(&endpoints.1.1.x));
                    if (key == "left") == order.is_lt() {
                        endpoints.0
                    } else {
                        endpoints.1
                    }
                }
                _ => {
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
                            order.then_with(|| {
                                a_index.abs_diff(active).cmp(&b_index.abs_diff(active))
                            })
                        })
                        .unwrap_or((active, current))
                }
            };
            if shift {
                self.select_visual(anchor, next);
            } else if let Some(edit) = self.editing.as_mut() {
                edit.anchor = None;
                edit.buffer.selection = next.0..next.0;
                edit.caret_affinity = Some(next);
                edit.visual_selection = None;
            }
            window.notify_text_selection_changed(&self.focus);
            cx.notify();
            return true;
        }
        if key == "enter" {
            self.replace_text(None, "\n", false, None, window, cx);
            return true;
        }
        false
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
                edit.visual_selection
                    .as_ref()
                    .map(|s| {
                        s.active
                            .1
                            .y
                            .total_cmp(&s.anchor.1.y)
                            .then_with(|| s.active.1.x.total_cmp(&s.anchor.1.x))
                            .is_lt()
                    })
                    .unwrap_or(edit.anchor == Some(buffer.selection.end))
                    && !buffer.selection.is_empty()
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
            if selection != edit.buffer.selection {
                edit.visual_selection = None;
                edit.caret_affinity = None;
            }
            edit.buffer.selection = selection;
            if edit.visual_selection.is_none() {
                edit.anchor = None;
            }
        }
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.editing.as_ref()?.buffer.text.encode_utf16().count())
    }
}
