// SPDX-License-Identifier: Apache-2.0
//! The helper's behaviour on generated images: orientation, widths,
//! transparency, damaged and oversized files, bounds, determinism, keys.
//! Every output is decoded again and its real dimensions compared with the
//! reported ones.
mod host;
mod support;

use image::{DynamicImage, GenericImageView, metadata::Orientation};
use regen_site_images::{
    engine::{Engine, Made},
    identity,
    recipe::{Output, Recipe},
    record,
    refusal::Refusal,
};
use serde_json::json;
use support::Outcome;

const BUDGET: u64 = 512 * 1024 * 1024;

fn engine(widths: &[u32], output: &serde_json::Value) -> Result<Engine, Refusal> {
    Ok(Engine::new(
        Recipe::from_json(&support::recipe(&["a.jpg"], widths, output))?.spec,
    ))
}

fn jpeg_output() -> serde_json::Value {
    json!({"type": "image/jpeg", "quality": 85})
}

/// Decode every variant and compare its real size and type with the report.
fn check(made: &Made) -> Result<Vec<DynamicImage>, Box<dyn std::error::Error>> {
    let mut decoded = Vec::new();
    for variant in &made.variants {
        let image = image::load_from_memory(&variant.data)?;
        assert_eq!(image.dimensions(), (variant.width, variant.height));
        let format = image::guess_format(&variant.data)?;
        assert_eq!(format.to_mime_type(), variant.media_type);
        assert_eq!(
            variant.sha256,
            regen_site_images::recipe::hex(&<sha2::Sha256 as sha2::Digest>::digest(&variant.data))
        );
        decoded.push(image);
    }
    Ok(decoded)
}

fn refused(result: Result<Made, Refusal>) -> Result<Refusal, Box<dyn std::error::Error>> {
    match result {
        Ok(made) => {
            Err(format!("expected a refusal, made {} variants", made.variants.len()).into())
        }
        Err(refusal) => Ok(refusal),
    }
}

#[test]
fn portrait_original_keeps_its_proportions() -> Outcome {
    let original = support::jpeg(60, 90)?;
    let made = engine(&[30, 45, 480], &jpeg_output())?.make(&original, BUDGET)?;
    assert_eq!((made.width, made.height), (60, 90));
    let sizes: Vec<_> = made.variants.iter().map(|v| (v.width, v.height)).collect();
    // 90 * 45 / 60 = 67.5 rounds half up to 68; 480 is capped at the width.
    assert_eq!(sizes, [(30, 45), (45, 68), (60, 90)]);
    check(&made)?;
    Ok(())
}

#[test]
fn every_orientation_value_is_applied_to_the_pixels() -> Outcome {
    let (width, height) = (48u32, 32u32);
    let plain = support::png_rgb(width, height)?;
    let reference = image::load_from_memory(&plain)?;
    for value in 1..=8u16 {
        let original = support::png_with_orientation(&plain, value);
        let orientation = Orientation::from_exif(u8::try_from(value)?).ok_or("orientation")?;
        let mut expected = reference.clone();
        expected.apply_orientation(orientation);
        // A variant as wide as the oriented original is exact (PNG, no resampling).
        let made = Engine::new(
            Recipe::from_json(&support::recipe(
                &["a.png"],
                &[48, 16],
                &json!({"type": "image/png"}),
            ))?
            .spec,
        )
        .make(&original, BUDGET)?;
        assert_eq!(
            (made.width, made.height),
            expected.dimensions(),
            "orientation {value}"
        );
        let decoded = check(&made)?;
        let full = decoded.last().ok_or("no variant")?;
        assert_eq!(full.to_rgb8(), expected.to_rgb8(), "orientation {value}");
        // The 16 pixel variant follows the oriented proportions.
        let small = made.variants.first().ok_or("no variant")?;
        let expected_height = (2 * made.height * 16 + made.width) / (2 * made.width);
        assert_eq!(
            (small.width, small.height),
            (16, expected_height),
            "orientation {value}"
        );
        // The same orientation read from a JPEG's Exif segment.
        let plain_jpeg = support::jpeg(width, height)?;
        let jpeg = support::jpeg_with_orientation(&plain_jpeg, value);
        let mut expected = image::load_from_memory(&plain_jpeg)?;
        expected.apply_orientation(orientation);
        let made = engine(&[width], &json!({"type": "image/png"}))?.make(&jpeg, BUDGET)?;
        let decoded = check(&made)?;
        assert_eq!(
            decoded.first().ok_or("no variant")?.to_rgb8(),
            expected.to_rgb8(),
            "JPEG orientation {value}"
        );
    }
    Ok(())
}

