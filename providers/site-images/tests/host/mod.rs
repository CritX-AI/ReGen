// SPDX-License-Identifier: Apache-2.0
//! The built helper under `ReGen`'s executable transport (Linux x86-64 confined
//! process cell): one process per batch, the record and the variants as the
//! host observes them.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub mod run;

use regen_core::contracts::Disposition;
use serde_json::{Value, json};

use crate::support::{self, Outcome};
use run::{Batch, Observed};

fn helper() -> &'static std::path::Path {
    std::path::Path::new(env!("CARGO_BIN_EXE_regen-site-images"))
}

fn scratch(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("site-images-{name}"))
}

fn batch(originals: Vec<(&'static str, Vec<u8>)>, on_failure: &str) -> Batch {
    let names: Vec<String> = (0..originals.len())
        .map(|i| format!("photos/p{i}.jpg"))
        .collect();
    let recipe = json!({"format": "regen.site-images.recipe/1", "name": "gallery",
        "originals": names, "widths": [480, 160, 320, 320],
        "output": {"type": "image/jpeg", "quality": 85}, "on_failure": on_failure});
    Batch {
        originals,
        recipe: recipe.to_string().into_bytes(),
        widths: vec![160, 320, 480],
        output: "image/jpeg",
        workers: 2,
        memory_bytes: 268_435_456,
        open_streams: regen_core::contracts::Limits::bounded().open_streams,
        declared_bytes: 16_777_216,
    }
}

fn record(observed: &Observed) -> Result<Value, Box<dyn std::error::Error>> {
    let bytes = observed.outputs.get("record").ok_or("no record output")?;
    Ok(serde_json::from_slice(bytes)?)
}

fn array<'a>(value: &'a Value, field: &'static str) -> Result<&'a [Value], &'static str> {
    value
        .get(field)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or(field)
}

fn number(value: &Value, field: &str) -> Option<u64> {
    value.get(field).and_then(Value::as_u64)
}

fn key(original: &Value) -> Result<&str, &'static str> {
    original
        .get("key")
        .and_then(Value::as_str)
        .ok_or("missing key")
}

/// Every variant in the record exists as an output with the recorded length,
/// digest and real dimensions.
fn verify(observed: &Observed) -> Result<Value, Box<dyn std::error::Error>> {
    let record = record(observed)?;
    let mut seen = 1;
    for original in array(&record, "originals")? {
        for variant in array(original, "variants")? {
            let id = variant
                .get("artifact")
                .and_then(Value::as_str)
                .ok_or("artifact")?;
            let bytes = observed.outputs.get(id).ok_or("missing variant output")?;
            assert_eq!(number(variant, "bytes"), Some(u64::try_from(bytes.len())?));
            assert_eq!(
                variant.get("sha256").and_then(Value::as_str),
                Some(regen_core::sha256(bytes).as_str())
            );
            let image = image::load_from_memory(bytes)?;
            assert_eq!(
                (
                    Some(u64::from(image.width())),
                    Some(u64::from(image.height()))
                ),
                (number(variant, "width"), number(variant, "height"))
            );
            seen += 1;
        }
    }
    assert_eq!(
        seen,
        observed.outputs.len(),
        "outputs without a record entry"
    );
    Ok(record)
}

