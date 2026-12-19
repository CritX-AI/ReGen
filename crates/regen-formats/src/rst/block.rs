// SPDX-License-Identifier: Apache-2.0
//! The block reader: body elements delimited by Docutils' indentation and blank-line rules
//! (reStructuredText Markup Specification as of Docutils 0.23, `docs/ref/rst/restructuredtext.rst`, "Body
//! Elements", "Sections", "Transitions", "Explicit Markup Blocks"; the order of recognition and the block
//! extents follow `docutils/parsers/rst/states.py`, `Body.patterns` and `StringList.get_indented`).
//!
//! A block is delimited before it is interpreted: an explicit markup block is its marker line and every
//! following line that is blank or indented, whatever its directive is, so an unknown directive never
//! changes what follows it. Parsed: paragraphs, bullet lists, enumerated lists (arabic numbers and `#`),
//! definition lists, field lists, literal blocks, block quotes, transitions, section titles, and
//! directives of the table the caller supplies. Delimited and carried verbatim: every other directive,
//! comments, hyperlink targets, substitution definitions, footnotes, citations, tables, line blocks, option
//! lists and doctest blocks.
//!
//! Refused (`rst_syntax_unsupported` with the byte): what Docutils reports as an error or a severe message
//! (unexpected indentation, a title where none may stand, a malformed title or table, inconsistent quoting),
//! and also what it only warns about and then reads by recovery (a block that ends without a blank line, a
//! title underline that is too short, a literal block announced and not found). ReGen has no warning
//! channel, and a recovery it imitated wrongly would be a misreading. An enumerated list keeps its sequence
//! (`enumtype`: arabic, letters or roman numerals), its start and its format; `#` is an arabic list, as for Docutils.
use super::inline;
use super::lines::{Line, drop_string, drop_vec, push, unsupported};
use crate::needs_config::{ContentModel, NeedType};
use crate::requirements::view::{Spanned, Text, TextNode};
use crate::source::Budget;
use regen_core::{Error, Result};
use std::ops::Range;

/// One line of a region: a line of the document from a column on.
#[derive(Clone, Copy, Debug)]
pub(crate) struct At {
    pub line: u32,
    pub column: u32,
}
/// Where a body is read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Place {
    /// The document and its sections: titles and transitions are read, a need is placed in the outline.
    Top,
    /// The content of a need: a need here is its child.
    Need,
    /// Anything nested deeper: a need here has no place in the outline and is refused.
    Inner,
}
/// What the caller knows of a directive name (lower case).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Class {
    Need,
    Known {
        arguments: bool,
        options: bool,
        content: ContentModel,
    },
    Include,
    Opaque,
}
pub(crate) struct NeedSource {
    /// The directive name as written.
    pub directive: Spanned<String>,
    pub title: Option<Spanned<String>>,
    /// Option name as written and value: its lines joined by a line feed.
    pub options: Vec<(Spanned<String>, Spanned<String>)>,
    pub content: Vec<Block>,
    pub span: Range<usize>,
}
pub(crate) enum Block {
    Text(TextNode),
    Transition(Range<usize>),
    /// A section title with its adornment: the character and whether it is overlined.
    Title {
        text: Spanned<String>,
        style: (char, bool),
        span: Range<usize>,
    },
    Need(Box<NeedSource>),
    /// A hyperlink target; `label` where it is an internal target (`.. _name:`).
    Target {
        label: Option<Spanned<String>>,
        raw: Spanned<String>,
    },
    /// A unit delimited and not parsed. `name` for a directive.
    Opaque {
        construct: &'static str,
        name: Option<Spanned<String>>,
        raw: Spanned<String>,
    },
}
const BLOCK_STORAGE: &str = "reStructuredText block storage";
const NODE_STORAGE: &str = "reStructuredText text node storage";
const LIST_STORAGE: &str = "reStructuredText list storage";
const REGION_STORAGE: &str = "reStructuredText region storage";

