// SPDX-License-Identifier: Apache-2.0
//! Docutils markup shares the AsciiDoc adapter's block tree and peer codecs.
//! No intermediate spelling, directive execution or resource fetching.
use super::*;

const ADORN: &[u8] = b"=-~^\"'";
const TESTS: &[HeldBy] = &[HeldBy {
    test: "rst_markup_roundtrips",
    file: "crates/regen-cli/tests/support/chains.rs",
    corpus: "Docutils blocks, original UTF-8 ranges, checked inverses and refusals",
}];

const fn stop(source: &'static [&'static str], code: &'static str, when: &'static str) -> Rule {
    Rule {
        source: Some(source),
        ..refused(code, when)
    }
}

#[cfg(feature = "html-convert")]
const fn spelling(kind: &'static [&'static str], when: &'static str) -> Rule {
    Rule {
        universe: "typed_values",
        source: Some(kind),
        when,
        effect: Effect::Excluded,
    }
}

// CommonMark and RST use normalized block addresses for these adapters,
// including labeled admonitions and tight list items.
macro_rules! adapter {
    ($a:ident, $b:ident, $from:literal, $to:literal, $law:literal,
     [$($extra:expr),* $(,)?], $(($x:literal,$y:literal)),* $(,)?) => {
        Adapter {
            id: concat!($from,"-to-",$to,"-checked"),
            source: Profile::$a, target: Profile::$b,
            rules: &[
                mapped(&[],&[],""),
                mapped(&[$from,"occurrences"],&[$to,"occurrences"],""),
                mapped(&[$from,"heading"],&[$to,"heading"],""),
                mapped(&[$from,"list"],&[$to,"list"],""),
                mapped(&[$from,"strong"],&[$to,"strong"],""),
                mapped(&[$from,"attribute"],&[$to,"attribute"],""),
                mapped(&[$from,"decoded-text"],&[$to,"decoded-text"],""),
                $(mapped(&[$from,$x], &[$to,$y], concat!($x," to ",$y)),)*
                $($extra,)*
                refused("rst_directive","directive, option or target"),
                refused("rst_inline","unsupported inline construct"),
                refused("rst_structure","invalid block structure"),
                refused("rst_table","unsupported table shape"),
                refused("rst_unrepresentable","target changes authored values"),
                refused("rst_markup_peer","unsupported peer construct"),
                SPELLING[0], SPELLING[1], SPELLING[2],
            ],
            round_trip: Some(RoundTrip {
                inverse: concat!($to,"-to-",$from,"-checked"),
                preformatted: $law, otherwise: $law, except: "",
            }),
            held_by: TESTS,
        }
    };
}
macro_rules! blocks_adapter {
    ($a:ident,$b:ident,$from:literal,$to:literal,$law:literal,$extra:tt $(,$table:literal)* $(,)?) => {
        adapter!($a,$b,$from,$to,$law,$extra,("paragraph","paragraph"),("block-quote","block-quote"),
            ("admonition","admonition"),("code-block","code-block"),("list-item","list-item"),
            ("emphasis","emphasis"),("link-use","link-use"),("image","image"),
            ("code-span","code-span"),("thematic-break","thematic-break") $(,($table,$table))*)
    }
}
const BLOCKS: &[Adapter] = &[
    blocks_adapter!(
        Rst,
        CommonMark,
        "rst",
        "commonmark",
        "rst-values",
        [
            stop(
                &["rst", "table"],
                "rst_commonmark_table",
                "convert tables via HTML"
            ),
            stop(
                &["rst", "table-section"],
                "rst_table_section",
                "invalid header section"
            ),
            stop(
                &["rst", "table-row"],
                "rst_table_row",
                "inconsistent column count"
            ),
            stop(
                &["rst", "table-cell"],
                "rst_table_cell",
                "empty pipe header"
            )
        ]
    ),
    blocks_adapter!(CommonMark, Rst, "commonmark", "rst", "document-values", []),
    blocks_adapter!(
        Rst,
        AsciiDoc,
        "rst",
        "asciidoc",
        "rst-values",
        [
            refused("asciidoc_*", "invalid AsciiDoc syntax"),
            refused("rst_table_*", "invalid table component")
        ],
        "table",
        "table-section",
        "table-row",
        "table-cell"
    ),
    blocks_adapter!(
        AsciiDoc,
        Rst,
        "asciidoc",
        "rst",
        "asciidoc-values",
        [
            stop(
                &["asciidoc", "hard-break"],
                "rst_hard_break",
                "no inline RST line break"
            ),
            refused("asciidoc_*", "invalid AsciiDoc syntax"),
            refused("rst_table_*", "invalid table component")
        ],
        "table",
        "table-section",
        "table-row",
        "table-cell"
    ),
    #[cfg(feature = "html-convert")]
    adapter!(
        Rst,
        Html,
        "rst",
        "html",
        "rst-values",
        [
            refused("rst_table_*", "invalid table component"),
            refused("html_xhtml_*", "invalid HTML body structure"),
        ],
        ("paragraph", "p"),
        ("block-quote", "blockquote"),
        ("admonition", "div"),
        ("code-block", "pre"),
        ("list-item", "li"),
        ("emphasis", "em"),
        ("link-use", "a"),
        ("image", "img"),
        ("code-span", "code"),
        ("thematic-break", "hr"),
        ("table", "table"),
        ("table-section", "other"),
        ("table-row", "other"),
        ("table-cell", "other")
    ),
    #[cfg(feature = "html-convert")]
    adapter!(
        Html,
        Rst,
        "html",
        "rst",
        "document-values",
        [
            spelling(&["html", "document"], "DOM document wrapper"),
            spelling(&["html", "html"], "synthetic HTML root"),
            spelling(&["html", "text"], "lexical HTML text token"),
            spelling(&["html", "token"], "lexical HTML tag token"),
            stop(
                &["html", "br"],
                "rst_hard_break",
                "no inline RST line break"
            ),
            stop(&["html", "script"], "rst_html_script", "active content"),
            stop(&["html", "style"], "rst_html_style", "style element"),
            stop(
                &["html", "span"],
                "rst_html_span",
                "unsupported inline wrapper"
            ),
            stop(
                &["html", "foreign"],
                "rst_html_foreign",
                "non-HTML namespace"
            ),
            stop(&["html", "comment"], "rst_html_comment", "HTML comment"),
            refused("rst_table_*", "invalid table component"),
            refused("html_xhtml_*", "invalid HTML body structure")
        ],
        ("p", "paragraph"),
        ("blockquote", "block-quote"),
        ("div", "admonition"),
        ("pre", "code-block"),
        ("li", "list-item"),
        ("em", "emphasis"),
        ("a", "link-use"),
        ("img", "image"),
        ("code", "code-span"),
        ("hr", "thematic-break"),
        ("table", "table"),
        ("other", "table-section"),
        ("other", "table-row"),
        ("other", "table-cell")
    ),
];

