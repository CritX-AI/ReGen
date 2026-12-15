// SPDX-License-Identifier: Apache-2.0
use super::{Format, render};
use crate::diagram::{Config, NodeData, decode};
use regen_core::{NeverCancel, contracts::Limits};
use std::{collections::BTreeSet, error::Error, fs, path::Path};

use super::frame::attr;
use crate::html::{DomNode, NodeValue};
use std::collections::BTreeMap;
fn config() -> serde_json::Result<Config> {
    serde_json::from_str(
        r#"{"format":"regen.diagram-config/1","theme":"critx-ai-2026","appearance":"light"}"#,
    )
}

// Native detail text stays visible, but node titles now wrap in the typesetter.
fn check_labels(
    view: &crate::diagram::View,
    source: &str,
    format: Format,
    limits: &Limits,
) -> Result<(), Box<dyn Error>> {
    fn gather(dom: &DomNode, counts: &mut BTreeMap<String, usize>, format: Format) {
        if matches!(&dom.value, NodeValue::Element { local, .. } if local == "text" || local == "tspan")
            && attr(dom, "class") != "rgd-name"
        {
            for child in &dom.children {
                if let NodeValue::Text { text } = &child.value {
                    let suffix = match format {
                        Format::Tikz => format!(" {{{}}};", super::writer::latex(text)),
                        Format::Cetz => format!(", {}))", super::writer::typst(text)),
                    };
                    *counts.entry(suffix).or_default() += 1;
                }
            }
        }
        for child in &dom.children {
            gather(child, counts, format);
        }
    }
    let drawing = crate::diagram::draw(
        view,
        &view.id,
        limits,
        &NeverCancel,
        crate::diagram::canvas::DrawMode::INTERACTIVE,
    )?;
    let mut counts = BTreeMap::new();
    gather(
        &crate::html::drawing_tree(&drawing.svg, limits, &NeverCancel)?,
        &mut counts,
        format,
    );
    for (suffix, n) in counts {
        assert_eq!(
            source.lines().filter(|l| l.ends_with(&suffix)).count(),
            n,
            "{}: {suffix}",
            view.id
        );
    }
    Ok(())
}

#[test]
fn examples_keep_each_node_occurrence_and_directed_edge() -> Result<(), Box<dyn Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/diagrams");
    let limits = Limits::bounded();
    let mut families = BTreeSet::new();
    for dir in ["graph", "structured", "spatial"] {
        for entry in fs::read_dir(root.join(dir))? {
            let path = entry?.path();
            let bytes = fs::read(path)?;
            let book = decode(&bytes, &limits, &NeverCancel)?;
            for format in [Format::Tikz, Format::Cetz] {
                let figures = render(&bytes, &config()?, format, &limits, &NeverCancel)?;
                assert_eq!(figures.len(), book.views.len());
                for (fig, view) in figures.iter().zip(&book.views) {
                    families.insert(view.layout.kind());
                    let source = std::str::from_utf8(&fig.source)?;
                    check_labels(view, source, format, &limits)?;
                    let (open, close) = match format {
                        Format::Tikz => (r"\rgFrame{", "}{"),
                        Format::Cetz => ("frame(\"", "\", "),
                    };
                    let actual: Vec<_> = source
                        .lines()
                        .filter_map(|line| {
                            line.trim()
                                .strip_prefix(open)?
                                .split_once(close)
                                .map(|p| p.0)
                        })
                        .collect();
                    let mut expected = BTreeSet::new();
                    for n in &view.nodes {
                        if let NodeData::Delta { before, after } = &n.data {
                            for (variant, present) in
                                [("before", before.is_some()), ("after", after.is_some())]
                            {
                                if present {
                                    expected.insert(super::name(variant, &n.id));
                                }
                            }
                        } else {
                            expected.insert(super::name("", &n.id));
                        }
                    }
                    assert_eq!(actual.len(), expected.len(), "{}", view.id);
                    assert_eq!(
                        actual.into_iter().collect::<BTreeSet<_>>(),
                        expected.iter().map(String::as_str).collect()
                    );
                    check_routes(view, source, format, &limits)?;
                }
            }
        }
    }
    assert_eq!(families.len(), 15);
    Ok(())
}

