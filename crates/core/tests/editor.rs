use vane_core::{
    editor::{EditorScene, Point, Rectangle},
    ports::Raster,
};

#[test]
fn original_pixel_rectangle_is_in_the_export() {
    let source = Raster {
        width: 40,
        height: 30,
        rgba: vec![255; 40 * 30 * 4],
    };
    let mut scene = EditorScene::default();
    scene.add_rectangle(Rectangle {
        origin: Point { x: 5., y: 6. },
        width: 20.,
        height: 12.,
        color: [255, 0, 0, 255],
        stroke: 4.,
    });
    let exported = scene.render(&source).unwrap();
    assert_eq!((exported.width, exported.height), (40, 30));
    assert_eq!(
        &exported.rgba[(6 * 40 + 10) * 4..(6 * 40 + 10) * 4 + 4],
        &[255, 0, 0, 255]
    );
    assert_eq!(
        &exported.rgba[(12 * 40 + 12) * 4..(12 * 40 + 12) * 4 + 4],
        &[255; 4]
    );
}

#[test]
fn highlighter_self_crossing_is_composited_once() {
    let source = Raster {
        width: 80,
        height: 80,
        rgba: vec![255; 80 * 80 * 4],
    };
    let mut scene = EditorScene::default();
    scene.add_highlighter(vec![
        Point { x: 10., y: 40. },
        Point { x: 70., y: 40. },
        Point { x: 40., y: 10. },
        Point { x: 40., y: 70. },
    ]);
    let output = scene.render(&source).unwrap();
    let crossing = &output.rgba[(40 * 80 + 40) * 4..(40 * 80 + 40) * 4 + 4];
    let single = &output.rgba[(40 * 80 + 20) * 4..(40 * 80 + 20) * 4 + 4];
    assert_eq!(single, &[255, 166, 166, 255]);
    assert_eq!(crossing, single);
}

#[test]
fn mosaic_bakes_sensitive_pixels_into_original_size_raster() {
    let mut source = Raster {
        width: 8,
        height: 8,
        rgba: vec![255; 8 * 8 * 4],
    };
    source.rgba[0..4].copy_from_slice(&[0, 0, 0, 255]);
    let mut scene = EditorScene::default();
    scene.add_mosaic(Point { x: 0., y: 0. }, 4., 4., 4);
    let output = scene.render(&source).unwrap();
    assert_eq!((output.width, output.height), (8, 8));
    assert_eq!(&output.rgba[0..4], &[239, 239, 239, 255]);
    assert_eq!(&output.rgba[4 * 4..5 * 4], &[255; 4]);
    assert_eq!(&source.rgba[0..4], &[0, 0, 0, 255]);
}

#[test]
fn annotations_after_redaction_keep_scene_layer_order() {
    let source = Raster {
        width: 40,
        height: 30,
        rgba: vec![255; 40 * 30 * 4],
    };
    let mut scene = EditorScene::default();
    scene.add_mosaic(Point { x: 0., y: 0. }, 40., 30., 40);
    scene.add_rectangle(Rectangle {
        origin: Point { x: 5., y: 6. },
        width: 20.,
        height: 12.,
        color: [255, 0, 0, 255],
        stroke: 4.,
    });
    let output = scene.render(&source).unwrap();
    assert_eq!(
        &output.rgba[(6 * 40 + 10) * 4..(6 * 40 + 10) * 4 + 4],
        &[255, 0, 0, 255]
    );
}

#[test]
fn editor_reuses_only_unpinned_windows_and_releases_closed_sessions() {
    let mut sessions = vane_core::editor::EditorLifecycle::default();
    let (first, reused) = sessions.open();
    assert!(!reused);
    assert_eq!(sessions.open(), (first, true));
    sessions.pin(first, true);
    let (second, reused) = sessions.open();
    assert!(!reused);
    assert_ne!(first, second);
    assert!(sessions.is_pinned(first));
    assert_eq!(sessions.count(), 2);
    sessions.close(first);
    assert_eq!(sessions.count(), 1);
    sessions.close(second);
    assert_eq!(sessions.count(), 0);
}

#[test]
fn ime_preedit_replaces_composition_and_commits_without_duplication() {
    use vane_core::editor::TextBuffer;
    let mut input = TextBuffer::new("A😀".into());
    input.replace(None, "ni", true, Some(2..2));
    input.replace(None, "你", true, Some(1..1));
    input.replace(None, "你好", false, None);
    assert_eq!(input.text, "A😀你好");
    assert!(input.marked.is_none());
    assert_eq!(input.to_utf16(input.selection.clone()), 5..5);
    input.selection = input.from_utf16(1..3);
    input.replace(None, "B", false, None);
    assert_eq!(input.text, "AB你好");
}

#[test]
fn pen_can_be_selected_on_its_smoothed_curve() {
    use vane_core::editor::{Style, Tool};
    let mut scene = EditorScene::default();
    let id = scene.insert(
        Tool::Pen,
        vec![
            Point { x: 10., y: 10. },
            Point { x: 50., y: 10. },
            Point { x: 50., y: 50. },
        ],
        Style::default(),
        String::new(),
    );
    assert_eq!(scene.hit_test(Point { x: 40., y: 15. }, 1.), Some(id));
    assert_eq!(scene.hit_test(Point { x: 15., y: 35. }, 1.), None);
}

