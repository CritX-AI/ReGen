// SPDX-License-Identifier: Apache-2.0
//! Only the body leaves paired by the two readers have a cross-profile value
//! relation. In particular neither document root is an element of the other.
use crate::{
    Profile,
    rules::{Adapter, Effect, HeldBy, RoundTrip, Rule, SPELLING},
};

const HELD: &[HeldBy] = &[
    HeldBy {
        test: "body_values_have_only_their_own_counterparts",
        file: "crates/regen-cli/tests/measure.rs",
        corpus: "sibling elements, layout whitespace, text and attributes",
    },
    HeldBy {
        test: "unsupported_body_material_is_not_discarded",
        file: "crates/regen-cli/tests/html_xhtml.rs",
        corpus: "recovery, foreign content and document metadata",
    },
];

const fn mapped(
    source: &'static [&'static str],
    target: &'static [&'static str],
    when: &'static str,
) -> Rule {
    Rule {
        universe: "typed_values",
        source: Some(source),
        when,
        effect: Effect::Mapped { target },
    }
}

const fn refused(code: &'static str, when: &'static str) -> Rule {
    Rule {
        universe: "syntax",
        source: None,
        when,
        effect: Effect::Refused { code },
    }
}

macro_rules! names {
    ($($kind:literal),+) => {
        pub(crate) const FROM_HTML: Adapter = Adapter {
            id: "html-to-xhtml-checked", source: Profile::Html, target: Profile::Xhtml, held_by: HELD,
            rules: &[
                $(mapped(&["html", $kind], &["xml", "name"], "body element name"),)+
                mapped(&["html", "decoded-text"], &["xml", "text"], "including body whitespace"),
                mapped(&["html", "attribute"], &["xml", "attribute-value"], "by element and attribute name"),
                refused("html_xhtml_structure", "recovery or implicit structure"),
                refused("html_xhtml_character", "not an XML character"),
                COMMON[0], COMMON[1], COMMON[2], COMMON[3], COMMON[4], COMMON[5],
                SPELLING[0], SPELLING[1], SPELLING[2],
            ],
            round_trip: Some(RoundTrip {
                inverse: "xhtml-to-html-checked", preformatted: "document-values", otherwise: "document-values",
                except: "HTML has no native preformatter. Compare the parsed fragment, including whitespace, not tag, attribute or entity spelling.",
            }),
        };
        pub(crate) const TO_HTML: Adapter = Adapter {
            id: "xhtml-to-html-checked", source: Profile::Xhtml, target: Profile::Html, held_by: HELD,
            rules: &[
                $(mapped(&["xml", "name"], &["html", $kind], concat!("body element: ", $kind)),)+
                mapped(&["xml", "text"], &["html", "decoded-text"], "including body whitespace"),
                mapped(&["xml", "attribute-value"], &["html", "attribute"], "by element and attribute name"),
                refused("html_xhtml_envelope", "nonportable document material"),
                refused("html_xhtml_void", "content in br, hr or img"),
                refused("xhtml_root", "not an XHTML document"),
                refused("xml_syntax", "malformed XML"), refused("xml_character", "invalid XML character"),
                refused("xml_namespace", "invalid namespace binding"), refused("xml_entity", "unknown entity"),
                refused("xml_version", "not XML 1.0"), refused("xml_encoding", "not UTF-8"),
                refused("xml_internal_subset", "internal DTD subset"),
                COMMON[0], COMMON[1], COMMON[2], COMMON[3], COMMON[4], COMMON[5],
                SPELLING[0], SPELLING[1], SPELLING[2],
            ],
            // An empty head and surrounding layout need not come back.
            round_trip: None,
        };
    };
}

const COMMON: [Rule; 6] = [
    refused("html_xhtml_node", "foreign or non-body material"),
    refused("html_xhtml_element", "unsupported body element"),
    refused("html_xhtml_attribute", "unsupported attribute or URL"),
    refused("html_xhtml_relation", "body differs on read-back"),
    refused("utf8", "malformed UTF-8"),
    refused("limit_exceeded", "selected capacity exceeded"),
];

names!(
    "heading",
    "p",
    "blockquote",
    "pre",
    "list",
    "li",
    "em",
    "strong",
    "a",
    "img",
    "code",
    "br",
    "hr",
    "table",
    "div",
    "span",
    "other"
);
