// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "html")]
#![expect(
    clippy::expect_used,
    clippy::panic,
    clippy::unwrap_used,
    reason = "the pinned corpus and its formatter are test assertions"
)]

use regen_core::{NeverCancel, contracts::Limits};
use regen_render::html::{self, DomNode, Fragment, NodeValue, ParsePolicy};
use serde::Deserialize;
use std::{
    collections::BTreeSet,
    fmt::Write,
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
struct Manifest {
    revision: String,
    case_count: usize,
    run_count: usize,
    files: Vec<SourceFile>,
}

#[derive(Deserialize)]
struct SourceFile {
    path: String,
    bytes: u64,
    sha256: String,
    cases: usize,
}

#[derive(Deserialize)]
struct Divergence {
    file: String,
    case: usize,
    mode: String,
    reason: String,
}

fn namespace_name(namespace: &str) -> &str {
    match namespace {
        "http://www.w3.org/1999/xhtml" | "" => "",
        "http://www.w3.org/2000/svg" => "svg ",
        "http://www.w3.org/1998/Math/MathML" => "math ",
        "http://www.w3.org/XML/1998/namespace" => "xml ",
        "http://www.w3.org/1999/xlink" => "xlink ",
        "http://www.w3.org/2000/xmlns/" => "xmlns ",
        other => panic!("unrepresented namespace {other}"),
    }
}

// html5lib's normalized-tree notation, not an HTML serializer.
fn tree_lines(node: &DomNode, depth: usize, output: &mut String) {
    let indent = "  ".repeat(depth);
    match &node.value {
        NodeValue::Document => {
            for child in &node.children {
                tree_lines(child, depth, output);
            }
            return;
        }
        NodeValue::Element {
            namespace,
            local,
            attributes,
        } => {
            writeln!(output, "| {indent}<{}{local}>", namespace_name(namespace)).unwrap();
            let mut attributes = attributes.iter().collect::<Vec<_>>();
            attributes.sort_unstable_by_key(|(namespace, local, _)| {
                format!("{}{local}", namespace_name(namespace))
            });
            for (namespace, local, value) in attributes {
                writeln!(
                    output,
                    "| {indent}  {}{local}=\"{value}\"",
                    namespace_name(namespace)
                )
                .unwrap();
            }
        }
        NodeValue::Doctype {
            name,
            public_id,
            system_id,
        } => {
            if public_id.is_empty() && system_id.is_empty() {
                writeln!(output, "| {indent}<!DOCTYPE {name}>").unwrap();
            } else {
                writeln!(
                    output,
                    "| {indent}<!DOCTYPE {name} \"{public_id}\" \"{system_id}\">"
                )
                .unwrap();
            }
        }
        NodeValue::Text { text } => writeln!(output, "| {indent}\"{text}\"").unwrap(),
        NodeValue::Comment { text } => writeln!(output, "| {indent}<!-- {text} -->").unwrap(),
        NodeValue::ProcessingInstruction { .. } => {
            panic!("HTML tree contains a processing instruction")
        }
    }
    for child in &node.children {
        tree_lines(child, depth + 1, output);
    }
    if let Some(template) = &node.template {
        writeln!(output, "| {indent}  content").unwrap();
        tree_lines(template, depth + 2, output);
    }
}

fn fragment(value: &str, scripting: bool) -> Fragment {
    let (namespace, local) = match value.split_once(' ') {
        Some(("svg", local)) => ("http://www.w3.org/2000/svg", local),
        Some(("math", local)) => ("http://www.w3.org/1998/Math/MathML", local),
        Some((namespace, _)) => panic!("unknown fragment namespace {namespace}"),
        None => ("http://www.w3.org/1999/xhtml", value),
    };
    Fragment {
        namespace: namespace.into(),
        local: local.into(),
        attributes: Vec::new(),
        scripting,
        form_ancestor: false,
    }
}

fn root() -> PathBuf {
    std::env::var_os("REGEN_UPSTREAM_DIR").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.regen-upstream"),
        PathBuf::from,
    )
}

