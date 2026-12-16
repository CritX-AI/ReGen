// SPDX-License-Identifier: Apache-2.0
//! reStructuredText with Sphinx-Needs (`rst-sphinx-needs92`): need directives under a supplied configuration, the
//! view, the canonical writer, the JSON pair and the conversions to and from the needs exchange file, on fixtures
//! written for ReGen under `examples/transformations/inputs/requirements/rst/`. The expectations are authored files:
//! the view JSON and the canonical RST of each fixture were written by hand from the design (sections 3.1, 4.2 and
//! 5.6) before the code ran, `lock.rst.json` is the design's own, and every `*.needs.json` was spelled by Python's
//! `json.dumps(sort_keys=True)`, the writer the format is defined by. Reader and writer share one understanding of
//! the markup, so nothing here shows that a file of another tool is read correctly: `tests/upstream_rst.rs` and the
//! reference engines do.
#![cfg(feature = "rst")]
use regen_core::{
    NeverCancel, Result,
    contracts::{Disposition, Limits},
};
use regen_formats::{
    Context, Profile, needs_json,
    requirements::{
        self, kinds,
        tree::At,
        view::{Content, Format, View},
    },
    rst::{self, RstNeeds},
    rules::{Adapter, Table, TableEffect},
};
use std::collections::BTreeSet;
use std::path::Path;

fn inputs() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/transformations/inputs/requirements")
}
fn fixture(name: &str) -> Vec<u8> {
    let path = inputs().join(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}
fn limits() -> Limits {
    Limits::bounded()
}
fn configured(configuration: &'static [u8]) -> Context<'static> {
    Context {
        needs_configuration: Some(configuration),
        ..Context::default()
    }
}
fn config() -> &'static [u8] {
    static BYTES: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    BYTES.get_or_init(|| fixture("rst/ubproject.toml"))
}
fn context() -> Context<'static> {
    configured(config())
}
fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap()
}
fn json(bytes: &[u8]) -> String {
    text(regen_formats::serialize(Profile::Json, bytes, &limits(), &NeverCancel, false).unwrap())
}
fn to_json(bytes: &[u8]) -> Result<Vec<u8>> {
    RstNeeds::to_json(bytes, &context(), &limits(), &NeverCancel)
}
fn from_json(bytes: &[u8]) -> Result<Vec<u8>> {
    RstNeeds::from_json(bytes, &context(), &limits(), &NeverCancel)
}
fn normal(bytes: &[u8]) -> Result<Vec<u8>> {
    RstNeeds::serialize(bytes, &context(), &limits(), &NeverCancel)
}
fn to_needs(bytes: &[u8]) -> Result<Vec<u8>> {
    needs_json::from_rst_needs(bytes, &context(), &limits(), &NeverCancel)
}
fn view(source: &str) -> Result<View> {
    RstNeeds::to_view(source.as_bytes(), &context(), &limits(), &NeverCancel)
}
fn code<T>(result: Result<T>) -> (&'static str, Disposition) {
    match result {
        Ok(_) => ("completed", Disposition::Completed),
        Err(error) => (error.code, error.disposition),
    }
}
fn ok(result: Result<Vec<u8>>) -> String {
    text(
        result.unwrap_or_else(|error| {
            panic!("{}: {} at {:?}", error.code, error.message, error.offset)
        }),
    )
}
const FIXTURES: [&str; 2] = ["rst/brake", "rst/trace"];

#[test]
fn checked_writers_report_the_same_invalid_marker_before_checking_order() -> Result<()> {
    use regen_formats::requirements::view::{Spanned, TextNode};
    let mut view = view(".. req:: Parent\n   :id: Z1\n\n   .. spec:: Child\n      :id: A-S1\n")?;
    let Some(TextNode::Element { attributes, .. }) = view
        .items
        .first_mut()
        .and_then(|item| item.text.as_mut()?.first_mut())
    else {
        return Err(regen_core::Error::missing("nested need marker"));
    };
    for value in ["one", "two"] {
        attributes.push((
            Spanned::derived("extra".into()),
            Spanned::derived(value.into()),
        ));
    }
    let config = rst::configuration(&context(), &limits(), &NeverCancel)?;
    let error = |ordered| {
        rst::from_view_checked(&view, &config, ordered, &limits(), &NeverCancel)
            .err()
            .ok_or_else(|| regen_core::Error::missing("invalid marker refusal"))
    };
    let unordered = error(false)?;
    let ordered = error(true)?;
    assert_eq!(unordered.code, "duplicate_key");
    assert_eq!(
        (ordered.code, ordered.offset),
        (unordered.code, unordered.offset)
    );
    Ok(())
}

#[test]
fn distinct_link_targets_keep_their_order_and_the_first_repeated_target_is_located() -> Result<()> {
    let targets: Vec<_> = (0..256).rev().map(|n| format!("R{n}")).collect();
    let source = format!(".. req:: T\n   :id: A1\n   :links: {}", targets.join(";"));
    let parsed = view(&source)?;
    assert!(
        parsed
            .links
            .iter()
            .map(|link| &link.target.value)
            .eq(targets.iter())
    );
    let normalized = normal(source.as_bytes())?;
    assert!(
        view(&text(normalized))?
            .links
            .iter()
            .map(|link| &link.target.value)
            .eq(targets.iter())
    );
    let duplicate = format!("{source};R5");
    let err = view(&duplicate)
        .err()
        .ok_or_else(|| regen_core::Error::missing("duplicate target refusal"))?;
    assert_eq!(
        (err.code, err.offset),
        ("sphinx_needs_value", Some(source.len() as u64 + 1))
    );
    Ok(())
}

