use super::*;
use gpui::{Entity, VisualTestContext};
use gpui_kit::test::TestWindowExt;

fn fixture(cx: &mut gpui::TestAppContext) -> (SharedCapture, Entity<Overlay>, AnyWindowHandle) {
    cx.update(gpui_kit::init);
    let monitor = PhysicalRect::new(0, 0, 800, 600).unwrap();
    let pixels = [200, 200, 200, 255].repeat(800 * 600);
    let image = crate::preview::render_image(800, 600, &pixels).unwrap();
    let state = Rc::new(RefCell::new(
        CaptureWindows::new(vec![Frame::new(monitor, pixels.into()).unwrap()]).unwrap(),
    ));
    let shared = state.clone();
    let background = Rc::new(Background::new().unwrap());
    let (view, visual) = cx.add_window_view(move |window, cx| {
        Overlay::new(
            shared,
            background,
            monitor,
            image,
            Locale::English,
            window,
            cx,
        )
    });
    let handle = visual.update(|window, _| window.window_handle());
    state.borrow_mut().windows.push(handle);
    (state, view, handle)
}

#[gpui::test]
fn pr13_followup_native_close_completes_all_windows(cx: &mut gpui::TestAppContext) {
    let (state, view, handle) = fixture(cx);
    let monitor = state.borrow().owner;
    let shared = state.clone();
    let image = cx.read(|cx| view.read(cx).image.clone());
    let background = Rc::new(Background::new().unwrap());
    let (peer, visual) = cx.add_window_view(move |window, cx| {
        Overlay::new(
            shared,
            background,
            monitor,
            image,
            Locale::English,
            window,
            cx,
        )
    });
    let peer_handle = visual.update(|window, _| window.window_handle());
    state.borrow_mut().windows.push(peer_handle);
    let frozen = Arc::downgrade(&state.borrow().session.frames()[0].rgba);
    let (sender, events) = async_channel::unbounded();
    state.borrow_mut().options.events = Some(sender);
    let mut visual = VisualTestContext::from_window(handle, cx);
    // GPUI's test helper only invokes should-close. Model the subsequent OS removal too.
    let _ = visual.simulate_close();
    drop(visual);
    cx.update(|cx| handle.update(cx, |_, window, _| window.remove_window()))
        .unwrap();
    drop(view);
    drop(peer);
    cx.run_until_parked();
    assert!(!cx.windows().contains(&handle));
    assert!(
        !state.borrow().session.has_snapshot(),
        "closed overlay retained the active capture"
    );
    assert!(
        frozen.upgrade().is_none(),
        "closed overlay retained frozen pixels"
    );
    assert!(
        !cx.windows().contains(&peer_handle),
        "peer capture overlay remained open"
    );
    assert!(state.borrow().windows.is_empty());
    assert!(matches!(events.try_recv(), Ok(DesktopEvent::CaptureEnded)));
    cx.update(|cx| close_all(&state, cx));
    assert!(
        events.try_recv().is_err(),
        "completion must be emitted exactly once"
    );
}

#[gpui::test]
fn pr13_followup_fullscreen_silent_output_never_shows_menu(cx: &mut gpui::TestAppContext) {
    let (state, _view, handle) = fixture(cx);
    for output in [
        FullscreenOutput::Save,
        FullscreenOutput::Copy,
        FullscreenOutput::Menu,
    ] {
        for (feedback, busy) in [(true, false), (false, true), (false, false)] {
            {
                let mut capture = state.borrow_mut();
                capture.options.mode = CaptureMode::Fullscreen;
                capture.options.preferences.fullscreen_output = output;
                CaptureService::fullscreen(
                    &mut capture.session,
                    vane_core::capture_service::FullscreenScope::CursorMonitor,
                    PhysicalPoint { x: 100, y: 100 },
                )
                .unwrap();
                capture.feedback = feedback;
                capture.busy = busy;
            }
            cx.update(|cx| {
                handle.update(cx, |_, window, cx| {
                    window.render_frame(cx);
                    assert_eq!(
                        window.try_find("recognize").is_some(),
                        output == FullscreenOutput::Menu && !feedback,
                        "fullscreen {output:?}, feedback={feedback}, busy={busy}"
                    );
                })
            })
            .unwrap();
        }
    }
    // The fullscreen preference must not suppress ordinary region actions.
    state.borrow_mut().options.mode = CaptureMode::Region;
    state.borrow_mut().options.preferences.fullscreen_output = FullscreenOutput::Save;
    cx.update(|cx| {
        handle.update(cx, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("recognize").is_some());
        })
    })
    .unwrap();
}

#[gpui::test]
fn pr13_followup_direct_window_preview_and_region_fallback(cx: &mut gpui::TestAppContext) {
    let (state, view, handle) = fixture(cx);
    let bounds = PhysicalRect::new(10, 10, 20, 20).unwrap();
    state.borrow_mut().session.select_window_frame(
        Frame::new(bounds, [255, 255, 255, 255].repeat(20 * 20).into()).unwrap(),
    );
    cx.update(|cx| {
        handle.update(cx, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("captured-window-preview").is_some(),
                "direct window buffer is absent from the displayed selection"
            );
        })
    })
    .unwrap();
    assert_eq!(state.borrow().session.crop().unwrap().rgba[0], 255);
    let cached = cx.read(|cx| view.read(cx).window_preview.as_ref().unwrap().image.clone());
    assert_eq!(&cached.as_bytes(0).unwrap()[..4], &[255, 255, 255, 255]);
    cx.update(|cx| handle.update(cx, |_, window, cx| window.render_frame(cx)))
        .unwrap();
    assert!(cx.read(|cx| Arc::ptr_eq(
        &cached,
        &view.read(cx).window_preview.as_ref().unwrap().image
    )));
    // Same bounds, different acquisition: invalidate by buffer identity and preserve channels.
    state.borrow_mut().session.select_window_frame(
        Frame::new(bounds, [17, 101, 231, 255].repeat(20 * 20).into()).unwrap(),
    );
    cx.update(|cx| handle.update(cx, |_, window, cx| window.render_frame(cx)))
        .unwrap();
    let replaced = cx.read(|cx| view.read(cx).window_preview.as_ref().unwrap().image.clone());
    assert!(!Arc::ptr_eq(&cached, &replaced));
    assert_eq!(&replaced.as_bytes(0).unwrap()[..4], &[231, 101, 17, 255]);
    assert_eq!(
        &state.borrow().session.crop().unwrap().rgba[..4],
        &[17, 101, 231, 255]
    );
    state
        .borrow_mut()
        .session
        .begin(PhysicalPoint { x: 10, y: 10 });
    state
        .borrow_mut()
        .session
        .drag_to(PhysicalPoint { x: 30, y: 30 });
    state.borrow_mut().session.finish_drag().unwrap();
    cx.update(|cx| {
        handle.update(cx, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("captured-window-preview").is_none(),
                "new region still displays the old direct window buffer"
            );
        })
    })
    .unwrap();
    assert_eq!(state.borrow().session.crop().unwrap().rgba[0], 200);
    assert!(cx.read(|cx| view.read(cx).window_preview.is_none()));
}
