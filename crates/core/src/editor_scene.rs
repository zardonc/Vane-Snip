//! Editable objects use original image pixels. Preview and every output share this exporter.
use crate::ports::Raster;
use anyhow::{Context, ensure};
use cosmic_text::{Attrs, Buffer, Color, Cursor, Family, FontSystem, Metrics, Shaping, SwashCache};
use std::cell::RefCell;
use std::ops::Range;
use tiny_skia::{
    ColorU8, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, PixmapPaint,
    PremultipliedColorU8, Rect, Stroke, Transform,
};
use unicode_segmentation::UnicodeSegmentation;

thread_local! {
    static TEXT_LAYOUT: RefCell<RasterExport> = RefCell::new(RasterExport::default());
}

#[derive(Clone, Debug)]
struct TextBoundsCache {
    text: String,
    font: String,
    font_size: f32,
    wrap_width: f32,
    height: f32,
    carets: Vec<(usize, Point)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}
impl Point {
    pub fn distance(self, other: Self) -> f32 {
        (self.x - other.x).hypot(self.y - other.y)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Rectangle,
    Arrow,
    Pen,
    Highlighter,
    Text,
    Redact,
}
impl Tool {
    pub const ALL: [Self; 6] = [
        Self::Rectangle,
        Self::Arrow,
        Self::Pen,
        Self::Highlighter,
        Self::Text,
        Self::Redact,
    ];
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|t| *t == self).unwrap()
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    Mosaic,
    Blur,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    pub color: [u8; 4],
    pub width: f32,
    pub font_size: f32,
    pub font: String,
    pub opacity: f32,
    pub filter: Filter,
    pub block: u32,
    pub radius: f32,
}
impl Default for Style {
    fn default() -> Self {
        Self {
            color: [238, 64, 64, 255],
            width: 4.,
            font_size: 24.,
            font: "Segoe UI".into(),
            opacity: 0.35,
            filter: Filter::Mosaic,
            block: 12,
            radius: 8.,
        }
    }
}
impl Style {
    pub fn for_tool(tool: Tool) -> Self {
        let mut style = Self::default();
        if tool == Tool::Highlighter {
            style.color = [255, 211, 44, 255];
            style.width = 18.;
        }
        style
    }
    pub fn normalized(mut self) -> Self {
        self.width = self.width.clamp(1., 100.);
        self.font_size = self.font_size.clamp(8., 240.);
        self.opacity = self.opacity.clamp(0.05, 1.);
        self.block = self.block.clamp(2, 128);
        self.radius = self.radius.clamp(1., 64.);
        self
    }
}
#[derive(Clone, Debug)]
pub struct Node {
    pub id: u64,
    pub tool: Tool,
    pub points: Vec<Point>,
    pub style: Style,
    pub text: String,
    text_bounds: RefCell<Option<TextBoundsCache>>,
}
impl PartialEq for Node {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.tool == other.tool
            && self.points == other.points
            && self.style == other.style
            && self.text == other.text
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneBounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}
impl SceneBounds {
    pub fn contains(self, p: Point, padding: f32) -> bool {
        p.x >= self.x - padding
            && p.y >= self.y - padding
            && p.x <= self.x + self.width + padding
            && p.y <= self.y + self.height + padding
    }
    pub fn corners(self) -> [Point; 4] {
        [
            Point {
                x: self.x,
                y: self.y,
            },
            Point {
                x: self.x + self.width,
                y: self.y,
            },
            Point {
                x: self.x + self.width,
                y: self.y + self.height,
            },
            Point {
                x: self.x,
                y: self.y + self.height,
            },
        ]
    }
}
impl Node {
    pub fn bounds(&self) -> SceneBounds {
        let mut bounds = self.box_bounds();
        if self.tool == Tool::Text {
            bounds.height = self.with_text_layout(|layout| layout.height);
        }
        bounds
    }
    pub fn text_carets(&self) -> Vec<(usize, Point)> {
        let origin = self.box_bounds();
        self.with_text_layout(|layout| {
            layout
                .carets
                .iter()
                .map(|(i, p)| {
                    (
                        *i,
                        Point {
                            x: origin.x + p.x,
                            y: origin.y + p.y,
                        },
                    )
                })
                .collect()
        })
    }
    pub fn text_selection(&self, selection: Range<usize>) -> Vec<SceneBounds> {
        TEXT_LAYOUT.with(|renderer| renderer.borrow_mut().text_selection(self, selection))
    }
    /// Select graphemes whose visual centers lie between two absolute scene points.
    pub fn text_selection_between(&self, anchor: Point, active: Point) -> Vec<Range<usize>> {
        if anchor == active || self.text.is_empty() {
            return Vec::new();
        }
        TEXT_LAYOUT.with(|renderer| {
            let mut renderer = renderer.borrow_mut();
            let buffer = renderer.text_buffer(self);
            let origin = self.box_bounds();
            let (first, last) = if (anchor.y, anchor.x) <= (active.y, active.x) {
                (anchor, active)
            } else {
                (active, anchor)
            };
            let lines: Vec<_> = self.text.split('\n').collect();
            let mut selected = Vec::new();
            let mut line_starts = std::collections::HashMap::new();
            let mut line_ends = std::collections::HashMap::new();
            for run in buffer.layout_runs() {
                let offset: usize = lines.iter().take(run.line_i).map(|s| s.len() + 1).sum();
                let line = lines[run.line_i];
                if let std::collections::hash_map::Entry::Vacant(entry) =
                    line_starts.entry(run.line_i)
                    && let Some(x) = run.cursor_position(&Cursor::new(run.line_i, 0))
                {
                    entry.insert(Point {
                        x: origin.x + x,
                        y: origin.y + run.line_top,
                    });
                }
                if let Some(x) = run.cursor_position(&Cursor::new(run.line_i, line.len())) {
                    line_ends.insert(
                        run.line_i,
                        Point {
                            x: origin.x + x,
                            y: origin.y + run.line_top,
                        },
                    );
                }
                for (start, grapheme) in line.grapheme_indices(true) {
                    let end = start + grapheme.len();
                    for (x, width) in
                        run.highlight(Cursor::new(run.line_i, start), Cursor::new(run.line_i, end))
                    {
                        let center = Point {
                            x: origin.x + x + width / 2.0,
                            y: origin.y + run.line_top,
                        };
                        if (center.y, center.x) >= (first.y, first.x)
                            && (center.y, center.x) <= (last.y, last.x)
                        {
                            selected.push(offset + start..offset + end);
                            break;
                        }
                    }
                }
            }
            selected.sort_by_key(|range| (range.start, range.end));
            selected.dedup();
            for line_i in 0..lines.len().saturating_sub(1) {
                if let (Some(before), Some(after)) =
                    (line_ends.get(&line_i), line_starts.get(&(line_i + 1)))
                {
                    let (transition_start, transition_end) =
                        if (before.y, before.x) <= (after.y, after.x) {
                            (before, after)
                        } else {
                            (after, before)
                        };
                    if (first.y, first.x) <= (transition_start.y, transition_start.x)
                        && (last.y, last.x) >= (transition_end.y, transition_end.x)
                    {
                        let newline =
                            lines[..=line_i].iter().map(|s| s.len()).sum::<usize>() + line_i;
                        selected.push(newline..newline + 1);
                    }
                }
            }
            selected.sort_by_key(|range| (range.start, range.end));
            let mut merged: Vec<Range<usize>> = Vec::new();
            for range in selected {
                if let Some(previous) = merged.last_mut()
                    && range.start <= previous.end
                {
                    previous.end = previous.end.max(range.end);
                    continue;
                }
                merged.push(range);
            }
            merged
        })
    }
    fn with_text_layout<T>(&self, read: impl FnOnce(&TextBoundsCache) -> T) -> T {
        let width = self.box_bounds().width;
        let mut cache = self.text_bounds.borrow_mut();
        if !cache.as_ref().is_some_and(|c| {
            c.text == self.text
                && c.font == self.style.font
                && c.font_size == self.style.font_size
                && c.wrap_width == width
        }) {
            let (height, carets) =
                TEXT_LAYOUT.with(|renderer| renderer.borrow_mut().layout_text(self));
            *cache = Some(TextBoundsCache {
                text: self.text.clone(),
                font: self.style.font.clone(),
                font_size: self.style.font_size,
                wrap_width: width,
                height,
                carets,
            });
        }
        read(cache.as_ref().unwrap())
    }
    // The two points retain the explicit wrap width independently of occupied height.
    fn box_bounds(&self) -> SceneBounds {
        let mut min = Point {
            x: f32::INFINITY,
            y: f32::INFINITY,
        };
        let mut max = Point {
            x: f32::NEG_INFINITY,
            y: f32::NEG_INFINITY,
        };
        for p in &self.points {
            min.x = min.x.min(p.x);
            min.y = min.y.min(p.y);
            max.x = max.x.max(p.x);
            max.y = max.y.max(p.y);
        }
        if self.points.is_empty() {
            return SceneBounds::default();
        }
        SceneBounds {
            x: min.x,
            y: min.y,
            width: (max.x - min.x).max(1.),
            height: (max.y - min.y).max(1.),
        }
    }
    pub fn handles(&self) -> Vec<Point> {
        if self.tool == Tool::Arrow {
            self.points.clone()
        } else {
            self.bounds().corners().to_vec()
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Rectangle {
    pub origin: Point,
    pub width: f32,
    pub height: f32,
    pub color: [u8; 4],
    pub stroke: f32,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditorScene {
    pub nodes: Vec<Node>,
    next_id: u64,
}
impl EditorScene {
    pub fn insert(&mut self, tool: Tool, points: Vec<Point>, style: Style, text: String) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.nodes.push(Node {
            id,
            tool,
            points,
            style: style.normalized(),
            text,
            text_bounds: RefCell::new(None),
        });
        id
    }
    pub fn node(&self, id: u64) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }
    pub fn node_mut(&mut self, id: u64) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }
    pub fn hit_test(&self, p: Point, tolerance: f32) -> Option<u64> {
        self.nodes
            .iter()
            .rev()
            .find(|n| {
                let padding = if n.tool == Tool::Arrow {
                    n.style.width * 4.
                } else {
                    n.style.width / 2.
                };
                if !n.bounds().contains(p, tolerance + padding) {
                    return false;
                }
                match n.tool {
                    Tool::Rectangle => {
                        let corners = n.bounds().corners();
                        (0..4).any(|i| {
                            segment_distance(p, corners[i], corners[(i + 1) % 4])
                                <= tolerance + n.style.width / 2.
                        })
                    }
                    Tool::Pen | Tool::Highlighter | Tool::Arrow => {
                        let points = if n.tool == Tool::Pen {
                            smooth_points(&n.points)
                        } else {
                            n.points.clone()
                        };
                        let hit = points.windows(2).any(|line| {
                            segment_distance(p, line[0], line[1]) <= tolerance + n.style.width / 2.
                        }) || points.len() == 1
                            && points[0].distance(p) <= tolerance + n.style.width / 2.;
                        hit || n.tool == Tool::Arrow
                            && arrow_head(n).is_some_and(|[a, b, c]| inside_triangle(p, a, b, c))
                    }
                    _ => true,
                }
            })
            .map(|n| n.id)
    }
    pub fn translate(&mut self, id: u64, delta: Point) {
        if let Some(n) = self.node_mut(id) {
            for p in &mut n.points {
                p.x += delta.x;
                p.y += delta.y;
            }
        }
    }
    pub fn resize(&mut self, id: u64, handle: usize, to: Point) {
        if let Some(n) = self.node_mut(id) {
            if n.tool == Tool::Arrow {
                if let Some(p) = n.points.get_mut(handle) {
                    *p = to;
                }
                return;
            }
            let old = n.bounds();
            let opposite = old.corners()[(handle + 2) % 4];
            let new = SceneBounds {
                x: to.x.min(opposite.x),
                y: to.y.min(opposite.y),
                width: (to.x - opposite.x).abs().max(1.),
                height: (to.y - opposite.y).abs().max(1.),
            };
            if n.tool == Tool::Text {
                n.points = vec![
                    Point { x: new.x, y: new.y },
                    Point {
                        x: new.x + new.width,
                        y: new.y + new.height,
                    },
                ];
                n.style.font_size = (n.style.font_size * new.height / old.height).clamp(8., 240.);
                return;
            }
            for p in &mut n.points {
                p.x = new.x + (p.x - old.x) / old.width * new.width;
                p.y = new.y + (p.y - old.y) / old.height * new.height;
            }
        }
    }
    pub fn set_style(&mut self, id: u64, style: Style) {
        if let Some(n) = self.node_mut(id) {
            n.style = style.normalized();
        }
    }
    pub fn delete(&mut self, id: u64) {
        self.nodes.retain(|n| n.id != id);
    }
    pub fn clear(&mut self) {
        self.nodes.clear();
    }
    pub fn has_redaction(&self) -> bool {
        self.nodes.iter().any(|n| n.tool == Tool::Redact)
    }
    pub fn add_rectangle(&mut self, r: Rectangle) {
        self.insert(
            Tool::Rectangle,
            vec![
                r.origin,
                Point {
                    x: r.origin.x + r.width,
                    y: r.origin.y + r.height,
                },
            ],
            Style {
                color: r.color,
                width: r.stroke,
                ..Style::default()
            },
            String::new(),
        );
    }
    pub fn add_highlighter(&mut self, p: Vec<Point>) {
        self.insert(
            Tool::Highlighter,
            p,
            Style {
                color: [255, 0, 0, 255],
                width: 10.,
                ..Style::default()
            },
            String::new(),
        );
    }
    pub fn add_mosaic(&mut self, p: Point, w: f32, h: f32, block: u32) {
        self.insert(
            Tool::Redact,
            vec![
                p,
                Point {
                    x: p.x + w,
                    y: p.y + h,
                },
            ],
            Style {
                block,
                ..Style::default()
            },
            String::new(),
        );
    }
    pub fn render(&self, source: &Raster) -> anyhow::Result<Raster> {
        RasterExport::default().render(source, self, true)
    }
}
fn smooth_points(points: &[Point]) -> Vec<Point> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut output = vec![points[0]];
    let mut start = points[0];
    for pair in points[1..].windows(2) {
        let control = pair[0];
        let end = Point {
            x: (control.x + pair[1].x) / 2.,
            y: (control.y + pair[1].y) / 2.,
        };
        let steps = ((start.distance(control) + control.distance(end)) / 2.)
            .ceil()
            .clamp(8., 256.) as usize;
        for index in 1..=steps {
            let t = index as f32 / steps as f32;
            let u = 1. - t;
            output.push(Point {
                x: u * u * start.x + 2. * u * t * control.x + t * t * end.x,
                y: u * u * start.y + 2. * u * t * control.y + t * t * end.y,
            });
        }
        start = end;
    }
    output.push(*points.last().unwrap());
    output
}
fn arrow_head(node: &Node) -> Option<[Point; 3]> {
    let a = *node.points.first()?;
    let b = *node.points.get(1)?;
    let angle = (b.y - a.y).atan2(b.x - a.x);
    let length = (node.style.width * 4.).max(12.).min(a.distance(b) * 0.6);
    Some([
        b,
        Point {
            x: b.x - length * (angle - 0.5).cos(),
            y: b.y - length * (angle - 0.5).sin(),
        },
        Point {
            x: b.x - length * (angle + 0.5).cos(),
            y: b.y - length * (angle + 0.5).sin(),
        },
    ])
}
fn inside_triangle(p: Point, a: Point, b: Point, c: Point) -> bool {
    let cross = |u: Point, v: Point| (p.x - v.x) * (u.y - v.y) - (u.x - v.x) * (p.y - v.y);
    let x = cross(a, b);
    let y = cross(b, c);
    let z = cross(c, a);
    !(x < 0. || y < 0. || z < 0.) || !(x > 0. || y > 0. || z > 0.)
}
fn segment_distance(p: Point, a: Point, b: Point) -> f32 {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len = dx * dx + dy * dy;
    let t = if len > 0. {
        ((p.x - a.x) * dx + (p.y - a.y) * dy) / len
    } else {
        0.
    }
    .clamp(0., 1.);
    p.distance(Point {
        x: a.x + dx * t,
        y: a.y + dy * t,
    })
}

