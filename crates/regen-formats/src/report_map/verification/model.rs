// SPDX-License-Identifier: Apache-2.0
//! Keep bounded-model-checking obligations separate from the producer's verdict.
use super::{Coordinates, Mapper, Node, Row, Text, fault, selected};
use regen_core::{Result, contracts::Limits};
use std::ops::Range;

mod terse;

pub(in crate::report_map) fn cbmc(map: &mut Mapper<'_>, raw: &[u8]) -> Result<()> {
    Run::read(map, raw, false)
}

pub(in crate::report_map) fn kani(map: &mut Mapper<'_>, raw: &[u8]) -> Result<()> {
    Run::read(map, raw, true)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Pass,
    Fail,
    Unknown,
}

fn outcome(status: &Text<'_>, kani: bool, cover: bool) -> Result<Outcome> {
    match status.value {
        "SUCCESS" => Ok(Outcome::Pass),
        "FAILURE" | "ERROR" => Ok(Outcome::Fail),
        "UNKNOWN" => Ok(Outcome::Unknown),
        _ if kani => match status.value.to_ascii_uppercase().as_str() {
            "PASSED" | "PASS" | "SUCCESS" | "SUCCESSFUL" => Ok(Outcome::Pass),
            "FAILED" | "FAIL" | "FAILURE" | "ERROR" => Ok(Outcome::Fail),
            "COVERED" | "SATISFIED" | "REACHABLE" if cover => Ok(Outcome::Pass),
            "UNCOVERED" | "UNSATISFIED" | "UNREACHABLE" | "UNSATISFIABLE" if cover => {
                Ok(Outcome::Fail)
            }
            "UNDETERMINED" | "UNKNOWN" | "UNREACHABLE" | "SKIPPED" | "NOT_CHECKED" => {
                Ok(Outcome::Unknown)
            }
            _ => Err(fault(
                "kani_status",
                1,
                Some(status.bytes.start),
                "supply a Kani result, reachability outcome or verification verdict",
            )),
        },
        _ => Err(fault(
            "cbmc_status",
            1,
            Some(status.bytes.start),
            "supply SUCCESS, FAILURE, ERROR or UNKNOWN for the CBMC status",
        )),
    }
}

fn obligation(id: &str, description: &str, kind: &str) -> &'static str {
    if !kind.is_empty() {
        return match kind.to_ascii_lowercase().as_str() {
            "unwinding-assertion" | "unwinding_assertion" | "unwind" | "unwinding" => {
                "unwinding-assertion"
            }
            "cover" => "cover",
            _ => "property",
        };
    }
    let parts = || id.split(['.', ':']);
    if parts().any(|p| matches!(p, "unwinding-assertion" | "unwinding_assertion" | "unwind"))
        || description.starts_with("unwinding assertion")
    {
        "unwinding-assertion"
    } else if parts().any(|p| p == "cover")
        || description.starts_with("cover ")
        || description.starts_with("cover:")
    {
        "cover"
    } else {
        "property"
    }
}

fn entries<'a>(node: Node<'a>) -> Result<impl Iterator<Item = Node<'a>>> {
    if let Node::Json(n, base) = node
        && let crate::json::Kind::Array(items) = &n.kind
    {
        Ok(items.iter().map(move |item| Node::Json(item, base)))
    } else {
        Err(fault(
            "mapping_expected_array",
            1,
            node.start(),
            "supply an array of verification records",
        ))
    }
}

struct Run<'m, 's> {
    map: &'m mut Mapper<'s>,
    kani: bool,
    all_pass: bool,
    saw_results: bool,
    verdict: Option<Range<usize>>,
}

impl<'m, 's> Run<'m, 's> {
    fn read(map: &'m mut Mapper<'s>, raw: &[u8], kani: bool) -> Result<()> {
        let mut run = Self {
            map,
            kani,
            all_pass: true,
            saw_results: false,
            verdict: None,
        };
        if kani
            && !matches!(
                raw.iter().copied().find(|b| !b.is_ascii_whitespace()),
                Some(b'[' | b'{')
            )
        {
            run.terse(raw)?;
        } else {
            let doc = crate::json::Document::parse_with_cancel(
                raw,
                &Limits::bounded(),
                run.map.eval.cancel,
            )?;
            let root = Node::Json(doc.root(), 0);
            if root.object() {
                run.record(root)?;
            } else {
                for event in entries(root)? {
                    run.record(event)?;
                }
            }
        }
        let report = &mut run.map.report;
        if report.rows.is_empty() && run.verdict.is_none() && !run.saw_results {
            return Err(fault(
                "verification_report",
                1,
                Some(0),
                "supply property results or a verification verdict",
            ));
        }
        let complete = run.all_pass
            && run.verdict.is_some()
            && report.rows.iter().any(|row| {
                row.fields
                    .get("obligation")
                    .is_some_and(|field| field.value != "verification")
            });
        report.completion = Some(selected(
            complete.into(),
            run.verdict.unwrap_or(0..raw.len()),
        ));
        Ok(())
    }