pub(crate) fn tables() -> &'static [Adapter] {
    BLOCKS
}

fn structure(at: usize) -> Error {
    unsupported(
        "rst_structure",
        "check section underlines, list markers and block indentation",
        at,
    )
}
fn inline_error(at: usize) -> Error {
    unsupported(
        "rst_inline",
        "use plain text, emphasis, strong, inline literals or explicit links",
        at,
    )
}
fn unrepresentable(at: usize) -> Error {
    unsupported(
        "rst_unrepresentable",
        "choose a target that preserves this block and all its attributes",
        at,
    )
}
fn peer(err: Error) -> Error {
    if err.disposition == regen_core::contracts::Disposition::Unsupported
        && !err.code.starts_with("rst_")
    {
        err.with_code("rst_markup_peer")
    } else {
        err
    }
}
fn safe_url(s: &str) -> bool {
    !s.is_empty()
        && !s.contains(['<', '>', '`', '\\'])
        && !s.chars().any(|c| c.is_whitespace() || c.is_control())
        && (!s.contains(':')
            || ["https://", "http://", "mailto:"]
                .iter()
                .any(|p| s.starts_with(p)))
}
fn text_node(s: &str, at: usize) -> Inline {
    Inline::Text {
        text: s.to_owned(),
        span: at..at + s.len(),
    }
}

fn inlines(line: Line<'_>, budget: &mut Budget<'_>) -> Result<Vec<Inline>> {
    let mut result = Vec::new();
    let mut rest = line.text;
    while !rest.is_empty() {
        budget.unit()?;
        let at = line.end - rest.len();
        let delim = ["``", "`", "**", "*"]
            .into_iter()
            .find(|d| rest.starts_with(d));
        let Some(open) = delim else {
            let len = rest.find(['*', '`']).unwrap_or(rest.len());
            let (s, next) = rest.split_at(len);
            if s.contains(['|', '\\'])
                || s.contains("]_")
                || s.split_whitespace()
                    .any(|w| w.trim_end_matches(['.', ',', ';', ')']).ends_with('_'))
            {
                return Err(inline_error(at));
            }
            budget.scalar(s.len(), "RST text")?;
            budget.push(&mut result, text_node(s, at))?;
            rest = next;
            continue;
        };
        let body = rest.strip_prefix(open).ok_or_else(|| inline_error(at))?;
        let close = if open == "`" { "`_" } else { open };
        let (inner, next) = body.split_once(close).ok_or_else(|| inline_error(at))?;
        let span = at..line.end - next.len();
        if inner.is_empty()
            || inner.trim() != inner
            || next.starts_with(char::is_alphanumeric)
            || line
                .text
                .get(..at - line.start)
                .is_some_and(|s| s.ends_with(char::is_alphanumeric))
        {
            return Err(inline_error(at));
        }
        let start = at + open.len();
        let value = match open {
            "``" => Inline::Code {
                text: inner.to_owned(),
                span,
            },
            "`" => {
                let (label, url) = inner
                    .strip_suffix('>')
                    .and_then(|s| s.rsplit_once(" <"))
                    .ok_or_else(|| inline_error(at))?;
                if !safe_url(url) || label.is_empty() || label.contains(['`', '*', '|', '\\']) {
                    return Err(inline_error(at));
                }
                Inline::Link {
                    url: url.to_owned(),
                    title: String::new(),
                    children: vec![text_node(label, start)],
                    span,
                }
            }
            _ => {
                if inner.contains(['*', '`', '|', '\\']) {
                    return Err(inline_error(at));
                }
                let children = vec![text_node(inner, start)];
                if open == "**" {
                    Inline::Strong { children, span }
                } else {
                    Inline::Emphasis { children, span }
                }
            }
        };
        budget.push(&mut result, value)?;
        rest = next;
    }
    Ok(result)
}

