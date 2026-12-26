// SPDX-License-Identifier: Apache-2.0
//! The lexical layer of the SysML v2 textual notation: KerML 1.0 clause 8.2.2 with the reserved words
//! of SysML 2.0 clause 8.2.2.1.2. Total: any byte sequence either tokenizes or is refused with `utf8`,
//! `sysml_lexical` or `sysml_unbalanced` at a byte offset. One pass, no recursion; the token list and
//! the bracket table are charged against the memory limit, bracket nesting against `Limits.depth`.
use crate::source::{Budget, admit, check_cancel};
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// BASIC_NAME that is not reserved (8.2.2.3).
    Name,
    /// UNRESTRICTED_NAME, with its quotes (8.2.2.3).
    Quoted,
    /// A reserved word of SysML (SysML 8.2.2.1.2).
    Keyword,
    /// DECIMAL_VALUE (8.2.2.4).
    Decimal,
    /// EXPONENTIAL_VALUE (8.2.2.4).
    Exponential,
    /// STRING_VALUE, with its quotes (8.2.2.5).
    String,
    /// REGULAR_COMMENT (8.2.2.2): a token, since it is the body of a comment element.
    Comment,
    /// One of the symbols of 8.2.2.7, longest match.
    Symbol,
}
#[derive(Clone, Copy, Debug)]
pub struct Token {
    pub kind: Kind,
    pub start: u32,
    pub end: u32,
}
/// What separates tokens and is no token: white space (8.2.2.1) and the two notes (8.2.2.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trivia {
    Space,
    LineNote,
    BlockNote,
}
pub struct Lexed<'a> {
    pub source: &'a str,
    pub tokens: Vec<Token>,
    /// For an opening bracket the index of its closing token, for a closing bracket the index of its
    /// opening token; `u32::MAX` for every other token.
    pub pair: Vec<u32>,
}
impl std::fmt::Debug for Lexed<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Lexed")
            .field("tokens", &self.tokens.len())
            .field("source_bytes", &self.source.len())
            .finish_non_exhaustive()
    }
}
impl<'a> Lexed<'a> {
    pub fn text(&self, index: usize) -> &'a str {
        let token = self.tokens[index];
        &self.source[token.start as usize..token.end as usize]
    }
    pub fn is(&self, index: usize, kind: Kind, text: &str) -> bool {
        self.tokens
            .get(index)
            .is_some_and(|token| token.kind == kind)
            && self.text(index) == text
    }
    pub fn symbol(&self, index: usize, text: &str) -> bool {
        self.is(index, Kind::Symbol, text)
    }
    pub fn keyword(&self, index: usize, text: &str) -> bool {
        self.is(index, Kind::Keyword, text)
    }
    pub fn name(&self, index: usize) -> bool {
        self.tokens
            .get(index)
            .is_some_and(|token| matches!(token.kind, Kind::Name | Kind::Quoted))
    }
    /// The bytes from the first byte of token `from` to the last byte of token `to - 1`.
    pub fn span(&self, from: usize, to: usize) -> Range<usize> {
        self.tokens[from].start as usize..self.tokens[to - 1].end as usize
    }
    pub fn slice(&self, from: usize, to: usize) -> &'a str {
        &self.source[self.span(from, to)]
    }
    /// The name a NAME token represents: a basic name as written, an unrestricted name without its
    /// quotes and with its escape sequences resolved (8.2.2.3, note 1).
    pub fn name_value(&self, index: usize) -> String {
        let text = self.text(index);
        if self.tokens[index].kind == Kind::Quoted {
            unescape(&text[1..text.len() - 1])
        } else {
            text.to_owned()
        }
    }
}
/// SysML 2.0 clause 8.2.2.1.2, point 1: the 128 reserved keywords, sorted.
pub const RESERVED: [&str; 128] = [
    "about",
    "abstract",
    "accept",
    "action",
    "actor",
    "after",
    "alias",
    "all",
    "allocate",
    "allocation",
    "analysis",
    "and",
    "as",
    "assert",
    "assign",
    "assume",
    "at",
    "attribute",
    "bind",
    "binding",
    "by",
    "calc",
    "case",
    "comment",
    "concern",
    "connect",
    "connection",
    "constant",
    "constraint",
    "crosses",
    "decide",
    "def",
    "default",
    "defined",
    "dependency",
    "derived",
    "do",
    "doc",
    "else",
    "end",
    "entry",
    "enum",
    "event",
    "exhibit",
    "exit",
    "expose",
    "false",
    "filter",
    "first",
    "flow",
    "for",
    "fork",
    "frame",
    "from",
    "hastype",
    "if",
    "implies",
    "import",
    "in",
    "include",
    "individual",
    "inout",
    "interface",
    "istype",
    "item",
    "join",
    "language",
    "library",
    "locale",
    "loop",
    "merge",
    "message",
    "meta",
    "metadata",
    "nonunique",
    "not",
    "null",
    "objective",
    "occurrence",
    "of",
    "or",
    "ordered",
    "out",
    "package",
    "parallel",
    "part",
    "perform",
    "port",
    "private",
    "protected",
    "public",
    "redefines",
    "ref",
    "references",
    "render",
    "rendering",
    "rep",
    "require",
    "requirement",
    "return",
    "satisfy",
    "send",
    "snapshot",
    "specializes",
    "stakeholder",
    "standard",
    "state",
    "subject",
    "subsets",
    "succession",
    "terminate",
    "then",
    "timeslice",
    "to",
    "transition",
    "true",
    "until",
    "use",
    "variant",
    "variation",
    "verification",
    "verify",
    "via",
    "view",
    "viewpoint",
    "when",
    "while",
    "xor",
];
/// KerML 8.2.2.7: every symbol, longest first among those that share a first character.
const SYMBOLS: [&str; 43] = [
    "!==", "!=", "===", "==", "=>", "=", "::>", "::", ":>>", ":>", ":=", ":", "**", "*", "->", "-",
    "..", ".?", ".", "<=", "<", ">=", ">", "??", "?", "(", ")", "{", "}", "[", "]", ";", ",", "~",
    "@", "#", "%", "&", "^", "|", "+", "/", "$",
];
/// "Printable" is not defined by KerML 8.2.2.3 or 8.2.2.5. This profile reads it as every character
/// that is no C0 or C1 control, no DEL and no Unicode line or paragraph separator: a line terminator
/// or a tab inside a name or a string is written with its escape sequence (table 4).
pub fn printable(character: char) -> bool {
    !(character < ' '
        || ('\u{7f}'..='\u{9f}').contains(&character)
        || character == '\u{2028}'
        || character == '\u{2029}')
}
/// Resolve the seven escape sequences of KerML table 4; `\n`, the line terminator, is read as LF.
pub fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut characters = text.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            out.push(character);
            continue;
        }
        out.push(match characters.next() {
            Some('b') => '\u{8}',
            Some('f') => '\u{c}',
            Some('t') => '\t',
            Some('n') => '\n',
            Some(other) => other,
            None => '\\',
        });
    }
    out
}
/// Spell `text` between `quote` characters, or `None` where it holds a character the notation has
/// neither a place nor an escape sequence for.
pub fn quote(text: &str, quote: char) -> Option<String> {
    let mut out = String::with_capacity(text.len() + 2);
    out.push(quote);
    for character in text.chars() {
        match character {
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            other if other == quote => {
                out.push('\\');
                out.push(other);
            }
            other if printable(other) => out.push(other),
            _ => return None,
        }
    }
    out.push(quote);
    Some(out)
}
fn bad(message: &str, offset: usize) -> Error {
    Error::invalid("sysml_lexical", message.to_owned()).at(offset)
}
fn line_end(bytes: &[u8], mut at: usize) -> usize {
    while at < bytes.len() && bytes[at] != b'\n' && bytes[at] != b'\r' {
        at += 1;
    }
    at
}
fn comment_end(bytes: &[u8], from: usize, start: usize) -> Result<usize> {
    // COMMENT_TEXT is every character up to the first `*/` (8.2.2.2).
    bytes[from..]
        .windows(2)
        .position(|pair| pair == b"*/")
        .map(|found| from + found + 2)
        .ok_or_else(|| bad("a comment or note is not closed by */", start))
}
/// A quoted name or string from its opening quote: printable characters and escape sequences.
fn quoted_end(source: &str, start: usize, quote: char) -> Result<usize> {
    let mut characters = source[start + 1..].char_indices();
    while let Some((at, character)) = characters.next() {
        let offset = start + 1 + at;
        if character == quote {
            return Ok(offset + 1);
        }
        if character == '\\' {
            match characters.next() {
                Some((_, '\'' | '"' | 'b' | 'f' | 't' | 'n' | '\\')) => {}
                _ => {
                    return Err(bad(
                        "an escape sequence is one of \\' \\\" \\b \\f \\t \\n \\\\",
                        offset,
                    ));
                }
            }
        } else if !printable(character) {
            return Err(bad(
                "a name or a string holds a character that is not printable; write it as an escape sequence",
                offset,
            ));
        }
    }
    Err(bad("a name or a string is not closed by its quote", start))
}
/// Tokenize `bytes`. `trivia` receives every interval that is no token, in order, so that tokens and
/// trivia together partition the input.
pub fn lex<'a>(
    bytes: &'a [u8],
    limits: &Limits,
    cancel: &dyn Cancellation,
    mut trivia: impl FnMut(Range<usize>, Trivia) -> Result<()>,
) -> Result<Lexed<'a>> {
    // The input is held; the token list and the bracket table are charged as they grow.
    let source = admit(bytes, limits, 1, cancel)?;
    if bytes.len() > u32::MAX as usize / 2 {
        return Err(Error::limit("SysML input offsets"));
    }
    let mut budget = Budget::new(limits, cancel, bytes.len() as u64)?;
    let (mut tokens, mut pair, mut open): (Vec<Token>, Vec<u32>, Vec<u32>) =
        (Vec::new(), Vec::new(), Vec::new());
    let mut at = 0;
    while at < bytes.len() {
        if tokens.len() % 4096 == 0 {
            check_cancel(cancel)?;
        }
        let (start, byte) = (at, bytes[at]);
        let kind = match byte {
            b' ' | b'\t' | b'\x0c' | b'\n' | b'\r' => {
                while at < bytes.len()
                    && matches!(bytes[at], b' ' | b'\t' | b'\x0c' | b'\n' | b'\r')
                {
                    at += 1;
                }
                trivia(start..at, Trivia::Space)?;
                continue;
            }
            b'/' if bytes[at..].starts_with(b"//*") => {
                at = comment_end(bytes, at + 3, start)?;
                trivia(start..at, Trivia::BlockNote)?;
                continue;
            }
            b'/' if bytes[at..].starts_with(b"//") => {
                at = line_end(bytes, at);
                trivia(start..at, Trivia::LineNote)?;
                continue;
            }
            b'/' if bytes[at..].starts_with(b"/*") => {
                at = comment_end(bytes, at + 2, start)?;
                Kind::Comment
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                while at < bytes.len() && (bytes[at].is_ascii_alphanumeric() || bytes[at] == b'_') {
                    at += 1;
                }
                if RESERVED.binary_search(&&source[start..at]).is_ok() {
                    Kind::Keyword
                } else {
                    Kind::Name
                }
            }
            b'0'..=b'9' => {
                while at < bytes.len() && bytes[at].is_ascii_digit() {
                    at += 1;
                }
                // EXPONENTIAL_VALUE only where digits follow the exponent mark; otherwise the digits are a DECIMAL_VALUE.
                let mut ahead = at;
                if ahead < bytes.len() && matches!(bytes[ahead], b'e' | b'E') {
                    ahead += 1;
                    if ahead < bytes.len() && matches!(bytes[ahead], b'+' | b'-') {
                        ahead += 1;
                    }
                    let digits = ahead;
                    while ahead < bytes.len() && bytes[ahead].is_ascii_digit() {
                        ahead += 1;
                    }
                    if ahead > digits {
                        at = ahead;
                    }
                }
                if at > start && source[start..at].contains(['e', 'E']) {
                    Kind::Exponential
                } else {
                    Kind::Decimal
                }
            }
            b'\'' => {
                at = quoted_end(source, start, '\'')?;
                Kind::Quoted
            }
            b'"' => {
                at = quoted_end(source, start, '"')?;
                Kind::String
            }
            _ => match SYMBOLS
                .iter()
                .find(|symbol| bytes[at..].starts_with(symbol.as_bytes()))
            {
                Some(symbol) => {
                    at += symbol.len();
                    Kind::Symbol
                }
                None => {
                    return Err(bad(
                        "a character that begins no token of the notation",
                        start,
                    ));
                }
            },
        };
        let index = tokens.len() as u32;
        let mut partner = u32::MAX;
        if kind == Kind::Symbol {
            match byte {
                b'(' | b'[' | b'{' => {
                    if open.len() as u64 >= limits.depth {
                        return Err(crate::source::exceeded(
                            "depth",
                            "SysML bracket depth",
                            open.len() as u64 + 1,
                            limits.depth,
                            regen_core::Quantity::Levels,
                        )
                        .at(start));
                    }
                    open.push(index);
                }
                b')' | b']' | b'}' => {
                    let opened = open.pop().ok_or_else(|| {
                        Error::invalid(
                            "sysml_unbalanced",
                            "a closing bracket has no opening bracket",
                        )
                        .at(start)
                    })?;
                    let expected = match bytes[tokens[opened as usize].start as usize] {
                        b'(' => b')',
                        b'[' => b']',
                        _ => b'}',
                    };
                    if byte != expected {
                        return Err(Error::invalid(
                            "sysml_unbalanced",
                            "a bracket is closed by another kind of bracket",
                        )
                        .at(start));
                    }
                    pair[opened as usize] = index;
                    partner = opened;
                }
                _ => {}
            }
        }
        // One token is one scalar: a name, a string or a documentation comment is copied whole into the view.
        budget.scalar(at - start, "SysML token")?;
        budget.push(
            &mut tokens,
            Token {
                kind,
                start: start as u32,
                end: at as u32,
            },
        )?;
        budget.push(&mut pair, partner)?;
    }
    if let Some(opened) = open.pop() {
        return Err(
            Error::invalid("sysml_unbalanced", "a bracket is not closed")
                .at(tokens[opened as usize].start as usize),
        );
    }
    Ok(Lexed {
        source,
        tokens,
        pair,
    })
}
/// The tokens `from..to` on one line: a space between two tokens except where the notation is
/// commonly written without one and joining them yields the same two tokens.
pub fn pretty(lexed: &Lexed<'_>, from: usize, to: usize) -> String {
    let mut out = String::with_capacity(lexed.span(from, to).len() + to - from);
    for index in from..to {
        let text = lexed.text(index);
        if index > from {
            let previous = lexed.text(index - 1);
            let word = |kind: Kind| kind != Kind::Symbol && kind != Kind::Comment;
            let (left, right) = (lexed.tokens[index - 1].kind, lexed.tokens[index].kind);
            // Tight only next to a word-like token or a bracket, so that no two symbols can merge into a third.
            let tight = (matches!(text, ";" | "," | ")" | "]" | "::" | ".")
                && (word(left) || matches!(previous, ")" | "]" | "*" | "**")))
                || (matches!(previous, "(" | "[" | "::" | "." | "#" | "@" | "<") && word(right))
                || (text == ">"
                    && previous != "<"
                    && word(left)
                    && index >= from + 2
                    && lexed.text(index - 2) == "<")
                || (previous == "::" && matches!(text, "*" | "**"));
            if !tight {
                out.push(' ');
            }
        }
        out.push_str(text);
    }
    out
}
