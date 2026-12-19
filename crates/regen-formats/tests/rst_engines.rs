// SPDX-License-Identifier: Apache-2.0
//! Agreement of the RST profiles with their reference engines (design 7.3) on the fixtures of
//! `examples/transformations/inputs/requirements/rst/`: Docutils 0.23 for the block structure, and a build of
//! Sphinx 9.2.0 with Sphinx-Needs 9.2.0 under the same TOML configuration for the needs. The engines are pinned,
//! not installed: `python3 scripts/reference_engines.py prepare`, then these tests with `--ignored`.
//!
//! What is shared. Nothing with Docutils: its doctree is compared as a sequence of block elements. With the
//! Sphinx-Needs build, every field but `content` is compared as raw JSON, which shares nothing; a `content` is
//! compared after both sides passed through ReGen's reStructuredText reader, so text trees are correlated.
//!
//! On files of other authors, the pinned upstream sources (`python3 scripts/materialize_upstream.py` as well): every
//! Docutils source the reader reads is compared with Docutils by the same block sequence, and every Sphinx-Needs
//! test project is built with its static inputs. Documentation pages are built separately.
//! The configuration is data. The runner writes its own conf.py.
#![cfg(feature = "rst")]
#[path = "common/engine.rs"]
mod engine;
use regen_core::{NeverCancel, contracts::Limits};
use regen_formats::{
    Context,
    needs_json::{self, NeedsJson},
    requirements::view::{Content, Format, Node, TextNode, View},
    rst::{self, RstNeeds},
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn limits() -> Limits {
    Limits::bounded()
}
/// The block elements of a doctree in document order. Left out: a system message, the section Docutils appends for them, the inside of
/// an element the profile carries as written, and every element a directive or a transform makes that is no block of the syntax
/// (a figure, a topic, the docinfo). A title or subtitle the DocTitle transform promoted counts as the section it was written as.
fn doctree_blocks(xml: &str) -> Vec<String> {
    const BLOCKS: [&str; 34] = [
        "section",
        "title",
        "paragraph",
        "bullet_list",
        "enumerated_list",
        "list_item",
        "definition_list",
        "term",
        "classifier",
        "definition",
        "field_list",
        "field",
        "literal_block",
        "block_quote",
        "attribution",
        "transition",
        "comment",
        "footnote",
        "citation",
        "substitution_definition",
        "table",
        "line_block",
        "option_list",
        "doctest_block",
        "note",
        "image",
        "attention",
        "caution",
        "danger",
        "error",
        "hint",
        "important",
        "tip",
        "warning",
    ];
    // Carried as written by the profile, or text: no block stands inside.
    const CARRIED: [&str; 14] = [
        "system_message",
        "table",
        "option_list",
        "footnote",
        "citation",
        "line_block",
        "substitution_definition",
        "comment",
        "literal_block",
        "paragraph",
        "title",
        "term",
        "classifier",
        "attribution",
    ];
    // A wrapper holds blocks: a `reference` around an image is what the `target` option of an image makes.
    const WRAPPERS: [&str; 4] = [
        "document",
        "definition_list_item",
        "field_body",
        "reference",
    ];
    let xml = xml
        .split("<section classes=\"system-messages\"")
        .next()
        .unwrap();
    let (mut blocks, mut at, mut skip, mut depth): (
        Vec<String>,
        usize,
        Option<(String, usize)>,
        usize,
    ) = (Vec::new(), 0, None, 0);
    while let Some(open) = xml[at..].find('<').map(|found| at + found) {
        let end = open + xml[open..].find('>').expect("a tag ends");
        let (closing, selfclosing) = (xml[open + 1..].starts_with('/'), xml[..end].ends_with('/'));
        let name: String = xml[open + 1 + usize::from(closing)..end]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        at = end + 1;
        if name.is_empty() {
            continue;
        }
        match &mut skip {
            Some((carried, nested)) => {
                if *carried == name && !selfclosing {
                    if closing {
                        *nested -= 1;
                    } else {
                        *nested += 1;
                    }
                }
                // Not an `else`: after any tag, the skip ends once the carried element has closed.
                if *nested == 0 {
                    skip = None;
                }
            }
            None if closing => depth -= 1,
            None => {
                let block = BLOCKS.contains(&name.as_str());
                if depth == 1 && matches!(name.as_str(), "title" | "subtitle") {
                    blocks.push("section".to_owned());
                }
                if block {
                    blocks.push(name.clone());
                } else if name == "subtitle" {
                    blocks.push("title".to_owned());
                }
                if selfclosing {
                    continue;
                }
                if CARRIED.contains(&name.as_str()) || !block && !WRAPPERS.contains(&name.as_str())
                {
                    skip = Some((name, 1));
                } else {
                    depth += 1;
                }
            }
        }
    }
    blocks
}
/// The block a carried unit is for Docutils, by how it starts; none for a directive, a target and an anonymous target.
fn carried_block(raw: &str) -> &'static str {
    match raw.strip_prefix("..").map(str::trim_start) {
        Some(rest) if rest.starts_with('[') => {
            if rest[1..].starts_with(|c: char| c.is_ascii_digit() || c == '#' || c == '*') {
                "footnote"
            } else {
                "citation"
            }
        }
        Some(rest) if rest.starts_with('|') => "substitution_definition",
        Some(rest) if rest.starts_with('_') => "",
        Some(rest)
            if rest
                .split_whitespace()
                .next()
                .is_some_and(|word| word.ends_with("::")) =>
        {
            ""
        }
        Some(_) => "comment",
        None if raw.starts_with("+-") || raw.starts_with('=') => "table",
        None if raw.starts_with('|') => "line_block",
        None if raw.starts_with(">>>") => "doctest_block",
        None if raw.starts_with("__") => "",
        None => "option_list",
    }
}
fn text_blocks(nodes: &[TextNode], blocks: &mut Vec<String>) {
    for node in nodes {
        let TextNode::Element {
            tag,
            attributes,
            children,
            ..
        } = node
        else {
            continue;
        };
        let member = |wanted: &str| {
            attributes
                .iter()
                .find(|(name, _)| name.value == wanted)
                .map(|(_, value)| value.value.as_str())
        };
        if let Some(raw) = member("raw") {
            let block = carried_block(raw);
            if !block.is_empty() {
                blocks.push(block.to_owned());
            }
            continue;
        }
        let name = member("name").map(str::to_ascii_lowercase);
        let block = match (tag.value.as_str(), name.as_deref()) {
            ("p", _) => "paragraph",
            ("ul", _) => "bullet_list",
            ("ol", _) => "enumerated_list",
            ("li", _) => "list_item",
            ("dl", _) => "definition_list",
            ("dt", _) => "term",
            ("classifier", _) => "classifier",
            ("dd", _) => "definition",
            ("fields", _) => "field_list",
            ("field", _) => "field",
            ("pre", _) => "literal_block",
            ("blockquote", _) => "block_quote",
            ("attribution", _) => "attribution",
            ("hr", _) => "transition",
            ("directive", Some("note")) => "note",
            ("directive", Some("image")) => "image",
            ("directive", Some("attention")) => "attention",
            ("directive", Some("caution")) => "caution",
            ("directive", Some("danger")) => "danger",
            ("directive", Some("error")) => "error",
            ("directive", Some("hint")) => "hint",
            ("directive", Some("important")) => "important",
            ("directive", Some("tip")) => "tip",
            ("directive", Some("warning")) => "warning",
            // Directives that make a block of the syntax.
            // A `code` with a language needs Pygments, which the pinned engine environment does not have: Docutils answers it with a warning
            // and no literal block. `code-block` and `sourcecode` are Sphinx's, whose options Docutils does not know.
            ("directive", Some("parsed-literal")) => "literal_block",
            ("directive", Some("code")) if member("arguments").is_none() => "literal_block",
            ("directive", Some("epigraph" | "highlights" | "pull-quote")) => "block_quote",
            ("directive", Some("table" | "csv-table" | "list-table")) => "table",
            ("directive", Some("line-block")) => "line_block",
            // `class` with a content sets the classes of the blocks in it.
            ("directive", Some("class")) => {
                text_blocks(children, blocks);
                ""
            }
            // Any other directive makes an element that is no block of the syntax, or is a system message for Docutils itself.
            _ => "",
        };
        if !block.is_empty() {
            blocks.push(block.to_owned());
        }
        if !matches!(
            block,
            "" | "paragraph"
                | "literal_block"
                | "term"
                | "classifier"
                | "attribution"
                | "table"
                | "line_block"
                | "image"
        ) {
            text_blocks(children, blocks);
        }
    }
}
fn view_blocks(nodes: &[Node], blocks: &mut Vec<String>) {
    for node in nodes {
        match &node.content {
            Content::Heading { .. } => blocks.extend(["section".to_owned(), "title".to_owned()]),
            Content::Body(text) => text_blocks(text, blocks),
            Content::Item(_) => {}
            Content::Opaque(unit) => {
                let block = carried_block(&unit.value);
                if !block.is_empty() {
                    blocks.push(block.to_owned());
                }
            }
        }
        view_blocks(&node.outline, blocks);
    }
}
fn document_blocks(view: &View) -> Vec<String> {
    let mut blocks = Vec::new();
    for document in &view.documents {
        if document.title.is_some() {
            blocks.extend(["section".to_owned(), "title".to_owned()]);
        }
        view_blocks(&document.outline, &mut blocks);
    }
    blocks
}
/// The DocTitle transform puts a promoted title before the comments and other pre-bibliographic elements that stood before its
/// section (`transforms/frontmatter.py`, `promote_title`): the same blocks, in the doctree's order.
fn promoted(mut ours: Vec<String>, theirs: &[String]) -> Vec<String> {
    let leading = ours
        .iter()
        .take_while(|block| matches!(block.as_str(), "comment" | "substitution_definition"))
        .count();
    if leading > 0
        && theirs.starts_with(&["section".to_owned(), "title".to_owned()])
        && ours[leading..].starts_with(&["section".to_owned(), "title".to_owned()])
    {
        ours[..leading + 2].rotate_left(leading);
    }
    ours
}
/// The view without its first field list, in document order.
fn without_first_fields(view: &View) -> View {
    let mut view = view.clone();
    let mut open: Vec<&mut Node> = view
        .documents
        .iter_mut()
        .flat_map(|document| document.outline.iter_mut())
        .rev()
        .collect();
    while let Some(node) = open.pop() {
        if let Content::Body(text) = &mut node.content
            && let Some(at) = text.iter().position(
                |node| matches!(node, TextNode::Element { tag, .. } if tag.value == "fields"),
            )
        {
            text.remove(at);
            break;
        }
        open.extend(node.outline.iter_mut().rev());
    }
    view
}
/// The RST cases of a pinned suite, as (path in the pin, file). The files are verified against their digests by `upstream_rst`.
fn pinned(suite: &str, profile: &str) -> Vec<(String, PathBuf)> {
    let root = std::env::var_os("REGEN_UPSTREAM_DIR").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.regen-upstream"),
        PathBuf::from,
    );
    let manifest: serde_json::Value = serde_json::from_slice(
        &std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join(format!("tests/upstream-requirements/{suite}/cases.json")),
        )
        .unwrap(),
    )
    .unwrap();
    manifest["cases"].as_array().unwrap().iter().filter(|case| case["profile"] == profile).filter_map(|case| case["input"]["path"].as_str()).filter(|path| path.ends_with(".rst"))
        .map(|path| { assert!(root.join(path).is_file(), "{path}: not materialized; run python3 scripts/materialize_upstream.py --suite {suite}"); (path.to_owned(), root.join(path)) }).collect()
}
#[expect(
    clippy::unwrap_used,
    reason = "J-TEST: the pinned per-source outcomes must be valid JSON"
)]
fn check_receipt(title: &str, receipt: &BTreeMap<String, Vec<String>>, fixture: &str) {
    let mut expected: BTreeMap<String, String> = serde_json::from_str(fixture).unwrap();
    println!("{title}");
    for (answer, files) in receipt {
        println!("  {}: {answer}", files.len());
        for path in files {
            assert_eq!(
                expected.remove(path).as_deref(),
                Some(answer.as_str()),
                "{path}"
            );
        }
    }
    assert!(expected.is_empty(), "missing files: {expected:?}");
}