/// Child buffers and attribute values are already charged; only the new tag and attributes are allocated.
pub(crate) fn element<const N: usize>(
    budget: &mut Budget<'_>,
    tag: &str,
    attributes: [(&str, Option<Spanned<String>>); N],
    children: Text,
    span: Range<usize>,
) -> Result<TextNode> {
    let mut count = 0;
    let mut bytes = tag.len();
    for (name, value) in &attributes {
        if value.is_some() {
            count += 1;
            bytes += name.len() + size_of::<(Spanned<String>, Spanned<String>)>();
        }
    }
    budget.charge_named(bytes, NODE_STORAGE)?;
    let mut fields = Vec::with_capacity(count);
    for (name, value) in attributes {
        if let Some(value) = value {
            fields.push((Spanned::derived(name.to_owned()), value));
        }
    }
    Ok(TextNode::Element {
        tag: Spanned::derived(tag.to_owned()),
        attributes: fields,
        children,
        span: Some(span),
    })
}
/// Bytes for joined text and one source offset per byte; tokens are charged by the inline reader.
const JOINED_BYTE: usize = 1 + size_of::<usize>();
pub(crate) struct Reader<'a> {
    pub lines: &'a [Line],
    pub classify: &'a dyn Fn(&str) -> Class,
    /// Need types recognized inside otherwise opaque units.
    pub need_types: &'a [NeedType],
    /// All live reader storage, including completed subtrees.
    pub budget: Budget<'a>,
    pub units: u64,
    /// Syntax units are only kept when reading an artifact.
    pub syntax: Option<&'a mut Vec<(Range<usize>, &'static str)>>,
}
use crate::rst_markers::{Format, adornment, bullet, indent_of, option_marker};
pub(crate) use crate::rst_markers::{field_marker, starts_construct};
struct Enumerator<'t> {
    text: &'t str,
    format: Format,
    end: usize,
}
/// `(\(ENUM\)|ENUM\)|ENUM\.)( +|$)` with `ENUM` arabic, one letter, roman or `#`.
fn enumerator(text: &str) -> Option<Enumerator<'_>> {
    let (text, format, end) = crate::rst_markers::enumerator(text)?;
    Some(Enumerator { text, format, end })
}
/// The sequence of an enumerator (`states.py`, `enum.sequences`): `#` is auto-numbering, an arabic list for Docutils.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Sequence {
    Arabic,
    LowerAlpha,
    UpperAlpha,
    LowerRoman,
    UpperRoman,
    Auto,
}
/// The largest roman numeral Docutils reads and writes (`utils/_roman_numerals.py`, `MAX`).
const ROMAN_MAX: u64 = 4999;
impl Sequence {
    /// `enum.sequencepats`, matched to the end.
    fn matches(self, text: &str) -> bool {
        let single = |test: fn(&u8) -> bool| text.len() == 1 && text.as_bytes().iter().all(test);
        match self {
            Self::Arabic => !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()),
            Self::LowerAlpha => single(u8::is_ascii_lowercase),
            Self::UpperAlpha => single(u8::is_ascii_uppercase),
            Self::LowerRoman => {
                !text.is_empty() && text.bytes().all(|byte| b"ivxlcdm".contains(&byte))
            }
            Self::UpperRoman => {
                !text.is_empty() && text.bytes().all(|byte| b"IVXLCDM".contains(&byte))
            }
            Self::Auto => text == "#",
        }
    }
    /// `parse_enumerator`: `#`; else the expected sequence where it matches; else `i` and `I` as roman one; else the first sequence that matches.
    pub(crate) fn of(text: &str, expected: Option<Self>) -> Option<Self> {
        if text == "#" {
            return Some(Self::Auto);
        }
        match expected {
            Some(expected) if expected.matches(text) => return Some(expected),
            Some(_) => {}
            None if text == "i" => return Some(Self::LowerRoman),
            None if text == "I" => return Some(Self::UpperRoman),
            None => {}
        }
        [
            Self::Arabic,
            Self::LowerAlpha,
            Self::UpperAlpha,
            Self::LowerRoman,
            Self::UpperRoman,
        ]
        .into_iter()
        .find(|sequence| sequence.matches(text))
    }
    /// The ordinal of an enumerator: none for a roman numeral that is not well formed, which Docutils reads as text, and for an
    /// arabic number beyond 64 bits.
    pub(crate) fn ordinal(self, text: &str) -> Option<u64> {
        match self {
            Self::Auto => Some(1),
            Self::Arabic => text.parse::<u64>().ok().filter(|value| *value < u64::MAX),
            Self::LowerAlpha => Some(u64::from(text.as_bytes()[0] - b'a' + 1)),
            Self::UpperAlpha => Some(u64::from(text.as_bytes()[0] - b'A' + 1)),
            Self::LowerRoman | Self::UpperRoman => roman(text),
        }
    }
    /// `make_enumerator`: the enumerator of an ordinal; none where the sequence has none (beyond `z`, beyond 4999).
    pub(crate) fn spell(self, ordinal: u64) -> Option<String> {
        match self {
            Self::Auto => Some("#".to_owned()),
            Self::Arabic => Some(ordinal.to_string()),
            Self::LowerAlpha | Self::UpperAlpha => (1..=26).contains(&ordinal).then(|| {
                char::from(if self == Self::LowerAlpha { b'a' } else { b'A' } + (ordinal - 1) as u8)
                    .to_string()
            }),
            Self::LowerRoman | Self::UpperRoman => (1..=ROMAN_MAX).contains(&ordinal).then(|| {
                let (mut rest, mut out) = (ordinal, String::new());
                for (value, name) in [
                    (1000, "M"),
                    (900, "CM"),
                    (500, "D"),
                    (400, "CD"),
                    (100, "C"),
                    (90, "XC"),
                    (50, "L"),
                    (40, "XL"),
                    (10, "X"),
                    (9, "IX"),
                    (5, "V"),
                    (4, "IV"),
                    (1, "I"),
                ] {
                    while rest >= value {
                        rest -= value;
                        out.push_str(name);
                    }
                }
                if self == Self::LowerRoman {
                    out.to_ascii_lowercase()
                } else {
                    out
                }
            }),
        }
    }
    /// The name of a sequence in the view (`enumtype` of Docutils' `enumerated_list`); arabic is the default and not written.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Arabic | Self::Auto => "arabic",
            Self::LowerAlpha => "loweralpha",
            Self::UpperAlpha => "upperalpha",
            Self::LowerRoman => "lowerroman",
            Self::UpperRoman => "upperroman",
        }
    }
    pub(crate) fn named(name: &str) -> Option<Self> {
        [
            Self::Arabic,
            Self::LowerAlpha,
            Self::UpperAlpha,
            Self::LowerRoman,
            Self::UpperRoman,
        ]
        .into_iter()
        .find(|sequence| sequence.name() == name)
    }
}
/// `RomanNumeral.from_string` on an upper-case numeral: a well-formed numeral up to 4999, or none.
fn roman(text: &str) -> Option<u64> {
    let bytes = text.as_bytes();
    let get = |at| bytes.get(at).map(u8::to_ascii_uppercase);
    let (mut at, mut value) = (0usize, 0u64);
    let take = |unit: u8, most: u64, at: &mut usize| -> u64 {
        let mut count = 0;
        while count < most && get(*at) == Some(unit) {
            *at += 1;
            count += 1;
        }
        count
    };
    value += 1000 * take(b'M', 4, &mut at);
    for (one, five, ten, worth) in [
        (b'C', b'D', b'M', 100),
        (b'X', b'L', b'C', 10),
        (b'I', b'V', b'X', 1),
    ] {
        if at == bytes.len() {
            break;
        }
        if get(at) == Some(one) && get(at + 1) == Some(ten) {
            value += 9 * worth;
            at += 2;
            continue;
        }
        if get(at) == Some(one) && get(at + 1) == Some(five) {
            value += 4 * worth;
            at += 2;
            continue;
        }
        if get(at) == Some(five) {
            value += 5 * worth;
            at += 1;
        }
        value += worth * take(one, 3, &mut at);
    }
    (at == bytes.len() && value > 0).then_some(value)
}
/// The display width Docutils computes for a title (`utils.column_width`): at least and at most. One column wide
/// and never combining are the characters below U+0300 and the Greek and Cyrillic blocks without the Cyrillic
/// combining marks (U+0483 to U+0489); for any other character the width needs Unicode tables.
fn width(title: &str) -> (usize, usize) {
    let low = title
        .chars()
        .filter(|c| matches!(*c as u32, 0..0x300 | 0x370..=0x482 | 0x48A..=0x52F))
        .count();
    (low, low + 2 * (title.chars().count() - low))
}
fn simple_name(text: &str) -> usize {
    let bytes = text.as_bytes();
    let mut at = 0;
    loop {
        let start = at;
        while bytes.get(at).is_some_and(u8::is_ascii_alphanumeric) {
            at += 1;
        }
        if at == start {
            return if start == 0 { 0 } else { start - 1 };
        }
        if bytes.get(at).is_some_and(|byte| b"-._+:".contains(byte))
            && bytes.get(at + 1).is_some_and(u8::is_ascii_alphanumeric)
        {
            at += 1;
        } else {
            return at;
        }
    }
}
/// Whether a title written with only an underline would be read as another construct: whatever starts one, but an enumerator,
/// which the underline below it makes text (`is_enumerated_list_item`).
pub(crate) fn title_reads_otherwise(line: &str) -> bool {
    enumerator(line).is_none() && starts_construct(line)
}
/// An explicit markup start or an anonymous target: such blocks may follow each other without a blank line (`states.py`, `Explicit`).
fn explicit_start(line: &str) -> bool {
    line == ".." || line.starts_with(".. ") || line == "__" || line.starts_with("__ ")
}
enum Explicit<'t> {
    Comment,
    Footnote,
    Citation,
    Target,
    Substitution,
    Directive {
        name: &'t str,
        start: usize,
        after: usize,
    },
}
impl<'a> Reader<'a> {
    fn text(&self, at: At) -> &'a str {
        let line: &'a str = &self.lines[at.line as usize].text;
        &line[(at.column as usize).min(line.len())..]
    }
    fn blank(&self, at: At) -> bool {
        self.text(at).is_empty()
    }
    fn offset(&self, at: At, column: usize) -> usize {
        self.lines[at.line as usize].at(at.column as usize + column)
    }
    fn end(&self, at: At) -> usize {
        let line = &self.lines[at.line as usize];
        line.at(line.text.len())
    }
    fn span(&self, region: &[At]) -> Range<usize> {
        self.offset(region[0], 0)..self.end(region[region.len() - 1])
    }
    fn line_span(&self, at: At) -> Range<usize> {
        self.offset(at, 0)..self.end(at)
    }
    fn refuse(&self, at: At, message: impl Into<String>) -> Error {
        unsupported(message, self.offset(at, 0))
    }
    fn unit(&mut self) -> Result<()> {
        crate::source::check_cancel(self.budget.cancel)?;
        self.units += 1;
        if self.units > self.budget.limits.units {
            return Err(crate::source::exceeded(
                "units",
                "reStructuredText unit population",
                self.units,
                self.budget.limits.units,
                regen_core::Quantity::Records,
            ));
        }
        Ok(())
    }
    /// The lines after `from` that are blank or indented: the index after them.
    fn indented_end(&self, region: &[At], from: usize) -> usize {
        let mut at = from;
        while at < region.len()
            && (self.blank(region[at]) || self.text(region[at]).starts_with(' '))
        {
            at += 1;
        }
        at
    }
    fn trimmed(&self, region: &[At]) -> usize {
        let mut end = region.len();
        while end > 0 && self.blank(region[end - 1]) {
            end -= 1;
        }
        end
    }
    fn dedent_into(&self, region: &[At], result: &mut Vec<At>) -> Result<()> {
        let least = region
            .iter()
            .filter(|at| !self.blank(**at))
            .map(|at| indent_of(self.text(*at)))
            .min()
            .unwrap_or(0);
        let least = u32::try_from(least)
            .map_err(|error| Error::limit(format!("{REGION_STORAGE}: {error}")))?;
        result.extend(region.iter().map(|at| At {
            line: at.line,
            column: at.column + least,
        }));
        Ok(())
    }
    fn dedent(&mut self, region: &[At]) -> Result<Vec<At>> {
        self.budget
            .charge_named(size_of_val(region), REGION_STORAGE)?;
        let mut result = Vec::with_capacity(region.len());
        self.dedent_into(region, &mut result)?;
        Ok(result)
    }
    fn shifted(&mut self, lines: &[At], range: Range<usize>, column: usize) -> Result<Vec<At>> {
        let region = lines
            .get(range)
            .ok_or_else(|| Error::missing(REGION_STORAGE))?;
        let Some((first, rest)) = region.split_first() else {
            return Ok(Vec::new());
        };
        let column = u32::try_from(column)
            .map_err(|error| Error::limit(format!("{REGION_STORAGE}: {error}")))?;
        self.budget
            .charge_named(size_of_val(region), REGION_STORAGE)?;
        let mut result = Vec::with_capacity(region.len());
        result.push(At {
            line: first.line,
            column: first.column + column,
        });
        self.dedent_into(rest, &mut result)?;
        Ok(result)
    }
    /// A block whose first line starts at a known column and whose other lines share their least indentation
    /// (`get_first_known_indented`): the block without trailing blank lines, and the index after it.
    fn first_known(&mut self, region: &[At], at: usize, first: usize) -> Result<(Vec<At>, usize)> {
        let next = self.indented_end(region, at + 1);
        let mut block = self.shifted(region, at..next, first)?;
        block.truncate(self.trimmed(&block).max(1));
        Ok((block, next))
    }
    /// A block whose every line is indented by a known amount (`get_known_indented`).
    fn known(&mut self, region: &[At], at: usize, indent: usize) -> Result<(Vec<At>, usize)> {
        let mut next = at + 1;
        while next < region.len()
            && (self.blank(region[next]) || indent_of(self.text(region[next])) >= indent)
        {
            next += 1;
        }
        self.budget.charge_named(
            (next - at) * size_of::<At>(),
            "reStructuredText region storage",
        )?;
        let mut block: Vec<At> = region[at..next]
            .iter()
            .map(|line| At {
                line: line.line,
                column: line.column + indent as u32,
            })
            .collect();
        block.truncate(self.trimmed(&block).max(1));
        Ok((block, next))
    }
    fn syntax(&mut self, span: Range<usize>, kind: &'static str) -> Result<()> {
        if let Some(syntax) = self.syntax.as_deref_mut() {
            push(
                &mut self.budget,
                syntax,
                (span, kind),
                "reStructuredText syntax storage",
            )?;
        }
        Ok(())
    }
    /// A block must end at a blank line or at the end; Docutils warns and reads on by recovery.
    fn finished(&self, region: &[At], next: usize, what: &str) -> Result<()> {
        if next < region.len() && !self.blank(region[next - 1]) {
            return Err(self.refuse(region[next], format!("{what} ends without a blank line")));
        }
        Ok(())
    }
    /// The text of a block's lines with the byte of the artifact behind each of its bytes. Reading its inline markup
    /// holds the joined text and offsets; the inline reader charges its own tokens.
    fn joined(&mut self, lines: &[At]) -> Result<(String, Vec<usize>)> {
        let length = lines
            .iter()
            .map(|at| self.text(*at).len() + 1)
            .sum::<usize>();
        self.budget.charge_named(
            length
                .saturating_mul(JOINED_BYTE)
                .saturating_add(size_of::<usize>()),
            "reStructuredText text block",
        )?;
        let (mut text, mut offsets) = (
            String::with_capacity(length),
            Vec::with_capacity(length + 1),
        );
        for (index, at) in lines.iter().enumerate() {
            if index > 0 {
                text.push('\n');
                offsets.push(self.end(lines[index - 1]));
            }
            let line = self.text(*at);
            offsets.extend((0..line.len()).map(|column| self.offset(*at, column)));
            text.push_str(line);
        }
        offsets.push(lines.last().map_or(0, |at| self.end(*at)));
        Ok((text, offsets))
    }
    fn drop_joined(&mut self, text: String, offsets: Vec<usize>) {
        let bytes = text.capacity() + offsets.capacity() * size_of::<usize>();
        drop((text, offsets));
        self.budget.release(bytes);
    }
    fn raw(&mut self, region: &[At]) -> Result<Spanned<String>> {
        let length = region.iter().map(|at| self.text(*at).len()).sum::<usize>()
            + region.len().saturating_sub(1);
        self.budget
            .charge_named(length, "reStructuredText block text")?;
        let mut text = String::with_capacity(length);
        for (i, &at) in region.iter().enumerate() {
            if i != 0 {
                text.push('\n');
            }
            text.push_str(self.text(at));
        }
        Ok(Spanned::new(text, self.span(region)))
    }
    /// Whether a carried unit holds a line that reads as a need directive: the profile cannot know whether the unit parses its content (design 4.2).
    fn ambiguous(&self, region: &[At]) -> Result<()> {
        for at in region {
            let line = self.text(*at).trim_start_matches(' ');
            let Some(rest) = line.strip_prefix("..").filter(|rest| rest.starts_with(' ')) else {
                continue;
            };
            let rest = rest.trim_start_matches(' ');
            let end = simple_name(rest);
            let tail = rest[end..].strip_prefix(' ').unwrap_or(&rest[end..]);
            if end > 0
                && tail
                    .strip_prefix("::")
                    .is_some_and(|tail| tail.is_empty() || tail.starts_with(' '))
                && self
                    .need_types
                    .iter()
                    .any(|kind| kind.directive.eq_ignore_ascii_case(&rest[..end]))
            {
                return Err(Error::invalid("rst_directive_ambiguous", format!("a carried unit holds a line that reads as the need directive {}: declare the enclosing directive in [regen.rst.directives] as body or literal", &rest[..end])).at(self.offset(*at, 0)));
            }
        }
        Ok(())
    }
    fn body_nodes(&mut self, region: &[At], depth: u64) -> Result<Text> {
        let blocks = self.body(region, Place::Inner, depth)?;
        nodes(blocks, &mut self.budget)
    }
}
/// Blocks as text nodes, where every block is text: inside a list item, a quote, a directive body or the content of a need.
pub(crate) fn nodes(blocks: Vec<Block>, budget: &mut Budget<'_>) -> Result<Text> {
    let storage = blocks.capacity() * size_of::<Block>();
    budget.charge_named(blocks.len() * size_of::<TextNode>(), NODE_STORAGE)?;
    let mut text = Vec::with_capacity(blocks.len());
    for block in blocks {
        text.push(block.into_node(budget)?);
    }
    budget.release(storage);
    Ok(text)
}

