// SPDX-License-Identifier: Apache-2.0
//! Bounded XML 1.0 reader and writer. [`Grammar`] selects the document, XHTML or `ReqIF`
//! policy before reading any bytes. No external identifier is fetched or applied.
//!
//! Three layers. [`Tokenizer`] is a pull reader over the borrowed bytes: it yields markup and character
//! data with byte spans and holds the input to the well-formedness subset below. [`Document`] resolves
//! namespaces and keeps the elements in an arena, each with its attributes, its merged character data and
//! its span. [`Writer`] spells text and attribute values canonically, and [`Document::canonical`] writes a
//! subtree that carries its own namespace declarations.
//!
//! Grounds: *XML 1.0 (Fifth Edition)*, W3C Recommendation 26 November 2008, and *Namespaces in XML 1.0
//! (Third Edition)*, 8 December 2009. Production numbers in comments are theirs.
//!
//! | | |
//! | --- | --- |
//! | Accepts | UTF-8 with an optional BOM; an XML declaration with version `1.0`, encoding absent or `UTF-8`, any `standalone`; elements; attributes in single or double quotes; character data; CDATA sections; comments; processing instructions; decimal and hexadecimal character references that denote a `Char`; the five predefined entities; namespace declarations, the default namespace, the `xml` prefix |
//! | Normalizes | Line ends to LF (2.11); attribute values (3.3.3) |
//! | `xml_doctype` | `ReqIF` rejects any document type declaration |
//! | `xml_internal_subset` | XML and XHTML carry a subset-free document type declaration in the prolog but refuse `[` introducing an internal subset |
//! | `xml_entity` | Unknown entity; XML and `ReqIF` admit the five predefined entities, XHTML also admits its built-in character entity sets |
//! | `xhtml_root` | A document selected as XHTML must have the `html` root in the XHTML namespace |
//! | `xml_namespace` | An unbound prefix; a binding of `xmlns`, of `xml` to another name, or of another prefix to a reserved name; a prefix bound to the empty name; a name that is no QName; a colon in a processing instruction target; two attributes with one expanded name |
//! | `xml_character` | A code point outside `Char`, written or referred to; `]]>` in character data; `--` in a comment |
//! | `xml_syntax` | Every other well-formedness error: no root, a second root, content after the root, a tag that does not match, an attribute twice, `<` in an attribute value |
//! | `xml_version`, `xml_encoding`, `utf8` | A version other than `1.0`; a declared encoding other than UTF-8; bytes that are not UTF-8 |
//! | `limit_exceeded` | Element depth above 64 or `Limits::depth`; more than 64 attributes on an element; a name above 256 bytes; storage above `Limits::memory_bytes` |
//!
//! Nothing is expanded, so every decoded text is at most as long as its source. No URL and no file is
//! opened: `xsi:schemaLocation`, `href` and `data` are strings.
use crate::source::{Budget, append, check_cancel};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use std::{borrow::Cow, collections::BTreeMap, ops::Range};

/// The namespace the prefix `xml` is bound to by definition (Namespaces in XML, section 3).
pub const XML_NAMESPACE: &str = "http://www.w3.org/XML/1998/namespace";
/// The namespace of the prefix `xmlns`; nothing may be bound to it.
pub const XMLNS_NAMESPACE: &str = "http://www.w3.org/2000/xmlns/";
/// Open elements at any point, at most; `Limits::depth` lowers it.
pub const MAX_DEPTH: u64 = 64;
/// Attribute specifications on one element, namespace declarations included.
pub const MAX_ATTRIBUTES: usize = 64;
/// Bytes of one name.
pub const MAX_NAME_BYTES: usize = 256;

fn line_ends(raw: &str) -> Cow<'_, str> {
    if raw.contains('\r') {
        Cow::Owned(raw.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(raw)
    }
}

#[cfg(all(feature = "html-convert", feature = "xhtml"))]
pub(crate) mod body;
#[cfg(feature = "xml")]
mod doctype;
#[cfg(feature = "xhtml")]
mod entities;
#[cfg(feature = "xml")]
pub(crate) mod inventory;
#[cfg(feature = "xml")]
pub mod profile;
#[cfg(feature = "xml")]
pub(crate) mod rules;
#[cfg(feature = "xml")]
pub mod tree;

/// Selects the lexical rules without consulting a declaration or an external resource.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grammar {
    Reqif,
    #[cfg(feature = "xml")]
    Xml,
    #[cfg(feature = "xhtml")]
    Xhtml,
}