#[test]
fn an_original_smaller_than_every_width_gives_one_variant_at_its_own_width() -> Outcome {
    let original = support::jpeg(100, 50)?;
    let made = engine(&[480, 960, 1440], &jpeg_output())?.make(&original, BUDGET)?;
    let sizes: Vec<_> = made.variants.iter().map(|v| (v.width, v.height)).collect();
    assert_eq!(sizes, [(100, 50)]);
    check(&made)?;
    let recipe = Recipe::from_json(&support::recipe(&["a.jpg"], &[480], &jpeg_output()))?;
    assert_eq!(
        recipe.variant_name("photos/a.jpg", 100),
        "photos/a.jpg-100w.jpg"
    );
    Ok(())
}

#[test]
fn repeated_and_excess_widths_are_normalized() -> Outcome {
    let messy = Recipe::from_json(&support::recipe(
        &["a.jpg"],
        &[960, 480, 480, 1440, 960],
        &json!({"quality": 85, "type": "image/jpeg", "background": null}),
    ))?;
    let tidy = Recipe::from_json(
        br#"{"format":"regen.site-images.recipe/1","name":"gallery","originals":["a.jpg"],
            "widths":[480,960,1440],"output":{"type":"image/jpeg","quality":85},
            "on_failure":"refuse_original"}"#,
    )?;
    assert_eq!(messy.spec.widths, [480, 960, 1440]);
    assert_eq!(messy.normalized(), tidy.normalized());
    assert_eq!(messy.sha256(), tidy.sha256());
    assert_eq!(messy.spec.normalized(), tidy.spec.normalized());
    let made = Engine::new(messy.spec).make(&support::jpeg(1000, 600)?, BUDGET)?;
    let sizes: Vec<_> = made.variants.iter().map(|v| (v.width, v.height)).collect();
    assert_eq!(sizes, [(480, 288), (960, 576), (1000, 600)]);
    check(&made)?;
    Ok(())
}

#[test]
fn recipes_outside_the_closed_form_are_refused() -> Outcome {
    for (document, part) in [
        (json!({"format": "regen.site-images.recipe/2"}), "format"),
        (
            json!({"format": "regen.site-images.recipe/1", "name": "g", "originals": ["a.jpg"],
            "widths": [0], "output": {"type": "image/jpeg", "quality": 85}}),
            "width",
        ),
        (
            json!({"format": "regen.site-images.recipe/1", "name": "g", "originals": ["../a.jpg"],
            "widths": [10], "output": {"type": "image/jpeg", "quality": 85}}),
            "logical name",
        ),
        (
            json!({"format": "regen.site-images.recipe/1", "name": "g", "originals": ["a.jpg", "a.jpg"],
            "widths": [10], "output": {"type": "image/jpeg", "quality": 85}}),
            "twice",
        ),
        (
            json!({"format": "regen.site-images.recipe/1", "name": "g", "originals": ["a.jpg"],
            "widths": [10], "output": {"type": "image/png", "quality": 85}}),
            "PNG",
        ),
        (
            json!({"format": "regen.site-images.recipe/1", "name": "g", "originals": ["a.jpg"],
            "widths": [10], "output": {"type": "image/webp"}}),
            "type",
        ),
        (
            json!({"format": "regen.site-images.recipe/1", "name": "g", "originals": ["a.jpg"],
            "widths": [10], "output": {"type": "image/jpeg", "quality": 85}, "crop": true}),
            "unknown field",
        ),
    ] {
        let Err(refusal) = Recipe::from_json(document.to_string().as_bytes()) else {
            return Err(format!("accepted {document}").into());
        };
        assert_eq!(refusal.code, "recipe");
        assert!(
            refusal.message.contains(part),
            "{part}: {}",
            refusal.message
        );
    }
    Ok(())
}

#[test]
fn transparency_is_never_flattened_into_jpeg_silently() -> Outcome {
    let (width, height) = (40, 20);
    let transparent = support::png(
        &support::rgba(width, height, true),
        width,
        height,
        image::ExtendedColorType::Rgba8,
    )?;
    let refusal = refused(engine(&[20], &jpeg_output())?.make(&transparent, BUDGET))?;
    assert_eq!(refusal.code, "transparency");
    assert!(refusal.remedy.contains("PNG") && refusal.remedy.contains("background"));
    // An explicit background flattens: the transparent half becomes that colour.
    let made = engine(
        &[40],
        &json!({"type": "image/jpeg", "quality": 95, "background": "#FF0000"}),
    )?
    .make(&transparent, BUDGET)?;
    let decoded = check(&made)?;
    let pixel = decoded
        .first()
        .ok_or("no variant")?
        .to_rgb8()
        .get_pixel(2, 10)
        .0;
    assert!(
        pixel[0] > 230 && pixel[1] < 30 && pixel[2] < 30,
        "{pixel:?}"
    );
    // PNG keeps the transparency, also after resampling.
    let made = engine(&[40, 20], &json!({"type": "image/png"}))?.make(&transparent, BUDGET)?;
    for image in check(&made)? {
        assert!(image.color().has_alpha());
        let rgba = image.to_rgba8();
        assert_eq!(rgba.get_pixel(0, 5).0[3], 0);
        assert_eq!(rgba.get_pixel(rgba.width() - 1, 5).0[3], 255);
    }
    // An alpha channel that is opaque everywhere is no transparency.
    let opaque = support::png(
        &support::rgba(width, height, false),
        width,
        height,
        image::ExtendedColorType::Rgba8,
    )?;
    let made = engine(&[20], &jpeg_output())?.make(&opaque, BUDGET)?;
    check(&made)?;
    let made = engine(&[20], &json!({"type": "image/png"}))?.make(&opaque, BUDGET)?;
    assert!(
        !check(&made)?
            .first()
            .ok_or("no variant")?
            .color()
            .has_alpha()
    );
    Ok(())
}