#[test]
fn a_batch_with_one_bad_file_makes_the_others() -> Outcome {
    let portrait = support::jpeg_with_orientation(&support::jpeg(640, 400)?, 6);
    let png = support::png(
        &support::rgba(300, 200, false),
        300,
        200,
        image::ExtendedColorType::Rgba8,
    )?;
    let mut batch = batch(
        vec![
            ("image/jpeg", portrait),
            ("image/jpeg", b"\xff\xd8\xff\x00 not a JPEG".to_vec()),
            ("image/png", png),
        ],
        "refuse_original",
    );
    batch.open_streams = 2;
    let observed = run::run(helper(), &scratch("bad-file"), &batch)?;
    assert_eq!(
        observed.disposition,
        Disposition::Completed,
        "{:?} {}",
        observed.diagnostics,
        observed.observation
    );
    let record = verify(&observed)?;
    let [first, second, third] = array(&record, "originals")? else {
        return Err("expected three originals".into());
    };
    // The rotated original is 400 x 640: widths 160, 320 and 400.
    assert_eq!(
        (number(first, "width"), number(first, "height")),
        (Some(400), Some(640))
    );
    let widths = array(first, "variants")?.iter().map(|v| number(v, "width"));
    assert!(widths.eq([Some(160), Some(320), Some(400)]), "{first}");
    assert_eq!(
        second.pointer("/refusal/code").and_then(Value::as_str),
        Some("malformed")
    );
    assert_eq!(second.get("variants"), Some(&json!([])));
    // 300 pixels wide: 160 and its own 300 (carried by the 320 output).
    let widths = array(third, "variants")?.iter().map(|v| {
        (
            number(v, "width"),
            v.get("artifact").and_then(Value::as_str),
        )
    });
    assert!(
        widths.eq([
            (Some(160), Some("variant/2/160")),
            (Some(300), Some("variant/2/320"))
        ]),
        "{third}"
    );
    assert_eq!(observed.diagnostics.len(), 1, "{:?}", observed.diagnostics);
    assert!(
        observed
            .diagnostics
            .iter()
            .all(|d| d.contains("photos/p1.jpg") && d.contains("malformed"))
    );
    Ok(())
}

#[test]
fn a_recipe_can_make_a_failure_fatal() -> Outcome {
    let observed = run::run(
        helper(),
        &scratch("fatal"),
        &batch(
            vec![
                ("image/jpeg", support::jpeg(64, 64)?),
                ("image/jpeg", b"\xff\xd8\xff".to_vec()),
            ],
            "fail_batch",
        ),
    )?;
    assert_eq!(observed.disposition, Disposition::InvalidInput);
    assert!(!observed.outputs.contains_key("record"));
    Ok(())
}

#[test]
fn batch_can_stream_more_original_bytes_than_fit_in_memory() -> Outcome {
    use image::{
        ExtendedColorType, ImageEncoder,
        codecs::png::{CompressionType, FilterType, PngEncoder},
    };
    // Each original fits with its variants, but all originals would exceed
    // the helper's working memory. An empty stream needs no input credit.
    let mut original = Vec::new();
    PngEncoder::new_with_quality(
        &mut original,
        CompressionType::Uncompressed,
        FilterType::NoFilter,
    )
    .write_image(&support::rgb(896, 640), 896, 640, ExtendedColorType::Rgb8)?;
    let mut originals = vec![("image/png", original); 17];
    originals.insert(1, ("image/jpeg", Vec::new()));
    let mut batch = batch(originals, "refuse_original");
    batch.memory_bytes = 50 * 1024 * 1024;
    assert!(
        batch
            .originals
            .iter()
            .map(|(_, data)| data.len() as u64)
            .sum::<u64>()
            > batch.memory_bytes - regen_site_images::protocol::RESERVE_BYTES
    );
    let observed = run::run(helper(), &scratch("streaming-batch"), &batch)?;
    assert_eq!(
        observed.disposition,
        Disposition::Completed,
        "{:?} {}",
        observed.diagnostics,
        observed.observation
    );
    let record = verify(&observed)?;
    for (index, original) in array(&record, "originals")?.iter().enumerate() {
        if index == 1 {
            assert_eq!(
                original.pointer("/refusal/code").and_then(Value::as_str),
                Some("unsupported_format")
            );
        } else {
            assert_eq!(original.get("refusal"), Some(&Value::Null), "{original}");
            assert_eq!(array(original, "variants")?.len(), 3);
        }
    }
    Ok(())
}

#[test]
fn packaging_descriptor_binds_the_built_helper() -> Outcome {
    let directory = scratch("packaging-descriptor");
    std::fs::create_dir_all(&directory)?;
    let path = directory.join("regen-site-images.descriptor.json");
    let out = std::process::Command::new(helper())
        .arg("--write-descriptor")
        .arg(&path)
        .output()?;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let digest = regen_core::sha256(&std::fs::read(helper())?);
    assert_eq!(
        std::fs::read(path)?,
        regen_site_images::descriptor::descriptor(&digest)
    );
    Ok(())
}

