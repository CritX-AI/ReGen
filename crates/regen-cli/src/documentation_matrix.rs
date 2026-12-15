// SPDX-License-Identifier: Apache-2.0
//! A dense row spells one mark per column. Both reading orders use the same checked cells.
use super::{BTreeMap, BTreeSet, Deserialize, Error, Limits, Result, attribute};
use std::fmt::Write;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Axis {
    label: String,
    items: Vec<String>,
    #[serde(default)]
    code: bool,
    #[serde(default, deserialize_with = "groups")]
    groups: Vec<(String, u8)>,
    #[serde(default)]
    hints: BTreeMap<String, String>,
}

// Only an omitted field denotes an ungrouped axis; neither [] nor null does.
fn groups<'de, D: serde::Deserializer<'de>>(
    reader: D,
) -> std::result::Result<Vec<(String, u8)>, D::Error> {
    let groups = Vec::deserialize(reader)?;
    if groups.is_empty() {
        return Err(serde::de::Error::custom("supply at least one group"));
    }
    Ok(groups)
}

#[derive(Clone, Copy)]
struct Group<'a> {
    index: usize,
    name: &'a str,
    size: u8,
    first: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Matrix {
    title: String,
    rows: Axis,
    columns: Axis,
    legend: Vec<(char, String)>,
    #[serde(default, deserialize_with = "symbols")]
    symbols: BTreeMap<char, String>,
    cells: BTreeMap<String, String>,
    #[serde(default)]
    hints: BTreeMap<String, BTreeMap<String, String>>,
}

// Omission keeps the printed marks. An explicit map must cover the entire legend.
fn symbols<'de, D: serde::Deserializer<'de>>(
    reader: D,
) -> std::result::Result<BTreeMap<char, String>, D::Error> {
    let symbols = BTreeMap::deserialize(reader)?;
    if symbols.is_empty() {
        return Err(serde::de::Error::custom(
            "supply one symbol per legend mark",
        ));
    }
    Ok(symbols)
}

fn invalid(message: impl Into<String>) -> Error {
    Error::invalid("docs_matrix", message)
}

fn plain_text(field: impl std::fmt::Display, value: &str, maximum: usize) -> Result<()> {
    if value.len() > maximum {
        return Err(Error::limit(format!(
            "{field} has {} UTF-8 bytes; shorten it to at most {maximum}",
            value.len()
        )));
    }
    if value.is_empty() || value.trim() != value || value.contains(char::is_control) {
        return Err(invalid(format!(
            "supply a nonempty {field} without outer whitespace or control characters"
        )));
    }
    Ok(())
}

