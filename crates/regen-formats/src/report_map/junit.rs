// SPDX-License-Identifier: Apache-2.0
//! A case view of the XML profile's elements, attributes and merged character data.
//! Offsets in a serialization of the XML exchange tree would not address the report.
use super::{Eval, Fields, Node, Row, fault, limit, region::selected};
use crate::xml::{Child, Document, Element};
use regen_core::{MapLimit, Result};
use std::collections::BTreeMap;
use std::ops::Range;

#[derive(Clone, Copy, Debug)]
pub(super) enum Implicit {
    Passed,
    AmbiguousAt(usize),
}
#[derive(Clone, Copy)]
pub(super) struct Case<'a> {
    suite: &'a Element<'a>,
    element: &'a Element<'a>,
    outcome: Option<&'a Element<'a>>,
    implicit: Option<Implicit>,
    doc: &'a Document<'a>,
}
#[derive(Clone, Copy)]
pub(super) enum View<'a> {
    Rows(&'a [Case<'a>], usize),
    Case(Case<'a>),
    Text(&'a str, usize, usize),
}
impl View<'_> {
    pub fn span(self) -> Range<usize> {
        match self {
            Self::Rows(_, end) => 0..end,
            Self::Case(c) => c.element.span.clone(),
            Self::Text(_, start, end) => start..end,
        }
    }
    pub fn len(self) -> Option<usize> {
        if let Self::Rows(rows, _) = self {
            Some(rows.len())
        } else {
            None
        }
    }
    pub fn at(self, i: usize) -> Option<Self> {
        if let Self::Rows(rows, _) = self {
            rows.get(i).copied().map(Self::Case)
        } else {
            None
        }
    }
    pub fn key(self, key: &str, mut visit: impl FnMut() -> Result<()>) -> Result<Option<Self>> {
        let Self::Case(c) = self else { return Ok(None) };
        let (element, attr) = match key {
            "suite" => (c.suite, "name"),
            "name" | "classname" | "time" | "file" | "line" => (c.element, key),
            _ => {
                let Some(outcome) = c.outcome else {
                    return Ok(None);
                };
                match key {
                    "kind" => {
                        let start = outcome.tag.start + 1;
                        return Ok(Some(Self::Text(
                            outcome.name,
                            start,
                            start + outcome.name.len(),
                        )));
                    }
                    "body" => {
                        if let [Child::Text(i)] = outcome.children.as_slice() {
                            let text = c.doc.text(*i);
                            return Ok(Some(Self::Text(
                                &text.value,
                                text.span.start,
                                text.span.end,
                            )));
                        }
                        return Ok(None);
                    }
                    "message" | "type" => (outcome, key),
                    _ => return Ok(None),
                }
            }
        };
        for a in &element.attributes {
            visit()?;
            if a.name == attr {
                return Ok(Some(Self::Text(&a.value, a.span.start, a.span.end)));
            }
        }
        Ok(None)
    }
}

