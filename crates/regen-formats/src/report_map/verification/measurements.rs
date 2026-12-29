// SPDX-License-Identifier: Apache-2.0
//! Map recorded measurements without running a target or interpreting a probe as a verdict.
use super::{Mapper, Node, Row, Selected, Text, fault, selected};
use crate::{
    csv_record, json,
    report_map::region::Source,
    source::{self, Budget},
};
use regen_core::{Result, contracts::Limits, sha256};
use serde_json::{Map, Value};
use std::{collections::BTreeSet, ops::Range};

/// The only addressed artifact is the supplied report, even when it contains a path.
fn bind_report(map: &mut Mapper<'_>, raw: &[u8]) -> Result<()> {
    if map.report.rows.is_empty() {
        return Err(fault(
            "measurement_empty",
            1,
            Some(raw.len()),
            "supply at least one measurement record",
        ));
    }
    map.eval.used.insert(
        "report".into(),
        Source {
            uri: "report".into(),
            sha256: sha256(raw),
            length: raw.len(),
        },
    );
    Ok(())
}

/// Reserve the key, JSON Pointer, value and span before copying a name into each row.
fn member(
    map: &mut Mapper<'_>,
    data: &mut Selected,
    name: &str,
    bytes: Range<usize>,
    size: usize,
) -> Result<()> {
    map.spend(name.len(), bytes.start)?;
    let escaped = name.bytes().filter(|&b| matches!(b, b'~' | b'/')).count();
    let cost = name
        .len()
        .saturating_mul(2)
        .saturating_add(escaped)
        .saturating_add(size)
        .saturating_add(24);
    map.eval.charge(cost, 1, Some(bytes.start))?;
    let key = name.replace('~', "~0").replace('/', "~1");
    data.member_bytes.insert(format!("/{key}"), bytes);
    Ok(())
}

/// Keep the summary on one line. The selected data retains full strings and all columns.
fn pair(message: &mut String, key: &str, value: &str) {
    if !message.is_empty() {
        message.push_str(", ");
    }
    for (prefix, token) in [("", key), ("=", value)] {
        message.push_str(prefix);
        let mut chars = token.chars();
        for ch in chars.by_ref().take(48) {
            message.push(if ch.is_control() { ' ' } else { ch });
        }
        if chars.next().is_some() {
            message.push('…');
        }
    }
}

fn finding(
    map: &mut Mapper<'_>,
    mut row: Row,
    rule: &Text<'_>,
    severity: &str,
    message: &str,
    data: Selected,
) -> Result<()> {
    let derived = |value| Text {
        value,
        bytes: row.bytes.clone(),
    };
    let level = if severity == "info" { "note" } else { severity };
    row.fields.insert("rule".into(), map.field(rule)?);
    row.fields
        .insert("severity".into(), map.field(&derived(severity))?);
    row.fields
        .insert("level".into(), map.field(&derived(level))?);
    row.fields
        .insert("text".into(), map.field(&derived(message))?);
    row.fields.insert("data".into(), data);
    map.report.rows.push(row);
    Ok(())
}

pub(in crate::report_map) fn telemetry(map: &mut Mapper<'_>, raw: &[u8]) -> Result<()> {
    let limits = Limits::bounded();
    let source = source::admit(raw, &limits, 1, map.eval.cancel)?;
    let mut budget = Budget::new(&limits, map.eval.cancel, raw.len() as u64)?;
    let mut at = if source.starts_with('\u{feff}') { 3 } else { 0 };
    let header = csv_record::read(source, b',', &mut at, None, &mut budget)?;
    if header.len() < 2 {
        return Err(fault(
            "telemetry_header",
            1,
            Some(0),
            "supply at least two telemetry columns",
        ));
    }
    for name in &header {
        if name.text.trim().is_empty()
            || !name.text.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
        {
            return Err(fault(
                "telemetry_header",
                1,
                Some(name.span.start),
                "use nonblank printable ASCII column names",
            ));
        }
    }
    while at < raw.len() {
        let start = at;
        let cells = csv_record::read(source, b',', &mut at, Some(header.len()), &mut budget)?;
        let end = cells.last().map_or(start, |cell| cell.span.end);
        let mut row = map.row(start..end)?;
        let index = map.report.rows.len() + 1;
        row.fields.insert(
            "row_index".into(),
            selected(index.into(), row.bytes.clone()),
        );
        let mut data = selected(Value::Null, row.bytes.clone());
        let mut columns = Map::new();
        let mut message = String::new();
        for (i, (name, cell)) in header.iter().zip(cells).enumerate() {
            member(map, &mut data, &name.text, cell.span, cell.text.len())?;
            if i < 6 {
                pair(&mut message, &name.text, &cell.text);
            } else if i == 6 {
                message.push_str(", …");
            }
            columns.insert(name.text.to_string(), Value::String(cell.text.into_owned()));
        }
        let column = |key: &str| {
            columns
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim()
        };
        let id = match (column("subsystem"), column("channel")) {
            (_, "") => format!("sample:{index}"),
            ("", channel) => channel.to_owned(),
            (subsystem, channel) => format!("{subsystem}:{channel}"),
        };
        let severity = match column("status").to_ascii_lowercase().as_str() {
            "fault" | "fail" | "error" => "error",
            "warn" | "degraded" => "warning",
            _ => "info",
        };
        data.value = Value::Object(columns);
        let rule = Text {
            value: &id,
            bytes: row.bytes.clone(),
        };
        finding(map, row, &rule, severity, &message, data)?;
    }
    bind_report(map, raw)
}

