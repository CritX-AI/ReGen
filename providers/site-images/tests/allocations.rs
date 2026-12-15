// SPDX-License-Identifier: Apache-2.0
//! One process, one test: count live allocations on all worker threads.
#[expect(
    dead_code,
    reason = "shared fixture builders also serve the behaviour tests"
)]
mod support;
use regen_site_images::{
    engine::{Engine, header, targets, working_memory},
    recipe::Recipe,
};
use serde_json::json;

#[global_allocator]
static ALLOCATOR: site_images_alloc_meter::Meter = site_images_alloc_meter::Meter;

#[test]
fn admitted_originals_cover_peak_allocations() -> support::Outcome {
    use image::{ExtendedColorType, ImageEncoder, codecs::jpeg::JpegEncoder};
    let png = support::png_rgb(96, 64)?;
    let mut profile = vec![0; 1 << 20];
    profile
        .get_mut(16..20)
        .ok_or("missing ICC colour space")?
        .copy_from_slice(b"RGB ");
    let mut jpeg = Vec::new();
    let mut encoder = JpegEncoder::new(&mut jpeg);
    encoder
        .set_icc_profile(profile)
        .map_err(|e| e.to_string())?;
    encoder.write_image(&support::rgb(96, 64), 96, 64, ExtendedColorType::Rgb8)?;
    let cases = [
        ("baseline", include_bytes!("fixtures/vertical.jpg").to_vec()),
        (
            "progressive",
            include_bytes!("fixtures/progressive.jpg").to_vec(),
        ),
        (
            "interlaced 16-bit",
            include_bytes!("fixtures/adam7.png").to_vec(),
        ),
        ("RGB tRNS", support::png_with_chunk(&png, *b"tRNS", &[0; 6])),
        (
            "ICC at limit",
            support::png_with_profile(&png, *b"RGB ", 1 << 20)?,
        ),
        ("JPEG ICC at limit", jpeg),
    ];
    let mut failures = Vec::new();
    for (name, original) in cases {
        for output in [
            json!({"type":"image/png"}),
            json!({"type":"image/jpeg","quality":95,"background":"#ffffff"}),
        ] {
            let mut engine = Engine::new(
                Recipe::from_json(&support::recipe(
                    &["original"],
                    &[16, 32, 48, 64, 80, 96],
                    &output,
                ))?
                .spec,
            );
            let h = header(&original, &engine.limits)?;
            let dims = (h.width, h.height);
            let sizes = targets(&engine.spec.widths, dims.0, dims.1);
            for workers in [1, 3] {
                engine.workers = workers;
                let charge = working_memory(
                    &h,
                    original.len() as u64,
                    dims,
                    &sizes,
                    workers,
                    engine.spec.output,
                );
                let (peak, made) = site_images_alloc_meter::peak(|| engine.make(&original, charge));
                let made = made?;
                assert_eq!(made.variants.len(), sizes.len());
                let measured = (peak + original.len()) as u64;
                eprintln!(
                    "{name} {} workers={workers} peak={measured} charge={charge}",
                    output.get("type").ok_or("missing output type")?
                );
                if measured > charge {
                    failures.push(format!("{name}: {measured} > {charge}"));
                }
            }
            // A budget that admits no decoder must incur only the refusal itself.
            let (peak, result) = site_images_alloc_meter::peak(|| engine.make(&original, 0));
            let Err(refusal) = result else {
                return Err(format!("{name}: admitted with zero working memory").into());
            };
            assert_eq!(refusal.limit, Some("working_memory"));
            if peak > 4096 {
                failures.push(format!("{name}: {peak} allocated before refusal"));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
    Ok(())
}
