// SPDX-License-Identifier: Apache-2.0
//! CTest dashboard test results and Cppcheck XML v2 diagnostics.
use super::{Coordinates, Mapper, Text, fault, selected};
use crate::xml::{Child, Document, Element, Grammar};
use regen_core::{MapLimit, Result, contracts::Limits};
use std::collections::{BTreeMap, BTreeSet};

fn children<'a>(
    doc: &'a Document<'a>,
    el: &'a Element<'a>,
) -> impl Iterator<Item = &'a Element<'a>> {
    el.children.iter().filter_map(move |child| match child {
        Child::Element(index) => Some(doc.element(*index)),
        Child::Text(_) => None,
    })
}

fn one<'a>(
    doc: &'a Document<'a>,
    el: &'a Element<'a>,
    name: &str,
) -> Result<Option<&'a Element<'a>>> {
    let mut matching = children(doc, el).filter(|child| child.local == name);
    let first = matching.next();
    if first.is_some_and(|child| child.namespace != 0) || matching.next().is_some() {
        return Err(fault(
            "mapping_cardinality",
            1,
            Some(el.span.start),
            &format!("supply one unqualified {name} element"),
        ));
    }
    Ok(first)
}

fn required<'a>(doc: &'a Document<'a>, el: &'a Element<'a>, name: &str) -> Result<&'a Element<'a>> {
    one(doc, el, name)?.ok_or_else(|| {
        fault(
            "mapping_missing_member",
            1,
            Some(el.span.start),
            &format!("supply a {name} element"),
        )
    })
}

fn check_list(doc: &Document<'_>, el: &Element<'_>) -> Result<()> {
    for child in &el.children {
        if let Child::Text(index) = child
            && !doc.text(*index).value.trim().is_empty()
        {
            return Err(fault(
                "mapping_type",
                1,
                Some(doc.text(*index).span.start),
                "supply XML elements in the report list",
            ));
        }
    }
    Ok(())
}

fn content<'a>(doc: &'a Document<'a>, el: &Element<'_>) -> Result<Text<'a>> {
    if let [Child::Text(index)] = el.children.as_slice() {
        let text = doc.text(*index);
        if !text.value.trim().is_empty() {
            return Ok(Text {
                value: &text.value,
                bytes: text.span.clone(),
            });
        }
    }
    Err(fault(
        "mapping_type",
        1,
        Some(el.span.start),
        "supply a nonempty test name as text",
    ))
}

fn attr<'a>(el: &'a Element<'_>, name: &str) -> Option<Text<'a>> {
    el.attributes.iter().find(|a| a.name == name).map(|a| Text {
        value: &a.value,
        bytes: a.span.clone(),
    })
}

fn field<'a>(el: &'a Element<'_>, name: &str) -> Result<Text<'a>> {
    attr(el, name).ok_or_else(|| {
        fault(
            "mapping_missing_member",
            1,
            Some(el.span.start),
            &format!("supply the {name} attribute"),
        )
    })
}