    fn result(
        &mut self,
        bytes: Range<usize>,
        rule: &Text<'_>,
        message: &Text<'_>,
        status: &Text<'_>,
        kind: &str,
        harness: Option<&Text<'_>>,
    ) -> Result<Row> {
        let outcome = outcome(status, self.kani, kind == "cover")?;
        self.all_pass &= outcome == Outcome::Pass;
        let (level, sarif_kind) = match outcome {
            Outcome::Pass => ("none", "pass"),
            Outcome::Fail => ("error", "fail"),
            Outcome::Unknown => ("warning", "review"),
        };
        let severity = Text {
            value: level,
            bytes: status.bytes.clone(),
        };
        let mut row = self.map.diagnostic(bytes, rule, message, &severity)?;
        row.fields.insert("kind".into(), status.select(sarif_kind));
        row.fields.insert("status".into(), self.map.field(status)?);
        row.fields.insert("obligation".into(), rule.select(kind));
        if let Some(name) = harness {
            row.fields.insert("harness".into(), self.map.field(name)?);
        }
        Ok(row)
    }

    fn verdict(&mut self, status: &Text<'_>) -> Result<()> {
        if self.verdict.replace(status.bytes.clone()).is_some() {
            return Err(fault(
                "verification_verdict",
                1,
                Some(status.bytes.start),
                "supply a single overall prover status",
            ));
        }
        if self.kani || outcome(status, false, false)? != Outcome::Pass {
            let rule = Text {
                value: if self.kani {
                    "kani.verification"
                } else {
                    "cbmc.cProverStatus"
                },
                bytes: status.bytes.clone(),
            };
            let row = self.result(
                status.bytes.clone(),
                &rule,
                status,
                status,
                "verification",
                None,
            )?;
            self.map.report.rows.push(row);
        }
        Ok(())
    }

    fn harness(&mut self, name: &Text<'_>, status: &Text<'_>, span: Range<usize>) -> Result<()> {
        let rule = Text {
            value: "kani.harness",
            bytes: name.bytes.clone(),
        };
        let row = self.result(span, &rule, name, status, "harness", Some(name))?;
        self.map.report.rows.push(row);
        Ok(())
    }

