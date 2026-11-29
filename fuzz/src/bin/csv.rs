// SPDX-License-Identifier: Apache-2.0
#![no_main]
use regen_core::{
    NeverCancel,
    contracts::{Disposition, Limits},
};
use regen_formats::csv::{Document, from_jsonl};

regen_fuzz::target!(|bytes: &[u8]| {
    let limits = Limits::bounded();
    let doc = match Document::parse(bytes, &limits, &NeverCancel) {
        Ok(doc) => doc,
        Err(error) => {
            if let Some(offset) = error.offset {
                assert!(offset <= bytes.len() as u64);
            } else {
                assert_eq!(error.disposition, Disposition::LimitExceeded);
            }
            return;
        }
    };
    let normal = doc.serialize(true, &limits, &NeverCancel).unwrap();
    let again = Document::parse(&normal, &limits, &NeverCancel).unwrap();
    assert_eq!(
        again.serialize(true, &limits, &NeverCancel).unwrap(),
        normal
    );
    match doc.to_json(true, true, &limits, &NeverCancel) {
        Ok(lines) => match from_jsonl(&lines, true, &limits, &NeverCancel) {
            Ok(back) => assert_eq!(back, normal),
            Err(error) => assert_eq!(error.disposition, Disposition::LimitExceeded),
        },
        Err(error) if error.code == "csv_header_only" => assert_eq!(error.offset, Some(0)),
        Err(error) => assert_eq!(error.disposition, Disposition::LimitExceeded),
    }
});
