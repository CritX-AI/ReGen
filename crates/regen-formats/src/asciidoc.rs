// SPDX-License-Identifier: Apache-2.0
//! Bounded, fail-closed, deterministic UTF-8 AsciiDoc profile (`asciidoc-blocks-utf8`),
//! canonical serializer, typed-value occurrence model, and bidirectional conversions
//! with `CommonMark` and WHATWG HTML body fragments.

#[cfg(feature = "rst")]
#[path = "rst_markup.rs"]
pub(crate) mod rst_markup;

use crate::{
    Profile,
    rules::{Adapter, Effect, HeldBy, RoundTrip, Rule, SPELLING},
    semantic::{Binder, Native, Step},
    source::{Budget, Inventory, admit, append, check_cancel, unsupported},
};
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, LinkType, Tag, TagEnd};
use regen_core::{
    Cancellation, Error, Result,
    contracts::{EquivalencePolicy, EquivalencePolicyTrivia, Limits, UnitRef, Universe},
};
use std::ops::Range;

const HELD: &[HeldBy] = &[HeldBy {
    test: "asciidoc_normalization_and_bidirectional_conversions",
    file: "crates/regen-formats/src/asciidoc.rs",
    corpus: "headings, inline markup, lists, code blocks, quotes, admonitions and pipe tables",
}];

const fn mapped(
    source: &'static [&'static str],
    target: &'static [&'static str],
    when: &'static str,
) -> Rule {
    Rule {
        universe: "typed_values",
        source: Some(source),
        when,
        effect: Effect::Mapped { target },
    }
}

const fn refused(code: &'static str, when: &'static str) -> Rule {
    Rule {
        universe: "typed_values",
        source: None,
        when,
        effect: Effect::Refused { code },
    }
}

pub const KINDS: &[(&str, &str)] = &[
    ("document", "document"),
    ("asciidoc/occurrences", "map"),
    ("asciidoc/heading", "string"),
    ("asciidoc/paragraph", "string"),
    ("asciidoc/block-quote", "string"),
    ("asciidoc/admonition", "string"),
    ("asciidoc/code-block", "string"),
    ("asciidoc/list", "string"),
    ("asciidoc/list-item", "string"),
    ("asciidoc/table", "string"),
    ("asciidoc/table-section", "string"),
    ("asciidoc/table-row", "string"),
    ("asciidoc/table-cell", "string"),
    ("asciidoc/emphasis", "string"),
    ("asciidoc/strong", "string"),
    ("asciidoc/link-use", "string"),
    ("asciidoc/image", "string"),
    ("asciidoc/code-span", "string"),
    ("asciidoc/hard-break", "string"),
    ("asciidoc/thematic-break", "string"),
    ("asciidoc/attribute", "string"),
    ("asciidoc/decoded-text", "string"),
];

pub const NORMAL: Adapter = Adapter {
    id: "same-profile",
    source: Profile::AsciiDoc,
    target: Profile::AsciiDoc,
    rules: &[
        mapped(&[], &[], ""),
        mapped(
            &["asciidoc", "occurrences"],
            &["asciidoc", "occurrences"],
            "",
        ),
        mapped(&["asciidoc", "heading"], &["asciidoc", "heading"], ""),
        mapped(&["asciidoc", "paragraph"], &["asciidoc", "paragraph"], ""),
        mapped(
            &["asciidoc", "block-quote"],
            &["asciidoc", "block-quote"],
            "",
        ),
        mapped(&["asciidoc", "admonition"], &["asciidoc", "admonition"], ""),
        mapped(&["asciidoc", "code-block"], &["asciidoc", "code-block"], ""),
        mapped(&["asciidoc", "list"], &["asciidoc", "list"], ""),
        mapped(&["asciidoc", "list-item"], &["asciidoc", "list-item"], ""),
        mapped(&["asciidoc", "table"], &["asciidoc", "table"], ""),
        mapped(
            &["asciidoc", "table-section"],
            &["asciidoc", "table-section"],
            "",
        ),
        mapped(&["asciidoc", "table-row"], &["asciidoc", "table-row"], ""),
        mapped(&["asciidoc", "table-cell"], &["asciidoc", "table-cell"], ""),
        mapped(&["asciidoc", "emphasis"], &["asciidoc", "emphasis"], ""),
        mapped(&["asciidoc", "strong"], &["asciidoc", "strong"], ""),
        mapped(&["asciidoc", "link-use"], &["asciidoc", "link-use"], ""),
        mapped(&["asciidoc", "image"], &["asciidoc", "image"], ""),
        mapped(&["asciidoc", "code-span"], &["asciidoc", "code-span"], ""),
        mapped(&["asciidoc", "hard-break"], &["asciidoc", "hard-break"], ""),
        mapped(
            &["asciidoc", "thematic-break"],
            &["asciidoc", "thematic-break"],
            "",
        ),
        mapped(&["asciidoc", "attribute"], &["asciidoc", "attribute"], ""),
        mapped(
            &["asciidoc", "decoded-text"],
            &["asciidoc", "decoded-text"],
            "",
        ),
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
    ],
    round_trip: None,
    held_by: HELD,
};

pub const TO_COMMONMARK: Adapter = Adapter {
    id: "asciidoc-to-commonmark-checked",
    source: Profile::AsciiDoc,
    target: Profile::CommonMark,
    rules: &[
        mapped(&[], &[], ""),
        mapped(
            &["asciidoc", "occurrences"],
            &["commonmark", "occurrences"],
            "",
        ),
        mapped(&["asciidoc", "heading"], &["commonmark", "heading"], ""),
        mapped(&["asciidoc", "paragraph"], &["commonmark", "paragraph"], ""),
        mapped(
            &["asciidoc", "block-quote"],
            &["commonmark", "block-quote"],
            "",
        ),
        mapped(
            &["asciidoc", "admonition"],
            &["commonmark", "block-quote"],
            "admonition -> labeled quote",
        ),
        mapped(
            &["asciidoc", "code-block"],
            &["commonmark", "code-block"],
            "",
        ),
        mapped(&["asciidoc", "list"], &["commonmark", "list"], ""),
        mapped(&["asciidoc", "list-item"], &["commonmark", "list-item"], ""),
        mapped(&["asciidoc", "emphasis"], &["commonmark", "emphasis"], ""),
        mapped(&["asciidoc", "strong"], &["commonmark", "strong"], ""),
        mapped(&["asciidoc", "link-use"], &["commonmark", "link-use"], ""),
        mapped(&["asciidoc", "image"], &["commonmark", "image"], ""),
        mapped(&["asciidoc", "code-span"], &["commonmark", "code-span"], ""),
        mapped(
            &["asciidoc", "hard-break"],
            &["commonmark", "hard-break"],
            "",
        ),
        mapped(
            &["asciidoc", "thematic-break"],
            &["commonmark", "thematic-break"],
            "",
        ),
        mapped(
            &["asciidoc", "attribute"],
            &["commonmark", "attribute"],
            "attribute",
        ),
        mapped(
            &["asciidoc", "attribute"],
            &["commonmark", "destination"],
            "href or src",
        ),
        mapped(
            &["asciidoc", "attribute"],
            &["commonmark", "title"],
            "link or image title",
        ),
        mapped(
            &["asciidoc", "decoded-text"],
            &["commonmark", "decoded-text"],
            "",
        ),
        refused("asciidoc_markdown_table", "CommonMark 0.31.2 has no tables"),
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
    ],
    round_trip: Some(RoundTrip {
        inverse: "commonmark-to-asciidoc-checked",
        preformatted: "bytes",
        otherwise: "asciidoc-values",
        except: "",
    }),
    held_by: HELD,
};

pub const FROM_COMMONMARK: Adapter = Adapter {
    id: "commonmark-to-asciidoc-checked",
    source: Profile::CommonMark,
    target: Profile::AsciiDoc,
    rules: &[
        mapped(&[], &[], ""),
        mapped(
            &["commonmark", "occurrences"],
            &["asciidoc", "occurrences"],
            "",
        ),
        mapped(&["commonmark", "heading"], &["asciidoc", "heading"], ""),
        mapped(&["commonmark", "paragraph"], &["asciidoc", "paragraph"], ""),
        mapped(
            &["commonmark", "block-quote"],
            &["asciidoc", "block-quote"],
            "quote",
        ),
        mapped(
            &["commonmark", "block-quote"],
            &["asciidoc", "admonition"],
            "labeled admonition quote",
        ),
        mapped(
            &["commonmark", "code-block"],
            &["asciidoc", "code-block"],
            "",
        ),
        mapped(&["commonmark", "list"], &["asciidoc", "list"], ""),
        mapped(&["commonmark", "list-item"], &["asciidoc", "list-item"], ""),
        mapped(&["commonmark", "emphasis"], &["asciidoc", "emphasis"], ""),
        mapped(&["commonmark", "strong"], &["asciidoc", "strong"], ""),
        mapped(&["commonmark", "link-use"], &["asciidoc", "link-use"], ""),
        mapped(&["commonmark", "image"], &["asciidoc", "image"], ""),
        mapped(&["commonmark", "code-span"], &["asciidoc", "code-span"], ""),
        mapped(
            &["commonmark", "hard-break"],
            &["asciidoc", "hard-break"],
            "",
        ),
        mapped(
            &["commonmark", "thematic-break"],
            &["asciidoc", "thematic-break"],
            "",
        ),
        mapped(
            &["commonmark", "attribute"],
            &["asciidoc", "attribute"],
            "attribute",
        ),
        mapped(
            &["commonmark", "destination"],
            &["asciidoc", "attribute"],
            "href or src",
        ),
        mapped(
            &["commonmark", "title"],
            &["asciidoc", "attribute"],
            "title",
        ),
        mapped(
            &["commonmark", "decoded-text"],
            &["asciidoc", "decoded-text"],
            "",
        ),
        Rule {
            universe: "typed_values",
            source: Some(&["commonmark", "text"]),
            when: "literal text token",
            effect: Effect::Excluded,
        },
        Rule {
            universe: "typed_values",
            source: Some(&["commonmark", "soft-break"]),
            when: "soft break in decoded text",
            effect: Effect::Excluded,
        },
        refused("markdown_asciidoc_html", "raw HTML in CommonMark"),
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
    ],
    round_trip: Some(RoundTrip {
        inverse: "asciidoc-to-commonmark-checked",
        preformatted: "document-values",
        otherwise: "document-values",
        except: "",
    }),
    held_by: HELD,
};

#[cfg(feature = "html-convert")]
pub const TO_HTML: Adapter = Adapter {
    id: "asciidoc-to-html-checked",
    source: Profile::AsciiDoc,
    target: Profile::Html,
    rules: &[
        mapped(&[], &[], ""),
        mapped(&["asciidoc", "occurrences"], &["html", "occurrences"], ""),
        mapped(&["asciidoc", "heading"], &["html", "heading"], ""),
        mapped(&["asciidoc", "paragraph"], &["html", "p"], ""),
        mapped(&["asciidoc", "block-quote"], &["html", "blockquote"], ""),
        mapped(&["asciidoc", "admonition"], &["html", "div"], ""),
        mapped(&["asciidoc", "code-block"], &["html", "pre"], ""),
        mapped(&["asciidoc", "list"], &["html", "list"], ""),
        mapped(&["asciidoc", "list-item"], &["html", "li"], ""),
        mapped(&["asciidoc", "table"], &["html", "table"], ""),
        mapped(&["asciidoc", "table-section"], &["html", "other"], ""),
        mapped(&["asciidoc", "table-row"], &["html", "other"], ""),
        mapped(&["asciidoc", "table-cell"], &["html", "other"], ""),
        mapped(&["asciidoc", "emphasis"], &["html", "em"], ""),
        mapped(&["asciidoc", "strong"], &["html", "strong"], ""),
        mapped(&["asciidoc", "link-use"], &["html", "a"], ""),
        mapped(&["asciidoc", "image"], &["html", "img"], ""),
        mapped(&["asciidoc", "code-span"], &["html", "code"], ""),
        mapped(&["asciidoc", "hard-break"], &["html", "br"], ""),
        mapped(&["asciidoc", "thematic-break"], &["html", "hr"], ""),
        mapped(&["asciidoc", "attribute"], &["html", "attribute"], ""),
        mapped(&["asciidoc", "decoded-text"], &["html", "decoded-text"], ""),
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
    ],
    round_trip: Some(RoundTrip {
        inverse: "html-to-asciidoc-checked",
        preformatted: "bytes",
        otherwise: "asciidoc-values",
        except: "",
    }),
    held_by: HELD,
};

#[cfg(feature = "html-convert")]
pub const FROM_HTML: Adapter = Adapter {
    id: "html-to-asciidoc-checked",
    source: Profile::Html,
    target: Profile::AsciiDoc,
    rules: &[
        mapped(&[], &[], ""),
        mapped(&["html", "occurrences"], &["asciidoc", "occurrences"], ""),
        mapped(&["html", "heading"], &["asciidoc", "heading"], ""),
        mapped(&["html", "p"], &["asciidoc", "paragraph"], ""),
        mapped(&["html", "blockquote"], &["asciidoc", "block-quote"], ""),
        mapped(&["html", "div"], &["asciidoc", "admonition"], ""),
        mapped(&["html", "pre"], &["asciidoc", "code-block"], ""),
        mapped(&["html", "list"], &["asciidoc", "list"], ""),
        mapped(&["html", "li"], &["asciidoc", "list-item"], ""),
        mapped(&["html", "table"], &["asciidoc", "table"], ""),
        mapped(
            &["html", "other"],
            &["asciidoc", "table-section"],
            "thead or tbody",
        ),
        mapped(&["html", "other"], &["asciidoc", "table-row"], "tr"),
        mapped(&["html", "other"], &["asciidoc", "table-cell"], "th or td"),
        mapped(&["html", "em"], &["asciidoc", "emphasis"], ""),
        mapped(&["html", "strong"], &["asciidoc", "strong"], ""),
        mapped(&["html", "a"], &["asciidoc", "link-use"], ""),
        mapped(&["html", "img"], &["asciidoc", "image"], ""),
        mapped(&["html", "code"], &["asciidoc", "code-span"], ""),
        mapped(&["html", "br"], &["asciidoc", "hard-break"], ""),
        mapped(&["html", "hr"], &["asciidoc", "thematic-break"], ""),
        mapped(&["html", "attribute"], &["asciidoc", "attribute"], ""),
        mapped(&["html", "decoded-text"], &["asciidoc", "decoded-text"], ""),
        Rule {
            universe: "typed_values",
            source: Some(&["html", "document"]),
            when: "DOM document wrapper",
            effect: Effect::Excluded,
        },
        Rule {
            universe: "typed_values",
            source: Some(&["html", "html"]),
            when: "synthetic html wrapper",
            effect: Effect::Excluded,
        },
        Rule {
            universe: "typed_values",
            source: Some(&["html", "token"]),
            when: "HTML tag token",
            effect: Effect::Excluded,
        },
        Rule {
            universe: "typed_values",
            source: Some(&["html", "text"]),
            when: "literal HTML text token",
            effect: Effect::Excluded,
        },
        refused("html_asciidoc_*", "unsupported HTML construct"),
        refused("html_xhtml_structure", "implied or malformed HTML"),
        SPELLING[0],
        SPELLING[1],
        SPELLING[2],
    ],
    round_trip: Some(RoundTrip {
        inverse: "asciidoc-to-html-checked",
        preformatted: "document-values",
        otherwise: "document-values",
        except: "",
    }),
    held_by: HELD,
};

