// SPDX-License-Identifier: Apache-2.0
//! Line-oriented Kani harness, check and verification summaries.
use super::{Run, Text, fault, obligation};
use crate::report_map::limit;
use regen_core::{MapLimit, Result};
use regex::Regex;

struct Check<'a> {
    id: Text<'a>,
    description: Option<Text<'a>>,
    status: Option<Text<'a>>,
    start: usize,
}

fn pattern(expression: &str) -> Result<Regex> {
    Regex::new(expression).map_err(|e| fault("internal_result", 1, None, &e.to_string()))
}

impl Run<'_, '_> {
    fn counts(
        &mut self,
        failed: &Text<'_>,
        total: &Text<'_>,
        harness: Option<&Text<'_>>,
    ) -> Result<()> {
        let invalid = || {
            fault(
                "kani_summary",
                1,
                Some(failed.bytes.start),
                "supply a failed check count no larger than the total",
            )
        };
        let failures = failed.value.parse::<usize>().map_err(|_e| invalid())?;
        let checks = total.value.parse::<usize>().map_err(|_e| invalid())?;
        if failures > checks {
            return Err(invalid());
        }
        let bytes = failed.bytes.start..total.bytes.end;
        let rule = Text {
            value: "kani.checks",
            bytes: bytes.clone(),
        };
        let status = Text {
            value: match (failures, checks) {
                (0, 0) => "UNKNOWN",
                (0, _) => "SUCCESS",
                _ => "FAILURE",
            },
            bytes: bytes.clone(),
        };
        let mut row = self.result(bytes, &rule, &status, &status, "summary", harness)?;
        row.fields.insert("failed".into(), failed.select(failures));
        row.fields.insert("total".into(), total.select(checks));
        self.map.report.rows.push(row);
        Ok(())
    }

    fn finish_check(
        &mut self,
        check: Check<'_>,
        harness: Option<&Text<'_>>,
        end: usize,
    ) -> Result<()> {
        let status = check.status.ok_or_else(|| {
            fault(
                "kani_status",
                1,
                Some(check.start),
                "supply a Status line for this check",
            )
        })?;
        let message = check.description.as_ref().unwrap_or(&check.id);
        let kind = obligation(check.id.value, message.value, "");
        let row = self.result(check.start..end, &check.id, message, &status, kind, harness)?;
        self.map.report.rows.push(row);
        Ok(())
    }

