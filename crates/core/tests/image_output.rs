use vane_core::{
    imaging::{ImageFileFormat, encode},
    ports::Raster,
};

#[test]
fn lossless_exports_preserve_physical_dimensions_pixels_and_alpha() {
    for format in [ImageFileFormat::Png, ImageFileFormat::WebP] {
        let image = Raster {
            width: 2,
            height: 1,
            rgba: vec![12, 34, 56, 255, 78, 90, 12, 128],
        };
        let bytes = encode(&image, format).unwrap();
        let decoded = image::load_from_memory(&bytes).unwrap().to_rgba8();
        assert_eq!(decoded.dimensions(), (2, 1));
        assert_eq!(decoded.as_raw(), &image.rgba);
    }
    let bytes = encode(
        &Raster {
            width: 1,
            height: 1,
            rgba: vec![0, 0, 0, 0],
        },
        ImageFileFormat::Jpeg,
    )
    .unwrap();
    let decoded = image::load_from_memory(&bytes).unwrap().to_rgb8();
    assert!(
        decoded
            .get_pixel(0, 0)
            .0
            .iter()
            .all(|channel| *channel >= 250)
    );
}

#[test]
fn clipboard_payloads_preserve_alpha_and_provide_a_padded_legacy_bitmap() {
    let image = Raster {
        width: 1,
        height: 2,
        rgba: vec![255, 0, 0, 255, 0, 0, 255, 128],
    };
    let (v5, dib) = vane_core::imaging::clipboard_dibs(&image).unwrap();
    assert_eq!(i32::from_le_bytes(v5[8..12].try_into().unwrap()), -2);
    assert_eq!(&v5[124..], &[0, 0, 255, 255, 255, 0, 0, 128]);
    assert_eq!(i32::from_le_bytes(dib[8..12].try_into().unwrap()), 2);
    assert_eq!(&dib[40..], &[255, 127, 127, 0, 0, 0, 255, 0]);
    assert!(
        vane_core::imaging::clipboard_dibs(&Raster {
            width: 2,
            height: 2,
            rgba: vec![0; 4]
        })
        .is_err()
    );
}