#[test]
#[ignore = "reference engines are pinned, not installed: run python3 scripts/reference_engines.py prepare, then this test with --ignored"]
fn docutils_delimits_the_blocks_of_the_structure_fixture_as_the_reader_does() {
    let reference = engine::run("docutils", &engine::fixture("rst/structure.rst"), &[]);
    assert_eq!(reference.origin(), "engine:docutils 0.23");
    let view: View = RstNeeds::to_view(
        &std::fs::read(engine::fixture("rst/structure.rst")).unwrap(),
        &Context::default(),
        &limits(),
        &NeverCancel,
    )
    .unwrap();
    let blocks = document_blocks(&view);
    assert_eq!(
        blocks,
        doctree_blocks(reference.text()),
        "every block element, in document order"
    );
    assert!(
        blocks.len() > 40
            && [
                "enumerated_list",
                "definition_list",
                "field_list",
                "block_quote",
                "attribution",
                "transition",
                "literal_block",
                "footnote",
                "citation",
                "substitution_definition",
                "table",
                "line_block",
                "option_list",
                "doctest_block",
                "note",
                "image",
                "comment"
            ]
            .iter()
            .all(|block| blocks.iter().any(|found| found == block))
    );
    // The canonical spelling is the same document for Docutils.
    let canonical = engine::changed("rst/structure.rst", |source| {
        String::from_utf8(
            RstNeeds::serialize(
                source.as_bytes(),
                &Context::default(),
                &limits(),
                &NeverCancel,
            )
            .unwrap(),
        )
        .unwrap()
    });
    assert_eq!(
        doctree_blocks(engine::run("docutils", &canonical, &[]).text()),
        blocks
    );
}
#[test]
#[ignore = "reference engines are pinned, not installed: run python3 scripts/reference_engines.py prepare, then this test with --ignored"]
fn a_sphinx_needs_build_describes_the_needs_as_the_exchange_conversion_writes_them() {
    let configuration = std::fs::read(engine::fixture("rst/ubproject.toml")).unwrap();
    let context = Context {
        needs_configuration: Some(&configuration),
        ..Context::default()
    };
    let (mut records, mut fields, mut nested) = (0, 0, 0);
    for name in ["rst/brake.rst", "rst/trace.rst", "rst/values.rst"] {
        let reference = engine::run(
            "sphinx-needs",
            &engine::fixture(name),
            &[
                "--needs-config",
                engine::fixture("rst/ubproject.toml").to_str().unwrap(),
            ],
        );
        assert_eq!(reference.origin(), "engine:sphinx-needs 9.2.0");
        let source = std::fs::read(engine::fixture(name)).unwrap();
        let (built, written): (serde_json::Value, serde_json::Value) = (
            reference.json(),
            serde_json::from_slice(
                &needs_json::from_rst_needs(&source, &context, &limits(), &NeverCancel).unwrap(),
            )
            .unwrap(),
        );
        let (theirs, ours) = (
            built["versions"][built["current_version"].as_str().unwrap()]["needs"]
                .as_object()
                .unwrap(),
            written["versions"][""]["needs"].as_object().unwrap(),
        );
        assert_eq!(
            theirs.keys().collect::<Vec<_>>(),
            ours.keys().collect::<Vec<_>>(),
            "{name}: the same needs, in the builder's order"
        );
        // The content, in the canonical spelling of its text on both sides.
        let normalized: serde_json::Value = serde_json::from_slice(
            &NeedsJson::serialize(&reference.bytes, &context, &limits(), &NeverCancel).unwrap(),
        )
        .unwrap();
        let view = RstNeeds::to_view(&source, &context, &limits(), &NeverCancel).unwrap();
        let parents: Vec<&str> = view
            .documents
            .iter()
            .flat_map(|document| document.outline.iter())
            .filter(|node| !node.outline.is_empty())
            .filter_map(|node| match &node.content {
                Content::Item(id) => Some(id.value.as_str()),
                _ => None,
            })
            .collect();
        for (id, record) in ours {
            records += 1;
            for (field, value) in record.as_object().unwrap() {
                // Raw JSON against raw JSON: identifier, type, title, every option value, every link list with its conditions.
                // The builder leaves `hide` and `collapse` out of its file (9.2.0 `data.py`, `exclude_json`); the conversion carries every stated option.
                if matches!(field.as_str(), "hide" | "collapse") {
                    assert!(theirs[id].get(field).is_none(), "{name}: {id}.{field}");
                    continue;
                }
                if field != "content" {
                    assert_eq!(&theirs[id][field], value, "{name}: {id}.{field}");
                    fields += 1;
                }
            }
            let content = &normalized["versions"][built["current_version"].as_str().unwrap()]["needs"]
                [id]["content"];
            // A build keeps a nested need inside its parent's content; the conversion writes the text around it (outline-loss into the exchange file).
            if parents.contains(&id.as_str()) {
                assert!(
                    content
                        .as_str()
                        .unwrap()
                        .starts_with(record["content"].as_str().unwrap())
                        && content != &record["content"],
                    "{name}: {id}"
                );
                nested += 1;
            } else {
                assert_eq!(content, &record["content"], "{name}: {id}.content");
            }
        }
        // What the build computes and the file does not state: the nesting as a link, the back links.
        if name == "rst/brake.rst" {
            assert_eq!(
                (
                    &theirs["BRK-S01"]["parent_needs"],
                    &theirs["BRK-R01"]["verifies_back"]
                ),
                (
                    &serde_json::json!(["BRK-R02"]),
                    &serde_json::json!(["test_brake_engages_within_150_ms"])
                )
            );
        }
    }
    assert_eq!(
        (records, fields, nested),
        (9, 49, 1),
        "one need holds a nested need"
    );
    // What the profile refuses, the build drops or reads by a rule the profile does not imitate: a need type in another case creates no need.
    let upper = engine::changed("rst/trace.rst", |source| {
        source.replace(".. spec:: Timer", ".. SPEC:: Timer")
    });
    let reference = engine::run(
        "sphinx-needs",
        &upper,
        &[
            "--needs-config",
            engine::fixture("rst/ubproject.toml").to_str().unwrap(),
        ],
    );
    assert!(reference.json()["versions"][reference.json()["current_version"].as_str().unwrap()]["needs"].as_object().unwrap().is_empty());
    assert_eq!(
        RstNeeds::to_view(
            &std::fs::read(&upper).unwrap(),
            &context,
            &limits(),
            &NeverCancel
        )
        .unwrap_err()
        .code,
        "rst_syntax_unsupported"
    );
}

