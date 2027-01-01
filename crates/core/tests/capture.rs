use std::sync::Arc;
use vane_core::capture::{
    CaptureAction, CaptureSession, Frame, Outcome, PhysicalPoint, PhysicalRect,
};

#[test]
fn acquired_window_drag_preserves_oversized_and_offscreen_buffer_bounds() {
    for (x, y, width, height) in [
        (-10, 0, 120, 80),
        (0, -10, 80, 120),
        (-10, -10, 120, 120),
        (-50, -50, 80, 80),
    ] {
        let desktop = PhysicalRect::new(0, 0, 100, 100).unwrap();
        let mut session = CaptureSession::new(vec![
            Frame::new(desktop, [240, 0, 0, 255].repeat(100 * 100).into()).unwrap(),
        ])
        .unwrap();
        let bounds = PhysicalRect::new(x, y, width, height).unwrap();
        let pixels = [10, 20, 30, 255].repeat((width * height) as usize);
        session.select_window_frame(Frame::new(bounds, pixels.clone().into()).unwrap());
        session.begin_adjust(PhysicalPoint { x: 20, y: 20 }, 0);
        session.drag_to(PhysicalPoint { x: 21, y: 21 });
        session.finish_drag().unwrap();
        assert_eq!(session.selection(), Some(bounds));
        let crop = session.crop().unwrap();
        assert_eq!((crop.width, crop.height), (width, height));
        assert_eq!(crop.rgba, pixels);
    }
}

#[test]
fn acquired_window_resize_and_move_use_its_pixels_until_a_new_region() {
    let desktop = PhysicalRect::new(0, 0, 100, 100).unwrap();
    let mut session = CaptureSession::new(vec![
        Frame::new(desktop, [240, 0, 0, 255].repeat(100 * 100).into()).unwrap(),
    ])
    .unwrap();
    let bounds = PhysicalRect::new(-10, -10, 120, 120).unwrap();
    session.select_window_frame(
        Frame::new(bounds, [10, 20, 30, 255].repeat(120 * 120).into()).unwrap(),
    );
    session.begin_adjust(PhysicalPoint { x: 110, y: 110 }, 0);
    session.drag_to(PhysicalPoint { x: 60, y: 60 });
    session.finish_drag().unwrap();
    session.begin_adjust(PhysicalPoint { x: 20, y: 20 }, 0);
    session.drag_to(PhysicalPoint { x: 30, y: 30 });
    session.finish_drag().unwrap();
    assert_eq!(
        session.selection(),
        Some(PhysicalRect::new(0, 0, 70, 70).unwrap())
    );
    assert_eq!(
        session.crop().unwrap().rgba,
        [10, 20, 30, 255].repeat(70 * 70)
    );
    session.begin(PhysicalPoint { x: 5, y: 5 });
    session.drag_to(PhysicalPoint { x: 10, y: 10 });
    session.finish_drag().unwrap();
    assert_eq!(session.crop().unwrap().rgba, [240, 0, 0, 255].repeat(5 * 5));
}

#[test]
fn cross_monitor_crop_uses_physical_pixels_and_completion_releases_frozen_frames() {
    let left: Arc<[u8]> = vec![
        255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
    ]
    .into();
    let weak = Arc::downgrade(&left);
    let frames = vec![
        Frame::new(PhysicalRect::new(-2, 0, 2, 2).unwrap(), left).unwrap(),
        Frame::new(
            PhysicalRect::new(0, 0, 1, 2).unwrap(),
            vec![12, 34, 56, 255, 65, 43, 21, 255].into(),
        )
        .unwrap(),
    ];
    let mut session = CaptureSession::new(frames).unwrap();
    session.begin(PhysicalPoint { x: -1, y: 0 });
    session.drag_to(PhysicalPoint { x: 1, y: 2 });
    session.finish_drag().unwrap();
    let image = session.crop().unwrap();
    assert_eq!((image.width, image.height), (2, 2));
    assert_eq!(
        image.rgba,
        vec![
            0, 255, 0, 255, 12, 34, 56, 255, 255, 255, 255, 255, 65, 43, 21, 255
        ]
    );
    assert_eq!(
        session.route(CaptureAction::Recognize).unwrap(),
        Outcome::RecognitionPlaceholder
    );
    assert!(session.has_snapshot());
    session.complete();
    assert!(!session.has_snapshot());
    assert!(weak.upgrade().is_none());
}