fn indent(line: Line<'_>) -> usize {
    line.text.len() - line.text.trim_start_matches(' ').len()
}
fn cut(line: Line<'_>, n: usize) -> Result<Line<'_>> {
    Ok(Line {
        text: line.text.get(n..).ok_or_else(|| structure(line.start))?,
        start: line.start + n,
        ..line
    })
}
fn content<'a>(
    lines: &[Line<'a>],
    budget: &mut Budget<'_>,
    required: Option<usize>,
) -> Result<Vec<Line<'a>>> {
    let mut result = Vec::new();
    let mut body = lines;
    while let [first, tail @ ..] = body
        && first.text.trim().is_empty()
    {
        body = tail;
    }
    while let [head @ .., last] = body
        && last.text.trim().is_empty()
    {
        body = head;
    }
    let min = body
        .iter()
        .filter(|l| !l.text.trim().is_empty())
        .map(|l| indent(*l))
        .min()
        .unwrap_or_default();
    let base = required.unwrap_or(min);
    for &line in body {
        if line.text.trim().is_empty() {
            budget.push(
                &mut result,
                Line {
                    text: "",
                    start: line.end,
                    ..line
                },
            )?;
        } else {
            if min < base {
                return Err(structure(line.start));
            }
            budget.push(&mut result, cut(line, base)?)?;
        }
    }
    Ok(result)
}
fn extent(lines: &[Line<'_>]) -> usize {
    lines
        .iter()
        .take_while(|l| l.text.is_empty() || indent(**l) > 0)
        .count()
}
fn marker(line: &str) -> Option<(bool, Option<u64>, usize)> {
    let (a, rest) = line.split_once(' ')?;
    if rest.trim().is_empty() {
        return None;
    }
    let width = line.len() - rest.trim_start().len();
    if matches!(a, "-" | "+" | "*") {
        return Some((false, None, width));
    }
    let number = a.strip_suffix('.')?;
    if number == "#" {
        return Some((true, None, width));
    }
    if !number.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some((true, Some(number.parse().ok()?), width))
}
fn list(lines: &[Line<'_>], budget: &mut Budget<'_>, depth: u64) -> Result<(Block, usize)> {
    let first = lines.first().ok_or_else(|| structure(0))?;
    let (ordered, number, _) = marker(first.text).ok_or_else(|| structure(first.start))?;
    let start = number.unwrap_or(1);
    let mut items = Vec::new();
    let mut n = 0;
    while let Some(&line) = lines.get(n) {
        let Some((kind, number, width)) = marker(line.text) else {
            break;
        };
        if kind != ordered {
            break;
        }
        if start == 0
            || start > 999_999_999
            || number.is_some_and(|num| num != start + items.len() as u64)
        {
            return Err(structure(line.start));
        }
        let tail = lines.get(n + 1..).unwrap_or_default();
        let count = extent(tail);
        let mut item = vec![cut(line, width)?];
        item.extend(content(
            tail.get(..count).unwrap_or_default(),
            budget,
            Some(width),
        )?);
        let blocks = blocks(&item, budget, depth + 1)?;
        if !matches!(blocks.first(), Some(Block::Paragraph { .. })) {
            return Err(structure(line.start));
        }
        let end = item.last().map_or(line.end, |l| l.end);
        budget.push(
            &mut items,
            ListItem {
                blocks,
                span: line.start..end,
            },
        )?;
        n += count + 1;
    }
    let end = items.last().map_or(first.end, |i| i.span.end);
    Ok((
        Block::List {
            ordered,
            start,
            items,
            span: first.start..end,
        },
        n,
    ))
}
fn language_ok(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-+.".contains(&c))
}
fn directive(
    line: Line<'_>,
    tail: &[Line<'_>],
    budget: &mut Budget<'_>,
    depth: u64,
) -> Result<Block> {
    let invalid = || {
        unsupported(
            "rst_directive",
            "use an image with alt text, code block or supported admonition",
            line.start,
        )
    };
    let (name, args) = if line.text == "::" {
        ("code-block", "")
    } else {
        line.text
            .strip_prefix(".. ")
            .and_then(|s| s.split_once("::"))
            .ok_or_else(invalid)?
    };
    if !args.is_empty() && !args.starts_with(' ') {
        return Err(invalid());
    }
    let arg = args.trim();
    let mut body = content(tail, budget, None)?;
    let span = line.start..body.last().map_or(line.end, |l| l.end);
    if name == "image" {
        if !safe_url(arg) {
            return Err(invalid());
        }
        let alt = match body.as_slice() {
            [] => "",
            [l] => l.text.strip_prefix(":alt:").ok_or_else(invalid)?.trim(),
            _ => return Err(invalid()),
        };
        let image = Inline::Image {
            src: arg.to_owned(),
            alt: alt.to_owned(),
            title: String::new(),
            span: span.clone(),
        };
        return Ok(Block::Paragraph {
            inlines: vec![image],
            span,
        });
    }
    if name == "code-block" || name == "code" {
        if body.is_empty()
            || (!arg.is_empty() && !language_ok(arg))
            || tail.first().is_none_or(|l| !l.text.is_empty())
        {
            return Err(invalid());
        }
        let mut code = String::new();
        for l in body {
            code.push_str(l.text);
            code.push('\n');
        }
        budget.scalar(code.len(), "RST literal block")?;
        return Ok(Block::CodeBlock {
            code,
            language: arg.to_owned(),
            span,
        });
    }
    let kind = AdmonitionKind::from_upper(&name.to_ascii_uppercase()).ok_or_else(invalid)?;
    if !arg.is_empty() {
        body.insert(
            0,
            Line {
                text: arg,
                start: line.end - arg.len(),
                end: line.end,
            },
        );
    }
    if body.is_empty() || body.first().is_some_and(|l| l.text.starts_with(':')) {
        return Err(invalid());
    }
    Ok(Block::Admonition {
        kind,
        blocks: blocks(&body, budget, depth + 1)?,
        span,
    })
}

fn border(s: &str) -> bool {
    s.starts_with('=') && s.contains("  ") && s.bytes().all(|c| matches!(c, b' ' | b'='))
}
fn table(lines: &[Line<'_>], budget: &mut Budget<'_>) -> Result<(Block, usize)> {
    let first = lines.first().ok_or_else(|| structure(0))?;
    let fail = || {
        unsupported(
            "rst_table",
            "use rectangular simple tables or pipe rows with one optional header",
            first.start,
        )
    };
    let pipe = first.text.starts_with('|');
    let mut columns = Vec::new();
    if !pipe {
        for run in first.text.split(' ').filter(|s| !s.is_empty()) {
            let pos = run.as_ptr() as usize - first.text.as_ptr() as usize;
            budget.push(&mut columns, pos..pos + run.len())?;
        }
    }
    let mut rows: Vec<TableRow> = Vec::new();
    let mut header = false;
    let mut n = usize::from(!pipe);
    let mut closed = pipe;
    while let Some(&line) = lines.get(n) {
        if line.text.is_empty() {
            break;
        }
        n += 1;
        if !pipe && line.text == first.text {
            if rows.len() == 1 && lines.get(n).is_some_and(|l| !l.text.is_empty()) && !header {
                header = true;
                continue;
            }
            closed = true;
            break;
        }
        let mut cells = Vec::new();
        let mut add = |s: &str| -> Result<()> {
            let value = s.trim();
            if value.is_empty() && pipe && n == 1 {
                return Err(fail().with_code("rst_table_cell"));
            }
            let start = line.start + (value.as_ptr() as usize - line.text.as_ptr() as usize);
            let end = start + value.len();
            let inlines = inlines(
                Line {
                    text: value,
                    start,
                    end,
                },
                budget,
            )?;
            budget.push(
                &mut cells,
                TableCell {
                    inlines,
                    span: start..end,
                },
            )
        };
        if pipe {
            let row = line
                .text
                .strip_prefix('|')
                .and_then(|s| s.strip_suffix('|'))
                .ok_or_else(fail)?;
            if row
                .split('|')
                .all(|c| c.trim().len() >= 3 && c.trim().bytes().all(|b| b == b'-'))
            {
                if header
                    || rows.len() != 1
                    || rows
                        .first()
                        .is_none_or(|r| r.cells.len() != row.split('|').count())
                {
                    return Err(fail().with_code("rst_table_section"));
                }
                header = true;
                continue;
            }
            for cell in row.split('|') {
                add(cell)?;
            }
        } else {
            let mut cursor = 0;
            let mut chars = line.text.char_indices().peekable();
            for col in &columns {
                while cursor < col.start && chars.peek().is_some() {
                    if chars.next().is_none_or(|(_, ch)| ch != ' ') {
                        return Err(fail());
                    }
                    cursor += 1;
                }
                let start = chars.peek().map_or(line.text.len(), |x| x.0);
                while cursor < col.end && chars.next().is_some() {
                    cursor += 1;
                }
                let end = chars.peek().map_or(line.text.len(), |x| x.0);
                add(line.text.get(start..end).ok_or_else(fail)?)?;
            }
            if chars.any(|(_, ch)| ch != ' ') {
                return Err(fail());
            }
        }
        if cells.len() < 2 || rows.first().is_some_and(|r| r.cells.len() != cells.len()) {
            return Err(fail().with_code("rst_table_row"));
        }
        budget.push(
            &mut rows,
            TableRow {
                cells,
                span: line.start..line.end,
            },
        )?;
    }
    if !closed || rows.len() <= usize::from(header) {
        return Err(fail());
    }
    let span = first.start..lines.get(n - 1).ok_or_else(fail)?.end;
    Ok((
        Block::Table {
            has_header: header,
            rows,
            span,
        },
        n,
    ))
}
fn adorn(s: &str) -> Option<u8> {
    let &first = s.as_bytes().first()?;
    if !s.bytes().all(|b| b == first) {
        return None;
    }
    ADORN
        .iter()
        .position(|&b| b == first)
        .and_then(|i| u8::try_from(i + 1).ok())
}

fn explicit(s: &str) -> bool {
    s == ".." || s.starts_with(".. ") || s.starts_with("__ ") || s.starts_with(".._") || s == "::"
}
fn paragraph(lines: &[Line<'_>], budget: &mut Budget<'_>) -> Result<(Block, usize)> {
    let first = lines.first().ok_or_else(|| structure(0))?;
    let mut end = first.start;
    let mut parts: Vec<Inline> = Vec::new();
    let mut n = 0;
    for &line in lines {
        if line.text.is_empty() || indent(line) > 0 || marker(line.text).is_some() {
            break;
        }
        if explicit(line.text)
            || line.text.starts_with(['<', ':', '|'])
            || line.text.starts_with(">>> ")
            || line.text.starts_with("..")
            || adorn(line.text).is_some()
        {
            return Err(structure(line.start));
        }
        let literal = line.text.ends_with("::");
        let text = if literal {
            line.text
                .strip_suffix(':')
                .ok_or_else(|| structure(line.end))?
        } else {
            line.text
        };
        let mut values = inlines(
            Line {
                text,
                end: line.start + text.len(),
                ..line
            },
            budget,
        )?;
        if n > 0 {
            if let Some(Inline::Text { text, .. }) = parts.last_mut() {
                text.push(' ');
            } else {
                budget.push(
                    &mut parts,
                    Inline::Text {
                        text: " ".to_owned(),
                        span: end..line.start,
                    },
                )?;
            }
        }
        for item in values.drain(..) {
            if let Inline::Text { text, span } = &item
                && let Some(Inline::Text {
                    text: prev,
                    span: loc,
                }) = parts.last_mut()
            {
                prev.push_str(text);
                loc.end = span.end;
            } else {
                budget.push(&mut parts, item)?;
            }
        }
        end = line.end;
        n += 1;
        if literal {
            break;
        }
    }
    if n == 0 {
        return Err(structure(first.start));
    }
    Ok((
        Block::Paragraph {
            inlines: parts,
            span: first.start..end,
        },
        n,
    ))
}

fn blocks(lines: &[Line<'_>], budget: &mut Budget<'_>, depth: u64) -> Result<Vec<Block>> {
    budget.depth(depth, "RST block nesting")?;
    if depth > 24 {
        return Err(Error::limit("RST nesting exceeds 24 levels"));
    }
    let mut result = Vec::new();
    let mut remaining = lines;
    while let [line, tail @ ..] = remaining {
        check_cancel(budget.cancel)?;
        if line.text.is_empty() {
            remaining = tail;
            continue;
        }
        budget.unit()?;
        let (block, n) = if indent(*line) > 0 {
            let count = extent(remaining);
            let body = content(remaining.get(..count).unwrap_or_default(), budget, None)?;
            let end = body.last().ok_or_else(|| structure(line.start))?.end;
            (
                Block::BlockQuote {
                    blocks: blocks(&body, budget, depth + 1)?,
                    span: line.start..end,
                },
                count,
            )
        } else if explicit(line.text) {
            let count = extent(tail);
            (
                directive(*line, tail.get(..count).unwrap_or_default(), budget, depth)?,
                count + 1,
            )
        } else if border(line.text) || line.text.starts_with('|') {
            table(remaining, budget)?
        } else if line.text.len() >= 4 && line.text.bytes().all(|c| c == b'-') {
            (
                Block::ThematicBreak {
                    span: line.start..line.end,
                },
                1,
            )
        } else if let Some(under) = tail.first()
            && let Some(level) = adorn(under.text)
        {
            if depth != 1
                || line.text.starts_with(['<', ':'])
                || adorn(line.text).is_some()
                || under.text.len() < line.text.chars().count()
                || marker(line.text).is_some()
            {
                return Err(structure(under.start));
            }
            (
                Block::Heading {
                    level,
                    inlines: inlines(*line, budget)?,
                    span: line.start..under.end,
                },
                2,
            )
        } else if marker(line.text).is_some() {
            list(remaining, budget, depth)?
        } else {
            paragraph(remaining, budget)?
        };
        let last = remaining.get(n - 1).ok_or_else(|| structure(line.start))?;
        remaining = remaining.get(n..).ok_or_else(|| structure(line.start))?;
        let literal = matches!(block, Block::Paragraph { .. }) && last.text.ends_with("::");
        if !literal
            && matches!(block, Block::Paragraph { .. })
            && remaining.first().is_some_and(|l| indent(*l) > 0)
        {
            // A term followed immediately by indented text is a definition
            // list, which cannot be represented as a paragraph and quote.
            return Err(structure(last.end));
        }
        budget.push(&mut result, block)?;
        if literal {
            let count = extent(remaining);
            let intro = Line {
                text: "::",
                start: last.end - 2,
                end: last.end,
            };
            let body = remaining.get(..count).ok_or_else(|| structure(last.end))?;
            let code = directive(intro, body, budget, depth)?;
            budget.push(&mut result, code)?;
            remaining = remaining.get(count..).ok_or_else(|| structure(last.end))?;
        }
    }
    Ok(result)
}

fn parse(bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<(Vec<Block>, u64)> {
    let source = admit(bytes, limits, 1, cancel)?;
    let mut budget = Budget::new(limits, cancel, bytes.len() as u64)?;
    budget.charge_named(bytes.len().saturating_mul(3), "RST decoded strings")?;
    let mut lines = Vec::new();
    let mut start = 0;
    for raw in source.split_inclusive('\n') {
        let line = raw.strip_suffix('\n').unwrap_or(raw);
        let text = line.strip_suffix('\r').unwrap_or(line);
        check_cancel(cancel)?;
        if let Some(n) = text.find(char::is_control) {
            return Err(structure(start + n));
        }
        // Preserve spaces in literal blocks. A line containing only
        // indentation separates blocks and never supplies a value.
        let text = if text.trim_matches(' ').is_empty() {
            ""
        } else {
            text
        };
        budget.push(
            &mut lines,
            Line {
                text,
                start,
                end: start + text.len(),
            },
        )?;
        start += raw.len();
    }
    let tree = blocks(&lines, &mut budget, 1)?;
    Ok((tree, budget.charged()))
}
pub(crate) fn check(bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<()> {
    parse(bytes, limits, cancel).map(drop)
}

fn markdown(bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<(Vec<Block>, u64)> {
    let doc = crate::markdown::Document::parse_with_cancel(
        bytes,
        crate::markdown::Frontmatter::None,
        limits,
        cancel,
    )?;
    if let Some(def) = doc.definitions.first() {
        return Err(unrepresentable(def.span.start));
    }
    let mut image = false;
    for occ in &doc.events {
        match &occ.event {
            Event::End(TagEnd::Image) => image = false,
            Event::Text(_) => (),
            _ if image => return Err(unrepresentable(occ.span.start)),
            Event::Start(Tag::Image { .. }) => image = true,
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info)))
                if !info.is_empty() && !language_ok(info) =>
            {
                return Err(unrepresentable(occ.span.start));
            }
            Event::InlineHtml(_) | Event::Html(_) | Event::Start(Tag::HtmlBlock) => {
                return Err(unrepresentable(occ.span.start));
            }
            _ => (),
        }
    }
    let mut budget = Budget::new(limits, cancel, bytes.len() as u64)?;
    budget.charge_named(
        doc.events.len().saturating_mul(size_of::<Block>()),
        "RST peer events",
    )?;
    let blocks = cmark_events_to_blocks(&doc.events, &mut budget, 1)?;
    Ok((blocks, budget.charged()))
}

fn tree(
    profile: Profile,
    bytes: &[u8],
    context: &crate::Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<(Vec<Block>, u64)> {
    let _ = context;
    match profile {
        Profile::Rst => parse(bytes, limits, cancel),
        Profile::AsciiDoc => {
            let (doc, held) = parse_document(bytes, limits, cancel).map_err(peer)?;
            for (kind, span) in &doc.syntax {
                if *kind == "comment"
                    || (*kind == "block-attribute"
                        && bytes
                            .get(span.clone())
                            .is_some_and(|s| s.starts_with(b"[cols=")))
                {
                    return Err(unrepresentable(span.start));
                }
            }
            Ok((doc.blocks, held))
        }
        Profile::CommonMark => markdown(bytes, limits, cancel),
        #[cfg(feature = "html-convert")]
        Profile::Html => {
            let mut out = None;
            let reader = crate::html_conversion::reader(context)?;
            reader
                .body(bytes, limits, cancel, &mut |body, cost| {
                    let mut budget = Budget::new(limits, cancel, cost)?;
                    let blocks = html_body_to_blocks(body, &mut budget, 1)?;
                    out = Some((blocks, budget.charged()));
                    Ok(())
                })
                .map_err(|error| {
                    // The native reader identifies the offending element. Do
                    // not classify markup by searching arbitrary source text.
                    if error.disposition == regen_core::contracts::Disposition::Unsupported
                        && let Ok(marks) = reader.marks(bytes, limits, cancel)
                    {
                        for mark in marks.values {
                            let code = match mark.kind {
                                "script" => "rst_html_script",
                                "style" => "rst_html_style",
                                "span" => "rst_html_span",
                                "foreign" => "rst_html_foreign",
                                "comment" => "rst_html_comment",
                                _ => continue,
                            };
                            if let Some(span) = mark.span
                                && error.offset == Some(span.start as u64)
                            {
                                return unrepresentable(span.start).with_code(code);
                            }
                        }
                    }
                    peer(error)
                })?;
            out.ok_or_else(|| unrepresentable(0))
        }
        _ => Err(unrepresentable(0)),
    }
    .map_err(peer)
}

fn occurrences(blocks: &[Block], budget: &mut Budget<'_>) -> Result<AsciiDocMarks> {
    let mut result = AsciiDocMarks::default();
    emit_block_marks(blocks, "node.0", &mut result, budget)?;
    Ok(result)
}
pub(crate) fn marks(
    profile: Profile,
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<AsciiDocMarks> {
    let (blocks, held) = tree(profile, bytes, &crate::Context::default(), limits, cancel)?;
    let mut budget = Budget::new(limits, cancel, held)?;
    let mut result = occurrences(&blocks, &mut budget)?;
    // Values such as a destination or language have a narrower lexical range
    // than their parent construct. Restrict the search to that occurrence.
    for mark in &mut result.values {
        let Some(span) = mark.span.clone() else {
            continue;
        };
        if mark.kind == "attribute" || mark.kind == "decoded-text" {
            let s = std::str::from_utf8(
                bytes
                    .get(span.clone())
                    .ok_or_else(|| structure(span.start))?,
            )
            .map_err(|_| structure(span.start))?;
            let value = if mark.address.ends_with("@class") {
                mark.value
                    .strip_prefix("language-")
                    .or_else(|| mark.value.strip_prefix("admonitionblock "))
                    .unwrap_or(&mark.value)
            } else {
                &mark.value
            };
            let offset = if mark.address.ends_with("@src") || mark.address.ends_with("@href") {
                let separator = match profile {
                    Profile::Rst if mark.address.ends_with("@src") => ".. image::",
                    Profile::Rst => " <",
                    _ => "](",
                };
                s.rsplit_once(separator)
                    .and_then(|(_, tail)| tail.find(value).map(|i| s.len() - tail.len() + i))
            } else if mark.address.ends_with("@alt") {
                match profile {
                    Profile::Rst => s
                        .split_once(":alt:")
                        .and_then(|(_, tail)| tail.find(value).map(|i| s.len() - tail.len() + i)),
                    _ => s
                        .strip_prefix("![")
                        .and_then(|tail| tail.split_once("]("))
                        .and_then(|(label, _)| label.find(value).map(|i| i + 2)),
                }
            } else if mark.address.ends_with("@class")
                && mark.value.starts_with("language-")
                && profile == Profile::Rst
            {
                s.split_once("::")
                    .and_then(|(_, tail)| tail.find(value).map(|i| s.len() - tail.len() + i))
            } else {
                s.find(value)
            };
            if !value.is_empty()
                && let Some(offset) = offset
            {
                let start = span.start + offset;
                mark.span = Some(start..start + value.len());
            }
        } else {
            budget.push(&mut result.syntax, (mark.kind, span))?;
        }
    }
    Ok(result)
}
fn same(a: &AsciiDocMarks, b: &AsciiDocMarks) -> bool {
    fn key(v: &MarkItem) -> (&str, &str, &str) {
        (v.kind, &v.address, &v.value)
    }
    a.values.iter().map(key).eq(b.values.iter().map(key))
}
/// On a markup round trip through RST, document values are the ordered
/// block and inline occurrences. HTML layout runs and tight-list spelling
/// are outside this model. Native HTML and Markdown comparisons are unchanged.
pub(crate) fn compare(
    profile: Profile,
    a: &[u8],
    b: &[u8],
    context: &crate::Context<'_>,
    policy: &EquivalencePolicy<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<bool> {
    crate::json_support::validate_policy(policy)?;
    if policy.trivia == EquivalencePolicyTrivia::Significant {
        return Ok(a == b);
    }
    let mut sub = *limits;
    sub.memory_bytes /= 2;
    let values = |bytes: &[u8]| {
        let (blocks, held) = tree(profile, bytes, context, &sub, cancel)?;
        occurrences(&blocks, &mut Budget::new(&sub, cancel, held)?)
    };
    Ok(same(&values(a)?, &values(b)?))
}

struct Writer<'a> {
    out: Vec<u8>,
    max: u64,
    cancel: &'a dyn Cancellation,
}
impl Writer<'_> {
    fn push(&mut self, s: &str) -> Result<()> {
        append(&mut self.out, s.as_bytes(), self.max)
    }
    fn pad(&mut self, n: usize) -> Result<()> {
        self.push(&" ".repeat(n))
    }
    fn inline(&mut self, values: &[Inline]) -> Result<()> {
        for v in values {
            match v {
                Inline::Text { text, .. } => self.push(text)?,
                Inline::Code { text, .. } => {
                    self.push("``")?;
                    self.push(text)?;
                    self.push("``")?;
                }
                Inline::Strong { children, .. } | Inline::Emphasis { children, .. } => {
                    let delim = if matches!(v, Inline::Strong { .. }) {
                        "**"
                    } else {
                        "*"
                    };
                    self.push(delim)?;
                    self.inline(children)?;
                    self.push(delim)?;
                }
                Inline::Link {
                    url,
                    title,
                    children,
                    ..
                } if title.is_empty() && safe_url(url) => {
                    self.push("`")?;
                    self.inline(children)?;
                    self.push(" <")?;
                    self.push(url)?;
                    self.push(">`_")?;
                }
                Inline::Link { span, .. }
                | Inline::Image { span, .. }
                | Inline::HardBreak { span } => return Err(unrepresentable(span.start)),
            }
        }
        Ok(())
    }
    fn table(&mut self, rows: &[TableRow], header: bool, indent: usize) -> Result<()> {
        let mut widths = vec![3; rows.first().map_or(0, |r| r.cells.len())];
        let mut encoded = Vec::new();
        let mut held = 0;
        for row in rows {
            check_cancel(self.cancel)?;
            if row.cells.len() != widths.len() || widths.len() < 2 {
                return Err(unrepresentable(row.span.start));
            }
            let mut line = Vec::new();
            for (width, cell) in widths.iter_mut().zip(&row.cells) {
                let mut tmp = Writer {
                    out: Vec::new(),
                    max: self.max.saturating_sub(held),
                    cancel: self.cancel,
                };
                tmp.inline(&cell.inlines)?;
                let text = String::from_utf8(tmp.out).map_err(|_| structure(cell.span.start))?;
                let count = text.chars().count();
                *width = (*width).max(count);
                held += text.len() as u64;
                line.push((text, count));
            }
            encoded.push(line);
        }
        let edge = widths
            .iter()
            .map(|n| "=".repeat(*n))
            .collect::<Vec<_>>()
            .join("  ");
        self.push(&edge)?;
        for (i, row) in encoded.iter().enumerate() {
            self.push("\n")?;
            self.pad(indent)?;
            for (j, ((text, len), width)) in row.iter().zip(&widths).enumerate() {
                self.push(text)?;
                if j + 1 < widths.len() {
                    self.pad(width - len + 2)?;
                }
            }
            if header && i == 0 {
                self.push("\n")?;
                self.pad(indent)?;
                self.push(&edge)?;
            }
        }
        self.push("\n")?;
        self.pad(indent)?;
        self.push(&edge)
    }
    fn write(&mut self, blocks: &[Block], indent: usize) -> Result<()> {
        for (i, block) in blocks.iter().enumerate() {
            check_cancel(self.cancel)?;
            if i != 0 {
                self.push("\n\n")?;
                self.pad(indent)?;
            }
            match block {
                Block::Heading { level, inlines, .. } => {
                    let begin = self.out.len();
                    self.inline(inlines)?;
                    let width =
                        std::str::from_utf8(self.out.get(begin..).ok_or_else(|| structure(begin))?)
                            .map_err(|_| structure(begin))?
                            .chars()
                            .count();
                    let mark = ADORN
                        .get(usize::from(*level) - 1)
                        .ok_or_else(|| structure(0))?;
                    self.push("\n")?;
                    self.push(&char::from(*mark).to_string().repeat(width.max(3)))?;
                }
                Block::Paragraph { inlines, .. } => {
                    if let [
                        Inline::Image {
                            src, alt, title, ..
                        },
                    ] = inlines.as_slice()
                        && title.is_empty()
                        && safe_url(src)
                    {
                        self.push(".. image:: ")?;
                        self.push(src)?;
                        if !alt.is_empty() {
                            self.push("\n")?;
                            self.pad(indent + 3)?;
                            self.push(":alt: ")?;
                            self.push(alt)?;
                        }
                    } else {
                        self.inline(inlines)?;
                    }
                }
                Block::BlockQuote { blocks, .. } => {
                    self.pad(3)?;
                    self.write(blocks, indent + 3)?;
                }
                Block::Admonition { kind, blocks, .. } => {
                    self.push(".. ")?;
                    self.push(kind.lower())?;
                    self.push("::\n\n")?;
                    self.pad(indent + 3)?;
                    self.write(blocks, indent + 3)?;
                }
                Block::CodeBlock {
                    code,
                    language,
                    span,
                } => {
                    if !language.is_empty() {
                        if !language_ok(language) {
                            return Err(unrepresentable(span.start));
                        }
                        self.push(".. code-block:: ")?;
                        self.push(language)?;
                    } else {
                        self.push("::")?;
                    }
                    self.push("\n")?;
                    for l in code.lines() {
                        self.push("\n")?;
                        if !l.is_empty() {
                            self.pad(indent + 3)?;
                            self.push(l)?;
                        }
                    }
                }
                Block::ThematicBreak { .. } => self.push("----")?,
                Block::Table {
                    has_header, rows, ..
                } => self.table(rows, *has_header, indent)?,
                Block::List {
                    ordered,
                    start,
                    items,
                    span,
                } => {
                    for (n, item) in items.iter().enumerate() {
                        if n > 0 {
                            self.push("\n")?;
                            self.pad(indent)?;
                        }
                        let mark = if *ordered {
                            format!(
                                "{}. ",
                                start
                                    .checked_add(n as u64)
                                    .ok_or_else(|| unrepresentable(span.start))?
                            )
                        } else {
                            "- ".to_owned()
                        };
                        self.push(&mark)?;
                        self.write(&item.blocks, indent + mark.len())?;
                    }
                }
            }
        }
        Ok(())
    }
}

pub(crate) fn convert(
    from: Profile,
    to: Profile,
    bytes: &[u8],
    context: &crate::Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let mut sub = *limits;
    sub.memory_bytes /= 2;
    sub.depth = sub.depth.min(48);
    let (blocks, held) = tree(from, bytes, context, &sub, cancel)?;
    let mut budget = Budget::new(&sub, cancel, held)?;
    let original = occurrences(&blocks, &mut budget)?;
    if matches!(from, Profile::Html | Profile::AsciiDoc)
        && let Some(hard) = original.values.iter().find(|m| m.kind == "hard-break")
    {
        return Err(
            unrepresentable(hard.span.as_ref().map_or(0, |s| s.start)).with_code("rst_hard_break")
        );
    }
    if from == Profile::AsciiDoc {
        for mark in original.values.iter().filter(|m| m.kind == "link-use") {
            if let Some(span) = &mark.span
                && let Some(s) = bytes.get(span.clone())
                && s.split(|b| *b == b',')
                    .skip(1)
                    .any(|attribute| attribute.contains(&b'='))
            {
                return Err(unrepresentable(span.start));
            }
        }
    }
    let max = sub
        .output_bytes
        .min(sub.memory_bytes.saturating_sub(budget.charged()));
    let mut writer = Writer {
        out: Vec::new(),
        max,
        cancel,
    };
    match to {
        Profile::Rst => writer.write(&blocks, 0)?,
        Profile::CommonMark => {
            if let Some(table) = original.values.iter().find(|m| m.kind == "table") {
                return Err(unsupported(
                    "rst_commonmark_table",
                    "use HTML as the intermediate for a CommonMark pipe table",
                    table.span.as_ref().map_or(0, |s| s.start),
                ));
            }
            let mut events = Vec::new();
            blocks_to_cmark_events(&blocks, &mut events, &mut budget)?;
            writer.out = render_cmark_events(&events, &sub, cancel, budget.charged())?;
        }
        Profile::AsciiDoc => write_blocks_adoc(&blocks, &mut writer.out, max, 0, cancel)?,
        #[cfg(feature = "html-convert")]
        Profile::Html => write_blocks_html(&blocks, &mut writer.out, max, true, cancel)?,
        _ => return Err(unrepresentable(0)),
    }
    // A delimiter collision or a different nesting is a refusal, even if the
    // peer accepts the resulting bytes as a well-formed document.
    let (readback, cost) = tree(to, &writer.out, context, &sub, cancel)?;
    let mut audit = Budget::new(&sub, cancel, cost)?;
    if !same(&original, &occurrences(&readback, &mut audit)?) {
        return Err(unrepresentable(0));
    }
    Ok(writer.out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use regen_core::{NeverCancel, contracts::Disposition};
    struct Stop;
    impl Cancellation for Stop {
        fn is_cancelled(&self) -> bool {
            true
        }
    }

    #[test]
    fn block_reader_enforces_nesting_memory_output_and_cancellation() -> Result<()> {
        let limits = Limits::bounded();
        let body = b".. tip::\n\n   Read *this*.\n";
        let restricted = Limits { depth: 1, ..limits };
        assert!(
            check(body, &restricted, &NeverCancel)
                .is_err_and(|e| e.disposition == Disposition::LimitExceeded)
        );
        check(body, &Limits { depth: 2, ..limits }, &NeverCancel)?;
        assert!(
            check(body, &limits, &Stop).is_err_and(|e| e.disposition == Disposition::Cancelled)
        );
        assert!(
            check(
                body,
                &Limits {
                    memory_bytes: 32,
                    ..limits
                },
                &NeverCancel
            )
            .is_err_and(|e| e.disposition == Disposition::LimitExceeded)
        );
        let write = |output_bytes| {
            convert(
                Profile::Rst,
                Profile::AsciiDoc,
                body,
                &crate::Context::default(),
                &Limits {
                    output_bytes,
                    ..limits
                },
                &NeverCancel,
            )
        };
        let exact = write(limits.output_bytes)?;
        assert_eq!(exact, b"TIP: Read __this__.\n");
        assert_eq!(write(exact.len() as u64)?, exact);
        assert!(
            write(exact.len() as u64 - 1)
                .is_err_and(|e| e.disposition == Disposition::LimitExceeded)
        );
        for count in [22, 23, 24] {
            let mut input = String::new();
            for level in 0..count {
                input.push_str(&format!("{}.. note::\n\n", "   ".repeat(level)));
            }
            input.push_str(&format!("{}Body\n", "   ".repeat(count)));
            assert_eq!(
                check(input.as_bytes(), &limits, &NeverCancel).is_ok(),
                count < 24
            );
        }
        Ok(())
    }

    #[test]
    fn all_levels_admonitions_and_literal_text_are_ordered() -> Result<()> {
        let input = "A\n===\n\nB\n---\n\nC\n~~~\n\nD\n^^^\n\nE\n\"\"\"\n\nF\n'''\n\n.. note:: n\n\n.. tip:: t\n\n.. important:: i\n\n.. warning:: w\n\n.. caution:: c\n\nExample::\n\n   x = 1  \n";
        let (tree, _) = parse(input.as_bytes(), &Limits::bounded(), &NeverCancel)?;
        let levels: Vec<_> = tree
            .iter()
            .filter_map(|b| {
                if let Block::Heading { level, .. } = b {
                    Some(*level)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(levels, [1, 2, 3, 4, 5, 6]);
        let kinds: Vec<_> = tree
            .iter()
            .filter_map(|b| {
                if let Block::Admonition { kind, .. } = b {
                    Some(kind.lower())
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(kinds, ["note", "tip", "important", "warning", "caution"]);
        assert!(matches!(tree.last(),Some(Block::CodeBlock{code,..}) if code=="x = 1  \n"));
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn repeated_image_tokens_have_distinct_source_ranges() -> Result<()> {
    for (profile, source, src, alt) in [
        (Profile::CommonMark, "![x](x)", 5..6, 2..3),
        (
            Profile::Rst,
            ".. image:: image\n   :alt: image",
            11..16,
            26..31,
        ),
    ] {
        let marks = marks(
            profile,
            source.as_bytes(),
            &Limits::bounded(),
            &regen_core::NeverCancel,
        )?;
        for (attr, expected) in [("@src", src), ("@alt", alt)] {
            let item = marks
                .values
                .iter()
                .find(|m| m.address.ends_with(attr))
                .ok_or_else(|| structure(0))?;
            assert_eq!(item.span.as_ref(), Some(&expected), "{attr} of {source}");
        }
    }
    Ok(())
}