fn refuse(code: &'static str, message: &str, at: usize) -> Error {
    Error::invalid(code, message).at(at)
}
fn syntax(message: &str, at: usize) -> Error {
    refuse("xml_syntax", message, at)
}
fn namespace(message: &str, at: usize) -> Error {
    refuse("xml_namespace", message, at)
}
const fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r' | b'\n')
}
/// Production [2] `Char`.
pub const fn is_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}')
}
/// Production [4] `NameStartChar`.
pub const fn is_name_start(c: char) -> bool {
    matches!(c, ':' | 'A'..='Z' | '_' | 'a'..='z' | '\u{C0}'..='\u{D6}' | '\u{D8}'..='\u{F6}' | '\u{F8}'..='\u{2FF}' | '\u{370}'..='\u{37D}' | '\u{37F}'..='\u{1FFF}' | '\u{200C}'..='\u{200D}'
        | '\u{2070}'..='\u{218F}' | '\u{2C00}'..='\u{2FEF}' | '\u{3001}'..='\u{D7FF}' | '\u{F900}'..='\u{FDCF}' | '\u{FDF0}'..='\u{FFFD}' | '\u{10000}'..='\u{EFFFF}')
}
/// Production [4a] `NameChar`.
pub const fn is_name_char(c: char) -> bool {
    is_name_start(c)
        || matches!(c, '-' | '.' | '0'..='9' | '\u{B7}' | '\u{300}'..='\u{36F}' | '\u{203F}'..='\u{2040}')
}
/// Namespaces production [4] `NCName`: a name without a colon. It is also the lexical space of `xsd:ID` and `xsd:IDREF`.
pub fn is_ncname(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|c| c != ':' && is_name_start(c))
        && chars.all(|c| c != ':' && is_name_char(c))
}
/// The first byte of `text` that starts a character an XML document cannot hold.
pub fn first_illegal(text: &str) -> Option<usize> {
    // In UTF-8 text the characters outside `Char` are the C0 controls other than tab, line feed and carriage
    // return, and U+FFFE and U+FFFF (EF BF BE, EF BF BF); a surrogate cannot occur in a `str`. Scanning the
    // bytes for these finds the same first character as decoding every character, without decoding.
    // Eight bytes are tested at once; only a word that holds a byte below 0x20 or an 0xEF is looked at byte
    // by byte.
    const ONES: u64 = 0x0101_0101_0101_0101;
    const HIGH: u64 = 0x8080_8080_8080_8080;
    let suspect = |word: u64| {
        let other = word ^ (ONES * 0xEF);
        (word.wrapping_sub(ONES * 0x20) & !word | other.wrapping_sub(ONES) & !other) & HIGH != 0
    };
    let bytes = text.as_bytes();
    let illegal = |at: usize| match bytes.get(at) {
        Some(b'\t' | b'\n' | b'\r') | None => false,
        Some(0..0x20) => true,
        Some(0xEF) => {
            bytes.get(at + 1) == Some(&0xBF) && matches!(bytes.get(at + 2), Some(0xBE | 0xBF))
        }
        Some(_) => false,
    };
    let (words, _) = bytes.as_chunks::<8>();
    let mut at = 0;
    for word in words {
        if suspect(u64::from_le_bytes(*word))
            && let Some(found) = (at..at + 8).find(|at| illegal(*at))
        {
            return Some(found);
        }
        at += 8;
    }
    (at..bytes.len()).find(|at| illegal(*at))
}
/// The first `]]>` in `text`.
fn cdata_close(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut from = 0;
    while let Some(found) = text.get(from..)?.find(']') {
        let at = from + found;
        if bytes.get(at + 1) == Some(&b']') && bytes.get(at + 2) == Some(&b'>') {
            return Some(at);
        }
        from = at + 1;
    }
    None
}
/// The end of the name that starts at `at`.
fn name_end(source: &str, at: usize) -> Result<usize> {
    let rest = source.get(at..).unwrap_or_default();
    // ASCII name characters are read byte by byte; from the first other byte on, characters are decoded.
    let mut end = 0;
    for byte in rest.bytes() {
        if !byte.is_ascii() {
            break;
        }
        let c = char::from(byte);
        if !(if end == 0 {
            is_name_start(c)
        } else {
            is_name_char(c)
        }) {
            return if end == 0 {
                Err(syntax("a name is expected", at))
            } else {
                Ok(at + end)
            };
        }
        end += 1;
        if end > MAX_NAME_BYTES {
            return Err(crate::source::exceeded(
                "name_bytes",
                "XML name bytes",
                end as u64,
                MAX_NAME_BYTES as u64,
                regen_core::Quantity::Bytes,
            )
            .at(at));
        }
    }
    let ascii = end;
    for (index, c) in rest[ascii..].char_indices() {
        let index = ascii + index;
        if !(if index == 0 {
            is_name_start(c)
        } else {
            is_name_char(c)
        }) {
            break;
        }
        end = index + c.len_utf8();
        if end > MAX_NAME_BYTES {
            return Err(crate::source::exceeded(
                "name_bytes",
                "XML name bytes",
                end as u64,
                MAX_NAME_BYTES as u64,
                regen_core::Quantity::Bytes,
            )
            .at(at));
        }
    }
    if end == 0 {
        return Err(syntax("a name is expected", at));
    }
    Ok(at + end)
}
/// One reference that starts at `raw[at]`, an ampersand: the character it denotes and the byte after its semicolon.
fn reference(raw: &str, at: usize, base: usize, grammar: Grammar) -> Result<(char, usize)> {
    let bytes = raw.as_bytes();
    if bytes.get(at + 1) == Some(&b'#') {
        // Production [66] CharRef; well-formedness constraint Legal Character.
        let (radix, mut next) = if bytes.get(at + 2) == Some(&b'x') {
            (16, at + 3)
        } else {
            (10, at + 2)
        };
        let (start, mut value) = (next, 0u32);
        while let Some(digit) = bytes
            .get(next)
            .and_then(|byte| (*byte as char).to_digit(radix))
        {
            value = value
                .saturating_mul(radix)
                .saturating_add(digit)
                .min(0x11_0000);
            next += 1;
        }
        if next == start || bytes.get(next) != Some(&b';') {
            return Err(syntax(
                "a character reference is &#digits; or &#xhex;",
                base + at,
            ));
        }
        return match char::from_u32(value).filter(|c| is_char(*c)) {
            Some(c) => Ok((c, next + 1)),
            None => Err(refuse(
                "xml_character",
                "a character reference denotes no XML character",
                base + at,
            )),
        };
    }
    // Production [68] EntityRef. Section 4.6: only the five predefined entities exist without a declaration.
    let end = name_end(raw, at + 1).map_err(|error| {
        if error.code == "xml_syntax" {
            syntax("an ampersand starts a reference", base + at)
        } else if grammar == Grammar::Reqif {
            error
        } else {
            error.at(base + at + 1)
        }
    })?;
    if bytes.get(end) != Some(&b';') {
        return Err(syntax("a reference ends with a semicolon", base + at));
    }
    let _ = grammar;
    let c = match &raw[at + 1..end] {
        "lt" => '<',
        "gt" => '>',
        "amp" => '&',
        "apos" => '\'',
        "quot" => '"',
        #[cfg(feature = "xhtml")]
        name if grammar == Grammar::Xhtml => entities::lookup(name).ok_or_else(|| {
            refuse(
                "xml_entity",
                "unknown XHTML entity; use a character reference",
                base + at,
            )
        })?,
        _ => {
            return Err(refuse(
                "xml_entity",
                "an entity reference other than the five predefined ones",
                base + at,
            ));
        }
    };
    Ok((c, end + 1))
}
/// Character data or an attribute value as the application sees it: references replaced, line ends
/// normalized to LF (2.11) and, in an attribute value, each white space character replaced by a space (3.3.3).
fn decode(raw: &str, base: usize, attribute: bool, grammar: Grammar) -> Result<Cow<'_, str>> {
    let plain = |byte: u8| {
        !(byte == b'&' || byte == b'\r' || (attribute && (byte == b'\t' || byte == b'\n')))
    };
    let bytes = raw.as_bytes();
    // Character data is searched for its two special bytes with the standard byte search.
    let first = if attribute {
        bytes.iter().position(|byte| !plain(*byte))
    } else {
        match (raw.find('&'), raw.find('\r')) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    };
    let Some(first) = first else {
        return Ok(Cow::Borrowed(raw));
    };
    let mut out = String::new();
    out.try_reserve_exact(raw.len())
        .map_err(|_| Error::limit("XML text allocation"))?;
    out.push_str(&raw[..first]);
    let mut at = first;
    while at < bytes.len() {
        match bytes[at] {
            b'&' => {
                let (c, next) = reference(raw, at, base, grammar)?;
                out.push(c);
                at = next;
            }
            b'\r' => {
                out.push(if attribute { ' ' } else { '\n' });
                at += if bytes.get(at + 1) == Some(&b'\n') {
                    2
                } else {
                    1
                };
            }
            byte if !plain(byte) => {
                out.push(' ');
                at += 1;
            }
            _ => {
                let next = bytes[at..]
                    .iter()
                    .position(|byte| !plain(*byte))
                    .map_or(bytes.len(), |found| at + found);
                out.push_str(&raw[at..next]);
                at = next;
            }
        }
    }
    Ok(Cow::Owned(out))
}

