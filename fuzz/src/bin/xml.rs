// SPDX-License-Identifier: Apache-2.0
#![no_main]
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::xml::{Document, Grammar, profile, tree};
regen_fuzz::target!(|input: &[u8]| {
    let limits = Limits::bounded();
    let normal =
        |bytes: &[u8]| profile::serialize(bytes, Grammar::Xml, Grammar::Xml, &limits, &NeverCancel);
    if let Ok(doc) = Document::with_grammar(input, &limits, &NeverCancel, Grammar::Xml) {
        for i in 0..doc.elements() {
            let element = doc.element(i);
            assert!(input.get(element.span.clone()).is_some());
            assert!(element.span.start <= element.tag.start && element.tag.end <= element.span.end);
        }
        let bytes = normal(input).unwrap();
        Document::with_grammar(&bytes, &limits, &NeverCancel, Grammar::Xml).unwrap();
        assert_eq!(normal(&bytes).unwrap(), bytes);
        if let Ok(json) = tree::to_json(input, &limits, &NeverCancel) {
            assert_eq!(
                tree::from_json(&json, &limits, &NeverCancel).unwrap(),
                bytes
            );
        }
    }
});
