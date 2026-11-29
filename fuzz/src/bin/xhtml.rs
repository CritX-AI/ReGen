// SPDX-License-Identifier: Apache-2.0
#![no_main]
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::xml::{Document, Grammar, profile};
regen_fuzz::target!(|input: &[u8]| {
    let limits = Limits::bounded();
    if let Ok(bytes) =
        profile::serialize(input, Grammar::Xhtml, Grammar::Xhtml, &limits, &NeverCancel)
    {
        let again = profile::serialize(
            &bytes,
            Grammar::Xhtml,
            Grammar::Xhtml,
            &limits,
            &NeverCancel,
        );
        assert_eq!(again.as_deref().ok(), Some(bytes.as_slice()));
        let xml =
            profile::serialize(input, Grammar::Xhtml, Grammar::Xml, &limits, &NeverCancel).unwrap();
        let doc = Document::with_grammar(&xml, &limits, &NeverCancel, Grammar::Xml).unwrap();
        assert_eq!(doc.element(doc.root()).local, "html");
    }
});