#[test]
fn eight_handles_resize_and_reverse_drag_clamps_to_the_frozen_desktop() {
    let bounds = PhysicalRect::new(-200, -100, 400, 200).unwrap();
    let frame = Frame::new(bounds, vec![0; 400 * 200 * 4].into()).unwrap();
    let mut session = CaptureSession::new(vec![frame]).unwrap();
    session.begin(PhysicalPoint { x: 500, y: 500 });
    session.drag_to(PhysicalPoint { x: -500, y: -500 });
    session.finish_drag().unwrap();
    assert_eq!(session.selection(), Some(bounds));
    let selection = PhysicalRect::new(-40, -20, 80, 40).unwrap();
    let resized = [
        (-35, -15, 75, 35),
        (-40, -15, 80, 35),
        (-40, -15, 85, 35),
        (-40, -20, 85, 40),
        (-40, -20, 85, 45),
        (-40, -20, 80, 45),
        (-35, -20, 75, 45),
        (-35, -20, 75, 40),
    ];
    for (index, handle) in vane_core::capture::handles(selection)
        .into_iter()
        .enumerate()
    {
        session.select(selection).unwrap();
        session.begin_adjust(handle, 2);
        session.drag_to(PhysicalPoint {
            x: handle.x + 5,
            y: handle.y + 5,
        });
        session.finish_drag().unwrap();
        let (x, y, width, height) = resized[index];
        assert_eq!(
            session.selection(),
            Some(PhysicalRect::new(x, y, width, height).unwrap()),
            "handle {index}"
        );
        assert!(session.crop().is_ok());
    }
    assert!(
        session
            .select(PhysicalRect::new(-201, -100, 400, 200).unwrap())
            .is_err()
    );
    assert!(Frame::new(bounds, vec![0; 4].into()).is_err());
}

#[test]
fn cancellation_releases_data_and_panels_never_cover_selection() {
    use vane_core::capture::outside_panel;
    let monitor = PhysicalRect::new(0, 0, 800, 600).unwrap();
    let selected = PhysicalRect::new(650, 500, 100, 80).unwrap();
    let panel = outside_panel(selected, monitor, 140, 100, 8).unwrap();
    assert_eq!(panel.intersect(selected), None);
    assert_eq!(panel.intersect(monitor), Some(panel));
    let magnifier_selection = PhysicalRect::new(300, 200, 100, 80).unwrap();
    let quickbar = outside_panel(magnifier_selection, monitor, 460, 48, 8).unwrap();
    let magnifier = vane_core::capture::outside_panel_avoiding(
        magnifier_selection,
        monitor,
        176,
        132,
        12,
        Some(quickbar),
    )
    .unwrap();
    assert!(magnifier.intersect(quickbar).is_none());
    assert!(magnifier.intersect(magnifier_selection).is_none());
    assert!(outside_panel(monitor, monitor, 140, 100, 8).is_none());
    assert!(outside_panel(selected, monitor, 900, 100, 8).is_none());
    let mut session = CaptureSession::new(vec![
        Frame::new(monitor, vec![0; 800 * 600 * 4].into()).unwrap(),
    ])
    .unwrap();
    assert_eq!(
        session.route(CaptureAction::Cancel).unwrap(),
        Outcome::Cancelled
    );
    assert!(!session.has_snapshot());
    assert!(session.crop().is_err());
}