impl Block {
    pub(crate) fn into_node(self, budget: &mut Budget<'_>) -> Result<TextNode> {
        match self {
            Self::Text(node) => Ok(node),
            Self::Transition(span) => element(budget, "hr", [], Vec::new(), span),
            Self::Target { label, raw } => {
                if let Some(label) = label {
                    let bytes = label.value.capacity();
                    drop(label);
                    budget.release(bytes);
                }
                let span = raw.span.unwrap_or(0..0);
                element(
                    budget,
                    "hyperlink-target",
                    [("raw", Some(Spanned::derived(raw.value)))],
                    Vec::new(),
                    span,
                )
            }
            Self::Opaque {
                construct,
                name,
                raw,
            } => {
                let span = raw.span.clone().unwrap_or(0..0);
                element(
                    budget,
                    construct,
                    [
                        ("name", name.map(|name| Spanned::derived(name.value))),
                        ("raw", Some(raw)),
                    ],
                    Vec::new(),
                    span,
                )
            }
            Self::Title { span, .. } => Err(unsupported(
                "a section title where none may stand",
                span.start,
            )),
            Self::Need(need) => Err(unsupported(
                "a need directive inside a block that has no place in the outline",
                need.span.start,
            )),
        }
    }
}
impl<'a> Reader<'a> {
    fn element<const N: usize>(
        &mut self,
        tag: &str,
        attributes: [(&str, Option<Spanned<String>>); N],
        children: Text,
        span: Range<usize>,
    ) -> Result<TextNode> {
        element(&mut self.budget, tag, attributes, children, span)
    }
    fn paragraph(&mut self, text: &str, offsets: &[usize]) -> Result<Block> {
        let span = offsets[0]..offsets[text.len() - 1] + 1;
        let children = inline::parse(text, offsets, &mut self.budget)?;
        Ok(Block::Text(self.element("p", [], children, span)?))
    }
    /// Read the body elements of a region.
    pub(crate) fn body(&mut self, region: &[At], place: Place, depth: u64) -> Result<Vec<Block>> {
        if depth > self.budget.limits.depth {
            return Err(crate::source::exceeded(
                "depth",
                "reStructuredText nesting depth",
                depth,
                self.budget.limits.depth,
                regen_core::Quantity::Levels,
            ));
        }
        let mut blocks = Vec::new();
        let mut at = 0;
        while let Some(&first) = region.get(at) {
            if self.blank(first) {
                at += 1;
                continue;
            }
            self.unit()?;
            let text = self.text(first);
            at = if text.starts_with(' ') {
                let next = self.indented_end(region, at);
                self.quote(&region[at..next], &mut blocks, depth)?;
                self.finished(region, next, "a block quote")?;
                next
            } else if bullet(text).is_some() {
                self.bullet_list(region, at, &mut blocks, depth)?
            } else if let Some(found) = enumerator(text) {
                match self.enumerated_list(region, at, &found, &mut blocks, depth)? {
                    Some(next) => next,
                    None => self.text_block(region, at, place, &mut blocks, depth)?,
                }
            } else if field_marker(text).is_some() {
                self.field_list(region, at, &mut blocks, depth)?
            } else if option_marker(text) {
                self.option_list(region, at, &mut blocks)?
            } else if text == ">>>" || text.starts_with(">>> ") {
                let next = (at..region.len())
                    .find(|index| self.blank(region[*index]))
                    .unwrap_or(region.len());
                let doctest = Block::Opaque {
                    construct: "doctest",
                    name: None,
                    raw: self.raw(&region[at..next])?,
                };
                push(&mut self.budget, &mut blocks, doctest, BLOCK_STORAGE)?;
                next
            } else if text == "|" || text.starts_with("| ") {
                self.line_block(region, at, &mut blocks)?
            } else if text.starts_with("+-")
                && text.ends_with("-+")
                && text.bytes().all(|byte| matches!(byte, b'+' | b'-'))
                && text.len() >= 5
            {
                self.grid_table(region, at, &mut blocks)?
            } else if text.starts_with('=')
                && text.contains(' ')
                && text.bytes().all(|byte| matches!(byte, b'=' | b' '))
            {
                self.simple_table(region, at, &mut blocks)?
            } else if text == ".." || text.starts_with(".. ") {
                self.explicit(region, at, place, &mut blocks, depth)?
            } else if text == "__" || text.starts_with("__ ") {
                let next = self.indented_end(region, at + 1);
                let end = at + self.trimmed(&region[at..next]);
                let target = Block::Target {
                    label: None,
                    raw: self.raw(&region[at..end])?,
                };
                push(&mut self.budget, &mut blocks, target, BLOCK_STORAGE)?;
                if next < region.len()
                    && !self.blank(region[next - 1])
                    && !explicit_start(self.text(region[next]))
                {
                    return Err(self.refuse(
                        region[next],
                        "an anonymous target ends without a blank line",
                    ));
                }
                next
            } else {
                self.text_block(region, at, place, &mut blocks, depth)?
            };
        }
        Ok(blocks)
    }
    fn quote(&mut self, region: &[At], blocks: &mut Vec<Block>, depth: u64) -> Result<()> {
        let indented = self.dedent(region)?;
        let mut rest = &indented[..self.trimmed(&indented)];
        while !rest.is_empty() {
            // An attribution (`states.py`, `Body.split_attribution`): after a blank line, a line that starts with `--`, `---` or an em dash; its other lines share one indentation.
            let (mut split, mut blank, mut seen) = (None, None, false);
            for index in 0..rest.len() {
                let line = self.text(rest[index]);
                if line.is_empty() {
                    blank = Some(index);
                    continue;
                }
                if seen && index > 0 && blank == Some(index - 1) {
                    let dash = if line.starts_with("---") && !line.starts_with("----") {
                        3
                    } else if line.starts_with("--") && !line.starts_with("---") {
                        2
                    } else if line.starts_with('\u{2014}') {
                        '\u{2014}'.len_utf8()
                    } else {
                        0
                    };
                    let start = dash + indent_of(&line[dash..]);
                    if dash > 0 && start < line.len() {
                        let (mut end, mut indent, mut shaped) = (rest.len(), None, true);
                        for (other, at) in rest.iter().copied().enumerate().skip(index + 1) {
                            let line = self.text(at);
                            if line.is_empty() {
                                end = other;
                                break;
                            }
                            match indent {
                                None => indent = Some(indent_of(line)),
                                Some(indent) => {
                                    if indent_of(line) != indent {
                                        shaped = false;
                                        break;
                                    }
                                }
                            }
                        }
                        if shaped {
                            split = Some((index, end, start, indent.unwrap_or(0)));
                            break;
                        }
                    }
                }
                seen = true;
            }
            let (quoted, attribution, remaining) = match split {
                Some((index, end, start, indent)) => (
                    &rest[..index],
                    Some((&rest[index..end], start, indent)),
                    &rest[end..],
                ),
                None => (rest, None, &rest[rest.len()..]),
            };
            let mut children = self.body_nodes(quoted, depth + 1)?;
            if let Some((lines, start, indent)) = attribution {
                self.budget
                    .charge_named(size_of_val(lines), REGION_STORAGE)?;
                let lines: Vec<At> = lines
                    .iter()
                    .enumerate()
                    .map(|(index, at)| At {
                        line: at.line,
                        column: at.column + if index == 0 { start } else { indent } as u32,
                    })
                    .collect();
                let (text, offsets) = self.joined(&lines)?;
                let span = self.span(&lines);
                let inline = inline::parse(&text, &offsets, &mut self.budget)?;
                self.drop_joined(text, offsets);
                drop_vec(&mut self.budget, lines);
                let attribution = element(&mut self.budget, "attribution", [], inline, span)?;
                push(&mut self.budget, &mut children, attribution, NODE_STORAGE)?;
            }
            let end = rest.len() - remaining.len();
            let quote =
                self.element("blockquote", [], children, self.span(rest.split_at(end).0))?;
            push(&mut self.budget, blocks, Block::Text(quote), BLOCK_STORAGE)?;
            rest = remaining;
            while rest.first().is_some_and(|at| self.blank(*at)) {
                rest = &rest[1..];
            }
        }
        drop_vec(&mut self.budget, indented);
        Ok(())
    }
    fn item(
        &mut self,
        region: &[At],
        at: usize,
        column: usize,
        depth: u64,
    ) -> Result<(TextNode, usize)> {
        // `Body.list_item`: a marker with text beside it fixes the indentation; a bare marker takes that of the lines below.
        let (block, next) = if self.text(region[at]).len() > column {
            self.known(region, at, column)?
        } else {
            self.first_known(region, at, column)?
        };
        self.syntax(
            self.offset(region[at], 0)
                ..self.offset(region[at], column.min(self.text(region[at]).len())),
            "list-marker",
        )?;
        let children = self.body_nodes(&block, depth + 1)?;
        let item = self.element(
            "li",
            [],
            children,
            self.offset(region[at], 0)..self.end(block[block.len() - 1]),
        )?;
        drop_vec(&mut self.budget, block);
        Ok((item, next))
    }
    fn bullet_list(
        &mut self,
        region: &[At],
        start: usize,
        blocks: &mut Vec<Block>,
        depth: u64,
    ) -> Result<usize> {
        let mark = self.text(region[start]).chars().next();
        let (mut items, mut at) = (Vec::new(), start);
        loop {
            let column = bullet(self.text(region[at])).expect("a bullet");
            let (item, next) = self.item(region, at, column, depth)?;
            push(&mut self.budget, &mut items, item, LIST_STORAGE)?;
            at = next;
            if at >= region.len()
                || self.text(region[at]).chars().next() != mark
                || bullet(self.text(region[at])).is_none()
            {
                break;
            }
            self.unit()?;
        }
        self.finished(region, at, "a bullet list")?;
        let list = self.element(
            "ul",
            [],
            items,
            self.offset(region[start], 0)..self.end(region[self.trimmed(&region[..at]) - 1]),
        )?;
        push(&mut self.budget, blocks, Block::Text(list), BLOCK_STORAGE)?;
        Ok(at)
    }
    /// `Body.is_enumerated_list_item`: the line after is blank, indented, or carries the next enumerator or `#`; where the
    /// sequence has no next enumerator, only a blank or indented line follows.
    fn follows(
        &mut self,
        region: &[At],
        at: usize,
        sequence: Sequence,
        ordinal: u64,
        format: Format,
    ) -> Result<bool> {
        let Some(line) = region.get(at + 1).map(|at| self.text(*at)) else {
            return Ok(true);
        };
        if line.is_empty() || line.starts_with(' ') {
            return Ok(true);
        }
        // A decimal ordinal is at most 20 bytes, and the two roman spellings together at most 32.
        self.budget.charge_named(64, LIST_STORAGE)?;
        let matches = |ordinal: &str| {
            let (prefix, suffix) = match format {
                Format::Period => ("", ". "),
                Format::Paren => ("", ") "),
                Format::Parens => ("(", ") "),
            };
            line.strip_prefix(prefix)
                .and_then(|line| line.strip_prefix(ordinal))
                .is_some_and(|tail| tail.starts_with(suffix))
        };
        let result = sequence
            .spell(ordinal)
            .is_some_and(|next| matches(&next) || matches("#"));
        self.budget.release(64);
        Ok(result)
    }
    fn enumerated_list(
        &mut self,
        region: &[At],
        start: usize,
        first: &Enumerator<'_>,
        blocks: &mut Vec<Block>,
        depth: u64,
    ) -> Result<Option<usize>> {
        // `Body.enumerator`: a sequence and an ordinal, or text (a roman numeral that is not well formed).
        let Some(sequence) = Sequence::of(first.text, None) else {
            return Ok(None);
        };
        let Some(mut ordinal) = sequence.ordinal(first.text) else {
            return if sequence == Sequence::Arabic {
                Err(self.refuse(region[start], "an enumerator beyond 64 bits"))
            } else {
                Ok(None)
            };
        };
        if !self.follows(region, start, sequence, ordinal + 1, first.format)? {
            return Ok(None);
        }
        let (enumtype, begin) = (
            if sequence == Sequence::Auto {
                Sequence::Arabic
            } else {
                sequence
            },
            ordinal,
        );
        let mut auto = sequence == Sequence::Auto;
        let (mut items, mut at, mut column) = (Vec::new(), start, first.end);
        loop {
            let (item, next) = self.item(region, at, column, depth)?;
            push(&mut self.budget, &mut items, item, LIST_STORAGE)?;
            at = next;
            // `EnumeratedList.enumerator`: the same format, and `#` or the next number while no item was `#`.
            // `EnumeratedList.enumerator`: the same format, and `#`, or the list's sequence with the next ordinal while no item was `#`.
            let Some(found) = region.get(at).and_then(|line| enumerator(self.text(*line))) else {
                break;
            };
            let Some(next) = Sequence::of(found.text, Some(enumtype)) else {
                break;
            };
            let Some(number) = next.ordinal(found.text) else {
                break;
            };
            if found.format != first.format
                || next != Sequence::Auto && (next != enumtype || auto || number != ordinal + 1)
            {
                break;
            }
            if !self.follows(region, at, next, number + 1, found.format)? {
                break;
            }
            auto |= next == Sequence::Auto;
            ordinal = number;
            column = found.end;
            self.unit()?;
        }
        self.finished(region, at, "an enumerated list")?;
        let start_attr = if begin == 1 {
            None
        } else {
            // A u64 has at most 20 decimal digits.
            self.budget.charge_named(32, LIST_STORAGE)?;
            let value = begin.to_string();
            self.budget.release(32 - value.capacity());
            Some(Spanned::derived(value))
        };
        let sequence_name = (enumtype != Sequence::Arabic).then_some(enumtype.name());
        let format = match first.format {
            Format::Period => None,
            Format::Paren => Some("rparen"),
            Format::Parens => Some("parens"),
        };
        self.budget.charge_named(
            sequence_name.map_or(0, str::len) + format.map_or(0, str::len),
            LIST_STORAGE,
        )?;
        let list = self.element(
            "ol",
            [
                ("start", start_attr),
                (
                    "enumtype",
                    sequence_name.map(|value| Spanned::derived(value.to_owned())),
                ),
                (
                    "format",
                    format.map(|value| Spanned::derived(value.to_owned())),
                ),
            ],
            items,
            self.offset(region[start], 0)..self.end(region[self.trimmed(&region[..at]) - 1]),
        )?;
        push(&mut self.budget, blocks, Block::Text(list), BLOCK_STORAGE)?;
        Ok(Some(at))
    }
    fn field_list(
        &mut self,
        region: &[At],
        start: usize,
        blocks: &mut Vec<Block>,
        depth: u64,
    ) -> Result<usize> {
        let (mut fields, mut at) = (Vec::new(), start);
        loop {
            let line = self.text(region[at]);
            let (colon, column) = field_marker(line).expect("a field marker");
            let (block, next) = self.first_known(region, at, column)?;
            self.syntax(
                self.offset(region[at], 0)..self.offset(region[at], colon + 1),
                "field-marker",
            )?;
            let children = self.body_nodes(&block, depth + 1)?;
            let name = &line[1..colon];
            self.budget.charge_named(name.len(), LIST_STORAGE)?;
            let field = self.element(
                "field",
                [("name", Some(Spanned::derived(name.to_owned())))],
                children,
                self.offset(region[at], 0)..self.end(block[block.len() - 1]),
            )?;
            drop_vec(&mut self.budget, block);
            push(&mut self.budget, &mut fields, field, LIST_STORAGE)?;
            at = next;
            if at >= region.len() || field_marker(self.text(region[at])).is_none() {
                break;
            }
            self.unit()?;
        }
        self.finished(region, at, "a field list")?;
        let list = self.element(
            "fields",
            [],
            fields,
            self.offset(region[start], 0)..self.end(region[self.trimmed(&region[..at]) - 1]),
        )?;
        push(&mut self.budget, blocks, Block::Text(list), BLOCK_STORAGE)?;
        Ok(at)
    }
    fn carried(
        &mut self,
        region: &[At],
        start: usize,
        next: usize,
        construct: &'static str,
        check: bool,
        blocks: &mut Vec<Block>,
    ) -> Result<usize> {
        let end = start + self.trimmed(&region[start..next]);
        if check {
            self.ambiguous(&region[start + 1..end])?;
        }
        let raw = self.raw(&region[start..end])?;
        self.syntax(raw.span.clone().unwrap_or(0..0), construct)?;
        push(
            &mut self.budget,
            blocks,
            Block::Opaque {
                construct,
                name: None,
                raw,
            },
            BLOCK_STORAGE,
        )?;
        Ok(next)
    }
    fn option_list(
        &mut self,
        region: &[At],
        start: usize,
        blocks: &mut Vec<Block>,
    ) -> Result<usize> {
        let mut at = start;
        loop {
            at = self.indented_end(region, at + 1);
            if at >= region.len() || !option_marker(self.text(region[at])) {
                break;
            }
        }
        self.finished(region, at, "an option list")?;
        self.carried(region, start, at, "option-list", true, blocks)
    }
    fn line_block(
        &mut self,
        region: &[At],
        start: usize,
        blocks: &mut Vec<Block>,
    ) -> Result<usize> {
        let mut at = start;
        loop {
            at += 1;
            // `LineBlock.line_block`: a line's continuation is indented and ends at a blank line.
            while at < region.len() && self.text(region[at]).starts_with(' ') {
                at += 1;
            }
            match region.get(at).map(|line| self.text(*line)) {
                None | Some("") => break,
                Some(line) if line == "|" || line.starts_with("| ") => {}
                Some(_) => {
                    return Err(self.refuse(region[at], "a line block ends without a blank line"));
                }
            }
        }
        self.carried(region, start, at, "line-block", false, blocks)
    }
    fn grid_table(
        &mut self,
        region: &[At],
        start: usize,
        blocks: &mut Vec<Block>,
    ) -> Result<usize> {
        let next = (start..region.len())
            .find(|index| self.blank(region[*index]))
            .unwrap_or(region.len());
        // `Body.isolate_grid_table`: every line starts at the left edge with `+` or `|`, and the last is a border.
        for &at in &region[start..next] {
            let line = self.text(at);
            if !line.starts_with(['+', '|']) {
                return Err(self.refuse(
                    at,
                    "a malformed grid table: a line does not start with + or |",
                ));
            }
        }
        let last = self.text(region[next - 1]);
        if !(last.starts_with("+-")
            && last.ends_with("-+")
            && last.bytes().all(|byte| matches!(byte, b'+' | b'-')))
        {
            return Err(self.refuse(region[next - 1], "a malformed grid table: no bottom border"));
        }
        self.carried(region, start, next, "table", true, blocks)
    }
    fn simple_table(
        &mut self,
        region: &[At],
        start: usize,
        blocks: &mut Vec<Block>,
    ) -> Result<usize> {
        // `Body.isolate_simple_table`: the table ends at its second border, or at a border before a blank line or the end.
        let border = |line: &str| {
            line.starts_with('=') && line.bytes().all(|byte| matches!(byte, b'=' | b' '))
        };
        let width = self.text(region[start]).len();
        let (mut found, mut end) = (0, None);
        for at in start + 1..region.len() {
            let line = self.text(region[at]);
            if !border(line) {
                continue;
            }
            if line.len() != width {
                return Err(self.refuse(
                    region[at],
                    "a malformed simple table: a border does not match the top border",
                ));
            }
            found += 1;
            if found == 2 || at + 1 == region.len() || self.blank(region[at + 1]) {
                end = Some(at + 1);
                break;
            }
        }
        let Some(end) = end else {
            return Err(self.refuse(region[start], "a malformed simple table: no bottom border"));
        };
        if end < region.len() && !self.blank(region[end]) {
            return Err(self.refuse(region[end], "a simple table ends without a blank line"));
        }
        self.carried(region, start, end, "table", true, blocks)
    }
    fn explicit_kind(&self, at: At, rest: &'a str, column: usize) -> Result<Explicit<'a>> {
        let foreign = |text: &str| !text.is_ascii();
        if let Some(inner) = rest.strip_prefix('[')
            && let Some(close) = inner.find(']')
        {
            let (label, tail) = (&inner[..close], &inner[close + 1..]);
            if tail.is_empty() || tail.starts_with(' ') {
                let name = label.strip_prefix('#').unwrap_or(label);
                if label == "*"
                    || label == "#"
                    || !label.is_empty() && label.bytes().all(|byte| byte.is_ascii_digit())
                    || label.starts_with('#') && simple_name(name) == name.len()
                {
                    return Ok(Explicit::Footnote);
                }
                if !label.is_empty() && simple_name(label) == label.len() {
                    return Ok(Explicit::Citation);
                }
                if foreign(label) && !label.contains(' ') {
                    return Err(self.refuse(at, "a footnote or citation label with a non-ASCII character: whether it is a label needs Unicode tables"));
                }
            }
        }
        if rest.starts_with('_') && rest.len() > 1 && !rest[1..].starts_with(' ') {
            return Ok(Explicit::Target);
        }
        if rest.starts_with('|') && rest.len() > 1 && !rest[1..].starts_with(' ') {
            return Ok(Explicit::Substitution);
        }
        // `\.\.[ ]+(simplename)[ ]?::([ ]+|$)`.
        let end = simple_name(rest);
        let tail = rest[end..].strip_prefix(' ').unwrap_or(&rest[end..]);
        if let Some(after) = tail
            .strip_prefix("::")
            .filter(|after| after.is_empty() || after.starts_with(' '))
            && end > 0
        {
            return Ok(Explicit::Directive {
                name: &rest[..end],
                start: column,
                after: rest.len() - after.len() + indent_of(after) + column,
            });
        }
        // A name with a non-ASCII letter may be a directive name for Docutils (`\w` is Unicode).
        if let Some(marker) = rest.find("::") {
            let name = rest[..marker].strip_suffix(' ').unwrap_or(&rest[..marker]);
            let tail = &rest[marker + 2..];
            if !name.is_empty()
                && foreign(name)
                && !name.contains(' ')
                && (tail.is_empty() || tail.starts_with(' '))
            {
                return Err(self.refuse(at, "a directive name with a non-ASCII character: whether it is a directive needs Unicode tables"));
            }
        }
        Ok(Explicit::Comment)
    }
    fn explicit(
        &mut self,
        region: &[At],
        start: usize,
        place: Place,
        blocks: &mut Vec<Block>,
        depth: u64,
    ) -> Result<usize> {
        let line = self.text(region[start]);
        let column = 2 + indent_of(&line[2..]);
        let rest = &line[column..];
        // "An explicit markup start followed by a blank line and nothing else" is an empty comment and takes no block ("Comments").
        if rest.is_empty() && region.get(start + 1).is_none_or(|next| self.blank(*next)) {
            let comment = Block::Opaque {
                construct: "comment",
                name: None,
                raw: self.raw(&region[start..=start])?,
            };
            push(&mut self.budget, blocks, comment, BLOCK_STORAGE)?;
            return Ok(start + 1);
        }
        let next = self.indented_end(region, start + 1);
        let end = start + self.trimmed(&region[start..next]);
        let block = &region[start..end];
        match self.explicit_kind(region[start], rest, column)? {
            Explicit::Comment => {
                let raw = self.raw(block)?;
                self.syntax(raw.span.clone().unwrap_or(0..0), "comment")?;
                push(
                    &mut self.budget,
                    blocks,
                    Block::Opaque {
                        construct: "comment",
                        name: None,
                        raw,
                    },
                    BLOCK_STORAGE,
                )?;
            }
            kind @ (Explicit::Footnote | Explicit::Citation | Explicit::Substitution) => {
                self.ambiguous(&block[1..])?;
                let raw = self.raw(block)?;
                self.syntax(raw.span.clone().unwrap_or(0..0), "explicit-markup")?;
                push(
                    &mut self.budget,
                    blocks,
                    Block::Opaque {
                        construct: match kind {
                            Explicit::Footnote => "footnote",
                            Explicit::Citation => "citation",
                            _ => "substitution-definition",
                        },
                        name: None,
                        raw,
                    },
                    BLOCK_STORAGE,
                )?;
            }
            Explicit::Target => {
                // An internal target: `.. _name:` and nothing after ("Hyperlink Targets"). The name ends at the first colon before a space or the end.
                let name = &rest[1..];
                let mut label = None;
                if block.len() == 1 && !name.contains('\\') {
                    let colon = name
                        .char_indices()
                        .find(|(at, c)| {
                            *c == ':' && matches!(name[at + 1..].chars().next(), None | Some(' '))
                        })
                        .map(|(at, _)| at);
                    if colon.is_some_and(|colon| colon + 1 == name.len() && colon > 0) {
                        let inner = &name[..name.len() - 1];
                        let (inner, shift) = match inner
                            .strip_prefix('`')
                            .and_then(|inner| inner.strip_suffix('`'))
                        {
                            Some(quoted) if !quoted.is_empty() => (quoted, 1),
                            _ => (inner, 0),
                        };
                        if !inner.contains('`') && !inner.starts_with('_') && inner.trim() == inner
                        {
                            let from = self.offset(region[start], column + 1 + shift);
                            self.budget
                                .charge_named(inner.len(), "reStructuredText target storage")?;
                            label = Some(Spanned::new(inner.to_owned(), from..from + inner.len()));
                        }
                    }
                }
                let raw = self.raw(block)?;
                self.syntax(raw.span.clone().unwrap_or(0..0), "explicit-markup")?;
                push(
                    &mut self.budget,
                    blocks,
                    Block::Target { label, raw },
                    BLOCK_STORAGE,
                )?;
            }
            Explicit::Directive {
                name,
                start: name_column,
                after,
            } => {
                self.budget
                    .charge_named(2 * name.len(), "reStructuredText directive storage")?;
                let written = Spanned::new(
                    name.to_owned(),
                    self.offset(region[start], name_column)
                        ..self.offset(region[start], name_column + name.len()),
                );
                self.syntax(
                    self.offset(region[start], 0)
                        ..self.offset(region[start], after.min(line.len())),
                    "directive-marker",
                )?;
                let lower = name.to_ascii_lowercase();
                let class = (self.classify)(&lower);
                drop(lower);
                self.budget.release(name.len());
                match class {
                    // An include is carried as written and not expanded: the bytes read are the bytes given (`rst::is_include`).
                    Class::Include | Class::Opaque => {
                        self.ambiguous(&block[1..])?;
                        let raw = self.raw(block)?;
                        push(
                            &mut self.budget,
                            blocks,
                            Block::Opaque {
                                construct: "directive",
                                name: Some(written),
                                raw,
                            },
                            BLOCK_STORAGE,
                        )?;
                    }
                    Class::Need => {
                        if place == Place::Inner {
                            return Err(self.refuse(
                                region[start],
                                "a need directive inside a block that has no place in the outline",
                            ));
                        }
                        let need =
                            self.need(region, start, end, after.min(line.len()), written, depth)?;
                        self.budget.charge_named(
                            size_of::<NeedSource>(),
                            "reStructuredText need storage",
                        )?;
                        push(
                            &mut self.budget,
                            blocks,
                            Block::Need(Box::new(need)),
                            BLOCK_STORAGE,
                        )?;
                    }
                    Class::Known {
                        arguments,
                        options,
                        content,
                    } => {
                        let node = self.known_directive(
                            block,
                            after.min(line.len()),
                            written,
                            (arguments, options, content),
                            depth,
                        )?;
                        push(&mut self.budget, blocks, Block::Text(node), BLOCK_STORAGE)?;
                    }
                }
            }
        }
        // Explicit markup blocks may follow each other directly; anything else needs a blank line first.
        if next < region.len()
            && !self.blank(region[next - 1])
            && !explicit_start(self.text(region[next]))
        {
            return Err(self.refuse(region[next], "explicit markup ends without a blank line"));
        }
        Ok(next)
    }
    /// The lines of a directive as `Body.parse_directive_block` sees them: the argument block up to the first blank line, and the content after it.
    fn directive_block(
        &mut self,
        region: &[At],
        start: usize,
        end: usize,
        after: usize,
    ) -> Result<(Vec<At>, Vec<At>)> {
        let mut lines = self.shifted(region, start..end, after)?;
        if self.blank(lines[0]) {
            lines.remove(0);
        }
        let split = lines
            .iter()
            .position(|at| self.blank(*at))
            .unwrap_or(lines.len());
        let (_, tail) = lines.split_at((split + 1).min(lines.len()));
        let begin = tail
            .iter()
            .position(|&at| !self.blank(at))
            .unwrap_or(tail.len());
        let (_, content) = tail.split_at(begin);
        self.budget
            .charge_named(size_of_val(content), "reStructuredText directive storage")?;
        let content = content.to_vec();
        lines.truncate(split);
        Ok((lines, content))
    }
    fn need(
        &mut self,
        region: &[At],
        start: usize,
        end: usize,
        after: usize,
        directive: Spanned<String>,
        depth: u64,
    ) -> Result<NeedSource> {
        let option = |message: String, offset: usize| {
            Error::invalid("sphinx_needs_option", message).at(offset)
        };
        let (head, content) = self.directive_block(region, start, end, after)?;
        let first = head
            .iter()
            .position(|at| field_marker(self.text(*at)).is_some())
            .unwrap_or(head.len());
        // The argument: Docutils keeps the line breaks of an argument that may hold white space (`parse_directive_arguments`).
        let title = (first > 0).then(|| self.raw(&head[..first])).transpose()?;
        let mut options: Vec<(Spanned<String>, Spanned<String>)> = Vec::new();
        // The option names given so far, in ASCII lower case: a name given twice in another case is the same option.
        let mut given = std::collections::BTreeSet::new();
        let mut index_storage = 0;
        let mut at = first;
        while let Some(&line_at) = head.get(at) {
            let line = self.text(line_at);
            // `parse_extension_options`: the option block is one field list.
            let Some((colon, column)) = field_marker(line) else {
                return Err(option(
                    "the option block of a need directive is not a field list".to_owned(),
                    self.offset(line_at, 0),
                ));
            };
            let name = &line[1..colon];
            if name.contains(['\\', ' ']) {
                return Err(option(
                    format!("the option name {name:?} holds a backslash or more than one word"),
                    self.offset(line_at, 1),
                ));
            }
            // A tree's allocated nodes are bounded by the number of keys, including its initial node.
            self.budget
                .charge_named(name.len() + 512, "reStructuredText option index")?;
            index_storage += name.len() + 512;
            if !given.insert(name.to_ascii_lowercase()) {
                return Err(option(
                    format!("the option {name} is given twice"),
                    self.offset(line_at, 1),
                ));
            }
            let mut next = at + 1;
            while next < head.len() && self.text(head[next]).starts_with(' ') {
                next += 1;
            }
            // `ExtensionOptions.parse_field_body`: the value is the field body's lines as written, joined by a line feed.
            let mut lines = self.shifted(&head, at..next, column)?;
            lines.retain(|at| !self.blank(*at));
            let value = if lines.is_empty() {
                let offset = self.end(line_at);
                Spanned::new(String::new(), offset..offset)
            } else {
                self.raw(&lines)?
            };
            drop_vec(&mut self.budget, lines);
            self.syntax(
                self.offset(line_at, 0)..self.offset(line_at, colon + 1),
                "option-marker",
            )?;
            self.budget
                .charge_named(name.len(), "reStructuredText option storage")?;
            let span = self.offset(line_at, 1)..self.offset(line_at, colon);
            push(
                &mut self.budget,
                &mut options,
                (Spanned::new(name.to_owned(), span), value),
                "reStructuredText option storage",
            )?;
            at = next;
        }
        drop(given);
        self.budget.release(index_storage);
        drop_vec(&mut self.budget, head);
        let blocks = self.body(&content, Place::Need, depth + 1)?;
        drop_vec(&mut self.budget, content);
        Ok(NeedSource {
            directive,
            title,
            options,
            content: blocks,
            span: self.span(&region[start..end]),
        })
    }
    fn known_directive(
        &mut self,
        region: &[At],
        after: usize,
        name: Spanned<String>,
        (arguments, options, model): (bool, bool, ContentModel),
        depth: u64,
    ) -> Result<TextNode> {
        let (mut head, mut content) = if arguments || options {
            self.directive_block(region, 0, region.len(), after)?
        } else {
            // No argument and no option: the whole block is content.
            let mut lines = self.shifted(region, 0..region.len(), after)?;
            while lines.first().is_some_and(|at| self.blank(*at)) {
                lines.remove(0);
            }
            (Vec::new(), lines)
        };
        let first = if options {
            head.iter()
                .position(|at| field_marker(self.text(*at)).is_some())
                .unwrap_or(head.len())
        } else {
            head.len()
        };
        if options {
            for at in &head[first..] {
                let line = self.text(*at);
                if !line.starts_with(' ') && field_marker(line).is_none() {
                    return Err(
                        self.refuse(*at, "the option block of a directive is not a field list")
                    );
                }
            }
        }
        if !arguments && first > 0 {
            // Lines before the options of a directive without arguments are its first content lines.
            let capacity = first + content.len() + usize::from(!content.is_empty());
            self.budget
                .charge_named(capacity * size_of::<At>(), REGION_STORAGE)?;
            let mut lines = Vec::with_capacity(capacity);
            lines.extend(head.iter().take(first).copied());
            if !content.is_empty() {
                lines.push(At {
                    line: head[first - 1].line,
                    column: self.lines[head[first - 1].line as usize].text.len() as u32,
                });
            }
            lines.append(&mut content);
            drop_vec(&mut self.budget, content);
            content = lines;
            head.drain(..first);
        }
        self.ambiguous(&head)?;
        // `epigraph`, `highlights` and `pull-quote` are block quotes (`BlockQuote.run`): their content may end in an attribution.
        let quoted = ["epigraph", "highlights", "pull-quote"]
            .iter()
            .any(|kind| name.value.eq_ignore_ascii_case(kind));
        let arguments = if head.is_empty() {
            None
        } else {
            Some(Spanned::derived(self.raw(&head)?.value))
        };
        drop_vec(&mut self.budget, head);
        let span = self.span(region);
        let children = self.directive_content(&content, model, quoted, span.start, depth)?;
        drop_vec(&mut self.budget, content);
        self.element(
            "directive",
            [
                ("name", Some(Spanned::derived(name.value))),
                ("arguments", arguments),
            ],
            children,
            span,
        )
    }
    fn directive_content(
        &mut self,
        content: &[At],
        model: ContentModel,
        quoted: bool,
        offset: usize,
        depth: u64,
    ) -> Result<Text> {
        match model {
            ContentModel::Body if quoted => {
                let mut blocks = Vec::new();
                self.quote(content, &mut blocks, depth + 1)?;
                let children = match blocks.as_mut_slice() {
                    [] => Vec::new(),
                    [Block::Text(TextNode::Element { tag, children, .. })] => {
                        drop_string(&mut self.budget, std::mem::take(&mut tag.value));
                        std::mem::take(children)
                    }
                    // Docutils makes one block quote for each attribution; the directive holds one.
                    _ => {
                        return Err(unsupported(
                            "a block quote directive with more than one attribution",
                            offset,
                        ));
                    }
                };
                drop_vec(&mut self.budget, blocks);
                Ok(children)
            }
            ContentModel::Body => self.body_nodes(content, depth + 1),
            ContentModel::Literal => {
                if content.is_empty() {
                    Ok(Vec::new())
                } else {
                    self.budget
                        .charge_named(size_of::<TextNode>(), NODE_STORAGE)?;
                    Ok(vec![TextNode::Run(self.raw(content)?)])
                }
            }
            ContentModel::None => {
                if let Some(at) = content.first() {
                    return Err(self.refuse(*at, "content in a directive that takes none"));
                }
                Ok(Vec::new())
            }
        }
    }
    /// A line of text: a title, a transition, a definition list or a paragraph (`states.py`, `Body.line`, `Line`, `Text`).
    fn text_block(
        &mut self,
        region: &[At],
        start: usize,
        place: Place,
        blocks: &mut Vec<Block>,
        depth: u64,
    ) -> Result<usize> {
        let &first = region
            .get(start)
            .ok_or_else(|| Error::missing("reStructuredText block start"))?;
        let line = self.text(first);
        let following = region.get(start + 1).copied().filter(|at| !self.blank(*at));
        let short = |title: &str, length: usize| -> Option<bool> {
            let (least, most) = width(title);
            if length >= most {
                Some(false)
            } else if length < least {
                Some(true)
            } else {
                None
            }
        };
        let uncertain = |reader: &Self, at: At| {
            reader.refuse(at, "a title with characters outside Latin, Greek and Cyrillic: its display width needs Unicode tables; make the adornment twice as long as the title")
        };
        if let Some(mark) = adornment(line) {
            let length = line.len();
            if matches!(place, Place::Inner | Place::Need) {
                // `Body.line` where no title may stand: `::` and a short line are text, anything else is an error.
                if line != "::" && length >= 4 {
                    return Err(
                        self.refuse(first, "a section title or transition where none may stand")
                    );
                }
            } else {
                match following {
                    None if length >= 4 => {
                        let span = self.line_span(first);
                        self.syntax(span.clone(), "transition")?;
                        push(
                            &mut self.budget,
                            blocks,
                            Block::Transition(span),
                            BLOCK_STORAGE,
                        )?;
                        return Ok(start + 1);
                    }
                    None => {}
                    Some(next)
                        if !self.text(next).starts_with(' ')
                            && adornment(self.text(next)).is_some() =>
                    {
                        if length >= 4 {
                            return Err(
                                self.refuse(first, "an invalid section title or transition marker")
                            );
                        }
                    }
                    Some(next) => {
                        // An overlined title: the same line again below the title.
                        let title = self.text(next).trim_start_matches(' ');
                        let underline = region
                            .get(start + 2)
                            .copied()
                            .filter(|under| self.text(*under) == line);
                        let fits = short(title, length);
                        if let Some(under) = underline.filter(|_| fits == Some(false)) {
                            let indent = indent_of(self.text(next));
                            self.budget.charge_named(title.len(), BLOCK_STORAGE)?;
                            let text = Spanned::new(
                                title.to_owned(),
                                self.offset(next, indent)..self.end(next),
                            );
                            self.syntax(self.line_span(first), "adornment")?;
                            self.syntax(self.line_span(under), "adornment")?;
                            let span = self.offset(first, 0)..self.end(under);
                            push(
                                &mut self.budget,
                                blocks,
                                Block::Title {
                                    text,
                                    style: (mark, true),
                                    span,
                                },
                                BLOCK_STORAGE,
                            )?;
                            return Ok(start + 3);
                        }
                        if length >= 4 {
                            return Err(if underline.is_some() && fits.is_none() {
                                uncertain(self, next)
                            } else {
                                self.refuse(first, "a section title overline without its matching underline, or shorter than the title")
                            });
                        }
                    }
                }
            }
        }
        if let Some(next) = following {
            if self.text(next).starts_with(' ') {
                return self.definition_list(region, start, blocks, depth);
            }
            if let Some(mark) = adornment(self.text(next)) {
                // `Text.underline`: the line above is a title unless the underline is both too short for it and shorter than four.
                let length = self.text(next).len();
                match short(line, length) {
                    Some(true) if length < 4 => {}
                    Some(true) => {
                        return Err(self.refuse(next, "a title underline shorter than its title"));
                    }
                    None => return Err(uncertain(self, first)),
                    Some(false) => {
                        if place != Place::Top {
                            return Err(self.refuse(first, "a section title where none may stand"));
                        }
                        self.syntax(self.line_span(next), "adornment")?;
                        self.budget.charge_named(line.len(), BLOCK_STORAGE)?;
                        let text = Spanned::new(line.to_owned(), self.line_span(first));
                        let span = self.offset(first, 0)..self.end(next);
                        push(
                            &mut self.budget,
                            blocks,
                            Block::Title {
                                text,
                                style: (mark, false),
                                span,
                            },
                            BLOCK_STORAGE,
                        )?;
                        return Ok(start + 2);
                    }
                }
            }
        }
        let end = (start..region.len())
            .find(|index| self.blank(region[*index]))
            .unwrap_or(region.len());
        if let Some(at) = region[start..end]
            .iter()
            .find(|at| self.text(**at).starts_with(' '))
        {
            return Err(self.refuse(*at, "unexpected indentation inside a paragraph"));
        }
        let (text, offsets) = self.joined(region.get(start..end).unwrap_or_default())?;
        // `Text.paragraph`: `::` at the end, not escaped, announces a literal block.
        if !(text.ends_with("::")
            && text[..text.len() - 2]
                .bytes()
                .rev()
                .take_while(|byte| *byte == b'\\')
                .count()
                % 2
                == 0)
        {
            let paragraph = self.paragraph(&text, &offsets)?;
            self.drop_joined(text, offsets);
            push(&mut self.budget, blocks, paragraph, BLOCK_STORAGE)?;
            return Ok(end);
        }
        let kept = if text.len() == 2 {
            0
        } else if matches!(text.as_bytes()[text.len() - 3], b' ' | b'\n') {
            text[..text.len() - 3].trim_end_matches([' ', '\n']).len()
        } else {
            text.len() - 1
        };
        if kept > 0 {
            let (prefix, _) = text.split_at(kept);
            let (prefix_offsets, _) = offsets.split_at(kept + 1);
            let paragraph = self.paragraph(prefix, prefix_offsets)?;
            push(&mut self.budget, blocks, paragraph, BLOCK_STORAGE)?;
        }
        let [.., mark, last, _] = offsets.as_slice() else {
            return Err(Error::missing("literal marker offset"));
        };
        let span = *mark..*last + 1;
        self.drop_joined(text, offsets);
        self.syntax(span, "literal-marker")?;
        let mut at = end;
        while at < region.len() && self.blank(region[at]) {
            at += 1;
        }
        let Some(first) = region.get(at).copied() else {
            return Err(self.refuse(
                region[end - 1],
                "a literal block is announced and none follows",
            ));
        };
        if self.text(first).starts_with(' ') {
            let next = self.indented_end(region, at);
            let lines = self.dedent(&region[at..at + self.trimmed(&region[at..next])])?;
            let raw = self.raw(&lines)?;
            drop_vec(&mut self.budget, lines);
            self.finished(region, next, "a literal block")?;
            self.literal_block(blocks, raw)?;
            return Ok(next);
        }
        // A quoted literal block: every line starts with the same punctuation character ("Quoted Literal Blocks").
        let quote = self
            .text(first)
            .chars()
            .next()
            .filter(char::is_ascii_punctuation)
            .ok_or_else(|| self.refuse(first, "a literal block is announced and none follows"))?;
        let next = (at..region.len())
            .find(|index| self.blank(region[*index]))
            .unwrap_or(region.len());
        if let Some(bad) = region[at..next]
            .iter()
            .find(|line| !self.text(**line).starts_with(quote))
        {
            return Err(self.refuse(*bad, "inconsistent literal block quoting"));
        }
        let raw = self.raw(&region[at..next])?;
        self.literal_block(blocks, raw)?;
        Ok(next)
    }
    fn literal_block(&mut self, blocks: &mut Vec<Block>, raw: Spanned<String>) -> Result<()> {
        let span = raw.span.clone().unwrap_or(0..0);
        self.budget
            .charge_named(size_of::<TextNode>(), NODE_STORAGE)?;
        let node = element(&mut self.budget, "pre", [], vec![TextNode::Run(raw)], span)?;
        push(&mut self.budget, blocks, Block::Text(node), BLOCK_STORAGE)
    }
    fn definition_list(
        &mut self,
        region: &[At],
        start: usize,
        blocks: &mut Vec<Block>,
        depth: u64,
    ) -> Result<usize> {
        let (mut children, mut at) = (Vec::new(), start);
        while let Some(&term) = region.get(at) {
            let next = self.indented_end(region, at + 1);
            self.definition_terms(std::slice::from_ref(&term), &mut children)?;
            let lines =
                self.dedent(&region[at + 1..at + 1 + self.trimmed(&region[at + 1..next])])?;
            let definition = self.body_nodes(&lines, depth + 1)?;
            let span = self.span(&lines);
            drop_vec(&mut self.budget, lines);
            let node = element(&mut self.budget, "dd", [], definition, span)?;
            push(&mut self.budget, &mut children, node, LIST_STORAGE)?;
            at = next;
            // `DefinitionList.text`: the next item is a line of plain text with an indented line right below.
            let plain = |line: &str| {
                bullet(line).is_none()
                    && enumerator(line).is_none()
                    && field_marker(line).is_none()
                    && !option_marker(line)
                    && adornment(line).is_none()
                    && !(line == ".."
                        || line.starts_with(".. ")
                        || line == "__"
                        || line.starts_with("__ ")
                        || line == "|"
                        || line.starts_with("| ")
                        || line == ">>>"
                        || line.starts_with(">>> ")
                        || line.starts_with("+-"))
            };
            if at + 1 >= region.len()
                || !plain(self.text(region[at]))
                || !self.text(region[at + 1]).starts_with(' ')
            {
                break;
            }
            self.unit()?;
        }
        self.finished(region, at, "a definition list")?;
        let list = self.element(
            "dl",
            [],
            children,
            self.offset(region[start], 0)..self.end(region[self.trimmed(&region[..at]) - 1]),
        )?;
        push(&mut self.budget, blocks, Block::Text(list), BLOCK_STORAGE)?;
        Ok(at)
    }
    /// Split the term and its classifiers at ` : ` in the decoded text runs only.
    fn definition_terms(&mut self, line: &[At], children: &mut Text) -> Result<()> {
        let (text, offsets) = self.joined(line)?;
        let inline = inline::parse(&text, &offsets, &mut self.budget)?;
        self.drop_joined(text, offsets);
        let span = self.span(line);
        if !inline
            .iter()
            .any(|node| matches!(node, TextNode::Run(run) if run.value.contains(" : ")))
        {
            let term = element(&mut self.budget, "dt", [], inline, span)?;
            return push(&mut self.budget, children, term, LIST_STORAGE);
        }
        let inline_storage = inline.capacity() * size_of::<TextNode>();
        let mut tag = "dt";
        let mut current = Vec::new();
        for node in inline {
            let TextNode::Run(run) = node else {
                push(&mut self.budget, &mut current, node, LIST_STORAGE)?;
                continue;
            };
            let Some(mut found) = run.value.find(" : ") else {
                push(
                    &mut self.budget,
                    &mut current,
                    TextNode::Run(run),
                    LIST_STORAGE,
                )?;
                continue;
            };
            let mut rest = run.value.as_str();
            loop {
                self.definition_run(
                    &mut current,
                    rest[..found].trim_end_matches(' '),
                    run.span.as_ref(),
                )?;
                let node = element(
                    &mut self.budget,
                    tag,
                    [],
                    std::mem::take(&mut current),
                    span.clone(),
                )?;
                push(&mut self.budget, children, node, LIST_STORAGE)?;
                tag = "classifier";
                rest = rest[found + 3..].trim_start_matches(' ');
                let Some(next) = rest.find(" : ") else {
                    break;
                };
                found = next;
            }
            self.definition_run(&mut current, rest, run.span.as_ref())?;
            let bytes = run.value.capacity();
            drop(run);
            self.budget.release(bytes);
        }
        self.budget.release(inline_storage);
        let node = element(&mut self.budget, tag, [], current, span)?;
        push(&mut self.budget, children, node, LIST_STORAGE)
    }
    fn definition_run(
        &mut self,
        out: &mut Text,
        text: &str,
        span: Option<&Range<usize>>,
    ) -> Result<()> {
        if !text.is_empty() {
            self.budget.charge_named(text.len(), LIST_STORAGE)?;
            push(
                &mut self.budget,
                out,
                TextNode::Run(Spanned {
                    value: text.to_owned(),
                    span: span.cloned(),
                }),
                LIST_STORAGE,
            )?;
        }
        Ok(())
    }
}