#[test]
fn jpeg_requires_a_background_for_alpha_65534() -> Outcome {
    let samples = [0x8000u16, 65534].map(u16::to_ne_bytes).concat();
    let original = support::png(&samples, 1, 1, image::ExtendedColorType::La16)?;
    let refusal = refused(engine(&[1], &jpeg_output())?.make(&original, BUDGET))?;
    assert_eq!(refusal.code, "transparency");
    Ok(())
}

#[test]
fn a_png_needs_the_whole_end_chunk() -> Outcome {
    let mut original = support::png_rgb(8, 8)?;
    original.truncate(original.len() - 4);
    let refusal = refused(engine(&[8], &jpeg_output())?.make(&original, BUDGET))?;
    assert_eq!(refusal.code, "truncated");
    Ok(())
}

#[test]
fn png_pixel_decoder_requires_a_complete_iend() -> Outcome {
    use image::{ImageDecoder, codecs::png::PngDecoder};
    use std::io::Cursor;

    let mut bytes = support::png_rgb(8, 8)?;
    let mut pixels = [0; 8 * 8 * 3];
    PngDecoder::new(Cursor::new(&bytes))?.read_image(&mut pixels)?;
    bytes.truncate(bytes.len() - 2);
    let decoder = PngDecoder::new(Cursor::new(&bytes))?;
    assert!(decoder.read_image(&mut pixels).is_err());
    Ok(())
}

#[test]
fn png_metadata_cannot_follow_image_data() -> Outcome {
    let bytes = support::png_rgb(8, 8)?;
    let limits = regen_site_images::engine::Limits::default();
    let profiled = support::png_with_profile(&bytes, *b"RGB ", 128)?;
    // The test encoder writes iCCP directly after IHDR.
    let profile = profiled
        .get(41..profiled.len() - bytes.len() + 29)
        .ok_or("missing iCCP payload")?;
    for (kind, payload) in [(b"iCCP", profile), (b"tRNS", &[0; 6][..])] {
        let before = support::png_with_chunk(&bytes, *kind, payload);
        regen_site_images::engine::header(&before, &limits)?;
        let after = support::png_with_late_chunk(&bytes, *kind, payload);
        let Err(refusal) = regen_site_images::engine::header(&after, &limits) else {
            return Err(format!("PNG admitted late {}", String::from_utf8_lossy(kind)).into());
        };
        assert_eq!(refusal.code, "malformed");
    }
    Ok(())
}

#[test]
fn profile_at_limit_is_kept_and_grey_profile_never_labels_rgb() -> Outcome {
    use image::{ImageDecoder, codecs::png::PngDecoder};
    let gray = support::png(&[17, 128], 1, 1, image::ExtendedColorType::La8)?;
    let original = support::png_with_profile(&gray, *b"GRAY", 1024)?;
    let mut keep = engine(&[1], &json!({"type": "image/png"}))?;
    keep.limits.icc_bytes = 1024;
    let made = keep.make(&original, BUDGET)?;
    let [variant] = made.variants.as_slice() else {
        return Err("expected one grayscale PNG variant".into());
    };
    let profile = PngDecoder::new(std::io::Cursor::new(&variant.data))?
        .icc_profile()?
        .ok_or("lost profile")?;
    assert_eq!(profile.len(), 1024);
    assert_eq!(profile.get(16..20), Some(b"GRAY".as_slice()));
    keep.limits.icc_bytes -= 1;
    let refusal = refused(keep.make(&original, BUDGET))?;
    assert_eq!(
        (refusal.limit, refusal.observed, refusal.allowed),
        (Some("icc_bytes"), Some(1024), Some(1023))
    );
    let colour = engine(
        &[1],
        &json!({"type":"image/jpeg","quality":90,"background":"#ff0000"}),
    )?;
    assert_eq!(
        refused(colour.make(&original, BUDGET))?.code,
        "icc_colour_space"
    );
    Ok(())
}

#[test]
fn vertically_subsampled_jpeg_matches_scalar_pixels() -> Outcome {
    let original = include_bytes!("fixtures/vertical.jpg");
    let made = engine(&[96], &json!({"type":"image/png"}))?.make(original, BUDGET)?;
    let pixels = check(&made)?.remove(0).to_rgb8();
    let digest = <sha2::Sha256 as sha2::Digest>::digest(pixels.as_raw());
    // Independent decode with zune-jpeg's x86 and neon features absent.
    assert_eq!(
        regen_site_images::recipe::hex(&digest),
        "c40fd803e5283acf11fb90fb8fd4a4414546e3bdd13fa6f2bf5e108f5ad69eeb"
    );
    Ok(())
}

