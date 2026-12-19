// SPDX-License-Identifier: Apache-2.0
#[cfg(feature = "diagram")]
use regen_core::{NeverCancel, contracts::Limits};
#[cfg(feature = "diagram")]
use regen_render::{
    diagram,
    html::{self, DomNode, NodeValue, ParsePolicy},
};
#[cfg(feature = "diagram")]
use std::collections::{BTreeMap, BTreeSet};

type Checked = Result<(), Box<dyn std::error::Error>>;
#[cfg(feature = "diagram")]
fn attr<'a>(node: &'a DomNode, name: &str) -> Option<&'a str> {
    let NodeValue::Element { attributes, .. } = &node.value else {
        return None;
    };
    attributes
        .iter()
        .find(|(_, key, _)| key == name)
        .map(|(_, _, value)| value.as_str())
}
#[cfg(feature = "diagram")]
fn words(node: &DomNode) -> String {
    if let NodeValue::Text { text } = &node.value {
        return text.clone();
    }
    node.children.iter().map(words).collect()
}
#[cfg(feature = "diagram")]
#[derive(Default)]
struct Reading<'a> {
    rows: BTreeMap<&'a str, &'a DomNode>,
    statements: BTreeMap<&'a str, String>,
    citations: BTreeMap<&'a str, &'a DomNode>,
    branches: BTreeSet<(&'a str, &'a str)>,
    types: BTreeMap<&'a str, BTreeSet<&'a str>>,
    key: BTreeMap<&'a str, &'a str>,
    glyphs: BTreeMap<&'a str, String>,
}
#[cfg(feature = "diagram")]
impl<'a> Reading<'a> {
    fn visit(&mut self, n: &'a DomNode, parent: Option<&'a str>) {
        let id = attr(n, "data-case-node");
        if let Some(id) = id {
            assert!(self.rows.insert(id, n).is_none(), "repeated row {id}");
            if let (Some(kind), Some(paint)) =
                (attr(n, "data-case-type"), attr(n, "data-rgd-paint"))
            {
                self.types.entry(kind).or_default().insert(paint);
            }
            if let Some(parent) = parent {
                self.branches.insert((parent, id));
            }
        }
        if let (Some(parent), Some(link)) = (
            parent,
            attr(n, "href").filter(|_| attr(n, "data-case-ref").is_some()),
        ) && let Some((_, id)) = link.trim_end_matches("-row").rsplit_once("-node-")
        {
            self.branches.insert((parent, id));
        }
        if let Some(parent) = parent {
            match attr(n, "class") {
                Some("rgd-case-statement") => {
                    self.statements.insert(parent, words(n));
                }
                Some("rgd-case-evidence") => {
                    self.citations.insert(parent, n);
                }
                _ => {}
            }
        }
        if let Some(kind) = attr(n, "data-case-key") {
            if let Some(paint) = attr(n, "data-rgd-paint") {
                self.key.insert(kind, paint);
            }
            if self.types.contains_key(kind)
                && let Some(b) = n.children.first()
            {
                self.glyphs.insert(kind, words(b));
            }
        }
        for c in &n.children {
            self.visit(c, id.or(parent));
        }
    }
}
#[cfg(feature = "diagram")]
fn check(source: &str) -> Checked {
    let limits = Limits::bounded();
    let book = diagram::decode(source.as_bytes(), &limits, &NeverCancel)?;
    let output = diagram::render_fragment(source.as_bytes(), "book", None, &limits, &NeverCancel)?;
    let page = std::str::from_utf8(&output)?;
    if book
        .views
        .iter()
        .any(|v| !matches!(v.layout, diagram::Layout::AssuranceCase {}))
    {
        assert!(!page.contains("rgd-case-outline"));
        return Ok(());
    }
    let outline = page
        .split_once("<div class=\"rgd-case-outline\"")
        .ok_or("missing outline")?
        .1;
    let outline = outline.split_once("</details><nav").ok_or("missing key")?.0;
    let document = format!("<!doctype html><title>Case</title><div{outline}</details>");
    let dom = html::parse(
        document.as_bytes(),
        "case",
        &ParsePolicy::document_recovery(),
        &limits,
        &NeverCancel,
    )?;
    let mut read = Reading::default();
    read.visit(dom.tree(), None);
    let mut ids = BTreeSet::new();
    for view in &book.views {
        for n in &view.nodes {
            ids.insert(n.id.as_str());
            let data = n.data.case().ok_or("missing GSN data")?;
            assert_eq!(
                read.statements.get(n.id.as_str()).map(String::as_str),
                Some(data.statement)
            );
            if let Some(e) = data.evidence {
                let citation = read
                    .citations
                    .get(n.id.as_str())
                    .ok_or("missing evidence")?;
                let s = words(citation);
                if let Some(href) = citation.children.iter().find_map(|n| attr(n, "href")) {
                    let copy = format!("../assets/source/{}", e.path);
                    assert!(href == copy || href == format!("{copy}.txt"));
                    assert!(s.contains(e.path.rsplit('/').next().ok_or("empty path")?));
                } else {
                    assert!(s.contains(&e.path));
                }
                assert!(s.contains(&e.sha256));
                assert!(s.contains(&e.kind.replace('_', " ")));
            }
        }
        for e in &view.edges {
            let pair = if e.relation == diagram::Relation::Challenges {
                (
                    view.edges
                        .iter()
                        .find(|t| t.id == e.to)
                        .map_or(e.to.as_str(), |t| t.from.as_str()),
                    e.from.as_str(),
                )
            } else {
                (e.from.as_str(), e.to.as_str())
            };
            assert!(read.branches.contains(&pair), "{}: {pair:?}", view.id);
        }
    }
    assert_eq!(read.rows.keys().copied().collect::<BTreeSet<_>>(), ids);
    for (kind, paints) in &read.types {
        assert_eq!(
            read.key.get(kind),
            paints.first().filter(|_| paints.len() == 1)
        );
    }
    assert_eq!(
        read.glyphs.values().collect::<BTreeSet<_>>().len(),
        read.types.len()
    );
    for glyph in read.glyphs.values() {
        assert!(
            !page
                .split("class=\"rgd-node\"")
                .skip(1)
                .filter_map(|node| node.split_once("</a>"))
                .any(|(face, _)| face.contains(&format!(">{glyph} ")))
        );
    }
    Ok(())
}

