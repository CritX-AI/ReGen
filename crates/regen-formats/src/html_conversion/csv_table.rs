// SPDX-License-Identifier: Apache-2.0
//! Checked bidirectional conversion between RFC 4180 CSV tables and single-table
//! HTML body fragments (`<table><thead><tr><th>...</th></tr></thead><tbody>...</tbody></table>`).
use super::{Body, BodyChild, reader, tables, validate_in};
use crate::{
    Context,
    csv::{self, Document, MAX_FIELD_BYTES, MAX_FIELDS},
    source::{Budget, append, check_cancel, exceeded, unsupported},
};
use regen_core::{Cancellation, Quantity, Result, contracts::Limits};
use std::collections::BTreeSet;

fn pointer_segment(key: &str) -> String {
    if key.contains('~') || key.contains('/') {
        key.replace('~', "~0").replace('/', "~1")
    } else {
        key.to_owned()
    }
}

fn child_address(parent: &str, raw_idx: usize, layout: bool, ordinal: &mut usize) -> String {
    if layout {
        format!("{parent}.layout{raw_idx}")
    } else {
        let current = *ordinal;
        *ordinal += 1;
        format!("{parent}.{current}")
    }
}

fn append_escaped_html(out: &mut Vec<u8>, text: &str, maximum: u64) -> Result<()> {
    let mut start = 0;
    for (idx, byte) in text.bytes().enumerate() {
        let replacement: &[u8] = match byte {
            b'&' => b"&amp;",
            b'<' => b"&lt;",
            b'>' => b"&gt;",
            _ => continue,
        };
        if start < idx {
            append(out, &text.as_bytes()[start..idx], maximum)?;
        }
        append(out, replacement, maximum)?;
        start = idx + 1;
    }
    if start < text.len() {
        append(out, &text.as_bytes()[start..], maximum)?;
    }
    Ok(())
}

pub(super) fn csv_to_html(
    bytes: &[u8],
    bound: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let html_reader = reader(bound)?;
    let doc = Document::parse(bytes, limits, cancel)?;
    let (header, rows) = doc.rows_with_header()?;
    if header.iter().any(|col| col.contains('\r'))
        || rows
            .iter()
            .any(|row| row.iter().any(|cell| cell.contains('\r')))
    {
        return Err(unsupported(
            "csv_html_cr",
            "replace embedded carriage returns inside CSV cells before converting to HTML",
            0,
        ));
    }
    let mut budget = Budget::new(limits, cancel, bytes.len() as u64)?;
    let maximum = limits.output_bytes;
    let mut out = Vec::new();
    append(&mut out, b"<table><thead><tr>", maximum)?;
    for col in &header {
        append(&mut out, b"<th>", maximum)?;
        append_escaped_html(&mut out, col, maximum)?;
        append(&mut out, b"</th>", maximum)?;
    }
    append(&mut out, b"</tr></thead>", maximum)?;
    if !rows.is_empty() {
        append(&mut out, b"<tbody>", maximum)?;
        for row in &rows {
            check_cancel(cancel)?;
            append(&mut out, b"<tr>", maximum)?;
            for cell in row {
                append(&mut out, b"<td>", maximum)?;
                append_escaped_html(&mut out, cell, maximum)?;
                append(&mut out, b"</td>", maximum)?;
            }
            append(&mut out, b"</tr>", maximum)?;
        }
        append(&mut out, b"</tbody>", maximum)?;
    }
    append(&mut out, b"</table>", maximum)?;
    budget.charge_named(out.capacity(), "CSV to HTML table buffer")?;
    validate_in(html_reader, &out, limits, cancel)?;

    if bound.excluded.is_some() {
        // Rule indices in `tables::CSV_TO_HTML`:
        // 1: csv/table -> html/table (rewritten)
        // 2: csv/record -> html/other (rewritten)
        // 3: csv/name -> html/decoded-text (mapped, crossed)
        // 4: csv/field -> html/decoded-text (mapped)
        // 5: csv/field -> excluded (empty td has no text node in HTML DOM)
        bound.moved("", "/node.0.0", 1);
        let escaped_keys: Vec<String> = header.iter().map(|k| pointer_segment(k)).collect();
        for (r_idx, row) in rows.iter().enumerate() {
            bound.moved(&format!("/{r_idx}"), &format!("/node.0.0.1.{r_idx}"), 2);
            for (c_idx, cell) in row.iter().enumerate() {
                let src = format!("/{r_idx}/{}", escaped_keys[c_idx]);
                bound.moved(&src, &format!("/node.0.0.0.0.{c_idx}.0"), 3);
                if cell.is_empty() {
                    bound.exclude_by(&src, "normalization-loss", 5);
                } else {
                    bound.moved(&src, &format!("/node.0.0.1.{r_idx}.{c_idx}.0"), 4);
                }
            }
        }
    }
    let _ = &tables::CSV_TO_HTML;
    Ok(out)
}