#[test]
fn progressive_scan_count_is_admitted_by_header() -> Outcome {
    let bytes = include_bytes!("fixtures/many-scans.jpg");
    let limits = regen_site_images::engine::Limits::default();
    let Err(refusal) = regen_site_images::engine::header(bytes, &limits) else {
        return Err("admitted a progressive JPEG with 101 scans".into());
    };
    assert_eq!(
        (refusal.limit, refusal.observed, refusal.allowed),
        (Some("jpeg_scans"), Some(101), Some(100))
    );
    Ok(())
}

// Flat JPEGs with one-bit Huffman codes: DC category 0 and AC end-of-block
// both use code 0. Entropy length and the scan boundaries are known exactly.
fn flat_jpeg(width: u16, height: u16, components: &[u8], progressive: bool) -> Vec<u8> {
    let mut jpeg = vec![0xff, 0xd8, 0xff, 0xdb, 0, 67, 0];
    jpeg.extend([1; 64]);
    let count = u8::try_from(components.len()).unwrap_or_default();
    jpeg.extend([
        0xff,
        if progressive { 0xc2 } else { 0xc0 },
        0,
        8 + 3 * count,
        8,
    ]);
    jpeg.extend(height.to_be_bytes());
    jpeg.extend(width.to_be_bytes());
    jpeg.push(count);
    for (id, sampling) in (1..=count).zip(components.iter().copied()) {
        jpeg.extend([id, sampling, 0]);
    }
    jpeg.extend([0xff, 0xc4, 0, 38]);
    for table in [0, 0x10] {
        jpeg.extend([table, 1]);
        jpeg.extend([0; 16]); // 15 more code counts and one symbol.
    }
    jpeg
}

fn jpeg_scan(jpeg: &mut Vec<u8>, ids: &[u8], spectral: [u8; 3], entropy: &[u8]) {
    let count = u8::try_from(ids.len()).unwrap_or_default();
    jpeg.extend([0xff, 0xda, 0, 6 + 2 * count, count]);
    for id in ids {
        jpeg.extend([*id, 0]);
    }
    jpeg.extend(spectral);
    jpeg.extend(entropy);
}

fn assert_entropy_refusal(engine: &Engine, mut jpeg: Vec<u8>) -> Outcome {
    jpeg.extend([0xff, 0xd9]);
    regen_site_images::engine::header(&jpeg, &engine.limits)?;
    let refusal = refused(engine.make(&jpeg, BUDGET))?;
    assert!(
        matches!(refusal.code, "malformed" | "truncated"),
        "{refusal:?}"
    );
    Ok(())
}

fn partial_jpeg_scan(progressive: bool, width: u16, spectral: [u8; 3]) -> Outcome {
    let engine = engine(&[8], &jpeg_output())?;
    let frame = flat_jpeg(width, 8, &[0x11], progressive);
    let mut complete = frame.clone();
    jpeg_scan(&mut complete, &[1], spectral, &[0, 0]);
    complete.extend([0xff, 0xd9]);
    check(&engine.make(&complete, BUDGET)?)?;
    let mut partial = frame;
    jpeg_scan(&mut partial, &[1], spectral, &[0]);
    assert_entropy_refusal(&engine, partial)
}

#[test]
fn baseline_cannot_end_with_partial_entropy() -> Outcome {
    partial_jpeg_scan(false, 64, [0, 63, 0])
}

#[test]
fn progressive_cannot_end_with_partial_entropy() -> Outcome {
    partial_jpeg_scan(true, 128, [0, 0, 0])
}

#[test]
fn separate_baseline_scans_must_finish_each_component() -> Outcome {
    let engine = engine(&[8], &jpeg_output())?;
    // The first scan is short by a row or by half of its only row. Cover
    // a direct SOS and a comment marker before the next component's SOS.
    for (width, height) in [(32, 16), (64, 8)] {
        for between in [b"".as_slice(), b"\xff\xfe\x00\x04ok"] {
            let frame = flat_jpeg(width, height, &[0x11; 3], false);
            let with_first_scan = |entropy: &[u8]| {
                let mut jpeg = frame.clone();
                jpeg_scan(&mut jpeg, &[1], [0, 63, 0], entropy);
                jpeg.extend(between);
                for id in [2, 3] {
                    jpeg_scan(&mut jpeg, &[id], [0, 63, 0], &[0, 0]);
                }
                jpeg
            };
            assert_entropy_refusal(&engine, with_first_scan(&[0]))?;
            let mut complete = with_first_scan(&[0, 0]);
            complete.extend([0xff, 0xd9]);
            check(&engine.make(&complete, BUDGET)?)?;
        }
    }
    Ok(())
}