#[test]
#[ignore = "reference engines and upstream suites are pinned, not installed: run python3 scripts/reference_engines.py prepare and python3 scripts/materialize_upstream.py --suite docutils, then this test with --ignored"]
fn docutils_delimits_the_blocks_of_the_pinned_sources_as_the_reader_does() {
    let mut receipt: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (path, file) in pinned("docutils", "rst-docutils023-blocks") {
        let view = match RstNeeds::to_view(
            &std::fs::read(&file).unwrap(),
            &Context::default(),
            &limits(),
            &NeverCancel,
        ) {
            Ok(view) => view,
            Err(error) => {
                let answer = format!("ReGen refusal: {}", error.code);
                receipt.entry(answer).or_default().push(path);
                continue;
            }
        };
        let answer = match engine::try_run("docutils", &file, &[]) {
            Err(refusal) => format!(
                "not comparable: Docutils wrote no doctree ({})",
                refusal.0.lines().next().unwrap_or("")
            ),
            Ok(reference) => {
                // The DocInfo transform turns a field list that opens the document into bibliographic elements, and an abstract or a
                // dedication into a topic: left out on both sides.
                let docinfo = ["<docinfo", "classes=\"abstract\"", "classes=\"dedication\""]
                    .iter()
                    .any(|mark| reference.text().contains(mark));
                let theirs = doctree_blocks(reference.text());
                let ours = promoted(
                    document_blocks(&if docinfo {
                        without_first_fields(&view)
                    } else {
                        view.clone()
                    }),
                    &theirs,
                );
                let messages: Vec<&str> = reference.record["messages"]
                    .as_array()
                    .map(|list| list.iter().filter_map(|line| line.as_str()).collect())
                    .unwrap_or_default();
                let reported = |level: &str| messages.iter().any(|line| line.contains(level));
                if ours == theirs {
                    if docinfo {
                        "agreed, the docinfo left out".to_owned()
                    } else {
                        "agreed".to_owned()
                    }
                } else {
                    let at = ours
                        .iter()
                        .zip(&theirs)
                        .take_while(|(ours, theirs)| ours == theirs)
                        .count();
                    println!(
                        "  {path}: block {at} of {}/{} is {:?} here and {:?} for Docutils",
                        ours.len(),
                        theirs.len(),
                        ours.get(at),
                        theirs.get(at)
                    );
                    // What Docutils reports with an error and reads by recovery is no reference for the block that follows.
                    if reported("(ERROR/3)") || reported("(SEVERE/4)") {
                        "not comparable: Docutils reports an error in the file".to_owned()
                    }
                    // The engine runs with `--no-file-insertion --no-raw`: what such a directive would make is not in its doctree.
                    else if reported("disabled") || reported("deactivated") {
                        "not comparable: the engine disables file insertion and raw".to_owned()
                    } else {
                        "differing".to_owned()
                    }
                }
            }
        };
        receipt.entry(answer).or_default().push(path);
    }
    check_receipt(
        "Docutils by source:",
        &receipt,
        include_str!("docutils_outcomes.json"),
    );
}
/// Compare one source with the records attributed to its docname in the project build.
#[expect(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "J-TEST: successful conversions and builds must contain the versioned needs records under comparison"
)]
fn against_a_build(
    file: &Path,
    configuration: &[u8],
    built: Option<&serde_json::Value>,
    docname: &str,
) -> String {
    let source = std::fs::read(file).unwrap();
    let context = Context {
        needs_configuration: Some(configuration),
        ..Context::default()
    };
    let ours = needs_json::from_rst_needs(&source, &context, &limits(), &NeverCancel);
    let (ours, built) = match (ours, built) {
        (Err(error), None) => return format!("joint refusal: {}", error.code),
        (Err(error), Some(_)) if error.code.starts_with("sphinx_needs_config") => {
            return format!("incomparable: {}", error.code);
        }
        (Err(error), Some(_)) => return format!("ReGen refusal after Sphinx pass: {}", error.code),
        (Ok(_), None) => return "incomparable: Sphinx refusal".into(),
        (Ok(ours), Some(reference)) => (ours, reference),
    };
    let written: serde_json::Value = serde_json::from_slice(&ours).unwrap();
    let version = built["current_version"].as_str().unwrap();
    let records = built["versions"][version]["needs"].as_object().unwrap();
    let theirs: serde_json::Map<_, _> = records
        .iter()
        .filter(|(_, need)| need["docname"].as_str() == Some(docname))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    let ours = written["versions"][""]["needs"].as_object().unwrap();
    if !theirs.keys().eq(ours.keys()) {
        return format!(
            "value difference: IDs ({} here, {} in build)",
            ours.len(),
            theirs.len()
        );
    }
    if ours.is_empty() {
        return "zero needs".into();
    }
    for (id, record) in ours {
        for (field, value) in record.as_object().unwrap() {
            if matches!(field.as_str(), "hide" | "collapse") {
                continue;
            }
            if field == "content" {
                let read = |content: &serde_json::Value| {
                    rst::to_json_checked(
                        content.as_str()?.as_bytes(),
                        &context,
                        &limits(),
                        &NeverCancel,
                    )
                    .ok()
                };
                if &theirs[id][field] != value
                    && (read(&theirs[id][field]).is_none()
                        || read(&theirs[id][field]) != read(value))
                {
                    let holds = theirs.values().any(|other| {
                        other["parent_needs"].as_array().is_some_and(|parents| {
                            parents
                                .iter()
                                .any(|parent| parent.as_str() == Some(id.as_str()))
                        })
                    });
                    return if holds {
                        "value difference: the build keeps a nested need in the content of the need that holds it".to_owned()
                    } else {
                        "value difference: a content".to_owned()
                    };
                }
            } else if &theirs[id][field] != value {
                return format!("value difference: the field {field}");
            }
        }
    }
    "non-empty match".to_owned()
}