fn plain_cell_text(
    cell: &dyn Body,
    cell_addr: &str,
    budget: &mut Budget<'_>,
    at: usize,
) -> Result<(String, Vec<String>)> {
    let mut text = String::new();
    let mut text_addrs = Vec::new();
    let mut idx = 0;
    let mut ordinal = 0;
    while let Some(child) = cell.child(idx)? {
        let raw_idx = idx;
        idx += 1;
        match child {
            BodyChild::Text {
                text: piece,
                layout,
            } => {
                let addr = child_address(cell_addr, raw_idx, layout, &mut ordinal);
                let next_len = text.len().saturating_add(piece.len());
                if next_len > MAX_FIELD_BYTES {
                    return Err(exceeded(
                        "field_bytes",
                        "HTML table cell exceeds 1048576 UTF-8 bytes",
                        next_len as u64,
                        MAX_FIELD_BYTES as u64,
                        Quantity::Bytes,
                    )
                    .at(at));
                }
                budget.charge(piece.len().saturating_add(addr.len()))?;
                text.push_str(piece);
                budget.push(&mut text_addrs, addr)?;
            }
            BodyChild::Element { at: child_at, .. } => {
                return Err(unsupported(
                    "html_table_cell",
                    "table cells converting to CSV must contain plain text without nested elements",
                    child_at,
                ));
            }
        }
    }
    if text.contains('\0') {
        return Err(unsupported(
            "csv_nul",
            "remove the NUL from the table cell",
            at,
        ));
    }
    Ok((text, text_addrs))
}

