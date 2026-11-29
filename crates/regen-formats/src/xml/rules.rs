// SPDX-License-Identifier: Apache-2.0
use crate::{
    Profile,
    rules::{Adapter, Effect, HeldBy, RoundTrip, Rule, SPELLING},
};

const fn mapping(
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
const fn refusal(code: &'static str) -> Rule {
    Rule {
        universe: "syntax",
        source: None,
        when: "",
        effect: Effect::Refused { code },
    }
}
const D: &[&str] = &[];
const E: &[&str] = &["xml", "element"];
const N: &[&str] = &["xml", "name"];
const NS: &[&str] = &["xml", "namespace"];
const A: &[&str] = &["xml", "attribute"];
const T: &[&str] = &["xml", "text"];
const AV: &[&str] = &["xml", "attribute-value"];
const JS: &[&str] = &["json", "string"];
const JO: &[&str] = &["json", "object"];
const fn spelling(source: &'static [&'static str], when: &'static str) -> Rule {
    Rule {
        universe: "syntax",
        source: Some(source),
        when,
        effect: Effect::Excluded,
    }
}
const C: &[&str] = &["xml", "comment"];
const PI: &[&str] = &["xml", "instruction"];
const TARGET: &[&str] = &["xml", "instruction-target"];
const DT: &[&str] = &["xml", "doctype"];
const DECL: &[&str] = &["xml", "namespace-declaration"];
const fn exclude(source: Option<&'static [&'static str]>, when: &'static str) -> Rule {
    Rule {
        universe: "typed_values",
        source,
        when,
        effect: Effect::Excluded,
    }
}
pub(super) const REDUNDANT: &str = "redundant namespace declaration";
pub(super) const WRAPPER: &str = "exchange object wrapper";
pub(super) const OMITTED: &str = "omitted or coalesced child data";
macro_rules! xml_rules {
    ($elem:expr,$name:expr,$ns:expr,$attr:expr,$text:expr,$value:expr $(,$other:expr)*) => { &[
        mapping(D,D,""),mapping(E,$elem,""),mapping(N,$name,""),mapping(NS,$ns,""),
        mapping(A,$attr,""),mapping(T,$text,""),mapping(AV,$value,""),
        spelling(&["xml","bom"],"byte order mark"),spelling(&["xml","declaration"],"XML declaration"),
        $($other,)* SPELLING[0],SPELLING[1],SPELLING[2],
        refusal("utf8"),refusal("xml_encoding"),refusal("xml_version"),refusal("xml_syntax"),
        refusal("xml_character"),refusal("xml_namespace"),refusal("xml_entity"),
        refusal("xml_internal_subset"),refusal("limit_exceeded"),
    ] };
}
macro_rules! normal {
    ($($extra:expr),*) => { xml_rules!(E, N, NS, A, T, AV,
        mapping(DT, DT, ""), mapping(DECL, DECL, "namespace binding"),
        exclude(Some(C), "comment"), exclude(Some(PI), "processing instruction"),
        exclude(Some(TARGET), "instruction target"), exclude(Some(DECL), REDUNDANT) $(,$extra)*) };
}
const XML: &[Rule] = normal!();
const FORWARD: &[Rule] = xml_rules!(
    JO,
    JS,
    JS,
    JO,
    JS,
    JS,
    mapping(C, JS, ""),
    mapping(PI, JS, ""),
    mapping(TARGET, JS, ""),
    mapping(DT, JS, ""),
    mapping(DECL, JO, "")
);
const INVERSE: &[Rule] = &[
    mapping(D, D, ""),
    mapping(JO, E, "element"),
    mapping(JS, N, "name"),
    mapping(JS, NS, "namespace"),
    mapping(JO, A, "attribute"),
    mapping(JS, T, "character data"),
    mapping(JS, AV, "attribute value"),
    mapping(JS, DT, "document type"),
    mapping(JO, DECL, "namespace binding"),
    exclude(Some(JO), WRAPPER),
    exclude(Some(&["json", "array"]), "exchange array"),
    exclude(Some(&["json", "string-key"]), "exchange member name"),
    exclude(Some(JS), OMITTED),
    exclude(None, REDUNDANT),
    SPELLING[0],
    SPELLING[1],
    SPELLING[2],
    refusal("xml_tree"),
    refusal("utf8"),
    refusal("bom"),
    refusal("json_syntax"),
    refusal("duplicate_key"),
    refusal("limit_exceeded"),
];
const HELD: &[HeldBy] = &[HeldBy {
    test: "tree_roundtrip",
    file: "crates/regen-formats/tests/xml_profiles.rs",
    corpus: "examples/transformations/inputs/note.xml",
}];
const fn table(
    id: &'static str,
    source: Profile,
    target: Profile,
    rules: &'static [Rule],
    round_trip: Option<RoundTrip>,
) -> Adapter {
    Adapter {
        id,
        source,
        target,
        rules,
        round_trip,
        held_by: if matches!(source, Profile::Xhtml) || matches!(target, Profile::Xhtml) {
            &[HeldBy {
                test: "named_occurrences_retain_their_spelling",
                file: "crates/regen-formats/tests/xml_profiles.rs",
                corpus: "authored XHTML with named references in text and attributes",
            }]
        } else {
            HELD
        },
    }
}
const fn trip(inverse: &'static str, otherwise: &'static str, except: &'static str) -> RoundTrip {
    RoundTrip {
        inverse,
        preformatted: "bytes",
        otherwise,
        except,
    }
}
pub const NORMAL: Adapter = table("same-profile", Profile::Xml, Profile::Xml, XML, None);
pub const TO_JSON: Adapter = table(
    "xml-to-json-checked",
    Profile::Xml,
    Profile::Json,
    FORWARD,
    Some(trip("json-to-xml-checked", "xml-values", "")),
);
pub const FROM_JSON: Adapter = table(
    "json-to-xml-checked",
    Profile::Json,
    Profile::Xml,
    INVERSE,
    Some(trip(
        "xml-to-json-checked",
        "json-values",
        "Sort attrs/xmlns; omit redundant xmlns, PIs, comments, empty text; merge text; unordered keys.",
    )),
);
#[cfg(feature = "xhtml")]
pub const XHTML_NORMAL: Adapter =
    table("same-profile", Profile::Xhtml, Profile::Xhtml, XHTML, None);
#[cfg(feature = "xhtml")]
const XHTML: &[Rule] = normal!(refusal("xhtml_root"));
#[cfg(feature = "xhtml")]
pub const TO_XML: Adapter = table(
    "xhtml-to-xml-checked",
    Profile::Xhtml,
    Profile::Xml,
    normal!(
        spelling(&["xhtml", "named-entity"], "named entity spelling"),
        refusal("xhtml_root")
    ),
    Some(trip(
        "xml-to-xhtml-checked",
        "xhtml-values",
        "Named entity spellings become numeric references.",
    )),
);
#[cfg(feature = "xhtml")]
pub const TO_XHTML: Adapter = table(
    "xml-to-xhtml-checked",
    Profile::Xml,
    Profile::Xhtml,
    XHTML,
    Some(trip("xhtml-to-xml-checked", "xml-values", "")),
);
