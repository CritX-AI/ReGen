// SPDX-License-Identifier: Apache-2.0
//! Clang-Tidy text diagnostics and exported YAML fixes.
use super::{Coordinates, Mapper, Node, Text, fault, limit};
use regen_core::{MapLimit, Result, contracts::Limits};
use regex::Regex;

pub(in crate::report_map) fn clang_tidy(map: &mut Mapper<'_>, raw: &[u8]) -> Result<()> {
    let text = std::str::from_utf8(raw).map_err(|e| {
        fault(
            "utf8",
            1,
            Some(e.valid_up_to()),
            "supply UTF-8 Clang-Tidy diagnostics or YAML fixes",
        )
    })?;
    let first = text
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))
        .unwrap_or_default();
    if ["---", "MainSourceFile:", "Diagnostics:", "{"]
        .into_iter()
        .any(|prefix| first.starts_with(prefix))
    {
        let doc =
            crate::yaml::Document::parse_with_cancel(raw, &Limits::bounded(), map.eval.cancel)?;
        let diagnostics = map.need(Node::Yaml(&doc, doc.root()), &["Diagnostics"])?;
        let count = diagnostics.len().ok_or_else(|| {
            fault(
                "mapping_expected_array",
                1,
                diagnostics.start(),
                "supply a Diagnostics sequence",
            )
        })?;
        for i in 0..count {
            let item = diagnostics.at(i).ok_or_else(|| {
                fault(
                    "mapping_type",
                    1,
                    diagnostics.start(),
                    "supply a Clang-Tidy diagnostic object",
                )
            })?;
            yaml_row(map, item)?;
        }
        Ok(())
    } else {
        diagnostics(map, text)
    }
}

fn level<'a>(token: &Text<'a>) -> Result<Text<'a>> {
    let value = match token.value {
        "Error" | "error" | "Fatal" | "fatal error" => "error",
        "Warning" | "warning" => "warning",
        "Note" | "note" | "Remark" | "remark" => "note",
        _ => {
            return Err(fault(
                "clang_tidy_level",
                1,
                Some(token.bytes.start),
                "supply a Clang-Tidy warning, error, remark or note",
            ));
        }
    };
    Ok(Text {
        value,
        bytes: token.bytes.clone(),
    })
}

fn yaml_row(map: &mut Mapper<'_>, item: Node<'_>) -> Result<()> {
    let rule = Text::string(map.need(item, &["DiagnosticName"])?)?;
    let diagnostic = map.need(item, &["DiagnosticMessage"])?;
    let (message, location) = if diagnostic.object() {
        (
            Text::string(map.need(diagnostic, &["Message"])?)?,
            diagnostic,
        )
    } else {
        (Text::string(diagnostic)?, item)
    };
    let severity = Text::string(map.need(item, &["Level"])?)?;
    let mut row = map.diagnostic(item.selected_span(1)?, &rule, &message, &level(&severity)?)?;
    let file = Text::string(map.need(location, &["FilePath"])?)?;
    let mut line = map
        .find(location, &["Line", "FileLine", "Line:Col"])?
        .map(Text::coordinate)
        .transpose()?;
    let mut column = map
        .find(location, &["Col", "Column", "FileColumn"])?
        .map(Text::coordinate)
        .transpose()?;
    if let Some(token) = &line {
        map.spend(token.value.len(), token.bytes.start)?;
    }
    if let Some(token) = &mut line
        && let Some((number, col)) = token.value.split_once(':')
    {
        if column.is_some() {
            return Err(fault(
                "mapping_cardinality",
                1,
                Some(token.bytes.start),
                "supply the column once",
            ));
        }
        column = Some(Text {
            value: col,
            bytes: token.bytes.clone(),
        });
        token.value = number;
    }
    let pos = Coordinates {
        line,
        column,
        offset: map
            .find(location, &["FileOffset"])?
            .map(Text::coordinate)
            .transpose()?,
        sha256: None,
        byte_columns: true,
    };
    if pos.offset.is_none() && pos.line.is_none() {
        return Err(fault(
            "mapping_missing_member",
            1,
            location.start(),
            "supply FileOffset or Line",
        ));
    }
    map.location(&mut row, location.selected_span(1)?, &file, &pos)?;
    map.report.rows.push(row);
    Ok(())
}

fn diagnostics(map: &mut Mapper<'_>, text: &str) -> Result<()> {
    let compile = |pattern| {
        Regex::new(pattern).map_err(|e| fault("internal_result", 1, None, &e.to_string()))
    };
    let diagnostic = compile(concat!(
        r"^(.+?):([0-9]+):([0-9]+):[ \t]+(warning|error|fatal error|note|remark):[ \t]+",
        r"(.+?)(?:[ \t]+\[([^\[\]\r\n]+)\])?[ \t]*$"
    ))?;
    // Only recognize compiler context and count lines. An arbitrary tail is a refusal.
    let context =
        compile(r"^[ \t]*(?:[0-9]*[ \t]*\|.*|[~^]+|[0-9]+ (?:warnings?|errors?) generated\.)$")?;
    let mut end = 0usize;
    for line in text.split_inclusive('\n') {
        let start = end;
        map.spend(1, start)?;
        end = start
            .checked_add(line.len())
            .ok_or_else(|| limit(1, Some(start), MapLimit::ReportBytes))?;
        let body = line.trim_end_matches(['\n', '\r']);
        if body.trim().is_empty() || context.is_match(body) {
            continue;
        }
        let invalid = || {
            fault(
                "clang_tidy_diagnostic",
                1,
                Some(start),
                "supply file:line:column: warning|error: message [check-name] or YAML fixes",
            )
        };
        let matches = diagnostic.captures(body).ok_or_else(invalid)?;
        let get = |i| Text::capture(matches.get(i).ok_or_else(invalid)?, start);
        let severity = get(4)?;
        let rule = if matches.get(6).is_some() {
            get(6)?
        } else if matches!(severity.value, "note" | "remark" | "error" | "fatal error") {
            Text {
                value: "clang-diagnostic",
                bytes: severity.bytes.clone(),
            }
        } else {
            return Err(invalid());
        };
        let mut row = map.diagnostic(start..end, &rule, &get(5)?, &level(&severity)?)?;
        let pos = Coordinates {
            line: Some(get(2)?),
            column: Some(get(3)?),
            byte_columns: true,
            ..Coordinates::default()
        };
        map.location(&mut row, start..severity.bytes.start, &get(1)?, &pos)?;
        map.report.rows.push(row);
    }
    if map.report.rows.is_empty() {
        return Err(fault(
            "clang_tidy_diagnostic",
            1,
            Some(0),
            "supply diagnostics or an explicit YAML Diagnostics sequence",
        ));
    }
    Ok(())
}