fn parse_tr_cells(
    tr: &dyn Body,
    tr_addr: &str,
    expected_tag: &str,
    budget: &mut Budget<'_>,
    at: usize,
) -> Result<(Vec<String>, Vec<Vec<String>>)> {
    let mut cells = Vec::new();
    let mut cell_text_addrs = Vec::new();
    let mut idx = 0;
    let mut ordinal = 0;
    while let Some(child) = tr.child(idx)? {
        let raw_idx = idx;
        idx += 1;
        match child {
            BodyChild::Text { text, layout } if text.bytes().all(|b| b.is_ascii_whitespace()) => {
                let _ = child_address(tr_addr, raw_idx, layout, &mut ordinal);
            }
            BodyChild::Element {
                name,
                attributes,
                children,
                at: cell_at,
                ..
            } if name == expected_tag => {
                let cell_addr = child_address(tr_addr, raw_idx, false, &mut ordinal);
                if !attributes.is_empty() {
                    return Err(unsupported(
                        "html_table_attribute",
                        "remove colspan, rowspan and styling attributes before converting to CSV",
                        cell_at,
                    ));
                }
                if cells.len() == MAX_FIELDS {
                    return Err(exceeded(
                        "fields_per_record",
                        "HTML table row exceeds 4096 cells",
                        MAX_FIELDS as u64 + 1,
                        MAX_FIELDS as u64,
                        Quantity::Fields,
                    )
                    .at(cell_at));
                }
                let (value, addrs) = plain_cell_text(children, &cell_addr, budget, cell_at)?;
                budget.push(&mut cells, value)?;
                budget.push(&mut cell_text_addrs, addrs)?;
            }
            BodyChild::Element { at: bad_at, .. } => {
                return Err(unsupported(
                    "html_table_section",
                    if expected_tag == "th" {
                        "use only <th> cells inside <thead><tr>"
                    } else {
                        "use only <td> cells inside <tbody><tr>"
                    },
                    bad_at,
                ));
            }
            BodyChild::Text { .. } => {
                return Err(unsupported(
                    "html_table_section",
                    "remove stray text outside <th> and <td> cells",
                    at,
                ));
            }
        }
    }
    if cells.is_empty() {
        return Err(unsupported(
            "html_table_width",
            "supply at least one cell in every table row",
            at,
        ));
    }
    Ok((cells, cell_text_addrs))
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: validates complete single-table HTML fragment structure, header uniqueness and row arity before CSV encoding"
)]
pub(super) fn html_to_csv(
    bytes: &[u8],
    bound: &Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
    final_lf: bool,
) -> Result<Vec<u8>> {
    let html_reader = reader(bound)?;
    validate_in(html_reader, bytes, limits, cancel)?;
    let mut header: Vec<String> = Vec::new();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut table_addr = String::new();
    let mut thead_th_text_addrs: Vec<Vec<String>> = Vec::new();
    let mut tbody_tr_addrs: Vec<String> = Vec::new();
    let mut tbody_td_text_addrs: Vec<Vec<Vec<String>>> = Vec::new();

    html_reader.body(bytes, limits, cancel, &mut |root, cost| {
        let mut budget = Budget::new(limits, cancel, (bytes.len() as u64).saturating_add(cost))?;
        let mut found_table: Option<(usize, String)> = None;
        let mut top_idx = 0;
        let mut top_ordinal = 0;
        while let Some(child) = root.child(top_idx)? {
            let current = top_idx;
            top_idx += 1;
            match child {
                BodyChild::Text { text, layout }
                    if text.bytes().all(|b| b.is_ascii_whitespace()) =>
                {
                    let _ = child_address("node.0", current, layout, &mut top_ordinal);
                }
                BodyChild::Element {
                    name: "table",
                    attributes,
                    at: table_at,
                    ..
                } => {
                    let addr = child_address("node.0", current, false, &mut top_ordinal);
                    if !attributes.is_empty() {
                        return Err(unsupported(
                            "html_table_attribute",
                            "remove attributes from <table> before converting to CSV",
                            table_at,
                        ));
                    }
                    if found_table.is_some() {
                        return Err(unsupported(
                            "html_table_fragment",
                            "supply a single <table> fragment; split multiple tables first",
                            table_at,
                        ));
                    }
                    found_table = Some((current, addr));
                }
                BodyChild::Element { at, .. } => {
                    return Err(unsupported(
                        "html_table_fragment",
                        "supply only a <table> fragment when converting HTML to CSV",
                        at,
                    ));
                }
                BodyChild::Text { .. } => {
                    return Err(unsupported(
                        "html_table_fragment",
                        "remove non-table text outside <table>",
                        0,
                    ));
                }
            }
        }
        let Some((table_idx, tbl_addr)) = found_table else {
            return Err(unsupported(
                "html_table_fragment",
                "supply a <table> fragment with a <thead> header row",
                0,
            ));
        };
        table_addr = tbl_addr;
        let Some(BodyChild::Element {
            children: table_body,
            at: table_at,
            ..
        }) = root.child(table_idx)?
        else {
            return Err(unsupported(
                "html_table_fragment",
                "supply a <table> fragment",
                0,
            ));
        };

        let mut saw_thead = false;
        let mut saw_tbody = false;
        let mut sec_idx = 0;
        let mut sec_ordinal = 0;
        while let Some(sec) = table_body.child(sec_idx)? {
            let raw_sec = sec_idx;
            sec_idx += 1;
            match sec {
                BodyChild::Text { text, layout }
                    if text.bytes().all(|b| b.is_ascii_whitespace()) =>
                {
                    let _ = child_address(&table_addr, raw_sec, layout, &mut sec_ordinal);
                }
                BodyChild::Element {
                    name: "thead",
                    attributes,
                    children,
                    at: sec_at,
                    ..
                } => {
                    let thead_addr = child_address(&table_addr, raw_sec, false, &mut sec_ordinal);
                    if !attributes.is_empty() {
                        return Err(unsupported(
                            "html_table_attribute",
                            "remove attributes from <thead>",
                            sec_at,
                        ));
                    }
                    if saw_thead || saw_tbody {
                        return Err(unsupported(
                            "html_table_section",
                            "place a single <thead> before <tbody>",
                            sec_at,
                        ));
                    }
                    saw_thead = true;
                    let mut tr_count = 0;
                    let mut r_idx = 0;
                    let mut r_ordinal = 0;
                    while let Some(r_child) = children.child(r_idx)? {
                        let raw_r = r_idx;
                        r_idx += 1;
                        match r_child {
                            BodyChild::Text { text, layout }
                                if text.bytes().all(|b| b.is_ascii_whitespace()) =>
                            {
                                let _ = child_address(&thead_addr, raw_r, layout, &mut r_ordinal);
                            }
                            BodyChild::Element {
                                name: "tr",
                                attributes: tr_attrs,
                                children: tr_body,
                                at: tr_at,
                                ..
                            } => {
                                let tr_addr =
                                    child_address(&thead_addr, raw_r, false, &mut r_ordinal);
                                if !tr_attrs.is_empty() {
                                    return Err(unsupported(
                                        "html_table_attribute",
                                        "remove attributes from <tr>",
                                        tr_at,
                                    ));
                                }
                                tr_count += 1;
                                if tr_count > 1 {
                                    return Err(unsupported(
                                        "html_table_header",
                                        "<thead> must contain a single header <tr>",
                                        tr_at,
                                    ));
                                }
                                let (cols, addrs) =
                                    parse_tr_cells(tr_body, &tr_addr, "th", &mut budget, tr_at)?;
                                header = cols;
                                thead_th_text_addrs = addrs;
                            }
                            BodyChild::Element { at: bad_at, .. } => {
                                return Err(unsupported(
                                    "html_table_section",
                                    "expected <tr> inside <thead>",
                                    bad_at,
                                ));
                            }
                            BodyChild::Text { .. } => {
                                return Err(unsupported(
                                    "html_table_section",
                                    "remove text outside <tr> in <thead>",
                                    sec_at,
                                ));
                            }
                        }
                    }
                    if tr_count == 0 {
                        return Err(unsupported(
                            "html_table_header",
                            "<thead> must contain one header <tr>",
                            sec_at,
                        ));
                    }
                    let mut seen = BTreeSet::new();
                    for name in &header {
                        if name.is_empty() || !seen.insert(name.as_str()) {
                            return Err(unsupported(
                                "html_table_header",
                                "supply non-empty distinct column names in <thead>",
                                sec_at,
                            ));
                        }
                    }
                }
                BodyChild::Element {
                    name: "tbody",
                    attributes,
                    children,
                    at: sec_at,
                    ..
                } => {
                    let tbody_addr = child_address(&table_addr, raw_sec, false, &mut sec_ordinal);
                    if !attributes.is_empty() {
                        return Err(unsupported(
                            "html_table_attribute",
                            "remove attributes from <tbody>",
                            sec_at,
                        ));
                    }
                    if !saw_thead || saw_tbody {
                        return Err(unsupported(
                            "html_table_section",
                            "supply one <thead> followed by at most one <tbody>",
                            sec_at,
                        ));
                    }
                    saw_tbody = true;
                    let mut r_idx = 0;
                    let mut r_ordinal = 0;
                    while let Some(r_child) = children.child(r_idx)? {
                        let raw_r = r_idx;
                        r_idx += 1;
                        check_cancel(cancel)?;
                        match r_child {
                            BodyChild::Text { text, layout }
                                if text.bytes().all(|b| b.is_ascii_whitespace()) =>
                            {
                                let _ = child_address(&tbody_addr, raw_r, layout, &mut r_ordinal);
                            }
                            BodyChild::Element {
                                name: "tr",
                                attributes: tr_attrs,
                                children: tr_body,
                                at: tr_at,
                                ..
                            } => {
                                let tr_addr =
                                    child_address(&tbody_addr, raw_r, false, &mut r_ordinal);
                                if !tr_attrs.is_empty() {
                                    return Err(unsupported(
                                        "html_table_attribute",
                                        "remove attributes from <tr>",
                                        tr_at,
                                    ));
                                }
                                let (cells, addrs) =
                                    parse_tr_cells(tr_body, &tr_addr, "td", &mut budget, tr_at)?;
                                if cells.len() != header.len() {
                                    return Err(unsupported(
                                        "html_table_width",
                                        "every <tbody> row must match the <thead> column count",
                                        tr_at,
                                    ));
                                }
                                budget.push(&mut rows, cells)?;
                                budget.push(&mut tbody_tr_addrs, tr_addr)?;
                                budget.push(&mut tbody_td_text_addrs, addrs)?;
                            }
                            BodyChild::Element { at: bad_at, .. } => {
                                return Err(unsupported(
                                    "html_table_section",
                                    "expected <tr> inside <tbody>",
                                    bad_at,
                                ));
                            }
                            BodyChild::Text { .. } => {
                                return Err(unsupported(
                                    "html_table_section",
                                    "remove text outside <tr> in <tbody>",
                                    sec_at,
                                ));
                            }
                        }
                    }
                    if rows.is_empty() {
                        return Err(unsupported(
                            "html_table_section",
                            "omit empty <tbody> or include at least one data <tr>",
                            sec_at,
                        ));
                    }
                }
                BodyChild::Element { at: bad_at, .. } => {
                    return Err(unsupported(
                        "html_table_section",
                        "wrap HTML table rows in explicit <thead> and optional <tbody> without <tfoot>, <caption> or <colgroup>",
                        bad_at,
                    ));
                }
                BodyChild::Text { .. } => {
                    return Err(unsupported(
                        "html_table_section",
                        "remove text directly inside <table>",
                        table_at,
                    ));
                }
            }
        }
        if !saw_thead {
            return Err(unsupported(
                "html_table_section",
                "supply a <thead> header row inside <table>",
                table_at,
            ));
        }
        Ok(())
    })?;

    let out = csv::encode_table(&header, &rows, final_lf, limits, cancel)?;

    if bound.excluded.is_some() {
        let marks = html_reader.marks(bytes, limits, cancel)?;
        // Rule indices in `tables::HTML_TO_CSV`:
        // 1: html/table -> csv/table (rewritten)
        // 2: html/other -> csv/record (rewritten, tbody tr)
        // 3: html/other -> excluded (thead, tbody, th, td, thead tr)
        // 4: html/decoded-text -> csv/name (mapped, crossed, thead th text when rows non-empty)
        // 5: html/decoded-text -> csv/field (mapped, tbody td text)
        // 6: html/decoded-text -> excluded (layout whitespace or header-only)
        // 7: html/* -> excluded (document/html/text/token wrapper marks)
        let escaped_keys: Vec<String> = header.iter().map(|k| pointer_segment(k)).collect();
        let mut handled: BTreeSet<&str> = BTreeSet::new();
        handled.insert(table_addr.as_str());
        bound.moved(&format!("/{table_addr}"), "", 1);
        if !rows.is_empty() {
            for (c_idx, text_addrs) in thead_th_text_addrs.iter().enumerate() {
                if let Some(escaped) = escaped_keys.get(c_idx) {
                    for addr in text_addrs {
                        handled.insert(addr.as_str());
                        for r_idx in 0..rows.len() {
                            bound.moved(&format!("/{addr}"), &format!("/{r_idx}/{escaped}"), 4);
                        }
                    }
                }
            }
        }
        for (r_idx, tr_addr) in tbody_tr_addrs.iter().enumerate() {
            handled.insert(tr_addr.as_str());
            bound.moved(&format!("/{tr_addr}"), &format!("/{r_idx}"), 2);
        }
        for (r_idx, row_cells) in tbody_td_text_addrs.iter().enumerate() {
            for (c_idx, text_addrs) in row_cells.iter().enumerate() {
                if let Some(escaped) = escaped_keys.get(c_idx) {
                    for addr in text_addrs {
                        handled.insert(addr.as_str());
                        bound.moved(&format!("/{addr}"), &format!("/{r_idx}/{escaped}"), 5);
                    }
                }
            }
        }
        for mark in &marks.values {
            let addr = mark.address.as_str();
            if handled.contains(addr) {
                continue;
            }
            let rule = match mark.kind {
                "other" => 3,
                "decoded-text" => 6,
                _ => 7,
            };
            bound.exclude_by(&format!("/{addr}"), "normalization-loss", rule);
        }
    }
    Ok(out)
}