#[expect(
    clippy::unwrap_used,
    reason = "J-TEST: every project group must have a pinned source, configuration digest and readable build inputs"
)]
fn compare_project(name: &str, files: &[(String, PathBuf)]) -> Vec<(String, String)> {
    let first = &files.first().unwrap().1;
    let project = Path::new(name).extension().is_none_or(|ext| ext != "rst");
    let (toml, reference) = if project {
        let digests: serde_json::Value =
            serde_json::from_str(include_str!("sphinx_projects.json")).unwrap();
        if digests.get(name).unwrap().is_null() {
            return files
                .iter()
                .map(|(path, _)| (path.clone(), "incomparable: non-TOML configuration".into()))
                .collect();
        }
        let output =
            std::env::temp_dir().join(format!("regen-needs-{}-{name}.toml", std::process::id()));
        let _ = std::fs::remove_file(&output);
        let reference = engine::try_run(
            "sphinx-needs",
            first,
            &["--needs-project", output.to_str().unwrap()],
        );
        let config = std::fs::read(&output).unwrap();
        std::fs::remove_file(output).unwrap();
        (config, reference)
    } else {
        // Documentation pages are individual examples outside doc_test.
        let toml = first
            .ancestors()
            .find(|dir| dir.ends_with("docs"))
            .unwrap()
            .join("ubproject.toml");
        (
            std::fs::read(&toml).unwrap(),
            engine::try_run(
                "sphinx-needs",
                first,
                &["--needs-config", toml.to_str().unwrap()],
            ),
        )
    };
    let built = reference
        .map(|output| output.json())
        .map_err(|error| eprintln!("{name}: {}", error.0))
        .ok();
    files
        .iter()
        .map(|(path, file)| {
            let docname = if project {
                path.split_once("/doc_test/")
                    .unwrap()
                    .1
                    .split_once('/')
                    .unwrap()
                    .1
                    .strip_suffix(".rst")
                    .unwrap()
            } else {
                "index"
            };
            let answer = against_a_build(file, &toml, built.as_ref(), docname);
            (path.clone(), answer)
        })
        .collect()
}