#[test]
fn separate_baseline_scans_use_each_components_sampling_grid() -> Outcome {
    let mut jpeg = flat_jpeg(32, 24, &[0x12, 0x11, 0x11], false);
    jpeg_scan(&mut jpeg, &[1], [0, 63, 0], &[0; 3]);
    jpeg_scan(&mut jpeg, &[2], [0, 63, 0], &[0; 2]);
    jpeg_scan(&mut jpeg, &[3], [0, 63, 0], &[0; 2]);
    jpeg.extend([0xff, 0xd9]);
    let engine = engine(&[32], &json!({"type": "image/png"}))?;
    let made = engine.make(&jpeg, BUDGET)?;
    let mut images = check(&made)?;
    let image = images.pop().ok_or("no PNG variant")?.to_rgb8();
    assert_eq!(image.dimensions(), (32, 24));
    assert!(image.pixels().all(|pixel| pixel.0 == [128; 3]));
    Ok(())
}

#[test]
fn progressive_restart_is_required_between_mcus_but_not_after_the_scan() -> Outcome {
    let engine = engine(&[8], &jpeg_output())?;
    let mut frame = flat_jpeg(16, 8, &[0x11], true);
    frame.extend([0xff, 0xdd, 0, 4, 0, 1]);
    let mut complete = frame.clone();
    jpeg_scan(&mut complete, &[1], [0, 0, 0], &[0x7f, 0xff, 0xd0, 0x7f]);
    complete.extend([0xff, 0xd9]);
    check(&engine.make(&complete, BUDGET)?)?;

    jpeg_scan(&mut frame, &[1], [0, 0, 0], &[0x3f]);
    frame.extend([0xff, 0xd9]);
    regen_site_images::engine::header(&frame, &engine.limits)?;
    let refusal = refused(engine.make(&frame, BUDGET))?;
    assert!(
        refusal.message.contains("Missing JPEG restart marker"),
        "{refusal:?}"
    );
    Ok(())
}

fn assert_jpeg_header_refusal(bytes: &[u8], message: &str) -> Outcome {
    let limits = regen_site_images::engine::Limits::default();
    let Err(refusal) = regen_site_images::engine::header(bytes, &limits) else {
        return Err(format!("expected JPEG header refusal: {message}").into());
    };
    assert_eq!(refusal.code, "malformed");
    assert!(refusal.message.contains(message), "{refusal:?}");
    Ok(())
}

#[test]
fn jpeg_requires_an_initial_scan_for_every_component() -> Outcome {
    for progressive in [false, true] {
        let mut jpeg = flat_jpeg(8, 8, &[0x11; 3], progressive);
        jpeg_scan(
            &mut jpeg,
            &[1],
            [0, if progressive { 0 } else { 63 }, 0],
            &[0x3f],
        );
        jpeg.extend([0xff, 0xd9]);
        assert_jpeg_header_refusal(&jpeg, "ends before all components have an initial scan")?;
    }
    Ok(())
}

#[test]
fn jpeg_requires_a_complete_sof_segment() -> Outcome {
    assert_jpeg_header_refusal(
        b"\xff\xd8\xff\xc0\x00\x07\x08\x00\x08\x00\x08\xff\xd9",
        "short JPEG frame header",
    )
}

#[test]
fn progressive_spectral_selection_and_refinement_must_be_in_order() -> Outcome {
    let frame = flat_jpeg(8, 8, &[0x11], true);
    let mut ac_before_dc = frame.clone();
    jpeg_scan(&mut ac_before_dc, &[1], [1, 63, 0], &[0x7f]);
    jpeg_scan(&mut ac_before_dc, &[1], [0, 0, 0], &[0x7f]);
    ac_before_dc.extend([0xff, 0xd9]);
    assert_jpeg_header_refusal(&ac_before_dc, "precedes its component's DC scan")?;

    let mut out_of_order = frame;
    jpeg_scan(&mut out_of_order, &[1], [0, 0, 1], &[0x7f]);
    jpeg_scan(&mut out_of_order, &[1], [0, 0, 0x21], &[0x7f]);
    out_of_order.extend([0xff, 0xd9]);
    assert_jpeg_header_refusal(&out_of_order, "out-of-order JPEG coefficient refinement")
}

