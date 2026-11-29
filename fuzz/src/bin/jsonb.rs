// SPDX-License-Identifier: Apache-2.0
#![no_main]
use regen_core::NeverCancel;
use regen_db::{Budget, Limits, PG, codec, json, views};
regen_fuzz::target!(|input: &[u8]| {
    let budget = Budget::new(Limits::default(), &NeverCancel).unwrap();
    let table = json::parse(br#"{"id":"items","columns":[{"name":"value","ordinal":0,"nullable":true,"native_type":{"engine":"postgresql","namespace":"pg_catalog","name":"jsonb"}}]}"#, &budget, false).unwrap();
    let mut rest = input;
    let decoded = codec::decode_borrowed_table(
        &mut std::io::Cursor::new(input),
        &table,
        PG,
        &budget,
        |row| {
            let (encoded, _) = views::row(row, &table, PG, &budget)?;
            rest = rest
                .strip_prefix(encoded.as_slice())
                .expect("canonical row round trip");
            Ok(())
        },
    );
    if decoded.is_ok() {
        assert!(rest.is_empty());
    }
});