pub(super) fn cases<'a>(
    doc: &'a Document<'a>,
    eval: &mut Eval<'_>,
    ignored: &mut BTreeMap<String, usize>,
    implicit_pass: bool,
    line: usize,
) -> Result<Vec<Case<'a>>> {
    let root = doc.element(doc.root());
    if root.namespace != 0 || !matches!(root.name, "testsuites" | "testsuite") {
        return Err(fault(
            "mapping_junit_root",
            line,
            Some(root.span.start),
            "supply an unqualified testsuites or testsuite root",
        ));
    }
    let mut rows = Vec::new();
    let max_rows = eval.limits.rows;
    for index in 0..doc.elements() {
        let case = doc.element(index);
        let view = Node::Junit(View::Text(case.name, case.tag.start, case.tag.end));
        eval.visit(line, view)?;
        if case.namespace != 0 || case.name != "testcase" {
            continue;
        }
        let suite = case
            .parent
            .map(|i| doc.element(i))
            .filter(|e| e.namespace == 0 && e.name == "testsuite")
            .ok_or_else(|| {
                fault(
                    "mapping_junit_parent",
                    line,
                    Some(case.tag.start),
                    "place each testcase directly inside its testsuite",
                )
            })?;
        let mut add = |outcome, implicit| {
            if rows.len() >= max_rows {
                return Err(limit(line, Some(case.span.start), MapLimit::Rows));
            }
            rows.push(Case {
                suite,
                element: case,
                outcome,
                implicit,
                doc,
            });
            Ok(())
        };
        let mut explicit = false;
        let mut unknown_child = None;
        for child in &case.children {
            eval.visit(line, view)?;
            let Child::Element(i) = child else { continue };
            let child = doc.element(*i);
            match (child.namespace, child.name) {
                (0, "failure" | "error" | "skipped") => {
                    add(Some(child), None)?;
                    explicit = true;
                }
                (0, "system-out" | "system-err" | "properties") => (),
                (_, name) => {
                    unknown_child.get_or_insert(child.tag.start);
                    if let Some(count) = ignored.get_mut(name) {
                        *count += 1;
                    } else {
                        eval.charge(64 + name.len(), line, Some(child.tag.start))?;
                        ignored.insert(name.to_owned(), 1);
                    }
                }
            }
        }
        if !explicit {
            let implicit = if implicit_pass {
                let mut ambiguous = unknown_child;
                for attr in &case.attributes {
                    eval.visit(line, view)?;
                    if match attr.name {
                        "status" => attr.value != "run",
                        "result" => attr.value != "completed",
                        "disabled" | "skipped" => !matches!(attr.value.as_ref(), "false" | "0"),
                        "executed" | "enabled" => !matches!(attr.value.as_ref(), "true" | "1"),
                        _ => false,
                    } {
                        ambiguous = Some(attr.span.start);
                        break;
                    }
                }
                Some(ambiguous.map_or(Implicit::Passed, Implicit::AmbiguousAt))
            } else {
                None
            };
            add(None, implicit)?;
        }
    }
    Ok(rows)
}
impl Eval<'_> {
    pub(super) fn junit_row(
        &mut self,
        mut row: Row,
        node: Node<'_>,
        line_base: Option<(usize, usize)>,
    ) -> Result<Row> {
        if let Node::Junit(view) = node {
            if let View::Case(case) = view {
                row.implicit = case.implicit;
            }
            if let Some(site) = self.junit_site(node, line_base)? {
                row.locations.push(site);
            } else {
                row.non_file_locations = 1;
            }
        }
        Ok(row)
    }

    fn junit_site(
        &mut self,
        node: Node<'_>,
        line_base: Option<(usize, usize)>,
    ) -> Result<Option<Fields>> {
        let Some((base, line)) = line_base else {
            return Ok(None);
        };
        let attr = |key| node.key(key, || self.visit(line, node));
        let file = attr("file")?;
        let row = attr("line")?;
        let number = if let Some(Node::Junit(View::Text(raw, start, end))) = row {
            let n = raw
                .bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| raw.parse::<usize>().ok())
                .flatten()
                .and_then(|n| n.checked_sub(base))
                .ok_or_else(|| {
                    fault(
                        "mapping_line_column",
                        line,
                        Some(start),
                        "supply a decimal line number in the mapping's line base",
                    )
                })?;
            Some((n, start..end))
        } else {
            None
        };
        let Some(Node::Junit(View::Text(file, start, end))) = file else {
            return Ok(None);
        };
        let bytes = self.bind(file, line, Some(start))?;
        let (basis, range, span) = if let Some((index, span)) = number {
            let lines = self.index(file, bytes, line, Some(span.start))?;
            (
                "lines",
                lines.junit_range(index, file, line, span.start)?,
                span,
            )
        } else {
            ("artifact", 0..bytes.len(), start..end)
        };
        self.charge(256 + file.len(), line, Some(start))?;
        Ok(Some(Fields::from([
            ("file".into(), selected(file.into(), start..end)),
            ("basis".into(), selected(basis.into(), span.clone())),
            (
                "byte_start".into(),
                selected(range.start.into(), span.clone()),
            ),
            ("byte_end".into(), selected(range.end.into(), span)),
        ])))
    }
}