pub(in crate::report_map) fn ctest(map: &mut Mapper<'_>, raw: &[u8]) -> Result<()> {
    let doc = Document::with_grammar(raw, &Limits::bounded(), map.eval.cancel, Grammar::Xml)?;
    let root = doc.element(doc.root());
    if root.name != "Site" || root.namespace != 0 {
        return Err(fault(
            "ctest_root",
            1,
            Some(root.span.start),
            "supply CTest Test.xml with a Site root",
        ));
    }
    let testing = required(&doc, root, "Testing")?;
    check_list(&doc, testing)?;
    map.report.dialect = "junit".into();
    let mut declared = BTreeMap::new();
    if let Some(list) = one(&doc, testing, "TestList")? {
        check_list(&doc, list)?;
        for item in children(&doc, list) {
            map.spend(1, item.span.start)?;
            if declared.len() >= map.eval.limits.rows {
                return Err(super::limit(1, Some(item.span.start), MapLimit::Rows));
            }
            if item.name != "Test" || item.namespace != 0 {
                return Err(fault(
                    "ctest_list",
                    1,
                    Some(item.span.start),
                    "list tests as Test elements",
                ));
            }
            let name = content(&doc, item)?;
            let key = name.value.strip_prefix("./").unwrap_or(name.value);
            if declared.insert(key, name).is_some() {
                return Err(fault(
                    "ctest_list",
                    1,
                    Some(item.span.start),
                    "list each CTest test once",
                ));
            }
        }
    }
    let mut seen = BTreeSet::new();
    let mut completed = Vec::new();
    let mut omissions = Vec::new();
    for test in children(&doc, testing).filter(|el| el.local == "Test") {
        let mut row = map.row(test.span.clone())?;
        let name = content(&doc, required(&doc, test, "Name")?)?;
        let full = one(&doc, test, "FullName")?
            .map(|el| content(&doc, el))
            .transpose()?;
        let id = full.as_ref().unwrap_or(&name);
        if test.namespace != 0 || !seen.insert(id.value) {
            return Err(fault(
                "ctest_test",
                1,
                Some(test.span.start),
                "supply a unique unqualified CTest result",
            ));
        }
        let status = field(test, "Status")?;
        let outcome = match status.value {
            "passed" => "passed",
            "failed" => "failed",
            "notrun" | "skipped" => "skipped",
            _ => {
                return Err(fault(
                    "ctest_status",
                    1,
                    Some(status.bytes.start),
                    "use passed, failed, notrun or skipped for Test Status",
                ));
            }
        };
        if declared
            .remove(id.value.strip_prefix("./").unwrap_or(id.value))
            .is_none()
        {
            declared.remove(name.value);
        }
        if outcome == "skipped" {
            omissions.push(map.field(id)?);
        } else {
            completed.push(map.field(id)?);
        }
        row.fields.insert("case".into(), map.field(&name)?);
        row.fields
            .insert("ctest_status".into(), map.field(&status)?);
        row.fields.insert("outcome".into(), status.select(outcome));
        if let Some(full) = &full {
            row.fields.insert("full_name".into(), map.field(full)?);
        }
        row.non_file_locations = 1;
        map.report.rows.push(row);
    }
    for name in declared.into_values() {
        map.spend(1, name.bytes.start)?;
        if omissions.len() >= map.eval.limits.rows {
            return Err(super::limit(1, Some(name.bytes.start), MapLimit::Rows));
        }
        map.eval.charge(32, 1, Some(name.bytes.start))?;
        omissions.push(map.field(&name)?);
    }
    let complete = !completed.is_empty() && omissions.is_empty();
    map.report.completion = Some(selected(complete.into(), testing.span.clone()));
    map.report.completed_subjects = Some(completed);
    map.report.omissions = Some(omissions);
    Ok(())
}

pub(in crate::report_map) fn cppcheck(map: &mut Mapper<'_>, raw: &[u8]) -> Result<()> {
    let doc = Document::with_grammar(raw, &Limits::bounded(), map.eval.cancel, Grammar::Xml)?;
    let root = doc.element(doc.root());
    if root.name != "results" || root.namespace != 0 || field(root, "version")?.value != "2" {
        return Err(fault(
            "cppcheck_version",
            1,
            Some(root.span.start),
            "supply Cppcheck results with version=\"2\"",
        ));
    }
    let errors = required(&doc, root, "errors")?;
    check_list(&doc, errors)?;
    if children(&doc, root).any(|el| el.local == "error") {
        return Err(fault(
            "cppcheck_error",
            1,
            Some(root.span.start),
            "place each error directly under errors",
        ));
    }
    for error in children(&doc, errors) {
        if error.name != "error" || error.namespace != 0 {
            return Err(fault(
                "cppcheck_error",
                1,
                Some(error.span.start),
                "place each error directly under errors",
            ));
        }
        let severity = field(error, "severity")?;
        let value = match severity.value {
            "error" | "internal" => "error",
            "warning" | "style" | "performance" | "portability" => "warning",
            "information" | "debug" => "note",
            _ => {
                return Err(fault(
                    "cppcheck_severity",
                    1,
                    Some(severity.bytes.start),
                    "supply a Cppcheck v2 severity",
                ));
            }
        };
        let level = Text {
            value,
            bytes: severity.bytes.clone(),
        };
        let mut row = map.diagnostic(
            error.span.clone(),
            &field(error, "id")?,
            &field(error, "msg")?,
            &level,
        )?;
        row.fields.insert("severity".into(), map.field(&severity)?);
        for loc in children(&doc, error) {
            match (loc.namespace, loc.name) {
                (0, "location") => {
                    let pos = Coordinates {
                        line: attr(loc, "line"),
                        column: attr(loc, "column"),
                        offset: None,
                        sha256: attr(loc, "sha256"),
                        byte_columns: false,
                    };
                    map.location(&mut row, loc.span.clone(), &field(loc, "file")?, &pos)?;
                }
                (0, "symbol") => (),
                _ => {
                    return Err(fault(
                        "cppcheck_location",
                        1,
                        Some(loc.span.start),
                        "use location or symbol under error",
                    ));
                }
            }
        }
        row.non_file_locations = usize::from(row.locations.is_empty());
        map.report.rows.push(row);
    }
    Ok(())
}