fn guide_cases() -> Result<Vec<&'static str>, Box<dyn std::error::Error>> {
    let markdown = include_str!("../../../docs/assurance-cases.md");
    let mut cases = Vec::new();
    for fence in markdown.split("```regen-diagram\n").skip(1) {
        cases.push(fence.split_once("\n```").ok_or("unclosed fence")?.0);
    }
    assert!(!cases.is_empty(), "missing assurance-cases.md example");
    cases.push(include_str!("../../../docs/data/diagram-data.json"));
    Ok(cases)
}

#[test]
fn guide_cases_have_outline_views() -> Checked {
    for source in guide_cases()? {
        let book: serde_json::Value = serde_json::from_str(source)?;
        let views = book
            .get("views")
            .and_then(|v| v.as_array())
            .filter(|views| !views.is_empty())
            .ok_or("guide case requires at least one view")?;
        for view in views {
            assert_eq!(
                view.pointer("/layout/kind").and_then(|v| v.as_str()),
                Some("assurance_case")
            );
        }
    }
    Ok(())
}

#[cfg(feature = "diagram")]
#[test]
fn case_rows_keep_statements_bindings_and_relations_across_views() -> Checked {
    for source in [
        include_str!("../../../examples/diagrams/graph/assurance-case-complete.json"),
        include_str!("../../../examples/diagrams/graph/assurance-case.json"),
    ]
    .into_iter()
    .chain(guide_cases()?)
    {
        check(source)?;
    }
    Ok(())
}
