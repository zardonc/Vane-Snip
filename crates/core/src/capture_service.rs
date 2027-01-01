//! Capture policy at physical-pixel and native acquisition boundaries.
use crate::capture::{CaptureSession, Frame, PhysicalPoint, PhysicalRect};
use crate::ports::Raster;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum FullscreenScope {
    #[default]
    CursorMonitor,
    VirtualDesktop,
}

pub struct CaptureService;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CaptureMode {
    #[default]
    Region,
    Window,
    Fullscreen,
}
pub trait WindowAcquirer {
    fn acquire(&self, target: &WindowTarget) -> anyhow::Result<Frame>;
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcquisitionSource {
    WindowBuffer,
    FrozenDesktop,
}
pub struct WindowCapture {
    pub image: Raster,
    pub bounds: PhysicalRect,
    pub source: AcquisitionSource,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowTarget {
    pub id: usize,
    pub bounds: PhysicalRect,
    pub title: String,
    pub visible: bool,
    pub minimized: bool,
    pub cloaked: bool,
    pub excluded: bool,
}
impl CaptureService {
    pub fn window(
        session: &CaptureSession,
        target: &WindowTarget,
        backend: &impl WindowAcquirer,
    ) -> anyhow::Result<WindowCapture> {
        if let Ok(frame) = backend.acquire(target)
            && frame.bounds == target.bounds
            && frame.rgba.len()
                == crate::capture::pixel_bytes(frame.bounds.width, frame.bounds.height)?
            && frame
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[3] > 0 && pixel[..3] != [0, 0, 0])
        {
            return Ok(WindowCapture {
                image: Raster {
                    width: frame.bounds.width,
                    height: frame.bounds.height,
                    rgba: frame.rgba.to_vec(),
                },
                bounds: frame.bounds,
                source: AcquisitionSource::WindowBuffer,
            });
        }
        let mut frozen = CaptureSession::new(session.frames().to_vec())?;
        let bounds = target
            .bounds
            .intersect(frozen.bounds())
            .ok_or_else(|| anyhow::anyhow!("Target has no visible desktop pixels"))?;
        frozen.select(bounds)?;
        Ok(WindowCapture {
            image: frozen.crop()?,
            bounds,
            source: AcquisitionSource::FrozenDesktop,
        })
    }
    /// Candidates are supplied in native top-to-bottom Z-order.
    pub fn hover(candidates: &[WindowTarget], cursor: PhysicalPoint) -> Option<WindowTarget> {
        candidates
            .iter()
            .find(|target| {
                target.visible
                    && !target.minimized
                    && !target.cloaked
                    && !target.excluded
                    && target.bounds.contains(cursor)
            })
            .cloned()
    }
    pub fn fullscreen(
        session: &mut CaptureSession,
        scope: FullscreenScope,
        cursor: PhysicalPoint,
    ) -> anyhow::Result<PhysicalRect> {
        let bounds = match scope {
            FullscreenScope::VirtualDesktop => session.bounds(),
            FullscreenScope::CursorMonitor => {
                session
                    .frames()
                    .iter()
                    .find(|frame| frame.bounds.contains(cursor))
                    .ok_or_else(|| anyhow::anyhow!("Cursor is outside the captured monitors"))?
                    .bounds
            }
        };
        session.select(bounds)?;
        Ok(bounds)
    }
}