fn scan<'a>(
    dom: &'a DomNode,
    mut edge: &'a str,
    mut snapshot: &'a str,
    paths: &mut BTreeMap<(&'a str, &'a str), (&'a str, &'a str, bool)>,
    outlines: &mut usize,
) {
    if !attr(dom, "data-snapshot").is_empty() {
        snapshot = attr(dom, "data-snapshot");
    }
    if !attr(dom, "data-edge").is_empty() {
        edge = attr(dom, "data-edge");
    }
    let dashed = attr(dom, "class")
        .split_whitespace()
        .any(|c| matches!(c, "rgd-external" | "rgd-boundary" | "rgd-optional"))
        || !attr(dom, "stroke-dasharray").is_empty();
    if let NodeValue::Element { local, .. } = &dom.value {
        if local == "path" && !edge.is_empty() {
            paths.insert(
                (snapshot, edge),
                (attr(dom, "marker-start"), attr(dom, "marker-end"), dashed),
            );
        } else if dashed && matches!(local.as_str(), "rect" | "path") {
            *outlines += 1;
        }
    }
    for c in &dom.children {
        scan(c, edge, snapshot, paths, outlines);
    }
}
fn check_routes(
    view: &crate::diagram::View,
    source: &str,
    format: Format,
    limits: &Limits,
) -> Result<(), Box<dyn Error>> {
    let drawing = crate::diagram::draw(
        view,
        &view.id,
        limits,
        &NeverCancel,
        crate::diagram::canvas::DrawMode::INTERACTIVE,
    )?;
    let root = crate::html::drawing_tree(&drawing.svg, limits, &NeverCancel)?;
    let mut paths = BTreeMap::new();
    let mut outlines = 0;
    scan(&root, "", "", &mut paths, &mut outlines);
    let dash = match format {
        Format::Tikz => ",dashed",
        Format::Cetz => "dash: \"dashed\"",
    };
    assert_eq!(
        source.matches(dash).count(),
        outlines + paths.values().filter(|p| p.2).count(),
        "{}",
        view.id
    );
    for edge in &view.edges {
        let mut routes = source
            .lines()
            .zip(source.lines().skip(1))
            .filter(|(comment, _)| comment.contains(&format!(" Edge {}:", edge.id)));
        for (variant, ends) in [
            ("", None),
            ("before", edge.before.as_ref()),
            ("after", edge.after.as_ref()),
        ] {
            if variant.is_empty() && (edge.before.is_some() || edge.after.is_some())
                || !variant.is_empty() && ends.is_none()
            {
                continue;
            }
            let (_, line) = routes.next().ok_or("missing exported path")?;
            let (start, end, dashed) = paths
                .get(&(variant, edge.id.as_str()))
                .ok_or("missing native path")?;
            let (from, to) = ends.map_or((&edge.from, &edge.to), |s| (&s.from, &s.to));
            let ports: Vec<_> = match format {
                Format::Tikz => line
                    .split("([rg port={")
                    .skip(1)
                    .filter_map(|s| s.split_once('}').map(|p| p.0))
                    .collect(),
                Format::Cetz => line
                    .split("port(\"")
                    .skip(1)
                    .filter_map(|s| s.split_once('"').map(|p| p.0))
                    .collect(),
            };
            let expected: Vec<_> = [from, to]
                .into_iter()
                .filter(|id| view.nodes.iter().any(|n| n.id == **id))
                .map(|id| super::name(variant, id))
                .collect();
            assert_eq!(ports, expected, "{}: {line}", edge.id);
            assert_eq!(line.contains(dash), *dashed, "{line}");
            let (a, b) = match format {
                Format::Cetz => (
                    line.contains("start: (symbol:"),
                    line.contains("end: (symbol:"),
                ),
                Format::Tikz => line
                    .split_once("arrows={")
                    .and_then(|(_, s)| s.split_once('}'))
                    .and_then(|(s, _)| s.split_once('-'))
                    .map_or((false, line.contains(",-Triangle]")), |(a, b)| {
                        (!a.is_empty(), !b.is_empty())
                    }),
            };
            assert_eq!((a, b), (!start.is_empty(), !end.is_empty()), "{line}");
        }
        assert!(
            routes.next().is_none(),
            "unexpected duplicate edge {}",
            edge.id
        );
    }
    Ok(())
}

#[test]
fn selected_child_keeps_its_book_ordinal_and_never_emits_inspector_text()
-> Result<(), Box<dyn Error>> {
    let bytes = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/diagrams/graph/architecture.json"
    ));
    let mut config = config()?;
    config.view = Some("monitor-detail".into());
    for format in [Format::Tikz, Format::Cetz] {
        let figures = render(bytes, &config, format, &Limits::bounded(), &NeverCancel)?;
        let [child] = figures.as_slice() else {
            return Err("expected just the selected child".into());
        };
        assert_eq!(child.directory, "view-2-monitor-detail");
        assert!(
            format
                .preview()
                .contains(&format!("figure.{}", format.extension()))
        );
        let source = std::str::from_utf8(&child.source)?;
        let book = decode(bytes, &Limits::bounded(), &NeverCancel)?;
        for node in book
            .views
            .iter()
            .flat_map(|v| &v.nodes)
            .filter(|n| !n.description.is_empty())
        {
            assert!(!source.contains(&node.description));
        }
    }
    config.view = Some("absent".into());
    assert!(
        render(
            bytes,
            &config,
            Format::Cetz,
            &Limits::bounded(),
            &NeverCancel
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn abridged_case_title_prints_the_whole_authored_claim_once() -> Result<(), Box<dyn Error>> {
    let bytes = include_bytes!("../../../../../examples/diagrams/graph/assurance-case.json");
    let mut book: serde_json::Value = serde_json::from_slice(bytes)?;
    let node = book.pointer_mut("/views/0/nodes/0").ok_or("missing goal")?;
    node["label"] = "Short introduction…".into();
    let statement = node
        .pointer("/data/statement")
        .and_then(serde_json::Value::as_str)
        .ok_or("missing claim")?
        .to_owned();
    let bytes = serde_json::to_vec(&book)?;
    for format in [Format::Tikz, Format::Cetz] {
        let figures = render(&bytes, &config()?, format, &Limits::bounded(), &NeverCancel)?;
        let source = std::str::from_utf8(&figures.first().ok_or("missing figure")?.source)?;
        let printed = match format {
            Format::Tikz => super::writer::latex(&statement),
            Format::Cetz => super::writer::typst(&statement),
        };
        assert_eq!(source.matches(&printed).count(), 1);
        assert!(!source.contains("Short introduction…"));
    }
    Ok(())
}