    // A check's own name identifies the property. Only harness records can use
    // "name" for the owner. Keep the selected token's original byte range.
    fn owner<'a>(&self, record: Node<'a>, named: bool) -> Result<Option<Text<'a>>> {
        let keys: &[&str] = if named {
            &["harness", "harness_name", "function", "owner", "name"]
        } else {
            &["harness", "harness_name", "function", "owner"]
        };
        let owner = self.map.find(record, keys)?.map(Text::string).transpose()?;
        if let Some(name) = &owner
            && name.value.trim().is_empty()
        {
            return Err(fault(
                "mapping_type",
                1,
                Some(name.bytes.start),
                "supply a nonempty harness name",
            ));
        }
        Ok(owner)
    }

    // A name alone can identify a harness. An explicit check ID still
    // identifies a property when the same object also names its owner.
    fn check_record(&self, item: Node<'_>) -> Result<bool> {
        if self
            .map
            .find(
                item,
                &["property", "property_id", "id", "check", "check_id"],
            )?
            .is_none()
        {
            return Ok(false);
        }
        for key in [
            "result",
            "properties",
            "checks",
            "cover",
            "unwinding_assertions",
            "results",
            "harnesses",
            "harness_results",
        ] {
            if let Some(child) = self.map.find(item, &[key])? {
                return Err(fault(
                    "verification_report",
                    1,
                    child.start(),
                    "separate a property result from a collection of checks",
                ));
            }
        }
        Ok(true)
    }

    fn record(&mut self, record: Node<'_>) -> Result<()> {
        self.map.eval.visit(1, record)?;
        let mut recognized = false;
        let before = self.map.report.rows.len();
        let owner = self.owner(record, false)?;
        let mut verdict = if self.kani {
            self.map.find(
                record,
                &[
                    "cProverStatus",
                    "verification",
                    "verification_status",
                    "verification_result",
                    "verificationStatus",
                    "verdict",
                    "overall",
                ],
            )?
        } else {
            self.map.find(record, &["cProverStatus"])?
        };
        if self.kani
            && let Some(group) = self
                .map
                .find(record, &["harnesses", "harness_results", "results"])?
        {
            self.saw_results = true;
            for entry in entries(group)? {
                if self.check_record(entry)? {
                    self.property(entry, owner.as_ref(), "")?;
                } else {
                    let local = self.owner(entry, true)?;
                    let name = local.as_ref().or(owner.as_ref()).ok_or_else(|| {
                        fault(
                            "mapping_missing_member",
                            1,
                            entry.start(),
                            "supply the harness name",
                        )
                    })?;
                    self.harness_record(entry, name, None)?;
                }
            }
            recognized = true;
        }
        if self.kani && self.check_record(record)? {
            self.property(record, None, "")?;
            recognized = true;
        } else if self.kani
            && let Some(name) = &owner
        {
            self.harness_record(record, name, Some(before))?;
            recognized = true;
        } else {
            if self.kani
                && let Some(status) = self.map.find(record, &["status"])?
            {
                if verdict.is_some() {
                    return Err(fault(
                        "verification_verdict",
                        1,
                        status.start(),
                        "supply one overall verification verdict",
                    ));
                }
                verdict = Some(status);
            }
            recognized |= self.checks(record, owner.as_ref())?;
        }
        if let Some(status) = verdict {
            self.verdict(&Text::string(status)?)?;
            recognized = true;
        }
        self.message(record, recognized)
    }

    // CBMC interleaves program and progress messages with result events.
    fn message(&mut self, record: Node<'_>, recognized: bool) -> Result<()> {
        if let Some(token) = self.map.find(record, &["messageType"])? {
            let kind = Text::string(token)?;
            if matches!(kind.value, "ERROR" | "ERROR-MESSAGE") {
                let msg = Text::string(self.map.need(record, &["messageText"])?)?;
                let rule = Text {
                    value: "cbmc.message",
                    bytes: kind.bytes.clone(),
                };
                let error = Text {
                    value: "ERROR",
                    bytes: kind.bytes,
                };
                let row = self.result(
                    record.selected_span(1)?,
                    &rule,
                    &msg,
                    &error,
                    "invocation",
                    None,
                )?;
                self.map.report.rows.push(row);
            }
        } else if !recognized && self.map.find(record, &["program"])?.is_none() {
            return Err(fault(
                "verification_report",
                1,
                record.start(),
                "supply a verification result or status record",
            ));
        }
        Ok(())
    }

    fn harness_record(
        &mut self,
        entry: Node<'_>,
        name: &Text<'_>,
        run_start: Option<usize>,
    ) -> Result<()> {
        // A top-level verification verdict describes the run, independent of this harness.
        let labels: &[&str] = if run_start.is_some() {
            &["status"]
        } else {
            &[
                "status",
                "verdict",
                "verification_status",
                "verification_result",
                "verification",
            ]
        };
        let mut status = self.map.find(entry, labels)?;
        // A top-level results array may already have supplied checks.
        let before = run_start.unwrap_or(self.map.report.rows.len());
        let mut nested_owner = None;
        self.checks(entry, Some(name))?;
        if let Some(result) = self.map.find(entry, &["result"])?
            && result.len().is_none()
        {
            let nested = if result.object() && self.check_record(result)? {
                self.property(result, Some(name), "")?;
                None
            } else if result.object() {
                nested_owner = self.owner(result, false)?;
                self.checks(result, nested_owner.as_ref().or(Some(name)))?;
                self.map.find(result, &["status", "verification_status"])?
            } else {
                Some(result)
            };
            if status.is_some() && nested.is_some() {
                return Err(fault(
                    "verification_verdict",
                    1,
                    result.start(),
                    "supply one verdict per harness",
                ));
            }
            if nested.is_none() {
                nested_owner = None;
            }
            status = status.or(nested);
        }
        if run_start.is_some() && status.is_none() && before == self.map.report.rows.len() {
            status = self.map.find(
                entry,
                &[
                    "verification",
                    "verification_status",
                    "verification_result",
                    "verdict",
                ],
            )?;
        }
        if let Some(status) = status {
            self.harness(
                nested_owner.as_ref().unwrap_or(name),
                &Text::string(status)?,
                entry.selected_span(1)?,
            )?;
        } else if before == self.map.report.rows.len() {
            return Err(fault(
                "verification_report",
                1,
                entry.start(),
                "supply checks or a harness verdict",
            ));
        }
        Ok(())
    }

    fn checks(&mut self, record: Node<'_>, harness: Option<&Text<'_>>) -> Result<bool> {
        let mut found = false;
        for key in [
            "result",
            "properties",
            "checks",
            "cover",
            "unwinding_assertions",
        ] {
            if !self.kani && !matches!(key, "result" | "properties" | "checks") {
                continue;
            }
            let Some(group) = self.map.find(record, &[key])? else {
                continue;
            };
            if self.kani && key == "result" && harness.is_some() && group.len().is_none() {
                continue;
            }
            let kind = match key {
                "cover" => "cover",
                "unwinding_assertions" => "unwinding-assertion",
                _ => "",
            };
            self.saw_results = true;
            found = true;
            for check in entries(group)? {
                self.property(check, harness, kind)?;
            }
        }
        Ok(found)
    }

    fn property_status<'a>(&self, check: Node<'a>, kind: &str) -> Result<Text<'a>> {
        let status = self
            .map
            .find(check, &["status"])?
            .map(Text::string)
            .transpose()?;
        if self.kani
            && let Some(node) = self.map.find(check, &["reachable"])?
        {
            let Some(serde_json::Value::Bool(reached)) =
                node.scalar(self.map.eval.limits, self.map.eval.cancel)?
            else {
                return Err(fault(
                    "mapping_type",
                    1,
                    node.start(),
                    "supply a Boolean cover reachability result",
                ));
            };
            let reach = Text {
                value: if reached { "REACHABLE" } else { "UNREACHABLE" },
                bytes: node.selected_span(1)?,
            };
            let reported = status
                .as_ref()
                .map(|token| outcome(token, true, true))
                .transpose()?;
            let expected = if reached {
                Outcome::Pass
            } else {
                Outcome::Fail
            };
            if kind != "cover" || reported.is_some_and(|value| value != expected) {
                return Err(fault(
                    "kani_status",
                    1,
                    check.start(),
                    "supply a cover status consistent with reachability",
                ));
            }
            return Ok(status.unwrap_or(reach));
        }
        status.ok_or_else(|| {
            fault(
                "mapping_missing_member",
                1,
                check.start(),
                "supply the property status",
            )
        })
    }

    fn property(
        &mut self,
        check: Node<'_>,
        harness: Option<&Text<'_>>,
        default_kind: &str,
    ) -> Result<()> {
        let names: &[&str] = if self.kani {
            &["property", "property_id", "id", "name", "check", "check_id"]
        } else {
            &["property"]
        };
        let id = Text::string(self.map.need(check, names)?)?;
        let description = self
            .map
            .find(check, &["description", "message"])?
            .map(Text::string)
            .transpose()?;
        let message = description.as_ref().unwrap_or(&id);
        let class = self
            .map
            .find(check, &["class", "kind", "property_class", "type"])?
            .map(Text::string)
            .transpose()?;
        if let Some(class) = &class
            && class.value.trim().is_empty()
        {
            return Err(fault(
                "mapping_type",
                1,
                Some(class.bytes.start),
                "supply a nonempty property class",
            ));
        }
        let owner = self.owner(check, false)?;
        let kind = obligation(
            id.value,
            message.value,
            class.as_ref().map_or(default_kind, |s| s.value),
        );
        let status = self.property_status(check, kind)?;
        let mut row = self.result(
            check.selected_span(1)?,
            &id,
            message,
            &status,
            kind,
            owner.as_ref().or(harness),
        )?;
        if let Some(class) = &class {
            row.fields.insert("class".into(), self.map.field(class)?);
            row.fields.insert("obligation".into(), class.select(kind));
        }
        if let Some(site) = self
            .map
            .find(check, &["sourceLocation", "source_location", "location"])?
        {
            let file = self
                .map
                .find(site, &["file", "filename"])?
                .map(Text::string)
                .transpose()?;
            let pos = Coordinates {
                line: self
                    .map
                    .find(site, &["line"])?
                    .map(Text::coordinate)
                    .transpose()?,
                column: self
                    .map
                    .find(site, &["column", "col"])?
                    .map(Text::coordinate)
                    .transpose()?,
                ..Coordinates::default()
            };
            if let Some(file) = file {
                self.map
                    .location(&mut row, site.selected_span(1)?, &file, &pos)?;
            } else if pos.line.is_some() || pos.column.is_some() {
                return Err(fault(
                    "mapping_missing_member",
                    1,
                    site.start(),
                    "supply the file for this source location",
                ));
            } else {
                row.non_file_locations = 1;
            }
        }
        self.map.report.rows.push(row);
        Ok(())
    }
}
