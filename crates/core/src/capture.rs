use crate::ports::Raster;
use anyhow::{Context, ensure};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhysicalPoint {
    pub x: i32,
    pub y: i32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhysicalRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}
impl PhysicalRect {
    pub fn new(x: i32, y: i32, width: u32, height: u32) -> anyhow::Result<Self> {
        ensure!(width > 0 && height > 0, "Selection is empty");
        ensure!(
            i64::from(x) + i64::from(width) <= i64::from(i32::MAX)
                && i64::from(y) + i64::from(height) <= i64::from(i32::MAX),
            "Pixel bounds overflow"
        );
        Ok(Self {
            x,
            y,
            width,
            height,
        })
    }
    pub fn right(self) -> i32 {
        (i64::from(self.x) + i64::from(self.width)) as i32
    }
    pub fn bottom(self) -> i32 {
        (i64::from(self.y) + i64::from(self.height)) as i32
    }
    pub fn contains(self, p: PhysicalPoint) -> bool {
        p.x >= self.x && p.x < self.right() && p.y >= self.y && p.y < self.bottom()
    }
    pub fn intersect(self, other: Self) -> Option<Self> {
        let (x, y, right, bottom) = (
            self.x.max(other.x),
            self.y.max(other.y),
            self.right().min(other.right()),
            self.bottom().min(other.bottom()),
        );
        (right > x && bottom > y).then(|| Self {
            x,
            y,
            width: (i64::from(right) - i64::from(x)) as u32,
            height: (i64::from(bottom) - i64::from(y)) as u32,
        })
    }
    pub fn from_points(a: PhysicalPoint, b: PhysicalPoint) -> anyhow::Result<Self> {
        Self::new(
            a.x.min(b.x),
            a.y.min(b.y),
            (i64::from(a.x) - i64::from(b.x))
                .unsigned_abs()
                .try_into()?,
            (i64::from(a.y) - i64::from(b.y))
                .unsigned_abs()
                .try_into()?,
        )
    }
}

