use vane_core::{
    capture::{CaptureSession, Frame, PhysicalPoint, PhysicalRect},
    capture_service::{
        AcquisitionSource, CaptureService, FullscreenScope, WindowAcquirer, WindowTarget,
    },
};

fn desktop() -> CaptureSession {
    CaptureSession::new(vec![
        Frame::new(PhysicalRect::new(-4, 0, 4, 2).unwrap(), vec![10; 32].into()).unwrap(),
        Frame::new(PhysicalRect::new(0, 0, 6, 3).unwrap(), vec![20; 72].into()).unwrap(),
    ])
    .unwrap()
}

struct FailedWindow;
struct EmptyWindow;
impl WindowAcquirer for EmptyWindow {
    fn acquire(&self, target: &WindowTarget) -> anyhow::Result<Frame> {
        Frame::new(
            target.bounds,
            vec![0; (target.bounds.width * target.bounds.height * 4) as usize].into(),
        )
    }
}
#[test]
fn abnormal_empty_window_buffer_falls_back_instead_of_exporting_black_pixels() {
    let mut session = desktop();
    let target = WindowTarget {
        id: 7,
        bounds: PhysicalRect::new(1, 0, 3, 2).unwrap(),
        title: "Blank".into(),
        visible: true,
        minimized: false,
        cloaked: false,
        excluded: false,
    };
    session.select(target.bounds).unwrap();
    let capture = CaptureService::window(&session, &target, &EmptyWindow).unwrap();
    assert_eq!(capture.source, AcquisitionSource::FrozenDesktop);
    assert_eq!(capture.image.rgba, vec![20; 24]);
}
impl WindowAcquirer for FailedWindow {
    fn acquire(&self, _: &WindowTarget) -> anyhow::Result<Frame> {
        anyhow::bail!("Target application does not support PrintWindow")
    }
}
#[test]
fn window_acquisition_failure_returns_the_frozen_visible_crop() {
    let mut session = desktop();
    let target = WindowTarget {
        id: 7,
        bounds: PhysicalRect::new(1, 0, 3, 2).unwrap(),
        title: "Unsupported".into(),
        visible: true,
        minimized: false,
        cloaked: false,
        excluded: false,
    };
    session.select(target.bounds).unwrap();
    let capture = CaptureService::window(&session, &target, &FailedWindow).unwrap();
    assert_eq!(capture.source, AcquisitionSource::FrozenDesktop);
    assert_eq!((capture.image.width, capture.image.height), (3, 2));
    assert_eq!(capture.image.rgba, vec![20; 24]);
}

#[test]
fn hovering_ignores_hidden_minimized_cloaked_and_own_windows_in_z_order() {
    let target = WindowTarget {
        id: 5,
        bounds: PhysicalRect::new(0, 0, 5, 3).unwrap(),
        title: "Visible app".into(),
        visible: true,
        minimized: false,
        cloaked: false,
        excluded: false,
    };
    let candidates = vec![
        WindowTarget {
            id: 1,
            visible: false,
            ..target.clone()
        },
        WindowTarget {
            id: 2,
            minimized: true,
            ..target.clone()
        },
        WindowTarget {
            id: 3,
            cloaked: true,
            ..target.clone()
        },
        WindowTarget {
            id: 4,
            excluded: true,
            ..target.clone()
        },
        target.clone(),
        WindowTarget {
            id: 6,
            ..target.clone()
        },
    ];
    assert_eq!(
        CaptureService::hover(&candidates, PhysicalPoint { x: 2, y: 1 }),
        Some(target)
    );
}

#[test]
fn fullscreen_uses_only_the_monitor_under_the_cursor_by_default() {
    let mut session = desktop();
    CaptureService::fullscreen(
        &mut session,
        FullscreenScope::default(),
        PhysicalPoint { x: -2, y: 1 },
    )
    .unwrap();
    let image = session.crop().unwrap();
    assert_eq!((image.width, image.height), (4, 2));
    assert_eq!(image.rgba, vec![10; 32]);
}

#[test]
fn merged_fullscreen_preserves_negative_origins_monitor_pixels_and_transparent_gaps() {
    let mut session = desktop();
    assert_eq!(
        CaptureService::fullscreen(
            &mut session,
            FullscreenScope::VirtualDesktop,
            PhysicalPoint { x: 99, y: 99 }
        )
        .unwrap(),
        PhysicalRect::new(-4, 0, 10, 3).unwrap()
    );
    let image = session.crop().unwrap();
    assert_eq!((image.width, image.height), (10, 3));
    assert_eq!(&image.rgba[0..4], &[10; 4]);
    assert_eq!(&image.rgba[16..20], &[20; 4]);
    assert_eq!(&image.rgba[80..96], &[0; 16]);
}

struct BufferedWindow;
impl WindowAcquirer for BufferedWindow {
    fn acquire(&self, target: &WindowTarget) -> anyhow::Result<Frame> {
        Frame::new(
            target.bounds,
            [240, 30, 50, 255]
                .repeat((target.bounds.width * target.bounds.height) as usize)
                .into(),
        )
    }
}
#[test]
fn direct_window_capture_preserves_its_buffer_instead_of_desktop_occluders() {
    let session = desktop();
    let target = WindowTarget {
        id: 7,
        bounds: PhysicalRect::new(1, 0, 3, 2).unwrap(),
        title: "Window".into(),
        visible: true,
        minimized: false,
        cloaked: false,
        excluded: false,
    };
    let capture = CaptureService::window(&session, &target, &BufferedWindow).unwrap();
    assert_eq!(capture.source, AcquisitionSource::WindowBuffer);
    assert_eq!(capture.image.rgba, [240, 30, 50, 255].repeat(6));
}
#[test]
fn window_pixels_are_used_by_the_shared_menu_crop_and_released_on_cancel() {
    let mut session = desktop();
    let bounds = PhysicalRect::new(1, 0, 3, 2).unwrap();
    let pixels: std::sync::Arc<[u8]> = [240, 30, 50, 255].repeat(6).into();
    session.select_window_frame(Frame::new(bounds, pixels.clone()).unwrap());
    assert_eq!(session.crop().unwrap().rgba, [240, 30, 50, 255].repeat(6));
    session
        .route(vane_core::capture::CaptureAction::Cancel)
        .unwrap();
    assert!(!session.has_snapshot());
    assert_eq!(std::sync::Arc::strong_count(&pixels), 1);
}
#[test]
fn a_new_region_after_window_capture_uses_the_original_frozen_desktop() {
    let mut session = desktop();
    let bounds = PhysicalRect::new(1, 0, 3, 2).unwrap();
    session.select_window_frame(Frame::new(bounds, [240, 30, 50, 255].repeat(6).into()).unwrap());
    session.begin(PhysicalPoint { x: -3, y: 0 });
    session.drag_to(PhysicalPoint { x: -1, y: 2 });
    session.finish_drag().unwrap();
    assert_eq!(session.crop().unwrap().rgba, vec![10; 16]);
}