pub(in crate::report_map) fn instrumentation(map: &mut Mapper<'_>, raw: &[u8]) -> Result<()> {
    let limits = Limits::bounded();
    let source = source::admit(raw, &limits, 1, map.eval.cancel)?;
    let mut seen = BTreeSet::new();
    let mut offset = 0;
    for raw_line in source.split_inclusive('\n') {
        let start = offset;
        offset += raw_line.len();
        let line = raw_line
            .strip_suffix("\r\n")
            .or_else(|| raw_line.strip_suffix('\n'))
            .unwrap_or(raw_line);
        map.spend(1, start)?;
        if line.trim_matches([' ', '\t', '\r']).is_empty() {
            continue;
        }
        let row = map.row(start..start + line.len())?;
        let doc = json::Document::parse_with_cancel(line.as_bytes(), &limits, map.eval.cancel)
            .map_err(|mut error| {
                error.offset = error.offset.map(|n| n + start as u64);
                error
            })?;
        trace_row(map, row, doc.root(), &mut seen)?;
    }
    bind_report(map, raw)
}

fn check_probe_field(key: &str, kind: &json::Kind<'_>, at: usize) -> Result<()> {
    use json::Kind;
    let hint = match key {
        "outputs" if !matches!(kind, Kind::Object(_)) => "supply outputs as an object",
        "final_state" if !matches!(kind, Kind::String(_)) => "supply final_state as a string",
        "fault_latched" if !matches!(kind, Kind::Bool(_)) => "supply fault_latched as a boolean",
        "exit_code" if !matches!(kind, Kind::Number(n) if n.parse::<i64>().is_ok()) => {
            "supply exit_code as a signed 64-bit integer"
        }
        "elapsed_us" | "probe_events" if !matches!(kind, Kind::Number(n) if n.parse::<u64>().is_ok()) => {
            "supply elapsed_us and probe_events as unsigned 64-bit integers"
        }
        _ => return Ok(()),
    };
    Err(fault("instrumentation_type", 1, Some(at), hint))
}

fn trace_row(
    map: &mut Mapper<'_>,
    row: Row,
    root: &json::Node<'_>,
    seen: &mut BTreeSet<String>,
) -> Result<()> {
    let start = row.bytes.start;
    let object = Node::Json(root, start);
    let id = Text::string(map.need(object, &["stimulus_id"])?)?;
    let decision = Text::string(map.need(object, &["decision"])?)?;
    for token in [&id, &decision] {
        if token.value.trim().is_empty() {
            return Err(fault(
                "instrumentation_string",
                1,
                Some(token.bytes.start),
                "supply nonblank stimulus_id and decision strings",
            ));
        }
    }
    if !seen.insert(id.value.to_owned()) {
        return Err(fault(
            "instrumentation_duplicate",
            1,
            Some(id.bytes.start),
            "use a distinct stimulus_id for each trace record",
        ));
    }
    let mut data = selected(Value::Null, row.bytes.clone());
    for entry in root.object()? {
        let span = &entry.value.span;
        check_probe_field(&entry.key, &entry.value.kind, start + span.start)?;
        member(
            map,
            &mut data,
            &entry.key,
            start + span.start..start + span.end,
            span.len(),
        )?;
    }
    data.value = crate::json_value(root).map_err(|error| error.at(start))?;
    let warning = data.value.get("fault_latched").and_then(Value::as_bool) == Some(true)
        || data
            .value
            .get("exit_code")
            .and_then(Value::as_i64)
            .is_some_and(|n| n != 0);
    let mut message = String::new();
    for key in [
        "decision",
        "final_state",
        "exit_code",
        "elapsed_us",
        "probe_events",
    ] {
        if let Some(value) = data.value.get(key) {
            if let Some(text) = value.as_str() {
                pair(&mut message, key, text);
            } else {
                pair(&mut message, key, &value.to_string());
            }
        }
    }
    finding(
        map,
        row,
        &id,
        if warning { "warning" } else { "info" },
        &message,
        data,
    )
}

#[cfg(test)]
mod tests;
