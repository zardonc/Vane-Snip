use vane_core::{
    editor::{EditorScene, Point, Rectangle},
    ports::Raster,
};

#[test]
fn multiline_text_visible_second_line_can_be_selected_and_moved() {
    use vane_core::editor::{Style, Tool};
    let mut scene = EditorScene::default();
    let id = scene.insert(
        Tool::Text,
        vec![Point { x: 10., y: 10. }, Point { x: 190., y: 40. }],
        Style::default(),
        "A\nB".into(),
    );
    let second_line = Point { x: 16., y: 55. };
    assert_eq!(scene.hit_test(second_line, 0.), Some(id));
    assert!(scene.node(id).unwrap().bounds().contains(second_line, 0.));
    scene.translate(id, Point { x: 20., y: 12. });
    assert_eq!(scene.hit_test(Point { x: 36., y: 67. }, 0.), Some(id));
    assert_eq!(scene.node(id).unwrap().text, "A\nB");
}

#[test]
fn empty_lines_have_carets_at_their_own_line_origins() {
    use vane_core::editor::{RasterExport, Style, Tool};
    let mut renderer = RasterExport::default();
    for (text, byte, y) in [
        ("A\n", 2, 40.),
        ("A\n\n", 3, 70.),
        ("\n", 1, 40.),
        ("\n\n", 2, 70.),
    ] {
        let mut scene = EditorScene::default();
        let id = scene.insert(
            Tool::Text,
            vec![Point { x: 10., y: 10. }, Point { x: 190., y: 40. }],
            Style::default(),
            text.into(),
        );
        let carets = renderer.text_carets(scene.node(id).unwrap());
        assert!(
            carets
                .iter()
                .any(|(i, p)| *i == byte && *p == Point { x: 10., y }),
            "missing next-line caret for {text:?}: {carets:?}"
        );
    }
}

#[test]
fn wrapped_and_enlarged_text_hit_bounds_follow_the_exported_lines() {
    use vane_core::editor::{RasterExport, Style, Tool};
    let source = Raster {
        width: 320,
        height: 320,
        rgba: vec![255; 320 * 320 * 4],
    };
    let mut renderer = RasterExport::default();
    let mut scene = EditorScene::default();
    let id = scene.insert(
        Tool::Text,
        vec![Point { x: 10., y: 10. }, Point { x: 75., y: 40. }],
        Style {
            color: [0, 0, 0, 255],
            ..Style::default()
        },
        "Alpha beta gamma".into(),
    );
    for font_size in [24., 48.] {
        let mut style = scene.node(id).unwrap().style.clone();
        style.font_size = font_size;
        scene.set_style(id, style);
        let node = scene.node(id).unwrap();
        assert_eq!(node.bounds().width, 65., "wrap width stays explicit");
        let output = renderer.render(&source, &scene, true).unwrap();
        let lower_ink = output
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(_, p)| p[0] < 100)
            .max_by_key(|(i, _)| i / 320)
            .map(|(i, _)| Point {
                x: (i % 320) as f32,
                y: (i / 320) as f32,
            })
            .unwrap();
        assert!(
            lower_ink.y > 40.,
            "the fixture really paints below the old bounds"
        );
        assert_eq!(scene.hit_test(lower_ink, 0.), Some(id));
        assert!(scene.node(id).unwrap().bounds().contains(lower_ink, 0.));
    }
    scene.node_mut(id).unwrap().text = "A".into();
    assert_eq!(
        scene.node(id).unwrap().bounds().height,
        60.,
        "text replacement invalidates occupied-height cache"
    );
    scene.node_mut(id).unwrap().text = "A\nB".into();
    assert_eq!(scene.node(id).unwrap().bounds().height, 120.);
    scene.resize(id, 2, Point { x: 140., y: 130. });
    assert_eq!(scene.node(id).unwrap().bounds().width, 130.);
    assert_eq!(scene.hit_test(Point { x: 16., y: 100. }, 0.), Some(id));
}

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
fn both_redaction_filters_are_baked_with_or_without_visible_annotations() {
    use vane_core::editor::{Filter, RasterExport, Style, Tool};
    let mut source = Raster {
        width: 24,
        height: 24,
        rgba: vec![255; 24 * 24 * 4],
    };
    let secret = (12 * 24 + 12) * 4;
    source.rgba[secret..secret + 4].copy_from_slice(&[0, 0, 0, 255]);
    for filter in [Filter::Mosaic, Filter::Blur] {
        let mut scene = EditorScene::default();
        scene.insert(
            Tool::Redact,
            vec![Point { x: 8., y: 8. }, Point { x: 16., y: 16. }],
            Style {
                filter,
                block: 4,
                radius: 2.,
                ..Style::default()
            },
            String::new(),
        );
        scene.add_rectangle(Rectangle {
            origin: Point { x: 1., y: 1. },
            width: 20.,
            height: 20.,
            color: [255, 0, 0, 255],
            stroke: 2.,
        });
        let mut renderer = RasterExport::default();
        let hidden = renderer.render(&source, &scene, false).unwrap();
        let shown = renderer.render(&source, &scene, true).unwrap();
        assert_ne!(
            &hidden.rgba[secret..secret + 4],
            &source.rgba[secret..secret + 4]
        );
        assert_eq!(
            &shown.rgba[secret..secret + 4],
            &hidden.rgba[secret..secret + 4]
        );
        assert_ne!(
            shown.rgba, hidden.rgba,
            "visible annotation must change the image"
        );
    }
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
#[test]
fn hollow_rectangle_interior_does_not_block_redaction_but_edges_remain_selectable() {
    use vane_core::editor::{EditorScene, Point, Style, Tool};
    let mut scene = EditorScene::default();
    let rectangle = scene.insert(
        Tool::Rectangle,
        vec![Point { x: 10., y: 10. }, Point { x: 90., y: 90. }],
        Style::default(),
        String::new(),
    );
    assert_eq!(scene.hit_test(Point { x: 50., y: 50. }, 5.), None);
    assert_eq!(
        scene.hit_test(Point { x: 10., y: 50. }, 5.),
        Some(rectangle)
    );
    let redact = scene.insert(
        Tool::Redact,
        vec![Point { x: 40., y: 40. }, Point { x: 60., y: 60. }],
        Style::default(),
        String::new(),
    );
    assert_eq!(scene.hit_test(Point { x: 50., y: 50. }, 5.), Some(redact));
}
