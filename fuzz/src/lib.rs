// SPDX-License-Identifier: Apache-2.0
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::{Context, Profile};

// libFuzzer owns a readable buffer for the duration of each call. Linking its
// installed compiler runtime keeps the harness out of the shipped crate graph.
#[macro_export]
macro_rules! target {
    ($body:expr) => {
        #[unsafe(no_mangle)]
        unsafe extern "C" fn LLVMFuzzerTestOneInput(data: *const u8, size: usize) -> i32 {
            // SAFETY: buffer and lifetime are guaranteed by the libFuzzer ABI.
            let bytes = unsafe { std::slice::from_raw_parts(data, size) };
            ($body)(bytes);
            0
        }
    };
}

pub fn document(profile: Profile, bytes: &[u8]) {
    let context = Context {
        needs_configuration: Some(include_bytes!(
            "../../examples/transformations/inputs/requirements/ubproject.toml"
        )),
        ..Context::default()
    };
    let limits = Limits::bounded();
    // Every claimed source range must belong to this input, including ranges
    // emitted before a refusal. JSON normalization must also be idempotent.
    let _ = regen_formats::source_units_in(
        profile,
        bytes,
        &context,
        "input",
        &limits,
        &NeverCancel,
        |unit| {
            if let Some(span) = unit.span {
                assert!(span.start <= span.end && span.end <= bytes.len() as u64);
            }
            Ok(())
        },
    );
    if profile == Profile::Json {
        let normalize =
            |input: &[u8]| regen_formats::serialize(profile, input, &limits, &NeverCancel, true);
        if let Ok(output) = normalize(bytes) {
            assert_eq!(normalize(&output).unwrap(), output);
        }
    }
}

pub fn mapped(mapping: &[u8], report: &[u8]) {
    use regen_formats::report_map::{MapLimits, apply};
    let limits = MapLimits::default();
    if let Ok(result) = apply(mapping, report, &limits, &NeverCancel) {
        assert!(result.rows.len() <= limits.rows);
        for row in result.rows {
            assert!(report.get(row.bytes).is_some());
            for field in row
                .fields
                .values()
                .chain(row.locations.iter().flat_map(|l| l.values()))
            {
                assert!(report.get(field.bytes.clone()).is_some());
            }
        }
    }
}

pub fn sql_dump(engine: regen_db::dump::Engine, input: &[u8]) {
    let budget = regen_db::Budget::new(regen_db::Limits::default(), &NeverCancel).unwrap();
    if let Ok(result) = regen_db::dump::read(engine, input, Default::default(), &budget) {
        for span in result.spans.values().flatten().flatten() {
            assert!(input.get(span.clone()).is_some());
        }
        let sql = regen_db::dump::write(engine, &result.snapshot, &budget).unwrap();
        let again =
            regen_db::dump::read(engine, sql.as_bytes(), Default::default(), &budget).unwrap();
        assert!(again.omitted.is_empty());
        assert_eq!(result.snapshot.schema.value, again.snapshot.schema.value);
        assert_eq!(result.snapshot.rows, again.snapshot.rows);
    }
}