#[test]
fn fixtures_convert_as_authored() {
    for name in FIXTURES {
        let source = fixture(&format!("{name}.rst"));
        let (authored, canonical, exchange) = (
            fixture(&format!("{name}.json")),
            text(fixture(&format!("{name}.normal.rst"))),
            text(fixture(&format!("{name}.needs.json"))),
        );
        assert_eq!(
            json(&ok(to_json(&source)).into_bytes()),
            json(&authored),
            "{name}: the view as JSON"
        );
        assert_eq!(
            ok(normal(&source)),
            canonical,
            "{name}: the canonical spelling"
        );
        assert_eq!(
            ok(from_json(&authored)),
            canonical,
            "{name}: the canonical spelling of the authored view"
        );
        assert_eq!(ok(to_needs(&source)), exchange, "{name}: the exchange file");
    }
}

fn ids(view: &View) -> Vec<String> {
    view.items
        .iter()
        .map(|item| item.id.value.clone())
        .collect()
}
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
fn item(source: &str) -> serde_json::Value {
    serde_json::from_slice(
        &to_json(source.as_bytes())
            .unwrap_or_else(|error| panic!("{}: {}\n{source}", error.code, error.message)),
    )
    .unwrap()
}

#[test]
fn the_lock_example_reads_as_the_view_the_design_wrote() {
    // `lock.rst`, its configuration and `lock.rst.json` are the design's hand-made example (design 3.6, 11).
    let context = configured(Box::leak(fixture("ubproject.toml").into_boxed_slice()));
    let source = fixture("lock.rst");
    assert_eq!(
        json(&RstNeeds::to_json(&source, &context, &limits(), &NeverCancel).unwrap()),
        json(&fixture("lock.rst.json"))
    );
    // The file is in the canonical spelling: it is written unchanged, from itself and from the design's JSON.
    assert_eq!(
        RstNeeds::serialize(&source, &context, &limits(), &NeverCancel).unwrap(),
        source
    );
    assert_eq!(
        RstNeeds::from_json(&fixture("lock.rst.json"), &context, &limits(), &NeverCancel).unwrap(),
        source
    );
    // The exchange file of these needs holds the records of the design's `lock.needs.json`; that file's envelope (project, created, creator, the version name) is not stated by the RST.
    let (written, designed): (serde_json::Value, serde_json::Value) = (
        serde_json::from_slice(
            &needs_json::from_rst_needs(&source, &context, &limits(), &NeverCancel).unwrap(),
        )
        .unwrap(),
        serde_json::from_slice(&fixture("lock.needs.json")).unwrap(),
    );
    assert_eq!(
        (
            &written["versions"][""]["needs"],
            &written["versions"][""]["needs_schema"],
            &written["versions"][""]["needs_amount"]
        ),
        (
            &designed["versions"]["1"]["needs"],
            &designed["versions"]["1"]["needs_schema"],
            &designed["versions"]["1"]["needs_amount"]
        )
    );
    assert_eq!(
        written.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["current_version", "versions"]
    );
}
#[test]
fn need_directives_read_as_sphinx_needs_reads_them() {
    // Options are typed by the field's schema and matched ignoring case; the names are stored as declared.
    let typed = item(
        ".. req:: T\n   :ID: A1\n   :Priority: 7\n   :EFFORT: 1.50\n   :safety:\n   :platforms: a, b|c ;d\n   :tags:\n   :hide: No\n   :due: 2027-01-31\n",
    );
    assert_eq!(typed["items"]["A1"], serde_json::from_str::<serde_json::Value>(r#"{"type":"req","title":"T","attributes":{"priority":7,"effort":1.50,"safety":true,"platforms":["a","b","c","d"],"tags":[],"hide":false,"due":"2027-01-31"}}"#).unwrap());
    // A number keeps its lexeme: the JSON states 1.50, as the file does.
    assert!(
        text(to_json(b".. req:: T\n   :id: A1\n   :effort: 1.50\n").unwrap())
            .contains("\"effort\":1.50")
    );
    // A string is verbatim: a separator inside stays inside, and further lines of a value are joined by a line feed. So is a title.
    let long = item(
        ".. req:: A long title\n   that continues\n   :id: A2\n   :scope: first; second, third\n      next line\n",
    );
    assert_eq!(
        long["items"]["A2"],
        serde_json::json!({"type":"req","title":"A long title\nthat continues","attributes":{"scope":"first; second, third\nnext line"}})
    );
    assert_eq!(ok(normal(b"..  req::   A long title\n    that continues\n    :id:   A2\n    :scope:  first; second, third\n            next line\n")), ".. req:: A long title\n   that continues\n   :id: A2\n   :scope: first; second, third\n      next line\n");
    // Links: one element for each target, split at `;`, `,` and `|`; a part and a condition are kept as written.
    let linked = item(
        ".. test::\n   :id: T1\n   :verifies: B1;B2.part , B3[status==\"open\"]|B4\n   :links: B1\n",
    );
    assert_eq!(
        linked["links"],
        serde_json::json!({"verifies":{"T1":{"B1":{},"B2.part":{},"B3":{"condition":"status==\"open\""},"B4":{}}},"links":{"T1":{"B1":{}}}})
    );
    assert_eq!(linked["items"]["T1"], serde_json::json!({"type":"test"}));
    // A nested need is an item of its own and a child in the outline; a node in the parent's text keeps the place it stands at.
    let parent = ".. req:: Parent\n   :id: P1\n\n   Before.\n\n   .. spec:: Child\n      :id: P-S1\n\n      Inside.\n\n   After.\n";
    let nested = item(parent);
    assert_eq!(
        ids(&view(parent).unwrap()),
        ["P1", "P-S1"],
        "the parent stands where it starts"
    );
    assert_eq!(
        nested["items"]["P1"]["text"],
        serde_json::json!([{"e":"p","c":["Before."]},{"e":"need","id":"P-S1"},{"e":"p","c":["After."]}])
    );
    assert_eq!(
        nested["documents"],
        serde_json::json!([{"outline":[{"item":"P1","outline":[{"item":"P-S1"}]}]}])
    );
    // It returns where it stood, in the canonical spelling and through the JSON: the text after it stays after it.
    assert_eq!(
        (
            ok(normal(parent.as_bytes())),
            ok(from_json(&to_json(parent.as_bytes()).unwrap()))
        ),
        (parent.to_owned(), parent.to_owned())
    );
    // A view that nests a need without its place, or places a need that is no child, would not return and is refused.
    let written = text(to_json(parent.as_bytes()).unwrap());
    for changed in [
        written.replace(r#"{"e":"need","id":"P-S1"},"#, ""),
        written.replace(r#"{"e":"need","id":"P-S1"}"#, r#"{"e":"need","id":"P-S9"}"#),
    ] {
        assert_ne!(changed, written);
        assert_eq!(
            code(from_json(changed.as_bytes())),
            ("json_rst_shape", Disposition::Unsupported)
        );
    }
    // A directive declared literal is literal, one declared body is read; an undeclared one is carried, and a need-like line inside it is not guessed.
    assert_eq!(
        item(".. mermaid::\n\n   .. req:: not a need\n")["documents"][0]["outline"][0]["body"][0],
        serde_json::json!({"e":"directive","name":"mermaid","c":[".. req:: not a need"]})
    );
    let refused: &[(&str, &str)] = &[
        (".. req:: T\n   :status: draft\n", "sphinx_needs_id_missing"),
        (".. REQ:: T\n   :id: A1\n", "rst_syntax_unsupported"),
        (".. req:: T\n   :id:\n", "sphinx_needs_id_missing"),
        (".. req:: T\n   :id: 1bad\n", "sphinx_needs_id"),
        (".. req:: T\n   :id: A B\n", "sphinx_needs_id"),
        (".. spec:: T\n   :id: BRK-R9\n", "sphinx_needs_id"),
        (
            ".. req:: T\n   :id: A1\n\n.. test:: U\n   :id: A1\n",
            "sphinx_needs_id_duplicate",
        ),
        (
            ".. req:: T\n   :id: A1\n   :owner: me\n",
            "sphinx_needs_option",
        ),
        (
            ".. req:: T\n   :id: A1\n   :status: a\n   :Status: b\n",
            "sphinx_needs_option",
        ),
        (".. req:: T\n   :id: A1\n   text\n", "sphinx_needs_option"),
        (
            ".. req:: T\n   :id: A1\n   :docname: x\n",
            "sphinx_needs_option",
        ),
        (
            ".. req:: T\n   :id: A1\n   :two words: x\n",
            "sphinx_needs_option",
        ),
        (
            ".. req:: T\n   :id: A1\n   :priority: high\n",
            "sphinx_needs_value",
        ),
        (
            ".. req:: T\n   :id: A1\n   :priority:\n",
            "sphinx_needs_value",
        ),
        (
            ".. req:: T\n   :id: A1\n   :priority: 07\n",
            "sphinx_needs_value",
        ),
        (
            ".. req:: T\n   :id: A1\n   :effort: 1e999\n",
            "sphinx_needs_value",
        ),
        (
            ".. req:: T\n   :id: A1\n   :effort: .5\n",
            "sphinx_needs_value",
        ),
        (
            ".. req:: T\n   :id: A1\n   :safety: maybe\n",
            "sphinx_needs_value",
        ),
        (
            ".. req:: T\n   :id: A1\n   :due: 2027-3-1\n",
            "sphinx_needs_value",
        ),
        (
            ".. test::\n   :id: A1\n   :verifies: B[x\n",
            "sphinx_needs_value",
        ),
        (
            ".. test::\n   :id: A1\n   :verifies: B[x[0]]\n",
            "sphinx_needs_value",
        ),
        (
            ".. test::\n   :id: A1\n   :verifies: B; B\n",
            "sphinx_needs_value",
        ),
        (
            ".. test::\n   :id: A1\n   :verifies: B; B[x]\n",
            "sphinx_needs_value",
        ),
        (
            ".. unknown::\n\n   .. req:: hidden\n      :id: X1\n",
            "rst_directive_ambiguous",
        ),
        (
            ".. [1] note\n   .. req:: hidden\n",
            "rst_directive_ambiguous",
        ),
        (".. tab:: .. req:: x\n", "rst_directive_ambiguous"),
        ("- .. req:: T\n     :id: A1\n", "rst_syntax_unsupported"),
        (
            ".. tab:: one\n\n   .. req:: T\n      :id: A1\n",
            "rst_syntax_unsupported",
        ),
        (
            ".. req:: T\n   :id: A1\n\n   Sub\n   ---\n",
            "rst_syntax_unsupported",
        ),
    ];
    for (source, expected) in refused {
        let error = view(source)
            .err()
            .unwrap_or_else(|| panic!("read: {source:?}"));
        assert_eq!(
            (error.code, error.disposition),
            (*expected, Disposition::InvalidInput),
            "{source:?}: {}",
            error.message
        );
        assert!(
            error
                .offset
                .is_some_and(|offset| offset <= source.len() as u64),
            "{source:?}"
        );
    }
    // The configuration decides: the default pattern refuses the projects' identifiers, and a title is demanded unless title_optional is set.
    let read = |configuration: &'static str, source: &str| {
        code(RstNeeds::to_view(
            source.as_bytes(),
            &configured(configuration.as_bytes()),
            &limits(),
            &NeverCancel,
        ))
    };
    assert_eq!(
        read(
            "[needs]\ntitle_optional = true\n",
            ".. req::\n   :id: LOCK-R01\n"
        )
        .0,
        "sphinx_needs_id"
    );
    assert_eq!(
        read(
            "[needs]\ntitle_optional = true\n",
            ".. req::\n   :id: LOCK_R01\n"
        )
        .0,
        "completed"
    );
    assert_eq!(
        read("[needs]\nid_regex = \"^[A-Z]\"\n", ".. req::\n   :id: A1\n").0,
        "sphinx_needs_title_missing"
    );
    assert_eq!(
        read(
            "[needs]\nid_regex = \"^\\\\w+$\"\n",
            ".. req:: T\n   :id: \u{c4}1\n"
        )
        .0,
        "sphinx_needs_id"
    );
    assert_eq!(
        read("[needs]\nid_regex = \"(?i)a\"\n", "text\n").0,
        "sphinx_needs_id_regex"
    );
    assert_eq!(
        read("[needs]\nbogus = 1\n", "text\n").0,
        "sphinx_needs_config_key"
    );
    assert_eq!(read("[tool]\n", "text\n").0, "sphinx_needs_config");
    // `parse_dynamic_functions = false`: double brackets are text.
    let literal = RstNeeds::to_json(
        b".. req:: T [[x]]\n   :id: A1\n   :status: [[y]]\n",
        &configured(b"[needs]\nid_regex = \"^A\"\nparse_dynamic_functions = false\n"),
        &limits(),
        &NeverCancel,
    )
    .unwrap();
    assert!(
        needs_json::from_rst_needs(
            b".. req:: T [[x]]\n   :id: A1\n   :status: [[y]]\n",
            &configured(b"[needs]\nid_regex = \"^A\"\nparse_dynamic_functions = false\n"),
            &limits(),
            &NeverCancel
        )
        .is_ok()
            && text(literal).contains("[[y]]")
    );
}
#[test]
fn what_a_build_would_compute_is_carried_and_refuses_a_conversion_out() {
    let source = fixture("rst/computed.rst");
    // Read and carried: views, templates, dynamic functions, the directives that change needs. Nothing is evaluated.
    let reading = rst::read(&source, &context(), &limits(), &NeverCancel).unwrap();
    assert_eq!(
        reading
            .computed
            .iter()
            .map(|found| found.code)
            .collect::<Vec<_>>(),
        [
            "rst_needs_dynamic_value",
            "rst_needs_dynamic_value",
            "rst_needs_dynamic_value",
            "rst_needs_dynamic_value",
            "rst_needs_dynamic_value",
            "rst_needs_template",
            "rst_needs_template",
            "rst_needs_dynamic_value",
            "rst_needs_computed_directive",
            "rst_needs_computed_directive",
            "rst_needs_template",
            "rst_needs_computed_directive"
        ]
    );
    let document = item(std::str::from_utf8(&source).unwrap());
    assert_eq!(
        document["items"]["DYN-R01"]["attributes"],
        serde_json::json!({"status":"[[copy(\"status\", \"DYN-R02\")]]","priority":"[[calc_sum(\"priority\")]]","tags":"a; [[tags()]]","verifies":"[[links_from_content()]]","template":"spec_template","jinja_content":true})
    );
    assert_eq!(
        document["items"]["DYN-R02"],
        serde_json::json!({"type":"req","text":[{"e":"p","c":["First sentence. Second sentence."]}],"attributes":{"title_from_content":true,"delete":true}})
    );
    assert!(
        document.get("links").is_none()
            && document["documents"][0]["outline"][1]["opaque"]
                .as_str()
                .unwrap()
                .starts_with(".. needextend:: DYN-R01")
    );
    // The JSON pair and same-profile carry it: the canonical spelling returns from the JSON to the byte.
    let canonical = ok(normal(&source));
    assert_eq!(ok(from_json(&to_json(&source).unwrap())), canonical);
    assert_eq!(ok(normal(canonical.as_bytes())), canonical);
    // A conversion into the exchange file refuses each: a build would write other needs or values than the file states.
    let refused: &[(&str, &str)] = &[
        (
            ".. req:: T\n   :id: A1\n   :status: [[copy(\"status\")]]\n",
            "rst_needs_dynamic_value",
        ),
        (
            ".. req:: T [[f()]]\n   :id: A1\n",
            "rst_needs_dynamic_value",
        ),
        (
            ".. req:: T\n   :id: A1\n   :links: [[f()]]\n",
            "rst_needs_dynamic_value",
        ),
        (
            ".. req:: T\n   :id: A1\n\n   :ndf:`f()`\n",
            "rst_needs_dynamic_value",
        ),
        (
            ".. req:: T\n   :id: A1\n   :template: t\n",
            "rst_needs_template",
        ),
        (
            ".. req:: T\n   :id: A1\n   :jinja_content:\n",
            "rst_needs_template",
        ),
        (
            ".. req::\n   :id: A1\n   :title_from_content:\n\n   Text.\n",
            "rst_needs_template",
        ),
        (
            ".. needextend:: A1\n   :status: x\n",
            "rst_needs_computed_directive",
        ),
        (
            ".. needimport:: needs.json\n",
            "rst_needs_computed_directive",
        ),
        (".. list2need::\n\n   * a\n", "rst_needs_computed_directive"),
        (
            ".. req:: T\n   :id: A1\n   :delete: true\n",
            "rst_needs_computed_directive",
        ),
    ];
    for (source, expected) in refused {
        assert!(
            to_json(source.as_bytes()).is_ok() && normal(source.as_bytes()).is_ok(),
            "{source:?}: carried"
        );
        let error = to_needs(source.as_bytes()).unwrap_err();
        assert_eq!(
            (error.code, error.disposition),
            (*expected, Disposition::Unsupported),
            "{source:?}"
        );
        assert!(
            error
                .offset
                .is_some_and(|offset| offset < source.len() as u64),
            "{source:?}: located"
        );
    }
    // A directive that changes needs is located at the unit it is carried as: the first byte of the directive.
    assert_eq!(
        to_needs(b".. req:: T\n   :id: A1\n\n.. needextend:: A1\n   :status: x\n")
            .unwrap_err()
            .offset,
        Some(23)
    );
    // The same with a false flag or an empty template converts: nothing would be computed.
    assert!(
        to_needs(b".. req:: T\n   :id: A1\n   :jinja_content: false\n   :delete: no\n").is_ok()
    );
    // A configuration that computes refuses unless the run selects authored-only, which records that defaults and the like were not applied.
    let computing: &'static [u8] = b"[needs]\nid_regex = \"^A\"\nglobal_options = { owner = \"team\" }\n[needs.fields.cost]\ndefault = \"0\"\n";
    let need = b".. req:: T\n   :id: A1\n";
    let with = |loss: Option<&'static [u8]>| {
        code(needs_json::from_rst_needs(
            need,
            &Context {
                needs_configuration: Some(computing),
                loss,
                ..Context::default()
            },
            &limits(),
            &NeverCancel,
        ))
    };
    assert_eq!(
        with(None),
        ("rst_needs_config_computed", Disposition::Unsupported)
    );
    assert_eq!(with(Some(br#"{"format":"regen.requirements-loss/1","residue":"exclude","text":"refuse","computed":"refuse"}"#)).0, "rst_needs_config_computed");
    assert_eq!(with(Some(br#"{"format":"regen.requirements-loss/1","residue":"exclude","text":"refuse","computed":"authored-only"}"#)).0, "completed");
    assert_eq!(
        with(Some(
            br#"{"format":"regen.requirements-loss/1","residue":"exclude"}"#
        )),
        ("requirements_loss", Disposition::InvalidInput)
    );
    // title_from_content in the configuration computes a title for a need without one.
    let derive: &'static [u8] = b"[needs]\nid_regex = \"^A\"\ntitle_from_content = true\n";
    assert_eq!(
        code(needs_json::from_rst_needs(
            b".. req::\n   :id: A1\n\n   Text.\n",
            &configured(derive),
            &limits(),
            &NeverCancel
        ))
        .0,
        "rst_needs_config_computed"
    );
    assert_eq!(
        code(needs_json::from_rst_needs(
            b".. req:: Stated\n   :id: A1\n\n   Text.\n",
            &configured(derive),
            &limits(),
            &NeverCancel
        ))
        .0,
        "completed"
    );
}
fn kind_pairs(source: &[u8], output: &[u8]) -> BTreeSet<(String, String)> {
    let tree = requirements::tree(
        Profile::RstNeeds,
        source,
        &context(),
        &limits(),
        &NeverCancel,
    )
    .unwrap();
    let document: serde_json::Value = serde_json::from_slice(output).unwrap();
    let mut pairs = BTreeSet::from([("document".to_owned(), "document".to_owned())]);
    for (index, node) in tree.nodes.iter().enumerate() {
        let address = tree.address(index);
        let value = document
            .pointer(&address)
            .unwrap_or_else(|| panic!("no JSON value at {address}"));
        let target = match (&node.at, value) {
            (At::Name(_), _) => "json/string-key",
            (_, serde_json::Value::Object(_)) => "json/object",
            (_, serde_json::Value::Array(_)) => "json/array",
            (_, serde_json::Value::String(_)) => "json/string",
            (_, serde_json::Value::Number(_)) => "json/number",
            (_, serde_json::Value::Bool(_)) => "json/boolean",
            (_, serde_json::Value::Null) => "json/null",
        };
        // A leaf holds the same value on both sides.
        match value {
            _ if matches!(node.at, At::Name(_)) => {}
            serde_json::Value::String(text) => {
                assert_eq!(node.text.as_deref(), Some(text.as_str()), "{address}")
            }
            serde_json::Value::Bool(flag) => assert_eq!(node.boolean, Some(*flag), "{address}"),
            _ => {}
        }
        pairs.insert((node.kind.to_owned(), target.to_owned()));
    }
    pairs
}
fn kind(path: &[String]) -> String {
    if path.is_empty() {
        "document".to_owned()
    } else {
        path.join("/")
    }
}
fn declared(adapter: &Adapter, reverse: bool) -> BTreeSet<(String, String)> {
    Table::of(adapter)
        .rules
        .iter()
        .filter_map(|rule| match (&rule.source, &rule.effect) {
            (Some(source), TableEffect::Mapped { target }) => Some(if reverse {
                (kind(target), kind(source))
            } else {
                (kind(source), kind(target))
            }),
            _ => None,
        })
        .collect()
}
const ALL: [&str; 4] = ["rst/brake", "rst/trace", "rst/computed", "rst/values"];
const UNSPELLABLE: &str = "-\n     quoted\n\n  text\n";

#[test]
fn tables_agree_with_the_conversions() {
    let contracts = Path::new(env!("CARGO_MANIFEST_DIR")).join("contracts/requirements/rules");
    // The compiled tables are their JSON twins; a twin names the RST side by its model's name.
    for adapter in [&rst::RST_NEEDS_TO_JSON, &rst::JSON_TO_RST_NEEDS] {
        let (compiled, twin) = (
            Table::of(adapter),
            Table::parse(
                &std::fs::read(contracts.join(format!("{}.rules.json", adapter.id))).unwrap(),
            )
            .unwrap(),
        );
        assert_eq!(
            (
                &twin.id,
                &twin.source,
                &twin.target,
                &twin.rules,
                &twin.round_trip,
                &twin.held_by
            ),
            (
                &compiled.id,
                &compiled.source,
                &compiled.target,
                &compiled.rules,
                &compiled.round_trip,
                &compiled.held_by
            ),
            "{}",
            adapter.id
        );
    }
    assert_eq!(
        <RstNeeds as Format>::tables()
            .iter()
            .map(|adapter| (adapter.id, adapter.source, adapter.rules.len()))
            .collect::<Vec<_>>(),
        [
            ("same-profile", Profile::RstNeeds, 42),
            ("rst-needs-to-json-checked", Profile::RstNeeds, 41),
            ("json-to-rst-needs-checked", Profile::Json, 45),
            ("same-profile", Profile::Rst, 42),
            ("rst-needs-to-json-checked", Profile::Rst, 41),
            ("json-to-rst-needs-checked", Profile::Json, 45)
        ]
    );
    for adapter in <RstNeeds as Format>::tables() {
        assert_eq!(Table::of(adapter).conflicts(), Vec::new(), "{}", adapter.id);
    }
    // Every kind pair the conversions produce on the fixtures is a rule, and every rule is produced.
    let (mut out, mut same) = (BTreeSet::new(), BTreeSet::new());
    for name in ALL {
        let source = fixture(&format!("{name}.rst"));
        out.extend(kind_pairs(&source, &to_json(&source).unwrap()));
        // Same-profile: the tree of the output has the kinds, addresses and values of the tree of the input.
        let (before, after) = (
            requirements::tree(
                Profile::RstNeeds,
                &source,
                &context(),
                &limits(),
                &NeverCancel,
            )
            .unwrap(),
            requirements::tree(
                Profile::RstNeeds,
                &normal(&source).unwrap(),
                &context(),
                &limits(),
                &NeverCancel,
            )
            .unwrap(),
        );
        assert_eq!(before.nodes.len(), after.nodes.len(), "{name}");
        for (index, (left, right)) in before.nodes.iter().zip(&after.nodes).enumerate() {
            assert_eq!(
                (before.address(index), &left.at, &left.text, left.boolean),
                (after.address(index), &right.at, &right.text, right.boolean),
                "{name}"
            );
            same.insert((left.kind.to_owned(), right.kind.to_owned()));
        }
    }
    same.insert(("document".to_owned(), "document".to_owned()));
    assert_eq!(
        out,
        declared(&rst::RST_NEEDS_TO_JSON, false),
        "rst-needs-to-json-checked: observed kind pairs are the mapped rules"
    );
    assert_eq!(
        same,
        declared(&rst::RST_NEEDS_FORMAT, false),
        "same-profile: observed kind pairs are the mapped rules"
    );
    // json-to-rst-needs-checked writes the RST whose tree has those kinds at the same addresses: the mapped rules reversed.
    assert_eq!(out, declared(&rst::JSON_TO_RST_NEEDS, true));
    for name in FIXTURES {
        let document = json(&fixture(&format!("{name}.json"))).into_bytes();
        assert!(
            kind_pairs(&from_json(&document).unwrap(), &document).is_subset(&out),
            "{name}"
        );
    }
    assert_eq!(
        out.iter()
            .map(|(source, _)| source.as_str())
            .collect::<BTreeSet<_>>(),
        kinds::RST_NEEDS
            .iter()
            .map(|(kind, _)| *kind)
            .collect::<BTreeSet<_>>(),
        "every kind of the model has a witness"
    );
    // Every refusal of json-to-rst-needs-checked has its witnesses: the declared code, and nothing written.
    let placed = |item: &str| {
        format!(r#"{{"items":{{"A1":{item}}},"documents":[{{"outline":[{{"item":"A1"}}]}}]}}"#)
    };
    let refused: Vec<(String, &str)> = vec![
        (r#"{"items":{"A1":{"type":"req","title":"T","bogus":1}}}"#.to_owned(), "json_rst_shape"), (r#"{"items":{"A1":{"type":"req","title":"T"}}}"#.to_owned(), "json_rst_shape"), (r#"{"items":{},"documents":[]}"#.to_owned(), "json_rst_shape"),
        (r#"{"items":{"A1":{"type":"req","title":"T"},"A0":{"type":"req","title":"U"}},"documents":[{"outline":[{"item":"A0"},{"item":"A1"}]}]}"#.to_owned(), "json_rst_shape"),
        (r#"{"items":{"A1":{"type":"req","title":"T"}},"links":{"verifies":{"A9":{"A1":{}}}},"documents":[{"outline":[{"item":"A1"}]}]}"#.to_owned(), "json_rst_shape"),
        (r#"{"items":{"A1":{"type":"req","title":"T","reqif":{"x":"y"}}},"documents":[{"outline":[{"item":"A1"}]}]}"#.to_owned(), "json_rst_shape"),
        (placed(r#"{"type":"story","title":"T"}"#), "json_rst_configuration"), (placed(r#"{"type":"req","title":"T","attributes":{"owner":"me"}}"#), "json_rst_configuration"),
        (r#"{"items":{"1bad":{"type":"req","title":"T"}},"documents":[{"outline":[{"item":"1bad"}]}]}"#.to_owned(), "json_rst_configuration"),
        (r#"{"items":{"A1":{"type":"req"}},"links":{"blocks":{"A1":{"A2":{}}}},"documents":[{"outline":[{"item":"A1"}]}]}"#.to_owned(), "json_rst_configuration"),
        (placed(r#"{"type":"req","title":"T","text":[{"e":"p","c":["a",{"e":"br"},"b"]}]}"#), "json_rst_text"), (placed(r#"{"type":"req","title":"T","text":[{"e":"p","c":["two\nlines"]}]}"#), "json_rst_text"),
        (placed(r#"{"type":"req","title":"T","text":[{"e":"p","c":[" leading space"]}]}"#), "json_rst_text"), (placed(r#"{"type":"req","title":"T","text":[{"e":"p","c":["a","b"]}]}"#), "json_rst_text"),
        (placed(r#"{"type":"req","title":"T","attributes":{"platforms":["a;b"]}}"#), "json_rst_text"), (placed(r#"{"type":"req","title":"T","attributes":{"priority":"high"}}"#), "json_rst_text"),
        (placed(r#"{"type":"req","title":"T","text":[{"e":"table"}]}"#), "json_rst_text"), (placed(r#"{"type":"req","title":"T","text":[]}"#), "json_rst_shape"), (placed(r#"{"type":"req","title":"T","text":[{"e":"blockquote","c":[{"e":"p","c":["a"]}]},{"e":"blockquote","c":[{"e":"p","c":["b"]}]}]}"#), "json_rst_text"),
        (placed(r#"{"type":"req","title":"T","attributes":{"scope":null}}"#), "json_rst_null"),
    ];
    let mut codes = BTreeSet::new();
    for (input, expected) in &refused {
        let error = from_json(input.as_bytes())
            .err()
            .unwrap_or_else(|| panic!("written: {input}"));
        assert_eq!(
            (error.code, error.disposition),
            (*expected, Disposition::Unsupported),
            "{input}: {}",
            error.message
        );
        assert!(
            Table::of(&rst::JSON_TO_RST_NEEDS)
                .refusal(error.code)
                .is_some()
        );
        codes.insert(error.code);
    }
    let title: &'static [u8] = b"[needs]\nid_regex = \"^A\"\n";
    assert_eq!(
        code(RstNeeds::from_json(
            placed(r#"{"type":"req"}"#).as_bytes(),
            &configured(title),
            &limits(),
            &NeverCancel
        ))
        .0,
        "json_rst_configuration"
    );
    assert_eq!(
        codes.len(),
        Table::of(&rst::JSON_TO_RST_NEEDS)
            .rules
            .iter()
            .filter(|rule| matches!(rule.effect, TableEffect::Refused { .. }))
            .count()
    );
    // A member of another format is excluded only where the run selects it (format-residue-loss).
    let foreign = r#"{"items":{"A1":{"type":"req","title":"T","reqif":{"x":"y"}}},"documents":[{"outline":[{"item":"A1"}]}]}"#;
    let excluding = Context { loss: Some(br#"{"format":"regen.requirements-loss/1","residue":"exclude","text":"refuse","computed":"refuse"}"#), ..context() };
    assert_eq!(
        text(RstNeeds::from_json(foreign.as_bytes(), &excluding, &limits(), &NeverCancel).unwrap()),
        ".. req:: T\n   :id: A1\n"
    );
    // rst-needs-to-json-checked declares no refusal. Same-profile declares one, for a view whose canonical spelling would read as another:
    // a quote that opens a list item can be read and cannot be written back.
    assert!(
        rst::RST_NEEDS_TO_JSON
            .rules
            .iter()
            .all(|rule| !matches!(rule.effect, regen_formats::rules::Effect::Refused { .. }))
    );
    assert!(to_json(UNSPELLABLE.as_bytes()).is_ok());
    assert_eq!(
        code(normal(UNSPELLABLE.as_bytes())),
        (rst::CANONICAL_FORM, Disposition::Unsupported)
    );
    assert_eq!(
        code(from_json(&to_json(UNSPELLABLE.as_bytes()).unwrap())).0,
        "json_rst_text"
    );
}
#[test]
fn round_trip_laws_hold_on_the_fixtures() {
    for name in ALL {
        let source = fixture(&format!("{name}.rst"));
        let (view_json, canonical) = (to_json(&source).unwrap(), normal(&source).unwrap());
        // Repetition: the same bytes twice.
        assert_eq!(
            (to_json(&source).unwrap(), normal(&source).unwrap()),
            (view_json.clone(), canonical.clone()),
            "{name}"
        );
        // The writer is the reader's normal form: N(N(a)) = N(a), and N keeps the values.
        assert_eq!(normal(&canonical).unwrap(), canonical, "{name}");
        assert!(
            regen_formats::measure::laws::values_equal_in(
                Profile::RstNeeds,
                &source,
                &canonical,
                &context(),
                &limits(),
                &NeverCancel
            )
            .unwrap(),
            "{name}"
        );
        // The declared round trip of rst-needs-to-json-checked: the inverse returns the values, and the bytes of a canonical input.
        let back = from_json(&view_json).unwrap();
        assert_eq!(
            back, canonical,
            "{name}: G(F(a)) is the canonical spelling of a"
        );
        assert_eq!(
            from_json(&to_json(&canonical).unwrap()).unwrap(),
            canonical,
            "{name}: bytes for a preformatted input"
        );
        // The fixed point of the other direction: F(G(F(a))) = F(a).
        assert_eq!(to_json(&back).unwrap(), view_json, "{name}");
        // Identifier law and link law: every key and every (type, source, target) of the source, character for character.
        let (before, after) = (
            RstNeeds::to_view(&source, &context(), &limits(), &NeverCancel).unwrap(),
            RstNeeds::to_view(&back, &context(), &limits(), &NeverCancel).unwrap(),
        );
        assert_eq!(
            (ids(&before), links(&before)),
            (ids(&after), links(&after)),
            "{name}"
        );
        let document: serde_json::Value = serde_json::from_slice(&view_json).unwrap();
        assert_eq!(
            document
                .get("items")
                .and_then(|items| items.as_object())
                .map(|items| items.keys().cloned().collect::<BTreeSet<_>>())
                .unwrap_or_default(),
            ids(&before).into_iter().collect(),
            "{name}"
        );
    }
    // Equal values, equal bytes: spellings of one view normalize to the same file.
    let spellings = [
        ".. req:: T\n   :id: A1\n   :tags: a;b\n\n   One\n   paragraph.\n\n   * x\n",
        "..  req::   T\n    :ID:   A1\n    :TAGS: a , b\n\n    One paragraph.\n\n    + x\n",
        ".. req:: T\n\t:id: A1\n\t:tags: a|b\n\n\tOne\n\tparagraph.\n\n\t- x\n\n",
    ];
    let normalized: BTreeSet<String> = spellings
        .iter()
        .map(|source| ok(normal(source.as_bytes())))
        .collect();
    assert_eq!(
        normalized.into_iter().collect::<Vec<_>>(),
        [".. req:: T\n   :id: A1\n   :tags: a; b\n\n   One paragraph.\n\n   - x\n"]
    );
    // No two different views, one output: a changed value changes the JSON and the canonical RST.
    assert_ne!(
        normal(b".. req:: T\n   :id: A1\n   :tags: a\n").unwrap(),
        normal(b".. req:: T\n   :id: A1\n   :tags: a b\n").unwrap()
    );
}
#[test]
fn what_the_example_projects_need() {
    let context = configured(Box::leak(fixture("ubproject.toml").into_boxed_slice()));
    let source = fixture("lock.rst");
    let view = RstNeeds::to_view(&source, &context, &limits(), &NeverCancel).unwrap();
    // Identifiers verbatim, admitted through the project's own pattern.
    assert_eq!(
        ids(&view),
        ["LOCK-R01", "LOCK-R02", "test_lock_engages_within_200_ms"]
    );
    assert!(
        view.items.iter().all(|item| item
            .id
            .span
            .as_ref()
            .is_some_and(|span| &source[span.clone()] == item.id.value.as_bytes())),
        "an identifier is the bytes of the file"
    );
    // Nothing invented: a requirement without a title stays without one; absent stays absent.
    let (first, case) = (&view.items[0], &view.items[2]);
    assert!(
        first.title.is_none()
            && case.title.is_none()
            && case.text.is_none()
            && case.attributes.is_empty()
            && first
                .attributes
                .iter()
                .all(|attribute| attribute.name.value != "priority")
    );
    let written = text(RstNeeds::from_view(&view, &context, &limits(), &NeverCancel).unwrap());
    assert!(written.contains(".. req::\n   :id: LOCK-R01\n") && written.contains(".. test::\n   :id: test_lock_engages_within_200_ms\n   :verifies: LOCK-R01; LOCK-R02\n"), "{written}");
    // Where the exchange file demands a title, the empty title is written: the one declared rule, read back as no title.
    let exchange = needs_json::from_rst_needs(&source, &context, &limits(), &NeverCancel).unwrap();
    assert!(text(exchange.clone()).contains(r#""LOCK-R01": {"content": "The controller shall engage the lock within 200 ms of a lock command.", "id": "LOCK-R01", "scope": "host-tested; target qualification open", "status": "approved", "title": "", "type": "req"}"#));
    let returned = RstNeeds::to_view(
        &needs_json::to_rst_needs(&exchange, &context, &limits(), &NeverCancel).unwrap(),
        &context,
        &limits(),
        &NeverCancel,
    )
    .unwrap();
    assert!(
        returned.items[0].title.is_none()
            && ids(&returned) == ids(&view)
            && links(&returned) == links(&view)
    );
    // Links are elements of their own with their multiplicity: one case verifying two requirements is two addresses.
    let tree = requirements::tree(
        Profile::RstNeeds,
        &source,
        &context,
        &limits(),
        &NeverCancel,
    )
    .unwrap();
    let addresses: BTreeSet<String> = (0..tree.nodes.len())
        .map(|index| tree.address(index))
        .collect();
    for address in [
        "/items/LOCK-R01/text",
        "/items/LOCK-R02/title",
        "/links/verifies/test_lock_engages_within_200_ms/LOCK-R01",
        "/links/verifies/test_lock_engages_within_200_ms/LOCK-R02",
        "/documents/0/outline/0/item",
    ] {
        assert!(addresses.contains(address), "{address}");
    }
    assert!(
        !addresses.contains("/items/LOCK-R01/title")
            && !addresses.contains("/items/test_lock_engages_within_200_ms/attributes")
    );
    // A value with `;`, `,` and `/` inside a string field stays one value.
    assert!(
        matches!(&first.attributes[1].value, regen_formats::requirements::view::Value::String(scope) if scope.value == "host-tested; target qualification open")
    );
    assert!(matches!(
        view.documents[1].outline[0].content,
        Content::Item(_)
    ));
}