#[test]
fn exports_keep_physical_dimensions_and_straight_alpha_color() {
    use vane_core::{
        editor::{Style, Tool},
        imaging::{ImageFileFormat, encode},
    };
    let source = Raster {
        width: 48,
        height: 32,
        rgba: vec![255; 48 * 32 * 4],
    };
    let mut scene = EditorScene::default();
    scene.add_rectangle(Rectangle {
        origin: Point { x: 5., y: 6. },
        width: 20.,
        height: 12.,
        color: [255, 0, 0, 255],
        stroke: 4.,
    });
    let raster = scene.render(&source).unwrap();
    for format in [
        ImageFileFormat::Png,
        ImageFileFormat::Jpeg,
        ImageFileFormat::WebP,
    ] {
        let decoded = image::load_from_memory(&encode(&raster, format).unwrap())
            .unwrap()
            .to_rgba8();
        assert_eq!(decoded.dimensions(), (48, 32));
        if format != ImageFileFormat::Jpeg {
            assert_eq!(decoded.get_pixel(10, 6).0, [255, 0, 0, 255]);
        }
    }
    let transparent = Raster {
        width: 20,
        height: 20,
        rgba: vec![0; 20 * 20 * 4],
    };
    let mut scene = EditorScene::default();
    scene.insert(
        Tool::Highlighter,
        vec![Point { x: 2., y: 10. }, Point { x: 18., y: 10. }],
        Style {
            color: [255, 0, 0, 255],
            width: 8.,
            opacity: 0.35,
            ..Style::default()
        },
        String::new(),
    );
    let output = scene.render(&transparent).unwrap();
    assert_eq!(
        &output.rgba[(10 * 20 + 10) * 4..(10 * 20 + 10) * 4 + 4],
        &[255, 0, 0, 89]
    );
    let semitransparent = Raster {
        width: 1,
        height: 1,
        rgba: vec![128, 64, 32, 128],
    };
    assert_eq!(
        EditorScene::default()
            .render(&semitransparent)
            .unwrap()
            .rgba,
        vec![128, 64, 32, 128]
    );
}

#[test]
fn blur_remains_editable_and_ignoring_annotations_keeps_redaction() {
    use vane_core::editor::{Filter, RasterExport, Style, Tool};
    let mut source = Raster {
        width: 12,
        height: 12,
        rgba: vec![255; 12 * 12 * 4],
    };
    source.rgba[(5 * 12 + 5) * 4..(5 * 12 + 5) * 4 + 4].copy_from_slice(&[0, 0, 0, 255]);
    let mut scene = EditorScene::default();
    let id = scene.insert(
        Tool::Redact,
        vec![Point { x: 2., y: 2. }, Point { x: 10., y: 10. }],
        Style {
            filter: Filter::Blur,
            radius: 2.,
            ..Style::default()
        },
        String::new(),
    );
    scene.add_rectangle(Rectangle {
        origin: Point { x: 0., y: 0. },
        width: 11.,
        height: 11.,
        color: [255, 0, 0, 255],
        stroke: 4.,
    });
    let sanitized = RasterExport::default()
        .render(&source, &scene, false)
        .unwrap();
    let pixel = &sanitized.rgba[(5 * 12 + 5) * 4..(5 * 12 + 5) * 4 + 4];
    assert!(pixel[0] > 100 && pixel[0] < 255);
    assert_eq!(pixel[3], 255);
    assert_eq!(&sanitized.rgba[..4], &[255; 4]);
    scene.translate(id, Point { x: 1., y: 0. });
    assert_eq!(scene.node(id).unwrap().bounds().x, 3.);
    scene.resize(id, 2, Point { x: 11., y: 11. });
    assert_eq!(scene.node(id).unwrap().bounds().height, 9.);
    scene.set_style(
        id,
        Style {
            filter: Filter::Mosaic,
            block: 4,
            ..Style::default()
        },
    );
    assert_eq!(scene.node(id).unwrap().style.filter, Filter::Mosaic);
    scene.delete(id);
    assert!(!scene.has_redaction());
    scene.clear();
    assert!(scene.nodes.is_empty());
}

#[test]
fn text_discovers_system_fonts_and_renders_multilingual_color_emoji() {
    use vane_core::editor::{RasterExport, Style, Tool};
    let mut renderer = RasterExport::default();
    let families = renderer.font_families();
    assert!(families.iter().any(|f| f == "Segoe UI"));
    let source = Raster {
        width: 400,
        height: 100,
        rgba: vec![255; 400 * 100 * 4],
    };
    let mut scene = EditorScene::default();
    let id = scene.insert(
        Tool::Text,
        vec![Point { x: 10., y: 10. }, Point { x: 390., y: 80. }],
        Style {
            color: [0, 0, 0, 255],
            font_size: 32.,
            ..Style::default()
        },
        "Hello 你好 😀".into(),
    );
    let output = renderer.render(&source, &scene, true).unwrap();
    assert!(
        output
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0] < 100 && p[1] < 100 && p[2] < 100)
    );
    assert!(
        output
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0].abs_diff(p[1]) > 30 || p[1].abs_diff(p[2]) > 30),
        "System emoji fallback must retain color glyph pixels"
    );
    let carets = renderer.text_carets(scene.node(id).unwrap());
    assert!(
        carets
            .iter()
            .any(|(index, p)| *index == "Hello 你好 😀".len() && p.x > 10.)
    );
}