pub struct RasterExport {
    fonts: Option<FontSystem>,
    cache: SwashCache,
}
impl Default for RasterExport {
    fn default() -> Self {
        Self {
            fonts: None,
            cache: SwashCache::new(),
        }
    }
}
impl RasterExport {
    fn fonts(&mut self) -> &mut FontSystem {
        self.fonts.get_or_insert_with(FontSystem::new)
    }
    pub fn font_families(&mut self) -> Vec<String> {
        let mut names: Vec<_> = self
            .fonts()
            .db()
            .faces()
            .flat_map(|f| f.families.iter().map(|(name, _)| name.clone()))
            .collect();
        names.sort();
        names.dedup();
        names
    }
    /// Ignoring visible annotations can NEVER omit pixel redaction.
    pub fn render(
        &mut self,
        source: &Raster,
        scene: &EditorScene,
        visible: bool,
    ) -> anyhow::Result<Raster> {
        let mut pixmap = Pixmap::new(source.width, source.height).context("Invalid canvas size")?;
        ensure!(
            source.rgba.len() == pixmap.data().len(),
            "Invalid source pixels"
        );
        for (dest, src) in pixmap
            .pixels_mut()
            .iter_mut()
            .zip(source.rgba.as_chunks::<4>().0)
        {
            *dest = ColorU8::from_rgba(src[0], src[1], src[2], src[3]).premultiply();
        }
        for node in &scene.nodes {
            if node.tool == Tool::Redact {
                filter(&mut pixmap, node)?;
                continue;
            }
            if !visible {
                continue;
            }
            if node.tool == Tool::Text {
                self.draw_text(&mut pixmap, node)?;
                continue;
            }
            draw_vector(&mut pixmap, node)?;
        }
        Ok(Raster {
            width: source.width,
            height: source.height,
            rgba: pixmap
                .pixels()
                .iter()
                .flat_map(|p| {
                    let c = p.demultiply();
                    [c.red(), c.green(), c.blue(), c.alpha()]
                })
                .collect(),
        })
    }
    fn text_buffer(&mut self, node: &Node) -> Buffer {
        let bounds = node.box_bounds();
        let fonts = self.fonts();
        let mut buffer = Buffer::new(
            fonts,
            Metrics::new(node.style.font_size, node.style.font_size * 1.25),
        );
        let mut borrowed = buffer.borrow_with(fonts);
        borrowed.set_size(Some(bounds.width), None);
        borrowed.set_text(
            &node.text,
            &Attrs::new().family(Family::Name(&node.style.font)),
            Shaping::Advanced,
            None,
        );
        borrowed.shape_until_scroll(false);
        buffer
    }
    /// UTF-8 byte caret locations from the same shaping used for export.
    pub fn text_carets(&mut self, node: &Node) -> Vec<(usize, Point)> {
        node.text_carets()
    }
    fn text_selection(&mut self, node: &Node, selection: Range<usize>) -> Vec<SceneBounds> {
        if selection.is_empty() {
            return Vec::new();
        }
        let buffer = self.text_buffer(node);
        let origin = node.box_bounds();
        let lines: Vec<_> = node.text.split('\n').collect();
        let mut result = Vec::new();
        for run in buffer.layout_runs() {
            let offset = lines
                .iter()
                .take(run.line_i)
                .map(|s| s.len() + 1)
                .sum::<usize>();
            let line_end = offset + lines[run.line_i].len();
            if selection.start >= line_end || selection.end <= offset {
                continue;
            }
            let start = selection
                .start
                .saturating_sub(offset)
                .min(lines[run.line_i].len());
            let end = selection
                .end
                .saturating_sub(offset)
                .min(lines[run.line_i].len());
            for (x, width) in
                run.highlight(Cursor::new(run.line_i, start), Cursor::new(run.line_i, end))
            {
                result.push(SceneBounds {
                    x: origin.x + x,
                    y: origin.y + run.line_top,
                    width,
                    height: run.line_height,
                });
            }
        }
        result
    }
    fn layout_text(&mut self, node: &Node) -> (f32, Vec<(usize, Point)>) {
        let buffer = self.text_buffer(node);
        let origin = SceneBounds::default();
        let mut height = node.style.font_size * 1.25;
        let mut carets = Vec::new();
        let lines: Vec<_> = node.text.split('\n').collect();
        for run in buffer.layout_runs() {
            height = height.max(run.line_top + run.line_height);
            let offset = lines
                .iter()
                .take(run.line_i)
                .map(|s| s.len() + 1)
                .sum::<usize>();
            // Hard newlines have no glyph. Empty logical lines still have a layout run,
            // whose metrics place insertion (including trailing Enter) on that line.
            if run.glyphs.is_empty() {
                carets.push((
                    offset,
                    Point {
                        x: origin.x,
                        y: origin.y + run.line_top,
                    },
                ));
            }
            for glyph in run.glyphs {
                let cluster = &run.text[glyph.start..glyph.end];
                let graphemes: Vec<_> = cluster.grapheme_indices(true).collect();
                let count = graphemes.len().max(1) as f32;
                for (index, (relative, grapheme)) in graphemes.iter().enumerate() {
                    let left = glyph.x + glyph.w * index as f32 / count;
                    let right = glyph.x + glyph.w * (index + 1) as f32 / count;
                    let (start_x, end_x) = if glyph.level.is_rtl() {
                        (
                            glyph.x + glyph.w - (left - glyph.x),
                            glyph.x + glyph.w - (right - glyph.x),
                        )
                    } else {
                        (left, right)
                    };
                    let start = glyph.start + *relative;
                    let end = start + grapheme.len();
                    carets.push((
                        offset + start,
                        Point {
                            x: origin.x + start_x,
                            y: origin.y + run.line_top,
                        },
                    ));
                    carets.push((
                        offset + end,
                        Point {
                            x: origin.x + end_x,
                            y: origin.y + run.line_top,
                        },
                    ));
                }
            }
        }
        if carets.is_empty() {
            carets.push((
                0,
                Point {
                    x: origin.x,
                    y: origin.y,
                },
            ));
        }
        let grapheme_boundaries: std::collections::HashSet<_> = node
            .text
            .grapheme_indices(true)
            .map(|(index, _)| index)
            .chain(std::iter::once(node.text.len()))
            .collect();
        carets.retain(|(index, _)| grapheme_boundaries.contains(index));
        (height, carets)
    }
    fn draw_text(&mut self, pixmap: &mut Pixmap, node: &Node) -> anyhow::Result<()> {
        let bounds = node.bounds();
        let mut buffer = self.text_buffer(node);
        let fonts = self.fonts.as_mut().context("Missing font system")?;
        let c = node.style.color;
        buffer.draw(
            fonts,
            &mut self.cache,
            Color::rgba(c[0], c[1], c[2], c[3]),
            |x, y, w, h, color| {
                if let Some(rect) =
                    Rect::from_xywh(bounds.x + x as f32, bounds.y + y as f32, w as f32, h as f32)
                {
                    let mut paint = Paint::default();
                    paint.set_color_rgba8(color.r(), color.g(), color.b(), color.a());
                    pixmap.fill_rect(rect, &paint, Transform::identity(), None);
                }
            },
        );
        Ok(())
    }
}
fn vector_path(node: &Node) -> Option<tiny_skia::Path> {
    let mut path = PathBuilder::new();
    let first = *node.points.first()?;
    if node.tool == Tool::Rectangle {
        let r = node.bounds();
        path.push_rect(Rect::from_xywh(r.x, r.y, r.width, r.height)?);
    } else {
        path.move_to(first.x, first.y);
        if node.tool == Tool::Pen && node.points.len() > 2 {
            for pair in node.points[1..].windows(2) {
                let a = pair[0];
                let b = pair[1];
                path.quad_to(a.x, a.y, (a.x + b.x) / 2., (a.y + b.y) / 2.);
            }
            let end = *node.points.last()?;
            path.line_to(end.x, end.y);
        } else {
            for p in node.points.iter().skip(1) {
                path.line_to(p.x, p.y);
            }
        }
        if node.points.len() == 1 {
            path.line_to(first.x + 0.01, first.y);
        }
    }
    path.finish()
}
fn draw_vector(pixmap: &mut Pixmap, node: &Node) -> anyhow::Result<()> {
    let Some(path) = vector_path(node) else {
        return Ok(());
    };
    let c = node.style.color;
    let mut paint = Paint::default();
    paint.set_color_rgba8(
        c[0],
        c[1],
        c[2],
        if node.tool == Tool::Highlighter {
            255
        } else {
            c[3]
        },
    );
    let stroke = Stroke {
        width: node.style.width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    if node.tool == Tool::Highlighter {
        let mut layer = Pixmap::new(pixmap.width(), pixmap.height())
            .context("Cannot allocate highlighter layer")?;
        layer.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
        pixmap.draw_pixmap(
            0,
            0,
            layer.as_ref(),
            &PixmapPaint {
                opacity: node.style.opacity,
                ..PixmapPaint::default()
            },
            Transform::identity(),
            None,
        );
    } else {
        pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }
    if node.tool == Tool::Arrow
        && let Some([tip, left, right]) = arrow_head(node)
    {
        let mut head = PathBuilder::new();
        head.move_to(tip.x, tip.y);
        head.line_to(left.x, left.y);
        head.line_to(right.x, right.y);
        head.close();
        if let Some(head) = head.finish() {
            pixmap.fill_path(
                &head,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }
    Ok(())
}
fn filter(pixmap: &mut Pixmap, node: &Node) -> anyhow::Result<()> {
    let r = node.bounds();
    let x0 = r.x.floor().clamp(0., pixmap.width() as f32) as u32;
    let y0 = r.y.floor().clamp(0., pixmap.height() as f32) as u32;
    let x1 = (r.x + r.width).ceil().clamp(0., pixmap.width() as f32) as u32;
    let y1 = (r.y + r.height).ceil().clamp(0., pixmap.height() as f32) as u32;
    if x0 >= x1 || y0 >= y1 {
        return Ok(());
    }
    let stride = pixmap.width();
    match node.style.filter {
        Filter::Mosaic => {
            let block = node.style.block.max(2);
            for y in (y0..y1).step_by(block as usize) {
                for x in (x0..x1).step_by(block as usize) {
                    let right = x.saturating_add(block).min(x1);
                    let bottom = y.saturating_add(block).min(y1);
                    let mut sums = [0u64; 4];
                    let count = u64::from((right - x) * (bottom - y));
                    for yy in y..bottom {
                        for xx in x..right {
                            let p = pixmap.pixel(xx, yy).unwrap();
                            for (sum, value) in
                                sums.iter_mut()
                                    .zip([p.red(), p.green(), p.blue(), p.alpha()])
                            {
                                *sum += u64::from(value);
                            }
                        }
                    }
                    let color = PremultipliedColorU8::from_rgba(
                        (sums[0] / count) as u8,
                        (sums[1] / count) as u8,
                        (sums[2] / count) as u8,
                        (sums[3] / count) as u8,
                    )
                    .context("Invalid mosaic alpha")?;
                    for yy in y..bottom {
                        for xx in x..right {
                            pixmap.pixels_mut()[(yy * stride + xx) as usize] = color;
                        }
                    }
                }
            }
        }
        Filter::Blur => {
            // Blur premultiplied colour and alpha together to avoid transparent-edge halos.
            let mut crop = image::RgbaImage::new(x1 - x0, y1 - y0);
            for y in y0..y1 {
                for x in x0..x1 {
                    let p = pixmap.pixel(x, y).unwrap();
                    crop.put_pixel(
                        x - x0,
                        y - y0,
                        image::Rgba([p.red(), p.green(), p.blue(), p.alpha()]),
                    );
                }
            }
            let blurred = image::imageops::blur(&crop, node.style.radius.clamp(1., 64.));
            for (x, y, p) in blurred.enumerate_pixels() {
                pixmap.pixels_mut()[((y + y0) * stride + x + x0) as usize] =
                    PremultipliedColorU8::from_rgba(
                        p[0].min(p[3]),
                        p[1].min(p[3]),
                        p[2].min(p[3]),
                        p[3],
                    )
                    .context("Invalid blur alpha")?;
            }
        }
    }
    Ok(())
}

#[derive(Default)]
pub struct EditorLifecycle {
    next: u64,
    windows: std::collections::BTreeMap<u64, bool>,
}
impl EditorLifecycle {
    pub fn open(&mut self) -> (u64, bool) {
        if let Some((&id, _)) = self.windows.iter().find(|(_, pinned)| !**pinned) {
            return (id, true);
        }
        self.next += 1;
        self.windows.insert(self.next, false);
        (self.next, false)
    }
    pub fn pin(&mut self, id: u64, pinned: bool) {
        if let Some(value) = self.windows.get_mut(&id) {
            *value = pinned;
        }
    }
    pub fn close(&mut self, id: u64) {
        self.windows.remove(&id);
    }
    pub fn is_pinned(&self, id: u64) -> bool {
        self.windows.get(&id) == Some(&true)
    }
    pub fn count(&self) -> usize {
        self.windows.len()
    }
}

/// A native input session uses byte ranges internally and UTF-16 only at the OS boundary.
#[derive(Clone, Debug, Default)]
pub struct TextBuffer {
    pub text: String,
    pub selection: std::ops::Range<usize>,
    pub marked: Option<std::ops::Range<usize>>,
}
impl TextBuffer {
    pub fn new(text: String) -> Self {
        let end = text.len();
        Self {
            text,
            selection: end..end,
            marked: None,
        }
    }
    pub fn replace(
        &mut self,
        range: Option<std::ops::Range<usize>>,
        text: &str,
        mark: bool,
        selected: Option<std::ops::Range<usize>>,
    ) {
        let range = range.map(|r| self.from_utf16(r)).unwrap_or_else(|| {
            self.marked
                .clone()
                .unwrap_or_else(|| self.selection.clone())
        });
        self.text.replace_range(range.clone(), text);
        let end = range.start + text.len();
        self.selection = end..end;
        self.marked = mark.then_some(range.start..end);
        if mark && let Some(selected) = selected {
            self.selection = range.start + utf16_byte(text, selected.start)
                ..range.start + utf16_byte(text, selected.end);
        }
    }
    pub fn from_utf16(&self, range: std::ops::Range<usize>) -> std::ops::Range<usize> {
        utf16_byte(&self.text, range.start)..utf16_byte(&self.text, range.end)
    }
    pub fn to_utf16(&self, range: std::ops::Range<usize>) -> std::ops::Range<usize> {
        self.text[..range.start.min(self.text.len())]
            .encode_utf16()
            .count()
            ..self.text[..range.end.min(self.text.len())]
                .encode_utf16()
                .count()
    }
}
fn utf16_byte(text: &str, index: usize) -> usize {
    let mut units = 0;
    for (byte, c) in text.char_indices() {
        if units >= index {
            return byte;
        }
        units += c.len_utf16();
    }
    text.len()
}

#[cfg(test)]
mod ligature_tests {
    use super::*;

    #[test]
    fn carets_include_graphemes_inside_a_shaped_ligature() {
        let mut db = cosmic_text::fontdb::Database::new();
        db.load_font_data(include_bytes!("../tests/fixtures/NotoSans-Regular.ttf").to_vec());
        let mut renderer = RasterExport {
            fonts: Some(FontSystem::new_with_locale_and_db("en-US".into(), db)),
            cache: SwashCache::new(),
        };
        let mut scene = EditorScene::default();
        let style = Style {
            font: "Noto Sans".into(),
            ..Style::default()
        };
        let id = scene.insert(
            Tool::Text,
            vec![Point::default(), Point { x: 400., y: 50. }],
            style,
            "ffi".into(),
        );
        let node = scene.node(id).unwrap();
        let buffer = renderer.text_buffer(node);
        let glyphs: Vec<_> = buffer
            .layout_runs()
            .flat_map(|run| run.glyphs.iter())
            .collect();
        assert_eq!(glyphs.len(), 1, "fixture must shape ffi as a single glyph");
        assert_eq!((glyphs[0].start, glyphs[0].end), (0, 3));
        let (_, carets) = renderer.layout_text(node);
        let x = |index| carets.iter().find(|(byte, _)| *byte == index).unwrap().1.x;
        assert!(x(0) < x(1) && x(1) < x(2) && x(2) < x(3));
    }

    #[test]
    fn carets_stay_on_combining_and_emoji_grapheme_boundaries() {
        let mut renderer = fixture_renderer();
        let mut scene = EditorScene::default();
        let text = "e\u{301} 👩‍👩‍👧‍👦";
        let id = scene.insert(Tool::Text, text_box(), fixture_style(), text.into());
        let carets = renderer.layout_text(scene.node(id).unwrap()).1;
        let boundaries: Vec<_> = text
            .grapheme_indices(true)
            .map(|(i, _)| i)
            .chain([text.len()])
            .collect();
        assert!(carets.iter().all(|(index, _)| boundaries.contains(index)));
        for boundary in boundaries {
            assert!(
                carets.iter().any(|(index, _)| *index == boundary),
                "missing grapheme boundary {boundary}"
            );
        }
    }

    #[test]
    fn visual_selection_returns_sorted_logical_ranges_and_shrinks() {
        let mut renderer = fixture_renderer();
        let mut scene = EditorScene::default();
        let text = "abc אבג xyz";
        let id = scene.insert(Tool::Text, text_box(), fixture_style(), text.into());
        let node = scene.node(id).unwrap();
        TEXT_LAYOUT.with(|layout| *layout.borrow_mut() = fixture_renderer());
        let buffer = renderer.text_buffer(node);
        let run = buffer.layout_runs().next().unwrap();
        let mut centers = Vec::new();
        for (start, grapheme) in text.grapheme_indices(true) {
            if let Some((x, width)) = run
                .highlight(
                    Cursor::new(0, start),
                    Cursor::new(0, start + grapheme.len()),
                )
                .next()
            {
                centers.push((x + width / 2.0, start));
            }
        }
        centers.sort_by(|a, b| a.0.total_cmp(&b.0));
        let span = |count: usize| (centers[0].0 - 0.01, centers[count - 1].0 + 0.01);
        let line_y = run.line_top;
        let (left5, right5) = span(5);
        let forward = node.text_selection_between(
            Point {
                x: left5,
                y: line_y,
            },
            Point {
                x: right5,
                y: line_y,
            },
        );
        assert_eq!(forward, vec![0..4, 8..10]);
        assert!(
            node.text_selection_between(
                Point {
                    x: left5,
                    y: line_y
                },
                Point {
                    x: left5,
                    y: line_y
                }
            )
            .is_empty()
        );
        assert_eq!(
            node.text_selection_between(
                Point {
                    x: right5,
                    y: line_y
                },
                Point {
                    x: left5,
                    y: line_y
                }
            ),
            forward
        );
        let (left3, right3) = span(3);
        assert_eq!(
            node.text_selection_between(
                Point {
                    x: left3,
                    y: line_y
                },
                Point {
                    x: right3,
                    y: line_y
                }
            ),
            vec![0..3]
        );
    }

    #[test]
    fn visual_selection_keeps_combining_clusters_and_crossed_newlines() {
        let mut renderer = fixture_renderer();
        let mut scene = EditorScene::default();
        let text = "e\u{301}x\ny";
        let id = scene.insert(Tool::Text, text_box(), fixture_style(), text.into());
        let node = scene.node(id).unwrap();
        TEXT_LAYOUT.with(|layout| *layout.borrow_mut() = fixture_renderer());
        let carets = renderer.layout_text(node).1;
        let first = carets.iter().find(|(i, _)| *i == 0).unwrap().1;
        let last = carets.iter().find(|(i, _)| *i == text.len()).unwrap().1;
        assert_eq!(
            node.text_selection_between(first, last),
            vec![0..text.len()]
        );
    }

    #[test]
    fn visual_selection_covers_trailing_and_consecutive_newlines() {
        for text in ["A\n", "\n\n"] {
            let mut renderer = fixture_renderer();
            let mut scene = EditorScene::default();
            let id = scene.insert(Tool::Text, text_box(), fixture_style(), text.into());
            let node = scene.node(id).unwrap();
            TEXT_LAYOUT.with(|layout| *layout.borrow_mut() = fixture_renderer());
            let carets = renderer.layout_text(node).1;
            let first = carets.iter().find(|(index, _)| *index == 0).unwrap().1;
            let last = carets
                .iter()
                .find(|(index, _)| *index == text.len())
                .unwrap()
                .1;
            assert_eq!(
                node.text_selection_between(first, last),
                vec![0..text.len()]
            );
            let before_newline = carets.iter().find(|(index, _)| *index == 1).unwrap().1;
            let after_newline = carets.iter().find(|(index, _)| *index == 2).unwrap().1;
            assert_eq!(
                node.text_selection_between(before_newline, after_newline),
                vec![1..2]
            );
        }
    }

    #[test]
    fn soft_wrap_does_not_create_a_newline_selection_range() {
        let mut renderer = fixture_renderer();
        let mut scene = EditorScene::default();
        let id = scene.insert(
            Tool::Text,
            vec![Point::default(), Point { x: 20., y: 50. }],
            fixture_style(),
            "abcd".into(),
        );
        let node = scene.node(id).unwrap();
        TEXT_LAYOUT.with(|layout| *layout.borrow_mut() = fixture_renderer());
        let carets = renderer.layout_text(node).1;
        let first = carets.iter().find(|(index, _)| *index == 0).unwrap().1;
        let last = carets.iter().find(|(index, _)| *index == 4).unwrap().1;
        assert!(first.y < last.y, "fixture text should wrap at 20 px");
        assert_eq!(node.text_selection_between(first, last), vec![0..4]);
    }

    fn fixture_renderer() -> RasterExport {
        let mut db = cosmic_text::fontdb::Database::new();
        db.load_font_data(include_bytes!("../tests/fixtures/NotoSans-Regular.ttf").to_vec());
        RasterExport {
            fonts: Some(FontSystem::new_with_locale_and_db("en-US".into(), db)),
            cache: SwashCache::new(),
        }
    }

    fn fixture_style() -> Style {
        Style {
            font: "Noto Sans".into(),
            ..Style::default()
        }
    }

    fn text_box() -> Vec<Point> {
        vec![Point::default(), Point { x: 400., y: 50. }]
    }
}
