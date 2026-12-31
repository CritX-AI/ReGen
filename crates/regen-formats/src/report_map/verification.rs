// SPDX-License-Identifier: Apache-2.0
//! Map verification reports without running tools or resolving producer paths.
use super::{
    Eval, Fields, MapLimits, Node, Report, Row, Selected, fault, industrial::check_size, limit,
    lines::Newlines, region::selected,
};
use regen_core::{Cancellation, MapLimit, Result, contracts::DiagnosticPhase};
use serde_json::{Value, json};
use std::{collections::BTreeMap, ops::Range};

mod measurements;
mod model;
mod tidy;
pub(super) use measurements::{instrumentation, telemetry};
pub(super) use model::{cbmc, kani};
pub(super) use tidy::clang_tidy;
#[cfg(feature = "xml")]
mod xml;
#[cfg(feature = "xml")]
pub(super) use xml::{cppcheck, ctest};

pub(super) struct Mapper<'a> {
    eval: Eval<'a>,
    report: Report,
    sites_left: usize,
}

pub(super) fn map(
    raw: &[u8],
    sources: &BTreeMap<String, Vec<u8>>,
    limits: &MapLimits,
    cancel: &dyn Cancellation,
    read: fn(&mut Mapper<'_>, &[u8]) -> Result<()>,
) -> Result<Report> {
    crate::source::check_cancel(cancel)?;
    check_size(raw, limits)?;
    let mut remaining = limits.report_bytes;
    for source in sources.values() {
        crate::source::check_cancel(cancel)?;
        remaining = remaining.checked_sub(source.len()).ok_or_else(|| {
            limit(1, None, MapLimit::ReportBytes).in_phase(DiagnosticPhase::Input)
        })?;
    }
    let mut mapper = Mapper {
        eval: Eval::new(limits, sources, cancel),
        report: Report::empty("sarif@2.1.0".into(), *limits),
        sites_left: limits.rows,
    };
    mapper
        .spend(raw.len(), 0)
        .and_then(|()| read(&mut mapper, raw))
        .map_err(|mut e| {
            if e.mapping_line.is_none() {
                let at = e.offset.and_then(|n| usize::try_from(n).ok());
                e = super::context(e, 1, at);
            }
            e.in_phase(DiagnosticPhase::Input)
        })?;
    mapper.report.sources = mapper.eval.used.into_values().collect();
    Ok(mapper.report)
}

/// A decoded scalar and its extent in the original report.
#[derive(Clone)]
struct Text<'a> {
    value: &'a str,
    bytes: Range<usize>,
}
impl<'a> Text<'a> {
    fn string(node: Node<'a>) -> Result<Self> {
        let value: &str = match node {
            Node::Json(
                crate::json::Node {
                    kind: crate::json::Kind::String(s),
                    ..
                },
                _,
            )
            | Node::Yaml(
                _,
                crate::yaml::Node {
                    kind: crate::yaml::Kind::String(s),
                    ..
                },
            ) => s,
            _ => return Err(fault("mapping_type", 1, node.start(), "supply a string")),
        };
        Ok(Self {
            value,
            bytes: node.selected_span(1)?,
        })
    }

    fn coordinate(node: Node<'a>) -> Result<Self> {
        let value: &str = match node {
            Node::Json(
                crate::json::Node {
                    kind: crate::json::Kind::Number(s),
                    ..
                },
                _,
            ) => s,
            Node::Yaml(
                _,
                crate::yaml::Node {
                    kind: crate::yaml::Kind::Number { value, .. },
                    ..
                },
            ) => value,
            _ => return Self::string(node),
        };
        Ok(Self {
            value,
            bytes: node.selected_span(1)?,
        })
    }

    fn capture(capture: regex::Match<'a>, base: usize) -> Result<Self> {
        let large = || limit(1, Some(base), MapLimit::ReportBytes);
        let start = base.checked_add(capture.start()).ok_or_else(large)?;
        let end = base.checked_add(capture.end()).ok_or_else(large)?;
        Ok(Self {
            value: capture.as_str(),
            bytes: start..end,
        })
    }

    fn decimal(&self, minimum: usize) -> Result<usize> {
        self.value
            .bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| self.value.parse().ok())
            .flatten()
            .filter(|n| *n >= minimum)
            .ok_or_else(|| {
                fault(
                    "mapping_line_column",
                    1,
                    Some(self.bytes.start),
                    "use one-based decimal lines and columns or a zero-based byte offset",
                )
            })
    }
    fn select(&self, value: impl Into<Value>) -> Selected {
        selected(value.into(), self.bytes.clone())
    }
}

#[derive(Default)]
struct Coordinates<'a> {
    line: Option<Text<'a>>,
    column: Option<Text<'a>>,
    offset: Option<Text<'a>>,
    sha256: Option<Text<'a>>,
    byte_columns: bool,
}