#[test]
fn variant_writer_obeys_the_declared_ceiling() -> Outcome {
    let mut batch = batch(
        vec![("image/jpeg", support::jpeg(96, 64)?)],
        "refuse_original",
    );
    batch.declared_bytes = 1;
    let observed = run::run(helper(), &scratch("declared-limit"), &batch)?;
    let report = record(&observed)?;
    let refusal = report
        .pointer("/originals/0/refusal")
        .ok_or("missing refusal")?;
    assert_eq!(
        refusal.get("limit").and_then(Value::as_str),
        Some("declared_output_bytes")
    );
    assert_eq!(
        (number(refusal, "observed"), number(refusal, "allowed")),
        (Some(2), Some(1))
    );
    assert_eq!(observed.outputs.len(), 1);
    Ok(())
}

#[test]
fn an_oversized_declaration_is_refused_inside_a_small_memory_limit() -> Outcome {
    // 48 MiB is the helper's private writable memory (RLIMIT_DATA); the
    // declared 60000 x 60000 pixels would need 10.8 GB.
    let mut batch = batch(
        vec![
            (
                "image/jpeg",
                support::jpeg_with_size(&support::jpeg(64, 48)?, 60_000, 60_000),
            ),
            ("image/jpeg", support::jpeg(800, 600)?),
        ],
        "refuse_original",
    );
    batch.memory_bytes = 48 * 1024 * 1024;
    let observed = run::run(helper(), &scratch("oversized"), &batch)?;
    assert_eq!(
        observed.disposition,
        Disposition::Completed,
        "{}",
        observed.observation
    );
    let record = verify(&observed)?;
    let refusal = record
        .pointer("/originals/0/refusal")
        .ok_or("missing refusal")?;
    assert_eq!(
        (
            refusal.get("limit").and_then(Value::as_str),
            number(refusal, "observed"),
            number(refusal, "allowed")
        ),
        (Some("dimension"), Some(60_000), Some(32_768))
    );
    assert_eq!(
        observed
            .observation
            .pointer("/effective_limits/memory_bytes")
            .and_then(Value::as_u64),
        Some(48 * 1024 * 1024)
    );
    Ok(())
}

#[test]
fn replacing_one_original_changes_its_key_and_no_other() -> Outcome {
    let a = support::jpeg(500, 300)?;
    let b = support::png_rgb(320, 240)?;
    let c = support::jpeg(200, 600)?;
    let first = run::run(
        helper(),
        &scratch("keys-1"),
        &batch(
            vec![
                ("image/jpeg", a.clone()),
                ("image/png", b),
                ("image/jpeg", c.clone()),
            ],
            "refuse_original",
        ),
    )?;
    let replaced = support::png_rgb(321, 240)?;
    let mut second_batch = batch(
        vec![
            ("image/jpeg", a),
            ("image/png", replaced),
            ("image/jpeg", c),
        ],
        "refuse_original",
    );
    second_batch.workers = 1;
    let second = run::run(helper(), &scratch("keys-2"), &second_batch)?;
    let (one, two) = (verify(&first)?, verify(&second)?);
    let [left, middle, right] = array(&one, "originals")? else {
        return Err("expected three originals before replacement".into());
    };
    let [same_left, replacement, same_right] = array(&two, "originals")? else {
        return Err("expected three originals after replacement".into());
    };
    assert_eq!(key(left)?, key(same_left)?);
    assert_ne!(key(middle)?, key(replacement)?);
    assert_eq!(key(right)?, key(same_right)?);
    assert_eq!(left, same_left);
    // Unchanged originals give the same bytes in another process with another
    // number of workers.
    for id in [
        "variant/0/160",
        "variant/0/320",
        "variant/0/480",
        "variant/2/160",
    ] {
        assert_eq!(
            first.outputs.get(id).ok_or(id)?,
            second.outputs.get(id).ok_or(id)?,
            "{id}"
        );
    }
    Ok(())
}
