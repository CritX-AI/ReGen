// SPDX-License-Identifier: Apache-2.0
//! The ReqIF profile: what it reads and refuses, its canonical spelling, its JSON pair, and the rule
//! tables held to the conversions' behaviour.
//!
//! Evidence boundary. Every fixture is written for ReGen (`examples/transformations/inputs/requirements`),
//! and the expectations beside three of them are authored: `lock.reqif.json` and `lock.reqif.elements.json`
//! by the design, `minimal.json`, `values.json` and the two `*.canonical.reqif` for these tests, none by
//! running the reader or the writer. The laws below compare this module's reader with this module's
//! writer, so a mistake both share passes them. Nothing here validates against the schema with another
//! engine or reads a file of another tool: those are `tests/upstream_reqif.rs` and the reference run.
#![cfg(feature = "reqif")]
mod common;
#[path = "common/engine.rs"]
mod engine;
use regen_core::{
    NeverCancel,
    contracts::{Disposition, Limits, Universe},
};
use regen_formats::reqif::{self, Reqif};
use regen_formats::requirements::{
    self,
    tree::{At, Tree},
    view::{Content, Format, Title, Value as Held, View},
};
use regen_formats::rules::{Adapter, Effect, Table, TableEffect};
use regen_formats::{Context, Profile};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn inputs() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/transformations/inputs/requirements")
}
fn file(name: &str) -> Vec<u8> {
    std::fs::read(inputs().join(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
}
fn text(name: &str) -> String {
    String::from_utf8(file(name)).unwrap()
}
/// The documents the profile reads: the design's example and the fixtures of this package.
const CORPUS: [&str; 5] = [
    "lock.reqif",
    "reqif/minimal.reqif",
    "reqif/values.reqif",
    "reqif/full.reqif",
    "reqif/accepted.reqif",
];
/// A run that binds no resource.
fn none() -> Context<'static> {
    Context::default()
}
fn limits() -> Limits {
    Limits::bounded()
}
fn view(bytes: &[u8]) -> regen_core::Result<View> {
    Reqif::to_view(bytes, &none(), &limits(), &NeverCancel)
}
fn normal(bytes: &[u8]) -> regen_core::Result<Vec<u8>> {
    Reqif::serialize(bytes, &none(), &limits(), &NeverCancel)
}
fn to_json(bytes: &[u8]) -> regen_core::Result<Vec<u8>> {
    reqif::to_json_checked(bytes, &none(), &limits(), &NeverCancel)
}
fn from_json(bytes: &[u8]) -> regen_core::Result<Vec<u8>> {
    reqif::from_json_checked(bytes, &none(), &limits(), &NeverCancel)
}
fn tree(bytes: &[u8]) -> Tree {
    requirements::tree(Profile::Reqif, bytes, &none(), &limits(), &NeverCancel).unwrap()
}
fn string(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap()
}
fn equal(left: &[u8], right: &[u8]) -> bool {
    Reqif::compare(
        left,
        right,
        &none(),
        &common::policy(),
        &limits(),
        &NeverCancel,
    )
    .unwrap()
}

/// One typed value as measurement addresses it: address and role, then kind and the value of a leaf.
type Elements = Vec<((String, &'static str), (String, Option<String>))>;
fn elements(tree: &Tree) -> Elements {
    // In the order of the tree: a parent, then its children as they were added. The nodes themselves stand in the
    // order they were found, which for links is the document's.
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); tree.nodes.len()];
    for (index, node) in tree.nodes.iter().enumerate() {
        if let Some(parent) = node.parent {
            children[parent].push(index);
        }
    }
    let (mut found, mut pending) = (Vec::new(), vec![0]);
    while let Some(index) = pending.pop() {
        let node = &tree.nodes[index];
        let role = if matches!(node.at, At::Name(_)) {
            "name"
        } else {
            "value"
        };
        let value = node
            .text
            .clone()
            .or_else(|| node.boolean.map(|flag| flag.to_string()));
        found.push(((tree.address(index), role), (node.kind.to_owned(), value)));
        pending.extend(children[index].iter().rev());
    }
    found
}
/// The typed values of a JSON document, addressed the same way; a number is its lexeme.
fn json_elements(bytes: &[u8]) -> Elements {
    use regen_formats::json::{Document, Kind, Node};
    fn walk(value: &Node<'_>, address: &str, out: &mut Elements) {
        let (kind, leaf) = match &value.kind {
            Kind::Object(_) => ("json/object", None),
            Kind::Array(_) => ("json/array", None),
            Kind::String(text) => ("json/string", Some(text.to_string())),
            Kind::Number(lexeme) => ("json/number", Some((*lexeme).to_owned())),
            Kind::Bool(flag) => ("json/boolean", Some(flag.to_string())),
            Kind::Null => ("json/null", Some("null".to_owned())),
        };
        out.push(((address.to_owned(), "value"), (kind.to_owned(), leaf)));
        match &value.kind {
            Kind::Object(members) => {
                for member in members {
                    let address = format!(
                        "{address}/{}",
                        member.key.replace('~', "~0").replace('/', "~1")
                    );
                    out.push((
                        (address.clone(), "name"),
                        ("json/string-key".to_owned(), Some(member.key.to_string())),
                    ));
                    walk(&member.value, &address, out);
                }
            }
            Kind::Array(values) => {
                for (ordinal, member) in values.iter().enumerate() {
                    walk(member, &format!("{address}/{ordinal}"), out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(
        Document::parse(bytes, &limits()).unwrap().root(),
        "",
        &mut out,
    );
    out
}
fn located(elements: &Elements) -> BTreeMap<&(String, &'static str), &(String, Option<String>)> {
    elements.iter().map(|(place, held)| (place, held)).collect()
}
/// The links of a view as the triples that identify them.
fn links(view: &View) -> BTreeSet<(String, String, String)> {
    view.links
        .iter()
        .map(|link| {
            (
                link.kind.value.clone(),
                link.source.value.clone(),
                link.target.value.clone(),
            )
        })
        .collect()
}
fn keys(view: &View) -> Vec<&str> {
    view.items
        .iter()
        .map(|item| item.id.value.as_str())
        .collect()
}

#[test]
fn the_design_example_reads_as_the_design_wrote_it() {
    let source = file("lock.reqif");
    // The JSON the design wrote by hand for this file, byte for byte.
    assert_eq!(
        string(to_json(&source).unwrap()),
        text("lock.reqif.json").trim_end()
    );
    // And its element list: every typed value at its address, with its kind and value, in order.
    let listed: Value = serde_json::from_slice(&file("lock.reqif.elements.json")).unwrap();
    let listed: Vec<(String, String, String, Option<String>)> = listed["elements"]
        .as_array()
        .unwrap()
        .iter()
        .skip(1)
        .map(|element| {
            (
                element["address"].as_str().unwrap().to_owned(),
                element["role"].as_str().unwrap().to_owned(),
                element["kind"].as_str().unwrap().to_owned(),
                element
                    .get("value")
                    .map(|value| value.as_str().unwrap().to_owned()),
            )
        })
        .collect();
    let read: Vec<(String, String, String, Option<String>)> = elements(&tree(&source))
        .into_iter()
        .map(|((address, role), (kind, value))| (address, role.to_owned(), kind, value))
        .collect();
    assert_eq!(read.len(), 351);
    assert_eq!(read, listed);
}

#[test]
fn authored_expectations_hold() {
    for (name, json, canonical) in [
        (
            "reqif/minimal.reqif",
            "reqif/minimal.json",
            "reqif/minimal.canonical.reqif",
        ),
        (
            "reqif/values.reqif",
            "reqif/values.json",
            "reqif/values.canonical.reqif",
        ),
    ] {
        let source = file(name);
        assert_eq!(
            string(to_json(&source).unwrap()),
            text(json).trim_end(),
            "{name}: the view as JSON"
        );
        assert_eq!(
            string(normal(&source).unwrap()),
            text(canonical),
            "{name}: the canonical spelling"
        );
        // The authored JSON is written as the authored canonical document, and that document reads as the authored JSON.
        assert_eq!(
            string(from_json(&file(json)).unwrap()),
            text(canonical),
            "{name}: from the authored JSON"
        );
        assert_eq!(
            string(to_json(&file(canonical)).unwrap()),
            text(json).trim_end(),
            "{name}: from the authored canonical document"
        );
    }
    // A view with XHTML attributes and a tool extension, authored in both forms.
    assert_eq!(
        string(from_json(&file("reqif/rich.json")).unwrap()),
        text("reqif/rich.canonical.reqif")
    );
    assert_eq!(
        string(to_json(&file("reqif/rich.canonical.reqif")).unwrap()),
        text("reqif/rich.json").trim_end()
    );
    assert_eq!(
        string(normal(&file("reqif/rich.canonical.reqif")).unwrap()),
        text("reqif/rich.canonical.reqif")
    );
    // What the values fixture spells its own way reads as the same values: prefixes, quotes, attribute order, lexemes.
    let values = view(&file("reqif/values.reqif")).unwrap();
    let attribute = |name: &str| {
        &values.items[0]
            .attributes
            .iter()
            .find(|attribute| attribute.name.value == name)
            .unwrap()
            .value
    };
    assert!(matches!(attribute("safety"), Held::Boolean(flag) if flag.value));
    assert!(matches!(attribute("priority"), Held::Integer(lexeme) if lexeme.value == "7"));
    assert!(matches!(attribute("margin"), Held::Real(lexeme) if lexeme.value == "0.5"));
    assert!(
        matches!(attribute("due"), Held::Date(lexeme) if lexeme.value == "2026-12-24T18:30:00.5+01:00")
    );
    assert!(matches!(attribute("level"), Held::Enum(name) if name.value == "high"));
    assert!(
        matches!(attribute("levels"), Held::EnumSet(names) if names.iter().map(|name| name.value.as_str()).collect::<Vec<_>>() == ["high", "low"])
    );
    assert!(matches!(attribute("note"), Held::Plain(run) if run.value == "plain  note"));
    assert!(matches!(attribute("rationale"), Held::Text(nodes) if nodes.len() == 1));
    // A span is where the value stands in the file.
    let source = text("reqif/values.reqif");
    assert_eq!(&source[values.items[0].id.span.clone().unwrap()], "VAL-001");
    assert!(
        matches!(attribute("priority"), Held::Integer(lexeme) if &source[lexeme.span.clone().unwrap()] == "+007")
    );
}

#[test]
fn normalization_is_a_normal_form() {
    for name in CORPUS {
        let source = file(name);
        let written = normal(&source).unwrap();
        // Deterministic to the byte, and a fixed point: N(N(a)) = N(a).
        assert_eq!(normal(&source).unwrap(), written, "{name}: two runs");
        assert_eq!(normal(&written).unwrap(), written, "{name}: idempotent");
        // The writer from the view is the same function.
        assert_eq!(
            Reqif::from_view(&view(&source).unwrap(), &none(), &limits(), &NeverCancel).unwrap(),
            written,
            "{name}: from the view"
        );
        // Only spelling changed: equal under the value relation, and the same typed values at the same addresses.
        assert!(equal(&source, &written), "{name}: reqif-values");
        assert_eq!(
            elements(&tree(&source)),
            elements(&tree(&written)),
            "{name}: typed values"
        );
        // The canonical spelling as 5.6 states it.
        let written = string(written);
        assert!(written.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<REQ-IF xmlns=\"http://www.omg.org/spec/ReqIF/20110401/reqif.xsd\" xmlns:xhtml=\"http://www.w3.org/1999/xhtml\""), "{name}");
        assert!(
            written.ends_with("</REQ-IF>\n")
                && !written.contains('\r')
                && !written.contains('\t')
                && !written.contains("<![CDATA[")
                && !written.contains("<!--")
                && !written.contains("<?fixture"),
            "{name}"
        );
        // One element a line, two spaces a level: every line is indentation and one tag with what it holds. The fixture
        // with values over several lines (a comment, a pre) is left out: such a value keeps its line ends.
        for line in written.lines().filter(|_| name != "reqif/full.reqif") {
            let content = line.trim_start_matches(' ');
            assert!(
                (line.len() - content.len()) % 2 == 0
                    && content.starts_with('<')
                    && content.ends_with('>'),
                "{name}: {line:?}"
            );
        }
    }
    // The fixture that spells nothing canonically is rewritten; the one written canonically is left as it is.
    assert_ne!(
        normal(&file("reqif/full.reqif")).unwrap(),
        file("reqif/full.reqif")
    );
    assert_eq!(
        normal(&file("reqif/values.canonical.reqif")).unwrap(),
        file("reqif/values.canonical.reqif")
    );
}

#[test]
fn canonical_spelling_orders_what_the_document_leaves_open() {
    let written = string(normal(&file("reqif/full.reqif")).unwrap());
    let before = |first: &str, second: &str| {
        written.find(first).unwrap_or_else(|| panic!("{first}"))
            < written.find(second).unwrap_or_else(|| panic!("{second}"))
    };
    // Attributes: IDENTIFIER, LONG-NAME, DESC, LAST-CHANGE, then the rest by name.
    assert!(written.contains("<DATATYPE-DEFINITION-STRING IDENTIFIER=\"dt.s\" LONG-NAME=\"String\" DESC=\"Free text\" LAST-CHANGE=\"2026-11-11T10:00:00Z\" MAX-LENGTH=\"200\">"));
    assert!(written.contains("<DATATYPE-DEFINITION-REAL IDENTIFIER=\"dt.r\" LAST-CHANGE=\"2026-11-11T10:00:00Z\" ACCURACY=\"32\" MAX=\"1e3\" MIN=\"-1e3\"/>"));
    assert!(written.contains("<SPEC-HIERARCHY IDENTIFIER=\"n1.1\" DESC=\"first child\" LAST-CHANGE=\"2026-11-11T10:00:00Z\" IS-EDITABLE=\"true\" IS-TABLE-INTERNAL=\"false\">"));
    // The root: namespace declarations, then xml:lang and xsi:schemaLocation.
    assert!(written.contains("xmlns:xhtml=\"http://www.w3.org/1999/xhtml\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xml:lang=\"en-GB\" xsi:schemaLocation=\"http://www.omg.org/spec/ReqIF/20110401/reqif.xsd http://www.omg.org/spec/ReqIF/20110401/reqif.xsd\">"));
    // Children in the order of the schema, which for an enumeration definition lists the default first.
    assert!(
        before(
            "<SPEC-OBJECT IDENTIFIER=\"FULL-R01\"",
            "<ALTERNATIVE-ID IDENTIFIER=\"DOC-17/4\"/>"
        ) && before(
            "<ALTERNATIVE-ID IDENTIFIER=\"DOC-17/4\"/>",
            "<ATTRIBUTE-DEFINITION-STRING-REF>ad.r.foreign"
        )
    );
    let tags = &written[written.find("IDENTIFIER=\"ad.r.tags\"").unwrap()..];
    assert!(
        tags.find("<DEFAULT-VALUE>").unwrap() < tags.find("<ALTERNATIVE-ID>").unwrap()
            && tags.find("<ALTERNATIVE-ID>").unwrap() < tags.find("<TYPE>").unwrap()
    );
    // Spec types by class, in the order of the view; relations by type, then source, as each first occurs.
    assert!(
        before(
            "<SPEC-OBJECT-TYPE IDENTIFIER=\"ot.heading\"",
            "<SPEC-RELATION-TYPE IDENTIFIER=\"rt.satisfies\""
        ) && before(
            "<SPECIFICATION-TYPE IDENTIFIER=\"st.srs\"",
            "<RELATION-GROUP-TYPE IDENTIFIER=\"gt.trace\""
        )
    );
    let order: Vec<usize> = ["rel-1", "rel-3", "rel-4", "rel-2"]
        .iter()
        .map(|identifier| {
            written
                .find(&format!("<SPEC-RELATION IDENTIFIER=\"{identifier}\""))
                .unwrap()
        })
        .collect();
    assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{order:?}");
    // The title and the text stand where the type's definitions order them; the attributes keep the document's order.
    let second = &written[written
        .find("<SPEC-OBJECT IDENTIFIER=\"FULL-R02\"")
        .unwrap()
        ..written
            .find("<SPEC-OBJECT IDENTIFIER=\"FULL-H01\"")
            .unwrap()];
    let place = |identifier: &str| second.find(&format!(">{identifier}<")).unwrap();
    assert!(
        place("ad.r.name") < place("ad.r.text")
            && place("ad.r.text") < place("ad.r.status")
            && place("ad.r.status") < place("ad.r.chapter")
    );
    // XHTML inline, prefix xhtml, attributes by name, text exact; references replaced by the characters.
    assert!(
        written
            .contains("<THE-VALUE><xhtml:p>Café &lt;raw&gt; &amp; more end!</xhtml:p></THE-VALUE>")
    );
    assert!(written.contains("<xhtml:a href=\"https://example.invalid/spec#s1\" title=\"link\" type=\"text/html\">the source</xhtml:a>"));
    assert!(written.contains("<xhtml:object data=\"files/diagram.svg\" height=\"200\" type=\"image/svg+xml\" width=\"320\"><xhtml:object data=\"files/diagram.png\" type=\"image/png\">A diagram of the <xhtml:strong>controller</xhtml:strong>.</xhtml:object></xhtml:object>"));
    assert!(
        written.contains("<xhtml:pre>  keep\n    this   spacing</xhtml:pre>")
            && written.contains("<xhtml:td/>")
            && written.contains("<xhtml:br/>")
    );
    assert!(
        written.contains("THE-VALUE=\"Zoë&#x9;Q. &quot;ops&quot; &lt;dev&gt;&#xA;second line\"")
    );
    // A header value over two lines keeps its line end; the timestamp loses the white space around it.
    assert!(
        written.contains("<COMMENT>Line one\nline two</COMMENT>")
            && written.contains("<CREATION-TIME>2026-11-11T10:00:00.250+01:00</CREATION-TIME>")
            && written.contains("<TITLE>Full &lt;example&gt;</TITLE>")
    );
    // A wrapper without content is not written; an element without content is <X/>.
    assert!(!written.contains("<VALUES/>") && !written.contains("<CHILDREN/>") && !written.contains("<CHILDREN></CHILDREN>") && written.contains("<SPEC-RELATION-TYPE IDENTIFIER=\"rt.refines\" LONG-NAME=\"refines\" LAST-CHANGE=\"2026-11-11T10:00:00Z\"/>"));
    // A tool extension is one unit, carried with the bindings it needs and without the comment.
    assert!(written.contains("    <REQ-IF-TOOL-EXTENSION><ext:settings xmlns:ext=\"urn:example:tool\" xmlns:reqif-xhtml=\"http://www.w3.org/1999/xhtml\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" mode=\"a&amp;b\" ext:level=\"2\"><ext:flag/>kept  text</ext:settings><ext:empty xmlns:ext=\"urn:example:tool\" xmlns:reqif-xhtml=\"http://www.w3.org/1999/xhtml\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"/></REQ-IF-TOOL-EXTENSION>\n"));
    assert!(written.contains("<view xmlns=\"urn:example:view\" xmlns:ext=\"urn:example:tool\" xmlns:reqif-xhtml=\"http://www.w3.org/1999/xhtml\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" width=\"3\"><column xmlns:q=\"urn:example:q\" q:ref=\"q:id\">id</column></view>") && written.contains("    <REQ-IF-TOOL-EXTENSION/>\n"));
}

#[test]
fn round_trip_relations_hold_as_declared() {
    let forward = reqif::REQIF_TO_JSON.round_trip.unwrap();
    assert_eq!(
        (
            forward.inverse,
            forward.preformatted,
            forward.otherwise,
            forward.except
        ),
        ("json-to-reqif-checked", "bytes", "reqif-values", "")
    );
    let inverse = reqif::JSON_TO_REQIF.round_trip.unwrap();
    assert_eq!(
        (
            inverse.inverse,
            inverse.preformatted,
            inverse.otherwise,
            inverse.except
        ),
        (
            "reqif-to-json-checked",
            "bytes",
            "json-values",
            "fixed members return in the profile's order"
        )
    );
    let (mut respelled, mut preformatted) = (0, 0);
    for name in CORPUS {
        let source = file(name);
        let json = to_json(&source).unwrap();
        let back = from_json(&json).unwrap();
        // G(F(a)) holds the values of a, and is a itself where a is in canonical spelling.
        assert!(equal(&source, &back), "{name}: reqif-values");
        assert_eq!(
            back,
            normal(&source).unwrap(),
            "{name}: the reconstruction is the normal form"
        );
        respelled += usize::from(back != source);
        let canonical = normal(&source).unwrap();
        assert_eq!(
            from_json(&to_json(&canonical).unwrap()).unwrap(),
            canonical,
            "{name}: bytes for a preformatted input"
        );
        preformatted += 1;
        // The fixed point of the other direction: F(G(F(a))) = F(a), in bytes.
        assert_eq!(to_json(&back).unwrap(), json, "{name}: target restored");
        // Normalizing first changes no value: F(N(a)) = F(a).
        assert_eq!(
            to_json(&canonical).unwrap(),
            json,
            "{name}: the view of the normal form"
        );
    }
    assert!(
        respelled >= 4 && preformatted == CORPUS.len(),
        "the corpus holds inputs of both spellings"
    );
    // From the JSON side: an authored view in the JSON profile's spelling returns in bytes.
    for name in ["lock.reqif.json", "reqif/minimal.json", "reqif/values.json"] {
        let json = text(name);
        assert_eq!(
            string(to_json(&from_json(json.as_bytes()).unwrap()).unwrap()),
            json.trim_end(),
            "{name}"
        );
    }
    // The exception: fixed members in another order are read, and return in the profile's order.
    let json = text("reqif/values.json");
    let (residue, items) = json
        .trim_end()
        .strip_prefix('{')
        .unwrap()
        .strip_suffix('}')
        .unwrap()
        .split_once(",\"items\":")
        .unwrap();
    let reordered = format!("{{\"items\":{items},{residue}}}").replace(
        "{\"kind\":\"boolean\",\"last-change\":\"2026-11-11T10:00:00Z\",\"long-name\":\"Flag\"}",
        "{\"long-name\":\"Flag\",\"last-change\":\"2026-11-11T10:00:00Z\",\"kind\":\"boolean\"}",
    );
    assert!(
        reordered != json
            && reordered.starts_with("{\"items\":{\"VAL-001\"")
            && reordered.contains("{\"long-name\":\"Flag\"")
    );
    let written = from_json(reordered.as_bytes()).unwrap();
    assert_eq!(
        string(written.clone()),
        text("reqif/values.canonical.reqif")
    );
    assert_eq!(string(to_json(&written).unwrap()), json.trim_end());
}

#[test]
fn identifiers_links_and_absence() {
    // Identifiers verbatim: every item key of the source is the key of the output, character for character, in order.
    let expected: [(&str, &[&str]); 5] = [
        (
            "lock.reqif",
            &["LOCK-R01", "LOCK-R02", "test_lock_engages_within_200_ms"],
        ),
        ("reqif/minimal.reqif", &[]),
        ("reqif/values.reqif", &["VAL-001"]),
        (
            "reqif/full.reqif",
            &["FULL-R01", "FULL-R02", "FULL-H01", "FULL-R03"],
        ),
        ("reqif/accepted.reqif", &["A", "B"]),
    ];
    for (name, identifiers) in expected {
        let source = file(name);
        let read = view(&source).unwrap();
        assert_eq!(keys(&read), identifiers, "{name}");
        let json: Value = serde_json::from_slice(&to_json(&source).unwrap()).unwrap();
        // serde_json orders an object's members by name, so the order is taken from the view and the set from the JSON.
        assert_eq!(
            json.get("items")
                .and_then(Value::as_object)
                .map(|items| items.keys().map(String::as_str).collect::<BTreeSet<_>>())
                .unwrap_or_default(),
            identifiers.iter().copied().collect::<BTreeSet<_>>(),
            "{name}"
        );
        let returned = view(&from_json(&to_json(&source).unwrap()).unwrap()).unwrap();
        assert_eq!(keys(&returned), identifiers, "{name}: after the round trip");
        // The link law: the same set of (type, source, target) before and after.
        assert_eq!(links(&returned), links(&read), "{name}");
    }
    // Identifiers of the example projects, and what an NCName admits beyond ASCII, pass unchanged.
    let project = [
        "REQ-R01",
        "AUTO-SW-001",
        "RT-OS-004",
        "AMR-R09",
        "test_lock_engages_within_200_ms",
        "_x.y-z",
        "Ünïcode-1",
        "a·b",
    ];
    let objects: String = project.iter().map(|identifier| format!("<SPEC-OBJECT IDENTIFIER=\"{identifier}\" LAST-CHANGE=\"2026-11-11T10:00:00Z\"><TYPE><SPEC-OBJECT-TYPE-REF>ot</SPEC-OBJECT-TYPE-REF></TYPE></SPEC-OBJECT>")).collect();
    let source = text("reqif/accepted.reqif").replace(
        "      </SPEC-OBJECTS>",
        &format!("{objects}</SPEC-OBJECTS>"),
    );
    let read = view(source.as_bytes()).unwrap();
    assert_eq!(&keys(&read)[2..], project);
    assert_eq!(
        &keys(&view(&from_json(&to_json(source.as_bytes()).unwrap()).unwrap()).unwrap())[2..],
        project
    );

    // Links are elements of their own, with their multiplicity: one case that verifies two requirements is two addresses.
    let lock = elements(&tree(&file("lock.reqif")));
    let addresses: BTreeSet<&str> = lock
        .iter()
        .map(|((address, _), _)| address.as_str())
        .collect();
    assert!(
        addresses.contains("/links/verifies/test_lock_engages_within_200_ms/LOCK-R01")
            && addresses.contains("/links/verifies/test_lock_engages_within_200_ms/LOCK-R02")
    );
    let full = view(&file("reqif/full.reqif")).unwrap();
    assert_eq!(
        links(&full),
        [
            ("satisfies", "FULL-R02", "FULL-R01"),
            ("refines", "FULL-R03", "FULL-R01"),
            ("satisfies", "FULL-R02", "OUTSIDE-9"),
            ("satisfies", "FULL-R03", "FULL-R01")
        ]
        .map(|(kind, source, target)| (kind.to_owned(), source.to_owned(), target.to_owned()))
        .into_iter()
        .collect()
    );
    // One identifier-keyed address a requirement: its text is at /items/ID/text, once, whatever the file calls the attribute.
    let full_elements = elements(&tree(&file("reqif/full.reqif")));
    assert_eq!(
        full_elements
            .iter()
            .filter(
                |((address, role), (kind, _))| address == "/items/FULL-R01/text"
                    && *role == "value"
                    && kind == "reqif/text"
            )
            .count(),
        1
    );
    assert!(
        full_elements
            .iter()
            .all(|((address, _), _)| !address.contains("ReqIF.Text")
                || address.starts_with("/reqif/types/"))
    );

    // Absent stays absent: no member for what the document does not state.
    let json: Value = serde_json::from_slice(&to_json(&file("reqif/full.reqif")).unwrap()).unwrap();
    assert_eq!(
        json["items"]["FULL-R03"],
        serde_json::json!({"type": "requirement", "reqif": {"last-change": "2026-11-11T10:00:00Z"}})
    );
    assert_eq!(
        json["items"]["FULL-H01"],
        serde_json::json!({"type": "heading", "title": "Chapter one", "reqif": {"last-change": "2026-11-11T10:00:00Z"}})
    );
    assert_eq!(
        json["documents"][1],
        serde_json::json!({"id": "FULL-EMPTY", "outline": [], "type": "srs", "reqif": {"last-change": "2026-11-11T10:00:00Z"}})
    );
    // An enumeration without a value is an empty set, not an absent attribute and not a default.
    assert_eq!(
        json["items"]["FULL-R02"]["attributes"],
        serde_json::json!({"status": [], "ReqIF.ChapterName": "Chapter of the second"})
    );
    assert_eq!(
        json["items"]["FULL-R02"]["title"],
        serde_json::json!([{"e": "div", "c": ["Second ", {"e": "i", "c": ["item"]}]}])
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&to_json(&file("reqif/minimal.reqif")).unwrap())
            .unwrap()
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>(),
        ["reqif"]
    );
    // A default value is residue of its definition: the item that states no value has none.
    assert_eq!(
        json["reqif"]["types"]["spec-object"]["requirement"]["attributes"]["owner"]["default"],
        "nobody"
    );
    assert!(json["items"]["FULL-R03"].get("attributes").is_none());
    // What the residue keeps of the rest: values of a relation, of a specification, what an XHTML value was simplified from.
    assert_eq!(
        json["links"]["satisfies"]["FULL-R02"]["FULL-R01"]["reqif"]["values"],
        serde_json::json!({"comment": "by design", "strength": 5, "confirmed": false, "since": "2026-06-01T12:00:00-05:00", "state": ["reviewed"],
        "note": {"value": [{"e": "div", "c": ["Checked ", {"e": "em", "c": ["twice"]}, "."]}]}, "factor": -0.25})
    );
    assert_eq!(
        json["documents"][0]["reqif"],
        serde_json::json!({"last-change": "2026-11-11T10:00:00Z", "desc": "Everything", "alternative-id": "module 12", "values": {"version": "1.2", "released": "2026-11-01T00:00:00Z"}})
    );
    assert_eq!(
        json["items"]["FULL-R01"]["reqif"],
        serde_json::json!({"last-change": "2026-11-11T10:00:00Z", "long-name": "First", "desc": "The first requirement", "alternative-id": "DOC-17/4",
        "xhtml": {"rationale": {"is-simplified": true, "original": [{"e": "div", "c": [{"e": "big", "c": ["Original"]}, " text."]}]}}})
    );
    assert_eq!(
        json["documents"][0]["outline"][0]["outline"][0]["reqif"],
        serde_json::json!({"identifier": "n1.1", "last-change": "2026-11-11T10:00:00Z", "desc": "first child", "alternative-id": "row 2", "is-editable": true, "is-table-internal": false, "editable-atts": ["ad.r.owner", "ad.r.status"]})
    );
    assert_eq!(
        json["reqif"]["relation-groups"]["rg-1"],
        serde_json::json!({"last-change": "2026-11-11T10:00:00Z", "long-name": "outgoing", "desc": "Relations that leave the specification", "alternative-id": "G1", "type": "trace", "source": "FULL-SRS", "target": "OTHER-SPEC", "relations": ["rel-1", "rel-3"]})
    );
    assert_eq!(
        json["reqif"]["tool-extensions"].as_array().unwrap().len(),
        3
    );

    // Nothing invented: a value read from the file stands at its span, and what has no span is a fixed member name.
    for name in CORPUS {
        let (source, read) = (text(name), tree(&file(name)));
        for node in &read.nodes {
            let leaf = node.text.is_some() || node.boolean.is_some();
            match &node.span {
                None => assert!(
                    !leaf || matches!(node.kind, "reqif/member" | "reqif/meta-key"),
                    "{name}: {} without a place",
                    node.kind
                ),
                Some(span) => {
                    if matches!(
                        node.kind,
                        "reqif/item-id"
                            | "reqif/link-source"
                            | "reqif/link-target"
                            | "reqif/node-item"
                            | "reqif/doc-id"
                            | "reqif/id"
                            | "reqif/date"
                            | "reqif/time"
                    ) {
                        assert_eq!(
                            source[span.clone()].trim(),
                            node.text.as_deref().unwrap(),
                            "{name}: {}",
                            node.kind
                        );
                    }
                }
            }
        }
    }
}

/// Every (source kind, target kind) pair of one conversion, by address.
fn pairs(source: &Elements, target: &Elements, seen: &mut BTreeSet<(String, String)>) {
    let target = located(target);
    for (place, (kind, value)) in source {
        let (other, carried) = target
            .get(place)
            .unwrap_or_else(|| panic!("{place:?} ({kind}) is not carried"));
        // A carried leaf keeps its value: a string its text, a number its lexeme, a boolean its word.
        assert_eq!(carried, value, "{place:?}");
        seen.insert((kind.clone(), other.clone()));
    }
    assert_eq!(
        source.len(),
        target.len(),
        "nothing starts in the output that the source does not hold"
    );
}
fn path(kind: &str) -> Vec<&str> {
    if kind == "document" {
        Vec::new()
    } else {
        kind.split('/').collect()
    }
}
/// A table claims nothing the conversion did not do, and the conversion does nothing the table does not declare.
fn exhausted(adapter: &Adapter, seen: &BTreeSet<(String, String)>, refusals: &BTreeSet<&str>) {
    for (from, to) in seen {
        assert!(
            adapter
                .observed("typed_values", &path(from), Some(&path(to)))
                .is_some(),
            "{}: maps {from} to {to}, which the table does not declare",
            adapter.id
        );
    }
    for rule in adapter.rules {
        match rule.effect {
            Effect::Mapped { target } | Effect::Rewritten { target } => assert!(
                seen.iter()
                    .any(|(from, to)| rule.source == Some(path(from).as_slice())
                        && path(to) == target),
                "{}: no input maps {:?} to {target:?}",
                adapter.id,
                rule.source
            ),
            Effect::Refused { code } => assert!(
                refusals.contains(code),
                "{}: no input is refused with {code}",
                adapter.id
            ),
            Effect::Excluded => {
                assert!(["syntax", "lexical_trivia", "source_bytes"].contains(&rule.universe))
            }
        }
    }
    for code in refusals {
        assert!(
            adapter.refusal(code).is_some(),
            "{}: refuses with {code}, which the table does not declare",
            adapter.id
        );
    }
}

#[test]
fn tables_are_held_to_the_conversions() {
    // The compiled tables are the frozen ones: id, rules and round trip equal their JSON twins.
    for adapter in [&reqif::REQIF_TO_JSON, &reqif::JSON_TO_REQIF] {
        let twin = Table::parse(
            &std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
                "contracts/requirements/rules/{}.rules.json",
                adapter.id
            )))
            .unwrap(),
        )
        .unwrap();
        let compiled = Table::of(adapter);
        assert_eq!(
            (
                &compiled.id,
                &compiled.rules,
                &compiled.round_trip,
                &compiled.held_by
            ),
            (&twin.id, &twin.rules, &twin.round_trip, &twin.held_by),
            "{}",
            adapter.id
        );
        assert_eq!(
            (&twin.source, &twin.target),
            (&compiled.source, &compiled.target),
            "a twin names a format by its profile id"
        );
        assert!(compiled.conflicts().is_empty() && compiled.rules.len() <= 64);
    }
    assert_eq!(
        Reqif::tables()
            .iter()
            .map(|adapter| adapter.id)
            .collect::<Vec<_>>(),
        [
            "same-profile",
            "reqif-to-json-checked",
            "json-to-reqif-checked"
        ]
    );
    for adapter in Reqif::tables() {
        assert!(
            regen_formats::rules::adapter(adapter.id, adapter.source, adapter.target).is_some(),
            "{} is registered",
            adapter.id
        );
        assert!(
            Table::of(adapter).rules.iter().all(
                |rule| !matches!(&rule.effect, TableEffect::Refused { code } if code.is_empty())
            )
        );
    }
    let (mut same, mut forward, mut inverse, mut written) = (
        BTreeSet::new(),
        BTreeSet::new(),
        BTreeSet::new(),
        Vec::new(),
    );
    for name in CORPUS {
        let source = file(name);
        let read = elements(&tree(&source));
        // Formatting: every typed value keeps its kind, its address and its value.
        pairs(
            &read,
            &elements(&tree(&normal(&source).unwrap())),
            &mut same,
        );
        // ReqIF to JSON: every typed value is carried to the same address.
        let json = to_json(&source).unwrap();
        pairs(&read, &json_elements(&json), &mut forward);
        written.push((name.to_owned(), json));
    }
    // The three root units every artifact has: the document itself maps to the document.
    for seen in [&mut same, &mut forward, &mut inverse] {
        seen.insert(("document".to_owned(), "document".to_owned()));
    }
    // JSON to ReqIF: every JSON the forward conversion wrote, and the authored views.
    for name in ["lock.reqif.json", "reqif/minimal.json", "reqif/values.json"] {
        written.push((name.to_owned(), text(name).trim_end().as_bytes().to_vec()));
    }
    for (name, json) in &written {
        let output = from_json(json)
            .unwrap_or_else(|error| panic!("{name}: {}: {}", error.code, error.message));
        pairs(
            &json_elements(json),
            &elements(&tree(&output)),
            &mut inverse,
        );
    }
    // Refusals, each with a witness and nothing written.
    let refusal = |result: regen_core::Result<Vec<u8>>, name: &str| {
        let error = result
            .err()
            .unwrap_or_else(|| panic!("{name} is converted"));
        assert_eq!(
            error.disposition,
            Disposition::Unsupported,
            "{name}: {}",
            error.code
        );
        error.code
    };
    let forward_refusals: BTreeSet<&str> = [refusal(
        to_json(&file("reqif/nonfinite.reqif")),
        "nonfinite.reqif",
    )]
    .into();
    let inverse_refusals: BTreeSet<&str> = [
        "json_reqif_shape",
        "json_reqif_value",
        "json_reqif_identifier",
        "json_reqif_reference",
        "json_reqif_null",
    ]
    .into_iter()
    .inspect(|&code| {
        let name = format!("reqif/refused/{code}.json");
        assert_eq!(refusal(from_json(&file(&name)), &name), code, "{name}");
    })
    .collect();
    exhausted(&reqif::REQIF_FORMAT, &same, &BTreeSet::new());
    exhausted(&reqif::REQIF_TO_JSON, &forward, &forward_refusals);
    exhausted(&reqif::JSON_TO_REQIF, &inverse, &inverse_refusals);
    // The format model: every kind has a witness in the corpus, and the extractor emits no other.
    let declared: BTreeSet<&str> = Reqif::KINDS.iter().map(|(kind, _)| *kind).collect();
    let mut emitted = BTreeSet::new();
    let mut universes = BTreeSet::new();
    for name in CORPUS {
        regen_formats::source_units(
            Profile::Reqif,
            &file(name),
            "source",
            &limits(),
            &NeverCancel,
            |unit| {
                universes.insert(format!("{:?}", unit.universe));
                if *unit.universe == Universe::TypedValues {
                    emitted.insert(if unit.path.is_empty() {
                        "document".to_owned()
                    } else {
                        unit.path
                            .iter()
                            .map(|part| part.0)
                            .collect::<Vec<_>>()
                            .join("/")
                    });
                }
                Ok(())
            },
        )
        .unwrap();
    }
    assert_eq!(
        emitted.iter().map(String::as_str).collect::<BTreeSet<_>>(),
        declared,
        "the kinds the extractor emits are the kinds of the model"
    );
    assert_eq!(declared.len(), 45);
    assert!(
        ["SourceBytes", "LexicalTrivia", "Syntax", "TypedValues"]
            .iter()
            .all(|universe| universes.contains(*universe)),
        "{universes:?}"
    );
    assert_eq!(
        regen_formats::model::declared(Profile::Reqif)
            .unwrap()
            .kinds
            .len(),
        45
    );
}

#[test]
fn source_units_partition_the_bytes() {
    for name in CORPUS {
        let source = file(name);
        let (mut covered, mut syntax, mut typed) = (vec![0u8; source.len()], BTreeSet::new(), 0);
        regen_formats::source_units(
            Profile::Reqif,
            &source,
            "source",
            &limits(),
            &NeverCancel,
            |unit| {
                match unit.universe {
                    Universe::LexicalTrivia => {
                        for at in unit.span.unwrap().start..unit.span.unwrap().end {
                            covered[at as usize] += 1;
                        }
                    }
                    Universe::Syntax if !unit.path.is_empty() => {
                        assert_eq!(unit.path[0].0, "xml");
                        syntax.insert(unit.path[1].0.to_owned());
                    }
                    Universe::TypedValues => typed += 1,
                    _ => {}
                }
                Ok(())
            },
        )
        .unwrap();
        assert!(
            covered.iter().all(|count| *count == 1),
            "{name}: every byte lies in one lexical leaf"
        );
        assert!(
            ["declaration", "start-tag", "end-tag", "text", "attribute"]
                .iter()
                .all(|role| syntax.contains(*role)),
            "{name}: {syntax:?}"
        );
        // The typed values are the document and the tree of the view.
        assert_eq!(typed, tree(&source).nodes.len() + 1, "{name}");
    }
    // A refused document keeps the units read before the refusal and is marked malformed.
    let (mut units, mut malformed) = (0, false);
    let error = regen_formats::source_units(
        Profile::Reqif,
        &file("reqif/refused/xml_syntax.reqif"),
        "source",
        &limits(),
        &NeverCancel,
        |unit| {
            units += 1;
            malformed |= unit.path.first().is_some_and(|part| part.0 == "malformed");
            Ok(())
        },
    )
    .unwrap_err();
    assert_eq!(error.code, "xml_syntax");
    // A requirements profile records its lexical leaves and syntax units as groups, so the units are few.
    assert!(units >= 4 && malformed, "{units} units");
}

/// The accepted document with one change, and the code the change is refused with: code, what is changed, the
/// text replaced and its replacement. `the_profile_refuses_with_its_codes` holds the reader to the codes, and
/// the reference run holds the reader's verdicts to the schema validator's.
fn changes() -> Vec<(&'static str, &'static str, &'static str, String)> {
    let object = "<SPEC-OBJECT IDENTIFIER=\"B\" LAST-CHANGE=\"2026-11-11T10:00:00Z\">";
    let note = "<ATTRIBUTE-VALUE-STRING THE-VALUE=\"short\"><DEFINITION><ATTRIBUTE-DEFINITION-STRING-REF>ad.s</ATTRIBUTE-DEFINITION-STRING-REF></DEFINITION></ATTRIBUTE-VALUE-STRING>";
    let div = "<xhtml:div>A text.</xhtml:div>";
    let doubled = format!("{note}{note}");
    let changes: &[(&'static str, &'static str, &'static str, &str)] = &[
        // The schema: what stands where, and what must.
        (
            "reqif_schema",
            "an attribute the schema does not declare",
            object,
            "<SPEC-OBJECT IDENTIFIER=\"B\" LAST-CHANGE=\"2026-11-11T10:00:00Z\" COLOUR=\"red\">",
        ),
        (
            "reqif_schema",
            "a required attribute missing",
            object,
            "<SPEC-OBJECT IDENTIFIER=\"B\">",
        ),
        (
            "reqif_schema",
            "a required element missing",
            "          <TYPE><SPEC-OBJECT-TYPE-REF>ot</SPEC-OBJECT-TYPE-REF></TYPE>\n        </SPEC-OBJECT>\n      </SPEC-OBJECTS>",
            "        </SPEC-OBJECT>\n      </SPEC-OBJECTS>",
        ),
        (
            "reqif_schema",
            "character data in element content",
            "<SPEC-OBJECTS>",
            "<SPEC-OBJECTS>stray",
        ),
        (
            "reqif_schema",
            "a sequence out of order",
            "<REQ-IF-TOOL-ID>regen</REQ-IF-TOOL-ID>\n      <REQ-IF-VERSION>1.0</REQ-IF-VERSION>",
            "<REQ-IF-VERSION>1.0</REQ-IF-VERSION>\n      <REQ-IF-TOOL-ID>regen</REQ-IF-TOOL-ID>",
        ),
        (
            "reqif_schema",
            "an element twice in an all group",
            "<SPEC-RELATION-TYPE IDENTIFIER=\"rt\"",
            "<SPEC-OBJECT-TYPE IDENTIFIER=\"o2\" LAST-CHANGE=\"2026-11-11T10:00:00Z\" LONG-NAME=\"two\"><SPEC-ATTRIBUTES/><SPEC-ATTRIBUTES/></SPEC-OBJECT-TYPE><SPEC-RELATION-TYPE IDENTIFIER=\"rt\"",
        ),
        (
            "reqif_schema",
            "two references where one stands",
            "<SPEC-OBJECT-TYPE-REF>ot</SPEC-OBJECT-TYPE-REF></TYPE>\n        </SPEC-OBJECT>\n      </SPEC-OBJECTS>",
            "<SPEC-OBJECT-TYPE-REF>ot</SPEC-OBJECT-TYPE-REF><SPEC-OBJECT-TYPE-REF>ot</SPEC-OBJECT-TYPE-REF></TYPE>\n        </SPEC-OBJECT>\n      </SPEC-OBJECTS>",
        ),
        (
            "reqif_schema",
            "an empty reference wrapper",
            "<SOURCE><SPEC-OBJECT-REF>A</SPEC-OBJECT-REF></SOURCE>",
            "<SOURCE/>",
        ),
        (
            "reqif_schema",
            "an attribute on a wrapper",
            "<SPEC-OBJECTS>",
            "<SPEC-OBJECTS COUNT=\"2\">",
        ),
        (
            "reqif_schema",
            "an element of another namespace",
            "<SPEC-OBJECTS>",
            "<SPEC-OBJECTS><x:extra xmlns:x=\"urn:x\"/>",
        ),
        (
            "reqif_schema",
            "the root in another namespace",
            "xmlns=\"http://www.omg.org/spec/ReqIF/20110401/reqif.xsd\"",
            "xmlns=\"http://www.omg.org/spec/ReqIF/20110401/reqif\"",
        ),
        (
            "reqif_schema",
            "an attribute on the root",
            "<REQ-IF xmlns=",
            "<REQ-IF version=\"1\" xmlns=",
        ),
        (
            "reqif_schema",
            "a tool extension of the ReqIF namespace",
            "</CORE-CONTENT>",
            "</CORE-CONTENT><TOOL-EXTENSIONS><REQ-IF-TOOL-EXTENSION><SPEC-OBJECTS/></REQ-IF-TOOL-EXTENSION></TOOL-EXTENSIONS>",
        ),
        (
            "reqif_schema",
            "a tool extension of no namespace",
            "</CORE-CONTENT>",
            "</CORE-CONTENT><TOOL-EXTENSIONS><REQ-IF-TOOL-EXTENSION><plain xmlns=\"\"/></REQ-IF-TOOL-EXTENSION></TOOL-EXTENSIONS>",
        ),
        (
            "reqif_schema",
            "text in a tool extension",
            "</CORE-CONTENT>",
            "</CORE-CONTENT><TOOL-EXTENSIONS><REQ-IF-TOOL-EXTENSION>text</REQ-IF-TOOL-EXTENSION></TOOL-EXTENSIONS>",
        ),
        (
            "reqif_schema",
            "an attribute on THE-VALUE",
            "<THE-VALUE>",
            "<THE-VALUE xml:space=\"preserve\">",
        ),
        // Values of the simple types, bounds, one value a definition.
        (
            "reqif_value",
            "a timestamp that is none",
            "<SPEC-OBJECT IDENTIFIER=\"B\" LAST-CHANGE=\"2026-11-11T10:00:00Z\"",
            "<SPEC-OBJECT IDENTIFIER=\"B\" LAST-CHANGE=\"2026-11-11 10:00\"",
        ),
        (
            "reqif_value",
            "a day the month does not have",
            "<SPEC-OBJECT IDENTIFIER=\"B\" LAST-CHANGE=\"2026-11-11T10:00:00Z\"",
            "<SPEC-OBJECT IDENTIFIER=\"B\" LAST-CHANGE=\"2026-02-30T10:00:00Z\"",
        ),
        (
            "reqif_value",
            "a creation time that is none",
            "<CREATION-TIME>2026-11-11T10:00:00Z</CREATION-TIME>",
            "<CREATION-TIME>yesterday</CREATION-TIME>",
        ),
        (
            "reqif_value",
            "a bound that is no integer",
            "MAX-LENGTH=\"10\"",
            "MAX-LENGTH=\"ten\"",
        ),
        (
            "reqif_value",
            "two values of one definition",
            note,
            &doubled,
        ),
        // Identifiers.
        (
            "reqif_identifier",
            "an identifier with a space",
            "IDENTIFIER=\"B\"",
            "IDENTIFIER=\"B 2\"",
        ),
        (
            "reqif_identifier",
            "an identifier with a colon",
            "IDENTIFIER=\"B\"",
            "IDENTIFIER=\"b:2\"",
        ),
        (
            "reqif_identifier",
            "an identifier that starts with a digit",
            "IDENTIFIER=\"B\"",
            "IDENTIFIER=\"2B\"",
        ),
        (
            "reqif_identifier",
            "the identifier of a type given to an object",
            "IDENTIFIER=\"B\"",
            "IDENTIFIER=\"ot\"",
        ),
        // References: the target exists and is of the kind the reference asks for.
        (
            "reqif_reference",
            "a type reference that names a datatype",
            "<SPEC-OBJECT-TYPE-REF>ot</SPEC-OBJECT-TYPE-REF></TYPE>\n        </SPEC-OBJECT>\n      </SPEC-OBJECTS>",
            "<SPEC-OBJECT-TYPE-REF>dt.s</SPEC-OBJECT-TYPE-REF></TYPE>\n        </SPEC-OBJECT>\n      </SPEC-OBJECTS>",
        ),
        (
            "reqif_reference",
            "a datatype of another kind",
            "<DATATYPE-DEFINITION-STRING-REF>dt.s</DATATYPE-DEFINITION-STRING-REF>",
            "<DATATYPE-DEFINITION-STRING-REF>dt.x</DATATYPE-DEFINITION-STRING-REF>",
        ),
        // A definition the document does not hold is carried; one missing identifier named as two kinds of element is no element at all.
        (
            "reqif_reference",
            "one missing identifier named by references of two kinds",
            "<ATTRIBUTE-VALUE-STRING THE-VALUE=\"short\"><DEFINITION><ATTRIBUTE-DEFINITION-STRING-REF>ad.s</ATTRIBUTE-DEFINITION-STRING-REF></DEFINITION></ATTRIBUTE-VALUE-STRING>",
            "<ATTRIBUTE-VALUE-STRING THE-VALUE=\"short\"><DEFINITION><ATTRIBUTE-DEFINITION-STRING-REF>gone</ATTRIBUTE-DEFINITION-STRING-REF></DEFINITION></ATTRIBUTE-VALUE-STRING><ATTRIBUTE-VALUE-XHTML><THE-VALUE><xhtml:div>x</xhtml:div></THE-VALUE><DEFINITION><ATTRIBUTE-DEFINITION-XHTML-REF>gone</ATTRIBUTE-DEFINITION-XHTML-REF></DEFINITION></ATTRIBUTE-VALUE-XHTML>",
        ),
        (
            "reqif_reference",
            "a definition of another kind",
            "<ATTRIBUTE-DEFINITION-STRING-REF>ad.s</ATTRIBUTE-DEFINITION-STRING-REF>",
            "<ATTRIBUTE-DEFINITION-STRING-REF>ad.x</ATTRIBUTE-DEFINITION-STRING-REF>",
        ),
        (
            "reqif_reference",
            "a reference that is no NCName",
            "<SPEC-RELATION-TYPE-REF>rt</SPEC-RELATION-TYPE-REF>",
            "<SPEC-RELATION-TYPE-REF>r t</SPEC-RELATION-TYPE-REF>",
        ),
        (
            "reqif_reference",
            "a relation whose source is a type",
            "<SOURCE><SPEC-OBJECT-REF>A</SPEC-OBJECT-REF></SOURCE>",
            "<SOURCE><SPEC-OBJECT-REF>ot</SPEC-OBJECT-REF></SOURCE>",
        ),
        (
            "reqif_reference",
            "a relation type that is an object type",
            "<SPEC-RELATION-TYPE-REF>rt</SPEC-RELATION-TYPE-REF>",
            "<SPEC-RELATION-TYPE-REF>ot</SPEC-RELATION-TYPE-REF>",
        ),
        // XHTML: one div or p, the elements and content models of the driver's modules, the profile's attributes.
        ("reqif_xhtml", "bare text", div, "A text."),
        (
            "reqif_xhtml",
            "text beside the element",
            div,
            "<xhtml:div>A text.</xhtml:div> and more",
        ),
        (
            "reqif_xhtml",
            "two elements",
            div,
            "<xhtml:div>A</xhtml:div><xhtml:div>B</xhtml:div>",
        ),
        ("reqif_xhtml", "no element", div, ""),
        (
            "reqif_xhtml",
            "another root than div or p",
            div,
            "<xhtml:span>A text.</xhtml:span>",
        ),
        (
            "reqif_xhtml",
            "an element outside the modules",
            div,
            "<xhtml:div><xhtml:img src=\"a.png\"/></xhtml:div>",
        ),
        (
            "reqif_xhtml",
            "an element outside the modules",
            div,
            "<xhtml:div><xhtml:u>A</xhtml:u></xhtml:div>",
        ),
        (
            "reqif_xhtml",
            "an element outside the modules",
            div,
            "<xhtml:div><xhtml:font>A</xhtml:font></xhtml:div>",
        ),
        (
            "reqif_xhtml",
            "a script",
            div,
            "<xhtml:div><xhtml:script>alert(1)</xhtml:script></xhtml:div>",
        ),
        (
            "reqif_xhtml",
            "an element of another namespace",
            div,
            "<xhtml:div><svg xmlns=\"http://www.w3.org/2000/svg\"/></xhtml:div>",
        ),
        (
            "reqif_xhtml",
            "an element of the ReqIF namespace",
            div,
            "<xhtml:div><SPEC-OBJECT/></xhtml:div>",
        ),
        (
            "reqif_xhtml",
            "an event handler",
            div,
            "<xhtml:div onclick=\"x()\">A text.</xhtml:div>",
        ),
        (
            "reqif_xhtml",
            "an attribute on an element that does not carry it",
            div,
            "<xhtml:div href=\"a\">A text.</xhtml:div>",
        ),
        (
            "reqif_xhtml",
            "style on br",
            div,
            "<xhtml:div>A<xhtml:br style=\"color:red\"/></xhtml:div>",
        ),
        (
            "reqif_xhtml",
            "an attribute of another namespace",
            div,
            "<xhtml:div x:a=\"1\" xmlns:x=\"urn:x\">A text.</xhtml:div>",
        ),
        (
            "reqif_xhtml",
            "xml:space with another value than the one the modules fix",
            div,
            "<xhtml:div xml:space=\"default\">A text.</xhtml:div>",
        ),
        (
            "reqif_xhtml",
            "a value outside an enumeration",
            div,
            "<xhtml:div><xhtml:table><xhtml:tr><xhtml:td valign=\"centre\"/></xhtml:tr></xhtml:table></xhtml:div>",
        ),
        (
            "reqif_xhtml",
            "headers that are no names",
            div,
            "<xhtml:div><xhtml:table><xhtml:tr><xhtml:td headers=\"1 2\"/></xhtml:tr></xhtml:table></xhtml:div>",
        ),
        (
            "reqif_identifier",
            "an XHTML id that is an identifier of the document",
            div,
            "<xhtml:div id=\"A\">A text.</xhtml:div>",
        ),
        (
            "reqif_identifier",
            "an XHTML id that is no NCName",
            div,
            "<xhtml:div id=\"1 a\">A text.</xhtml:div>",
        ),
        (
            "reqif_xhtml",
            "param without its name",
            div,
            "<xhtml:div><xhtml:object data=\"a\"><xhtml:param value=\"n\"/></xhtml:object></xhtml:div>",
        ),
        (
            "reqif_xhtml",
            "param outside an object",
            div,
            "<xhtml:div><xhtml:param name=\"n\"/></xhtml:div>",
        ),
        (
            "reqif_xhtml",
            "cite on an element that has none",
            div,
            "<xhtml:div cite=\"a\">A text.</xhtml:div>",
        ),
        (
            "reqif_xhtml",
            "a span that is no number",
            div,
            "<xhtml:div><xhtml:table><xhtml:tr><xhtml:td colspan=\"two\"/></xhtml:tr></xhtml:table></xhtml:div>",
        ),
        (
            "reqif_xhtml",
            "a width that is no length",
            div,
            "<xhtml:div><xhtml:object data=\"a\" width=\"wide\"/></xhtml:div>",
        ),
        (
            "reqif_xhtml",
            "an access key of two characters",
            div,
            "<xhtml:div><xhtml:a href=\"a\" accesskey=\"ab\">A</xhtml:a></xhtml:div>",
        ),
        (
            "reqif_xhtml",
            "a date of a change that is none",
            div,
            "<xhtml:div><xhtml:ins datetime=\"today\">A</xhtml:ins></xhtml:div>",
        ),
        (
            "reqif_xhtml",
            "a language that is none",
            div,
            "<xhtml:div xml:lang=\"not a language\">A text.</xhtml:div>",
        ),
        (
            "reqif_value",
            "a language of the document that is none",
            "<REQ-IF xmlns=",
            "<REQ-IF xml:lang=\"not a language\" xmlns=",
        ),
        (
            "reqif_xhtml",
            "a list item outside a list",
            div,
            "<xhtml:div><xhtml:li>A</xhtml:li></xhtml:div>",
        ),
        (
            "reqif_xhtml",
            "a block in a paragraph",
            div,
            "<xhtml:p><xhtml:div>A</xhtml:div></xhtml:p>",
        ),
        (
            "reqif_xhtml",
            "text in a list",
            div,
            "<xhtml:div><xhtml:ul>A<xhtml:li>B</xhtml:li></xhtml:ul></xhtml:div>",
        ),
        (
            "reqif_xhtml",
            "a list without an item",
            div,
            "<xhtml:div><xhtml:ul/></xhtml:div>",
        ),
        (
            "reqif_xhtml",
            "an anchor in an anchor",
            div,
            "<xhtml:div><xhtml:a href=\"a\"><xhtml:a href=\"b\">A</xhtml:a></xhtml:a></xhtml:div>",
        ),
        (
            "reqif_xhtml",
            "big in pre",
            div,
            "<xhtml:div><xhtml:pre><xhtml:big>A</xhtml:big></xhtml:pre></xhtml:div>",
        ),
        (
            "reqif_xhtml",
            "content in br",
            div,
            "<xhtml:div><xhtml:br>A</xhtml:br></xhtml:div>",
        ),
        (
            "reqif_xhtml",
            "a table without rows",
            div,
            "<xhtml:div><xhtml:table><xhtml:caption>A</xhtml:caption></xhtml:table></xhtml:div>",
        ),
        (
            "reqif_xhtml",
            "rows beside row groups",
            div,
            "<xhtml:div><xhtml:table><xhtml:tbody><xhtml:tr><xhtml:td/></xhtml:tr></xhtml:tbody><xhtml:tr><xhtml:td/></xhtml:tr></xhtml:table></xhtml:div>",
        ),
        (
            "reqif_xhtml",
            "a caption after the rows",
            div,
            "<xhtml:div><xhtml:table><xhtml:tr><xhtml:td/></xhtml:tr><xhtml:caption>A</xhtml:caption></xhtml:table></xhtml:div>",
        ),
        // What an XML library accepts and the profile does not.
        (
            "xml_entity",
            "a named character without a DTD",
            div,
            "<xhtml:div>A&copy;text.</xhtml:div>",
        ),
        (
            "xml_doctype",
            "an XHTML document type",
            "<REQ-IF xmlns=",
            "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.0 Strict//EN\" \"http://www.w3.org/TR/xhtml1/DTD/xhtml1-strict.dtd\"><REQ-IF xmlns=",
        ),
    ];
    changes
        .iter()
        .map(|(code, what, from, to)| (*code, *what, *from, (*to).to_owned()))
        .collect()
}

/// The refusal of a document through every entry of the profile: one code, input disposition, a place, nothing written.
fn refused(source: &[u8]) -> regen_core::Error {
    let error = view(source).expect_err("the document is read");
    for other in [
        normal(source).err(),
        to_json(source).err(),
        requirements::tree(Profile::Reqif, source, &none(), &limits(), &NeverCancel)
            .err()
            .map(Some)
            .unwrap_or(None),
        regen_formats::source_units(
            Profile::Reqif,
            source,
            "source",
            &limits(),
            &NeverCancel,
            |_| Ok(()),
        )
        .err(),
    ] {
        assert_eq!(other.map(|other| other.code), Some(error.code));
    }
    assert_eq!(
        error.disposition,
        Disposition::InvalidInput,
        "{}",
        error.code
    );
    assert!(
        error
            .offset
            .is_some_and(|offset| offset as usize <= source.len()),
        "{}: {:?}",
        error.code,
        error.offset
    );
    error
}
#[test]
fn the_profile_refuses_with_its_codes() {
    // One fixture a code of the design's list; the file is named after the code it is refused with.
    let codes = [
        "utf8",
        "xml_encoding",
        "xml_version",
        "xml_syntax",
        "xml_doctype",
        "xml_entity",
        "xml_namespace",
        "xml_character",
        "reqif_schema",
        "reqif_version",
        "reqif_identifier",
        "reqif_reference",
        "reqif_value",
        "reqif_xhtml",
        "reqif_relation_duplicate",
    ];
    let present: BTreeSet<String> = std::fs::read_dir(inputs().join("reqif/refused"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".reqif"))
        .collect();
    assert_eq!(
        present,
        codes.iter().map(|code| format!("{code}.reqif")).collect()
    );
    for code in codes {
        assert_eq!(
            refused(&file(&format!("reqif/refused/{code}.reqif"))).code,
            code
        );
    }
    // The document they all differ from by one defect is read.
    let accepted = text("reqif/accepted.reqif");
    assert!(view(accepted.as_bytes()).is_ok());
    // And with it every attribute the driver's modules declare, each on its element (10.8.20: all of them should be processed).
    let rich = "<xhtml:div xml:space=\"preserve\" xml:lang=\"en\" style=\"color:red\" title=\"t\"><xhtml:q cite=\"c\">q</xhtml:q><xhtml:ins cite=\"c\" datetime=\"2026-11-11T10:00:00Z\">i</xhtml:ins><xhtml:br title=\"b\"/>\
<xhtml:a href=\"h\" charset=\"utf-8\" type=\"text/html\" hreflang=\"en\" rel=\"next\" rev=\"prev\" accesskey=\"a\" tabindex=\"1\">a</xhtml:a><xhtml:blockquote cite=\"c\"><xhtml:p>p</xhtml:p></xhtml:blockquote>\
<xhtml:object declare=\"declare\" classid=\"c\" codebase=\"b\" data=\"d\" type=\"t\" codetype=\"t\" archive=\"a\" standby=\"s\" height=\"1\" width=\"2\" name=\"n\" tabindex=\"2\"><xhtml:param name=\"n\" value=\"v\" valuetype=\"ref\" type=\"t\"/>alt</xhtml:object>\
<xhtml:table summary=\"s\" width=\"1\" border=\"1\" frame=\"box\" rules=\"all\" cellspacing=\"1\" cellpadding=\"1\"><xhtml:colgroup span=\"1\" width=\"1\" align=\"char\" char=\".\" charoff=\"1\" valign=\"top\"><xhtml:col span=\"1\" width=\"1\" align=\"left\" valign=\"middle\"/></xhtml:colgroup>\
<xhtml:tbody align=\"center\" valign=\"bottom\"><xhtml:tr align=\"right\" valign=\"baseline\"><xhtml:th abbr=\"a\" axis=\"x\" scope=\"col\" rowspan=\"1\" colspan=\"1\" align=\"justify\" char=\",\" charoff=\"2\" valign=\"top\">h</xhtml:th><xhtml:td scope=\"row\">d</xhtml:td></xhtml:tr></xhtml:tbody></xhtml:table></xhtml:div>";
    let rich = accepted.replacen("<xhtml:div>A text.</xhtml:div>", rich, 1);
    assert_eq!(
        normal(&normal(rich.as_bytes()).unwrap()).unwrap(),
        normal(rich.as_bytes()).unwrap()
    );
    assert_eq!(
        from_json(&to_json(rich.as_bytes()).unwrap()).unwrap(),
        normal(rich.as_bytes()).unwrap()
    );
    // More of each rule: the accepted document with one change, and the code the change is refused with.
    let changes = changes();
    for (code, what, from, to) in &changes {
        assert!(
            accepted.contains(from),
            "{what}: the accepted document holds {from:?}"
        );
        let changed = accepted.replacen(from, to, 1);
        let error = view(changed.as_bytes())
            .err()
            .unwrap_or_else(|| panic!("{what} is read"));
        assert_eq!(error.code, *code, "{what}: {}", error.message);
        assert_eq!(refused(changed.as_bytes()).code, *code, "{what}");
    }
    // Values of the simple types, enumerations and defaults in a document of their own. What the schema cannot state is
    // carried and not refused: a value outside the bounds of its datatype, more than one value of a single-valued
    // enumeration, a value twice.
    let bounded = |values: &str, default: &str, multi: &str| {
        format!(r#"<REQ-IF xmlns="http://www.omg.org/spec/ReqIF/20110401/reqif.xsd"><THE-HEADER><REQ-IF-HEADER IDENTIFIER="h"><CREATION-TIME>2026-11-11T10:00:00Z</CREATION-TIME><REQ-IF-TOOL-ID>t</REQ-IF-TOOL-ID><REQ-IF-VERSION>1.0</REQ-IF-VERSION><SOURCE-TOOL-ID>s</SOURCE-TOOL-ID><TITLE>T</TITLE></REQ-IF-HEADER></THE-HEADER><CORE-CONTENT><REQ-IF-CONTENT>
<DATATYPES><DATATYPE-DEFINITION-INTEGER IDENTIFIER="di" LAST-CHANGE="2026-11-11T10:00:00Z" MIN="-99999999999999999999999" MAX="5"/><DATATYPE-DEFINITION-REAL IDENTIFIER="dr" LAST-CHANGE="2026-11-11T10:00:00Z" ACCURACY="64" MIN="0" MAX="1.5"/>
<DATATYPE-DEFINITION-ENUMERATION IDENTIFIER="de" LAST-CHANGE="2026-11-11T10:00:00Z"><SPECIFIED-VALUES><ENUM-VALUE IDENTIFIER="e1" LAST-CHANGE="2026-11-11T10:00:00Z" LONG-NAME="one"><PROPERTIES><EMBEDDED-VALUE KEY="1" OTHER-CONTENT=""/></PROPERTIES></ENUM-VALUE><ENUM-VALUE IDENTIFIER="e2" LAST-CHANGE="2026-11-11T10:00:00Z" LONG-NAME="two"><PROPERTIES><EMBEDDED-VALUE KEY="2" OTHER-CONTENT=""/></PROPERTIES></ENUM-VALUE></SPECIFIED-VALUES></DATATYPE-DEFINITION-ENUMERATION>
<DATATYPE-DEFINITION-ENUMERATION IDENTIFIER="df" LAST-CHANGE="2026-11-11T10:00:00Z"><SPECIFIED-VALUES><ENUM-VALUE IDENTIFIER="f1" LAST-CHANGE="2026-11-11T10:00:00Z" LONG-NAME="one"><PROPERTIES><EMBEDDED-VALUE KEY="1" OTHER-CONTENT=""/></PROPERTIES></ENUM-VALUE></SPECIFIED-VALUES></DATATYPE-DEFINITION-ENUMERATION></DATATYPES>
<SPEC-TYPES><SPEC-OBJECT-TYPE IDENTIFIER="ot" LAST-CHANGE="2026-11-11T10:00:00Z" LONG-NAME="t"><SPEC-ATTRIBUTES>
<ATTRIBUTE-DEFINITION-INTEGER IDENTIFIER="ai" LAST-CHANGE="2026-11-11T10:00:00Z" LONG-NAME="i">{default}<TYPE><DATATYPE-DEFINITION-INTEGER-REF>di</DATATYPE-DEFINITION-INTEGER-REF></TYPE></ATTRIBUTE-DEFINITION-INTEGER>
<ATTRIBUTE-DEFINITION-REAL IDENTIFIER="ar" LAST-CHANGE="2026-11-11T10:00:00Z" LONG-NAME="r"><TYPE><DATATYPE-DEFINITION-REAL-REF>dr</DATATYPE-DEFINITION-REAL-REF></TYPE></ATTRIBUTE-DEFINITION-REAL>
<ATTRIBUTE-DEFINITION-ENUMERATION IDENTIFIER="ae" LAST-CHANGE="2026-11-11T10:00:00Z" LONG-NAME="e" MULTI-VALUED="{multi}"><TYPE><DATATYPE-DEFINITION-ENUMERATION-REF>de</DATATYPE-DEFINITION-ENUMERATION-REF></TYPE></ATTRIBUTE-DEFINITION-ENUMERATION>
</SPEC-ATTRIBUTES></SPEC-OBJECT-TYPE><SPEC-OBJECT-TYPE IDENTIFIER="o2" LAST-CHANGE="2026-11-11T10:00:00Z" LONG-NAME="u"><SPEC-ATTRIBUTES><ATTRIBUTE-DEFINITION-INTEGER IDENTIFIER="a2" LAST-CHANGE="2026-11-11T10:00:00Z" LONG-NAME="i"><TYPE><DATATYPE-DEFINITION-INTEGER-REF>di</DATATYPE-DEFINITION-INTEGER-REF></TYPE></ATTRIBUTE-DEFINITION-INTEGER></SPEC-ATTRIBUTES></SPEC-OBJECT-TYPE></SPEC-TYPES>
<SPEC-OBJECTS><SPEC-OBJECT IDENTIFIER="X" LAST-CHANGE="2026-11-11T10:00:00Z"><VALUES>{values}</VALUES><TYPE><SPEC-OBJECT-TYPE-REF>ot</SPEC-OBJECT-TYPE-REF></TYPE></SPEC-OBJECT></SPEC-OBJECTS>
<SPECIFICATIONS><SPECIFICATION IDENTIFIER="S" LAST-CHANGE="2026-11-11T10:00:00Z"><TYPE><SPECIFICATION-TYPE-REF>st</SPECIFICATION-TYPE-REF></TYPE></SPECIFICATION></SPECIFICATIONS></REQ-IF-CONTENT></CORE-CONTENT></REQ-IF>"#)
        .replace("</SPEC-TYPES>", "<SPECIFICATION-TYPE IDENTIFIER=\"st\" LAST-CHANGE=\"2026-11-11T10:00:00Z\" LONG-NAME=\"s\"/></SPEC-TYPES>")
    };
    let integer = |value: &str, definition: &str| {
        format!(
            "<ATTRIBUTE-VALUE-INTEGER THE-VALUE=\"{value}\"><DEFINITION><ATTRIBUTE-DEFINITION-INTEGER-REF>{definition}</ATTRIBUTE-DEFINITION-INTEGER-REF></DEFINITION></ATTRIBUTE-VALUE-INTEGER>"
        )
    };
    let real = |value: &str| {
        format!(
            "<ATTRIBUTE-VALUE-REAL THE-VALUE=\"{value}\"><DEFINITION><ATTRIBUTE-DEFINITION-REAL-REF>ar</ATTRIBUTE-DEFINITION-REAL-REF></DEFINITION></ATTRIBUTE-VALUE-REAL>"
        )
    };
    let chosen = |values: &[&str]| {
        format!(
            "<ATTRIBUTE-VALUE-ENUMERATION><DEFINITION><ATTRIBUTE-DEFINITION-ENUMERATION-REF>ae</ATTRIBUTE-DEFINITION-ENUMERATION-REF></DEFINITION><VALUES>{}</VALUES></ATTRIBUTE-VALUE-ENUMERATION>",
            values
                .iter()
                .map(|value| format!("<ENUM-VALUE-REF>{value}</ENUM-VALUE-REF>"))
                .collect::<String>()
        )
    };
    let outcome = |values: &str, default: &str, multi: &str| {
        view(bounded(values, default, multi).as_bytes())
            .map(|_| "read")
            .unwrap_or_else(|error| error.code)
    };
    let cases: Vec<(&str, String, String, &str)> = vec![
        (
            "read",
            integer("5", "ai") + &real("1.5") + &chosen(&["e2"]),
            String::new(),
            "false",
        ),
        (
            "read",
            integer("-99999999999999999999999", "ai") + &real("0.0e0") + &chosen(&["e1", "e2"]),
            String::new(),
            "true",
        ),
        (
            "read",
            chosen(&[]),
            format!("<DEFAULT-VALUE>{}</DEFAULT-VALUE>", integer("5", "ai")),
            "false",
        ),
        ("read", integer("6", "ai"), String::new(), "false"),
        (
            "read",
            integer("-100000000000000000000000", "ai"),
            String::new(),
            "false",
        ),
        ("reqif_value", integer("5.0", "ai"), String::new(), "false"),
        ("read", real("1.6"), String::new(), "false"),
        ("read", real("-1e-9"), String::new(), "false"),
        ("read", real("NaN"), String::new(), "false"),
        ("reqif_value", real("1,5"), String::new(), "false"),
        ("reqif_value", real("+INF"), String::new(), "false"),
        ("read", chosen(&["e1", "e2"]), String::new(), "false"),
        ("read", chosen(&["e1", "e1"]), String::new(), "true"),
        (
            "read",
            String::new(),
            format!("<DEFAULT-VALUE>{}</DEFAULT-VALUE>", integer("6", "ai")),
            "false",
        ),
        ("reqif_value", String::new(), String::new(), "yes"),
        // An enumeration value of another datatype, a definition of another type, a default of another definition.
        ("reqif_reference", chosen(&["f1"]), String::new(), "true"),
        ("reqif_reference", chosen(&["X"]), String::new(), "true"),
        (
            "reqif_reference",
            integer("1", "a2"),
            String::new(),
            "false",
        ),
        (
            "reqif_reference",
            String::new(),
            format!("<DEFAULT-VALUE>{}</DEFAULT-VALUE>", integer("1", "a2")),
            "false",
        ),
    ];
    for (expected, values, default, multi) in &cases {
        assert_eq!(
            outcome(values, default, multi),
            *expected,
            "{values} {default} {multi}"
        );
    }
    // A hierarchy that places what is no object, and a relation group of a relation the document does not hold.
    let placed = |object: &str| {
        bounded("", "", "false").replace("<TYPE><SPECIFICATION-TYPE-REF>", &format!("<CHILDREN><SPEC-HIERARCHY IDENTIFIER=\"n\" LAST-CHANGE=\"2026-11-11T10:00:00Z\"><OBJECT><SPEC-OBJECT-REF>{object}</SPEC-OBJECT-REF></OBJECT></SPEC-HIERARCHY></CHILDREN><TYPE><SPECIFICATION-TYPE-REF>"))
    };
    assert!(view(placed("X").as_bytes()).is_ok());
    assert_eq!(
        view(placed("S").as_bytes()).unwrap_err().code,
        "reqif_reference"
    );
    // An object the document does not hold is placed under its identifier, and listed as unresolved.
    let fragment = view(placed("elsewhere").as_bytes()).unwrap();
    assert!(
        fragment
            .residue
            .iter()
            .any(|member| member.name.value == "unresolved")
    );
    assert_eq!(
        view(
            placed("X")
                .replace("IDENTIFIER=\"n\"", "IDENTIFIER=\"X\"")
                .as_bytes()
        )
        .unwrap_err()
        .code,
        "reqif_identifier"
    );
}

#[test]
fn the_json_inverse_refuses_what_it_cannot_write() {
    let values = text("reqif/values.json");
    let values = values.trim_end();
    assert!(from_json(values.as_bytes()).is_ok());
    let changes: &[(&str, &str, &str, &str)] = &[
        // Not the profile's document shape.
        (
            "json_reqif_shape",
            "an empty member",
            "\"lang\":\"en\",",
            "\"lang\":\"en\",\"relation-groups\":{},",
        ),
        (
            "json_reqif_shape",
            "an empty items member",
            "}}}}},\"items\":{",
            "}}}}},\"links\":{},\"items\":{",
        ),
        (
            "json_reqif_shape",
            "a member the residue does not have",
            "\"lang\":\"en\",",
            "\"lang\":\"en\",\"colour\":\"red\",",
        ),
        (
            "json_reqif_shape",
            "a member of another format",
            "{\"reqif\":{\"header\"",
            "{\"rst\":{\"x\":1},\"reqif\":{\"header\"",
        ),
        (
            "json_reqif_shape",
            "a member the view does not have",
            "{\"reqif\":{\"header\"",
            "{\"notes\":[],\"reqif\":{\"header\"",
        ),
        (
            "json_reqif_shape",
            "a header without its title",
            ",\"title\":\"Values\"}",
            "}",
        ),
        (
            "json_reqif_shape",
            "an item without residue",
            ",\"reqif\":{\"last-change\":\"2026-11-11T10:00:00Z\"}}}}",
            "}}}",
        ),
        (
            "json_reqif_shape",
            "a plain value spelled as a text",
            "\"note\":\"plain  note\"",
            "\"note\":[{\"e\":\"div\",\"c\":[\"plain  note\"]}]",
        ),
        (
            "json_reqif_shape",
            "an element without content spelled with an empty list",
            "\" matters.\"]}]",
            "\" matters.\",{\"e\":\"br\",\"c\":[]}]}]",
        ),
        (
            "json_reqif_shape",
            "the text of an item among its attributes",
            "\"attributes\":{\"safety\":true,",
            "\"attributes\":{\"ReqIF.Text\":\"again\",\"safety\":true,",
        ),
        (
            "json_reqif_shape",
            "a definition kind that is none",
            "\"kind\":\"date\",\"identifier\":\"ad-due\"",
            "\"kind\":\"timestamp\",\"identifier\":\"ad-due\"",
        ),
        (
            "json_reqif_shape",
            "multi-valued on what is no enumeration",
            "\"datatype\":\"dt-bool\"",
            "\"datatype\":\"dt-bool\",\"multi-valued\":false",
        ),
        // A value that is not of its datatype.
        (
            "json_reqif_value",
            "a string for a boolean",
            "\"safety\":true",
            "\"safety\":\"true\"",
        ),
        (
            "json_reqif_value",
            "a date that is none",
            "\"due\":\"2026-12-24T18:30:00.5+01:00\"",
            "\"due\":\"24 December\"",
        ),
        (
            "json_reqif_value",
            "a list for a single-valued enumeration",
            "\"level\":\"high\"",
            "\"level\":[\"high\"]",
        ),
        (
            "json_reqif_value",
            "a name for a multi-valued enumeration",
            "\"levels\":[\"high\",\"low\"]",
            "\"levels\":\"high\"",
        ),
        (
            "json_reqif_value",
            "a timestamp that is none",
            "\"dt-date\":{\"kind\":\"date\",\"last-change\":\"2026-11-11T10:00:00Z\"",
            "\"dt-date\":{\"kind\":\"date\",\"last-change\":\"now\"",
        ),
        (
            "json_reqif_value",
            "a key that is no integer",
            "\"key\":1,",
            "\"key\":1.5,",
        ),
        (
            "json_reqif_value",
            "a version that is not 1.0",
            "\"req-if-version\":\"1.0\"",
            "\"req-if-version\":\"2.0\"",
        ),
        (
            "json_reqif_value",
            "an XHTML element outside the modules",
            "{\"e\":\"em\",\"c\":[\"timing\"]}",
            "{\"e\":\"blink\",\"c\":[\"timing\"]}",
        ),
        (
            "json_reqif_value",
            "a text that is no div or p",
            "[{\"e\":\"p\",\"c\":[\"Because \"",
            "[{\"e\":\"span\",\"c\":[\"Because \"",
        ),
        (
            "json_reqif_value",
            "an empty plain value",
            "\"note\":\"plain  note\"",
            "\"note\":\"\"",
        ),
        (
            "json_reqif_value",
            "a character XML cannot hold",
            "\"owner\":\"Ada & Grace <team>\"",
            "\"owner\":\"Ada\\u0001\"",
        ),
        // Identifiers.
        (
            "json_reqif_identifier",
            "an identifier given twice",
            "\"identifier\":\"ev-high\"",
            "\"identifier\":\"ev-low\"",
        ),
        (
            "json_reqif_identifier",
            "an item with the identifier of a datatype",
            "\"VAL-001\":",
            "\"dt-bool\":",
        ),
        (
            "json_reqif_identifier",
            "a datatype identifier that is no NCName",
            "\"dt-date\":{",
            "\"dt:date\":{",
        ),
        // References without their element.
        (
            "json_reqif_reference",
            "an attribute its type does not define",
            "\"owner\":\"Ada & Grace <team>\"",
            "\"author\":\"Ada\"",
        ),
        (
            "json_reqif_reference",
            "an enumeration value the datatype does not specify",
            "\"level\":\"high\"",
            "\"level\":\"medium\"",
        ),
        (
            "json_reqif_reference",
            "a datatype the document does not hold",
            "\"datatype\":\"dt-str\"",
            "\"datatype\":\"dt-text\"",
        ),
        (
            "json_reqif_reference",
            "a datatype of another kind",
            "\"datatype\":\"dt-str\"",
            "\"datatype\":\"dt-int\"",
        ),
        // Null.
        (
            "json_reqif_null",
            "a null in the residue",
            "\"repository-id\":\"repo-7\"",
            "\"repository-id\":null",
        ),
        (
            "json_reqif_null",
            "a null text attribute",
            "\"levels\":[\"high\",\"low\"]",
            "\"levels\":null",
        ),
    ];
    for (code, what, from, to) in changes {
        assert_eq!(
            values.matches(from).count(),
            1,
            "{what}: {from:?} occurs once"
        );
        let error = from_json(values.replacen(from, to, 1).as_bytes())
            .err()
            .unwrap_or_else(|| panic!("{what} is written"));
        assert_eq!(
            (error.code, error.disposition),
            (*code, Disposition::Unsupported),
            "{what}: {}",
            error.message
        );
    }
    // Links and outlines of another format's view: a condition, a heading, an item the document does not hold.
    let lock = text("lock.reqif.json");
    for (code, from, to) in [
        (
            "json_reqif_shape",
            "\"LOCK-R01\":{\"reqif\":{\"identifier\":\"rel.",
            "\"LOCK-R01\":{\"condition\":\"x\",\"reqif\":{\"identifier\":\"rel.",
        ),
        (
            "json_reqif_shape",
            "{\"item\":\"LOCK-R02\",",
            "{\"heading\":\"Chapter\",",
        ),
        (
            "json_reqif_reference",
            "{\"item\":\"LOCK-R02\",",
            "{\"item\":\"LOCK-R99\",",
        ),
        (
            "json_reqif_reference",
            "\"links\":{\"verifies\":",
            "\"links\":{\"satisfies\":",
        ),
        (
            "json_reqif_reference",
            "\"rel.verifies.test_lock_engages_within_200_ms.LOCK-R02\"]",
            "\"rel.none\"]",
        ),
        (
            "json_reqif_identifier",
            "\"identifier\":\"LOCK-SRS.n.1\"",
            "\"identifier\":\"LOCK-SRS.n.0\"",
        ),
        (
            "json_reqif_reference",
            "\"type\":\"specification\",\"reqif\"",
            "\"type\":\"srs\",\"reqif\"",
        ),
    ] {
        assert!(lock.contains(from), "{from}");
        let error = from_json(lock.trim_end().replacen(from, to, 1).as_bytes()).unwrap_err();
        assert_eq!(
            (error.code, error.disposition),
            (code, Disposition::Unsupported),
            "{to}: {}",
            error.message
        );
    }
    // A refusal is placed where the offending value or name stands.
    let renamed = values.replacen("\"VAL-001\":", "\"VAL 001\":", 1);
    assert_eq!(
        from_json(renamed.as_bytes()).unwrap_err().offset,
        Some(renamed.find("\"VAL 001\":").unwrap() as u64)
    );
    // JSON that is no JSON is the JSON profile's refusal, not this conversion's.
    assert_eq!(
        from_json(b"{\"reqif\":").unwrap_err().disposition,
        Disposition::InvalidInput
    );
    // A member of another format is excluded where the run selects it, and the rest is written.
    let foreign = values
        .replacen(
            "{\"reqif\":{\"header\"",
            "{\"sysml\":{\"imports\":[\"a\"]},\"reqif\":{\"header\"",
            1,
        )
        .replacen(
            "\"VAL-001\":{\"type\"",
            "\"VAL-001\":{\"rst\":{\"line\":3},\"type\"",
            1,
        );
    assert_eq!(
        from_json(foreign.as_bytes()).unwrap_err().code,
        "json_reqif_shape"
    );
    let loss = br#"{"format":"regen.requirements-loss/2","residue":"exclude","text":"refuse","computed":"refuse"}"#;
    let excluding = Context {
        loss: Some(loss),
        ..none()
    };
    assert_eq!(
        string(
            reqif::from_json_checked(foreign.as_bytes(), &excluding, &limits(), &NeverCancel)
                .unwrap()
        ),
        text("reqif/values.canonical.reqif")
    );
    // What is dropped is stated with its address and its policy, for the run's record.
    let stated = regen_formats::Exclusions::default();
    let recording = Context {
        loss: Some(loss),
        excluded: Some(&stated),
        ..none()
    };
    reqif::from_json_checked(foreign.as_bytes(), &recording, &limits(), &NeverCancel).unwrap();
    assert_eq!(
        stated.take(),
        BTreeMap::from([
            ("/sysml".to_owned(), "format-residue-loss".to_owned()),
            (
                "/items/VAL-001/rst".to_owned(),
                "format-residue-loss".to_owned()
            )
        ])
    );
    let refusing = Context { loss: Some(br#"{"format":"regen.requirements-loss/2","residue":"refuse","text":"refuse","computed":"refuse"}"#), ..none() };
    assert_eq!(
        reqif::from_json_checked(foreign.as_bytes(), &refusing, &limits(), &NeverCancel)
            .unwrap_err()
            .code,
        "json_reqif_shape"
    );
    // The writer from a view refuses the same things under its own names.
    let mut read = view(&file("reqif/values.reqif")).unwrap();
    read.items[0].kind.as_mut().unwrap().value = "unknown".to_owned();
    assert_eq!(
        Reqif::from_view(&read, &none(), &limits(), &NeverCancel)
            .unwrap_err()
            .code,
        "view_reqif_reference"
    );
    assert_eq!(
        Reqif::from_view(&View::default(), &none(), &limits(), &NeverCancel)
            .unwrap_err()
            .code,
        "view_reqif_shape"
    );
}

#[test]
fn a_mapping_names_the_text_and_the_title() {
    let source = file("reqif/accepted.reqif");
    let default: Value = serde_json::from_slice(&to_json(&source).unwrap()).unwrap();
    assert_eq!(
        default["items"]["A"],
        serde_json::json!({"type": "req", "text": [{"e": "div", "c": ["A text."]}], "attributes": {"note": "short"}, "reqif": {"last-change": "2026-11-11T10:00:00Z"}})
    );
    let mapping = br#"{"format":"regen.requirements-mapping/1","reqif":{"text_attribute":"Description","title_attribute":"note"}}"#;
    let mapped = Context {
        mapping: Some(mapping),
        ..none()
    };
    let json = reqif::to_json_checked(&source, &mapped, &limits(), &NeverCancel).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&json).unwrap()["items"]["A"],
        serde_json::json!({"type": "req", "title": "short", "attributes": {"ReqIF.Text": "A text."}, "reqif": {"last-change": "2026-11-11T10:00:00Z"}})
    );
    // The same resource reads the view back: the document is the one the default reading writes.
    assert_eq!(
        reqif::from_json_checked(&json, &mapped, &limits(), &NeverCancel).unwrap(),
        normal(&source).unwrap()
    );
    assert_eq!(
        Reqif::serialize(&source, &mapped, &limits(), &NeverCancel).unwrap(),
        normal(&source).unwrap()
    );
    // Read under other names than it was written under, the view does not fit: the title is no attribute of the document.
    assert_eq!(from_json(&json).unwrap_err().code, "json_reqif_reference");
    // Keying items by ReqIF.ForeignID is declared in the mapping contract and not implemented.
    let foreign = Context {
        mapping: Some(br#"{"format":"regen.requirements-mapping/1","identity":"foreign-id"}"#),
        ..none()
    };
    assert_eq!(
        Reqif::to_view(&source, &foreign, &limits(), &NeverCancel)
            .unwrap_err()
            .code,
        "requirements_mapping"
    );
    // Another mapping resource is not this format's.
    let records = Context {
        mapping: Some(br#"{"format":"regen.records-mapping/1"}"#),
        ..none()
    };
    assert_eq!(
        Reqif::serialize(&source, &records, &limits(), &NeverCancel).unwrap(),
        normal(&source).unwrap()
    );
}

#[test]
fn the_value_relation_compares_values_and_not_spelling() {
    let accepted = text("reqif/accepted.reqif");
    let with = |text: &str| accepted.replacen("<xhtml:div>A text.</xhtml:div>", text, 1);
    let same = |left: &str, right: &str| equal(left.as_bytes(), right.as_bytes());
    // Spelling: prefixes, quotes, comments, attribute order, white space between elements.
    let respelled = accepted
        .replace("xmlns:xhtml=", "xmlns:unused='urn:u' xmlns:h=")
        .replace("xhtml:", "h:")
        .replace("<SPEC-OBJECTS>", "<!-- objects --><SPEC-OBJECTS>")
        .replace(
            "IDENTIFIER=\"B\" LAST-CHANGE=\"2026-11-11T10:00:00Z\"",
            "LAST-CHANGE='2026-11-11T10:00:00Z'   IDENTIFIER='B'",
        );
    assert!(respelled != accepted && same(&accepted, &respelled));
    // XML white space in XHTML is collapsed outside pre, and compared exactly inside.
    assert!(same(
        &with("<xhtml:div>A   text.</xhtml:div>"),
        &with("<xhtml:div>A\n\ttext.</xhtml:div>")
    ));
    assert!(!same(
        &with("<xhtml:div>A text.</xhtml:div>"),
        &with("<xhtml:div>Atext.</xhtml:div>")
    ));
    assert!(same(
        &with("<xhtml:div><xhtml:p>A  b</xhtml:p></xhtml:div>"),
        &with("<xhtml:div><xhtml:p>A b</xhtml:p></xhtml:div>")
    ));
    assert!(!same(
        &with("<xhtml:div><xhtml:pre>A  b</xhtml:pre></xhtml:div>"),
        &with("<xhtml:div><xhtml:pre>A b</xhtml:pre></xhtml:div>")
    ));
    // Values: a string, a timestamp, an identifier, the order of two items.
    assert!(!same(
        &accepted,
        &accepted.replace("THE-VALUE=\"short\"", "THE-VALUE=\"shor t\"")
    ));
    assert!(!same(
        &accepted,
        &accepted.replace("THE-VALUE=\"short\"", "THE-VALUE=\"Short\"")
    ));
    assert!(
        !same(
            &accepted,
            &accepted.replacen("2026-11-11T10:00:00Z", "2026-11-11T09:00:00-01:00", 1)
        ),
        "timestamps are compared by lexeme"
    );
    assert!(!same(
        &accepted,
        &accepted.replace("IDENTIFIER=\"h\"", "IDENTIFIER=\"header\"")
    ));
    // With trivia significant, only the same bytes are equal.
    let mut strict = common::policy();
    strict.trivia = regen_core::contracts::EquivalencePolicyTrivia::Significant;
    assert!(
        !Reqif::compare(
            accepted.as_bytes(),
            respelled.as_bytes(),
            &none(),
            &strict,
            &limits(),
            &NeverCancel
        )
        .unwrap()
    );
    assert!(
        Reqif::compare(
            accepted.as_bytes(),
            accepted.as_bytes(),
            &none(),
            &strict,
            &limits(),
            &NeverCancel
        )
        .unwrap()
    );
    // The shared entry reaches the same relation.
    assert!(
        regen_formats::compare(
            Profile::Reqif,
            accepted.as_bytes(),
            respelled.as_bytes(),
            &common::policy(),
            &limits(),
            &NeverCancel
        )
        .unwrap()
    );
    assert_eq!(
        regen_formats::serialize(
            Profile::Reqif,
            respelled.as_bytes(),
            &limits(),
            &NeverCancel,
            true
        )
        .unwrap(),
        normal(accepted.as_bytes()).unwrap()
    );
}

#[test]
fn a_reqif_file_is_read_as_reqif_or_not_at_all() {
    assert!(Profile::Reqif.available() && Profile::Reqif.id() == "reqif12-xsd20110401-utf8");
    // Well-formed XML that is no ReqIF is refused; nothing reads it as generic XML.
    for other in [
        "<html xmlns=\"http://www.w3.org/1999/xhtml\"><body><script>alert(1)</script></body></html>",
        "<REQ-IF/>",
        "<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
        "<rss version=\"2.0\"><channel/></rss>",
    ] {
        assert_eq!(refused(other.as_bytes()).code, "reqif_schema", "{other}");
    }
    // What a value addresses is data: it is carried as a string and nothing is opened, whatever it names.
    let accepted = text("reqif/accepted.reqif");
    let pointed = accepted.replacen("<xhtml:div>A text.</xhtml:div>", "<xhtml:div><xhtml:object data=\"file:///etc/passwd\" type=\"text/plain\">no</xhtml:object><xhtml:a href=\"javascript:alert(1)\">x</xhtml:a></xhtml:div>", 1)
        .replacen("<REQ-IF xmlns=", "<REQ-IF xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:schemaLocation=\"http://www.omg.org/spec/ReqIF/20110401/reqif.xsd file:///nonexistent/reqif.xsd\" xmlns=", 1);
    let read = view(pointed.as_bytes()).unwrap();
    let Some(nodes) = &read.items[0].text else {
        panic!("no text")
    };
    let requirements::view::TextNode::Element { children, .. } = &nodes[0] else {
        panic!("no div")
    };
    let attributes: Vec<(String, String)> = children
        .iter()
        .filter_map(|child| match child {
            requirements::view::TextNode::Element { attributes, .. } => Some(
                attributes
                    .iter()
                    .map(|(name, value)| (name.value.clone(), value.value.clone())),
            ),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(
        attributes,
        [
            ("data", "file:///etc/passwd"),
            ("type", "text/plain"),
            ("href", "javascript:alert(1)")
        ]
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
    );
    assert!(string(to_json(pointed.as_bytes()).unwrap()).contains("\"schema-location\":\"http://www.omg.org/spec/ReqIF/20110401/reqif.xsd file:///nonexistent/reqif.xsd\""));
    // The view keeps what the item is: a title is plain or marked, a placed item is an item.
    let full = view(&file("reqif/full.reqif")).unwrap();
    assert!(
        matches!(&full.items[0].title, Some(Title::Plain(title)) if title.value == "Rich requirement")
            && matches!(&full.items[1].title, Some(Title::Marked(_)))
            && matches!(&full.items[2].title, Some(Title::Plain(title)) if title.value == "Chapter one")
    );
    assert!(
        matches!(&full.documents[0].outline[0].content, Content::Item(item) if item.value == "FULL-H01")
            && full.documents[0].outline[0].outline.len() == 2
            && full.documents[1].outline.is_empty()
    );
    // Bounds: a hierarchy deeper than the reader's depth is a limit, not a crash.
    let nested = |depth: usize| {
        let open: String = (0..depth).map(|level| format!("<CHILDREN><SPEC-HIERARCHY IDENTIFIER=\"n{level}\" LAST-CHANGE=\"2026-11-11T10:00:00Z\"><OBJECT><SPEC-OBJECT-REF>A</SPEC-OBJECT-REF></OBJECT>")).collect();
        accepted.replacen("</SPEC-RELATIONS>", &format!("</SPEC-RELATIONS><SPECIFICATIONS><SPECIFICATION IDENTIFIER=\"S\" LAST-CHANGE=\"2026-11-11T10:00:00Z\">{open}{}<TYPE><SPECIFICATION-TYPE-REF>st</SPECIFICATION-TYPE-REF></TYPE></SPECIFICATION></SPECIFICATIONS>", "</SPEC-HIERARCHY></CHILDREN>".repeat(depth)), 1)
            .replacen("<SPEC-RELATION-TYPE IDENTIFIER=\"rt\"", "<SPECIFICATION-TYPE IDENTIFIER=\"st\" LAST-CHANGE=\"2026-11-11T10:00:00Z\" LONG-NAME=\"s\"/><SPEC-RELATION-TYPE IDENTIFIER=\"rt\"", 1)
    };
    // REQ-IF, CORE-CONTENT, REQ-IF-CONTENT, SPECIFICATIONS, SPECIFICATION, two a level, OBJECT and its reference: 7 + 2n.
    let deep = nested(28);
    assert_eq!(view(deep.as_bytes()).unwrap().documents[0].outline.len(), 1);
    assert_eq!(
        normal(&normal(deep.as_bytes()).unwrap()).unwrap(),
        normal(deep.as_bytes()).unwrap()
    );
    let error = view(nested(29).as_bytes()).unwrap_err();
    assert_eq!(
        (error.code, error.disposition),
        ("limit_exceeded", Disposition::LimitExceeded)
    );
    let mut small = limits();
    small.memory_bytes = 16 * 1024;
    assert_eq!(
        Reqif::to_view(&file("reqif/full.reqif"), &none(), &small, &NeverCancel)
            .unwrap_err()
            .code,
        "limit_exceeded"
    );
}

/// The schema validator's verdict on a document: `xmllint` with the normative `reqif.xsd`, its driver and the
/// XHTML modules behind a local catalog. Another parser and the schema itself; it says nothing about the view.
fn schema_valid(name: &str, bytes: &[u8]) -> bool {
    let path =
        std::env::temp_dir().join(format!("regen-reqif-{}-{name}.reqif", std::process::id()));
    std::fs::write(&path, bytes).unwrap();
    let reference = engine::run("xmllint-reqif", &path, &[]);
    let _ = std::fs::remove_file(&path);
    assert_eq!(reference.origin(), "engine:xmllint-reqif 20110401");
    reference.json()["valid"].as_bool().expect("a verdict")
}
/// The refusals that are the profile's own boundary: the schema validator passes the document and the profile does
/// not. They are of three sorts. What the schema states and libxml2 does not check: a `LOCAL-REF` without its
/// element (`xsd:IDREF`) and the fixed value of `xml:space`. What the schema cannot state and the view cannot hold: a
/// reference to an element of another kind, two values of one definition, two relations of one type between the
/// same items. And the XML the profile does not read: a document type, version 1.1, an encoding other than UTF-8.
const BOUNDARY: [&str; 8] = [
    "reqif_value",
    "reqif_reference",
    "reqif_xhtml",
    "reqif_relation_duplicate",
    "xml_doctype",
    "xml_encoding",
    "xml_version",
    "xml_namespace",
];

#[test]
#[ignore = "reference engines are pinned, not installed: run python3 scripts/reference_engines.py prepare, then this test with --ignored"]
fn the_schema_validator_agrees_with_what_is_read_and_written() {
    assert!(!engine::PREPARED.is_empty());
    // What the profile reads is valid against the schema, and so is everything it writes.
    for name in CORPUS.into_iter().chain([
        "reqif/nonfinite.reqif",
        "reqif/values.canonical.reqif",
        "reqif/minimal.canonical.reqif",
    ]) {
        let source = file(name);
        assert!(
            schema_valid("read", &source),
            "{name}: read by the profile and invalid against the schema"
        );
        assert!(
            schema_valid("written", &normal(&source).unwrap()),
            "{name}: written by the profile and invalid against the schema"
        );
    }
    // What the schema refuses, the profile refuses; what the profile alone refuses is one of its stated boundaries.
    let accepted = text("reqif/accepted.reqif");
    let mut inputs: Vec<(String, Vec<u8>)> = changes()
        .into_iter()
        .map(|(code, what, from, to)| {
            (
                format!("{code}: {what}"),
                accepted.replacen(from, &to, 1).into_bytes(),
            )
        })
        .collect();
    for entry in std::fs::read_dir(inputs_dir()).unwrap() {
        let path = entry.unwrap().path();
        if path
            .extension()
            .is_some_and(|extension| extension == "reqif")
        {
            inputs.push((
                path.file_name().unwrap().to_string_lossy().into_owned(),
                std::fs::read(&path).unwrap(),
            ));
        }
    }
    let (mut both, mut boundary) = (0, BTreeMap::new());
    for (name, bytes) in &inputs {
        let (valid, read) = (schema_valid("case", bytes), view(bytes));
        match (valid, read) {
            (true, Ok(_)) => panic!("{name}: a refusal case is read"),
            (false, Ok(_)) => panic!("{name}: the schema refuses what the profile reads"),
            (false, Err(_)) => both += 1,
            (true, Err(error)) => {
                assert!(
                    BOUNDARY.contains(&error.code),
                    "{name}: valid against the schema and refused with {}, which is no stated boundary",
                    error.code
                );
                eprintln!(
                    "valid against the schema, refused by the profile with {}: {name}: {}",
                    error.code, error.message
                );
                *boundary.entry(error.code).or_insert(0usize) += 1;
            }
        }
    }
    eprintln!(
        "{} refusal cases: {both} refused by the schema too, {boundary:?} refused by the profile alone",
        inputs.len()
    );
    assert!(both > 40 && !boundary.is_empty());
}
fn inputs_dir() -> PathBuf {
    inputs().join("reqif/refused")
}

/// Every leaf the engine states is at the same address of the profile's view with the same value; the view holds more
/// (the residue). XHTML is compared as its character content: the engine's script keeps white space between elements
/// that the profile reads as spelling, and spells a plain value as a text.
fn within(found: &Value, mine: &Value, at: &str, differences: &mut Vec<String>) {
    fn characters(value: &Value, out: &mut String) {
        match value {
            Value::String(run) => out.extend(run.chars().filter(|c| !c.is_whitespace())),
            Value::Array(nodes) => nodes.iter().for_each(|node| characters(node, out)),
            Value::Object(node) => {
                if let Some(children) = node.get("c") {
                    characters(children, out)
                }
            }
            _ => {}
        }
    }
    let text = |value: &Value| {
        let mut out = String::new();
        characters(value, &mut out);
        out
    };
    let rich = |value: &Value| {
        value
            .as_array()
            .is_some_and(|nodes| nodes.iter().any(Value::is_object))
    };
    if rich(found) || rich(mine) {
        if text(found) != text(mine) {
            differences.push(format!(
                "{at}: text {:?} against {:?}",
                text(found),
                text(mine)
            ));
        }
        return;
    }
    match (found, mine) {
        (Value::Object(members), _) => {
            for (key, value) in members {
                match mine.get(key) {
                    Some(other) => within(value, other, &format!("{at}/{key}"), differences),
                    None => differences.push(format!("{at}/{key}: only the engine states it")),
                }
            }
        }
        (Value::Array(items), Value::Array(others)) if items.len() == others.len() => {
            for (ordinal, value) in items.iter().enumerate() {
                within(
                    value,
                    &others[ordinal],
                    &format!("{at}/{ordinal}"),
                    differences,
                );
            }
        }
        (leaf, other) => {
            if leaf != other {
                differences.push(format!("{at}: {leaf} against {other}"));
            }
        }
    }
}
#[test]
#[ignore = "reference engines are pinned, not installed: run python3 scripts/reference_engines.py prepare, then this test with --ignored"]
fn the_reqif_parser_agrees_on_items_links_and_outline() {
    // The strictdoc parser (on lxml) with its own object model; the reshaping script is ReGen's and shares this
    // package's reading of the view, so agreement here is about parsing and not about what the view should be.
    // What the engine and its script do not read, observed by running them, each on a document valid against the schema:
    // values.reqif binds the ReqIF namespace to a prefix ("Expected root tag to be REQ-IF"), so it is given the normal
    // form, which holds the same values; full.reqif holds a comment between two relations (an assertion in the relation
    // parser) and, in its normal form too, XHTML with xml:lang that the script cannot parse again. It is left out here:
    // the files of other tools in `upstream_reqif_tools.rs` are the agreement on inputs this package did not write.
    for name in CORPUS
        .into_iter()
        .filter(|name| *name != "reqif/full.reqif")
    {
        let given =
            std::env::temp_dir().join(format!("regen-reqif-{}-parser.reqif", std::process::id()));
        std::fs::write(
            &given,
            if name == "reqif/values.reqif" {
                normal(&file(name)).unwrap()
            } else {
                file(name)
            },
        )
        .unwrap();
        let reference = engine::run("reqif", &given, &[]);
        let _ = std::fs::remove_file(&given);
        assert_eq!(reference.origin(), "engine:reqif 0.1.0");
        let (found, mine): (Value, Value) = (
            reference.json(),
            serde_json::from_slice(&to_json(&file(name)).unwrap()).unwrap(),
        );
        let mut differences = Vec::new();
        within(&found, &mine, "", &mut differences);
        // The same items, the same links, the same documents: nothing the engine found is missing and nothing is added.
        let members = |value: &Value, key: &str| {
            value
                .get(key)
                .and_then(Value::as_object)
                .map(|members| members.keys().cloned().collect::<BTreeSet<_>>())
                .unwrap_or_default()
        };
        assert_eq!(
            members(&found, "items"),
            members(&mine, "items"),
            "{name}: items"
        );
        assert_eq!(
            found
                .get("documents")
                .and_then(Value::as_array)
                .map(Vec::len),
            mine.get("documents")
                .and_then(Value::as_array)
                .map(Vec::len),
            "{name}: documents"
        );
        let triples =
            |value: &Value| {
                value
                    .get("links")
                    .and_then(Value::as_object)
                    .into_iter()
                    .flatten()
                    .flat_map(|(kind, sources)| {
                        sources
                            .as_object()
                            .unwrap()
                            .iter()
                            .flat_map(move |(source, targets)| {
                                targets.as_object().unwrap().keys().map(move |target| {
                                    (kind.clone(), source.clone(), target.clone())
                                })
                            })
                    })
                    .collect::<BTreeSet<_>>()
            };
        assert_eq!(triples(&found), triples(&mine), "{name}: links");
        assert!(differences.is_empty(), "{name}: {differences:#?}");
    }
}

#[test]
fn changed_documents_are_read_or_refused_and_never_panic() {
    // The same deterministic changes as for the XML reader, here on documents the profile reads: whatever a change does
    // to the structure, the answer is a view or one typed refusal of the profile, and a view is written and read back.
    struct Sequence(u64);
    impl Sequence {
        fn next(&mut self, below: usize) -> usize {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((self.0 >> 33) as usize) % below.max(1)
        }
    }
    let known = [
        "utf8",
        "xml_encoding",
        "xml_version",
        "xml_syntax",
        "xml_doctype",
        "xml_entity",
        "xml_namespace",
        "xml_character",
        "reqif_schema",
        "reqif_version",
        "reqif_identifier",
        "reqif_reference",
        "reqif_value",
        "reqif_xhtml",
        "reqif_relation_duplicate",
        "limit_exceeded",
    ];
    let (mut random, mut read, mut refusals) = (Sequence(20261111), 0, BTreeMap::new());
    // Changes that keep the document well-formed reach the profile's own rules: one token replaced by another.
    let tokens = [
        "IDENTIFIER",
        "LONG-NAME",
        "LAST-CHANGE",
        "SPEC-OBJECT",
        "SPEC-RELATION",
        "VALUES",
        "TYPE",
        "-REF",
        "xhtml:div",
        "xhtml:p",
        "true",
        "false",
        "2026",
        "ot.requirement",
        "FULL-R01",
        "dt.",
        "ad.r.",
        "ev.",
        "MULTI-VALUED",
        "THE-VALUE",
        "DEFINITION",
        "CHILDREN",
        "OBJECT",
        "SOURCE",
        "TARGET",
        "5",
        "-",
    ];
    for name in ["reqif/full.reqif", "reqif/values.reqif", "lock.reqif"] {
        let source = text(name);
        for round in 0..400 {
            let changed = if round % 2 == 0 {
                let (from, to) = (
                    tokens[random.next(tokens.len())],
                    tokens[random.next(tokens.len())],
                );
                let places: Vec<usize> = source.match_indices(from).map(|(at, _)| at).collect();
                if places.is_empty() {
                    continue;
                }
                let at = places[random.next(places.len())];
                format!("{}{to}{}", &source[..at], &source[at + from.len()..]).into_bytes()
            } else {
                let mut bytes = source.clone().into_bytes();
                let at = random.next(bytes.len());
                let end = (at + random.next(40)).min(bytes.len());
                if random.next(2) == 0 {
                    bytes.drain(at..end);
                } else {
                    let copy = bytes[at..end].to_vec();
                    bytes.splice(at..at, copy);
                }
                bytes
            };
            match view(&changed) {
                Ok(_) => {
                    let written = normal(&changed).unwrap();
                    assert_eq!(normal(&written).unwrap(), written, "{name}, round {round}");
                    read += 1;
                }
                Err(error) => {
                    assert!(
                        known.contains(&error.code)
                            && matches!(
                                error.disposition,
                                Disposition::InvalidInput | Disposition::LimitExceeded
                            ),
                        "{name}, round {round}: {error:?}"
                    );
                    *refusals.entry(error.code).or_insert(0usize) += 1;
                }
            }
        }
    }
    assert!(
        read > 20 && refusals.len() >= 6,
        "read {read}, refused {refusals:?}"
    );
    // The same for the JSON a view is read from: a view is written, or the conversion or the JSON profile refuses.
    let (mut written, mut refused) = (0, BTreeMap::new());
    for name in ["reqif/values.json", "lock.reqif.json", "reqif/rich.json"] {
        let source = text(name);
        let source = source.trim_end();
        let pieces = [
            "\"",
            ":",
            ",",
            "{",
            "}",
            "[",
            "]",
            "true",
            "null",
            "7",
            "\"type\"",
            "\"reqif\"",
            "\"identifier\"",
            "\"last-change\"",
            "\"kind\"",
            "xhtml",
            "string",
            "\"e\"",
            "\"c\"",
        ];
        for _ in 0..400 {
            let (from, to) = (
                pieces[random.next(pieces.len())],
                pieces[random.next(pieces.len())],
            );
            let places: Vec<usize> = source.match_indices(from).map(|(at, _)| at).collect();
            if places.is_empty() {
                continue;
            }
            let at = places[random.next(places.len())];
            let changed = format!("{}{to}{}", &source[..at], &source[at + from.len()..]);
            match from_json(changed.as_bytes()) {
                Ok(output) => {
                    assert!(view(&output).is_ok());
                    written += 1;
                }
                Err(error) => {
                    assert!(
                        error.code.starts_with("json_reqif_")
                            && error.disposition == Disposition::Unsupported
                            || error.disposition == Disposition::InvalidInput,
                        "{name}: {error:?}"
                    );
                    *refused.entry(error.code).or_insert(0usize) += 1;
                }
            }
        }
    }
    assert!(
        written > 0 && refused.len() >= 4,
        "written {written}, refused {refused:?}"
    );
}

#[test]
fn a_schema_valid_document_reads_whatever_it_names_and_bounds() {
    let accepted = text("reqif/accepted.reqif");
    let read = |source: &str| -> Value {
        // What is read is written, the normal form is a fixed point, and the JSON returns it.
        let written = normal(source.as_bytes())
            .unwrap_or_else(|error| panic!("{}: {}", error.code, error.message));
        assert_eq!(normal(&written).unwrap(), written);
        let json = to_json(source.as_bytes()).unwrap();
        assert_eq!(from_json(&json).unwrap(), written);
        assert!(equal(source.as_bytes(), &written));
        serde_json::from_slice(&json).unwrap()
    };
    // A spec type without a LONG-NAME is keyed by its identifier, and says so; nothing is invented for it.
    let unnamed = accepted.replacen(" LONG-NAME=\"req\"", "", 1);
    let view = read(&unnamed);
    assert_eq!(view["items"]["A"]["type"], "ot");
    let entry = &view["reqif"]["types"]["spec-object"]["ot"];
    assert_eq!(
        (
            &entry["identifier"],
            &entry["keyed-by"],
            entry.get("long-name")
        ),
        (&Value::from("ot"), &Value::from("identifier"), None)
    );
    let written = string(normal(unnamed.as_bytes()).unwrap());
    assert!(
        !written.contains("LONG-NAME=\"ot\"") && !written.contains("LONG-NAME=\"req\""),
        "{written}"
    );
    // Two definitions of one type with one name: both keyed by identifier, the name kept; neither is the item's text.
    let repeated = accepted.replacen("LONG-NAME=\"note\"", "LONG-NAME=\"ReqIF.Text\"", 1);
    let view = read(&repeated);
    assert_eq!(
        (
            view["items"]["A"].get("text"),
            &view["items"]["A"]["attributes"]["ad.s"],
            view["items"]["A"]["attributes"].as_object().unwrap().len()
        ),
        (None, &Value::from("short"), 2)
    );
    let definitions = &view["reqif"]["types"]["spec-object"]["req"]["attributes"];
    assert_eq!(
        definitions["ad.x"],
        serde_json::json!({"kind": "xhtml", "identifier": "ad.x", "keyed-by": "identifier", "last-change": "2026-11-11T10:00:00Z", "long-name": "ReqIF.Text", "datatype": "dt.x"})
    );
    assert_eq!(
        string(normal(repeated.as_bytes()).unwrap())
            .matches("LONG-NAME=\"ReqIF.Text\"")
            .count(),
        2
    );
    // An empty name, a name another element of the scope has as its identifier, and two types of a class with one name.
    let view = read(&accepted.replacen("LONG-NAME=\"links\"", "LONG-NAME=\"\"", 1));
    assert_eq!(
        view["reqif"]["types"]["spec-relation"]["rt"]["long-name"],
        ""
    );
    assert!(view["links"]["rt"]["A"]["B"].is_object());
    let view = read(&accepted.replacen("LONG-NAME=\"note\"", "LONG-NAME=\"ad.x\"", 1));
    assert_eq!(
        view["items"]["A"]["attributes"],
        serde_json::json!({"ad.s": "short"})
    );
    assert_eq!(
        view["items"]["A"]["text"],
        serde_json::json!([{"e": "div", "c": ["A text."]}]),
        "the other definition keeps its name"
    );
    let view = read(&accepted.replacen("<SPEC-RELATION-TYPE IDENTIFIER=\"rt\"", "<SPEC-OBJECT-TYPE IDENTIFIER=\"o2\" LAST-CHANGE=\"2026-11-11T10:00:00Z\" LONG-NAME=\"req\"/><SPEC-RELATION-TYPE IDENTIFIER=\"rt\"", 1));
    assert_eq!(
        view["reqif"]["types"]["spec-object"]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect::<BTreeSet<_>>(),
        ["o2", "ot"].into()
    );
    assert_eq!(view["items"]["A"]["type"], "ot");
    // The text of an item is recognised by a LONG-NAME: an identifier that reads ReqIF.Text is no name.
    let view = read(
        &accepted
            .replacen(" LONG-NAME=\"ReqIF.Text\"", "", 1)
            .replace("ad.x", "ReqIF.Text"),
    );
    assert_eq!(
        (
            view["items"]["A"].get("text"),
            view["items"]["A"]["attributes"]
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect::<BTreeSet<_>>()
        ),
        (None, ["ReqIF.Text", "note"].into())
    );
    // An enumeration value without a name (as one tool exports them) is named by its identifier.
    let values = text("reqif/values.reqif").replacen(" LONG-NAME=\"high\"", "", 1);
    let view = read(&values);
    assert_eq!(
        (
            &view["items"]["VAL-001"]["attributes"]["level"],
            &view["items"]["VAL-001"]["attributes"]["levels"]
        ),
        (
            &Value::from("ev-high"),
            &serde_json::json!(["ev-high", "low"])
        )
    );
    // A string longer than its datatype allows is the string the document states.
    let view = read(&accepted.replacen(
        "THE-VALUE=\"short\"",
        "THE-VALUE=\"longer than ten characters\"",
        1,
    ));
    assert_eq!(
        view["items"]["A"]["attributes"]["note"],
        "longer than ten characters"
    );
    // class, id and headers are attributes like the others; an id is an identifier of the document.
    let marked = accepted.replacen("<xhtml:div>A text.</xhtml:div>", "<xhtml:div class=\"note\" id=\"d1\"><xhtml:table><xhtml:tr><xhtml:th id=\"h1\">H</xhtml:th><xhtml:td headers=\"h1\">A</xhtml:td></xhtml:tr></xhtml:table></xhtml:div>", 1);
    let view = read(&marked);
    assert_eq!(
        (
            &view["items"]["A"]["text"][0]["class"],
            &view["items"]["A"]["text"][0]["id"]
        ),
        (&Value::from("note"), &Value::from("d1"))
    );
    let json = string(to_json(marked.as_bytes()).unwrap());
    for (from, to) in [
        ("\"id\":\"d1\"", "\"id\":\"h1\""),
        ("\"id\":\"d1\"", "\"id\":\"B\""),
        ("\"id\":\"d1\"", "\"id\":\"d 1\""),
    ] {
        assert_eq!(
            from_json(json.replacen(from, to, 1).as_bytes())
                .unwrap_err()
                .code,
            "json_reqif_identifier",
            "{to}"
        );
    }
    // The flag is held to the key when a view is written. Without it the key is the name: another document, whose type
    // states the name ot. With it the key is the identifier, and the name the entry states cannot serve.
    let json = string(to_json(unnamed.as_bytes()).unwrap());
    assert!(json.contains("\"keyed-by\":\"identifier\","), "{json}");
    let named = string(
        from_json(
            json.replacen("\"keyed-by\":\"identifier\",", "", 1)
                .as_bytes(),
        )
        .unwrap(),
    );
    assert!(named.contains("<SPEC-OBJECT-TYPE IDENTIFIER=\"ot\" LONG-NAME=\"ot\" LAST-CHANGE=\"2026-11-11T10:00:00Z\">"), "{named}");
    assert_eq!(
        from_json(
            json.replacen("\"keyed-by\":\"identifier\"", "\"keyed-by\":\"name\"", 1)
                .as_bytes()
        )
        .unwrap_err()
        .code,
        "json_reqif_shape"
    );
    assert_eq!(
        from_json(
            json.replacen(
                "\"keyed-by\":\"identifier\",",
                "\"keyed-by\":\"identifier\",\"long-name\":\"usable\",",
                1
            )
            .as_bytes()
        )
        .unwrap_err()
        .code,
        "json_reqif_shape",
        "a name that can serve is the key"
    );
    let json = string(to_json(accepted.as_bytes()).unwrap());
    assert_eq!(
        from_json(
            json.replacen(
                "\"identifier\":\"ot\",",
                "\"identifier\":\"ot\",\"keyed-by\":\"identifier\",",
                1
            )
            .as_bytes()
        )
        .unwrap_err()
        .code,
        "json_reqif_shape",
        "a key that is a name is no identifier"
    );
    assert_eq!(
        from_json(
            json.replacen(
                "\"note\":{\"kind\":\"string\"",
                "\"ad.x\":{\"kind\":\"string\"",
                1
            )
            .as_bytes()
        )
        .unwrap_err()
        .code,
        "json_reqif_shape",
        "a name another definition has as its identifier is no key"
    );
}

/// The fixtures of references that name no element of the document, one a case of the view.
const UNRESOLVED: [&str; 4] = [
    "reqif/unresolved-definition.reqif",
    "reqif/unresolved-type.reqif",
    "reqif/unresolved-relation-type.reqif",
    "reqif/unresolved-object.reqif",
];
#[test]
fn a_reference_without_its_element_is_carried_and_listed() {
    // Each reads, is written as it was read, and returns through JSON.
    for name in UNRESOLVED {
        let source = file(name);
        let written = normal(&source)
            .unwrap_or_else(|error| panic!("{name}: {}: {}", error.code, error.message));
        assert_eq!(
            normal(&written).unwrap(),
            written,
            "{name}: normalization is idempotent"
        );
        assert!(
            equal(&source, &written),
            "{name}: the normal form holds the same values"
        );
        let json = to_json(&source).unwrap();
        assert_eq!(
            from_json(&json).unwrap(),
            written,
            "{name}: JSON and back is the normal form"
        );
        assert_eq!(to_json(&written).unwrap(), json, "{name}");
    }
    let json =
        |bytes: &[u8]| -> Value { serde_json::from_slice(&to_json(bytes).unwrap()).unwrap() };
    // A value whose definition is missing is one unit under that identifier in the item's residue, not an attribute.
    let view = json(&file("reqif/unresolved-definition.reqif"));
    assert_eq!(
        view["reqif"]["unresolved"],
        serde_json::json!({"ad.gone": "ATTRIBUTE-DEFINITION-STRING-REF", "ad.gone-x": "ATTRIBUTE-DEFINITION-XHTML-REF"})
    );
    assert_eq!(
        view["items"]["A"]["attributes"],
        serde_json::json!({"note": "short"})
    );
    let units = &view["items"]["A"]["reqif"]["values"];
    assert_eq!(
        units["ad.gone"],
        "<ATTRIBUTE-VALUE-STRING THE-VALUE=\"exported without its definition\"><DEFINITION><ATTRIBUTE-DEFINITION-STRING-REF>ad.gone</ATTRIBUTE-DEFINITION-STRING-REF></DEFINITION></ATTRIBUTE-VALUE-STRING>"
    );
    assert!(units["ad.gone-x"].as_str().unwrap().starts_with(
        "<ATTRIBUTE-VALUE-XHTML><THE-VALUE><xhtml:div>A <xhtml:b>rich</xhtml:b> note.</xhtml:div>"
    ));
    // An object whose type is missing has that identifier as its type, and its values are units.
    let view = json(&file("reqif/unresolved-type.reqif"));
    assert_eq!(
        view["reqif"]["unresolved"],
        serde_json::json!({"ad.weight": "ATTRIBUTE-DEFINITION-INTEGER-REF", "ot.gone": "SPEC-OBJECT-TYPE-REF"})
    );
    assert_eq!(
        (
            &view["items"]["B"]["type"],
            view["items"]["B"].get("attributes")
        ),
        (&Value::from("ot.gone"), None)
    );
    assert!(
        view["items"]["B"]["reqif"]["values"]["ad.weight"]
            .as_str()
            .unwrap()
            .starts_with("<ATTRIBUTE-VALUE-INTEGER THE-VALUE=\"7\">")
    );
    assert!(
        view["reqif"]["types"]["spec-object"]
            .get("ot.gone")
            .is_none()
    );
    // A relation whose type is missing is a link of that identifier.
    let view = json(&file("reqif/unresolved-relation-type.reqif"));
    assert_eq!(
        view["reqif"]["unresolved"],
        serde_json::json!({"rt.gone": "SPEC-RELATION-TYPE-REF"})
    );
    assert!(view["links"]["rt.gone"]["A"]["B"].is_object());
    // A node whose object is missing places that identifier, which is no item.
    let view = json(&file("reqif/unresolved-object.reqif"));
    assert_eq!(
        view["reqif"]["unresolved"],
        serde_json::json!({"A.gone": "SPEC-OBJECT-REF"})
    );
    assert_eq!(
        view["documents"][0]["outline"][0]["outline"][0]["item"],
        "A.gone"
    );
    assert!(view["items"].get("A.gone").is_none());
    // What a record counts: references, not identifiers.
    assert_eq!(
        UNRESOLVED.map(
            |name| reqif::unresolved_references(&file(name), &limits(), &NeverCancel).unwrap()
        ),
        [2, 2, 1, 1]
    );
    assert_eq!(
        reqif::unresolved_references(&file("reqif/accepted.reqif"), &limits(), &NeverCancel)
            .unwrap(),
        0
    );
    // A name that is an unresolved identifier does not key: the type is keyed by its identifier.
    let renamed = text("reqif/unresolved-relation-type.reqif").replacen(
        "LONG-NAME=\"links\"",
        "LONG-NAME=\"rt.gone\"",
        1,
    );
    assert_eq!(
        json(renamed.as_bytes())["reqif"]["types"]["spec-relation"]["rt"]["keyed-by"],
        "identifier"
    );
    // An enumeration value naming a value its datatype does not hold is a unit under the definition's key.
    let values = text("reqif/values.reqif").replacen(
        "<rif:ENUM-VALUE-REF>ev-high</rif:ENUM-VALUE-REF>",
        "<rif:ENUM-VALUE-REF>ev-gone</rif:ENUM-VALUE-REF>",
        1,
    );
    let view = json(values.as_bytes());
    assert_eq!(
        view["reqif"]["unresolved"],
        serde_json::json!({"ev-gone": "ENUM-VALUE-REF"})
    );
    assert!(
        view["items"]["VAL-001"]["attributes"]
            .get("level")
            .is_none()
    );
    assert!(
        view["items"]["VAL-001"]["reqif"]["values"]["level"]
            .as_str()
            .unwrap()
            .contains("ev-gone")
    );
    let written = normal(values.as_bytes()).unwrap();
    assert_eq!(
        from_json(&to_json(values.as_bytes()).unwrap()).unwrap(),
        written
    );
    assert_eq!(normal(&written).unwrap(), written);
    // The writer reproduces a reference without its element only where the view lists it, and lists nothing else.
    let json = string(to_json(&file("reqif/unresolved-definition.reqif")).unwrap());
    for (from, to, code, what) in [
        (
            "\"ad.gone\":\"ATTRIBUTE-DEFINITION-STRING-REF\",",
            "",
            "json_reqif_reference",
            "a reference the view does not list",
        ),
        (
            "\"ad.gone-x\":\"ATTRIBUTE-DEFINITION-XHTML-REF\"}",
            "\"ad.gone-x\":\"ATTRIBUTE-DEFINITION-XHTML-REF\",\"zz\":\"SPEC-OBJECT-REF\"}",
            "json_reqif_shape",
            "an entry no reference names",
        ),
        (
            "\"ad.gone-x\":\"ATTRIBUTE-DEFINITION-XHTML-REF\"}",
            "\"ad.gone-x\":\"ATTRIBUTE-DEFINITION-XHTML-REF\",\"ot\":\"SPEC-OBJECT-TYPE-REF\"}",
            "json_reqif_reference",
            "an entry that is an element of the document",
        ),
        (
            "\"ad.gone-x\":\"ATTRIBUTE-DEFINITION-XHTML-REF\"}",
            "\"ad.gone-x\":\"NO-SUCH-REF\"}",
            "json_reqif_shape",
            "an entry that names no reference element",
        ),
        (
            "<ATTRIBUTE-DEFINITION-STRING-REF>ad.gone</ATTRIBUTE-DEFINITION-STRING-REF>",
            "<ATTRIBUTE-DEFINITION-STRING-REF>ad.s</ATTRIBUTE-DEFINITION-STRING-REF>",
            "json_reqif_value",
            "a unit whose definition is another",
        ),
        (
            "<DEFINITION>",
            "<DEFINITION >",
            "json_reqif_value",
            "a unit not in canonical spelling",
        ),
        (
            "<ATTRIBUTE-VALUE-STRING THE-VALUE=",
            "<ATTRIBUTE-VALUE-INTEGER THE-VALUE=",
            "json_reqif_value",
            "a unit of another kind than its reference",
        ),
    ] {
        assert!(json.contains(from), "{what}: {from}");
        assert_eq!(
            from_json(json.replacen(from, to, 1).as_bytes())
                .unwrap_err()
                .code,
            code,
            "{what}"
        );
    }
}

#[test]
fn relation_and_group_endpoints_are_typed_local_references()
-> Result<(), Box<dyn std::error::Error>> {
    let full = text("reqif/full.reqif");
    let view: Value = serde_json::from_slice(&to_json(full.as_bytes())?)?;
    assert_eq!(
        view.pointer("/reqif/unresolved/OUTSIDE-9")
            .and_then(Value::as_str),
        Some("SPEC-OBJECT-REF")
    );
    assert_eq!(
        view.pointer("/reqif/unresolved/OTHER-SPEC")
            .and_then(Value::as_str),
        Some("SPECIFICATION-REF")
    );
    for (id, bad) in [
        ("FULL-R02</SPEC-OBJECT-REF>", "bad ref</SPEC-OBJECT-REF>"),
        ("OUTSIDE-9", "FULL-SRS"),
        ("OTHER-SPEC", "OUTSIDE-9"),
        (
            "FULL-SRS</SPECIFICATION-REF>",
            "FULL-R01</SPECIFICATION-REF>",
        ),
    ] {
        assert_eq!(
            normal(full.replacen(id, bad, 1).as_bytes())
                .err()
                .ok_or("expected an invalid reference")?
                .code,
            "reqif_reference"
        );
    }
    for code in ["reqif_reference", "reqif_relation_duplicate"] {
        assert_eq!(
            normal(&file(&format!("reqif/refused/{code}.reqif")))
                .err()
                .ok_or("expected an invalid reference")?
                .code,
            code
        );
    }
    Ok(())
}

#[test]
fn creation_time_observes_leap_day_midnight_and_zone_limits() -> regen_core::Result<()> {
    let source = text("reqif/minimal.reqif");
    let with_time = |time: &str| source.replace("2026-11-11T10:00:00+01:00", time);
    for time in ["2000-02-29T24:00:00.0+14:00", "2024-02-29T23:59:59-14:00"] {
        view(with_time(time).as_bytes())?;
    }
    for time in [
        "1900-02-29T00:00:00Z",
        "2000-02-29T24:00:00.1+14:00",
        "2024-02-29T23:59:59-14:01",
        "2024-02-29T23:59:59+14:01",
    ] {
        let input = with_time(time);
        let error = view(input.as_bytes())
            .err()
            .ok_or_else(|| regen_core::Error::missing(time))?;
        assert_eq!(error.code, "reqif_value", "{time}");
        assert_eq!(error.offset, input.find(time).map(|at| at as u64));
    }
    Ok(())
}