impl Mapper<'_> {
    /// Alternate producer spellings for one field must agree on a single source.
    fn find<'a>(&self, object: Node<'a>, names: &[&str]) -> Result<Option<Node<'a>>> {
        if !object.object() {
            return Err(fault(
                "mapping_type",
                1,
                object.start(),
                "supply a report object",
            ));
        }
        let mut found = None;
        for name in names {
            if let Some(value) = object.key(name, || self.eval.visit(1, object))? {
                if found.is_some() {
                    return Err(fault(
                        "mapping_cardinality",
                        1,
                        value.start(),
                        &format!("select one spelling of {}", names.join(" or ")),
                    ));
                }
                found = Some(value);
            }
        }
        Ok(found)
    }

    fn need<'a>(&self, object: Node<'a>, names: &[&str]) -> Result<Node<'a>> {
        self.find(object, names)?.ok_or_else(|| {
            fault(
                "mapping_missing_member",
                1,
                object.start(),
                &format!("supply {}", names.join(" or ")),
            )
        })
    }

    fn spend(&self, amount: usize, at: usize) -> Result<()> {
        crate::source::check_cancel(self.eval.cancel)?;
        self.eval.work.set(
            self.eval
                .work
                .get()
                .checked_sub(amount)
                .ok_or_else(|| limit(1, Some(at), MapLimit::Work))?,
        );
        Ok(())
    }

    fn row(&mut self, bytes: Range<usize>) -> Result<Row> {
        self.spend(1, bytes.start)?;
        if self.report.rows.len() >= self.eval.limits.rows {
            return Err(limit(1, Some(bytes.start), MapLimit::Rows));
        }
        self.eval.charge(64, 1, Some(bytes.start))?;
        Ok(Row {
            sarif: self.report.dialect == "sarif@2.1.0",
            #[cfg(feature = "xml")]
            implicit: None,
            run_index: None,
            non_file_locations: 0,
            bytes,
            fields: Fields::new(),
            locations: Vec::new(),
        })
    }

    fn field(&mut self, text: &Text<'_>) -> Result<Selected> {
        self.spend(text.value.len(), text.bytes.start)?;
        if text.value.trim().is_empty() {
            return Err(fault(
                "mapping_type",
                1,
                Some(text.bytes.start),
                "supply a nonempty report field",
            ));
        }
        self.eval
            .charge(text.value.len(), 1, Some(text.bytes.start))?;
        Ok(text.select(text.value))
    }

    fn diagnostic(
        &mut self,
        bytes: Range<usize>,
        rule: &Text<'_>,
        message: &Text<'_>,
        level: &Text<'_>,
    ) -> Result<Row> {
        let mut row = self.row(bytes)?;
        row.fields.insert("rule".into(), self.field(rule)?);
        row.fields.insert("text".into(), self.field(message)?);
        row.fields.insert("level".into(), self.field(level)?);
        Ok(row)
    }

    fn coordinates(
        &self,
        site: &mut Fields,
        span: Range<usize>,
        pos: &Coordinates<'_>,
    ) -> Result<Selected> {
        let mut region = selected(json!({}), span.clone());
        if pos.column.is_some() && pos.line.is_none() {
            return Err(fault(
                "mapping_line_column",
                1,
                Some(span.start),
                "supply the line for this column",
            ));
        }
        for (field, key, token) in [
            ("line", "startLine", &pos.line),
            ("column", "startColumn", &pos.column),
            ("byte_offset", "byteOffset", &pos.offset),
        ] {
            if let Some(token) = token {
                self.spend(token.value.len(), token.bytes.start)?;
                let n = token.decimal(usize::from(key != "byteOffset"))?;
                site.insert(field.into(), token.select(n));
                region.value[key] = json!(n);
                region
                    .member_bytes
                    .insert(format!("/{key}"), token.bytes.clone());
                // A diagnostic column identifies a point, not the rest of the line.
                if key == "startColumn" {
                    region.value["endColumn"] = json!(n);
                    region
                        .member_bytes
                        .insert("/endColumn".into(), token.bytes.clone());
                }
            }
        }
        Ok(region)
    }

    fn location(
        &mut self,
        row: &mut Row,
        span: Range<usize>,
        file: &Text<'_>,
        pos: &Coordinates<'_>,
    ) -> Result<()> {
        let at = Some(span.start);
        self.spend(1, span.start)?;
        self.sites_left = self
            .sites_left
            .checked_sub(1)
            .ok_or_else(|| limit(1, at, MapLimit::Rows))?;
        self.eval.charge(64, 1, at)?;
        let mut site = Fields::from([("file".into(), self.field(file)?)]);
        let region = self.coordinates(&mut site, span.clone(), pos)?;
        let has_position = pos.line.is_some() || pos.offset.is_some();
        let path = file.value;
        if let Some(hash) = &pos.sha256 {
            let digest = hash.value.strip_prefix("sha256:").unwrap_or(hash.value);
            if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(fault(
                    "mapping_source_mismatch",
                    1,
                    Some(hash.bytes.start),
                    "supply a hexadecimal SHA-256 digest",
                ));
            }
            site.insert("sha256".into(), self.field(hash)?);
        }
        if self.eval.sources.contains_key(path) {
            let source = self.eval.bind(path, 1, at)?;
            if let Some(hash) = &pos.sha256 {
                let digest = hash.value.strip_prefix("sha256:").unwrap_or(hash.value);
                if !self
                    .eval
                    .used
                    .get(path)
                    .is_some_and(|s| s.sha256.eq_ignore_ascii_case(digest))
                {
                    return Err(fault(
                        "mapping_source_mismatch",
                        1,
                        Some(hash.bytes.start),
                        "bind the revision matching the reported SHA-256",
                    ));
                }
            }
            let (basis, range) = if has_position {
                self.eval.resolve(
                    path,
                    source,
                    (
                        Some(if pos.byte_columns {
                            "utf8CodeUnits"
                        } else {
                            "unicodeCodePoints"
                        }),
                        Newlines::Default,
                    ),
                    &region,
                    1,
                )?
            } else {
                ("artifact", 0..source.len())
            };
            site.insert("basis".into(), selected(basis.into(), span.clone()));
            site.insert(
                "byte_start".into(),
                selected(range.start.into(), span.clone()),
            );
            site.insert("byte_end".into(), selected(range.end.into(), span.clone()));
        } else {
            site.insert("basis".into(), selected("reported".into(), span));
        }
        if has_position {
            site.insert("reported_region".into(), region);
        }
        row.locations.push(site);
        Ok(())
    }
}