/// One attribute specification of a start tag, as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawAttribute<'a> {
    pub name: &'a str,
    /// The first byte of the name.
    pub at: usize,
    /// The normalized value (3.3.3).
    pub value: Cow<'a, str>,
    /// The bytes between the quotes.
    pub span: Range<usize>,
}
/// One piece of the document, with the bytes it covers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Token<'a> {
    Declaration {
        span: Range<usize>,
    },
    Start {
        name: &'a str,
        attributes: Vec<RawAttribute<'a>>,
        empty: bool,
        span: Range<usize>,
    },
    End {
        name: &'a str,
        span: Range<usize>,
    },
    /// Character data inside an element, references replaced.
    Text {
        value: Cow<'a, str>,
        span: Range<usize>,
    },
    /// A CDATA section; `span` covers its delimiters.
    CData {
        value: Cow<'a, str>,
        span: Range<usize>,
    },
    Comment {
        span: Range<usize>,
    },
    Instruction {
        target: &'a str,
        span: Range<usize>,
    },
    /// White space outside the root element.
    Space {
        span: Range<usize>,
    },
}
impl Token<'_> {
    pub fn span(&self) -> Range<usize> {
        match self {
            Self::Declaration { span }
            | Self::Start { span, .. }
            | Self::End { span, .. }
            | Self::Text { span, .. }
            | Self::CData { span, .. }
            | Self::Comment { span }
            | Self::Instruction { span, .. }
            | Self::Space { span } => span.clone(),
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Prolog,
    Content,
    Epilog,
}
/// The pull reader. It never looks outside the bytes it was given and holds no more than the names of
/// the open elements.
pub struct Tokenizer<'a, 'c> {
    source: &'a str,
    at: usize,
    open: Vec<&'a str>,
    place: Place,
    depth: usize,
    /// The first character outside `Char`, where the input holds one.
    illegal: Option<usize>,
    started: bool,
    grammar: Grammar,
    #[cfg(feature = "xml")]
    has_doctype: bool,
    cancel: &'c dyn Cancellation,
}
impl std::fmt::Debug for Tokenizer<'_, '_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tokenizer")
            .field("at", &self.at)
            .field("grammar", &self.grammar)
            .finish_non_exhaustive()
    }
}
impl<'a, 'c> Tokenizer<'a, 'c> {
    pub fn new(bytes: &'a [u8], limits: &Limits, cancel: &'c dyn Cancellation) -> Result<Self> {
        Self::with_grammar(bytes, limits, cancel, Grammar::Reqif)
    }
    /// Read tokens under the selected grammar without resolving a document type identifier.
    ///
    /// # Errors
    /// Returns a located input error, cancellation or a resource-limit error.
    pub fn with_grammar(
        bytes: &'a [u8],
        limits: &Limits,
        cancel: &'c dyn Cancellation,
        grammar: Grammar,
    ) -> Result<Self> {
        let source = crate::source::admit(bytes, limits, 1, cancel)?;
        let at = if source.starts_with('\u{feff}') { 3 } else { 0 };
        let depth = usize::try_from(limits.depth.min(MAX_DEPTH)).unwrap_or(64);
        Ok(Self {
            source,
            at,
            open: Vec::new(),
            place: Place::Prolog,
            depth,
            illegal: first_illegal(source),
            started: false,
            grammar,
            #[cfg(feature = "xml")]
            has_doctype: false,
            cancel,
        })
    }
    /// The input as text.
    pub fn source(&self) -> &'a str {
        self.source
    }
    /// The next token; `None` after the last one of a well-formed document.
    #[expect(
        clippy::should_implement_trait,
        reason = "J-INTERFACE: the XML cursor returns a fallible borrowed event tied to this read"
    )]
    pub fn next(&mut self) -> Result<Option<Token<'a>>> {
        check_cancel(self.cancel)?;
        let result = self.token();
        if let Some(illegal) = self.illegal {
            let reached = match &result {
                Ok(_) => self.at,
                Err(error) => error.offset.map_or(self.at, |offset| offset as usize + 1),
            };
            if illegal < reached {
                return Err(refuse(
                    "xml_character",
                    "a character outside the XML Char production",
                    illegal,
                ));
            }
        }
        result
    }
    fn skip_space(&self, mut at: usize) -> usize {
        let bytes = self.source.as_bytes();
        while bytes.get(at).is_some_and(|byte| is_space(*byte)) {
            at += 1;
        }
        at
    }
    fn token(&mut self) -> Result<Option<Token<'a>>> {
        let (source, bytes, start) = (self.source, self.source.as_bytes(), self.at);
        if start >= bytes.len() {
            return match self.place {
                Place::Epilog => Ok(None),
                Place::Prolog => Err(syntax("the document has no root element", start)),
                Place::Content => Err(syntax("the document ends inside an element", start)),
            };
        }
        let first = !std::mem::replace(&mut self.started, true);
        if bytes[start] != b'<' {
            let end = source[start..]
                .find('<')
                .map_or(bytes.len(), |found| start + found);
            let raw = &source[start..end];
            self.at = end;
            if self.place != Place::Content {
                return match raw.bytes().position(|byte| !is_space(byte)) {
                    None => Ok(Some(Token::Space { span: start..end })),
                    Some(found) => Err(syntax(
                        "character data outside the root element",
                        start + found,
                    )),
                };
            }
            // Production [14] CharData excludes the CDATA section close delimiter.
            if let Some(found) = cdata_close(raw) {
                return Err(refuse(
                    "xml_character",
                    "]]> in character data",
                    start + found,
                ));
            }
            return Ok(Some(Token::Text {
                value: decode(raw, start, false, self.grammar)?,
                span: start..end,
            }));
        }
        let rest = &source[start..];
        if rest.starts_with("<!--") {
            // Production [15] Comment: no -- inside, so the first -- must be the close delimiter.
            let Some(found) = source[start + 4..].find("--") else {
                return Err(syntax("a comment does not end", start));
            };
            let close = start + 4 + found;
            if bytes.get(close + 2) != Some(&b'>') {
                return Err(refuse("xml_character", "-- inside a comment", close));
            }
            self.at = close + 3;
            return Ok(Some(Token::Comment {
                span: start..close + 3,
            }));
        }
        if rest.starts_with("<![CDATA[") {
            if self.place != Place::Content {
                return Err(syntax("a CDATA section outside the root element", start));
            }
            let Some(found) = source[start + 9..].find("]]>") else {
                return Err(syntax("a CDATA section does not end", start));
            };
            let close = start + 9 + found;
            self.at = close + 3;
            // 2.11 applies to every part of the entity: a line end inside the section is normalized too.
            let raw = &source[start + 9..close];
            let value = line_ends(raw);
            return Ok(Some(Token::CData {
                value,
                span: start..close + 3,
            }));
        }
        if rest.starts_with("<!DOCTYPE") {
            #[cfg(feature = "xml")]
            if self.grammar != Grammar::Reqif {
                if self.place != Place::Prolog || self.has_doctype {
                    return Err(syntax(
                        "one document type declaration may precede the root",
                        start,
                    ));
                }
                self.at = doctype::end(source, start)?;
                self.has_doctype = true;
                return Ok(Some(Token::Declaration {
                    span: start..self.at,
                }));
            }
            return Err(refuse("xml_doctype", "a document type declaration", start));
        }
        if rest.starts_with("<!") {
            return Err(syntax(
                "a markup declaration outside a document type declaration",
                start,
            ));
        }
        if rest.starts_with("<?") {
            return self.instruction(start, first).map(Some);
        }
        if rest.starts_with("</") {
            // Production [42] ETag.
            let end = name_end(source, start + 2)?;
            let close = self.skip_space(end);
            if bytes.get(close) != Some(&b'>') {
                return Err(syntax("an end tag is </name>", start));
            }
            match self.open.pop() {
                Some(open) if open == &source[start + 2..end] => {}
                Some(_) => return Err(syntax("an end tag does not match the open element", start)),
                None => return Err(syntax("an end tag without an open element", start)),
            }
            if self.open.is_empty() {
                self.place = Place::Epilog;
            }
            self.at = close + 1;
            return Ok(Some(Token::End {
                name: &source[start + 2..end],
                span: start..close + 1,
            }));
        }
        self.start(start).map(Some)
    }
    /// Productions [40] STag and [44] EmptyElemTag.
    fn start(&mut self, start: usize) -> Result<Token<'a>> {
        let (source, bytes) = (self.source, self.source.as_bytes());
        if self.place == Place::Epilog {
            return Err(syntax("a second root element", start));
        }
        let name = name_end(source, start + 1)?;
        let (mut attributes, mut at): (Vec<RawAttribute<'a>>, usize) = (Vec::new(), name);
        let empty = loop {
            let next = self.skip_space(at);
            match bytes.get(next) {
                Some(b'>') => {
                    at = next + 1;
                    break false;
                }
                Some(b'/') if bytes.get(next + 1) == Some(&b'>') => {
                    at = next + 2;
                    break true;
                }
                None => return Err(syntax("a start tag does not end", start)),
                Some(_) if next == at => {
                    return Err(syntax(
                        "white space separates an attribute from what precedes it",
                        next,
                    ));
                }
                Some(_) => {
                    // Production [41] Attribute, [25] Eq, [10] AttValue.
                    let end = name_end(source, next)?;
                    let equals = self.skip_space(end);
                    if bytes.get(equals) != Some(&b'=') {
                        return Err(syntax("an attribute is name=\"value\"", next));
                    }
                    let quote = self.skip_space(equals + 1);
                    let Some(delimiter) = bytes
                        .get(quote)
                        .copied()
                        .filter(|byte| matches!(byte, b'"' | b'\''))
                    else {
                        return Err(syntax("an attribute value is quoted", quote));
                    };
                    let Some(length) = bytes[quote + 1..]
                        .iter()
                        .position(|byte| *byte == delimiter)
                    else {
                        return Err(syntax("an attribute value does not end", quote));
                    };
                    let span = quote + 1..quote + 1 + length;
                    let raw = &source[span.clone()];
                    // Well-formedness constraint: No < in Attribute Values.
                    if let Some(found) = raw.find('<') {
                        return Err(syntax("< in an attribute value", span.start + found));
                    }
                    let attribute = RawAttribute {
                        name: &source[next..end],
                        at: next,
                        value: decode(raw, span.start, true, self.grammar)?,
                        span: span.clone(),
                    };
                    // Well-formedness constraint: Unique Att Spec.
                    if attributes.iter().any(|other| other.name == attribute.name) {
                        return Err(syntax("an attribute appears twice in one tag", next));
                    }
                    if attributes.len() == MAX_ATTRIBUTES {
                        return Err(crate::source::exceeded(
                            "attributes_per_element",
                            "XML attributes of one element",
                            attributes.len() as u64 + 1,
                            MAX_ATTRIBUTES as u64,
                            regen_core::Quantity::Fields,
                        )
                        .at(next));
                    }
                    attributes.push(attribute);
                    at = span.end + 1;
                }
            }
        };
        if self.open.len() >= self.depth {
            // Refused where the limit is passed, in four parts: the level this element would open.
            return Err(crate::source::Refusal {
                limit: "depth",
                what: "XML element depth",
                observed: self.open.len() as u64 + 1,
                allowed: self.depth as u64,
                quantity: crate::source::Quantity::Levels,
                exact: false,
            }
            .record()
            .at(start));
        }
        if !empty {
            self.open.push(&source[start + 1..name]);
            self.place = Place::Content;
        } else if self.open.is_empty() {
            self.place = Place::Epilog;
        }
        self.at = at;
        Ok(Token::Start {
            name: &source[start + 1..name],
            attributes,
            empty,
            span: start..at,
        })
    }
    /// Productions [16] PI and [23] XMLDecl.
    fn instruction(&mut self, start: usize, first: bool) -> Result<Token<'a>> {
        let (source, bytes) = (self.source, self.source.as_bytes());
        let name = name_end(source, start + 2)?;
        let target = &source[start + 2..name];
        let body = if source[name..].starts_with("?>") {
            name
        } else if bytes.get(name).is_some_and(|byte| is_space(*byte)) {
            name + 1
        } else {
            return Err(syntax(
                "white space follows a processing instruction target",
                name,
            ));
        };
        let Some(found) = source[body..].find("?>") else {
            return Err(syntax("a processing instruction does not end", start));
        };
        let close = body + found;
        self.at = close + 2;
        if target.eq_ignore_ascii_case("xml") {
            // Production [17] PITarget reserves the name; the declaration stands only at the very start.
            if !first || target != "xml" {
                return Err(syntax(
                    "the XML declaration stands only at the start of the document",
                    start,
                ));
            }
            declaration(source, name, close)?;
            return Ok(Token::Declaration {
                span: start..close + 2,
            });
        }
        // Namespaces in XML, section 7: no processing instruction target contains a colon.
        if target.contains(':') {
            return Err(namespace(
                "a colon in a processing instruction target",
                start + 2,
            ));
        }
        Ok(Token::Instruction {
            target,
            span: start..close + 2,
        })
    }
}
/// One pseudo-attribute of the XML declaration at `*at`, where it is the one named: where its value starts, and the value.
fn pseudo<'s>(
    source: &'s str,
    at: &mut usize,
    to: usize,
    name: &str,
) -> Result<Option<(usize, &'s str)>> {
    let bytes = source.as_bytes();
    let space = |mut cursor: usize| {
        while cursor < to && is_space(bytes[cursor]) {
            cursor += 1;
        }
        cursor
    };
    let next = space(*at);
    if next == *at || !source[next..to].starts_with(name) {
        return Ok(None);
    }
    let malformed = || syntax("the XML declaration is malformed", next);
    let equals = space(next + name.len());
    if equals >= to || bytes[equals] != b'=' {
        return Err(malformed());
    }
    let quote = space(equals + 1);
    if quote >= to || !matches!(bytes[quote], b'"' | b'\'') {
        return Err(malformed());
    }
    let length = bytes[quote + 1..to]
        .iter()
        .position(|byte| *byte == bytes[quote])
        .ok_or_else(malformed)?;
    *at = quote + 1 + length + 1;
    Ok(Some((quote + 1, &source[quote + 1..quote + 1 + length])))
}
/// The pseudo-attributes of the XML declaration between `from` and `to`: productions [24], [80] and [32], in that order.
fn declaration(source: &str, from: usize, to: usize) -> Result<()> {
    let mut at = from;
    let Some((version_at, version)) = pseudo(source, &mut at, to, "version")? else {
        return Err(syntax("the XML declaration starts with version", from));
    };
    // Production [26] VersionNum is '1.' [0-9]+; this profile reads version 1.0 only.
    if version != "1.0" {
        return Err(refuse(
            "xml_version",
            "the XML version is not 1.0",
            version_at,
        ));
    }
    if let Some((encoding_at, encoding)) = pseudo(source, &mut at, to, "encoding")? {
        // Production [81] EncName.
        let named = encoding.bytes().enumerate().all(|(index, byte)| {
            byte.is_ascii_alphabetic()
                || (index > 0 && (byte.is_ascii_digit() || matches!(byte, b'.' | b'_' | b'-')))
        });
        if encoding.is_empty() || !named {
            return Err(syntax("the encoding name is malformed", encoding_at));
        }
        if !encoding.eq_ignore_ascii_case("UTF-8") {
            return Err(refuse(
                "xml_encoding",
                "the declared encoding is not UTF-8",
                encoding_at,
            ));
        }
    }
    if let Some((standalone_at, standalone)) = pseudo(source, &mut at, to, "standalone")?
        && !matches!(standalone, "yes" | "no")
    {
        return Err(syntax("standalone is yes or no", standalone_at));
    }
    match source[at..to].bytes().position(|byte| !is_space(byte)) {
        Some(found) => Err(syntax(
            "the XML declaration holds version, encoding and standalone, in that order",
            at + found,
        )),
        None => Ok(()),
    }
}