fn compare_case(
    file: &str,
    number: usize,
    source: &str,
    metadata: &str,
    expected: &str,
    mode: (bool, &str),
    known: bool,
) -> bool {
    let (scripting, mode) = mode;
    let fragment = metadata
        .split_once("#document-fragment\n")
        .map(|(_, value)| fragment(value.lines().next().unwrap(), scripting));
    let fragment_case = fragment.is_some();
    let policy = ParsePolicy {
        fragment,
        scripting,
        ..ParsePolicy::document_recovery()
    };
    let document = html::parse(
        source.as_bytes(),
        "html5lib-original",
        &policy,
        &Limits::bounded(),
        &NeverCancel,
    )
    .unwrap_or_else(|error| panic!("{file} case {number} {mode}: {error:?}"));
    let mut actual = String::new();
    if fragment_case {
        let root = document.tree().children.first().expect("fragment root");
        assert!(
            matches!(&root.value, NodeValue::Element { namespace, local, .. }
                if namespace == "http://www.w3.org/1999/xhtml" && local == "html")
        );
        for child in &root.children {
            tree_lines(child, 0, &mut actual);
        }
    } else {
        tree_lines(document.tree(), 0, &mut actual);
    }
    let actual = actual.trim_end_matches('\n');
    let different = actual != expected;
    if different && !known {
        let line = actual
            .lines()
            .zip(expected.lines())
            .position(|(actual, expected)| actual != expected)
            .unwrap_or_else(|| actual.lines().count().min(expected.lines().count()));
        eprintln!(
            "unexpected {file} case {number} {mode}, first different line {}",
            line + 1
        );
    }
    assert_eq!(document.serialize(), source.as_bytes());
    different
}

#[test]
#[ignore = "upstream suite html5lib is pinned, not carried: run python3 scripts/materialize_upstream.py, then this test with --ignored"]
fn html5lib_tree_construction_corpus_through_first_party_api() {
    let manifest: Manifest =
        serde_json::from_str(include_str!("upstream/html5lib/manifest.json")).unwrap();
    let known: Vec<Divergence> =
        serde_json::from_str(include_str!("upstream/html5lib/divergences.json")).unwrap();
    assert_eq!(
        manifest.revision,
        "9329e64694e7835d0dcff9811e22856ef6ad16f9"
    );
    assert!(known.iter().all(|item| !item.reason.is_empty()));
    let known_ids: BTreeSet<_> = known
        .iter()
        .map(|item| (item.file.as_str(), item.case, item.mode.as_str()))
        .collect();
    assert_eq!(known_ids.len(), known.len(), "duplicate known divergence");

    let root = root().join("html5lib");
    let mut observed = BTreeSet::new();
    let mut cases = 0;
    let mut runs = 0;
    for file in &manifest.files {
        let path = root.join(&file.path);
        let bytes =
            std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        assert_eq!(bytes.len() as u64, file.bytes, "{}", file.path);
        assert_eq!(regen_core::sha256(&bytes), file.sha256, "{}", file.path);
        let text = std::str::from_utf8(&bytes).unwrap();
        let text = text.strip_prefix("#data\n").unwrap();
        let blocks: Vec<_> = text.split("\n\n#data\n").collect();
        assert_eq!(blocks.len(), file.cases, "{}", file.path);

        for (index, block) in blocks.into_iter().enumerate() {
            cases += 1;
            let number = index + 1;
            let (source, sections) = block.strip_prefix("#errors\n").map_or_else(
                || block.split_once("\n#errors\n").unwrap(),
                |sections| ("", sections),
            );
            let (metadata, expected) = sections.split_once("#document\n").unwrap();
            let expected = expected.trim_end_matches('\n');
            let modes: &[(bool, &str)] = if metadata.contains("#script-on\n") {
                &[(true, "script-on")]
            } else if metadata.contains("#script-off\n") {
                &[(false, "script-off")]
            } else {
                &[(false, "script-off"), (true, "script-on")]
            };
            for &(scripting, mode) in modes {
                runs += 1;
                let known = known_ids.contains(&(file.path.as_str(), number, mode));
                if compare_case(
                    &file.path,
                    number,
                    source,
                    metadata,
                    expected,
                    (scripting, mode),
                    known,
                ) {
                    observed.insert((file.path.as_str(), number, mode));
                }
            }
        }
    }
    assert_eq!(cases, manifest.case_count);
    assert_eq!(runs, manifest.run_count);
    assert_eq!(observed, known_ids);
    eprintln!(
        "html5lib tree construction: {cases} cases, {runs} mode runs, {} passed, {} known divergences",
        runs - observed.len(),
        observed.len()
    );
}