#[derive(Clone)]
pub struct Frame {
    pub bounds: PhysicalRect,
    pub rgba: Arc<[u8]>,
}
impl Frame {
    pub fn new(bounds: PhysicalRect, rgba: Arc<[u8]>) -> anyhow::Result<Self> {
        ensure!(
            rgba.len() == pixel_bytes(bounds.width, bounds.height)?,
            "Capture buffer dimensions are invalid"
        );
        Ok(Self { bounds, rgba })
    }
}
pub fn pixel_bytes(width: u32, height: u32) -> anyhow::Result<usize> {
    let pixels = u64::from(width) * u64::from(height);
    ensure!(
        pixels > 0 && pixels <= 128 * 1024 * 1024,
        "Image dimensions exceed the capture memory limit"
    );
    Ok((pixels * 4).try_into()?)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureAction {
    Copy,
    Save,
    Recognize,
    Annotate,
    Cancel,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Copy,
    Save,
    RecognitionPlaceholder,
    AnnotationPlaceholder,
    Cancelled,
}
#[derive(Clone, Copy)]
enum Drag {
    Draw(PhysicalPoint),
    Move(PhysicalPoint, PhysicalRect),
    Resize(PhysicalRect, ResizeHandle),
}

#[derive(Clone, Copy)]
enum ResizeHandle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

impl ResizeHandle {
    const ALL: [Self; 8] = [
        Self::TopLeft,
        Self::Top,
        Self::TopRight,
        Self::Right,
        Self::BottomRight,
        Self::Bottom,
        Self::BottomLeft,
        Self::Left,
    ];

    fn moves_left(self) -> bool {
        matches!(self, Self::TopLeft | Self::BottomLeft | Self::Left)
    }
    fn moves_right(self) -> bool {
        matches!(self, Self::TopRight | Self::Right | Self::BottomRight)
    }
    fn moves_top(self) -> bool {
        matches!(self, Self::TopLeft | Self::Top | Self::TopRight)
    }
    fn moves_bottom(self) -> bool {
        matches!(self, Self::BottomRight | Self::Bottom | Self::BottomLeft)
    }
    fn position(self, rect: PhysicalRect) -> PhysicalPoint {
        let x = if self.moves_left() {
            rect.x
        } else if self.moves_right() {
            rect.right()
        } else {
            (i64::from(rect.x) + i64::from(rect.width) / 2) as i32
        };
        let y = if self.moves_top() {
            rect.y
        } else if self.moves_bottom() {
            rect.bottom()
        } else {
            (i64::from(rect.y) + i64::from(rect.height) / 2) as i32
        };
        PhysicalPoint { x, y }
    }
}

/// The sole owner of the frozen desktop. A successful output or cancellation releases it.
pub struct CaptureSession {
    frames: Vec<Frame>,
    bounds: PhysicalRect,
    selection: Option<PhysicalRect>,
    drag: Option<Drag>,
    finished: bool,
    window_frame: Option<Frame>,
}
impl CaptureSession {
    pub fn new(frames: Vec<Frame>) -> anyhow::Result<Self> {
        let first = frames.first().context("No displays were captured")?.bounds;
        let (mut x, mut y, mut r, mut b) = (first.x, first.y, first.right(), first.bottom());
        for frame in &frames {
            x = x.min(frame.bounds.x);
            y = y.min(frame.bounds.y);
            r = r.max(frame.bounds.right());
            b = b.max(frame.bounds.bottom());
        }
        let bounds = PhysicalRect::new(
            x,
            y,
            (i64::from(r) - i64::from(x)).try_into()?,
            (i64::from(b) - i64::from(y)).try_into()?,
        )?;
        Ok(Self {
            frames,
            bounds,
            selection: None,
            drag: None,
            finished: false,
            window_frame: None,
        })
    }
    pub fn frames(&self) -> &[Frame] {
        &self.frames
    }
    /// The acquired window buffer used by the current selection and its preview.
    pub fn window_frame(&self) -> Option<&Frame> {
        self.window_frame.as_ref()
    }
    pub fn bounds(&self) -> PhysicalRect {
        self.bounds
    }
    pub fn selection(&self) -> Option<PhysicalRect> {
        self.selection
    }
    pub fn has_snapshot(&self) -> bool {
        !self.frames.is_empty()
    }
    pub fn is_selected(&self) -> bool {
        self.finished && self.selection.is_some()
    }
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }
    fn clamp(&self, p: PhysicalPoint) -> PhysicalPoint {
        PhysicalPoint {
            x: p.x.clamp(self.bounds.x, self.bounds.right()),
            y: p.y.clamp(self.bounds.y, self.bounds.bottom()),
        }
    }
    pub fn begin(&mut self, p: PhysicalPoint) {
        if !self.has_snapshot() {
            return;
        }
        self.drag = Some(Drag::Draw(self.clamp(p)));
        self.window_frame = None;
        self.selection = None;
        self.finished = false;
    }
    pub fn begin_adjust(&mut self, p: PhysicalPoint, radius: i32) {
        if let Some(selection) = self.selection.filter(|_| self.finished) {
            if let Some(handle) = ResizeHandle::ALL.into_iter().find(|handle| {
                let h = handle.position(selection);
                (i64::from(h.x) - i64::from(p.x)).abs() <= i64::from(radius)
                    && (i64::from(h.y) - i64::from(p.y)).abs() <= i64::from(radius)
            }) {
                self.drag = Some(Drag::Resize(selection, handle));
                self.finished = false;
                return;
            }
            if selection.contains(p) {
                self.drag = Some(Drag::Move(p, selection));
                self.finished = false;
                return;
            }
        }
        self.begin(p);
    }
    pub fn drag_to(&mut self, p: PhysicalPoint) {
        // Adjustments stay inside the active pixel buffer, which may extend
        // beyond the frozen desktop when a full window was acquired.
        let bounds = self
            .window_frame
            .as_ref()
            .map_or(self.bounds, |frame| frame.bounds);
        let p = PhysicalPoint {
            x: p.x.clamp(bounds.x, bounds.right()),
            y: p.y.clamp(bounds.y, bounds.bottom()),
        };
        let candidate = match self.drag {
            Some(Drag::Draw(start)) => PhysicalRect::from_points(start, p).ok(),
            Some(Drag::Move(start, rect)) => {
                let x = (i64::from(rect.x) + i64::from(p.x) - i64::from(start.x)).clamp(
                    i64::from(bounds.x),
                    i64::from(bounds.right()) - i64::from(rect.width),
                ) as i32;
                let y = (i64::from(rect.y) + i64::from(p.y) - i64::from(start.y)).clamp(
                    i64::from(bounds.y),
                    i64::from(bounds.bottom()) - i64::from(rect.height),
                ) as i32;
                Some(PhysicalRect { x, y, ..rect })
            }
            Some(Drag::Resize(rect, handle)) => {
                let (mut x, mut y, mut r, mut b) = (rect.x, rect.y, rect.right(), rect.bottom());
                if handle.moves_left() {
                    x = p.x;
                }
                if handle.moves_right() {
                    r = p.x;
                }
                if handle.moves_top() {
                    y = p.y;
                }
                if handle.moves_bottom() {
                    b = p.y;
                }
                PhysicalRect::from_points(PhysicalPoint { x, y }, PhysicalPoint { x: r, y: b }).ok()
            }
            None => return,
        };
        self.selection = candidate;
    }
    pub fn finish_drag(&mut self) -> anyhow::Result<()> {
        self.drag = None;
        ensure!(
            self.selection.is_some(),
            "Select at least one physical pixel"
        );
        self.finished = true;
        Ok(())
    }
    pub fn select(&mut self, rect: PhysicalRect) -> anyhow::Result<()> {
        ensure!(
            rect.intersect(self.bounds) == Some(rect),
            "Selection is outside the frozen desktop"
        );
        self.selection = Some(rect);
        self.window_frame = None;
        self.finished = true;
        Ok(())
    }
    /// Install an acquired window buffer while retaining the frozen desktop for a new region.
    pub fn select_window_frame(&mut self, frame: Frame) {
        self.selection = Some(frame.bounds);
        self.window_frame = Some(frame);
        self.drag = None;
        self.finished = true;
    }
    pub fn crop(&self) -> anyhow::Result<Raster> {
        ensure!(
            self.has_snapshot() && self.finished,
            "No completed selection"
        );
        let selection = self.selection.context("Selection is empty")?;
        if let Some(frame) = &self.window_frame
            && selection.intersect(frame.bounds) == Some(selection)
        {
            let mut window = Self::new(vec![frame.clone()])?;
            window.select(selection)?;
            return window.crop();
        }
        let mut rgba = vec![0; pixel_bytes(selection.width, selection.height)?];
        let mut overlaps = false;
        for frame in &self.frames {
            if let Some(rect) = selection.intersect(frame.bounds) {
                overlaps = true;
                for y in rect.y..rect.bottom() {
                    let src = ((i64::from(y) - i64::from(frame.bounds.y)) as usize
                        * frame.bounds.width as usize
                        + (i64::from(rect.x) - i64::from(frame.bounds.x)) as usize)
                        * 4;
                    let dst = ((i64::from(y) - i64::from(selection.y)) as usize
                        * selection.width as usize
                        + (i64::from(rect.x) - i64::from(selection.x)) as usize)
                        * 4;
                    let count = rect.width as usize * 4;
                    rgba[dst..dst + count].copy_from_slice(&frame.rgba[src..src + count]);
                }
            }
        }
        ensure!(overlaps, "Selection contains no display pixels");
        Ok(Raster {
            width: selection.width,
            height: selection.height,
            rgba,
        })
    }
    pub fn pixel(&self, p: PhysicalPoint) -> Option<[u8; 4]> {
        let frame = self.frames.iter().find(|frame| frame.bounds.contains(p))?;
        let index = ((i64::from(p.y) - i64::from(frame.bounds.y)) as usize
            * frame.bounds.width as usize
            + (i64::from(p.x) - i64::from(frame.bounds.x)) as usize)
            * 4;
        frame.rgba[index..index + 4].try_into().ok()
    }
    pub fn route(&mut self, action: CaptureAction) -> anyhow::Result<Outcome> {
        if action == CaptureAction::Cancel {
            self.complete();
            return Ok(Outcome::Cancelled);
        }
        ensure!(
            self.is_selected() && self.has_snapshot(),
            "No completed selection"
        );
        Ok(match action {
            CaptureAction::Copy => Outcome::Copy,
            CaptureAction::Save => Outcome::Save,
            CaptureAction::Recognize => Outcome::RecognitionPlaceholder,
            CaptureAction::Annotate => Outcome::AnnotationPlaceholder,
            CaptureAction::Cancel => unreachable!(),
        })
    }
    pub fn complete(&mut self) {
        self.frames.clear();
        self.window_frame = None;
        self.selection = None;
        self.drag = None;
        self.finished = false;
    }
}
pub fn handles(r: PhysicalRect) -> [PhysicalPoint; 8] {
    ResizeHandle::ALL.map(|handle| handle.position(r))
}