    pub(super) fn terse(&mut self, raw: &[u8]) -> Result<()> {
        let text = std::str::from_utf8(raw).map_err(|e| {
            fault(
                "utf8",
                1,
                Some(e.valid_up_to()),
                "supply a UTF-8 Kani summary",
            )
        })?;
        let header = pattern(r"^\s*(?:Checking harness |Harness: )(.+?)(?:\.\.\.)?\s*$")?;
        let check = pattern(r"^\s*Check [0-9]+: (.+?)\s*$")?;
        let detail = pattern(r#"^\s*-\s*(Status|Description|Location):\s*"?(.+?)"?\s*$"#)?;
        let result =
            pattern(r"^\s*(?:(Harness|Check|Property|Cover) )?(.+?[^:]):\s+([A-Z_]+)\s*$")?;
        let verdict = pattern(r"^\s*VERIFICATION:\s*-?\s*([A-Z_]+)\s*$")?;
        let failed = pattern(r"^\s*(Failed) Checks?:\s*(.+?)\s*$")?;
        let counts = pattern(r"^\s*\*\*\s+([0-9]+) of ([0-9]+) failed(?: \(.*\))?\.?$")?;
        let complete = pattern(
            r"^Complete - ([0-9]+) successfully verified harnesses, ([0-9]+) failures?, ([0-9]+) total\.$",
        )?;
        let mut name = None;
        let mut last_harness = None;
        let mut pending: Option<Check<'_>> = None;
        let mut end = 0usize;
        for line in text.split_inclusive('\n') {
            let start = end;
            self.map.spend(1, start)?;
            end = start
                .checked_add(line.len())
                .ok_or_else(|| limit(1, Some(start), MapLimit::ReportBytes))?;
            let body = line.trim_end();
            if body.is_empty() {
                continue;
            }
            let invalid = || {
                fault(
                    "kani_summary",
                    1,
                    Some(start),
                    "supply a harness, check, status or VERIFICATION line in the Kani summary",
                )
            };
            if let Some(fields) = detail.captures(body) {
                let current = pending.as_mut().ok_or_else(invalid)?;
                let token = Text::capture(fields.get(2).ok_or_else(invalid)?, start)?;
                match fields.get(1).ok_or_else(invalid)?.as_str() {
                    "Status" if current.status.is_none() => current.status = Some(token),
                    "Description" if current.description.is_none() => {
                        current.description = Some(token)
                    }
                    "Location" => (),
                    _ => return Err(invalid()),
                }
                continue;
            }
            if let Some(current) = pending.take() {
                self.finish_check(current, name.as_ref(), start)?;
            }
            if let Some(fields) = header.captures(body) {
                if name.is_some() {
                    return Err(invalid());
                }
                name = Some(Text::capture(fields.get(1).ok_or_else(invalid)?, start)?);
            } else if let Some(fields) = verdict.captures(body) {
                let status = Text::capture(fields.get(1).ok_or_else(invalid)?, start)?;
                if let Some(harness) = name.take() {
                    self.harness(&harness, &status, start..end)?;
                    last_harness = Some(status);
                } else {
                    self.verdict(&status)?;
                }
            } else if let Some(fields) = failed.captures(body) {
                let status = Text::capture(fields.get(1).ok_or_else(invalid)?, start)?;
                let id = Text::capture(fields.get(2).ok_or_else(invalid)?, start)?;
                let kind = obligation(id.value, id.value, "");
                let row = self.result(start..end, &id, &id, &status, kind, name.as_ref())?;
                self.map.report.rows.push(row);
            } else if let Some(fields) = check.captures(body) {
                let id = Text::capture(fields.get(1).ok_or_else(invalid)?, start)?;
                pending = Some(Check {
                    id,
                    description: None,
                    status: None,
                    start,
                });
            } else if let Some(fields) = result.captures(body) {
                let id = Text::capture(fields.get(2).ok_or_else(invalid)?, start)?;
                let status = Text::capture(fields.get(3).ok_or_else(invalid)?, start)?;
                let label = fields.get(1).map(|s| s.as_str());
                if label == Some("Harness") {
                    self.harness(&id, &status, start..end)?;
                } else {
                    let kind = if label == Some("Cover") {
                        "cover"
                    } else {
                        obligation(id.value, id.value, "")
                    };
                    let row = self.result(start..end, &id, &id, &status, kind, name.as_ref())?;
                    self.map.report.rows.push(row);
                }
            } else if let Some(fields) = counts.captures(body) {
                let failed = Text::capture(fields.get(1).ok_or_else(invalid)?, start)?;
                let total = Text::capture(fields.get(2).ok_or_else(invalid)?, start)?;
                self.counts(&failed, &total, name.as_ref())?;
            } else if let Some(fields) = complete.captures(body) {
                let verified = Text::capture(fields.get(1).ok_or_else(invalid)?, start)?
                    .value
                    .parse::<usize>()
                    .map_err(|_e| invalid())?;
                let failures = Text::capture(fields.get(2).ok_or_else(invalid)?, start)?
                    .value
                    .parse::<usize>()
                    .map_err(|_e| invalid())?;
                let total = Text::capture(fields.get(3).ok_or_else(invalid)?, start)?
                    .value
                    .parse::<usize>()
                    .map_err(|_e| invalid())?;
                if verified.checked_add(failures).is_none_or(|sum| sum > total) {
                    return Err(invalid());
                }
                let value = if failures > 0 {
                    "FAILURE"
                } else if total == 0 || verified < total {
                    "UNKNOWN"
                } else {
                    "SUCCESS"
                };
                self.verdict(&Text {
                    value,
                    bytes: start..end,
                })?;
            } else if !matches!(body.trim(), "RESULTS:" | "SUMMARY:")
                && !body.starts_with("Verification Time:")
            {
                return Err(invalid());
            }
        }
        if let Some(current) = pending {
            self.finish_check(current, name.as_ref(), end)?;
        }
        if name.is_some() {
            self.all_pass = false;
        } else if self.verdict.is_none()
            && let Some(status) = last_harness
        {
            self.verdict = Some(status.bytes);
        }
        Ok(())
    }
}
