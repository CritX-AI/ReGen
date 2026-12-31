// SPDX-License-Identifier: Apache-2.0
#![no_main]
use regen_core::{
    Error, NeverCancel, Result,
    contracts::{Disposition, Limits},
};
use regen_formats::{
    Context, Profile,
    Profile::{Csv, Json, Tsv},
    convert_plain,
    csv::{Document, Reader},
    measure::laws::values_equal,
};

fn refusal(e: &Error) -> (Disposition, &'static str, Option<u64>) {
    (e.disposition, e.code, e.offset)
}

fn exercise(bytes: &[u8], limits: &Limits) -> Result<()> {
    let parse = || Document::parse_as(Tsv, bytes, limits, &NeverCancel);
    let doc = match parse() {
        Ok(doc) => doc,
        Err(e) => {
            assert!(matches!(
                e.disposition,
                Disposition::InvalidInput | Disposition::LimitExceeded
            ));
            assert!(
                e.offset
                    .map_or(e.disposition == Disposition::LimitExceeded, |p| p
                        <= bytes.len() as u64)
            );
            assert_eq!(parse().err().as_ref().map(refusal), Some(refusal(&e)));
            return Ok(());
        }
    };
    let normal = doc.serialize(true, limits, &NeverCancel)?;
    assert!(values_equal(Tsv, bytes, &normal, limits, &NeverCancel)?);
    let again = Document::parse_as(Tsv, &normal, limits, &NeverCancel)?;
    assert_eq!(again.serialize(true, limits, &NeverCancel)?, normal);

    let convert = |mode, source: Profile, target, input: &[u8]| {
        convert_plain(
            mode,
            source,
            target,
            input,
            &Context::default(),
            limits,
            &NeverCancel,
            true,
        )
    };
    let csv = convert("tsv-to-csv-checked", Tsv, Csv, bytes)?;
    assert_eq!(convert("csv-to-tsv-checked", Csv, Tsv, &csv)?, normal);

    // Repeated member names can exceed the JSON budget even for a small table.
    let json = || doc.to_json(false, true, limits, &NeverCancel);
    match json() {
        Ok(array) => {
            assert_eq!(again.to_json(false, true, limits, &NeverCancel)?, array);
            assert_eq!(convert("json-to-tsv-checked", Json, Tsv, &array)?, normal);
        }
        Err(e) => {
            assert_eq!(json().err().as_ref().map(refusal), Some(refusal(&e)));
            if e.code == "csv_header_only" {
                assert_eq!(e.offset, Some(0));
                assert!(
                    Reader::for_profile(Tsv, bytes, limits, &NeverCancel)?
                        .next_record()?
                        .is_none()
                );
            } else {
                assert_eq!(e.disposition, Disposition::LimitExceeded);
            }
        }
    }
    Ok(())
}

regen_fuzz::target!(|bytes: &[u8]| {
    let limits = Limits {
        units: 32_768,
        output_bytes: 8 << 20,
        memory_bytes: 64 << 20,
        ..Limits::bounded()
    };
    let result = exercise(bytes, &limits);
    assert!(result.is_ok(), "{result:?}");
});