/// Choose a panel outside the selection; hide it when no unobstructed position fits.
pub fn outside_panel(
    selection: PhysicalRect,
    monitor: PhysicalRect,
    width: u32,
    height: u32,
    gap: i32,
) -> Option<PhysicalRect> {
    outside_panel_avoiding(selection, monitor, width, height, gap, None)
}

pub fn outside_panel_avoiding(
    selection: PhysicalRect,
    monitor: PhysicalRect,
    width: u32,
    height: u32,
    gap: i32,
    avoid: Option<PhysicalRect>,
) -> Option<PhysicalRect> {
    if width > monitor.width || height > monitor.height {
        return None;
    }
    let width = i32::try_from(width).ok()?;
    let height = i32::try_from(height).ok()?;
    let x = selection
        .right()
        .saturating_sub(width)
        .clamp(monitor.x, monitor.right().checked_sub(width)?);
    let y = selection
        .bottom()
        .saturating_sub(height)
        .clamp(monitor.y, monitor.bottom().checked_sub(height)?);
    let candidates = [
        (x, selection.bottom().checked_add(gap)?),
        (x, selection.y.checked_sub(gap)?.checked_sub(height)?),
        (selection.right().checked_add(gap)?, y),
        (selection.x.checked_sub(gap)?.checked_sub(width)?, y),
    ];
    candidates.into_iter().find_map(|(x, y)| {
        let r = PhysicalRect::new(x, y, width as u32, height as u32).ok()?;
        (r.intersect(monitor) == Some(r)
            && r.intersect(selection).is_none()
            && avoid.is_none_or(|other| r.intersect(other).is_none()))
        .then_some(r)
    })
}