#[test]
fn malformed_and_truncated_files_are_refused_by_name() -> Outcome {
    let engine = engine(&[20], &jpeg_output())?;
    let cases = [
        (
            b"GIF89a not an original".to_vec(),
            "unsupported_format",
            "JPEG or PNG",
        ),
        (
            b"\xff\xd8\xff\xe0\x00\x10JFIF\x00garbage-without-structure".to_vec(),
            "malformed",
            "export the original",
        ),
        (
            [&b"\x89PNG\r\n\x1a\n"[..], b"\x00\x00\x00\x0dIHDX\x00\x00"].concat(),
            "malformed",
            "export the original",
        ),
        (
            {
                let jpeg = support::jpeg(64, 48)?;
                jpeg.get(..jpeg.len() * 3 / 5).unwrap_or_default().to_vec()
            },
            "truncated",
            "copy or export",
        ),
        (
            {
                let png = support::png_rgb(64, 48)?;
                png.get(..png.len() * 3 / 5).unwrap_or_default().to_vec()
            },
            "truncated",
            "copy or export",
        ),
        (Vec::new(), "unsupported_format", "JPEG or PNG"),
    ];
    for (bytes, code, advice) in cases {
        let refusal = refused(engine.make(&bytes, BUDGET))?;
        assert_eq!(refusal.code, code, "{}", refusal.message);
        assert!(refusal.remedy.contains(advice), "{refusal:?}");
    }
    Ok(())
}

#[test]
fn image_diagnostics_fit_after_escaping_and_keep_the_remedy() {
    const GUIDE: &str = "https://regen.critx.ai/guide/workload-size/";
    let remedy = "reduce the image dimensions or select fewer variants before retrying";
    for input in ["a", "\u{1b}\n\u{202e}é"] {
        let long = input.repeat(1000);
        let refusal = Refusal::limit("working_memory", u64::MAX, 4096, &long, remedy);
        let message = refusal.text(&long);
        assert_eq!(regen_core::diagnostic::bounded_message(&message), message);
        let tail = format!("observed {}, allowed 4096", u64::MAX);
        assert!(message.chars().count() <= 400 && !message.contains(['\n', '\u{1b}', '\u{202e}']));
        assert!(
            message.contains(&tail) && message.contains(remedy),
            "{message}"
        );
        assert!(message.ends_with(GUIDE) && message.matches(GUIDE).count() == 1);
    }
}

#[test]
fn oversized_declarations_are_refused_from_the_header() -> Outcome {
    let engine = engine(&[20], &jpeg_output())?;
    // 60000 x 60000 would be 10.8 GB of pixels: refused by dimension.
    let jpeg = support::jpeg_with_size(&support::jpeg(64, 48)?, 60_000, 60_000);
    let refusal = refused(engine.make(&jpeg, BUDGET))?;
    assert_eq!(
        (refusal.limit, refusal.observed, refusal.allowed),
        (Some("dimension"), Some(60_000), Some(32_768))
    );
    let message = refusal.text(&"a\n\u{1b}".repeat(6000));
    assert_eq!(regen_core::diagnostic::bounded_message(&message), message);
    assert!(!message.contains(['\n', '\u{1b}']));
    assert!(message.contains("observed 60000, allowed 32768") && message.contains(refusal.remedy));
    assert_eq!(
        message
            .matches("https://regen.critx.ai/guide/workload-size/")
            .count(),
        1
    );
    assert!(
        !refusal
            .value()
            .to_string()
            .contains("https://regen.critx.ai/guide/workload-size/")
    );
    // 30000 x 30000 is within each side but 900 megapixels.
    let jpeg = support::jpeg_with_size(&support::jpeg(64, 48)?, 30_000, 30_000);
    let refusal = refused(engine.make(&jpeg, BUDGET))?;
    assert_eq!(
        (refusal.limit, refusal.observed, refusal.allowed),
        (Some("pixels"), Some(900_000_000), Some(50_000_000))
    );
    let png = support::png_with_size(&support::png_rgb(64, 48)?, 40_000, 40_000);
    let refusal = refused(engine.make(&png, BUDGET))?;
    assert_eq!(refusal.limit, Some("dimension"));
    // Within the pixel limit but beyond the working memory it is given.
    let refusal = refused(engine.make(&support::jpeg(640, 480)?, 1024 * 1024))?;
    assert_eq!(refusal.limit, Some("working_memory"));
    assert!(refusal.observed > refusal.allowed);
    Ok(())
}

#[test]
fn encoded_output_has_its_own_limit() -> Outcome {
    let mut engine = engine(&[64], &jpeg_output())?;
    engine.limits.encoded_bytes = 512;
    let refusal = refused(engine.make(&support::jpeg(64, 48)?, BUDGET))?;
    assert_eq!(
        (refusal.limit, refusal.allowed),
        (Some("encoded_bytes"), Some(512))
    );
    assert!(refusal.observed > refusal.allowed);
    engine.limits.encoded_bytes = 1;
    let refusal = refused(engine.make(&support::jpeg(64, 48)?, BUDGET))?;
    assert_eq!((refusal.observed, refusal.allowed), (Some(2), Some(1)));
    Ok(())
}

