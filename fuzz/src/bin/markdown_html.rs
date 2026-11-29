// SPDX-License-Identifier: Apache-2.0
#![no_main]
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::html_conversion::{Reader, markdown_marks};
use regen_render::html::conversion::READER;
regen_fuzz::target!(|bytes: &[u8]| {
    let limits = Limits::bounded();
    let Ok(input) = markdown_marks(&READER, bytes, &limits, &NeverCancel) else {
        return;
    };
    let html = READER
        .render(bytes, &limits, &NeverCancel)
        .expect("inventoried rendering");
    let marks = READER
        .marks(&html, &limits, &NeverCancel)
        .expect("inventoried HTML");
    let output: std::collections::BTreeMap<_, _> = marks
        .values
        .into_iter()
        .map(|mark| (mark.address, mark.span))
        .collect();
    for mark in input.values {
        assert!(
            mark.span
                .as_ref()
                .is_none_or(|span| bytes.get(span.clone()).is_some())
        );
        if matches!(mark.kind, "html" | "inline-html")
            && let Some(Some(target)) = output.get(&mark.address)
        {
            assert_eq!(
                mark.span
                    .and_then(|span| bytes.get(span))
                    .expect("literal source"),
                html.get(target.clone()).expect("literal output")
            );
        }
    }
});