#[must_use]
pub fn tables() -> Vec<&'static Adapter> {
    vec![
        &NORMAL,
        &TO_COMMONMARK,
        &FROM_COMMONMARK,
        #[cfg(feature = "html-convert")]
        &TO_HTML,
        #[cfg(feature = "html-convert")]
        &FROM_HTML,
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdmonitionKind {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

impl AdmonitionKind {
    fn from_upper(s: &str) -> Option<Self> {
        match s {
            "NOTE" => Some(Self::Note),
            "TIP" => Some(Self::Tip),
            "IMPORTANT" => Some(Self::Important),
            "WARNING" => Some(Self::Warning),
            "CAUTION" => Some(Self::Caution),
            _ => None,
        }
    }

    #[cfg(feature = "html-convert")]
    fn from_class(class: &str) -> Option<Self> {
        let mut has_block = false;
        let mut found = None;
        for token in class.split_ascii_whitespace() {
            match token {
                "admonitionblock" => has_block = true,
                "note" => found = Some(Self::Note),
                "tip" => found = Some(Self::Tip),
                "important" => found = Some(Self::Important),
                "warning" => found = Some(Self::Warning),
                "caution" => found = Some(Self::Caution),
                _ => return None,
            }
        }
        has_block.then_some(found).flatten()
    }

    fn from_markdown_label(label: &str) -> Option<Self> {
        match label {
            "Note:" | "NOTE:" => Some(Self::Note),
            "Tip:" | "TIP:" => Some(Self::Tip),
            "Important:" | "IMPORTANT:" => Some(Self::Important),
            "Warning:" | "WARNING:" => Some(Self::Warning),
            "Caution:" | "CAUTION:" => Some(Self::Caution),
            _ => None,
        }
    }

    const fn upper(self) -> &'static str {
        match self {
            Self::Note => "NOTE",
            Self::Tip => "TIP",
            Self::Important => "IMPORTANT",
            Self::Warning => "WARNING",
            Self::Caution => "CAUTION",
        }
    }

    const fn lower(self) -> &'static str {
        match self {
            Self::Note => "note",
            Self::Tip => "tip",
            Self::Important => "important",
            Self::Warning => "warning",
            Self::Caution => "caution",
        }
    }

    const fn markdown_label(self) -> &'static str {
        match self {
            Self::Note => "Note:",
            Self::Tip => "Tip:",
            Self::Important => "Important:",
            Self::Warning => "Warning:",
            Self::Caution => "Caution:",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Inline {
    Text {
        text: String,
        span: Range<usize>,
    },
    Emphasis {
        children: Vec<Inline>,
        span: Range<usize>,
    },
    Strong {
        children: Vec<Inline>,
        span: Range<usize>,
    },
    Code {
        text: String,
        span: Range<usize>,
    },
    Link {
        url: String,
        title: String,
        children: Vec<Inline>,
        span: Range<usize>,
    },
    Image {
        src: String,
        alt: String,
        title: String,
        span: Range<usize>,
    },
    HardBreak {
        span: Range<usize>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ListItem {
    blocks: Vec<Block>,
    span: Range<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TableCell {
    inlines: Vec<Inline>,
    span: Range<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TableRow {
    cells: Vec<TableCell>,
    span: Range<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Block {
    Heading {
        level: u8,
        inlines: Vec<Inline>,
        span: Range<usize>,
    },
    Paragraph {
        inlines: Vec<Inline>,
        span: Range<usize>,
    },
    CodeBlock {
        language: String,
        code: String,
        span: Range<usize>,
    },
    BlockQuote {
        blocks: Vec<Block>,
        span: Range<usize>,
    },
    Admonition {
        kind: AdmonitionKind,
        blocks: Vec<Block>,
        span: Range<usize>,
    },
    List {
        ordered: bool,
        start: u64,
        items: Vec<ListItem>,
        span: Range<usize>,
    },
    Table {
        has_header: bool,
        rows: Vec<TableRow>,
        span: Range<usize>,
    },
    ThematicBreak {
        span: Range<usize>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    blocks: Vec<Block>,
    syntax: Vec<(&'static str, Range<usize>)>,
}

/// Occurrence marks emitted by [`marks`] for native semantic indexing and measurement.
#[derive(Debug, Default)]
pub struct AsciiDocMarks {
    pub values: Vec<MarkItem>,
    pub syntax: Vec<(&'static str, Range<usize>)>,
}

#[derive(Debug)]
pub struct MarkItem {
    pub kind: &'static str,
    pub address: String,
    pub span: Option<Range<usize>>,
    pub value: String,
}

impl AsciiDocMarks {
    pub(crate) fn inventory<'a, B: Binder<'a>, F: FnMut(&UnitRef<'_>) -> Result<()>>(
        &'a self,
        namespace: &'static str,
        parent: usize,
        bindings: &mut B,
        inventory: &mut Inventory<'_, F>,
    ) -> Result<()> {
        for (kind, span) in &self.syntax {
            inventory.emit(Universe::Syntax, Some(span.clone()), &[namespace, kind])?;
        }
        let mut root = parent;
        inventory.emit_bound(
            Universe::TypedValues,
            None,
            &[namespace, "occurrences"],
            |unit| {
                root = bindings.bind(unit, Native::Mark(None), Some(parent), Step::ValueRoot)?;
                Ok(())
            },
        )?;
        for mark in &self.values {
            inventory.emit_bound(
                Universe::TypedValues,
                mark.span.clone(),
                &[namespace, mark.kind],
                |unit| {
                    bindings
                        .bind(
                            unit,
                            Native::Mark(Some(&mark.value)),
                            Some(root),
                            Step::Value(&mark.address),
                        )
                        .map(|_| ())
                },
            )?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Line<'a> {
    text: &'a str,
    start: usize,
    end: usize,
}

fn split_lines(source: &str, base: usize) -> Vec<Line<'_>> {
    let mut lines = Vec::new();
    let bytes = source.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        let rest = source.get(at..).unwrap_or_default();
        let rel_end = rest.find('\n').unwrap_or(rest.len());
        let line_end = at + rel_end;
        let trimmed_cr = if line_end > at && bytes.get(line_end - 1) == Some(&b'\r') {
            line_end - 1
        } else {
            line_end
        };
        lines.push(Line {
            text: source.get(at..trimmed_cr).unwrap_or_default(),
            start: base + at,
            end: base + trimmed_cr,
        });
        at = if rel_end < rest.len() {
            line_end + 1
        } else {
            bytes.len()
        };
    }
    lines
}

fn parse_document(
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<(Document, u64)> {
    let source = admit(bytes, limits, 1, cancel)?;
    if let Some(at) = bytes.iter().position(|b| *b == 0) {
        return Err(Error::invalid("asciidoc_nul", "remove the NUL byte").at(at));
    }
    let mut budget = Budget::new(limits, cancel, bytes.len() as u64)?;
    let lines = split_lines(source, 0);
    budget.charge_named(
        lines.len().saturating_mul(size_of::<Line<'_>>()),
        "AsciiDoc line index",
    )?;
    let mut syntax = Vec::new();
    let blocks = parse_blocks(&lines, &mut budget, &mut syntax, 1)?;
    let held = budget.charged();
    Ok((Document { blocks, syntax }, held))
}

fn is_block_boundary(line: &str) -> bool {
    let trimmed = line.trim_end();
    if trimmed.is_empty()
        || trimmed == "'''"
        || trimmed == "____"
        || trimmed == "===="
        || trimmed == "|==="
    {
        return true;
    }
    if trimmed.len() >= 4 && trimmed.bytes().all(|b| b == b'-') {
        return true;
    }
    if trimmed.starts_with("```") {
        return true;
    }
    if trimmed.starts_with('[') && trimmed.ends_with(']') {
        return true;
    }
    if trimmed.starts_with("include::") || trimmed == "++++" {
        return true;
    }
    if heading_prefix(trimmed).is_some()
        || list_marker(trimmed).is_some()
        || inline_admonition(trimmed).is_some()
        || trimmed.starts_with("> ")
        || trimmed == ">"
        || trimmed.starts_with("image::")
    {
        return true;
    }
    false
}

fn heading_prefix(line: &str) -> Option<(u8, &str)> {
    let eq_count = line.bytes().take_while(|b| *b == b'=').count();
    if (1..=6).contains(&eq_count) {
        let rest = line.get(eq_count..)?;
        if let Some(title) = rest.strip_prefix(' ') {
            let trimmed = title.trim();
            if !trimmed.is_empty() {
                return u8::try_from(eq_count).ok().map(|lvl| (lvl, trimmed));
            }
        }
    }
    None
}

fn list_marker(line: &str) -> Option<(bool, usize, &str)> {
    let trimmed = line.trim_start_matches(' ');
    let star_count = trimmed.bytes().take_while(|b| *b == b'*').count();
    if (1..=6).contains(&star_count)
        && let Some(rest) = trimmed.get(star_count..)
        && let Some(item) = rest.strip_prefix(' ')
    {
        return Some((false, star_count, item));
    }
    if line == trimmed
        && let Some(item) = trimmed.strip_prefix("- ")
    {
        return Some((false, 1, item));
    }
    let dot_count = trimmed.bytes().take_while(|b| *b == b'.').count();
    if (1..=6).contains(&dot_count)
        && let Some(rest) = trimmed.get(dot_count..)
        && let Some(item) = rest.strip_prefix(' ')
    {
        return Some((true, dot_count, item));
    }
    let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0
        && line == trimmed
        && let Some(rest) = trimmed.get(digits..)
        && let Some(item) = rest.strip_prefix(". ")
    {
        return Some((true, 1, item));
    }
    None
}

fn inline_admonition(line: &str) -> Option<(AdmonitionKind, &str)> {
    let (head, tail) = line.split_once(": ")?;
    let kind = AdmonitionKind::from_upper(head)?;
    Some((kind, tail))
}

#[derive(Default)]
struct PendingAttr {
    source_lang: Option<String>,
    admonition: Option<AdmonitionKind>,
    table_header: bool,
    table_attr: bool,
    list_start: Option<u64>,
    span: Option<Range<usize>>,
}

fn parse_attr_line(line: Line<'_>) -> Result<Option<PendingAttr>> {
    let trimmed = line.text.trim();
    if !(trimmed.starts_with('[') && trimmed.ends_with(']')) {
        return Ok(None);
    }
    let inner = trimmed.get(1..trimmed.len() - 1).unwrap_or_default().trim();
    if let Some(kind) = AdmonitionKind::from_upper(inner) {
        return Ok(Some(PendingAttr {
            admonition: Some(kind),
            span: Some(line.start..line.end),
            ..PendingAttr::default()
        }));
    }
    if inner == "source" {
        return Ok(Some(PendingAttr {
            source_lang: Some(String::new()),
            span: Some(line.start..line.end),
            ..PendingAttr::default()
        }));
    }
    if let Some(rest) = inner.strip_prefix("source,") {
        let lang = rest.split(',').next().unwrap_or_default().trim();
        if lang
            .bytes()
            .any(|b| b.is_ascii_whitespace() || matches!(b, b'"' | b'\'' | b'`'))
        {
            return Err(Error::invalid(
                "asciidoc_attribute",
                "use an identifier for [source,<language>]",
            )
            .at(line.start));
        }
        return Ok(Some(PendingAttr {
            source_lang: Some(lang.to_owned()),
            span: Some(line.start..line.end),
            ..PendingAttr::default()
        }));
    }
    if let Some(num) = inner.strip_prefix("start=") {
        let start = num
            .trim_matches('"')
            .parse::<u64>()
            .ok()
            .filter(|n| *n >= 1)
            .ok_or_else(|| {
                Error::invalid("asciidoc_list_start", "use a positive integer in [start=N]")
                    .at(line.start)
            })?;
        return Ok(Some(PendingAttr {
            list_start: Some(start),
            span: Some(line.start..line.end),
            ..PendingAttr::default()
        }));
    }
    if inner.contains("%header") || inner.starts_with("cols=") || inner == "options=\"header\"" {
        return Ok(Some(PendingAttr {
            table_header: inner.contains("%header") || inner.contains("header"),
            table_attr: true,
            span: Some(line.start..line.end),
            ..PendingAttr::default()
        }));
    }
    Err(unsupported(
        "asciidoc_attribute",
        "unsupported AsciiDoc block attribute; supported attributes are [source,<lang>], [NOTE..CAUTION], [start=N], [%header] and [cols=...]",
        line.start,
    ))
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: deterministic single-pass block scanner over bounded AsciiDoc constructs"
)]
fn parse_blocks(
    lines: &[Line<'_>],
    budget: &mut Budget<'_>,
    syntax: &mut Vec<(&'static str, Range<usize>)>,
    depth: u64,
) -> Result<Vec<Block>> {
    budget.depth(depth, "AsciiDoc block nesting")?;
    let mut blocks = Vec::new();
    let mut idx = 0;
    let mut pending = PendingAttr::default();

    while let Some(&line) = lines.get(idx) {
        check_cancel(budget.cancel)?;
        let trimmed = line.text.trim_end();
        if trimmed.is_empty() {
            if let Some(span) = pending.span.take() {
                return Err(Error::invalid(
                    "asciidoc_dangling_attribute",
                    "attach block attribute directly to the block that follows it",
                )
                .at(span.start));
            }
            idx += 1;
            continue;
        }
        if trimmed.starts_with("//") && !trimmed.starts_with("///") {
            budget.push(syntax, ("comment", line.start..line.end))?;
            idx += 1;
            continue;
        }
        if trimmed.starts_with("include::") {
            return Err(unsupported(
                "asciidoc_include_forbidden",
                "include:: directives are disallowed; supply a self-contained UTF-8 document",
                line.start,
            ));
        }
        if trimmed == "++++" {
            return Err(unsupported(
                "asciidoc_passthrough_forbidden",
                "raw passthrough blocks (++++) are disallowed",
                line.start,
            ));
        }
        if let Some(attr) = parse_attr_line(line)? {
            if let Some(span) = &attr.span {
                budget.push(syntax, ("block-attribute", span.clone()))?;
            }
            pending = PendingAttr {
                table_header: pending.table_header || attr.table_header,
                table_attr: pending.table_attr || attr.table_attr,
                source_lang: attr.source_lang.or(pending.source_lang),
                admonition: attr.admonition.or(pending.admonition),
                list_start: attr.list_start.or(pending.list_start),
                span: pending.span.or(attr.span),
            };
            idx += 1;
            continue;
        }

        // Heading (= .. ======)
        let eq_prefix = trimmed.bytes().take_while(|b| *b == b'=').count();
        if eq_prefix > 0 && trimmed != "====" {
            if pending.span.is_some() {
                return Err(Error::invalid(
                    "asciidoc_dangling_attribute",
                    "unexpected block attribute before heading",
                )
                .at(line.start));
            }
            let Some((level, title)) = heading_prefix(trimmed) else {
                return Err(Error::invalid(
                    "asciidoc_heading",
                    "use 1 to 6 '=' characters followed by a space and non-empty title",
                )
                .at(line.start));
            };
            budget.unit()?;
            budget.push(
                syntax,
                (
                    "heading-marker",
                    line.start..line.start + usize::from(level),
                ),
            )?;
            let title_offset = line.start + (line.text.len() - title.len());
            let inlines = parse_inlines(title, title_offset, budget, syntax, depth + 1)?;
            budget.push(
                &mut blocks,
                Block::Heading {
                    level,
                    inlines,
                    span: line.start..line.end,
                },
            )?;
            idx += 1;
            continue;
        }

        // Thematic break (''')
        if trimmed == "'''" {
            if pending.span.is_some() {
                return Err(Error::invalid(
                    "asciidoc_dangling_attribute",
                    "unexpected block attribute before thematic break",
                )
                .at(line.start));
            }
            budget.unit()?;
            budget.push(syntax, ("thematic-break", line.start..line.end))?;
            budget.push(
                &mut blocks,
                Block::ThematicBreak {
                    span: line.start..line.end,
                },
            )?;
            idx += 1;
            continue;
        }

        // Listing code block (----) or fenced code block (```)
        if (trimmed.len() >= 4 && trimmed.bytes().all(|b| b == b'-')) || trimmed.starts_with("```")
        {
            let is_backtick = trimmed.starts_with("```");
            let fence = if is_backtick {
                let ticks = trimmed.bytes().take_while(|b| *b == b'`').count();
                trimmed.get(..ticks).unwrap_or("```")
            } else {
                trimmed
            };
            let fence_lang = if is_backtick {
                trimmed.get(fence.len()..).unwrap_or_default().trim()
            } else {
                ""
            };
            let attr = std::mem::take(&mut pending);
            if attr.admonition.is_some() || attr.table_attr || attr.list_start.is_some() {
                return Err(Error::invalid(
                    "asciidoc_dangling_attribute",
                    "incompatible attribute before code block",
                )
                .at(attr.span.map_or(line.start, |s| s.start)));
            }
            let language = if !fence_lang.is_empty() {
                fence_lang.to_owned()
            } else {
                attr.source_lang.unwrap_or_default()
            };
            let open_start = attr.span.map_or(line.start, |s| s.start);
            budget.push(syntax, ("code-delimiter", line.start..line.end))?;
            idx += 1;
            let mut code = String::new();
            let mut closed_end = None;
            while let Some(&inner) = lines.get(idx) {
                check_cancel(budget.cancel)?;
                if inner.text.trim_end() == fence {
                    budget.push(syntax, ("code-delimiter", inner.start..inner.end))?;
                    closed_end = Some(inner.end);
                    idx += 1;
                    break;
                }
                budget.scalar(
                    code.len()
                        .saturating_add(inner.text.len())
                        .saturating_add(1),
                    "AsciiDoc code block",
                )?;
                code.push_str(inner.text);
                code.push('\n');
                idx += 1;
            }
            let Some(end) = closed_end else {
                return Err(Error::invalid(
                    "asciidoc_unterminated_code",
                    "close the listing or fenced code block",
                )
                .at(open_start));
            };
            budget.unit()?;
            budget.charge_named(code.len() + language.len(), "AsciiDoc code block text")?;
            budget.push(
                &mut blocks,
                Block::CodeBlock {
                    language,
                    code,
                    span: open_start..end,
                },
            )?;
            continue;
        }

        // Delimited admonition ([NOTE]\n==== ... ====)
        if trimmed == "====" {
            let attr = std::mem::take(&mut pending);
            let Some(kind) = attr.admonition else {
                return Err(Error::invalid(
                    "asciidoc_admonition_kind",
                    "precede ==== admonition block with [NOTE], [TIP], [IMPORTANT], [WARNING] or [CAUTION]",
                )
                .at(line.start));
            };
            let open_start = attr.span.map_or(line.start, |s| s.start);
            budget.push(syntax, ("admonition-delimiter", line.start..line.end))?;
            idx += 1;
            let start_idx = idx;
            let mut closed_end = None;
            while let Some(&inner) = lines.get(idx) {
                if inner.text.trim_end() == "====" {
                    budget.push(syntax, ("admonition-delimiter", inner.start..inner.end))?;
                    closed_end = Some(inner.end);
                    break;
                }
                idx += 1;
            }
            let Some(end) = closed_end else {
                return Err(Error::invalid(
                    "asciidoc_unterminated_admonition",
                    "close the ==== admonition block",
                )
                .at(open_start));
            };
            let inner_lines = lines.get(start_idx..idx).unwrap_or_default();
            idx += 1;
            let inner_blocks = parse_blocks(inner_lines, budget, syntax, depth + 1)?;
            budget.unit()?;
            budget.push(
                &mut blocks,
                Block::Admonition {
                    kind,
                    blocks: inner_blocks,
                    span: open_start..end,
                },
            )?;
            continue;
        }

        // Delimited blockquote (____ ... ____)
        if trimmed == "____" {
            if pending.span.is_some() {
                return Err(Error::invalid(
                    "asciidoc_dangling_attribute",
                    "unexpected attribute before quote block",
                )
                .at(line.start));
            }
            budget.push(syntax, ("quote-delimiter", line.start..line.end))?;
            idx += 1;
            let start_idx = idx;
            let mut nest = 1usize;
            let mut closed_end = None;
            while let Some(&inner) = lines.get(idx) {
                if inner.text.trim_end() == "____" {
                    nest -= 1;
                    if nest == 0 {
                        budget.push(syntax, ("quote-delimiter", inner.start..inner.end))?;
                        closed_end = Some(inner.end);
                        break;
                    }
                }
                idx += 1;
            }
            let Some(end) = closed_end else {
                return Err(Error::invalid(
                    "asciidoc_unterminated_quote",
                    "close the ____ quote block",
                )
                .at(line.start));
            };
            let inner_lines = lines.get(start_idx..idx).unwrap_or_default();
            idx += 1;
            let inner_blocks = parse_blocks(inner_lines, budget, syntax, depth + 1)?;
            budget.unit()?;
            budget.push(
                &mut blocks,
                Block::BlockQuote {
                    blocks: inner_blocks,
                    span: line.start..end,
                },
            )?;
            continue;
        }

        // > quote lines
        if trimmed == ">" || trimmed.starts_with("> ") {
            if pending.span.is_some() {
                return Err(Error::invalid(
                    "asciidoc_dangling_attribute",
                    "unexpected attribute before quote block",
                )
                .at(line.start));
            }
            let open_start = line.start;
            let mut end = line.end;
            let mut stripped = Vec::new();
            while let Some(&qline) = lines.get(idx) {
                let qt = qline.text.trim_end();
                let inner_text = if qt == ">" {
                    ""
                } else if let Some(rest) = qline.text.strip_prefix("> ") {
                    rest
                } else {
                    break;
                };
                budget.push(syntax, ("quote-marker", qline.start..qline.start + 1))?;
                let shift = qline.text.len() - inner_text.len();
                stripped.push(Line {
                    text: inner_text,
                    start: qline.start + shift,
                    end: qline.end,
                });
                end = qline.end;
                idx += 1;
            }
            let inner_blocks = parse_blocks(&stripped, budget, syntax, depth + 1)?;
            budget.unit()?;
            budget.push(
                &mut blocks,
                Block::BlockQuote {
                    blocks: inner_blocks,
                    span: open_start..end,
                },
            )?;
            continue;
        }

        // Pipe table (|=== ... |===)
        if trimmed == "|===" {
            let attr = std::mem::take(&mut pending);
            if attr.source_lang.is_some() || attr.admonition.is_some() || attr.list_start.is_some()
            {
                return Err(Error::invalid(
                    "asciidoc_dangling_attribute",
                    "incompatible attribute before |=== table",
                )
                .at(attr.span.map_or(line.start, |s| s.start)));
            }
            let open_start = attr.span.map_or(line.start, |s| s.start);
            budget.push(syntax, ("table-delimiter", line.start..line.end))?;
            idx += 1;
            let start_idx = idx;
            let mut closed_end = None;
            while let Some(&inner) = lines.get(idx) {
                if inner.text.trim_end() == "|===" {
                    budget.push(syntax, ("table-delimiter", inner.start..inner.end))?;
                    closed_end = Some(inner.end);
                    break;
                }
                idx += 1;
            }
            let Some(end) = closed_end else {
                return Err(
                    Error::invalid("asciidoc_unterminated_table", "close the |=== table")
                        .at(open_start),
                );
            };
            let table_lines = lines.get(start_idx..idx).unwrap_or_default();
            idx += 1;
            let table = parse_table(
                table_lines,
                attr.table_header,
                open_start..end,
                budget,
                syntax,
                depth + 1,
            )?;
            budget.push(&mut blocks, table)?;
            continue;
        }

        // Single-line admonition (NOTE: ...)
        if let Some((kind, body)) = inline_admonition(trimmed) {
            if pending.span.is_some() {
                return Err(Error::invalid(
                    "asciidoc_dangling_attribute",
                    "unexpected attribute before inline admonition",
                )
                .at(line.start));
            }
            let label_len = kind.upper().len() + 1;
            budget.push(
                syntax,
                ("admonition-label", line.start..line.start + label_len),
            )?;
            let mut para_text = body.to_owned();
            let start = line.start;
            let mut end = line.end;
            let body_start = line.start + label_len + 1;
            idx += 1;
            while let Some(&next) = lines.get(idx) {
                if is_block_boundary(next.text) {
                    break;
                }
                para_text.push('\n');
                para_text.push_str(next.text.trim_end());
                end = next.end;
                idx += 1;
            }
            budget.unit()?;
            let inlines = parse_inlines(&para_text, body_start, budget, syntax, depth + 2)?;
            let para = Block::Paragraph {
                inlines,
                span: body_start..end,
            };
            budget.push(
                &mut blocks,
                Block::Admonition {
                    kind,
                    blocks: vec![para],
                    span: start..end,
                },
            )?;
            continue;
        }

        // List (*, **, -, ., .., 1.)
        if let Some((ordered, level, _)) = list_marker(trimmed) {
            let attr = std::mem::take(&mut pending);
            if attr.source_lang.is_some()
                || attr.admonition.is_some()
                || attr.table_attr
                || (!ordered && attr.list_start.is_some())
            {
                return Err(Error::invalid(
                    "asciidoc_dangling_attribute",
                    "incompatible attribute before list",
                )
                .at(attr.span.map_or(line.start, |s| s.start)));
            }
            let (list_block, next_idx) = parse_list(
                lines,
                idx,
                ordered,
                level,
                attr.list_start.unwrap_or(1),
                attr.span.map_or(line.start, |s| s.start),
                budget,
                syntax,
                depth + 1,
            )?;
            idx = next_idx;
            budget.push(&mut blocks, list_block)?;
            continue;
        }

        if let Some(span) = pending.span.take() {
            return Err(Error::invalid(
                "asciidoc_dangling_attribute",
                "block attribute does not match the paragraph that follows",
            )
            .at(span.start));
        }

        // Block image (image::src[alt]) -> single-image paragraph
        if let Some(rest) = trimmed.strip_prefix("image::")
            && let Some(bracket) = rest.find('[')
            && rest.ends_with(']')
        {
            let src = rest.get(..bracket).unwrap_or_default();
            let inner = rest.get(bracket + 1..rest.len() - 1).unwrap_or_default();
            let (alt, title) = parse_image_attrs(inner);
            budget.unit()?;
            budget.scalar(src.len().max(alt.len()).max(title.len()), "AsciiDoc image")?;
            let img = Inline::Image {
                src: src.to_owned(),
                alt,
                title,
                span: line.start..line.end,
            };
            budget.push(
                &mut blocks,
                Block::Paragraph {
                    inlines: vec![img],
                    span: line.start..line.end,
                },
            )?;
            idx += 1;
            continue;
        }

        // Paragraph
        let start = line.start;
        let mut end = line.end;
        let mut text = String::from(trimmed);
        idx += 1;
        while let Some(&next) = lines.get(idx) {
            if is_block_boundary(next.text) {
                break;
            }
            text.push('\n');
            text.push_str(next.text.trim_end());
            end = next.end;
            idx += 1;
        }
        budget.unit()?;
        budget.scalar(text.len(), "AsciiDoc paragraph")?;
        let inlines = parse_inlines(&text, start, budget, syntax, depth + 1)?;
        budget.push(
            &mut blocks,
            Block::Paragraph {
                inlines,
                span: start..end,
            },
        )?;
    }

    if let Some(span) = pending.span {
        return Err(Error::invalid(
            "asciidoc_dangling_attribute",
            "trailing block attribute at end of document",
        )
        .at(span.start));
    }
    Ok(blocks)
}

#[expect(
    clippy::too_many_arguments,
    reason = "J-INTERFACE: recursive nested list parser shares line slice, index, list start, budget and syntax collector"
)]
fn parse_list(
    lines: &[Line<'_>],
    mut idx: usize,
    ordered: bool,
    level: usize,
    start_num: u64,
    open_start: usize,
    budget: &mut Budget<'_>,
    syntax: &mut Vec<(&'static str, Range<usize>)>,
    depth: u64,
) -> Result<(Block, usize)> {
    budget.depth(depth, "AsciiDoc list nesting")?;
    let mut items = Vec::new();
    let mut list_end = open_start;
    while let Some(&line) = lines.get(idx) {
        let trimmed = line.text.trim_end();
        if trimmed.is_empty() {
            // Look ahead: if next non-empty line continues this list at the same level, consume blank line.
            let mut look = idx + 1;
            while let Some(&peek) = lines.get(look) {
                if !peek.text.trim_end().is_empty() {
                    break;
                }
                look += 1;
            }
            if lines
                .get(look)
                .and_then(|peek| list_marker(peek.text.trim_end()))
                .is_some_and(|(ord, lvl, _)| ord == ordered && lvl == level)
            {
                idx = look;
                continue;
            }
            break;
        }
        let Some((ord, lvl, item_text)) = list_marker(trimmed) else {
            break;
        };
        if lvl < level || (lvl == level && ord != ordered) {
            break;
        }
        if lvl > level {
            return Err(Error::invalid(
                "asciidoc_list_level",
                "nested list item must follow a parent list item",
            )
            .at(line.start));
        }
        let item_start = line.start;
        let mut item_end = line.end;
        let marker_end = line.end.saturating_sub(item_text.len());
        budget.push(syntax, ("list-marker", line.start..marker_end))?;
        let text_start = marker_end;
        let mut para_text = item_text.to_owned();
        idx += 1;

        while let Some(&next) = lines.get(idx) {
            let nt = next.text.trim_end();
            if nt.is_empty() || is_block_boundary(nt) {
                break;
            }
            para_text.push('\n');
            para_text.push_str(nt.trim_start());
            item_end = next.end;
            idx += 1;
        }

        let mut item_blocks = Vec::new();
        if !para_text.is_empty() {
            let inlines = parse_inlines(&para_text, text_start, budget, syntax, depth + 1)?;
            item_blocks.push(Block::Paragraph {
                inlines,
                span: text_start..item_end,
            });
        }

        // Parse any nested child lists directly attached under this item.
        while let Some(&next) = lines.get(idx) {
            let nt = next.text.trim_end();
            let Some((child_ord, child_lvl, _)) = list_marker(nt) else {
                break;
            };
            if child_lvl <= level {
                break;
            }
            let (child_list, next_idx) = parse_list(
                lines,
                idx,
                child_ord,
                child_lvl,
                1,
                next.start,
                budget,
                syntax,
                depth + 1,
            )?;
            if let Block::List { span, .. } = &child_list {
                item_end = span.end;
            }
            item_blocks.push(child_list);
            idx = next_idx;
        }

        budget.unit()?;
        list_end = item_end;
        budget.push(
            &mut items,
            ListItem {
                blocks: item_blocks,
                span: item_start..item_end,
            },
        )?;
    }

    budget.unit()?;
    Ok((
        Block::List {
            ordered,
            start: if ordered { start_num } else { 1 },
            items,
            span: open_start..list_end,
        },
        idx,
    ))
}

fn parse_table(
    lines: &[Line<'_>],
    explicit_header: bool,
    span: Range<usize>,
    budget: &mut Budget<'_>,
    syntax: &mut Vec<(&'static str, Range<usize>)>,
    depth: u64,
) -> Result<Block> {
    budget.depth(depth, "AsciiDoc table depth")?;
    let mut rows = Vec::new();
    let mut first_row_blank_after = false;
    let mut expected_cols: Option<usize> = None;

    for (row_idx, &line) in lines.iter().enumerate() {
        let trimmed = line.text.trim();
        if trimmed.is_empty() {
            if rows.len() == 1 {
                first_row_blank_after = true;
            }
            continue;
        }
        if !trimmed.starts_with('|') {
            return Err(Error::invalid(
                "asciidoc_table_row",
                "start every non-empty |=== table row with '|'",
            )
            .at(line.start));
        }
        let raw_cells = split_pipe_cells(trimmed);
        if raw_cells.is_empty() {
            return Err(Error::invalid(
                "asciidoc_table_row",
                "supply at least one cell in table row",
            )
            .at(line.start));
        }
        if let Some(cols) = expected_cols {
            if raw_cells.len() != cols {
                return Err(Error::invalid(
                    "asciidoc_table_width",
                    "every row in |=== table must have the same number of columns",
                )
                .at(line.start));
            }
        } else {
            expected_cols = Some(raw_cells.len());
        }
        let mut cells = Vec::with_capacity(raw_cells.len());
        for cell_text in raw_cells {
            budget.unit()?;
            let inlines = parse_inlines(cell_text, line.start, budget, syntax, depth + 1)?;
            cells.push(TableCell {
                inlines,
                span: line.start..line.end,
            });
        }
        let _ = row_idx;
        budget.unit()?;
        budget.push(
            &mut rows,
            TableRow {
                cells,
                span: line.start..line.end,
            },
        )?;
    }
    if rows.is_empty() {
        return Err(Error::invalid(
            "asciidoc_table_empty",
            "supply at least one row inside |=== table",
        )
        .at(span.start));
    }
    let has_header = explicit_header || (first_row_blank_after && rows.len() > 1);
    budget.unit()?;
    Ok(Block::Table {
        has_header,
        rows,
        span,
    })
}

fn split_pipe_cells(line: &str) -> Vec<&str> {
    // Strip leading '|' (and optional trailing '|' if used symmetrically).
    let rest = line.strip_prefix('|').unwrap_or(line);
    let mut cells = Vec::new();
    let bytes = rest.as_bytes();
    let mut start = 0;
    let mut i = 0;
    let mut in_code = false;
    let mut bracket_depth = 0usize;
    while let Some(&b) = bytes.get(i) {
        match b {
            b'\\' => {
                i += 2;
                continue;
            }
            b'`' => in_code = !in_code,
            b'[' if !in_code => bracket_depth += 1,
            b']' if !in_code => bracket_depth = bracket_depth.saturating_sub(1),
            b'|' if !in_code && bracket_depth == 0 => {
                cells.push(rest.get(start..i).unwrap_or_default().trim());
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    let tail = rest.get(start..).unwrap_or_default().trim();
    // Allow optional trailing '|' only when there was already at least one cell and tail is empty.
    if !(tail.is_empty() && !cells.is_empty() && rest.trim_end().ends_with('|')) {
        cells.push(tail);
    }
    cells
}

fn parse_image_attrs(inner: &str) -> (String, String) {
    if let Some((alt, rest)) = inner.split_once(',') {
        let rest = rest.trim();
        let title = rest
            .strip_prefix("title=")
            .unwrap_or(rest)
            .trim()
            .trim_matches('"')
            .to_owned();
        (unescape_attr(alt.trim()), unescape_attr(&title))
    } else {
        (unescape_attr(inner), String::new())
    }
}

fn parse_link_bracket(inner: &str) -> (String, String) {
    if let Some(idx) = inner.find(",title=\"")
        && inner.ends_with('"')
    {
        let label = inner.get(..idx).unwrap_or_default();
        let title = inner
            .get(idx + ",title=\"".len()..inner.len() - 1)
            .unwrap_or_default();
        return (unescape_attr(label), unescape_attr(title));
    }
    (unescape_attr(inner), String::new())
}

fn unescape_attr(s: &str) -> String {
    s.replace("\\]", "]").replace("\\\\", "\\")
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: bounded inline tokenizer over code spans, links, images, emphasis, strong and hard breaks"
)]
fn parse_inlines(
    text: &str,
    base: usize,
    budget: &mut Budget<'_>,
    syntax: &mut Vec<(&'static str, Range<usize>)>,
    depth: u64,
) -> Result<Vec<Inline>> {
    budget.depth(depth, "AsciiDoc inline nesting")?;
    let mut out = Vec::new();
    let mut plain = String::new();
    let mut plain_start = base;
    let bytes = text.as_bytes();
    let mut i = 0;

    let flush_plain = |plain: &mut String,
                       plain_start: usize,
                       end: usize,
                       out: &mut Vec<Inline>,
                       budget: &mut Budget<'_>|
     -> Result<()> {
        if !plain.is_empty() {
            let taken = std::mem::take(plain);
            budget.unit()?;
            budget.scalar(taken.len(), "AsciiDoc text run")?;
            budget.charge_named(taken.len(), "AsciiDoc text run")?;
            budget.push(
                out,
                Inline::Text {
                    text: taken,
                    span: plain_start..end,
                },
            )?;
        }
        Ok(())
    };

    while i < bytes.len() {
        check_cancel(budget.cancel)?;
        let rest = text.get(i..).unwrap_or_default();

        // Hard break: " +\n"
        if rest.starts_with(" +\n") {
            flush_plain(&mut plain, plain_start, base + i, &mut out, budget)?;
            budget.unit()?;
            budget.push(syntax, ("hard-break", base + i..base + i + 3))?;
            budget.push(
                &mut out,
                Inline::HardBreak {
                    span: base + i..base + i + 3,
                },
            )?;
            i += 3;
            plain_start = base + i;
            continue;
        }

        // Soft newline inside paragraph -> single ASCII space
        if bytes.get(i) == Some(&b'\n') {
            if plain.is_empty() {
                plain_start = base + i;
            }
            plain.push(' ');
            i += 1;
            continue;
        }

        // Backslash escape for AsciiDoc punctuation
        if bytes.get(i) == Some(&b'\\')
            && let Some(&next) = bytes.get(i + 1)
            && matches!(next, b'*' | b'_' | b'`' | b'[' | b']' | b'|' | b'\\')
        {
            if plain.is_empty() {
                plain_start = base + i;
            }
            plain.push(char::from(next));
            i += 2;
            continue;
        }

        // Inline image: image:src[alt]
        if let Some(after_prefix) = rest.strip_prefix("image:")
            && !after_prefix.starts_with(':')
            && let Some((target, bracket_inner, consumed)) = scan_macro_target(after_prefix)
        {
            flush_plain(&mut plain, plain_start, base + i, &mut out, budget)?;
            let total = "image:".len() + consumed;
            let (alt, title) = parse_image_attrs(bracket_inner);
            budget.unit()?;
            budget.scalar(
                target.len().max(alt.len()).max(title.len()),
                "AsciiDoc image",
            )?;
            budget.push(
                &mut out,
                Inline::Image {
                    src: target.to_owned(),
                    alt,
                    title,
                    span: base + i..base + i + total,
                },
            )?;
            i += total;
            plain_start = base + i;
            continue;
        }

        // Explicit link macro: link:url[label]
        if let Some(after_prefix) = rest.strip_prefix("link:")
            && let Some((url, bracket_inner, consumed)) = scan_macro_target(after_prefix)
        {
            flush_plain(&mut plain, plain_start, base + i, &mut out, budget)?;
            let total = "link:".len() + consumed;
            let (label, title) = parse_link_bracket(bracket_inner);
            let label_text = if label.is_empty() {
                url.to_owned()
            } else {
                label
            };
            let children = parse_inlines(&label_text, base + i, budget, syntax, depth + 1)?;
            budget.unit()?;
            budget.scalar(url.len().max(title.len()), "AsciiDoc link")?;
            budget.push(
                &mut out,
                Inline::Link {
                    url: url.to_owned(),
                    title,
                    children,
                    span: base + i..base + i + total,
                },
            )?;
            i += total;
            plain_start = base + i;
            continue;
        }

        // Autolink with bracket: https://...[label], http://...[label], mailto:...[label]
        if (rest.starts_with("https://")
            || rest.starts_with("http://")
            || rest.starts_with("mailto:"))
            && let Some((url, bracket_inner, consumed)) = scan_macro_target(rest)
        {
            flush_plain(&mut plain, plain_start, base + i, &mut out, budget)?;
            let (label, title) = parse_link_bracket(bracket_inner);
            let label_text = if label.is_empty() {
                url.to_owned()
            } else {
                label
            };
            let children = parse_inlines(&label_text, base + i, budget, syntax, depth + 1)?;
            budget.unit()?;
            budget.scalar(url.len().max(title.len()), "AsciiDoc link")?;
            budget.push(
                &mut out,
                Inline::Link {
                    url: url.to_owned(),
                    title,
                    children,
                    span: base + i..base + i + consumed,
                },
            )?;
            i += consumed;
            plain_start = base + i;
            continue;
        }

        // Monospace code span: ``...`` or `...`
        if bytes.get(i) == Some(&b'`') {
            let double = bytes.get(i + 1) == Some(&b'`');
            let delim = if double { "``" } else { "`" };
            let dlen = delim.len();
            if let Some(after) = rest.get(dlen..)
                && let Some(close_rel) = after.find(delim)
            {
                let code_str = after.get(..close_rel).unwrap_or_default();
                if !code_str.is_empty() {
                    flush_plain(&mut plain, plain_start, base + i, &mut out, budget)?;
                    let total = dlen + close_rel + dlen;
                    budget.unit()?;
                    budget.scalar(code_str.len(), "AsciiDoc code span")?;
                    budget.push(
                        &mut out,
                        Inline::Code {
                            text: code_str.replace('\n', " "),
                            span: base + i..base + i + total,
                        },
                    )?;
                    i += total;
                    plain_start = base + i;
                    continue;
                }
            }
        }

        // Strong (**...** or *...*) and Emphasis (__...__ or _..._)
        let mut matched_delim = false;
        for (ch, is_strong) in [(b'*', true), (b'_', false)] {
            if bytes.get(i) == Some(&ch) {
                let double = bytes.get(i + 1) == Some(&ch);
                let delim = match (is_strong, double) {
                    (true, true) => "**",
                    (true, false) => "*",
                    (false, true) => "__",
                    (false, false) => "_",
                };
                let prev_word =
                    i > 0 && bytes.get(i - 1).is_some_and(|b| b.is_ascii_alphanumeric());
                if !double && prev_word {
                    break;
                }
                let dlen = delim.len();
                if let Some(after) = rest.get(dlen..)
                    && let Some(close_rel) = find_closing_delim(after, delim, double)
                {
                    let inner = after.get(..close_rel).unwrap_or_default();
                    if !inner.trim().is_empty() {
                        flush_plain(&mut plain, plain_start, base + i, &mut out, budget)?;
                        let total = dlen + close_rel + dlen;
                        let children =
                            parse_inlines(inner, base + i + dlen, budget, syntax, depth + 1)?;
                        budget.unit()?;
                        let node = if is_strong {
                            Inline::Strong {
                                children,
                                span: base + i..base + i + total,
                            }
                        } else {
                            Inline::Emphasis {
                                children,
                                span: base + i..base + i + total,
                            }
                        };
                        budget.push(&mut out, node)?;
                        i += total;
                        plain_start = base + i;
                        matched_delim = true;
                        break;
                    }
                }
            }
        }
        if matched_delim {
            continue;
        }
        let ch = rest.chars().next().unwrap_or('\0');
        if plain.is_empty() {
            plain_start = base + i;
        }
        plain.push(ch);
        i += ch.len_utf8().max(1);
    }

    flush_plain(
        &mut plain,
        plain_start,
        base + bytes.len(),
        &mut out,
        budget,
    )?;
    Ok(out)
}

fn find_closing_delim(after: &str, delim: &str, unconstrained: bool) -> Option<usize> {
    let bytes = after.as_bytes();
    let dbyte = delim.as_bytes().first().copied()?;
    let dlen = delim.len();
    let mut at = 0;
    while at + dlen <= bytes.len() {
        if bytes.get(at) == Some(&b'\\') {
            at += 2;
            continue;
        }
        if after.get(at..)?.starts_with(delim) {
            let prev_space = at > 0 && bytes.get(at - 1).is_some_and(u8::is_ascii_whitespace);
            let next_word =
                !unconstrained && bytes.get(at + dlen).is_some_and(u8::is_ascii_alphanumeric);
            let extra_same = !unconstrained && bytes.get(at + dlen) == Some(&dbyte);
            if !prev_space && !next_word && !extra_same && at > 0 {
                return Some(at);
            }
        }
        at += 1;
    }
    None
}

fn scan_macro_target(s: &str) -> Option<(&str, &str, usize)> {
    let bracket = s.find('[')?;
    let target = s.get(..bracket)?;
    if target.is_empty()
        || target
            .bytes()
            .any(|b| b.is_ascii_whitespace() || b == b'\n')
    {
        return None;
    }
    let after = s.get(bracket + 1..)?;
    let bytes = after.as_bytes();
    let mut j = 0;
    while let Some(&b) = bytes.get(j) {
        if b == b'\\' {
            j += 2;
            continue;
        }
        if b == b']' {
            let inner = after.get(..j)?;
            return Some((target, inner, bracket + 1 + j + 1));
        }
        j += 1;
    }
    None
}

// --- Canonical AsciiDoc Serializer ---

fn escape_inline_text(text: &str, in_table: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if matches!(ch, '*' | '_' | '`' | '\\') || (in_table && ch == '|') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn escape_bracket(text: &str) -> String {
    text.replace('\\', "\\\\").replace(']', "\\]")
}

fn write_inlines_adoc(
    inlines: &[Inline],
    out: &mut Vec<u8>,
    maximum: u64,
    in_table: bool,
) -> Result<()> {
    for inline in inlines {
        match inline {
            Inline::Text { text, .. } => {
                append(out, escape_inline_text(text, in_table).as_bytes(), maximum)?;
            }
            Inline::Emphasis { children, .. } => {
                append(out, b"__", maximum)?;
                write_inlines_adoc(children, out, maximum, in_table)?;
                append(out, b"__", maximum)?;
            }
            Inline::Strong { children, .. } => {
                append(out, b"**", maximum)?;
                write_inlines_adoc(children, out, maximum, in_table)?;
                append(out, b"**", maximum)?;
            }
            Inline::Code { text, .. } => {
                let delim: &[u8] = if text.contains('`') { b"``" } else { b"`" };
                append(out, delim, maximum)?;
                append(out, text.as_bytes(), maximum)?;
                append(out, delim, maximum)?;
            }
            Inline::Link {
                url,
                title,
                children,
                ..
            } => {
                if url.starts_with("https://") || url.starts_with("http://") {
                    append(out, url.as_bytes(), maximum)?;
                } else {
                    append(out, b"link:", maximum)?;
                    append(out, url.as_bytes(), maximum)?;
                }
                append(out, b"[", maximum)?;
                let mut label_buf = Vec::new();
                write_inlines_adoc(children, &mut label_buf, maximum, in_table)?;
                let label_str = String::from_utf8_lossy(&label_buf);
                append(out, escape_bracket(&label_str).as_bytes(), maximum)?;
                if !title.is_empty() {
                    append(out, b",title=\"", maximum)?;
                    append(out, escape_bracket(title).as_bytes(), maximum)?;
                    append(out, b"\"", maximum)?;
                }
                append(out, b"]", maximum)?;
            }
            Inline::Image {
                src, alt, title, ..
            } => {
                append(out, b"image:", maximum)?;
                append(out, src.as_bytes(), maximum)?;
                append(out, b"[", maximum)?;
                append(out, escape_bracket(alt).as_bytes(), maximum)?;
                if !title.is_empty() {
                    append(out, b",title=\"", maximum)?;
                    append(out, escape_bracket(title).as_bytes(), maximum)?;
                    append(out, b"\"", maximum)?;
                }
                append(out, b"]", maximum)?;
            }
            Inline::HardBreak { .. } => {
                if in_table {
                    append(out, b" ", maximum)?;
                } else {
                    append(out, b" +\n", maximum)?;
                }
            }
        }
    }
    Ok(())
}

fn write_blocks_adoc(
    blocks: &[Block],
    out: &mut Vec<u8>,
    maximum: u64,
    list_depth: usize,
    cancel: &dyn Cancellation,
) -> Result<()> {
    for (idx, block) in blocks.iter().enumerate() {
        check_cancel(cancel)?;
        if idx > 0 && list_depth == 0 {
            append(out, b"\n", maximum)?;
        }
        match block {
            Block::Heading { level, inlines, .. } => {
                for _ in 0..*level {
                    append(out, b"=", maximum)?;
                }
                append(out, b" ", maximum)?;
                write_inlines_adoc(inlines, out, maximum, false)?;
                append(out, b"\n", maximum)?;
            }
            Block::Paragraph { inlines, .. } => {
                write_inlines_adoc(inlines, out, maximum, false)?;
                append(out, b"\n", maximum)?;
            }
            Block::CodeBlock { language, code, .. } => {
                if !language.is_empty() {
                    append(out, b"[source,", maximum)?;
                    append(out, language.as_bytes(), maximum)?;
                    append(out, b"]\n", maximum)?;
                }
                let fence = choose_dash_fence(code);
                append(out, fence.as_bytes(), maximum)?;
                append(out, b"\n", maximum)?;
                append(out, code.as_bytes(), maximum)?;
                if !code.is_empty() && !code.ends_with('\n') {
                    append(out, b"\n", maximum)?;
                }
                append(out, fence.as_bytes(), maximum)?;
                append(out, b"\n", maximum)?;
            }
            Block::BlockQuote { blocks: inner, .. } => {
                append(out, b"____\n", maximum)?;
                write_blocks_adoc(inner, out, maximum, 0, cancel)?;
                append(out, b"____\n", maximum)?;
            }
            Block::Admonition {
                kind,
                blocks: inner,
                ..
            } => {
                if let [Block::Paragraph { inlines, .. }] = inner.as_slice()
                    && !inlines
                        .iter()
                        .any(|n| matches!(n, Inline::HardBreak { .. }))
                {
                    append(out, kind.upper().as_bytes(), maximum)?;
                    append(out, b": ", maximum)?;
                    write_inlines_adoc(inlines, out, maximum, false)?;
                    append(out, b"\n", maximum)?;
                } else {
                    append(out, b"[", maximum)?;
                    append(out, kind.upper().as_bytes(), maximum)?;
                    append(out, b"]\n====\n", maximum)?;
                    write_blocks_adoc(inner, out, maximum, 0, cancel)?;
                    append(out, b"====\n", maximum)?;
                }
            }
            Block::List {
                ordered,
                start,
                items,
                ..
            } => {
                let level = list_depth + 1;
                if *ordered && *start != 1 && level == 1 {
                    append(out, format!("[start={start}]\n").as_bytes(), maximum)?;
                }
                let marker_ch = if *ordered { b'.' } else { b'*' };
                for item in items {
                    for _ in 0..level {
                        append(out, std::slice::from_ref(&marker_ch), maximum)?;
                    }
                    append(out, b" ", maximum)?;
                    for (b_idx, iblock) in item.blocks.iter().enumerate() {
                        match iblock {
                            Block::Paragraph { inlines, .. } if b_idx == 0 => {
                                write_inlines_adoc(inlines, out, maximum, false)?;
                                append(out, b"\n", maximum)?;
                            }
                            Block::List { .. } => {
                                write_blocks_adoc(
                                    std::slice::from_ref(iblock),
                                    out,
                                    maximum,
                                    level,
                                    cancel,
                                )?;
                            }
                            _ => {
                                write_blocks_adoc(
                                    std::slice::from_ref(iblock),
                                    out,
                                    maximum,
                                    0,
                                    cancel,
                                )?;
                            }
                        }
                    }
                    if item.blocks.is_empty() {
                        append(out, b"\n", maximum)?;
                    }
                }
            }
            Block::Table {
                has_header, rows, ..
            } => {
                if *has_header {
                    append(out, b"[%header]\n", maximum)?;
                }
                append(out, b"|===\n", maximum)?;
                for row in rows {
                    for (c_idx, cell) in row.cells.iter().enumerate() {
                        if c_idx > 0 {
                            append(out, b" ", maximum)?;
                        }
                        append(out, b"| ", maximum)?;
                        write_inlines_adoc(&cell.inlines, out, maximum, true)?;
                    }
                    // A final pipe otherwise denotes the optional row terminator.
                    if row.cells.last().is_some_and(|cell| cell.inlines.is_empty()) {
                        append(out, b"|", maximum)?;
                    }
                    append(out, b"\n", maximum)?;
                }
                append(out, b"|===\n", maximum)?;
            }
            Block::ThematicBreak { .. } => {
                append(out, b"'''\n", maximum)?;
            }
        }
    }
    Ok(())
}

fn choose_dash_fence(code: &str) -> String {
    let mut len = 4usize;
    for line in code.lines() {
        let trimmed = line.trim_end();
        if trimmed.len() >= len && trimmed.bytes().all(|b| b == b'-') {
            len = trimmed.len() + 1;
        }
    }
    "-".repeat(len)
}

pub fn check(bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<()> {
    parse_document(bytes, limits, cancel).map(drop)
}

pub fn serialize(bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<Vec<u8>> {
    let (doc, held) = parse_document(bytes, limits, cancel)?;
    let mut budget = Budget::new(limits, cancel, held)?;
    let maximum = limits
        .output_bytes
        .min(limits.memory_bytes.saturating_sub(budget.charged()));
    let mut out = Vec::new();
    write_blocks_adoc(&doc.blocks, &mut out, maximum, 0, cancel)?;
    budget.charge_named(out.capacity(), "AsciiDoc serialized output")?;
    Ok(out)
}

pub fn compare(
    left: &[u8],
    right: &[u8],
    policy: &EquivalencePolicy<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<bool> {
    crate::json_support::validate_policy(policy)?;
    let mut sub = *limits;
    sub.memory_bytes /= 2;
    let a = serialize(left, &sub, cancel)?;
    let b = serialize(right, &sub, cancel)?;
    if policy.trivia == EquivalencePolicyTrivia::Significant && left != right {
        return Ok(false);
    }
    Ok(a == b)
}

// --- Semantic Occurrence Marks (aligned with HTML BodyFragment::marks addresses) ---

pub fn marks(bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<AsciiDocMarks> {
    let (doc, held) = parse_document(bytes, limits, cancel)?;
    let mut budget = Budget::new(limits, cancel, held)?;
    let mut result = AsciiDocMarks {
        values: Vec::new(),
        syntax: doc.syntax,
    };
    emit_block_marks(&doc.blocks, "node.0", &mut result, &mut budget)?;
    Ok(result)
}

fn push_mark(
    result: &mut AsciiDocMarks,
    budget: &mut Budget<'_>,
    kind: &'static str,
    address: String,
    value: String,
    span: Option<Range<usize>>,
) -> Result<()> {
    budget.unit()?;
    budget.charge(address.len().saturating_add(value.len()).saturating_add(32))?;
    budget.push(
        &mut result.values,
        MarkItem {
            kind,
            address,
            span,
            value,
        },
    )
}

fn emit_inline_marks(
    inlines: &[Inline],
    parent_addr: &str,
    start_ordinal: usize,
    result: &mut AsciiDocMarks,
    budget: &mut Budget<'_>,
) -> Result<usize> {
    let mut ordinal = start_ordinal;
    for inline in inlines {
        let addr = format!("{parent_addr}.{ordinal}");
        ordinal += 1;
        match inline {
            Inline::Text { text, span } => {
                push_mark(
                    result,
                    budget,
                    "decoded-text",
                    addr,
                    text.clone(),
                    Some(span.clone()),
                )?;
            }
            Inline::Emphasis { children, span } => {
                push_mark(
                    result,
                    budget,
                    "emphasis",
                    addr.clone(),
                    "em".to_owned(),
                    Some(span.clone()),
                )?;
                emit_inline_marks(children, &addr, 0, result, budget)?;
            }
            Inline::Strong { children, span } => {
                push_mark(
                    result,
                    budget,
                    "strong",
                    addr.clone(),
                    "strong".to_owned(),
                    Some(span.clone()),
                )?;
                emit_inline_marks(children, &addr, 0, result, budget)?;
            }
            Inline::Code { text, span } => {
                push_mark(
                    result,
                    budget,
                    "code-span",
                    addr.clone(),
                    "code".to_owned(),
                    Some(span.clone()),
                )?;
                if !text.is_empty() {
                    push_mark(
                        result,
                        budget,
                        "decoded-text",
                        format!("{addr}.0"),
                        text.clone(),
                        Some(span.clone()),
                    )?;
                }
            }
            Inline::Link {
                url,
                title,
                children,
                span,
            } => {
                push_mark(
                    result,
                    budget,
                    "link-use",
                    addr.clone(),
                    "a".to_owned(),
                    Some(span.clone()),
                )?;
                push_mark(
                    result,
                    budget,
                    "attribute",
                    format!("{addr}@href"),
                    url.clone(),
                    Some(span.clone()),
                )?;
                if !title.is_empty() {
                    push_mark(
                        result,
                        budget,
                        "attribute",
                        format!("{addr}@title"),
                        title.clone(),
                        Some(span.clone()),
                    )?;
                }
                emit_inline_marks(children, &addr, 0, result, budget)?;
            }
            Inline::Image {
                src,
                alt,
                title,
                span,
            } => {
                push_mark(
                    result,
                    budget,
                    "image",
                    addr.clone(),
                    "img".to_owned(),
                    Some(span.clone()),
                )?;
                push_mark(
                    result,
                    budget,
                    "attribute",
                    format!("{addr}@src"),
                    src.clone(),
                    Some(span.clone()),
                )?;
                push_mark(
                    result,
                    budget,
                    "attribute",
                    format!("{addr}@alt"),
                    alt.clone(),
                    Some(span.clone()),
                )?;
                if !title.is_empty() {
                    push_mark(
                        result,
                        budget,
                        "attribute",
                        format!("{addr}@title"),
                        title.clone(),
                        Some(span.clone()),
                    )?;
                }
            }
            Inline::HardBreak { span } => {
                push_mark(
                    result,
                    budget,
                    "hard-break",
                    addr,
                    "br".to_owned(),
                    Some(span.clone()),
                )?;
            }
        }
    }
    Ok(ordinal)
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: emits deterministic HTML-aligned semantic occurrence marks for all AsciiDoc block kinds"
)]
fn emit_block_marks(
    blocks: &[Block],
    parent_addr: &str,
    result: &mut AsciiDocMarks,
    budget: &mut Budget<'_>,
) -> Result<()> {
    for (ordinal, block) in blocks.iter().enumerate() {
        let addr = format!("{parent_addr}.{ordinal}");
        match block {
            Block::Heading {
                level,
                inlines,
                span,
            } => {
                push_mark(
                    result,
                    budget,
                    "heading",
                    addr.clone(),
                    format!("h{level}"),
                    Some(span.clone()),
                )?;
                emit_inline_marks(inlines, &addr, 0, result, budget)?;
            }
            Block::Paragraph { inlines, span } => {
                push_mark(
                    result,
                    budget,
                    "paragraph",
                    addr.clone(),
                    "p".to_owned(),
                    Some(span.clone()),
                )?;
                emit_inline_marks(inlines, &addr, 0, result, budget)?;
            }
            Block::CodeBlock {
                language,
                code,
                span,
            } => {
                push_mark(
                    result,
                    budget,
                    "code-block",
                    addr.clone(),
                    "pre".to_owned(),
                    Some(span.clone()),
                )?;
                let code_addr = format!("{addr}.0");
                push_mark(
                    result,
                    budget,
                    "code-span",
                    code_addr.clone(),
                    "code".to_owned(),
                    Some(span.clone()),
                )?;
                if !language.is_empty() {
                    push_mark(
                        result,
                        budget,
                        "attribute",
                        format!("{code_addr}@class"),
                        format!("language-{language}"),
                        Some(span.clone()),
                    )?;
                }
                if !code.is_empty() {
                    push_mark(
                        result,
                        budget,
                        "decoded-text",
                        format!("{code_addr}.0"),
                        code.clone(),
                        Some(span.clone()),
                    )?;
                }
            }
            Block::BlockQuote {
                blocks: inner,
                span,
            } => {
                push_mark(
                    result,
                    budget,
                    "block-quote",
                    addr.clone(),
                    "blockquote".to_owned(),
                    Some(span.clone()),
                )?;
                emit_block_marks(inner, &addr, result, budget)?;
            }
            Block::Admonition {
                kind,
                blocks: inner,
                span,
            } => {
                push_mark(
                    result,
                    budget,
                    "admonition",
                    addr.clone(),
                    "div".to_owned(),
                    Some(span.clone()),
                )?;
                push_mark(
                    result,
                    budget,
                    "attribute",
                    format!("{addr}@class"),
                    format!("admonitionblock {}", kind.lower()),
                    Some(span.clone()),
                )?;
                emit_block_marks(inner, &addr, result, budget)?;
            }
            Block::List {
                ordered,
                start,
                items,
                span,
            } => {
                push_mark(
                    result,
                    budget,
                    "list",
                    addr.clone(),
                    if *ordered { "ol" } else { "ul" }.to_owned(),
                    Some(span.clone()),
                )?;
                if *ordered && *start != 1 {
                    push_mark(
                        result,
                        budget,
                        "attribute",
                        format!("{addr}@start"),
                        start.to_string(),
                        Some(span.clone()),
                    )?;
                }
                for (i_idx, item) in items.iter().enumerate() {
                    let item_addr = format!("{addr}.{i_idx}");
                    push_mark(
                        result,
                        budget,
                        "list-item",
                        item_addr.clone(),
                        "li".to_owned(),
                        Some(item.span.clone()),
                    )?;
                    // Tight single-paragraph item emits inline children directly under <li>, matching CommonMark & HTML.
                    if let [Block::Paragraph { inlines, .. }, tail @ ..] = item.blocks.as_slice()
                        && tail.iter().all(|b| matches!(b, Block::List { .. }))
                    {
                        let next_ord = emit_inline_marks(inlines, &item_addr, 0, result, budget)?;
                        for (t_idx, child_list) in tail.iter().enumerate() {
                            emit_single_block_mark(
                                child_list,
                                &format!("{item_addr}.{}", next_ord + t_idx),
                                result,
                                budget,
                            )?;
                        }
                    } else {
                        emit_block_marks(&item.blocks, &item_addr, result, budget)?;
                    }
                }
            }
            Block::Table {
                has_header,
                rows,
                span,
            } => {
                push_mark(
                    result,
                    budget,
                    "table",
                    addr.clone(),
                    "table".to_owned(),
                    Some(span.clone()),
                )?;
                let mut section_ord = 0usize;
                if *has_header && let Some(hrow) = rows.first() {
                    let thead_addr = format!("{addr}.0");
                    push_mark(
                        result,
                        budget,
                        "table-section",
                        thead_addr.clone(),
                        "thead".to_owned(),
                        Some(hrow.span.clone()),
                    )?;
                    emit_table_row_mark(hrow, &format!("{thead_addr}.0"), "th", result, budget)?;
                    section_ord = 1;
                }
                let body_rows = if *has_header {
                    rows.get(1..).unwrap_or_default()
                } else {
                    rows.as_slice()
                };
                if !body_rows.is_empty() {
                    let tbody_addr = format!("{addr}.{section_ord}");
                    push_mark(
                        result,
                        budget,
                        "table-section",
                        tbody_addr.clone(),
                        "tbody".to_owned(),
                        Some(span.clone()),
                    )?;
                    for (r_idx, brow) in body_rows.iter().enumerate() {
                        emit_table_row_mark(
                            brow,
                            &format!("{tbody_addr}.{r_idx}"),
                            "td",
                            result,
                            budget,
                        )?;
                    }
                }
            }
            Block::ThematicBreak { span } => {
                push_mark(
                    result,
                    budget,
                    "thematic-break",
                    addr,
                    "hr".to_owned(),
                    Some(span.clone()),
                )?;
            }
        }
    }
    Ok(())
}

fn emit_single_block_mark(
    block: &Block,
    addr: &str,
    result: &mut AsciiDocMarks,
    budget: &mut Budget<'_>,
) -> Result<()> {
    if let Block::List {
        ordered,
        start,
        items,
        span,
    } = block
    {
        push_mark(
            result,
            budget,
            "list",
            addr.to_owned(),
            if *ordered { "ol" } else { "ul" }.to_owned(),
            Some(span.clone()),
        )?;
        if *ordered && *start != 1 {
            push_mark(
                result,
                budget,
                "attribute",
                format!("{addr}@start"),
                start.to_string(),
                Some(span.clone()),
            )?;
        }
        for (i_idx, item) in items.iter().enumerate() {
            let item_addr = format!("{addr}.{i_idx}");
            push_mark(
                result,
                budget,
                "list-item",
                item_addr.clone(),
                "li".to_owned(),
                Some(item.span.clone()),
            )?;
            if let [Block::Paragraph { inlines, .. }, tail @ ..] = item.blocks.as_slice()
                && tail.iter().all(|b| matches!(b, Block::List { .. }))
            {
                let next_ord = emit_inline_marks(inlines, &item_addr, 0, result, budget)?;
                for (t_idx, child_list) in tail.iter().enumerate() {
                    emit_single_block_mark(
                        child_list,
                        &format!("{item_addr}.{}", next_ord + t_idx),
                        result,
                        budget,
                    )?;
                }
            } else {
                emit_block_marks(&item.blocks, &item_addr, result, budget)?;
            }
        }
    }
    Ok(())
}

fn emit_table_row_mark(
    row: &TableRow,
    row_addr: &str,
    cell_tag: &str,
    result: &mut AsciiDocMarks,
    budget: &mut Budget<'_>,
) -> Result<()> {
    push_mark(
        result,
        budget,
        "table-row",
        row_addr.to_owned(),
        "tr".to_owned(),
        Some(row.span.clone()),
    )?;
    for (c_idx, cell) in row.cells.iter().enumerate() {
        let cell_addr = format!("{row_addr}.{c_idx}");
        push_mark(
            result,
            budget,
            "table-cell",
            cell_addr.clone(),
            cell_tag.to_owned(),
            Some(cell.span.clone()),
        )?;
        emit_inline_marks(&cell.inlines, &cell_addr, 0, result, budget)?;
    }
    Ok(())
}

// --- AsciiDoc <-> CommonMark ---

pub fn to_commonmark(bytes: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<Vec<u8>> {
    let (doc, held) = parse_document(bytes, limits, cancel)?;
    let mut budget = Budget::new(limits, cancel, held)?;
    let mut events = Vec::new();
    blocks_to_cmark_events(&doc.blocks, &mut events, &mut budget)?;
    render_cmark_events(&events, limits, cancel, budget.charged())
}

fn push_event<'a>(
    events: &mut Vec<crate::markdown::Occurrence<'a>>,
    budget: &mut Budget<'_>,
    event: Event<'a>,
    span: Range<usize>,
) -> Result<()> {
    budget.push(events, crate::markdown::Occurrence { event, span })
}

fn inlines_to_cmark_events<'a>(
    inlines: &'a [Inline],
    events: &mut Vec<crate::markdown::Occurrence<'a>>,
    budget: &mut Budget<'_>,
) -> Result<()> {
    for inline in inlines {
        match inline {
            Inline::Text { text, span } => {
                push_event(
                    events,
                    budget,
                    Event::Text(text.as_str().into()),
                    span.clone(),
                )?;
            }
            Inline::Emphasis { children, span } => {
                push_event(events, budget, Event::Start(Tag::Emphasis), span.clone())?;
                inlines_to_cmark_events(children, events, budget)?;
                push_event(events, budget, Event::End(TagEnd::Emphasis), span.clone())?;
            }
            Inline::Strong { children, span } => {
                push_event(events, budget, Event::Start(Tag::Strong), span.clone())?;
                inlines_to_cmark_events(children, events, budget)?;
                push_event(events, budget, Event::End(TagEnd::Strong), span.clone())?;
            }
            Inline::Code { text, span } => {
                push_event(
                    events,
                    budget,
                    Event::Code(text.as_str().into()),
                    span.clone(),
                )?;
            }
            Inline::Link {
                url,
                title,
                children,
                span,
            } => {
                let tag = Tag::Link {
                    link_type: LinkType::Inline,
                    dest_url: url.as_str().into(),
                    title: title.as_str().into(),
                    id: "".into(),
                };
                push_event(events, budget, Event::Start(tag), span.clone())?;
                inlines_to_cmark_events(children, events, budget)?;
                push_event(events, budget, Event::End(TagEnd::Link), span.clone())?;
            }
            Inline::Image {
                src,
                alt,
                title,
                span,
            } => {
                let tag = Tag::Image {
                    link_type: LinkType::Inline,
                    dest_url: src.as_str().into(),
                    title: title.as_str().into(),
                    id: "".into(),
                };
                push_event(events, budget, Event::Start(tag), span.clone())?;
                if !alt.is_empty() {
                    push_event(
                        events,
                        budget,
                        Event::Text(alt.as_str().into()),
                        span.clone(),
                    )?;
                }
                push_event(events, budget, Event::End(TagEnd::Image), span.clone())?;
            }
            Inline::HardBreak { span } => {
                push_event(events, budget, Event::HardBreak, span.clone())?;
            }
        }
    }
    Ok(())
}

fn blocks_to_cmark_events<'a>(
    blocks: &'a [Block],
    events: &mut Vec<crate::markdown::Occurrence<'a>>,
    budget: &mut Budget<'_>,
) -> Result<()> {
    for block in blocks {
        match block {
            Block::Heading {
                level,
                inlines,
                span,
            } => {
                let hlevel = match level {
                    1 => HeadingLevel::H1,
                    2 => HeadingLevel::H2,
                    3 => HeadingLevel::H3,
                    4 => HeadingLevel::H4,
                    5 => HeadingLevel::H5,
                    _ => HeadingLevel::H6,
                };
                let tag = Tag::Heading {
                    level: hlevel,
                    id: None,
                    classes: Vec::new(),
                    attrs: Vec::new(),
                };
                push_event(events, budget, Event::Start(tag), span.clone())?;
                inlines_to_cmark_events(inlines, events, budget)?;
                push_event(
                    events,
                    budget,
                    Event::End(TagEnd::Heading(hlevel)),
                    span.clone(),
                )?;
            }
            Block::Paragraph { inlines, span } => {
                push_event(events, budget, Event::Start(Tag::Paragraph), span.clone())?;
                inlines_to_cmark_events(inlines, events, budget)?;
                push_event(events, budget, Event::End(TagEnd::Paragraph), span.clone())?;
            }
            Block::CodeBlock {
                language,
                code,
                span,
            } => {
                let tag = Tag::CodeBlock(CodeBlockKind::Fenced(language.as_str().into()));
                push_event(events, budget, Event::Start(tag), span.clone())?;
                push_event(
                    events,
                    budget,
                    Event::Text(code.as_str().into()),
                    span.clone(),
                )?;
                push_event(events, budget, Event::End(TagEnd::CodeBlock), span.clone())?;
            }
            Block::BlockQuote {
                blocks: inner,
                span,
            } => {
                push_event(
                    events,
                    budget,
                    Event::Start(Tag::BlockQuote(None)),
                    span.clone(),
                )?;
                blocks_to_cmark_events(inner, events, budget)?;
                push_event(
                    events,
                    budget,
                    Event::End(TagEnd::BlockQuote(None)),
                    span.clone(),
                )?;
            }
            Block::Admonition {
                kind,
                blocks: inner,
                span,
            } => {
                push_event(
                    events,
                    budget,
                    Event::Start(Tag::BlockQuote(None)),
                    span.clone(),
                )?;
                if let [
                    Block::Paragraph {
                        inlines,
                        span: pspan,
                    },
                    rest @ ..,
                ] = inner.as_slice()
                {
                    push_event(events, budget, Event::Start(Tag::Paragraph), pspan.clone())?;
                    push_event(events, budget, Event::Start(Tag::Strong), pspan.clone())?;
                    push_event(
                        events,
                        budget,
                        Event::Text(kind.markdown_label().into()),
                        pspan.clone(),
                    )?;
                    push_event(events, budget, Event::End(TagEnd::Strong), pspan.clone())?;
                    push_event(events, budget, Event::Text(" ".into()), pspan.clone())?;
                    inlines_to_cmark_events(inlines, events, budget)?;
                    push_event(events, budget, Event::End(TagEnd::Paragraph), pspan.clone())?;
                    blocks_to_cmark_events(rest, events, budget)?;
                } else {
                    push_event(events, budget, Event::Start(Tag::Paragraph), span.clone())?;
                    push_event(events, budget, Event::Start(Tag::Strong), span.clone())?;
                    push_event(
                        events,
                        budget,
                        Event::Text(kind.markdown_label().into()),
                        span.clone(),
                    )?;
                    push_event(events, budget, Event::End(TagEnd::Strong), span.clone())?;
                    push_event(events, budget, Event::End(TagEnd::Paragraph), span.clone())?;
                    blocks_to_cmark_events(inner, events, budget)?;
                }
                push_event(
                    events,
                    budget,
                    Event::End(TagEnd::BlockQuote(None)),
                    span.clone(),
                )?;
            }
            Block::List {
                ordered,
                start,
                items,
                span,
            } => {
                let first = ordered.then_some(*start);
                push_event(events, budget, Event::Start(Tag::List(first)), span.clone())?;
                for item in items {
                    push_event(events, budget, Event::Start(Tag::Item), item.span.clone())?;
                    blocks_to_cmark_events(&item.blocks, events, budget)?;
                    push_event(events, budget, Event::End(TagEnd::Item), item.span.clone())?;
                }
                push_event(
                    events,
                    budget,
                    Event::End(TagEnd::List(*ordered)),
                    span.clone(),
                )?;
            }
            Block::ThematicBreak { span } => {
                push_event(events, budget, Event::Rule, span.clone())?;
            }
            Block::Table { span, .. } => {
                return Err(unsupported(
                    "asciidoc_markdown_table",
                    "strict CommonMark 0.31.2 has no table grammar; convert to html instead",
                    span.start,
                ));
            }
        }
    }
    Ok(())
}

fn render_cmark_events(
    events: &[crate::markdown::Occurrence<'_>],
    limits: &Limits,
    cancel: &dyn Cancellation,
    held: u64,
) -> Result<Vec<u8>> {
    crate::markdown::write_commonmark_events(events, limits, cancel, held)
}

pub fn from_commonmark(
    bytes: &[u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let doc = crate::markdown::Document::parse_with_cancel(
        bytes,
        crate::markdown::Frontmatter::None,
        limits,
        cancel,
    )?;
    let mut budget = Budget::new(limits, cancel, bytes.len() as u64)?;
    let blocks = cmark_events_to_blocks(&doc.events, &mut budget, 1)?;
    let maximum = limits
        .output_bytes
        .min(limits.memory_bytes.saturating_sub(budget.charged()));
    let mut out = Vec::new();
    write_blocks_adoc(&blocks, &mut out, maximum, 0, cancel)?;
    budget.charge_named(out.capacity(), "AsciiDoc from CommonMark output")?;
    Ok(out)
}

#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: converts balanced CommonMark event stream into canonical AsciiDoc blocks"
)]
fn cmark_events_to_blocks(
    events: &[crate::markdown::Occurrence<'_>],
    budget: &mut Budget<'_>,
    depth: u64,
) -> Result<Vec<Block>> {
    budget.depth(depth, "CommonMark to AsciiDoc depth")?;
    let mut blocks = Vec::new();
    let mut i = 0;
    while let Some(occ) = events.get(i) {
        check_cancel(budget.cancel)?;
        match &occ.event {
            Event::Start(Tag::Heading { level, .. }) => {
                let end_idx = find_matching_end(events, i)?;
                let inlines = cmark_events_to_inlines(
                    events.get(i + 1..end_idx).unwrap_or_default(),
                    budget,
                    depth + 1,
                )?;
                let lvl = match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    HeadingLevel::H5 => 5,
                    HeadingLevel::H6 => 6,
                };
                blocks.push(Block::Heading {
                    level: lvl,
                    inlines,
                    span: occ.span.clone(),
                });
                i = end_idx + 1;
            }
            Event::Start(Tag::Paragraph) => {
                let end_idx = find_matching_end(events, i)?;
                let inlines = cmark_events_to_inlines(
                    events.get(i + 1..end_idx).unwrap_or_default(),
                    budget,
                    depth + 1,
                )?;
                blocks.push(Block::Paragraph {
                    inlines,
                    span: occ.span.clone(),
                });
                i = end_idx + 1;
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                let end_idx = find_matching_end(events, i)?;
                let language = match kind {
                    CodeBlockKind::Fenced(info) => info
                        .split_ascii_whitespace()
                        .next()
                        .unwrap_or("")
                        .to_owned(),
                    CodeBlockKind::Indented => String::new(),
                };
                let mut code = String::new();
                for inner in events.get(i + 1..end_idx).unwrap_or_default() {
                    if let Event::Text(t) = &inner.event {
                        code.push_str(t);
                    }
                }
                blocks.push(Block::CodeBlock {
                    language,
                    code,
                    span: occ.span.clone(),
                });
                i = end_idx + 1;
            }
            Event::Start(Tag::BlockQuote(_)) => {
                let end_idx = find_matching_end(events, i)?;
                let inner_blocks = cmark_events_to_blocks(
                    events.get(i + 1..end_idx).unwrap_or_default(),
                    budget,
                    depth + 1,
                )?;
                blocks.push(classify_quote_or_admonition(inner_blocks, occ.span.clone()));
                i = end_idx + 1;
            }
            Event::Start(Tag::List(first)) => {
                let end_idx = find_matching_end(events, i)?;
                let ordered = first.is_some();
                let start = first.unwrap_or(1);
                let mut items = Vec::new();
                let mut j = i + 1;
                while j < end_idx {
                    let Some(item_occ) = events.get(j) else {
                        break;
                    };
                    if matches!(item_occ.event, Event::Start(Tag::Item)) {
                        let item_end = find_matching_end(events, j)?;
                        let item_blocks = parse_cmark_list_item(
                            events.get(j + 1..item_end).unwrap_or_default(),
                            item_occ.span.clone(),
                            budget,
                            depth + 1,
                        )?;
                        items.push(ListItem {
                            blocks: item_blocks,
                            span: item_occ.span.clone(),
                        });
                        j = item_end + 1;
                    } else {
                        j += 1;
                    }
                }
                blocks.push(Block::List {
                    ordered,
                    start,
                    items,
                    span: occ.span.clone(),
                });
                i = end_idx + 1;
            }
            Event::Rule => {
                blocks.push(Block::ThematicBreak {
                    span: occ.span.clone(),
                });
                i += 1;
            }
            Event::Start(Tag::HtmlBlock) | Event::Html(_) | Event::InlineHtml(_) => {
                return Err(unsupported(
                    "markdown_asciidoc_html",
                    "raw HTML in CommonMark is not flattened into AsciiDoc",
                    occ.span.start,
                ));
            }
            _ => {
                i += 1;
            }
        }
    }
    Ok(blocks)
}

fn parse_cmark_list_item(
    events: &[crate::markdown::Occurrence<'_>],
    span: Range<usize>,
    budget: &mut Budget<'_>,
    depth: u64,
) -> Result<Vec<Block>> {
    // Tight list items in pulldown-cmark start with inline events before any child Tag::List.
    let first_block = events.iter().position(|occ| {
        matches!(
            occ.event,
            Event::Start(
                Tag::Paragraph
                    | Tag::Heading { .. }
                    | Tag::CodeBlock(_)
                    | Tag::BlockQuote(_)
                    | Tag::List(_)
                    | Tag::HtmlBlock
            ) | Event::Rule
                | Event::Html(_)
        )
    });
    match first_block {
        Some(0) => cmark_events_to_blocks(events, budget, depth),
        Some(split_at) => {
            let mut out = Vec::new();
            let inlines = cmark_events_to_inlines(
                events.get(..split_at).unwrap_or_default(),
                budget,
                depth + 1,
            )?;
            if !inlines.is_empty() {
                out.push(Block::Paragraph {
                    inlines,
                    span: span.clone(),
                });
            }
            out.extend(cmark_events_to_blocks(
                events.get(split_at..).unwrap_or_default(),
                budget,
                depth,
            )?);
            Ok(out)
        }
        None => {
            let inlines = cmark_events_to_inlines(events, budget, depth + 1)?;
            Ok(if inlines.is_empty() {
                Vec::new()
            } else {
                vec![Block::Paragraph { inlines, span }]
            })
        }
    }
}

fn classify_quote_or_admonition(mut inner: Vec<Block>, span: Range<usize>) -> Block {
    if let Some(Block::Paragraph { inlines, .. }) = inner.first_mut()
        && let Some(Inline::Strong { children, .. }) = inlines.first()
        && let [Inline::Text { text, .. }] = children.as_slice()
        && let Some(kind) = AdmonitionKind::from_markdown_label(text.trim())
    {
        inlines.remove(0);
        if let Some(Inline::Text {
            text: next_text, ..
        }) = inlines.first_mut()
        {
            let trimmed = next_text.trim_start().to_owned();
            if trimmed.is_empty() {
                inlines.remove(0);
            } else {
                *next_text = trimmed;
            }
        }
        if inlines.is_empty() && inner.len() > 1 {
            inner.remove(0);
        }
        return Block::Admonition {
            kind,
            blocks: inner,
            span,
        };
    }
    Block::BlockQuote {
        blocks: inner,
        span,
    }
}

fn cmark_events_to_inlines(
    events: &[crate::markdown::Occurrence<'_>],
    budget: &mut Budget<'_>,
    depth: u64,
) -> Result<Vec<Inline>> {
    budget.depth(depth, "CommonMark inline nesting")?;
    let mut out: Vec<Inline> = Vec::new();
    let mut i = 0;
    while let Some(occ) = events.get(i) {
        match &occ.event {
            Event::Text(t) => {
                if let Some(Inline::Text { text, span }) = out.last_mut() {
                    text.push_str(t);
                    span.end = occ.span.end;
                } else {
                    out.push(Inline::Text {
                        text: t.to_string(),
                        span: occ.span.clone(),
                    });
                }
                i += 1;
            }
            Event::SoftBreak => {
                if let Some(Inline::Text { text, span }) = out.last_mut() {
                    text.push(' ');
                    span.end = occ.span.end;
                } else {
                    out.push(Inline::Text {
                        text: " ".to_owned(),
                        span: occ.span.clone(),
                    });
                }
                i += 1;
            }
            Event::HardBreak => {
                out.push(Inline::HardBreak {
                    span: occ.span.clone(),
                });
                i += 1;
            }
            Event::Code(t) => {
                out.push(Inline::Code {
                    text: t.to_string(),
                    span: occ.span.clone(),
                });
                i += 1;
            }
            Event::Start(Tag::Emphasis) => {
                let end_idx = find_matching_end(events, i)?;
                let children = cmark_events_to_inlines(
                    events.get(i + 1..end_idx).unwrap_or_default(),
                    budget,
                    depth + 1,
                )?;
                out.push(Inline::Emphasis {
                    children,
                    span: occ.span.clone(),
                });
                i = end_idx + 1;
            }
            Event::Start(Tag::Strong) => {
                let end_idx = find_matching_end(events, i)?;
                let children = cmark_events_to_inlines(
                    events.get(i + 1..end_idx).unwrap_or_default(),
                    budget,
                    depth + 1,
                )?;
                out.push(Inline::Strong {
                    children,
                    span: occ.span.clone(),
                });
                i = end_idx + 1;
            }
            Event::Start(Tag::Link {
                dest_url, title, ..
            }) => {
                let end_idx = find_matching_end(events, i)?;
                let children = cmark_events_to_inlines(
                    events.get(i + 1..end_idx).unwrap_or_default(),
                    budget,
                    depth + 1,
                )?;
                out.push(Inline::Link {
                    url: dest_url.to_string(),
                    title: title.to_string(),
                    children,
                    span: occ.span.clone(),
                });
                i = end_idx + 1;
            }
            Event::Start(Tag::Image {
                dest_url, title, ..
            }) => {
                let end_idx = find_matching_end(events, i)?;
                let mut alt = String::new();
                for inner in events.get(i + 1..end_idx).unwrap_or_default() {
                    if let Event::Text(t) | Event::Code(t) = &inner.event {
                        alt.push_str(t);
                    }
                }
                out.push(Inline::Image {
                    src: dest_url.to_string(),
                    alt,
                    title: title.to_string(),
                    span: occ.span.clone(),
                });
                i = end_idx + 1;
            }
            Event::Html(_) | Event::InlineHtml(_) => {
                return Err(unsupported(
                    "markdown_asciidoc_html",
                    "raw HTML in CommonMark is not flattened into AsciiDoc",
                    occ.span.start,
                ));
            }
            _ => {
                i += 1;
            }
        }
    }
    Ok(out)
}

fn find_matching_end(events: &[crate::markdown::Occurrence<'_>], start: usize) -> Result<usize> {
    let mut depth = 0usize;
    for (idx, occ) in events.iter().enumerate().skip(start) {
        match occ.event {
            Event::Start(_) => depth += 1,
            Event::End(_) => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Ok(idx);
                }
            }
            _ => {}
        }
    }
    Err(Error::invalid(
        "markdown_balance",
        "unbalanced CommonMark event container",
    ))
}

// --- AsciiDoc <-> HTML ---

#[cfg(feature = "html-convert")]
fn escape_html_text(out: &mut Vec<u8>, text: &str, maximum: u64) -> Result<()> {
    for ch in text.chars() {
        match ch {
            '&' => append(out, b"&amp;", maximum)?,
            '<' => append(out, b"&lt;", maximum)?,
            '>' => append(out, b"&gt;", maximum)?,
            _ => {
                let mut buf = [0u8; 4];
                append(out, ch.encode_utf8(&mut buf).as_bytes(), maximum)?;
            }
        }
    }
    Ok(())
}

#[cfg(feature = "html-convert")]
fn escape_html_attr(out: &mut Vec<u8>, text: &str, maximum: u64) -> Result<()> {
    for ch in text.chars() {
        match ch {
            '&' => append(out, b"&amp;", maximum)?,
            '<' => append(out, b"&lt;", maximum)?,
            '>' => append(out, b"&gt;", maximum)?,
            '"' => append(out, b"&quot;", maximum)?,
            _ => {
                let mut buf = [0u8; 4];
                append(out, ch.encode_utf8(&mut buf).as_bytes(), maximum)?;
            }
        }
    }
    Ok(())
}

#[cfg(feature = "html-convert")]
fn write_inlines_html(inlines: &[Inline], out: &mut Vec<u8>, maximum: u64) -> Result<()> {
    for inline in inlines {
        match inline {
            Inline::Text { text, .. } => escape_html_text(out, text, maximum)?,
            Inline::Emphasis { children, .. } => {
                append(out, b"<em>", maximum)?;
                write_inlines_html(children, out, maximum)?;
                append(out, b"</em>", maximum)?;
            }
            Inline::Strong { children, .. } => {
                append(out, b"<strong>", maximum)?;
                write_inlines_html(children, out, maximum)?;
                append(out, b"</strong>", maximum)?;
            }
            Inline::Code { text, .. } => {
                append(out, b"<code>", maximum)?;
                escape_html_text(out, text, maximum)?;
                append(out, b"</code>", maximum)?;
            }
            Inline::Link {
                url,
                title,
                children,
                ..
            } => {
                append(out, b"<a href=\"", maximum)?;
                escape_html_attr(out, url, maximum)?;
                append(out, b"\"", maximum)?;
                if !title.is_empty() {
                    append(out, b" title=\"", maximum)?;
                    escape_html_attr(out, title, maximum)?;
                    append(out, b"\"", maximum)?;
                }
                append(out, b">", maximum)?;
                write_inlines_html(children, out, maximum)?;
                append(out, b"</a>", maximum)?;
            }
            Inline::Image {
                src, alt, title, ..
            } => {
                append(out, b"<img src=\"", maximum)?;
                escape_html_attr(out, src, maximum)?;
                append(out, b"\" alt=\"", maximum)?;
                escape_html_attr(out, alt, maximum)?;
                append(out, b"\"", maximum)?;
                if !title.is_empty() {
                    append(out, b" title=\"", maximum)?;
                    escape_html_attr(out, title, maximum)?;
                    append(out, b"\"", maximum)?;
                }
                append(out, b">", maximum)?;
            }
            Inline::HardBreak { .. } => {
                append(out, b"<br>", maximum)?;
            }
        }
    }
    Ok(())
}

#[cfg(feature = "html-convert")]
#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: deterministic HTML body fragment serializer matching explicit html5ever token rules"
)]
fn write_blocks_html(
    blocks: &[Block],
    out: &mut Vec<u8>,
    maximum: u64,
    layout_newlines: bool,
    cancel: &dyn Cancellation,
) -> Result<()> {
    for block in blocks {
        check_cancel(cancel)?;
        match block {
            Block::Heading { level, inlines, .. } => {
                let open = format!("<h{level}>");
                let close = format!("</h{level}>");
                append(out, open.as_bytes(), maximum)?;
                write_inlines_html(inlines, out, maximum)?;
                append(out, close.as_bytes(), maximum)?;
            }
            Block::Paragraph { inlines, .. } => {
                append(out, b"<p>", maximum)?;
                write_inlines_html(inlines, out, maximum)?;
                append(out, b"</p>", maximum)?;
            }
            Block::CodeBlock { language, code, .. } => {
                append(out, b"<pre><code", maximum)?;
                if !language.is_empty() {
                    append(out, b" class=\"language-", maximum)?;
                    escape_html_attr(out, language, maximum)?;
                    append(out, b"\"", maximum)?;
                }
                append(out, b">", maximum)?;
                if code.starts_with('\n') {
                    append(out, b"\n", maximum)?;
                }
                escape_html_text(out, code, maximum)?;
                append(out, b"</code></pre>", maximum)?;
            }
            Block::BlockQuote { blocks: inner, .. } => {
                append(out, b"<blockquote>\n", maximum)?;
                write_blocks_html(inner, out, maximum, true, cancel)?;
                append(out, b"</blockquote>", maximum)?;
            }
            Block::Admonition {
                kind,
                blocks: inner,
                ..
            } => {
                append(out, b"<div class=\"admonitionblock ", maximum)?;
                append(out, kind.lower().as_bytes(), maximum)?;
                append(out, b"\">", maximum)?;
                // No layout whitespace inside <div>, keeping DOM child indices exact.
                write_blocks_html(inner, out, maximum, false, cancel)?;
                append(out, b"</div>", maximum)?;
            }
            Block::List {
                ordered,
                start,
                items,
                ..
            } => {
                if *ordered {
                    if *start != 1 {
                        append(out, format!("<ol start=\"{start}\">\n").as_bytes(), maximum)?;
                    } else {
                        append(out, b"<ol>\n", maximum)?;
                    }
                } else {
                    append(out, b"<ul>\n", maximum)?;
                }
                for item in items {
                    append(out, b"<li>", maximum)?;
                    if let [Block::Paragraph { inlines, .. }, tail @ ..] = item.blocks.as_slice()
                        && tail.iter().all(|b| matches!(b, Block::List { .. }))
                    {
                        write_inlines_html(inlines, out, maximum)?;
                        write_blocks_html(tail, out, maximum, false, cancel)?;
                    } else {
                        write_blocks_html(&item.blocks, out, maximum, false, cancel)?;
                    }
                    append(out, b"</li>\n", maximum)?;
                }
                append(out, if *ordered { b"</ol>" } else { b"</ul>" }, maximum)?;
            }
            Block::Table {
                has_header, rows, ..
            } => {
                append(out, b"<table>", maximum)?;
                if *has_header && let Some(hrow) = rows.first() {
                    append(out, b"<thead><tr>", maximum)?;
                    for cell in &hrow.cells {
                        append(out, b"<th>", maximum)?;
                        write_inlines_html(&cell.inlines, out, maximum)?;
                        append(out, b"</th>", maximum)?;
                    }
                    append(out, b"</tr></thead>", maximum)?;
                }
                let body_rows = if *has_header {
                    rows.get(1..).unwrap_or_default()
                } else {
                    rows.as_slice()
                };
                if !body_rows.is_empty() {
                    append(out, b"<tbody>", maximum)?;
                    for row in body_rows {
                        append(out, b"<tr>", maximum)?;
                        for cell in &row.cells {
                            append(out, b"<td>", maximum)?;
                            write_inlines_html(&cell.inlines, out, maximum)?;
                            append(out, b"</td>", maximum)?;
                        }
                        append(out, b"</tr>", maximum)?;
                    }
                    append(out, b"</tbody>", maximum)?;
                }
                append(out, b"</table>", maximum)?;
            }
            Block::ThematicBreak { .. } => {
                append(out, b"<hr>", maximum)?;
            }
        }
        if layout_newlines {
            append(out, b"\n", maximum)?;
        }
    }
    Ok(())
}

#[cfg(feature = "html-convert")]
pub fn to_html(
    bytes: &[u8],
    context: &crate::Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let html_reader = crate::html_conversion::reader(context)?;
    let (doc, held) = parse_document(bytes, limits, cancel)?;
    let mut budget = Budget::new(limits, cancel, held)?;
    let maximum = limits
        .output_bytes
        .min(limits.memory_bytes.saturating_sub(budget.charged()));
    let mut out = Vec::new();
    write_blocks_html(&doc.blocks, &mut out, maximum, true, cancel)?;
    budget.charge_named(out.capacity(), "AsciiDoc HTML output")?;
    let plain = crate::source::RunPath::Plain.limits(limits);
    crate::html_conversion::validate_in(html_reader, &out, &plain, cancel)?;
    Ok(out)
}

#[cfg(feature = "html-convert")]
pub fn from_html(
    bytes: &[u8],
    context: &crate::Context<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let html_reader = crate::html_conversion::reader(context)?;
    let mut blocks = Vec::new();
    html_reader.body(bytes, limits, cancel, &mut |body, cost| {
        let mut budget = Budget::new(limits, cancel, cost)?;
        blocks = html_body_to_blocks(body, &mut budget, 1)?;
        Ok(())
    })?;
    let mut budget = Budget::new(limits, cancel, bytes.len() as u64)?;
    let maximum = limits
        .output_bytes
        .min(limits.memory_bytes.saturating_sub(budget.charged()));
    let mut out = Vec::new();
    write_blocks_adoc(&blocks, &mut out, maximum, 0, cancel)?;
    budget.charge_named(out.capacity(), "AsciiDoc from HTML output")?;
    Ok(out)
}

#[cfg(feature = "html-convert")]
fn check_html_attrs(
    tag: &str,
    attrs: &[(String, String, String)],
    allowed: &[&str],
    at: usize,
) -> Result<()> {
    for (ns, key, _) in attrs {
        if !ns.is_empty() || !allowed.contains(&key.as_str()) {
            return Err(unsupported(
                "html_asciidoc_attribute",
                format!("attribute {key} on <{tag}> has no AsciiDoc counterpart"),
                at,
            ));
        }
    }
    Ok(())
}

#[cfg(feature = "html-convert")]
fn attr_val<'a>(attrs: &'a [(String, String, String)], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(ns, k, _)| ns.is_empty() && k == name)
        .map(|(_, _, v)| v.as_str())
}

#[cfg(feature = "html-convert")]
#[expect(
    clippy::too_many_lines,
    reason = "J-INTERFACE: converts validated HTML body fragment children into canonical AsciiDoc blocks"
)]
fn html_body_to_blocks(
    parent: &dyn crate::html_conversion::Body,
    budget: &mut Budget<'_>,
    depth: u64,
) -> Result<Vec<Block>> {
    use crate::html_conversion::BodyChild;
    budget.depth(depth, "HTML to AsciiDoc nesting")?;
    let mut blocks = Vec::new();
    let mut idx = 0;
    while let Some(child) = parent.child(idx)? {
        check_cancel(budget.cancel)?;
        idx += 1;
        match child {
            image @ BodyChild::Element {
                name: "img", at, ..
            } => {
                let mut inlines = Vec::new();
                html_child_to_inline(image, &mut inlines, budget, depth + 1)?;
                budget.push(
                    &mut blocks,
                    Block::Paragraph {
                        inlines,
                        span: at..at,
                    },
                )?;
            }
            BodyChild::Text { text, layout } => {
                if layout || text.bytes().all(|b| b.is_ascii_whitespace()) {
                    continue;
                }
                blocks.push(Block::Paragraph {
                    inlines: vec![Inline::Text {
                        text: text.to_owned(),
                        span: 0..0,
                    }],
                    span: 0..0,
                });
            }
            BodyChild::Element {
                name,
                attributes,
                children,
                at,
                ..
            } => match name {
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    check_html_attrs(name, attributes, &[], at)?;
                    let level = name.as_bytes().get(1).map_or(1, |b| b.saturating_sub(b'0'));
                    let inlines = html_body_to_inlines(children, budget, depth + 1)?;
                    blocks.push(Block::Heading {
                        level,
                        inlines,
                        span: at..at,
                    });
                }
                "p" => {
                    check_html_attrs(name, attributes, &[], at)?;
                    let inlines = html_body_to_inlines(children, budget, depth + 1)?;
                    blocks.push(Block::Paragraph {
                        inlines,
                        span: at..at,
                    });
                }
                "blockquote" => {
                    check_html_attrs(name, attributes, &[], at)?;
                    let inner = html_body_to_blocks(children, budget, depth + 1)?;
                    blocks.push(Block::BlockQuote {
                        blocks: inner,
                        span: at..at,
                    });
                }
                "div" => {
                    check_html_attrs(name, attributes, &["class"], at)?;
                    let Some(class) = attr_val(attributes, "class") else {
                        return Err(unsupported(
                            "html_asciidoc_element",
                            "only admonitionblock <div class=\"admonitionblock note|tip|important|warning|caution\"> is supported",
                            at,
                        ));
                    };
                    let Some(kind) = AdmonitionKind::from_class(class) else {
                        return Err(unsupported(
                            "html_asciidoc_attribute",
                            "div class must be admonitionblock with note, tip, important, warning or caution",
                            at,
                        ));
                    };
                    let inner = html_body_to_blocks(children, budget, depth + 1)?;
                    blocks.push(Block::Admonition {
                        kind,
                        blocks: inner,
                        span: at..at,
                    });
                }
                "pre" => {
                    check_html_attrs(name, attributes, &[], at)?;
                    let (language, code) = html_pre_to_code(children, at)?;
                    blocks.push(Block::CodeBlock {
                        language,
                        code,
                        span: at..at,
                    });
                }
                "ul" | "ol" => {
                    let ordered = name == "ol";
                    check_html_attrs(name, attributes, if ordered { &["start"] } else { &[] }, at)?;
                    let start = if let Some(s) = attr_val(attributes, "start") {
                        s.parse::<u64>().ok().filter(|n| *n >= 1).ok_or_else(|| {
                            unsupported(
                                "html_asciidoc_list",
                                "use a positive integer start on <ol>",
                                at,
                            )
                        })?
                    } else {
                        1
                    };
                    let items = html_list_items(children, budget, depth + 1, at)?;
                    blocks.push(Block::List {
                        ordered,
                        start,
                        items,
                        span: at..at,
                    });
                }
                "table" => {
                    check_html_attrs(name, attributes, &[], at)?;
                    blocks.push(html_table_to_block(children, budget, depth + 1, at)?);
                }
                "hr" => {
                    check_html_attrs(name, attributes, &[], at)?;
                    blocks.push(Block::ThematicBreak { span: at..at });
                }
                _ => {
                    return Err(unsupported(
                        "html_asciidoc_element",
                        format!("HTML element <{name}> has no AsciiDoc block counterpart"),
                        at,
                    ));
                }
            },
        }
    }
    Ok(blocks)
}

#[cfg(feature = "html-convert")]
fn html_pre_to_code(pre: &dyn crate::html_conversion::Body, at: usize) -> Result<(String, String)> {
    use crate::html_conversion::BodyChild;
    let Some(BodyChild::Element {
        name: "code",
        attributes,
        children,
        at: code_at,
        ..
    }) = pre.child(0)?
    else {
        return Err(unsupported(
            "html_asciidoc_code",
            "use a single <code> element inside <pre>",
            at,
        ));
    };
    if pre.child(1)?.is_some() {
        return Err(unsupported(
            "html_asciidoc_code",
            "use a single <code> element inside <pre>",
            at,
        ));
    }
    check_html_attrs("code", attributes, &["class"], code_at)?;
    let language = match attr_val(attributes, "class") {
        None => String::new(),
        Some(c) => c
            .strip_prefix("language-")
            .ok_or_else(|| {
                unsupported(
                    "html_asciidoc_attribute",
                    "use class=\"language-<name>\" on fenced code",
                    code_at,
                )
            })?
            .to_owned(),
    };
    let mut code = String::new();
    let mut idx = 0;
    while let Some(child) = children.child(idx)? {
        idx += 1;
        match child {
            BodyChild::Text { text, .. } => code.push_str(text),
            BodyChild::Element { at: inner_at, .. } => {
                return Err(unsupported(
                    "html_asciidoc_code",
                    "use literal text inside <code>",
                    inner_at,
                ));
            }
        }
    }
    Ok((language, code))
}

#[cfg(feature = "html-convert")]
fn html_list_items(
    list: &dyn crate::html_conversion::Body,
    budget: &mut Budget<'_>,
    depth: u64,
    at: usize,
) -> Result<Vec<ListItem>> {
    use crate::html_conversion::BodyChild;
    let mut items = Vec::new();
    let mut idx = 0;
    while let Some(child) = list.child(idx)? {
        idx += 1;
        match child {
            BodyChild::Text { text, layout }
                if layout || text.bytes().all(|b| b.is_ascii_whitespace()) => {}
            BodyChild::Element {
                name: "li",
                attributes,
                children,
                at: li_at,
                ..
            } => {
                check_html_attrs("li", attributes, &[], li_at)?;
                let blocks = html_li_children(children, budget, depth + 1, li_at)?;
                items.push(ListItem {
                    blocks,
                    span: li_at..li_at,
                });
            }
            _ => {
                return Err(unsupported(
                    "html_asciidoc_list",
                    "list children must be <li> elements",
                    at,
                ));
            }
        }
    }
    Ok(items)
}

#[cfg(feature = "html-convert")]
fn html_li_children(
    li: &dyn crate::html_conversion::Body,
    budget: &mut Budget<'_>,
    depth: u64,
    at: usize,
) -> Result<Vec<Block>> {
    use crate::html_conversion::BodyChild;
    // Check whether children start with inline nodes or block elements.
    let mut has_block_first = false;
    if let Some(BodyChild::Element { name, .. }) = li.child(0)? {
        has_block_first = matches!(
            name,
            "p" | "ul"
                | "ol"
                | "pre"
                | "blockquote"
                | "div"
                | "table"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "hr"
        );
    }
    if has_block_first {
        return html_body_to_blocks(li, budget, depth);
    }
    let mut inlines = Vec::new();
    let mut trailing_lists = Vec::new();
    let mut idx = 0;
    let mut in_lists = false;
    while let Some(child) = li.child(idx)? {
        idx += 1;
        if let BodyChild::Element {
            name: name @ ("ul" | "ol"),
            attributes,
            children,
            at: list_at,
            ..
        } = &child
        {
            in_lists = true;
            let ordered = *name == "ol";
            check_html_attrs(
                name,
                attributes,
                if ordered { &["start"] } else { &[] },
                *list_at,
            )?;
            let start = attr_val(attributes, "start")
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(1);
            let sub_items = html_list_items(*children, budget, depth + 1, *list_at)?;
            trailing_lists.push(Block::List {
                ordered,
                start,
                items: sub_items,
                span: *list_at..*list_at,
            });
            continue;
        }
        if in_lists {
            if matches!(child, BodyChild::Text { text, .. } if text.bytes().all(|b| b.is_ascii_whitespace()))
            {
                continue;
            }
            return Err(unsupported(
                "html_asciidoc_list",
                "unexpected inline content after nested list in <li>",
                at,
            ));
        }
        html_child_to_inline(child, &mut inlines, budget, depth + 1)?;
    }
    let mut out = Vec::new();
    if !inlines.is_empty() {
        out.push(Block::Paragraph {
            inlines,
            span: at..at,
        });
    }
    out.extend(trailing_lists);
    Ok(out)
}

#[cfg(feature = "html-convert")]
fn html_table_to_block(
    table: &dyn crate::html_conversion::Body,
    budget: &mut Budget<'_>,
    depth: u64,
    at: usize,
) -> Result<Block> {
    use crate::html_conversion::BodyChild;
    let mut has_header = false;
    let mut has_body = false;
    let mut rows = Vec::new();
    let mut expected_cols: Option<usize> = None;
    let mut idx = 0;
    while let Some(child) = table.child(idx)? {
        idx += 1;
        match child {
            BodyChild::Text { text, .. } if text.bytes().all(|b| b.is_ascii_whitespace()) => {}
            BodyChild::Element {
                name: sec @ ("thead" | "tbody"),
                attributes,
                children,
                at: sec_at,
                ..
            } => {
                check_html_attrs(sec, attributes, &[], sec_at)?;
                let is_head = sec == "thead";
                if has_body || (has_header && is_head) {
                    return Err(unsupported(
                        "html_asciidoc_table",
                        "use one optional header followed by one body",
                        sec_at,
                    ));
                }
                let before = rows.len();
                has_header |= is_head;
                has_body |= !is_head;
                let mut r_idx = 0;
                while let Some(r_child) = children.child(r_idx)? {
                    r_idx += 1;
                    match r_child {
                        BodyChild::Text { text, .. }
                            if text.bytes().all(|b| b.is_ascii_whitespace()) => {}
                        BodyChild::Element {
                            name: "tr",
                            attributes: tr_attrs,
                            children: tr_children,
                            at: tr_at,
                            ..
                        } => {
                            check_html_attrs("tr", tr_attrs, &[], tr_at)?;
                            let row = html_tr_to_row(
                                tr_children,
                                if is_head { "th" } else { "td" },
                                budget,
                                depth + 1,
                                tr_at,
                            )?;
                            if let Some(cols) = expected_cols {
                                if row.cells.len() != cols {
                                    return Err(unsupported(
                                        "html_asciidoc_table",
                                        "ragged HTML table rows cannot convert to |=== pipe table",
                                        tr_at,
                                    ));
                                }
                            } else {
                                expected_cols = Some(row.cells.len());
                            }
                            rows.push(row);
                        }
                        _ => {
                            return Err(unsupported(
                                "html_asciidoc_table",
                                "expected <tr> inside table section",
                                sec_at,
                            ));
                        }
                    }
                }
                if rows.len() == before || (is_head && rows.len() != 1) {
                    return Err(unsupported(
                        "html_asciidoc_table",
                        "empty table sections and multiple header rows cannot be preserved",
                        sec_at,
                    ));
                }
            }
            _ => {
                return Err(unsupported(
                    "html_asciidoc_table",
                    "wrap HTML table rows in explicit <thead> and <tbody>",
                    at,
                ));
            }
        }
    }
    if rows.is_empty() {
        return Err(unsupported(
            "html_asciidoc_table",
            "empty HTML table has no |=== representation",
            at,
        ));
    }
    Ok(Block::Table {
        has_header,
        rows,
        span: at..at,
    })
}

#[cfg(feature = "html-convert")]
fn html_tr_to_row(
    tr: &dyn crate::html_conversion::Body,
    expected_cell: &str,
    budget: &mut Budget<'_>,
    depth: u64,
    at: usize,
) -> Result<TableRow> {
    use crate::html_conversion::BodyChild;
    let mut cells = Vec::new();
    let mut idx = 0;
    while let Some(child) = tr.child(idx)? {
        idx += 1;
        match child {
            BodyChild::Text { text, .. } if text.bytes().all(|b| b.is_ascii_whitespace()) => {}
            BodyChild::Element {
                name,
                attributes,
                children,
                at: cell_at,
                ..
            } if name == expected_cell => {
                check_html_attrs(name, attributes, &[], cell_at)?;
                let inlines = html_body_to_inlines(children, budget, depth + 1)?;
                cells.push(TableCell {
                    inlines,
                    span: cell_at..cell_at,
                });
            }
            _ => {
                return Err(unsupported(
                    "html_asciidoc_table",
                    "expected <th> or <td> inside <tr>",
                    at,
                ));
            }
        }
    }
    if cells.is_empty() {
        return Err(unsupported(
            "html_asciidoc_table",
            "table row must contain at least one cell",
            at,
        ));
    }
    Ok(TableRow {
        cells,
        span: at..at,
    })
}

#[cfg(feature = "html-convert")]
fn html_body_to_inlines(
    parent: &dyn crate::html_conversion::Body,
    budget: &mut Budget<'_>,
    depth: u64,
) -> Result<Vec<Inline>> {
    budget.depth(depth, "HTML inline nesting")?;
    let mut out = Vec::new();
    let mut idx = 0;
    while let Some(child) = parent.child(idx)? {
        idx += 1;
        html_child_to_inline(child, &mut out, budget, depth)?;
    }
    Ok(out)
}

#[cfg(feature = "html-convert")]
fn html_child_to_inline(
    child: crate::html_conversion::BodyChild<'_>,
    out: &mut Vec<Inline>,
    budget: &mut Budget<'_>,
    depth: u64,
) -> Result<()> {
    use crate::html_conversion::BodyChild;
    match child {
        BodyChild::Text { text, layout } => {
            if !layout && !text.is_empty() {
                out.push(Inline::Text {
                    text: text.replace('\n', " "),
                    span: 0..0,
                });
            }
        }
        BodyChild::Element {
            name,
            attributes,
            children,
            at,
            ..
        } => match name {
            "em" | "i" => {
                check_html_attrs(name, attributes, &[], at)?;
                let inner = html_body_to_inlines(children, budget, depth + 1)?;
                out.push(Inline::Emphasis {
                    children: inner,
                    span: at..at,
                });
            }
            "strong" | "b" => {
                check_html_attrs(name, attributes, &[], at)?;
                let inner = html_body_to_inlines(children, budget, depth + 1)?;
                out.push(Inline::Strong {
                    children: inner,
                    span: at..at,
                });
            }
            "code" => {
                check_html_attrs(name, attributes, &[], at)?;
                let mut code = String::new();
                let mut c_idx = 0;
                while let Some(c) = children.child(c_idx)? {
                    c_idx += 1;
                    match c {
                        BodyChild::Text { text, .. } => code.push_str(text),
                        BodyChild::Element { at: inner_at, .. } => {
                            return Err(unsupported(
                                "html_asciidoc_code",
                                "use literal text inside <code>",
                                inner_at,
                            ));
                        }
                    }
                }
                out.push(Inline::Code {
                    text: code,
                    span: at..at,
                });
            }
            "a" => {
                check_html_attrs(name, attributes, &["href", "title"], at)?;
                let url = attr_val(attributes, "href").unwrap_or("").to_owned();
                let title = attr_val(attributes, "title").unwrap_or("").to_owned();
                let inner = html_body_to_inlines(children, budget, depth + 1)?;
                out.push(Inline::Link {
                    url,
                    title,
                    children: inner,
                    span: at..at,
                });
            }
            "img" => {
                check_html_attrs(name, attributes, &["src", "alt", "title"], at)?;
                let src = attr_val(attributes, "src").unwrap_or("").to_owned();
                let alt = attr_val(attributes, "alt").unwrap_or("").to_owned();
                let title = attr_val(attributes, "title").unwrap_or("").to_owned();
                out.push(Inline::Image {
                    src,
                    alt,
                    title,
                    span: at..at,
                });
            }
            "br" => {
                check_html_attrs(name, attributes, &[], at)?;
                out.push(Inline::HardBreak { span: at..at });
            }
            _ => {
                return Err(unsupported(
                    "html_asciidoc_element",
                    format!("inline HTML element <{name}> has no AsciiDoc counterpart"),
                    at,
                ));
            }
        },
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use regen_core::NeverCancel;

    #[test]
    fn asciidoc_normalization_and_bidirectional_conversions() -> Result<()> {
        let limits = Limits::bounded();
        let sample = b"= System Architecture\n\nRead _carefully_ and **verify** `sha256` at https://critx.ai[CritX].\n\n* First item\n** Nested item\n* Second item\n\n. Step one\n. Step two\n\n[source,rust]\n----\nfn main() {}\n----\n\n____\nQuoted guidance.\n____\n\nNOTE: Deterministic offline execution.\n\n'''\n";

        let canon = serialize(sample, &limits, &NeverCancel)?;
        let canon_again = serialize(&canon, &limits, &NeverCancel)?;
        assert_eq!(canon, canon_again, "AsciiDoc normalization is idempotent");
        assert!(compare(
            sample,
            &canon,
            &crate::measure::exact_policy(),
            &limits,
            &NeverCancel,
        )?);

        let md = to_commonmark(&canon, &limits, &NeverCancel)?;
        let restored = from_commonmark(&md, &limits, &NeverCancel)?;
        assert_eq!(
            restored, canon,
            "AsciiDoc <-> CommonMark round-trips canonically"
        );

        // Pipe table normalizes idempotently and refuses strict CommonMark 0.31.2 with asciidoc_markdown_table.
        let with_table = b"[%header]\n|===\n| Format | Role\n| AsciiDoc | Markup\n|===\n";
        let canon_table = serialize(with_table, &limits, &NeverCancel)?;
        assert_eq!(canon_table, with_table);
        assert_eq!(
            to_commonmark(with_table, &limits, &NeverCancel)
                .unwrap_err()
                .code,
            "asciidoc_markdown_table"
        );

        // Fail-closed security & syntax refusals.
        assert_eq!(
            check(b"include::/etc/passwd[]\n", &limits, &NeverCancel)
                .unwrap_err()
                .code,
            "asciidoc_include_forbidden"
        );
        assert_eq!(
            check(b"----\nunclosed\n", &limits, &NeverCancel)
                .unwrap_err()
                .code,
            "asciidoc_unterminated_code"
        );
        assert_eq!(
            check(b"a\0b\n", &limits, &NeverCancel).unwrap_err().code,
            "asciidoc_nul"
        );
        Ok(())
    }
}