#[test]
fn the_same_input_gives_the_same_bytes_with_one_or_several_workers() -> Outcome {
    let original = support::jpeg(1200, 800)?;
    let png = support::png(
        &support::rgba(300, 200, true),
        300,
        200,
        image::ExtendedColorType::Rgba8,
    )?;
    for (bytes, output) in [
        (original, jpeg_output()),
        (png, json!({"type": "image/png"})),
    ] {
        let mut engine = engine(&[160, 480, 960], &output)?;
        let first = engine.make(&bytes, BUDGET)?;
        let again = engine.make(&bytes, BUDGET)?;
        engine.workers = 3;
        let parallel = engine.make(&bytes, BUDGET)?;
        assert_eq!(first, again);
        assert_eq!(first, parallel);
        check(&first)?;
    }
    Ok(())
}

#[test]
fn a_key_changes_with_its_original_and_nothing_else() -> Outcome {
    let spec = Recipe::from_json(&support::recipe(&["a.jpg"], &[480, 960], &jpeg_output()))?.spec;
    let provider = "d".repeat(64);
    let a = record::key(&"a".repeat(64), &spec, &provider);
    let b = record::key(&"b".repeat(64), &spec, &provider);
    assert_ne!(a, b);
    // The name, the list of originals and the failure policy are not part of the key.
    let other = Recipe::from_json(
        &serde_json::json!({"format": "regen.site-images.recipe/1", "name": "elsewhere",
            "originals": ["x/y.jpg", "z.jpg"], "widths": [960, 480, 960],
            "output": {"type": "image/jpeg", "quality": 85}, "on_failure": "fail_batch"})
        .to_string()
        .into_bytes(),
    )?;
    assert_eq!(record::key(&"a".repeat(64), &other.spec, &provider), a);
    // What changes the bytes changes the key: widths, quality, provider.
    let wider = Recipe::from_json(&support::recipe(&["a.jpg"], &[480, 1440], &jpeg_output()))?.spec;
    assert_ne!(record::key(&"a".repeat(64), &wider, &provider), a);
    let mut finer = spec.clone();
    finer.output = Output::Jpeg {
        quality: 86,
        background: None,
    };
    assert_ne!(record::key(&"a".repeat(64), &finer, &provider), a);
    assert_ne!(record::key(&"a".repeat(64), &spec, &"e".repeat(64)), a);
    Ok(())
}

#[test]
fn the_codec_versions_in_the_identity_are_the_locked_ones() -> Outcome {
    use std::{
        path::Path,
        process::{Command, Stdio},
    };

    let provider = Path::new(env!("CARGO_MANIFEST_DIR"));
    let provenance = provider.join("source-provenance");
    let result = Command::new(if cfg!(windows) { "python" } else { "python3" })
        .args(["-I", "-B"])
        .arg(provenance.join("regenerate.py"))
        .arg("--check")
        .stdin(Stdio::null())
        .output()?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(provenance.join("manifest.json"))?)?;
    let packages = manifest
        .get("packages")
        .and_then(serde_json::Value::as_array)
        .ok_or("no vendored packages")?;
    let lock = std::fs::read_to_string(provider.join("../../Cargo.lock"))?.replace("\r\n", "\n");
    for package in packages {
        let name = package["package"].as_str().ok_or("no fork package name")?;
        let version = package["implementation"]
            .as_str()
            .ok_or("no fork version")?;
        let locked = locked_package(&lock, name, version)
            .ok_or_else(|| format!("{name} {version} not locked"))?;
        assert!(
            !locked.starts_with("source = "),
            "{name} must be a local package"
        );
    }
    let registry = manifest
        .get("registry")
        .and_then(serde_json::Value::as_array)
        .ok_or("no registry packages")?;
    assert_eq!(registry.len(), 11);
    for package in registry {
        let name = package["name"].as_str().ok_or("no registry package name")?;
        let version = package["version"].as_str().ok_or("no registry version")?;
        let sha256 = package["sha256"].as_str().ok_or("no registry checksum")?;
        let locked = locked_package(&lock, name, version)
            .ok_or_else(|| format!("{name} {version} not locked"))?;
        assert!(locked.starts_with(REGISTRY_SOURCE), "{name} {version}");
        assert!(
            locked
                .lines()
                .any(|line| line == format!("checksum = \"{sha256}\"")),
            "{name} {version} checksum differs"
        );
    }

    check_codec_descriptor(packages, &lock)
}

const REGISTRY_SOURCE: &str =
    "source = \"registry+https://github.com/rust-lang/crates.io-index\"\n";

fn locked_package<'a>(lock: &'a str, name: &str, version: &str) -> Option<&'a str> {
    let prefix = format!("name = \"{name}\"\nversion = \"{version}\"\n");
    lock.split("\n[[package]]\n")
        .find_map(|section| section.strip_prefix(&prefix))
}