#[test]
#[ignore = "requires prepared sphinx-needs and the materialized sphinx-needs suite"]
#[expect(
    clippy::unwrap_used,
    reason = "J-TEST: doc_test paths must name a project and a failed worker must fail the suite"
)]
fn a_sphinx_needs_build_of_each_pinned_source_describes_the_needs_as_the_exchange_conversion_does()
{
    let mut groups = BTreeMap::<String, Vec<_>>::new();
    for (path, file) in pinned("sphinx-needs", "rst-sphinx-needs92") {
        let name = path
            .split_once("/doc_test/")
            .map_or(path.as_str(), |(_, rest)| rest.split_once('/').unwrap().0);
        groups
            .entry(name.to_owned())
            .or_default()
            .push((path, file));
    }
    // One build per project, with bounded parallelism for independent builds.
    let groups: Vec<_> = groups.into_iter().collect();
    let mut receipt: BTreeMap<String, Vec<String>> = BTreeMap::new();
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..4)
            .map(|offset| {
                let jobs = groups.iter().skip(offset).step_by(4);
                scope.spawn(move || {
                    jobs.flat_map(|(name, files)| compare_project(name, files))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        for worker in workers {
            for (path, answer) in worker.join().unwrap() {
                receipt.entry(answer).or_default().push(path);
            }
        }
    });
    check_receipt(
        "Sphinx-Needs by source:",
        &receipt,
        include_str!("sphinx_needs_outcomes.json"),
    );
}
