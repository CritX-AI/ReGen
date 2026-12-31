// SPDX-License-Identifier: Apache-2.0
//! SARIF 2.1.0 §§3.24, 3.29–3.30: bind an artifact before interpreting coordinates.
use super::{
    Eval, Fields, Node, Path, Selected, Step, fault, limit,
    lines::{Lines, Newlines},
};
use regen_core::{MapLimit, Result};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, btree_map::Entry},
    ops::Range,
};

#[derive(Debug, Serialize)]
pub struct Source {
    pub uri: String,
    pub sha256: String,
    pub length: usize,
}
pub(super) fn selected(value: Value, bytes: Range<usize>) -> Selected {
    Selected {
        value,
        bytes,
        member_bytes: BTreeMap::new(),
    }
}
impl<'a> Eval<'a> {
    fn optional<'n>(&self, node: Node<'n>, key: &str, line: usize) -> Result<Option<Node<'n>>> {
        node.key(key, || self.visit(line, node))
    }
    fn member<'n>(&self, node: Node<'n>, key: &str, line: usize) -> Result<Node<'n>> {
        self.optional(node, key, line)?.ok_or_else(|| {
            fault(
                "mapping_missing_member",
                line,
                node.start(),
                &format!("supply member {key}"),
            )
        })
    }
    fn string(&self, node: Node<'_>, line: usize) -> Result<String> {
        match node.scalar(self.limits, self.cancel)? {
            Some(Value::String(s)) => Ok(s),
            _ => Err(fault("mapping_type", line, node.start(), "supply a string")),
        }
    }
    pub(super) fn sarif_runs<'n>(&self, root: Node<'n>, line: usize) -> Result<Vec<Node<'n>>> {
        let version = self.member(root, "version", line)?;
        if !matches!(version, Node::Json(n, _) if matches!(&n.kind, crate::json::Kind::String(s) if s == "2.1.0"))
        {
            return Err(fault(
                "mapping_version",
                line,
                version.start(),
                "use a SARIF 2.1.0 report",
            ));
        }
        self.select(
            &Path {
                line,
                steps: vec![Step::Key("runs".into()), Step::Each],
            },
            root,
            false,
            false,
        )
    }
    /// SARIF 2.1.0 §3.20.14: detect aborted analyzer runs (`executionSuccessful: false`)
    /// so an incomplete/failed invocation cannot masquerade as a clean zero-finding report.
    pub(super) fn check_invocations(
        &mut self,
        run: Node<'_>,
        run_index: usize,
        line: usize,
        report: &mut super::Report,
    ) -> Result<()> {
        let invocations = self.select(
            &Path {
                line,
                steps: vec![Step::Key("invocations".into()), Step::Each],
            },
            run,
            false,
            true,
        )?;
        for (inv_index, inv) in invocations.into_iter().enumerate() {
            let Some(exec) = self.optional(inv, "executionSuccessful", line)? else {
                continue;
            };
            let span = inv.selected_span(line)?;
            let exec_span = exec.selected_span(line)?;
            let Some(Value::Bool(ok)) = exec.scalar(self.limits, self.cancel)? else {
                return Err(fault(
                    "mapping_type",
                    line,
                    exec.start(),
                    "SARIF invocations[].executionSuccessful must be a boolean",
                ));
            };
            if !ok {
                self.charge(256, line, inv.start())?;
                report.failed_invocations.push(serde_json::json!({
                    "run_index": run_index,
                    "invocation_index": inv_index,
                    "executionSuccessful": false,
                    "bytes": { "start": span.start, "end": span.end },
                }));
                let mut fields = Fields::new();
                fields.insert(
                    "rule".into(),
                    selected(Value::from("sarif.invocation.failed"), exec_span.clone()),
                );
                fields.insert(
                    "kind".into(),
                    selected(Value::from("open"), exec_span.clone()),
                );
                fields.insert(
                    "level".into(),
                    selected(Value::from("error"), exec_span.clone()),
                );
                fields.insert(
                    "text".into(),
                    selected(
                        Value::from(format!(
                            "SARIF run {run_index} invocation {inv_index} reported executionSuccessful: false"
                        )),
                        exec_span,
                    ),
                );
                report.rows.push(super::Row {
                    sarif: true,
                    #[cfg(feature = "xml")]
                    implicit: None,
                    run_index: Some(run_index),
                    non_file_locations: 1,
                    bytes: span,
                    fields,
                    locations: Vec::new(),
                });
            }
        }
        Ok(())
    }
    pub(super) fn newlines(&self, run: Node<'_>, line: usize) -> Result<Newlines> {
        let Some(node) = self.optional(run, "newlineSequences", line)? else {
            return Ok(Newlines::Default);
        };
        let unsupported = Newlines::Unsupported(node.selected_span(line)?.start);
        let (mut crlf, mut lf) = (false, false);
        for i in 0..node.len().unwrap_or(0) {
            self.visit(line, node)?;
            match node.at(i) {
                Some(Node::Json(n, _)) => match &n.kind {
                    crate::json::Kind::String(s) if s == "\r\n" => crlf = true,
                    crate::json::Kind::String(s) if s == "\n" => lf = true,
                    _ => return Ok(unsupported),
                },
                _ => return Ok(unsupported),
            }
        }
        Ok(if crlf && lf {
            Newlines::Stated
        } else {
            unsupported
        })
    }
    fn base(&mut self, file: &str, artifact: Node<'_>, line: usize) -> Result<Option<Selected>> {
        let base = self.optional(artifact, "uriBaseId", line)?;
        let name = base.map(|n| self.string(n, line)).transpose()?;
        if let Some(previous) = self.bases.get(file) {
            if previous != &name {
                return Err(fault(
                    "mapping_artifact_uri",
                    line,
                    base.unwrap_or(artifact).start(),
                    "the same URI has different uriBaseId values; give the artifacts distinct URIs",
                ));
            }
        } else {
            self.bases.insert(file.to_owned(), name.clone());
        }
        base.zip(name)
            .map(|(n, s)| Ok(selected(s.into(), n.selected_span(line)?)))
            .transpose()
    }
    pub(super) fn check_artifacts(&mut self, run: Node<'_>, line: usize) -> Result<()> {
        let artifacts = self.select(
            &Path {
                line,
                steps: vec![Step::Key("artifacts".into()), Step::Each],
            },
            run,
            false,
            true,
        )?;
        for artifact in artifacts {
            let Some(loc) = self.optional(artifact, "location", line)? else {
                continue;
            };
            let Some(uri) = self.optional(loc, "uri", line)? else {
                continue;
            };
            let file = self.string(uri, line)?;
            if !self.used.contains_key(&file) {
                continue;
            }
            self.base(&file, loc, line)?;
            // SARIF 2.1.0 §3.24.11: algorithm names compare case-insensitively.
            if let Some(Node::Json(hashes, base)) = self.optional(artifact, "hashes", line)?
                && let crate::json::Kind::Object(entries) = &hashes.kind
                && let Some(source) = self.used.get(&file)
            {
                for entry in entries {
                    let hash = Node::Json(&entry.value, base);
                    self.visit(line, hash)?;
                    if entry.key.eq_ignore_ascii_case("sha-256")
                        && !self
                            .string(hash, line)?
                            .eq_ignore_ascii_case(&source.sha256)
                    {
                        return Err(fault(
                            "mapping_source_mismatch",
                            line,
                            hash.start(),
                            "bind the revision matching the reported SHA-256",
                        ));
                    }
                }
            }
        }
        Ok(())
    }
    pub(super) fn region(
        &mut self,
        loc: Node<'_>,
        path: &Path,
        unit: Option<&str>,
        newlines: Newlines,
    ) -> Result<Option<Fields>> {
        let line = path.line;
        let physical = self.select(path, loc, false, true)?;
        if physical.is_empty() && self.optional(loc, "physicalLocation", line)?.is_none() {
            return Ok(None);
        }
        let [physical] = physical.as_slice() else {
            return Err(fault(
                "mapping_cardinality",
                line,
                loc.start(),
                "select one physical location",
            ));
        };
        let Some(artifact) = self.optional(*physical, "artifactLocation", line)? else {
            if self.optional(*physical, "address", line)?.is_some() {
                return Ok(None);
            }
            return Err(fault(
                "mapping_missing_member",
                line,
                physical.start(),
                "supply artifactLocation or address",
            ));
        };
        let uri = self.optional(artifact, "uri", line)?.ok_or_else(|| {
            fault(
                "mapping_artifact_uri",
                line,
                artifact.start(),
                "supply the direct artifact URI; an index alone cannot be bound",
            )
        })?;
        let file = self.string(uri, line)?;
        let source = self.bind(&file, line, uri.start())?;
        let mut fields = Fields::new();
        if let Some(base) = self.base(&file, artifact, line)? {
            fields.insert("uriBaseId".into(), base);
        }
        let (basis, range, span) = if let Some(region) = self.optional(*physical, "region", line)? {
            let coordinates = self.coordinates(region, line)?;
            let (basis, range) =
                self.resolve(&file, source, (unit, newlines), &coordinates, line)?;
            if let Some(snippet) = self.optional(region, "snippet", line)?
                && let Some(text) = self.optional(snippet, "text", line)?
                && Some(self.string(text, line)?.as_bytes()) != source.get(range.clone())
            {
                return Err(fault(
                    "mapping_source_mismatch",
                    line,
                    text.start(),
                    "bind the revision whose selected bytes match snippet.text",
                ));
            }
            let span = coordinates.bytes.clone();
            fields.insert("reported_region".into(), coordinates);
            (basis, range, span)
        } else {
            ("artifact", 0..source.len(), loc.selected_span(line)?)
        };
        self.charge(256 + file.len(), line, uri.start())?;
        fields.insert(
            "file".into(),
            selected(file.into(), uri.selected_span(line)?),
        );
        fields.insert("basis".into(), selected(basis.into(), span.clone()));
        fields.insert(
            "byte_start".into(),
            selected(range.start.into(), span.clone()),
        );
        fields.insert("byte_end".into(), selected(range.end.into(), span));
        Ok(Some(fields))
    }
    pub(super) fn bind(&mut self, file: &str, line: usize, at: Option<usize>) -> Result<&'a [u8]> {
        let source = self.sources.get(file).ok_or_else(|| {
            fault(
                "mapping_source_missing",
                line,
                at,
                &format!("supply the source bytes for {file}"),
            )
        })?;
        if !self.used.contains_key(file) {
            self.work.set(
                self.work
                    .get()
                    .checked_sub(source.len())
                    .ok_or_else(|| limit(line, at, MapLimit::Work))?,
            );
            self.used.insert(
                file.to_owned(),
                Source {
                    uri: file.to_owned(),
                    length: source.len(),
                    sha256: regen_core::sha256(source),
                },
            );
        }
        Ok(source)
    }
    fn coordinates(&self, region: Node<'_>, line: usize) -> Result<Selected> {
        let mut coords = serde_json::Map::new();
        let mut spans = BTreeMap::new();
        for key in [
            "byteOffset",
            "byteLength",
            "startLine",
            "startColumn",
            "endLine",
            "endColumn",
            "charOffset",
            "charLength",
        ] {
            if let Some(n) = self.optional(region, key, line)? {
                let number = n
                    .scalar(self.limits, self.cancel)?
                    .filter(|v| {
                        v.as_u64().and_then(|u| usize::try_from(u).ok()).is_some()
                            || (matches!(key, "byteOffset" | "charOffset")
                                && v.as_i64() == Some(-1))
                    })
                    .ok_or_else(|| {
                        fault(
                            "mapping_byte_range",
                            line,
                            n.start(),
                            &format!("{key} needs a non-negative integer within range"),
                        )
                    })?;
                coords.insert(key.into(), number);
                spans.insert(format!("/{key}"), n.selected_span(line)?);
            }
        }
        Ok(Selected {
            value: Value::Object(coords),
            bytes: region.selected_span(line)?,
            member_bytes: spans,
        })
    }
    pub(super) fn index(
        &mut self,
        file: &str,
        source: &'a [u8],
        line: usize,
        at: Option<usize>,
    ) -> Result<&Lines<'a>> {
        Ok(match self.lines.entry(file.to_owned()) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => entry.insert(Lines::new(source, line, at)?),
        })
    }
    pub(super) fn resolve(
        &mut self,
        file: &str,
        source: &'a [u8],
        policy: (Option<&str>, Newlines),
        coords: &Selected,
        line: usize,
    ) -> Result<(&'static str, Range<usize>)> {
        let (unit, newlines) = policy;
        let number = |key: &str| {
            coords
                .value
                .get(key)
                .and_then(Value::as_u64)
                .and_then(|u| usize::try_from(u).ok())
        };
        let at = Some(coords.bytes.start);
        let invalid = |msg| fault("mapping_byte_range", line, at, msg);
        let byte_range = match (number("byteOffset"), number("byteLength")) {
            (Some(start), length) => Some(
                start
                    ..start
                        .checked_add(length.unwrap_or(0))
                        .filter(|&end| end <= source.len())
                        .ok_or_else(|| {
                            invalid("supply an offset and length within the artifact")
                        })?,
            ),
            (None, None) => None,
            _ => return Err(invalid("supply byteOffset for a byte length")),
        };
        let line_range = if let Some(row) = number("startLine") {
            if let Newlines::Unsupported(pos) = newlines {
                return Err(fault(
                    "mapping_line_column",
                    line,
                    Some(pos),
                    "line coordinates support only newlineSequences containing CRLF and LF; supply byte coordinates",
                ));
            }
            let remaining = self.work.clone();
            let lines = self.index(file, source, line, at)?;
            let position =
                |row, col, end| lines.position(row, col, end, policy, &remaining, (line, at));
            let start = position(row, number("startColumn"), false)?;
            let end = position(number("endLine").unwrap_or(row), number("endColumn"), true)?;
            self.work.set(remaining.get());
            if start > end {
                return Err(invalid("the region ends before it starts"));
            }
            Some(start..end)
        } else {
            None
        };
        let (basis, range) = match (byte_range, line_range) {
            (Some(b), Some(l)) if b != l => {
                return Err(invalid(
                    "byte and line coordinates describe different ranges; supply matching coordinates",
                ));
            }
            (Some(b), _) => ("bytes", b),
            (_, Some(l)) => ("lines", l),
            _ if number("charOffset").is_some() => {
                return Err(fault(
                    "mapping_character_offset",
                    line,
                    at,
                    "supply line coordinates or a byte range; a character offset alone is not mapped",
                ));
            }
            _ => {
                return Err(fault(
                    "mapping_missing_member",
                    line,
                    at,
                    "supply startLine or byteOffset",
                ));
            }
        };
        if let Some(offset) = number("charOffset") {
            self.work.set(
                self.work
                    .get()
                    .checked_sub(range.end)
                    .ok_or_else(|| limit(line, at, MapLimit::Work))?,
            );
            if !self.index(file, source, line, at)?.matches_characters(
                &range,
                offset,
                number("charLength").unwrap_or(0),
                unit,
            ) {
                return Err(invalid(
                    "character and byte ranges must agree; check charOffset, charLength and the producer's columnKind",
                ));
            }
        }
        Ok((basis, range))
    }
}