fn check_codec_descriptor(packages: &[serde_json::Value], lock: &str) -> Outcome {
    let helper = include_str!("../Cargo.toml");
    let image =
        include_str!("../../../vendor/site-images/image-0.25.10/Cargo.toml").replace("\r\n", "\n");
    let workspace = include_str!("../../../Cargo.toml");
    assert!(helper.lines().any(
        |line| line.starts_with("image = {") && line.contains("version = \"=0.25.10-regen.1\"")
    ));
    assert!(
        image
            .split_once("[dependencies.zune-jpeg]\n")
            .is_some_and(|(_, table)| {
                table
                    .lines()
                    .take_while(|line| !line.starts_with('['))
                    .any(|line| line == "version = \"=0.5.15-regen.1\"")
            })
    );
    assert!(
        helper
            .lines()
            .any(|line| line.starts_with("flate2 = { workspace = true,"))
    );
    assert!(
        workspace
            .lines()
            .any(|line| line.starts_with("flate2 = {") && line.contains("version = \"=1.1.10\""))
    );

    let descriptor: serde_json::Value =
        serde_json::from_slice(&regen_site_images::descriptor::descriptor(&"0".repeat(64)))?;
    let dependencies = descriptor
        .get("dependencies")
        .and_then(serde_json::Value::as_array)
        .ok_or("no codec dependencies")?;
    for codec in identity::CODECS {
        let locked = locked_package(lock, codec.name, codec.version)
            .ok_or_else(|| format!("{} {} not locked", codec.name, codec.version))?;
        let package = packages.iter().find(|p| p["package"] == codec.name);
        if let Some(package) = package {
            let sha256 = package
                .get("patch")
                .and_then(|patch| patch.get("tree_sha256"))
                .and_then(serde_json::Value::as_str);
            assert_eq!(sha256, Some(codec.source_sha256), "{}", codec.name);
        } else {
            assert!(locked.starts_with(REGISTRY_SOURCE));
            assert!(
                locked
                    .lines()
                    .any(|line| line == format!("checksum = \"{}\"", codec.source_sha256))
            );
        }
        assert!(
            dependencies.iter().any(|dep| {
                dep["id"] == codec.name
                    && dep["version"] == codec.version
                    && dep["sha256"] == codec.source_sha256
                    && dep["kind"] == "compiled"
            }),
            "descriptor does not bind {}",
            codec.name
        );
    }
    Ok(())
}

#[test]
fn the_key_and_the_variant_specification_match_their_stated_encoding() -> Outcome {
    let recipe = Recipe::from_json(&support::recipe(
        &["a.jpg"],
        &[1440, 480, 960],
        &jpeg_output(),
    ))?;
    assert_eq!(
        recipe.spec.normalized(),
        br#"{"format":"regen.site-images.variants/1","widths":[480,960,1440],"output":{"type":"image/jpeg","quality":85,"background":null}}"#
    );
    // Computed independently from the stated framing (u64 big-endian lengths).
    assert_eq!(
        record::key(&"a".repeat(64), &recipe.spec, &"d".repeat(64)),
        "e47a63f2f36aebe964f0fe2dfdc4dbe552b7434362d7913ea4fc486fea616550"
    );
    let png = Recipe::from_json(&support::recipe(
        &["a.png"],
        &[64],
        &json!({"type": "image/png"}),
    ))?;
    assert_eq!(
        png.spec.normalized(),
        br#"{"format":"regen.site-images.variants/1","widths":[64],"output":{"type":"image/png"}}"#
    );
    Ok(())
}

#[test]
fn the_kernel_matches_lanczos3_and_its_weights_are_normalized() {
    use regen_site_images::resample::{Axis, lanczos3, resample, to_u8};
    let sinc = |x: f64| {
        if x == 0.0 {
            1.0
        } else {
            (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x)
        }
    };
    let mut x: f64 = -3.5;
    while x < 3.5 {
        let expected = if x.abs() < 3.0 {
            sinc(x) * sinc(x / 3.0)
        } else {
            0.0
        };
        assert!((lanczos3(x) - expected).abs() < 1e-12, "{x}");
        x += 0.0173;
    }
    for (src, dst) in [
        (1920, 480),
        (1920, 1440),
        (6000, 480),
        (7, 3),
        (2, 1),
        (5, 5),
    ] {
        let axis = Axis::new(src, dst);
        assert_eq!(axis.taps.len(), dst);
        for &(first, count, offset) in &axis.taps {
            assert!(first + count <= src && count >= 1);
            let sum: f32 = axis.weights.iter().skip(offset).take(count).sum();
            assert!((sum - 1.0).abs() < 1e-4, "{src}->{dst}: {sum}");
        }
        assert!(axis.window <= 2 * (3 * src).div_ceil(dst) + 2);
    }
    assert_eq!(
        [
            to_u8(-3.0),
            to_u8(0.49),
            to_u8(0.5),
            to_u8(254.5),
            to_u8(300.0)
        ],
        [0, 0, 1, 255, 255]
    );
    let mut out = Vec::new();
    resample(
        3,
        (40, 30),
        (13, 10),
        |_, row| row.fill(77.0),
        |row| {
            out.extend(row.iter().map(|v| to_u8(*v)));
        },
    );
    assert_eq!(out.len(), 13 * 10 * 3);
    assert!(out.iter().all(|v| *v == 77));
}
