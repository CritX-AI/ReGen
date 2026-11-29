// SPDX-License-Identifier: Apache-2.0
#![cfg(all(feature = "tera", feature = "html"))]

use regen_core::{NeverCancel, contracts::Limits};
use regen_render::template::{self, AttributePolicy, OutputContext, Policy, Resource};
use std::collections::BTreeMap;

#[test]
fn tera_upstream_rendering_pairs_through_first_party_api() {
    // Reuse the already retained upstream tests and MIT notice, not a second
    // fixture copy. These selected Rust tuple strings are also valid JSON strings.
    let upstream = include_str!("../../../vendor/regen-render/tera/src/renderer/tests/basic.rs");
    let manifest: serde_json::Value =
        serde_json::from_str(include_str!("upstream/tera-selection.json")).unwrap();
    let cases = manifest["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 32);
    let lines: Vec<_> = upstream.lines().collect();
    for case in cases {
        let line = case["line"].as_u64().unwrap() as usize;
        let tuple = lines[line - 1]
            .trim()
            .strip_prefix('(')
            .unwrap()
            .strip_suffix("),")
            .unwrap();
        let pair: [String; 2] = serde_json::from_str(&format!("[{tuple}]")).unwrap();
        let html = case["profile"] == "html_text";
        let policy = Policy {
            context: if html {
                OutputContext::HtmlText
            } else {
                OutputContext::PlainText
            },
            trusted_safe: false,
            environment: BTreeMap::new(),
            attributes: AttributePolicy::Deny,
        };
        let data: &[u8] = if html {
            br#"{"name":"john","malicious":"<html>","numbers":[1,2,3]}"#
        } else {
            b"{}"
        };
        let result = template::render(
            &[Resource {
                name: "hello.html",
                artifact: "tera-upstream-original",
                bytes: pair[0].as_bytes(),
            }],
            "hello.html",
            template::ContextInput {
                bytes: data,
                artifact: "tera-upstream-context",
            },
            &policy,
            None,
            &Limits::bounded(),
            &NeverCancel,
        )
        .unwrap_or_else(|error| panic!("upstream basic.rs:{line}: {error:?}"));
        assert_eq!(
            result.bytes,
            pair[1].as_bytes(),
            "upstream basic.rs:{line}: {}",
            pair[0]
        );
        assert!(
            !result.observations.is_empty(),
            "actual native renderer observations at line {line}"
        );
        assert!(!result.static_branches_are_runtime_coverage);
    }
}
