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
use super::inline::{self, element};
use super::lines::{Line, unsupported};
use crate::needs_config::ContentModel;
use crate::requirements::view::{Spanned, TextNode};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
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
pub(crate) struct Reader<'a> {
    pub lines: &'a [Line],
    pub classify: &'a dyn Fn(&str) -> Class,
    /// Lower-case need type names: a line that reads as one of their directives inside an opaque unit is ambiguous.
    pub need_types: &'a [String],
    pub limits: &'a Limits,
    pub cancel: &'a dyn Cancellation,
    pub units: u64,
    /// Syntax units: a span and its kind.
    pub syntax: Vec<(Range<usize>, &'static str)>,
}
fn indent_of(text: &str) -> usize {
    text.len() - text.trim_start_matches(' ').len()
}
/// `[-+*•‣⁃]( +|$)`: the column where the item's text starts.
fn bullet(text: &str) -> Option<usize> {
    let first = text
        .chars()
        .next()
        .filter(|c| matches!(c, '-' | '+' | '*' | '\u{2022}' | '\u{2023}' | '\u{2043}'))?;
    let rest = &text[first.len_utf8()..];
    (rest.is_empty() || rest.starts_with(' ')).then(|| first.len_utf8() + indent_of(rest))
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    Period,
    Paren,
    Parens,
}
struct Enumerator<'t> {
    text: &'t str,
    format: Format,
    end: usize,
}
/// `(\(ENUM\)|ENUM\)|ENUM\.)( +|$)` with `ENUM` arabic, one letter, roman or `#`.
fn enumerator(text: &str) -> Option<Enumerator<'_>> {
    let open = usize::from(text.starts_with('('));
    let length = text[open..]
        .bytes()
        .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'#')
        .count();
    let label = &text[open..open + length];
    let valid = label == "#"
        || !label.is_empty()
            && (label.bytes().all(|byte| byte.is_ascii_digit())
                || label.len() == 1 && label.as_bytes()[0].is_ascii_alphabetic()
                || label.bytes().all(|byte| b"ivxlcdm".contains(&byte))
                || label.bytes().all(|byte| b"IVXLCDM".contains(&byte)));
    let format = match (open, text.as_bytes().get(open + length)) {
        (1, Some(b')')) => Format::Parens,
        (0, Some(b')')) => Format::Paren,
        (0, Some(b'.')) => Format::Period,
        _ => return None,
    };
    let rest = &text[open + length + 1..];
    (valid && (rest.is_empty() || rest.starts_with(' '))).then(|| Enumerator {
        text: label,
        format,
        end: open + length + 1 + indent_of(rest),
    })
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
            Self::LowerRoman | Self::UpperRoman => roman(&text.to_ascii_uppercase()),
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
    let (mut at, mut value) = (0usize, 0u64);
    let take = |unit: u8, most: u64, at: &mut usize| -> u64 {
        let mut count = 0;
        while count < most && bytes.get(*at) == Some(&unit) {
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
        if bytes.get(at) == Some(&one) && bytes.get(at + 1) == Some(&ten) {
            value += 9 * worth;
            at += 2;
            continue;
        }
        if bytes.get(at) == Some(&one) && bytes.get(at + 1) == Some(&five) {
            value += 4 * worth;
            at += 2;
            continue;
        }
        if bytes.get(at) == Some(&five) {
            value += 5 * worth;
            at += 1;
        }
        value += worth * take(one, 3, &mut at);
    }
    (at == bytes.len() && value > 0).then_some(value)
}
fn enumerated(ordinal: &str, format: Format) -> String {
    match format {
        Format::Period => format!("{ordinal}. "),
        Format::Paren => format!("{ordinal}) "),
        Format::Parens => format!("({ordinal}) "),
    }
}
/// `` :(?![: ])([^:\\]|\\.|:(?!([ `]|$)))*(?<! ):( +|$) ``: the index of the closing colon and the column after the marker.
pub(crate) fn field_marker(text: &str) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    if bytes.first() != Some(&b':') || matches!(bytes.get(1), None | Some(b':' | b' ')) {
        return None;
    }
    let mut at = 1;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => {
                if at + 1 >= bytes.len() {
                    return None;
                }
                at += 1 + text[at + 1..].chars().next().map_or(1, char::len_utf8);
            }
            b':' => match bytes.get(at + 1) {
                None | Some(b' ') => {
                    return (bytes[at - 1] != b' ')
                        .then(|| (at, at + 1 + indent_of(&text[at + 1..])));
                }
                Some(b'`') => return None,
                Some(_) => at += 1,
            },
            _ => at += 1,
        }
    }
    None
}
/// `OPTION(, OPTION)*(  +| ?$)`: an option list item's marker.
fn option_marker(text: &str) -> bool {
    fn argument(bytes: &[u8], at: usize) -> Option<usize> {
        match bytes.get(at) {
            Some(byte) if byte.is_ascii_alphabetic() => Some(
                at + bytes[at..]
                    .iter()
                    .take_while(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
                    .count(),
            ),
            Some(b'<') => {
                let close = at
                    + 1
                    + bytes[at + 1..]
                        .iter()
                        .position(|byte| matches!(byte, b'<' | b'>'))?;
                (bytes[close] == b'>' && close > at + 1).then_some(close + 1)
            }
            _ => None,
        }
    }
    // The ends of one option from `at`: with its argument first, then without.
    fn option(bytes: &[u8], at: usize) -> Vec<usize> {
        let mut ends = Vec::new();
        let (name, separators): (usize, &[u8]) = match bytes.get(at) {
            Some(b'-') if bytes.get(at + 1) == Some(&b'-') => (at + 2, b" ="),
            Some(b'/') => (at + 1, b" ="),
            Some(b'-' | b'+') => {
                if !bytes.get(at + 1).is_some_and(u8::is_ascii_alphanumeric) {
                    return ends;
                }
                let end = at + 2;
                ends.extend(argument(
                    bytes,
                    end + usize::from(bytes.get(end) == Some(&b' ')),
                ));
                if bytes.get(end) != Some(&b' ') { /* `( ?optarg)?` without the space is the same attempt */
                } else {
                    ends.extend(argument(bytes, end));
                }
                ends.push(end);
                return ends;
            }
            _ => return ends,
        };
        if !bytes.get(name).is_some_and(u8::is_ascii_alphanumeric) {
            return ends;
        }
        let end = name
            + bytes[name..]
                .iter()
                .take_while(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
                .count();
        if bytes.get(end).is_some_and(|byte| separators.contains(byte)) {
            ends.extend(argument(bytes, end + 1));
        }
        ends.push(end);
        ends
    }
    fn rest(bytes: &[u8], at: usize, depth: usize) -> bool {
        if depth > 16 {
            return false;
        }
        option(bytes, at).into_iter().any(|end| {
            let tail = &bytes[end..];
            tail.is_empty()
                || tail == b" "
                || tail.starts_with(b"  ")
                || tail.starts_with(b", ") && rest(bytes, end + 2, depth + 1)
        })
    }
    rest(text.as_bytes(), 0, 0)
}
/// `(nonalphanum7bit)\1* *$`: a line of one repeated ASCII punctuation character.
fn adornment(text: &str) -> Option<char> {
    let first = text.chars().next().filter(char::is_ascii_punctuation)?;
    text.chars().all(|c| c == first).then_some(first)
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
/// Whether a line that starts a block is read as something other than a paragraph: the writer escapes its first character.
pub(crate) fn starts_construct(line: &str) -> bool {
    line.starts_with(' ')
        || bullet(line).is_some()
        || enumerator(line).is_some()
        || field_marker(line).is_some()
        || option_marker(line)
        || adornment(line).is_some()
        || line == ".."
        || line.starts_with(".. ")
        || line == "__"
        || line.starts_with("__ ")
        || line == "|"
        || line.starts_with("| ")
        || line == ">>>"
        || line.starts_with(">>> ")
        || line.starts_with("+-") && line.bytes().all(|byte| matches!(byte, b'+' | b'-'))
        || line.starts_with('=') && line.bytes().all(|byte| matches!(byte, b'=' | b' '))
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
    fn refuse(&self, at: At, message: impl Into<String>) -> Error {
        unsupported(message, self.offset(at, 0))
    }
    fn unit(&mut self) -> Result<()> {
        crate::source::check_cancel(self.cancel)?;
        self.units += 1;
        if self.units > self.limits.units {
            return Err(Error::limit("reStructuredText unit population"));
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
    fn dedent(&self, region: &[At]) -> Vec<At> {
        let least = region
            .iter()
            .filter(|at| !self.blank(**at))
            .map(|at| indent_of(self.text(*at)))
            .min()
            .unwrap_or(0);
        region
            .iter()
            .map(|at| At {
                line: at.line,
                column: at.column + least as u32,
            })
            .collect()
    }
    /// A block whose first line starts at a known column and whose other lines share their least indentation
    /// (`get_first_known_indented`): the block without trailing blank lines, and the index after it.
    fn first_known(&self, region: &[At], at: usize, first: usize) -> (Vec<At>, usize) {
        let next = self.indented_end(region, at + 1);
        let mut block = vec![At {
            line: region[at].line,
            column: region[at].column + first as u32,
        }];
        block.extend(self.dedent(&region[at + 1..next]));
        block.truncate(self.trimmed(&block).max(1));
        (block, next)
    }
    /// A block whose every line is indented by a known amount (`get_known_indented`).
    fn known(&self, region: &[At], at: usize, indent: usize) -> (Vec<At>, usize) {
        let mut next = at + 1;
        while next < region.len()
            && (self.blank(region[next]) || indent_of(self.text(region[next])) >= indent)
        {
            next += 1;
        }
        let mut block: Vec<At> = region[at..next]
            .iter()
            .map(|line| At {
                line: line.line,
                column: line.column + indent as u32,
            })
            .collect();
        block.truncate(self.trimmed(&block).max(1));
        (block, next)
    }
    /// A block must end at a blank line or at the end; Docutils warns and reads on by recovery.
    fn finished(&self, region: &[At], next: usize, what: &str) -> Result<()> {
        if next < region.len() && !self.blank(region[next - 1]) {
            return Err(self.refuse(region[next], format!("{what} ends without a blank line")));
        }
        Ok(())
    }
    fn joined(&self, lines: &[At]) -> (String, Vec<usize>) {
        let (mut text, mut offsets) = (String::new(), Vec::new());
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
        (text, offsets)
    }
    fn raw(&self, region: &[At]) -> Spanned<String> {
        let text = region
            .iter()
            .map(|at| self.text(*at))
            .collect::<Vec<_>>()
            .join("\n");
        Spanned::new(text, self.span(region))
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
                    .any(|kind| kind.eq_ignore_ascii_case(&rest[..end]))
            {
                return Err(Error::invalid("rst_directive_ambiguous", format!("a carried unit holds a line that reads as the need directive {}: declare the enclosing directive in [regen.rst.directives] as body or literal", &rest[..end])).at(self.offset(*at, 0)));
            }
        }
        Ok(())
    }
    fn nodes(&self, blocks: Vec<Block>) -> Result<Vec<TextNode>> {
        nodes(blocks)
    }
}
/// Blocks as text nodes, where every block is text: inside a list item, a quote, a directive body or the content of a need.
pub(crate) fn nodes(blocks: Vec<Block>) -> Result<Vec<TextNode>> {
    blocks
        .into_iter()
        .map(|block| {
            Ok(match block {
                Block::Text(node) => node,
                Block::Transition(span) => element("hr", Vec::new(), Vec::new(), span),
                Block::Target { raw, .. } => {
                    let span = raw.span.clone().unwrap_or(0..0);
                    element(
                        "hyperlink-target",
                        vec![("raw", raw.value)],
                        Vec::new(),
                        span,
                    )
                }
                Block::Opaque {
                    construct,
                    name,
                    raw,
                } => {
                    let span = raw.span.clone().unwrap_or(0..0);
                    let mut attributes: Vec<(&str, String)> =
                        name.into_iter().map(|name| ("name", name.value)).collect();
                    attributes.push(("raw", raw.value));
                    // The unit as written stands where it is in the artifact: its value has the unit's span.
                    let mut node = element(construct, attributes, Vec::new(), span);
                    if let TextNode::Element { attributes, .. } = &mut node
                        && let Some((_, value)) =
                            attributes.iter_mut().find(|(name, _)| name.value == "raw")
                    {
                        value.span = raw.span;
                    }
                    node
                }
                Block::Title { span, .. } => {
                    return Err(unsupported(
                        "a section title where none may stand",
                        span.start,
                    ));
                }
                Block::Need(need) => {
                    return Err(unsupported(
                        "a need directive inside a block that has no place in the outline",
                        need.span.start,
                    ));
                }
            })
        })
        .collect()
}
impl<'a> Reader<'a> {
    fn paragraph(&self, text: &str, offsets: &[usize]) -> Result<Block> {
        let span = offsets[0]..offsets[text.len() - 1] + 1;
        Ok(Block::Text(element(
            "p",
            Vec::new(),
            inline::parse(text, &offsets[..=text.len()])?,
            span,
        )))
    }
    /// Read the body elements of a region.
    pub(crate) fn body(&mut self, region: &[At], place: Place, depth: u64) -> Result<Vec<Block>> {
        if depth > self.limits.depth {
            return Err(Error::limit("reStructuredText nesting depth"));
        }
        let mut blocks = Vec::new();
        let mut at = 0;
        while at < region.len() {
            if self.blank(region[at]) {
                at += 1;
                continue;
            }
            self.unit()?;
            let text = self.text(region[at]);
            at = if text.starts_with(' ') {
                let next = self.indented_end(region, at);
                self.quote(&region[at..next], &mut blocks, depth)?;
                self.finished(region, next, "a block quote")?;
                next
            } else if bullet(text).is_some() {
                self.bullet_list(region, at, &mut blocks, depth)?
            } else if let Some(found) = enumerator(text) {
                match self.enumerated_list(region, at, found, &mut blocks, depth)? {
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
                blocks.push(Block::Opaque {
                    construct: "doctest",
                    name: None,
                    raw: self.raw(&region[at..next]),
                });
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
                let (_, next) = self.first_known(region, at, 2);
                let end = at + self.trimmed(&region[at..next]);
                blocks.push(Block::Target {
                    label: None,
                    raw: self.raw(&region[at..end]),
                });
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
        let indented = self.dedent(region);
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
            let inner = self.body(quoted, Place::Inner, depth + 1)?;
            let mut children = self.nodes(inner)?;
            if let Some((lines, start, indent)) = attribution {
                let lines: Vec<At> = lines
                    .iter()
                    .enumerate()
                    .map(|(index, at)| At {
                        line: at.line,
                        column: at.column + if index == 0 { start } else { indent } as u32,
                    })
                    .collect();
                let (text, offsets) = self.joined(&lines);
                children.push(element(
                    "attribution",
                    Vec::new(),
                    inline::parse(&text, &offsets)?,
                    self.span(&lines),
                ));
            }
            let end = rest.len() - remaining.len();
            blocks.push(Block::Text(element(
                "blockquote",
                Vec::new(),
                children,
                self.span(&rest[..end]),
            )));
            rest = remaining;
            while rest.first().is_some_and(|at| self.blank(*at)) {
                rest = &rest[1..];
            }
        }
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
            self.known(region, at, column)
        } else {
            self.first_known(region, at, column)
        };
        self.syntax.push((
            self.offset(region[at], 0)
                ..self.offset(region[at], column.min(self.text(region[at]).len())),
            "list-marker",
        ));
        let inner = self.body(&block, Place::Inner, depth + 1)?;
        let children = self.nodes(inner)?;
        Ok((
            element(
                "li",
                Vec::new(),
                children,
                self.offset(region[at], 0)..self.end(block[block.len() - 1]),
            ),
            next,
        ))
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
            items.push(item);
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
        blocks.push(Block::Text(element(
            "ul",
            Vec::new(),
            items,
            self.offset(region[start], 0)..self.end(region[self.trimmed(&region[..at]) - 1]),
        )));
        Ok(at)
    }
    /// `Body.is_enumerated_list_item`: the line after is blank, indented, or carries the next enumerator or `#`; where the
    /// sequence has no next enumerator, only a blank or indented line follows.
    fn follows(&self, region: &[At], at: usize, next: Option<&str>, format: Format) -> bool {
        let Some(line) = region.get(at + 1).map(|at| self.text(*at)) else {
            return true;
        };
        line.is_empty()
            || line.starts_with(' ')
            || next.is_some_and(|next| {
                line.starts_with(&enumerated(next, format))
                    || line.starts_with(&enumerated("#", format))
            })
    }
    fn enumerated_list(
        &mut self,
        region: &[At],
        start: usize,
        first: Enumerator<'_>,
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
        if !self.follows(
            region,
            start,
            sequence.spell(ordinal + 1).as_deref(),
            first.format,
        ) {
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
            items.push(item);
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
            if !self.follows(region, at, next.spell(number + 1).as_deref(), found.format) {
                break;
            }
            auto |= next == Sequence::Auto;
            ordinal = number;
            column = found.end;
            self.unit()?;
        }
        self.finished(region, at, "an enumerated list")?;
        let mut attributes = Vec::new();
        if begin != 1 {
            attributes.push(("start", begin.to_string()));
        }
        if enumtype != Sequence::Arabic {
            attributes.push(("enumtype", enumtype.name().to_owned()));
        }
        match first.format {
            Format::Period => {}
            Format::Paren => attributes.push(("format", "rparen".to_owned())),
            Format::Parens => attributes.push(("format", "parens".to_owned())),
        }
        blocks.push(Block::Text(element(
            "ol",
            attributes,
            items,
            self.offset(region[start], 0)..self.end(region[self.trimmed(&region[..at]) - 1]),
        )));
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
            let (block, next) = self.first_known(region, at, column);
            self.syntax.push((
                self.offset(region[at], 0)..self.offset(region[at], colon + 1),
                "field-marker",
            ));
            let inner = self.body(&block, Place::Inner, depth + 1)?;
            let children = self.nodes(inner)?;
            fields.push(element(
                "field",
                vec![("name", line[1..colon].to_owned())],
                children,
                self.offset(region[at], 0)..self.end(block[block.len() - 1]),
            ));
            at = next;
            if at >= region.len() || field_marker(self.text(region[at])).is_none() {
                break;
            }
            self.unit()?;
        }
        self.finished(region, at, "a field list")?;
        blocks.push(Block::Text(element(
            "fields",
            Vec::new(),
            fields,
            self.offset(region[start], 0)..self.end(region[self.trimmed(&region[..at]) - 1]),
        )));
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
        let raw = self.raw(&region[start..end]);
        self.syntax
            .push((raw.span.clone().unwrap_or(0..0), construct));
        blocks.push(Block::Opaque {
            construct,
            name: None,
            raw,
        });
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
            blocks.push(Block::Opaque {
                construct: "comment",
                name: None,
                raw: self.raw(&region[start..=start]),
            });
            return Ok(start + 1);
        }
        let next = self.indented_end(region, start + 1);
        let end = start + self.trimmed(&region[start..next]);
        let block = &region[start..end];
        let raw = self.raw(block);
        match self.explicit_kind(region[start], rest, column)? {
            Explicit::Comment => {
                self.syntax
                    .push((raw.span.clone().unwrap_or(0..0), "comment"));
                blocks.push(Block::Opaque {
                    construct: "comment",
                    name: None,
                    raw,
                });
            }
            kind @ (Explicit::Footnote | Explicit::Citation | Explicit::Substitution) => {
                self.ambiguous(&block[1..])?;
                self.syntax
                    .push((raw.span.clone().unwrap_or(0..0), "explicit-markup"));
                blocks.push(Block::Opaque {
                    construct: match kind {
                        Explicit::Footnote => "footnote",
                        Explicit::Citation => "citation",
                        _ => "substitution-definition",
                    },
                    name: None,
                    raw,
                });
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
                            label = Some(Spanned::new(inner.to_owned(), from..from + inner.len()));
                        }
                    }
                }
                self.syntax
                    .push((raw.span.clone().unwrap_or(0..0), "explicit-markup"));
                blocks.push(Block::Target { label, raw });
            }
            Explicit::Directive {
                name,
                start: name_column,
                after,
            } => {
                let written = Spanned::new(
                    name.to_owned(),
                    self.offset(region[start], name_column)
                        ..self.offset(region[start], name_column + name.len()),
                );
                self.syntax.push((
                    self.offset(region[start], 0)
                        ..self.offset(region[start], after.min(line.len())),
                    "directive-marker",
                ));
                let lower = name.to_ascii_lowercase();
                match (self.classify)(&lower) {
                    // An include is carried as written and not expanded: the bytes read are the bytes given (`rst::is_include`).
                    Class::Include | Class::Opaque => {
                        self.ambiguous(&block[1..])?;
                        blocks.push(Block::Opaque {
                            construct: "directive",
                            name: Some(written),
                            raw,
                        });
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
                        blocks.push(Block::Need(Box::new(need)));
                    }
                    Class::Known {
                        arguments,
                        options,
                        content,
                    } => {
                        let node = self.known_directive(
                            region,
                            start,
                            end,
                            after.min(line.len()),
                            written,
                            (arguments, options, content),
                            depth,
                        )?;
                        blocks.push(Block::Text(node));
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
        &self,
        region: &[At],
        start: usize,
        end: usize,
        after: usize,
    ) -> (Vec<At>, Vec<At>) {
        let mut lines = vec![At {
            line: region[start].line,
            column: region[start].column + after as u32,
        }];
        lines.extend(self.dedent(&region[start + 1..end]));
        if self.blank(lines[0]) {
            lines.remove(0);
        }
        let split = lines
            .iter()
            .position(|at| self.blank(*at))
            .unwrap_or(lines.len());
        let mut content: Vec<At> = lines[(split + 1).min(lines.len())..].to_vec();
        while content.first().is_some_and(|at| self.blank(*at)) {
            content.remove(0);
        }
        lines.truncate(split);
        (lines, content)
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
        let (head, content) = self.directive_block(region, start, end, after);
        let first = head
            .iter()
            .position(|at| field_marker(self.text(*at)).is_some())
            .unwrap_or(head.len());
        // The argument: Docutils keeps the line breaks of an argument that may hold white space (`parse_directive_arguments`).
        let title = (first > 0).then(|| {
            Spanned::new(
                head[..first]
                    .iter()
                    .map(|at| self.text(*at))
                    .collect::<Vec<_>>()
                    .join("\n"),
                self.span(&head[..first]),
            )
        });
        let mut options: Vec<(Spanned<String>, Spanned<String>)> = Vec::new();
        let mut at = first;
        while at < head.len() {
            let line = self.text(head[at]);
            // `parse_extension_options`: the option block is one field list.
            let Some((colon, column)) = field_marker(line) else {
                return Err(option(
                    "the option block of a need directive is not a field list".to_owned(),
                    self.offset(head[at], 0),
                ));
            };
            let name = &line[1..colon];
            if name.contains(['\\', ' ']) {
                return Err(option(
                    format!("the option name {name:?} holds a backslash or more than one word"),
                    self.offset(head[at], 1),
                ));
            }
            if options
                .iter()
                .any(|(other, _)| other.value.eq_ignore_ascii_case(name))
            {
                return Err(option(
                    format!("the option {name} is given twice"),
                    self.offset(head[at], 1),
                ));
            }
            let mut next = at + 1;
            while next < head.len() && self.text(head[next]).starts_with(' ') {
                next += 1;
            }
            // `ExtensionOptions.parse_field_body`: the value is the field body's lines as written, joined by a line feed.
            let mut lines = vec![At {
                line: head[at].line,
                column: head[at].column + column as u32,
            }];
            lines.extend(self.dedent(&head[at + 1..next]));
            lines.retain(|at| !self.blank(*at));
            let value = match lines.first() {
                Some(_) => Spanned::new(
                    lines
                        .iter()
                        .map(|at| self.text(*at))
                        .collect::<Vec<_>>()
                        .join("\n"),
                    self.span(&lines),
                ),
                None => {
                    let offset = self.end(head[at]);
                    Spanned::new(String::new(), offset..offset)
                }
            };
            self.syntax.push((
                self.offset(head[at], 0)..self.offset(head[at], colon + 1),
                "option-marker",
            ));
            options.push((
                Spanned::new(
                    name.to_owned(),
                    self.offset(head[at], 1)..self.offset(head[at], colon),
                ),
                value,
            ));
            at = next;
        }
        let content = self.body(&content, Place::Need, depth + 1)?;
        Ok(NeedSource {
            directive,
            title,
            options,
            content,
            span: self.span(&region[start..end]),
        })
    }
    #[allow(clippy::too_many_arguments)]
    fn known_directive(
        &mut self,
        region: &[At],
        start: usize,
        end: usize,
        after: usize,
        name: Spanned<String>,
        (arguments, options, model): (bool, bool, ContentModel),
        depth: u64,
    ) -> Result<TextNode> {
        let (mut head, mut content) = if arguments || options {
            self.directive_block(region, start, end, after)
        } else {
            // No argument and no option: the whole block is content.
            let mut lines = vec![At {
                line: region[start].line,
                column: region[start].column + after as u32,
            }];
            lines.extend(self.dedent(&region[start + 1..end]));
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
            let mut lines: Vec<At> = head[..first].to_vec();
            if !content.is_empty() {
                lines.push(At {
                    line: head[first - 1].line,
                    column: self.lines[head[first - 1].line as usize].text.len() as u32,
                });
            }
            lines.append(&mut content);
            content = lines;
            head.drain(..first);
        }
        self.ambiguous(&head)?;
        // `epigraph`, `highlights` and `pull-quote` are block quotes (`BlockQuote.run`): their content may end in an attribution.
        let quoted = matches!(
            name.value.to_ascii_lowercase().as_str(),
            "epigraph" | "highlights" | "pull-quote"
        );
        let mut attributes = vec![("name", name.value)];
        if !head.is_empty() {
            attributes.push((
                "arguments",
                head.iter()
                    .map(|at| self.text(*at))
                    .collect::<Vec<_>>()
                    .join("\n"),
            ));
        }
        let children = match model {
            ContentModel::Body if quoted => {
                let mut quotes = Vec::new();
                self.quote(&content, &mut quotes, depth + 1)?;
                match (quotes.pop(), quotes.is_empty()) {
                    (None, _) => Vec::new(),
                    (Some(Block::Text(TextNode::Element { children, .. })), true) => children,
                    // Docutils makes one block quote for each attribution; the directive holds one.
                    _ => {
                        return Err(self.refuse(
                            region[start],
                            "a block quote directive with more than one attribution",
                        ));
                    }
                }
            }
            ContentModel::Body => {
                let inner = self.body(&content, Place::Inner, depth + 1)?;
                self.nodes(inner)?
            }
            ContentModel::Literal => {
                if content.is_empty() {
                    Vec::new()
                } else {
                    vec![TextNode::Run(self.raw(&content))]
                }
            }
            ContentModel::None => {
                if let Some(at) = content.first() {
                    return Err(self.refuse(*at, "content in a directive that takes none"));
                }
                Vec::new()
            }
        };
        Ok(element(
            "directive",
            attributes,
            children,
            self.span(&region[start..end]),
        ))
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
        let line = self.text(region[start]);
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
            if place != Place::Top {
                // `Body.line` where no title may stand: `::` and a short line are text, anything else is an error.
                if line != "::" && length >= 4 {
                    return Err(self.refuse(
                        region[start],
                        "a section title or transition where none may stand",
                    ));
                }
            } else {
                match following {
                    None if length >= 4 => {
                        self.syntax
                            .push((self.span(&region[start..=start]), "transition"));
                        blocks.push(Block::Transition(self.span(&region[start..=start])));
                        return Ok(start + 1);
                    }
                    None => {}
                    Some(next)
                        if !self.text(next).starts_with(' ')
                            && adornment(self.text(next)).is_some() =>
                    {
                        if length >= 4 {
                            return Err(self.refuse(
                                region[start],
                                "an invalid section title or transition marker",
                            ));
                        }
                    }
                    Some(next) => {
                        // An overlined title: the same line again below the title.
                        let title = self.text(next).trim_start_matches(' ');
                        let matched = region
                            .get(start + 2)
                            .is_some_and(|under| self.text(*under) == line);
                        let fits = short(title, length);
                        if matched && fits == Some(false) {
                            let indent = indent_of(self.text(next));
                            let text = Spanned::new(
                                title.to_owned(),
                                self.offset(next, indent)..self.end(next),
                            );
                            self.syntax
                                .push((self.span(&region[start..=start]), "adornment"));
                            self.syntax
                                .push((self.span(&region[start + 2..=start + 2]), "adornment"));
                            blocks.push(Block::Title {
                                text,
                                style: (mark, true),
                                span: self.span(&region[start..=start + 2]),
                            });
                            return Ok(start + 3);
                        }
                        if length >= 4 {
                            return Err(if matched && fits.is_none() {
                                uncertain(self, next)
                            } else {
                                self.refuse(region[start], "a section title overline without its matching underline, or shorter than the title")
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
                    None => return Err(uncertain(self, region[start])),
                    Some(false) => {
                        if place != Place::Top {
                            return Err(
                                self.refuse(region[start], "a section title where none may stand")
                            );
                        }
                        self.syntax
                            .push((self.span(&region[start + 1..=start + 1]), "adornment"));
                        blocks.push(Block::Title {
                            text: Spanned::new(line.to_owned(), self.span(&region[start..=start])),
                            style: (mark, false),
                            span: self.span(&region[start..=start + 1]),
                        });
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
        let (text, offsets) = self.joined(&region[start..end]);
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
            blocks.push(self.paragraph(&text, &offsets)?);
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
            blocks.push(self.paragraph(&text[..kept], &offsets)?);
        }
        self.syntax.push((
            offsets[text.len() - 2]..offsets[text.len() - 1] + 1,
            "literal-marker",
        ));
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
            let lines = self.dedent(&region[at..at + self.trimmed(&region[at..next])]);
            let raw = self.raw(&lines);
            self.finished(region, next, "a literal block")?;
            blocks.push(Block::Text(element(
                "pre",
                Vec::new(),
                vec![TextNode::Run(raw.clone())],
                raw.span.unwrap_or(0..0),
            )));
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
        let raw = self.raw(&region[at..next]);
        blocks.push(Block::Text(element(
            "pre",
            Vec::new(),
            vec![TextNode::Run(raw.clone())],
            raw.span.unwrap_or(0..0),
        )));
        Ok(next)
    }
    fn definition_list(
        &mut self,
        region: &[At],
        start: usize,
        blocks: &mut Vec<Block>,
        depth: u64,
    ) -> Result<usize> {
        let (mut children, mut at) = (Vec::new(), start);
        loop {
            let next = self.indented_end(region, at + 1);
            let (text, offsets) = self.joined(&region[at..=at]);
            // `Text.term`: the term line is split at ` : ` into the term and its classifiers, in text only.
            let (mut parts, mut current): (Vec<Vec<TextNode>>, Vec<TextNode>) =
                (Vec::new(), Vec::new());
            for node in inline::parse(&text, &offsets)? {
                match node {
                    TextNode::Run(run) => {
                        let (span, mut rest) =
                            (run.span.clone().unwrap_or(0..0), run.value.as_str());
                        while let Some(found) = rest.find(" : ") {
                            let before = rest[..found].trim_end_matches(' ');
                            if !before.is_empty() {
                                current.push(TextNode::Run(Spanned::new(
                                    before.to_owned(),
                                    span.clone(),
                                )));
                            }
                            parts.push(std::mem::take(&mut current));
                            rest = rest[found + 3..].trim_start_matches(' ');
                        }
                        if !rest.is_empty() {
                            current.push(TextNode::Run(Spanned::new(rest.to_owned(), span)));
                        }
                    }
                    node => current.push(node),
                }
            }
            parts.push(current);
            let span = self.span(&region[at..=at]);
            for (index, part) in parts.into_iter().enumerate() {
                children.push(element(
                    if index == 0 { "dt" } else { "classifier" },
                    Vec::new(),
                    part,
                    span.clone(),
                ));
            }
            let lines = self.dedent(&region[at + 1..at + 1 + self.trimmed(&region[at + 1..next])]);
            let inner = self.body(&lines, Place::Inner, depth + 1)?;
            let definition = self.nodes(inner)?;
            children.push(element("dd", Vec::new(), definition, self.span(&lines)));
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
        blocks.push(Block::Text(element(
            "dl",
            Vec::new(),
            children,
            self.offset(region[start], 0)..self.end(region[self.trimmed(&region[..at]) - 1]),
        )));
        Ok(at)
    }
}