// Notes are text, not Markdown or HTML. As in diagram notes, only a
// nonempty pair of backticks denotes code. Preserve unmatched delimiters.
fn hint_html(note: &str) -> String {
    let html = attribute(note);
    if !html.contains('`') {
        return html;
    }
    let mut rest = html.as_str();
    let mut out = String::with_capacity(html.len());
    while let Some((before, tail)) = rest.split_once('`') {
        let Some((literal, after)) = tail.split_once('`') else {
            break;
        };
        out.push_str(before);
        if literal.is_empty() {
            out.push_str("``");
        } else {
            out.push_str("<code>");
            out.push_str(literal);
            out.push_str("</code>");
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

impl Axis {
    fn heading(&self, name: &str) -> String {
        let label = attribute(name);
        if self.code {
            format!("<code>{label}</code>")
        } else {
            label
        }
    }

    fn check(&self, field: &str) -> Result<()> {
        plain_text(field, &self.label, 64)?;
        if self.items.len() > 24 {
            return Err(Error::limit(format!(
                "{field} has {} items; split the matrix into groups of at most 24",
                self.items.len()
            )));
        }
        if self.items.is_empty() {
            return Err(invalid(format!("supply at least one item in {field}")));
        }
        let mut seen = BTreeSet::new();
        for item in &self.items {
            plain_text(field, item, 64)?;
            if !seen.insert(item) {
                return Err(invalid(format!("use distinct item names in {field}")));
            }
        }
        if !self.groups.is_empty() {
            if self.groups.len() > 24 {
                return Err(Error::limit(format!(
                    "{field}.groups has {} groups; use at most 24",
                    self.groups.len()
                )));
            }
            let mut names = BTreeSet::new();
            let mut total = 0;
            for (name, count) in &self.groups {
                plain_text(format_args!("group name in {field}.groups"), name, 64)?;
                if !names.insert(name) {
                    return Err(invalid(format!("use distinct group names in {field}")));
                }
                if *count == 0 {
                    return Err(invalid(format!("use positive counts in {field}.groups")));
                }
                total += usize::from(*count);
            }
            if total != self.items.len() {
                return Err(invalid(format!(
                    "{field}.groups covers {total} items; counts must total {}",
                    self.items.len()
                )));
            }
        }
        for (item, hint) in &self.hints {
            if !seen.contains(item) {
                return Err(invalid(format!(
                    "use only declared {field} items in {field}.hints"
                )));
            }
            plain_text(format_args!("{field} hint for {item}"), hint, 160)?;
        }
        Ok(())
    }

    fn members(&self) -> impl Iterator<Item = (&String, Option<Group<'_>>)> {
        let groups = self
            .groups
            .iter()
            .enumerate()
            .flat_map(|(index, (name, size))| {
                (0..*size).map(move |offset| {
                    Some(Group {
                        index,
                        name,
                        size: *size,
                        first: offset == 0,
                    })
                })
            });
        self.items.iter().zip(groups.chain(std::iter::repeat(None)))
    }
}

pub(super) fn check_size(bytes: u64) -> Result<()> {
    if bytes > 16_384 {
        return Err(Error::limit(format!(
            "regen-matrix fence exceeds 16384 bytes ({bytes} so far); split it into smaller matrices"
        )));
    }
    Ok(())
}

fn column_edge(group: Option<Group<'_>>) -> &'static str {
    if group.is_some_and(|g| g.first && g.index > 0) {
        " class=\"rgm-start\""
    } else {
        ""
    }
}

impl Matrix {
    fn parse(source: &str, limits: &Limits) -> Result<Self> {
        // The native reader checks duplicate keys (including escaped spellings) before map decoding.
        regen_formats::json::Document::parse(source.as_bytes(), limits)?;
        let matrix: Self = serde_json::from_str(source).map_err(|error| {
            invalid(format!(
                "check title, rows, columns, legend, cells, optional symbols, axis groups and hints at line {}, column {} against the matrix format",
                error.line(), error.column()
            ))
        })?;
        plain_text("title", &matrix.title, 64)?;
        matrix.rows.check("rows")?;
        matrix.columns.check("columns")?;
        for (row, hints) in &matrix.hints {
            if !matrix.rows.items.contains(row) {
                return Err(invalid("use only declared row names in hints"));
            }
            for (column, hint) in hints {
                if !matrix.columns.items.contains(column) {
                    return Err(invalid(format!(
                        "use only declared column names in hints for row {row}"
                    )));
                }
                plain_text(
                    format_args!("hint for row {row}, column {column}"),
                    hint,
                    240,
                )?;
            }
        }
        if matrix.legend.len() > 8 {
            return Err(Error::limit(format!(
                "legend has {} entries; reduce it to at most 8",
                matrix.legend.len()
            )));
        }
        if matrix.legend.is_empty() {
            return Err(invalid("supply at least one legend entry"));
        }
        let mut marks = BTreeSet::new();
        let mut meanings = BTreeSet::new();
        for (mark, meaning) in &matrix.legend {
            plain_text("legend description", meaning, 64)?;
            if !(mark.is_ascii_alphanumeric() || *mark == '-')
                || !marks.insert(*mark)
                || !meanings.insert(meaning)
            {
                return Err(invalid(
                    "give each legend entry a distinct ASCII letter, digit or hyphen and a distinct description",
                ));
            }
        }
        if !matrix.symbols.is_empty() {
            if !matrix.symbols.keys().eq(marks.iter()) {
                return Err(invalid("use exactly the legend marks as keys in symbols"));
            }
            let mut used = BTreeSet::new();
            for (mark, symbol) in &matrix.symbols {
                if !matches!(
                    symbol.as_str(),
                    "right" | "right-filled" | "align-middle" | "dash"
                ) || !used.insert(symbol)
                {
                    return Err(invalid(format!(
                        "symbols.{mark}: choose a distinct symbol from right, right-filled, align-middle and dash"
                    )));
                }
            }
        }
        let width = matrix.columns.items.len();
        for (i, row) in matrix.rows.items.iter().enumerate() {
            let n = i + 1;
            let cells = matrix.cells.get(row).ok_or_else(|| {
                invalid(format!("cells is missing row {n}; add one mark per column"))
            })?;
            if cells.chars().count() != width {
                return Err(invalid(format!(
                    "cells row {n} needs exactly {width} marks in column order"
                )));
            }
            if let Some(column) = cells.chars().position(|mark| !marks.contains(&mark)) {
                return Err(invalid(format!(
                    "cells row {n}, column {}: use a mark from the legend",
                    column + 1
                )));
            }
        }
        if matrix.cells.len() != matrix.rows.items.len() {
            return Err(invalid("remove undeclared row names from cells"));
        }
        Ok(matrix)
    }

    fn hints_for(&self, row: &str, column: &str, mark: char) -> [Option<&str>; 3] {
        let note = self.hints.get(row).and_then(|hints| hints.get(column));
        if mark == '-' {
            return [None, None, note.map(String::as_str)];
        }
        let row = self.rows.hints.get(row);
        let column = self.columns.hints.get(column).filter(|h| Some(*h) != row);
        let note = note.filter(|h| Some(*h) != row && Some(*h) != column);
        [row, column, note].map(|h| h.map(String::as_str))
    }

    fn render(&self, scope: &str) -> std::result::Result<String, std::fmt::Error> {
        let mode = if self.symbols.is_empty() {
            ""
        } else {
            " data-symbols"
        };
        let mut html = format!(
            "<figure class=\"regen-matrix\" id=\"{scope}\"{mode}><figcaption id=\"{scope}-title\">{}</figcaption><div class=\"rgm-key\">",
            attribute(&self.title)
        );
        let mut legend = Vec::with_capacity(self.legend.len());
        for (i, (mark, meaning)) in self.legend.iter().enumerate() {
            let meaning = attribute(meaning);
            let symbol = self.symbols.get(mark);
            if let Some(symbol) = symbol {
                write!(html, "<span><b data-rgm=\"{symbol}\"></b> ")?;
            } else {
                write!(html, "<span><b data-rgm=\"{i}\">{mark}</b> ")?;
            }
            write!(
                html,
                "<span id=\"{scope}-key-{mark}\">{meaning}</span></span>"
            )?;
            legend.push((*mark, symbol, meaning));
        }
        let rows = attribute(&self.rows.label);
        let columns = attribute(&self.columns.label);
        write!(
            html,
            "</div><div class=\"rgm-scroll\" tabindex=\"0\" role=\"region\" aria-labelledby=\"{scope}-title\"><table aria-labelledby=\"{scope}-title {scope}-rows {scope}-columns\">"
        )?;
        let width = if self.rows.groups.is_empty() { 1 } else { 2 };
        let column_groups = !self.columns.groups.is_empty();
        if column_groups {
            write!(html, "<colgroup span=\"{width}\"></colgroup>")?;
            for (_, size) in &self.columns.groups {
                write!(html, "<colgroup span=\"{size}\"></colgroup>")?;
            }
        }
        let height = if column_groups { 3 } else { 2 };
        write!(
            html,
            "<thead><tr><th id=\"{scope}-rows\" class=\"rgm-rows\" rowspan=\"{height}\" colspan=\"{width}\" aria-label=\"{rows} (rows)\">{rows}</th>\
             <th id=\"{scope}-columns\" class=\"rgm-columns\" colspan=\"{}\" aria-label=\"{columns} (columns)\"><span>{columns}</span></th></tr><tr>",
            self.columns.items.len()
        )?;
        if column_groups {
            for (g, (name, size)) in self.columns.groups.iter().enumerate() {
                write!(
                    html,
                    "<th id=\"{scope}-cg{g}\" scope=\"colgroup\" colspan=\"{size}\"><span>{}</span></th>",
                    attribute(name)
                )?;
            }
            html.push_str("</tr><tr>");
        }
        let headings: Vec<_> = self
            .columns
            .members()
            .map(|(name, group)| (self.columns.heading(name), group))
            .collect();
        for (c, (heading, group)) in headings.iter().enumerate() {
            let edge = column_edge(*group);
            write!(
                html,
                "<th id=\"{scope}-c{c}\"{edge} scope=\"col\"><span>{heading}</span></th>"
            )?;
        }
        html.push_str("</tr></thead><tbody>");
        let mut text = format!("<div class=\"rgm-text\"><p>{rows} by {columns}</p><dl>");
        // Both views refer to the same numbered definitions, in first-use order.
        let mut notes = Vec::new();
        let mut numbers = BTreeMap::new();
        let mut references = Vec::with_capacity(headings.len());
        for (r, (row, group)) in self.rows.members().enumerate() {
            let name = self.rows.heading(row);
            if group.is_some_and(|g| g.first && g.index > 0) {
                html.push_str("</tbody><tbody>");
            }
            html.push_str("<tr>");
            text.push_str("<dt>");
            if let Some(g) = group {
                let label = attribute(g.name);
                if g.first {
                    write!(
                        html,
                        "<th id=\"{scope}-rg{}\" scope=\"rowgroup\" rowspan=\"{}\"><span>{label}</span></th>",
                        g.index, g.size
                    )?;
                }
                write!(text, "{label}: ")?;
            }
            write!(html, "<th id=\"{scope}-r{r}\" scope=\"row\">{name}</th>")?;
            write!(text, "{name}</dt>")?;
            let cells = self.cells.get(row).ok_or(std::fmt::Error)?;
            references.clear();
            for (c, ((mark, column), (_, col_group))) in cells
                .chars()
                .zip(&self.columns.items)
                .zip(&headings)
                .enumerate()
            {
                let (i, (_, symbol, meaning)) = legend
                    .iter()
                    .enumerate()
                    .find(|(_, (key, _, _))| *key == mark)
                    .ok_or(std::fmt::Error)?;
                let edge = column_edge(*col_group);
                if let Some(symbol) = symbol {
                    write!(html, "<td data-rgm=\"{symbol}\"")?;
                } else {
                    write!(html, "<td data-rgm=\"{i}\"")?;
                }
                write!(html, "{edge} aria-labelledby=\"")?;
                if let Some(g) = group {
                    write!(html, "{scope}-rg{} ", g.index)?;
                }
                write!(html, "{scope}-r{r} ")?;
                if let Some(g) = col_group {
                    write!(html, "{scope}-cg{} ", g.index)?;
                }
                write!(html, "{scope}-c{c} {scope}-key-{mark}\"")?;
                let refs = self.hints_for(row, column, mark).map(|hint| {
                    hint.map(|value| {
                        *numbers.entry(value).or_insert_with(|| {
                            notes.push(value);
                            notes.len()
                        })
                    })
                });
                let mut ids = refs.iter().flatten();
                if let Some(n) = ids.next() {
                    write!(html, " aria-describedby=\"{scope}-n{n}")?;
                    for n in ids {
                        write!(html, " {scope}-n{n}")?;
                    }
                    html.push('"');
                }
                // Without the stylesheet, show the status itself instead of an empty cell.
                if symbol.is_some() {
                    write!(html, ">{meaning}</td>")?;
                } else {
                    write!(html, ">{mark}</td>")?;
                }
                references.push(refs);
            }
            html.push_str("</tr>");
            for (mark, _, meaning) in &legend {
                let mut first = true;
                let mut previous = None;
                for (_, ((heading, group), refs)) in cells
                    .chars()
                    .zip(headings.iter().zip(&references))
                    .filter(|(cell, _)| cell == mark)
                {
                    if first {
                        write!(text, "<dd>{meaning}: ")?;
                        first = false;
                    } else if previous != group.map(|g| g.index) {
                        text.push_str("; ");
                    } else {
                        text.push_str(", ");
                    }
                    if let Some(g) = group.filter(|g| previous != Some(g.index)) {
                        write!(text, "<b>{}:</b> ", attribute(g.name))?;
                        previous = Some(g.index);
                    }
                    text.push_str(heading);
                    let mut numbers = refs.iter().flatten();
                    if let Some(n) = numbers.next() {
                        write!(text, " [{n}")?;
                        for n in numbers {
                            write!(text, ", {n}")?;
                        }
                        text.push(']');
                    }
                }
                if !first {
                    text.push_str("</dd>");
                }
            }
        }
        html.push_str("</tbody></table></div>");
        html.push_str(&text);
        html.push_str("</dl>");
        if !notes.is_empty() {
            html.push_str("<ol class=\"rgm-notes\">");
            for (n, note) in (1..).zip(notes) {
                write!(html, "<li id=\"{scope}-n{n}\">{}</li>", hint_html(note))?;
            }
            html.push_str("</ol>");
        }
        html.push_str("</div></figure>\n");
        Ok(html)
    }
}

pub(super) fn fragment(
    source: &str,
    scope: &str,
    limits: &Limits,
    layout: bool,
) -> Result<Vec<u8>> {
    let matrix = Matrix::parse(source, limits)?;
    if !layout {
        return Ok(Vec::new());
    }
    matrix
        .render(scope)
        .map(String::into_bytes)
        .map_err(|std::fmt::Error| Error::missing("validated matrix cell or legend entry"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format_cli;

    const SMALL: &str = r#"{"title":"Build","rows":{"label":"OS","items":["BSD"]},"columns":{"label":"Target","items":["Arm","x86"]},"legend":[["Y","Available"],["-","Absent"]],"cells":{"BSD":"Y-"}}"#;

    #[test]
    fn invalid_coordinates_never_render_as_absent() {
        for (old, new) in [
            ("\"Arm\",\"x86\"", "\"Arm\",\"Arm\""),
            ("[\"BSD\"]", "[\"BSD\",\"BSD\"]"),
            ("[\"BSD\"]", "[]"),
            ("\"BSD\":\"Y-\"", ""),
            ("\"BSD\":\"Y-\"", "\"BSD\":\"Y-\",\"Other\":\"--\""),
            ("\"Y-\"", "\"Y\""),
            ("\"Y-\"", "\"Y--\""),
            ("\"Y-\"", "\"Y?\""),
            ("\"-\",\"Absent\"", "\"Y\",\"Absent\""),
            ("\"Absent\"", "\"Available\""),
            ("\"Available\"", "\"\\n\""),
            ("\"Build\"", "\" Build\""),
            ("\"Build\"", "null"),
            ("\"Build\"", "\"Build\",\"extra\":true"),
        ] {
            let source = SMALL.replace(old, new);
            assert!(
                matches!(fragment(&source, "example", &Limits::bounded(), false),
                Err(e) if e.code == "docs_matrix"),
                "{source}"
            );
        }
        let repeated = SMALL.replace("\"Y-\"", r#""Y-","B\u0053D":"--""#);
        assert!(
            matches!(Matrix::parse(&repeated, &Limits::bounded()), Err(e) if e.code == "duplicate_key")
        );
        assert!(Matrix::parse("{", &Limits::bounded()).is_err());
    }

    const HINTS: &str = r#"{
        "title":"Build",
        "rows":{"label":"OS","items":["BSD"],"hints":{"BSD":"Host tools"}},
        "columns":{"label":"Target","items":["Arm","x86","GPU","DSP"],
            "hints":{"Arm":"Cross compiler","x86":"Host tools","GPU":"Driver"}},
        "legend":[["Y","Available"],["-","Absent"]],
        "cells":{"BSD":"YY--"},
        "hints":{"BSD":{"Arm":"Use <sdk> & \"tools\"","x86":"Host tools","GPU":"No backend"}}
    }"#;

    #[test]
    fn symbols_require_a_complete_unambiguous_key_before_layout() {
        for symbols in [
            "null",
            "{}",
            r#"{"Y":"right"}"#,
            r#"{"Y":"right","N":"dash"}"#,
            r#"{"Y":"right","-":"dash","N":"align-middle"}"#,
            r#"{"Y":"right","-":"right"}"#,
            r#"{"Y":"right\" onclick=\"alert(1)","-":"dash"}"#,
            r#"{"Y":"<svg/>","-":"dash"}"#,
        ] {
            let source = SMALL.replace("\"Build\"", &format!("\"Build\",\"symbols\":{symbols}"));
            assert!(
                matches!(fragment(&source, "m", &Limits::bounded(), false),
                    Err(e) if e.code == "docs_matrix"),
                "{symbols}"
            );
        }
    }

    #[test]
    fn groups_partition_each_axis_before_layout() -> Result<()> {
        let limits = Limits::bounded();
        let grouped =
            |groups: &str| SMALL.replace("\"Target\"", &format!("\"Target\",\"groups\":{groups}"));
        for groups in [
            "null",
            "[]",
            "{}",
            r#"[["A"]]"#,
            r#"[["A",2,true]]"#,
            r#"[["A","2"]]"#,
            r#"[["A",2.0]]"#,
            r#"[["A",true]]"#,
            r#"[["A",-1],["B",3]]"#,
            r#"[["A",0],["B",2]]"#,
            r#"[["A",1]]"#,
            r#"[["A",3]]"#,
            r#"[["A",18446744073709551615]]"#,
            r#"[["A",1],["\u0041",1]]"#,
            r#"[["",2]]"#,
            r#"[[" A",2]]"#,
            r#"[["A\nB",2]]"#,
        ] {
            assert!(
                matches!(fragment(&grouped(groups), "m", &limits, false),
                    Err(e) if e.code == "docs_matrix"),
                "{groups}"
            );
        }
        let name = "é".repeat(32);
        fragment(&grouped(&format!(r#"[["{name}",2]]"#)), "m", &limits, true)?;
        let over = grouped(&format!(r#"[["{name}!",2]]"#));
        assert!(matches!(fragment(&over, "m", &limits, false),
            Err(e) if e.code == "limit_exceeded"
                && e.message.contains("group name in columns.groups has 65 UTF-8 bytes")
                && e.message.contains("at most 64")));
        let many = serde_json::json!(vec![("A", 1); 25]);
        for (label, axis) in [("OS", "rows"), ("Target", "columns")] {
            let source = SMALL.replace(
                &format!(r#""{label}""#),
                &format!(r#""{label}","groups":{many}"#),
            );
            assert!(matches!(fragment(&source, "m", &limits, false),
                Err(e) if e.code == "limit_exceeded"
                    && e.message.contains(&format!("{axis}.groups has 25 groups"))
                    && e.message.contains("at most 24")));
        }
        Ok(())
    }

    #[test]
    fn groups_survive_status_order_and_escaping() -> Result<(), Box<dyn std::error::Error>> {
        let source = HINTS
            .replace("\"OS\"", r#""OS","groups":[["<Host>",1]]"#)
            .replace("\"Target\"", r#""Target","groups":[["A&B",1],["Other",3]]"#);
        let html = String::from_utf8(fragment(&source, "m", &Limits::bounded(), true)?)?;
        assert!(html.contains("m-rg0 m-r0 m-cg1 m-c2 m-key--\" aria-describedby=\"m-n4\""));
        assert!(html.contains("<dt>&lt;Host&gt;: BSD</dt>"));
        assert!(html.contains("Available: <b>A&amp;B:</b> Arm [1, 2, 3]; <b>Other:</b> x86 [1]"));
        assert!(html.contains("Absent: <b>Other:</b> GPU [4], DSP"));
        assert!(!html.contains("<Host>"));
        Ok(())
    }

    #[test]
    fn both_views_share_only_applicable_notes() -> Result<(), Box<dyn std::error::Error>> {
        let html = String::from_utf8(fragment(HINTS, "m", &Limits::bounded(), true)?)?;
        assert!(html.contains("m-r0 m-c0 m-key-Y\" aria-describedby=\"m-n1 m-n2 m-n3\""));
        assert!(html.contains("m-r0 m-c1 m-key-Y\" aria-describedby=\"m-n1\""));
        assert!(html.contains("m-r0 m-c2 m-key--\" aria-describedby=\"m-n4\""));
        assert!(html.contains("m-r0 m-c3 m-key--\">-</td>"));
        assert!(html.contains("Available: Arm [1, 2, 3], x86 [1]"));
        assert!(html.contains("Absent: GPU [4], DSP"));
        assert_eq!(html.matches("Host tools").count(), 1);
        assert!(html.contains("id=\"m-n2\">Cross compiler</li>"));
        assert!(html.contains("id=\"m-n3\">Use &lt;sdk&gt; &amp; &quot;tools&quot;</li>"));
        assert!(html.contains("id=\"m-n4\">No backend</li>"));
        assert!(!html.contains("Driver"));
        let injection = HINTS.replace("Host tools", "</li><script>alert(1)</script>");
        let html = String::from_utf8(fragment(&injection, "m", &Limits::bounded(), true)?)?;
        assert!(!html.contains("<script>"));
        assert!(html.contains("&lt;/li&gt;&lt;script&gt;"));
        Ok(())
    }

    #[test]
    fn reject_orphan_and_invalid_notes_before_layout() {
        for (old, new) in [
            ("\"BSD\":\"Host tools\"", "\"Other\":\"Host tools\""),
            ("\"GPU\":\"Driver\"", "\"Other\":\"Driver\""),
            ("\"BSD\":{", "\"Other\":{"),
            ("\"GPU\":\"No backend\"", "\"Other\":\"No backend\""),
            ("\"No backend\"", "null"),
            ("Cross compiler", " "),
            ("Host tools", "bad\\ttext"),
            ("No backend", "bad\\u007ftext"),
        ] {
            let source = HINTS.replace(old, new);
            assert!(
                matches!(fragment(&source, "m", &Limits::bounded(), false),
                    Err(e) if e.code == "docs_matrix"),
                "{source}"
            );
        }
    }

    #[test]
    fn notation_keeps_literal_delimiters_and_escapes_markup() {
        assert_eq!(
            hint_html("Use `--to <html>` & `` or `unfinished"),
            "Use <code>--to &lt;html&gt;</code> &amp; `` or `unfinished"
        );
    }

    #[test]
    fn hint_limits_count_utf8_bytes() -> Result<()> {
        for (original, maximum) in [("Host tools", 160), ("Driver", 160), ("No backend", 240)] {
            let value = "é".repeat(maximum / 2);
            let limits = Limits::bounded();
            fragment(&HINTS.replace(original, &value), "m", &limits, true)?;
            let over = HINTS.replace(original, &format!("{value}!"));
            assert!(matches!(fragment(&over, "m", &limits, false),
                Err(e) if e.code == "limit_exceeded" && e.message.contains(&maximum.to_string())));
        }
        Ok(())
    }

    #[test]
    fn inclusive_matrix_bounds() -> Result<(), Box<dyn std::error::Error>> {
        let limits = Limits::bounded();
        let data = |size: usize, marks: usize, title: &str| {
            let names: Vec<_> = (0..size).map(|i| i.to_string()).collect();
            let cells: BTreeMap<_, _> = names.iter().map(|name| (name, "1".repeat(size))).collect();
            let legend: Vec<_> = (0..marks)
                .map(|i| (i.to_string(), format!("Level {i}")))
                .collect();
            serde_json::json!({"title":title,"rows":{"label":"Row","items":names},
                "columns":{"label":"Column","items":names},"legend":legend,"cells":cells})
            .to_string()
        };
        assert!(matches!(
            Matrix::parse(&data(1, 0, "A"), &limits),
            Err(e) if e.code == "docs_matrix" && e.message.contains("legend entry")
        ));
        let maximum = data(24, 8, &"é".repeat(32));
        let html = String::from_utf8(fragment(&maximum, "test", &limits, true)?)?;
        assert_eq!(html.matches("<td ").count(), 24 * 24);
        let mut grouped: serde_json::Value = serde_json::from_str(&maximum)?;
        let groups: Vec<_> = (0..24).map(|i| (format!("Group {i}"), 1)).collect();
        for axis in ["rows", "columns"] {
            grouped
                .get_mut(axis)
                .and_then(serde_json::Value::as_object_mut)
                .ok_or("missing test axis")?
                .insert("groups".into(), serde_json::json!(groups));
        }
        let html = String::from_utf8(fragment(&grouped.to_string(), "m", &limits, true)?)?;
        assert!(html.contains("m-rg23 m-r23 m-cg23 m-c23 m-key-1"));
        for source in [
            data(25, 1, "A"),
            data(1, 9, "A"),
            data(1, 2, &"é".repeat(33)),
        ] {
            assert!(
                matches!(Matrix::parse(&source, &limits), Err(e) if e.code == "limit_exceeded")
            );
        }
        Ok(())
    }

    fn mentions_feature(hint: &str, feature: &str) -> bool {
        // A --via list names formats, not the features that enable them.
        let text = match hint.trim_start_matches('`').strip_prefix("--via ") {
            Some(via) => via.split_once('.').map_or("", |(_, note)| note),
            None => hint,
        };
        text.split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
            .any(|word| word == feature || (feature == "xml" && word == "xhtml"))
    }

    #[test]
    fn convert_matrix_covers_the_cli_population() -> Result<(), Box<dyn std::error::Error>> {
        let source = include_str!("../../../docs/convert.md")
            .split_once("```regen-matrix\n")
            .and_then(|(_, tail)| tail.split_once("\n```"))
            .ok_or("missing Convert matrix")?
            .0;
        let matrix = Matrix::parse(source, &Limits::bounded())?;
        for (mark, symbol, meaning) in [
            ('D', "right", "Direct"),
            ('C', "right-filled", "Chain"),
            ('N', "align-middle", "Normalize"),
            ('-', "dash", "No listed route"),
        ] {
            assert_eq!(matrix.symbols.get(&mark).map(String::as_str), Some(symbol));
            assert!(
                matrix
                    .legend
                    .iter()
                    .any(|(key, label)| *key == mark && label == meaning)
            );
        }
        let optional: BTreeMap<_, _> = format_cli::FEATURE_FORMATS.iter().copied().collect();
        // Only profiles with a different-format partner need an axis. Keep the
        // optional names even in builds without their adapter declarations.
        let all: BTreeSet<_> = regen_formats::route::Route::checked()
            .flat_map(|route| {
                let (_, from, to) = route.key();
                [from, to]
            })
            .filter_map(format_cli::format_name)
            .chain(optional.keys().copied())
            .collect();
        for axis in [&matrix.rows, &matrix.columns] {
            assert_eq!(
                axis.items
                    .iter()
                    .map(String::as_str)
                    .collect::<BTreeSet<_>>(),
                all
            );
        }
        // Compare both directions, including negative space. Several named conversions can
        // share one cell; same-profile is the diagonal operation, even for JSON records.
        let actual: BTreeSet<_> = format_cli::available_conversions()
            .filter(|(route, _, from, to)| from != to || route.key().0 == "same-profile")
            .map(|(_, _, from, to)| (from, to))
            .collect();
        for (row, cells) in &matrix.cells {
            for (column, mark) in matrix.columns.items.iter().zip(cells.chars()) {
                let (from, to) = (row.as_str(), column.as_str());
                let supported = actual.contains(&(from, to));
                let via_note = matrix
                    .hints
                    .get(row)
                    .and_then(|notes| notes.get(column))
                    .and_then(|note| note.split('.').next())
                    .and_then(|first| first.trim_matches('`').strip_prefix("--via "));
                assert_eq!(via_note.is_some(), mark == 'C', "{from} to {to}");
                if mark != '-' {
                    // Check intermediate readers even if both endpoints ship by default.
                    let hints = matrix.hints_for(from, to, mark);
                    let formats = [from, to]
                        .into_iter()
                        .chain(via_note.into_iter().flat_map(|via| via.split(',')));
                    for feature in formats.filter_map(|name| optional.get(name).copied()) {
                        assert!(
                            hints
                                .iter()
                                .flatten()
                                .any(|hint| mentions_feature(hint, feature)),
                            "{from} to {to}: missing feature {feature}"
                        );
                    }
                }
                if !supported
                    && (format_cli::profile(from).is_err()
                        || format_cli::profile(to).is_err()
                        || (from == "reqif" && to == "toml" && !cfg!(feature = "rst")))
                {
                    continue;
                }
                let path = regen_formats::route::chain::Chain::select(
                    format_cli::profile(from)?,
                    format_cli::profile(to)?,
                );
                // Both endpoints can be built in even though a middle reader is absent.
                // The all-features run checks the exact intermediate list for these cells.
                if !supported
                    && path.is_none()
                    && via_note.is_some_and(|via| {
                        via.split(',').any(|name| {
                            optional.contains_key(name) && format_cli::profile(name).is_err()
                        })
                    })
                {
                    continue;
                }
                let expected = match (supported, from == to) {
                    (true, true) => 'N',
                    (true, false) => 'D',
                    (false, _) if path.is_some() => 'C',
                    _ => '-',
                };
                assert_eq!(mark, expected, "{from} to {to}");
                if let Some(chain) = path {
                    let via = chain
                        .via()
                        .map(format_cli::format_name)
                        .collect::<Option<Vec<_>>>()
                        .ok_or("unlisted intermediate")?
                        .join(",");
                    assert_eq!(via_note, Some(via.as_str()), "{from} to {to}");
                }
            }
        }
        Ok(())
    }
}
