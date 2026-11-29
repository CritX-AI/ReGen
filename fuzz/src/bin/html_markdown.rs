// SPDX-License-Identifier: Apache-2.0
#![no_main]
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::html_conversion::Reader;
use regen_render::html::conversion::READER;
regen_fuzz::target!(|bytes: &[u8]| {
    let limits = Limits::bounded();
    if let Ok(marks) = READER.marks(bytes, &limits, &NeverCancel) {
        for mark in marks.values {
            assert!(mark.span.is_none_or(|span| bytes.get(span).is_some()));
        }
    }
    if let Ok(md) = READER.markdown(bytes, &limits, &NeverCancel) {
        let rendered = regen_formats::render_markdown(
            regen_formats::Profile::CommonMark,
            &md,
            &limits,
            &NeverCancel,
        )
        .expect("accepted Markdown renders");
        assert_eq!(
            READER
                .markdown(&rendered, &limits, &NeverCancel)
                .expect("rendered candidate converts"),
            md
        );
    }
});