/// A namespace of one [`Document`]: 0 is no namespace, every other value names an entry of its table.
pub type Namespace = u32;
/// One attribute that is no namespace declaration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attribute<'a> {
    pub namespace: Namespace,
    pub local: &'a str,
    /// The name as written, with its prefix.
    pub name: &'a str,
    pub value: Cow<'a, str>,
    /// The bytes between the quotes.
    pub span: Range<usize>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Child {
    Element(usize),
    Text(usize),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Element<'a> {
    pub namespace: Namespace,
    pub local: &'a str,
    /// The name as written, with its prefix.
    pub name: &'a str,
    pub attributes: Vec<Attribute<'a>>,
    /// The bindings this element declares: prefix (empty for the default namespace) and namespace.
    pub declarations: Vec<(&'a str, Namespace)>,
    pub children: Vec<Child>,
    pub parent: Option<usize>,
    /// From the `<` of its start tag to the `>` of its end tag.
    pub span: Range<usize>,
    /// Its start tag, or the whole empty-element tag.
    pub tag: Range<usize>,
}
impl Element<'_> {
    fn tag_storage(&self) -> usize {
        self.attributes.capacity() * size_of::<Attribute<'_>>()
            + self.declarations.capacity() * size_of::<(&str, Namespace)>()
            + self
                .attributes
                .iter()
                .map(|attribute| match &attribute.value {
                    Cow::Owned(value) => value.capacity(),
                    Cow::Borrowed(_) => 0,
                })
                .sum::<usize>()
    }
}
/// Character data of one element between two of its child elements: adjacent text, CDATA sections and
/// what comments and processing instructions separate are one text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text<'a> {
    pub value: Cow<'a, str>,
    pub span: Range<usize>,
}
/// A well-formed, namespace-well-formed document.
#[derive(Debug)]
pub struct Document<'a> {
    elements: Vec<Element<'a>>,
    texts: Vec<Text<'a>>,
    names: Vec<String>,
    index: BTreeMap<String, Namespace>,
    #[cfg(feature = "xml")]
    doctype: Option<&'a str>,
    #[cfg(feature = "xml")]
    presentation: inventory::Presentation<'a>,
}
/// Namespaces production [7] QName: an optional prefix and a local part, both NCNames.
fn qualified(name: &str, at: usize) -> Result<(Option<&str>, &str)> {
    let (prefix, local) = match name.split_once(':') {
        Some((prefix, local)) => (Some(prefix), local),
        None => (None, name),
    };
    if prefix.is_some_and(|prefix| !is_ncname(prefix)) || !is_ncname(local) {
        return Err(namespace("a name is no QName", at));
    }
    Ok((prefix, local))
}
impl<'a> Document<'a> {
    fn bindings(
        &mut self,
        attributes: &[RawAttribute<'a>],
        scope: &mut Vec<(&'a str, Namespace)>,
        budget: &mut Budget<'_>,
    ) -> Result<Vec<(&'a str, Namespace)>> {
        let count = attributes
            .iter()
            .filter(|a| a.name == "xmlns" || a.name.starts_with("xmlns:"))
            .count();
        budget.charge(count * size_of::<(&str, Namespace)>())?;
        let mut declarations = Vec::with_capacity(count);
        for attribute in attributes {
            // Namespaces productions [1] to [3] and the constraint Reserved Prefixes and Namespace Names.
            let prefix = if attribute.name == "xmlns" {
                ""
            } else if let Some(prefix) = attribute.name.strip_prefix("xmlns:") {
                prefix
            } else {
                continue;
            };
            let reserved = attribute.value == XML_NAMESPACE || attribute.value == XMLNS_NAMESPACE;
            if attribute.name != "xmlns" {
                if !is_ncname(prefix) {
                    return Err(namespace("a namespace prefix is an NCName", attribute.at));
                }
                if prefix == "xmlns" {
                    return Err(namespace(
                        "the prefix xmlns is never declared",
                        attribute.at,
                    ));
                }
                // Constraint No Prefix Undeclaring.
                if attribute.value.is_empty() {
                    return Err(namespace(
                        "a prefix is bound to the empty namespace name",
                        attribute.at,
                    ));
                }
                if prefix == "xml" {
                    if attribute.value != XML_NAMESPACE {
                        return Err(namespace(
                            "the prefix xml is bound to another namespace",
                            attribute.at,
                        ));
                    }
                    continue;
                }
            }
            if reserved {
                return Err(namespace(
                    "a reserved namespace name is bound",
                    attribute.at,
                ));
            }
            let bound = if attribute.value.is_empty() {
                0
            } else {
                self.intern(&attribute.value, budget)?
            };
            budget.push(scope, (prefix, bound))?;
            declarations.push((prefix, bound));
        }
        Ok(declarations)
    }
    fn resolve_tag(
        &mut self,
        name: &'a str,
        attributes: Vec<RawAttribute<'a>>,
        span: Range<usize>,
        scope: &mut Vec<(&'a str, Namespace)>,
        budget: &mut Budget<'_>,
    ) -> Result<Element<'a>> {
        let declarations = self.bindings(&attributes, scope, budget)?;
        let lookup = |scope: &[(&str, Namespace)], prefix: &str| {
            scope
                .iter()
                .rev()
                .find(|(bound, _)| *bound == prefix)
                .map(|(_, namespace)| *namespace)
        };
        let (prefix, local) = qualified(name, span.start + 1)?;
        let resolved = match prefix {
            None => lookup(scope, "").unwrap_or(0),
            Some("xml") => self.intern(XML_NAMESPACE, budget)?,
            Some("xmlns") => {
                return Err(namespace(
                    "an element name has the prefix xmlns",
                    span.start + 1,
                ));
            }
            // Constraint Prefix Declared.
            Some(prefix) => lookup(scope, prefix)
                .ok_or_else(|| namespace("a prefix is not bound", span.start + 1))?,
        };
        budget.charge(attributes.len() * size_of::<Attribute<'_>>())?;
        let mut own: Vec<Attribute<'a>> = Vec::with_capacity(attributes.len());
        for attribute in attributes {
            if attribute.name == "xmlns" || attribute.name.starts_with("xmlns:") {
                continue;
            }
            let (prefix, local) = qualified(attribute.name, attribute.at)?;
            // Section 6.2: the default namespace does not apply to attribute names.
            let bound = match prefix {
                None => 0,
                Some("xml") => self.intern(XML_NAMESPACE, budget)?,
                Some(prefix) => lookup(scope, prefix)
                    .ok_or_else(|| namespace("a prefix is not bound", attribute.at))?,
            };
            // Constraint Attributes Unique.
            if own
                .iter()
                .any(|other| other.namespace == bound && other.local == local)
            {
                return Err(namespace(
                    "two attributes have one expanded name",
                    attribute.at,
                ));
            }
            if let Cow::Owned(value) = &attribute.value {
                budget.charge(value.capacity())?;
            }
            own.push(Attribute {
                namespace: bound,
                local,
                name: attribute.name,
                value: attribute.value,
                span: attribute.span,
            });
        }
        Ok(Element {
            namespace: resolved,
            local,
            name,
            attributes: own,
            declarations,
            children: Vec::new(),
            parent: None,
            span: span.clone(),
            tag: span,
        })
    }
    /// Add character data to the open element whose children start at `pending[first]`: merged into its last
    /// text where that is its last child, else a new text.
    fn push_text(
        &mut self,
        pending: &mut Vec<Child>,
        first: usize,
        value: Cow<'a, str>,
        span: Range<usize>,
        budget: &mut Budget<'_>,
    ) -> Result<()> {
        let last = (pending.len() > first)
            .then(|| pending.last().copied())
            .flatten();
        if let Some(Child::Text(last)) = last {
            let text = self
                .texts
                .get_mut(last)
                .ok_or_else(|| syntax("missing preceding text", span.start))?;
            if let Cow::Borrowed(kept) = &text.value {
                budget.charge(kept.len())?;
            }
            budget.charge(value.len())?;
            text.value.to_mut().push_str(&value);
            text.span.end = span.end;
        } else {
            if let Cow::Owned(value) = &value {
                budget.charge(value.len())?;
            }
            let index = self.texts.len();
            budget.push(&mut self.texts, Text { value, span })?;
            budget.push(pending, Child::Text(index))?;
        }
        Ok(())
    }
    pub fn parse(bytes: &'a [u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<Self> {
        Self::with_grammar(bytes, limits, cancel, Grammar::Reqif)
    }
    /// Read a namespace-resolved document under the selected grammar.
    ///
    /// # Errors
    /// Returns a located grammar or namespace error, cancellation or a resource-limit error.
    pub fn with_grammar(
        bytes: &'a [u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
        grammar: Grammar,
    ) -> Result<Self> {
        Self::read(bytes, limits, cancel, grammar, false)
    }

    /// A document that holds nothing yet.
    fn empty() -> Self {
        Self {
            elements: Vec::new(),
            texts: Vec::new(),
            names: Vec::new(),
            index: BTreeMap::new(),
            #[cfg(feature = "xml")]
            doctype: None,
            #[cfg(feature = "xml")]
            presentation: inventory::Presentation::default(),
        }
    }
    pub(crate) fn read(
        bytes: &'a [u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
        grammar: Grammar,
        measure: bool,
    ) -> Result<Self> {
        Self::scan(bytes, limits, cancel, grammar, measure, true).map(|(document, _)| document)
    }

    /// Whether `bytes` is a well-formed, namespace-well-formed document under `grammar`: the reading of
    /// [`Document::read`] with every check it makes, keeping only the root element and the namespace names.
    /// It accepts and refuses the same documents, for the same reasons, and stores no element tree.
    ///
    /// # Errors
    /// As [`Document::read`].
    #[cfg(feature = "xml")]
    pub(crate) fn validate(
        bytes: &'a [u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
        grammar: Grammar,
    ) -> Result<()> {
        Self::scan(bytes, limits, cancel, grammar, false, false).map(drop)
    }

    /// Read the document; where `keep` is false, only the root element is stored (for the XHTML root check)
    /// and no other element, text or child list is built.
    fn scan(
        bytes: &'a [u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
        grammar: Grammar,
        measure: bool,
        keep: bool,
    ) -> Result<(Self, u64)> {
        #[cfg(not(feature = "xml"))]
        let _ = measure;
        let mut tokens = Tokenizer::with_grammar(bytes, limits, cancel, grammar)?;
        let mut budget = Budget::new(limits, cancel, bytes.len() as u64)?;
        let mut document = Self::empty();
        // The bindings in scope, innermost last; each open element with where its own bindings start and where
        // its children start in `pending`, the children of the open elements in document order. An element's
        // children move into a list of their exact length when it ends.
        let (mut scope, mut open, mut pending) = (
            Vec::<(&'a str, Namespace)>::new(),
            Vec::<(usize, usize, usize)>::new(),
            Vec::<Child>::new(),
        );
        let mut seen = 0usize;
        while let Some(token) = tokens.next()? {
            #[cfg(feature = "xml")]
            if measure {
                document.observe(&token, tokens.source(), &scope, &mut budget)?;
            }
            #[cfg(feature = "xml")]
            if let Token::Declaration { span } = &token {
                document.doctype = tokens
                    .source()
                    .get(span.clone())
                    .filter(|raw| raw.starts_with("<!DOCTYPE"));
            }
            match token {
                Token::Start {
                    name,
                    attributes,
                    empty,
                    span,
                } => {
                    let mark = scope.len();
                    let mut element = document.resolve_tag(
                        name,
                        attributes,
                        span.clone(),
                        &mut scope,
                        &mut budget,
                    )?;
                    let index = seen;
                    seen += 1;
                    let parent = open.last().map(|(element, ..)| *element);
                    element.parent = parent;
                    if keep || index == 0 {
                        budget.push(&mut document.elements, element)?;
                    } else {
                        budget.release(element.tag_storage());
                    }
                    if keep && parent.is_some() {
                        budget.push(&mut pending, Child::Element(index))?;
                    }
                    if empty {
                        scope.truncate(mark);
                    } else {
                        open.push((index, mark, pending.len()));
                    }
                }
                Token::End { span, .. } => {
                    if let Some((element, mark, children)) = open.pop() {
                        scope.truncate(mark);
                        if keep {
                            let own = pending.get(children..).unwrap_or_default();
                            budget.charge(size_of_val(own))?;
                            let element = document
                                .elements
                                .get_mut(element)
                                .ok_or_else(|| syntax("missing open element", span.start))?;
                            element.span.end = span.end;
                            element.children = own.to_vec();
                            pending.truncate(children);
                        } else if element == 0
                            && let Some(root) = document.elements.first_mut()
                        {
                            root.span.end = span.end;
                        }
                    }
                }
                Token::Text { value, span } | Token::CData { value, span } => {
                    if grammar != Grammar::Reqif && value.is_empty() {
                        continue;
                    }
                    let Some((_, _, children)) = open.last().copied() else {
                        continue;
                    };
                    if keep {
                        document.push_text(&mut pending, children, value, span, &mut budget)?;
                    }
                }
                Token::Declaration { .. }
                | Token::Comment { .. }
                | Token::Instruction { .. }
                | Token::Space { .. } => {}
            }
        }
        #[cfg(feature = "xhtml")]
        if grammar == Grammar::Xhtml {
            profile::check_root(&document)?;
        }
        Ok((document, budget.charged()))
    }
    fn intern(&mut self, name: &str, budget: &mut Budget<'_>) -> Result<Namespace> {
        if let Some(found) = self.index.get(name) {
            return Ok(*found);
        }
        budget.charge(2 * name.len() + 96)?;
        let next = Namespace::try_from(self.names.len() + 1)
            .map_err(|_| Error::limit("XML namespace names"))?;
        self.names.push(name.to_owned());
        self.index.insert(name.to_owned(), next);
        Ok(next)
    }
    /// The root element.
    pub fn root(&self) -> usize {
        0
    }
    pub fn element(&self, index: usize) -> &Element<'a> {
        &self.elements[index]
    }
    pub fn text(&self, index: usize) -> &Text<'a> {
        &self.texts[index]
    }
    pub fn elements(&self) -> usize {
        self.elements.len()
    }
    /// The namespace name; empty for no namespace.
    pub fn namespace_name(&self, namespace: Namespace) -> &str {
        namespace
            .checked_sub(1)
            .and_then(|index| self.names.get(index as usize))
            .map_or("", String::as_str)
    }
    /// The namespace of a name, where the document binds it anywhere.
    pub fn namespace(&self, name: &str) -> Option<Namespace> {
        self.index.get(name).copied()
    }
    /// The bindings in scope at an element, by prefix; the default namespace is the empty prefix and is
    /// always listed, with 0 where there is none.
    pub fn in_scope(&self, element: usize) -> Vec<(&'a str, Namespace)> {
        let mut found: BTreeMap<&'a str, Namespace> = BTreeMap::new();
        let mut at = Some(element);
        while let Some(index) = at {
            for (prefix, namespace) in &self.elements[index].declarations {
                found.entry(prefix).or_insert(*namespace);
            }
            at = self.elements[index].parent;
        }
        found.entry("").or_insert(0);
        found.into_iter().collect()
    }
    /// One element and everything under it in canonical spelling, as a fragment that stands on its own
    /// wherever `assumed` holds: its outermost tag declares every binding in scope that `assumed` (prefix
    /// and namespace name) does not already make, so a prefix that only content uses stays bound. Inside,
    /// a declaration is written where the source makes one that changes a binding. Declarations are
    /// ordered by prefix, attributes by namespace name and local name; an element without content is
    /// `<name/>`; comments and processing instructions are not written.
    pub fn canonical<'s>(
        &'s self,
        element: usize,
        assumed: &[(&'s str, &str)],
        out: &mut Writer,
    ) -> Result<()> {
        // A namespace name the document never binds gets a value no binding of it has.
        let mut bindings: Vec<(&str, Namespace)> = assumed
            .iter()
            .enumerate()
            .map(|(index, (prefix, name))| {
                (
                    *prefix,
                    self.namespace(name)
                        .unwrap_or(Namespace::MAX - index as Namespace),
                )
            })
            .collect();
        self.write(element, true, &mut bindings, out)
    }
    fn write<'s>(
        &'s self,
        index: usize,
        outermost: bool,
        bindings: &mut Vec<(&'s str, Namespace)>,
        out: &mut Writer,
    ) -> Result<()> {
        let element = &self.elements[index];
        let mark = bindings.len();
        out.raw("<")?;
        out.raw(element.name)?;
        let mut declared = if outermost {
            self.in_scope(index)
        } else {
            element.declarations.clone()
        };
        declared.sort_unstable();
        for (prefix, bound) in declared {
            let current = bindings
                .iter()
                .rev()
                .find(|(other, _)| *other == prefix)
                .map_or(0, |(_, namespace)| *namespace);
            if current == bound {
                continue;
            }
            out.attribute(
                if prefix.is_empty() {
                    "xmlns".to_owned()
                } else {
                    format!("xmlns:{prefix}")
                }
                .as_str(),
                self.namespace_name(bound),
            )?;
            bindings.push((prefix, bound));
        }
        let mut attributes: Vec<&Attribute<'a>> = element.attributes.iter().collect();
        attributes
            .sort_by_key(|attribute| (self.namespace_name(attribute.namespace), attribute.local));
        for attribute in attributes {
            out.attribute(attribute.name, &attribute.value)?;
        }
        if element.children.is_empty() {
            out.raw("/>")?;
        } else {
            out.raw(">")?;
            for child in &element.children {
                match child {
                    Child::Element(child) => self.write(*child, false, bindings, out)?,
                    Child::Text(text) => out.text(&self.texts[*text].value)?,
                }
            }
            out.raw("</")?;
            out.raw(element.name)?;
            out.raw(">")?;
        }
        bindings.truncate(mark);
        Ok(())
    }
}

fn escaped_segments(
    text: &str,
    attribute: bool,
    mut write: impl FnMut(&str) -> Result<()>,
) -> Result<()> {
    let mut from = 0;
    for (at, byte) in text.bytes().enumerate() {
        let spelling = match byte {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'\r' => "&#xD;",
            b'"' if attribute => "&quot;",
            b'\t' if attribute => "&#x9;",
            b'\n' if attribute => "&#xA;",
            _ => continue,
        };
        write(&text[from..at])?;
        write(spelling)?;
        from = at + 1;
    }
    write(&text[from..])
}

#[cfg(feature = "xml")]
struct StreamOut<'a> {
    bytes: Vec<u8>,
    budget: Budget<'a>,
}

#[cfg(feature = "xml")]
impl StreamOut<'_> {
    fn reserve(&mut self, more: usize) -> Result<()> {
        let length = self.bytes.len().saturating_add(more);
        let maximum = self.budget.limits.output_bytes;
        if length as u64 > maximum {
            return Err(crate::source::Refusal {
                limit: "output_bytes",
                what: "serialized output bytes",
                observed: length as u64,
                allowed: maximum,
                quantity: crate::source::Quantity::Bytes,
                exact: false,
            }
            .record());
        }
        let old = self.bytes.capacity();
        if length > old {
            let room = self.budget.limits.memory_bytes - self.budget.charged();
            let capacity = old
                .saturating_mul(2)
                .min(usize::try_from(room.min(maximum)).unwrap_or(usize::MAX))
                .max(length);
            self.budget.reserve_buffer(
                &mut self.bytes,
                capacity,
                "XML output storage",
                "serializer allocation",
            )?;
        }
        Ok(())
    }
    fn raw(&mut self, text: &str) -> Result<()> {
        self.reserve(text.len())?;
        self.bytes.extend_from_slice(text.as_bytes());
        Ok(())
    }
}

/// Canonical spelling of character data and attribute values into a bounded buffer. Text escapes
/// `& < >` and writes a carriage return as `&#xD;`, since a literal one would be read as a line feed
/// (2.11); an attribute value also escapes `"` and writes tab and line feed as `&#x9;` and `&#xA;`, since
/// literal ones would be read as spaces (3.3.3). No CDATA section is written.
#[derive(Debug)]
pub struct Writer {
    out: Vec<u8>,
    maximum: u64,
}
impl Writer {
    pub fn new(maximum: u64) -> Self {
        Self {
            out: Vec::new(),
            maximum,
        }
    }
    /// Markup, written as given.
    pub fn raw(&mut self, text: &str) -> Result<()> {
        append(&mut self.out, text.as_bytes(), self.maximum)
    }
    fn escaped(&mut self, text: &str, attribute: bool) -> Result<()> {
        escaped_segments(text, attribute, |s| self.raw(s))
    }
    /// Character data.
    pub fn text(&mut self, text: &str) -> Result<()> {
        self.escaped(text, false)
    }
    /// ` name="value"`.
    pub fn attribute(&mut self, name: &str, value: &str) -> Result<()> {
        self.raw(" ")?;
        self.raw(name)?;
        self.raw("=\"")?;
        self.escaped(value, true)?;
        self.raw("\"")
    }
    pub fn len(&self) -> usize {
        self.out.len()
    }
    pub fn is_empty(&self) -> bool {
        self.out.is_empty()
    }
    pub fn finish(self) -> Vec<u8> {
        self.out
    }
}
