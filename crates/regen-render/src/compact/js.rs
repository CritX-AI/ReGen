// SPDX-License-Identifier: Apache-2.0
//! Script compaction: a tokenizer after the ECMAScript lexical grammar.
//!
//! Removed: comments (except `/*!` comments and comments containing
//! `@license`, `@preserve`, `@cc_on` or `sourceURL`), and whitespace between
//! two tokens that stay the same two tokens when joined; never between `<` and
//! `!`, `!` and `--`, or `-` or `--` and `>`. A run holding a line terminator
//! (or a removed comment holding one) becomes one line feed, which is removed
//! only where the two tokens stay apart and the pair belongs to a class where
//! no semicolon can be inserted: the previous token is one of
//! `{ ( [ , ; : ? . ?.` or an assignment or binary punctuator other than `++`
//! and `--`, or the next token is one of `} ) ] , ; : ? . ?.` or an
//! assignment, comparison or logical punctuator.
//!
//! Where a `/` may start a regular expression or be a division, depending on
//! how the program parses, the rest of its line is kept byte for byte, and the
//! rest of the file when that line holds a quote, a backtick or a comment
//! delimiter, or when the two readings leave the tokenizer in different states
//! at the end of the line. From an HTML-like comment (`<!--` anywhere, `-->`
//! first on a line) to the end of the file, every byte is kept. The output is
//! therefore right under both the script and the module goal.
//! A slash after a line end in an apparent division context can instead start
//! a statement after ASI (for example after `break label`). Without a parse,
//! keep the file unchanged and report the offset.
//!
//! Kept byte for byte: a gap that holds a kept comment, a hashbang, non-ASCII
//! whitespace, U+2028 or U+2029. Files kept unchanged: a comment naming a
//! source map, an unterminated string, template, comment or regular
//! expression, an unbalanced closing bracket, bytes that start no token, and
//! bytes that are not UTF-8.
use super::{
    Budget, Construct, Difference, DifferenceKind, Edits, Exhausted, Joined, Notes, Outcome,
    Replacement, Source, Unchanged, admit, contains, outcome,
};
use regen_core::contracts::Limits;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// An identifier or a reserved word.
    Name,
    /// `#name`.
    Private,
    Number,
    String,
    /// A template without substitutions.
    Template,
    /// `` `...${ ``
    TemplateHead,
    /// `}...${`
    TemplateMiddle,
    /// `` }...` ``
    TemplateTail,
    RegularExpression,
    Punctuator,
}

#[derive(Clone, Copy, Debug)]
struct Token {
    kind: Kind,
    start: usize,
    end: usize,
}

/// How a `/` reads after a token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slash {
    RegularExpression,
    Division,
    Uncertain,
}

/// What the tokenizer needs to know for the next token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Goal {
    /// A `/` starts a regular expression.
    regex: bool,
    /// A `}` continues a template.
    template: bool,
}

/// What the tokenizer found at one position.
#[derive(Clone, Copy, Debug)]
enum Lexed {
    Token(Token),
    /// `<!--`, or `-->` first on a line: an HTML-like comment in the classic
    /// reading.
    Marker,
    /// A comment starts here (only when two tokens are joined).
    Comment,
    Error(Unchanged),
}

/// The class of a non-ASCII code point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wide {
    Space,
    Line,
    Other,
}

/// The class and length of the code point at `i`, whose first byte is not ASCII.
fn wide<S: Source + ?Sized>(s: &S, i: usize) -> (Wide, usize) {
    let lead = s.at(i).unwrap_or(0);
    let length = match lead {
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF7 => 4,
        _ => 1,
    };
    let class = match (lead, s.at(i + 1), s.at(i + 2)) {
        (0xC2, Some(0xA0), _)
        | (0xE1, Some(0x9A), Some(0x80))
        | (0xE2, Some(0x80), Some(0x80..=0x8A | 0xAF))
        | (0xE2, Some(0x81), Some(0x9F))
        | (0xE3, Some(0x80), Some(0x80))
        | (0xEF, Some(0xBB), Some(0xBF)) => Wide::Space,
        (0xE2, Some(0x80), Some(0xA8 | 0xA9)) => Wide::Line,
        _ => Wide::Other,
    };
    (class, length)
}

fn is_line<S: Source + ?Sized>(s: &S, i: usize) -> bool {
    match s.at(i) {
        Some(b'\n' | b'\r') => true,
        Some(0xE2) => wide(s, i).0 == Wide::Line,
        _ => false,
    }
}

const fn is_digit(byte: Option<u8>) -> bool {
    matches!(byte, Some(b'0'..=b'9'))
}

fn starts_name<S: Source + ?Sized>(s: &S, i: usize) -> bool {
    match s.at(i) {
        Some(b'a'..=b'z' | b'A'..=b'Z' | b'$' | b'_' | b'\\') => true,
        Some(0x80..=0xFF) => wide(s, i).0 == Wide::Other,
        _ => false,
    }
}

/// The end of the name from `i`, or `None` for an escape that is not a
/// Unicode escape.
fn name<S: Source + ?Sized>(s: &S, mut i: usize) -> Option<usize> {
    loop {
        match s.at(i) {
            Some(b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'$' | b'_') => i += 1,
            Some(b'\\') => {
                if s.at(i + 1) != Some(b'u') {
                    return None;
                }
                i += 2;
                if s.at(i) == Some(b'{') {
                    i += 1;
                    let from = i;
                    while s.at(i).is_some_and(|b| b.is_ascii_hexdigit()) {
                        i += 1;
                    }
                    if i == from || s.at(i) != Some(b'}') {
                        return None;
                    }
                    i += 1;
                } else {
                    for _ in 0..4 {
                        if !s.at(i).is_some_and(|b| b.is_ascii_hexdigit()) {
                            return None;
                        }
                        i += 1;
                    }
                }
            }
            Some(0x80..=0xFF) => match wide(s, i) {
                (Wide::Other, length) => i += length,
                _ => return Some(i),
            },
            _ => return Some(i),
        }
    }
}

/// The end of the numeric literal from `i`, or `None` when a name or digit
/// follows it directly.
fn number<S: Source + ?Sized>(s: &S, i: usize) -> Option<usize> {
    let digits = |mut j: usize, radix: bool| {
        while s
            .at(j)
            .is_some_and(|b| b == b'_' || b.is_ascii_digit() || (radix && b.is_ascii_hexdigit()))
        {
            j += 1;
        }
        j
    };
    let mut j;
    if s.at(i) == Some(b'0') && matches!(s.at(i + 1), Some(b'x' | b'X' | b'o' | b'O' | b'b' | b'B'))
    {
        j = digits(i + 2, true);
        if s.at(j) == Some(b'n') {
            j += 1;
        }
    } else {
        let mut integer = true;
        j = digits(i, false);
        if s.at(j) == Some(b'.') {
            integer = false;
            j = digits(j + 1, false);
        }
        if matches!(s.at(j), Some(b'e' | b'E')) {
            let sign = usize::from(matches!(s.at(j + 1), Some(b'+' | b'-')));
            if is_digit(s.at(j + 1 + sign)) {
                integer = false;
                j = digits(j + 1 + sign, false);
            }
        }
        if integer && s.at(j) == Some(b'n') {
            j += 1;
        }
    }
    if starts_name(s, j) || is_digit(s.at(j)) {
        None
    } else {
        Some(j)
    }
}

fn string<S: Source + ?Sized>(s: &S, i: usize, quote: u8) -> Option<usize> {
    let mut j = i + 1;
    loop {
        match s.at(j)? {
            b if b == quote => return Some(j + 1),
            b'\n' | b'\r' => return None,
            b'\\' => {
                s.at(j + 1)?;
                j += if s.at(j + 1) == Some(b'\r') && s.at(j + 2) == Some(b'\n') {
                    3
                } else {
                    2
                };
            }
            _ => j += 1,
        }
    }
}

/// The end of a template part from the backtick or `}` at `i`, and whether it
/// ends with `${`.
fn template<S: Source + ?Sized>(s: &S, i: usize) -> Option<(usize, bool)> {
    let mut j = i + 1;
    loop {
        match s.at(j)? {
            b'`' => return Some((j + 1, false)),
            b'$' if s.at(j + 1) == Some(b'{') => return Some((j + 2, true)),
            b'\\' => {
                s.at(j + 1)?;
                j += 2;
            }
            _ => j += 1,
        }
    }
}

fn regular_expression<S: Source + ?Sized>(s: &S, i: usize) -> Option<usize> {
    let mut j = i + 1;
    let mut class = false;
    loop {
        if is_line(s, j) {
            return None;
        }
        match s.at(j)? {
            b'\\' => {
                if s.at(j + 1).is_none() || is_line(s, j + 1) {
                    return None;
                }
                j += 2;
            }
            b'[' => {
                class = true;
                j += 1;
            }
            b']' => {
                class = false;
                j += 1;
            }
            b'/' if !class => {
                j += 1;
                break;
            }
            _ => j += 1,
        }
    }
    loop {
        match s.at(j) {
            Some(b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'$' | b'_') => j += 1,
            Some(0x80..=0xFF) => match wide(s, j) {
                (Wide::Other, length) => j += length,
                _ => return Some(j),
            },
            _ => return Some(j),
        }
    }
}

/// The length of the punctuator at `i`, by longest match.
fn punctuator<S: Source + ?Sized>(s: &S, i: usize) -> Option<usize> {
    let (n1, n2, n3) = (s.at(i + 1), s.at(i + 2), s.at(i + 3));
    let doubled_or_assigned = |c| match (n1, n2) {
        (Some(a), Some(b'=')) if a == c => 3,
        (Some(a), _) if a == c => 2,
        (Some(b'='), _) => 2,
        _ => 1,
    };
    Some(match s.at(i)? {
        b'{' | b'(' | b')' | b'[' | b']' | b';' | b',' | b'~' | b':' | b'}' => 1,
        b'.' => {
            if n1 == Some(b'.') && n2 == Some(b'.') {
                3
            } else {
                1
            }
        }
        b'?' => match n1 {
            Some(b'?') => {
                if n2 == Some(b'=') {
                    3
                } else {
                    2
                }
            }
            Some(b'.') if !is_digit(n2) => 2,
            _ => 1,
        },
        b'<' => doubled_or_assigned(b'<'),
        b'>' => match (n1, n2, n3) {
            (Some(b'>'), Some(b'>'), Some(b'=')) => 4,
            (Some(b'>'), Some(b'>' | b'='), _) => 3,
            (Some(b'>' | b'='), _, _) => 2,
            _ => 1,
        },
        b'=' => match (n1, n2) {
            (Some(b'='), Some(b'=')) => 3,
            (Some(b'=' | b'>'), _) => 2,
            _ => 1,
        },
        b'!' => match (n1, n2) {
            (Some(b'='), Some(b'=')) => 3,
            (Some(b'='), _) => 2,
            _ => 1,
        },
        b'+' => 1 + usize::from(matches!(n1, Some(b'+' | b'='))),
        b'-' => 1 + usize::from(matches!(n1, Some(b'-' | b'='))),
        b'*' => doubled_or_assigned(b'*'),
        b'&' => doubled_or_assigned(b'&'),
        b'|' => doubled_or_assigned(b'|'),
        b'%' | b'^' | b'/' => 1 + usize::from(n1 == Some(b'=')),
        _ => return None,
    })
}

/// The token at `i`, where no whitespace or comment starts.
fn next<S: Source + ?Sized>(s: &S, i: usize, goal: Goal, line_start: bool) -> Lexed {
    let token = |kind, end| {
        Lexed::Token(Token {
            kind,
            start: i,
            end,
        })
    };
    let unterminated = |construct| {
        Lexed::Error(Unchanged::Unterminated {
            offset: i,
            construct,
        })
    };
    let unrecognized = Lexed::Error(Unchanged::Unrecognized { offset: i });
    let Some(c) = s.at(i) else {
        return unrecognized;
    };
    match c {
        b'<' if s.starts_with(i, b"<!--") => Lexed::Marker,
        b'-' if line_start && s.starts_with(i, b"-->") => Lexed::Marker,
        b'/' if matches!(s.at(i + 1), Some(b'/' | b'*')) => Lexed::Comment,
        b'"' | b'\'' => match string(s, i, c) {
            Some(end) => token(Kind::String, end),
            None => unterminated(Construct::String),
        },
        b'`' => match template(s, i) {
            Some((end, false)) => token(Kind::Template, end),
            Some((end, true)) => token(Kind::TemplateHead, end),
            None => unterminated(Construct::Template),
        },
        b'}' if goal.template => match template(s, i) {
            Some((end, false)) => token(Kind::TemplateTail, end),
            Some((end, true)) => token(Kind::TemplateMiddle, end),
            None => unterminated(Construct::Template),
        },
        b'/' if goal.regex => match regular_expression(s, i) {
            Some(end) => token(Kind::RegularExpression, end),
            None => unterminated(Construct::RegularExpression),
        },
        b'0'..=b'9' => number(s, i).map_or(unrecognized, |end| token(Kind::Number, end)),
        b'.' if is_digit(s.at(i + 1)) => {
            number(s, i).map_or(unrecognized, |end| token(Kind::Number, end))
        }
        b'#' => {
            if starts_name(s, i + 1) {
                name(s, i + 1).map_or(unrecognized, |end| token(Kind::Private, end))
            } else {
                unrecognized
            }
        }
        _ if starts_name(s, i) => name(s, i).map_or(unrecognized, |end| token(Kind::Name, end)),
        _ => punctuator(s, i).map_or(unrecognized, |length| token(Kind::Punctuator, i + length)),
    }
}

/// The whitespace and comments between two tokens.
#[derive(Clone, Copy, Debug)]
struct Gap {
    start: usize,
    end: usize,
    /// A line terminator, also one inside a comment.
    line: bool,
    /// Bytes that stay: a kept comment, a hashbang, non-ASCII whitespace,
    /// U+2028 or U+2029.
    kept: bool,
}

impl Gap {
    const fn is_empty(&self) -> bool {
        self.start == self.end
    }
    const fn len(&self) -> usize {
        self.end - self.start
    }
}

/// The end of the line from `i`: the next line terminator or the end.
fn line_end(input: &[u8], mut i: usize) -> usize {
    while i < input.len() && !is_line(input, i) {
        i += 1;
    }
    i
}

fn gap(input: &[u8], from: usize) -> Result<Gap, Unchanged> {
    let mut gap = Gap {
        start: from,
        end: from,
        line: false,
        kept: false,
    };
    // Most gaps are empty or one space before a token.
    let is_token = |byte: Option<&u8>| {
        byte.is_some_and(|b| {
            !matches!(
                b,
                b' ' | b'\t' | 0x0B | 0x0C | b'\n' | b'\r' | b'/' | b'#' | 0x80..
            )
        })
    };
    match input.get(from) {
        byte if is_token(byte) => return Ok(gap),
        Some(b' ') if is_token(input.get(from + 1)) => {
            gap.end = from + 1;
            return Ok(gap);
        }
        _ => {}
    }
    let mut j = from;
    loop {
        match input.at(j) {
            Some(b' ' | b'\t' | 0x0B | 0x0C) => j += 1,
            Some(b'\n' | b'\r') => {
                gap.line = true;
                j += 1;
            }
            Some(b'/') if input.at(j + 1) == Some(b'/') => {
                let (end, notes) = line_comment(input, j);
                comment(notes, j, &mut gap)?;
                j = end;
            }
            Some(b'/') if input.at(j + 1) == Some(b'*') => {
                let Some((end, line, notes)) = block_comment(input, j) else {
                    return Err(Unchanged::Unterminated {
                        offset: j,
                        construct: Construct::Comment,
                    });
                };
                comment(notes, j, &mut gap)?;
                gap.line |= line;
                j = end;
            }
            Some(b'#') if j == 0 && input.at(1) == Some(b'!') => {
                gap.kept = true;
                j = line_end(input, j);
            }
            Some(0x80..=0xFF) => match wide(input, j) {
                (Wide::Space, length) => {
                    gap.kept = true;
                    j += length;
                }
                (Wide::Line, length) => {
                    gap.kept = true;
                    gap.line = true;
                    j += length;
                }
                (Wide::Other, _) => break,
            },
            _ => break,
        }
    }
    gap.end = j;
    Ok(gap)
}

/// The end of the line comment at `start`, and its notes, in one pass.
fn line_comment(input: &[u8], start: usize) -> (usize, Notes) {
    let mut notes = Notes::default();
    let mut k = start;
    while let Some(&byte) = input.get(k) {
        match byte {
            b'\n' | b'\r' => break,
            0xE2 if is_line(input, k) => break,
            b'@' | b's' => notes.note(input.get(k..).unwrap_or_default()),
            _ => {}
        }
        k += 1;
    }
    (k, notes)
}

/// The end of the block comment at `start`, whether it holds a line
/// terminator, and its notes, in one pass; `None` when it is not closed.
fn block_comment(input: &[u8], start: usize) -> Option<(usize, bool, Notes)> {
    let mut notes = Notes {
        licence: input.get(start..)?.starts_with(b"/*!"),
        ..Notes::default()
    };
    let mut line = false;
    let mut k = start + 2;
    loop {
        match *input.get(k)? {
            b'*' if input.get(k + 1) == Some(&b'/') => return Some((k + 2, line, notes)),
            b'\n' | b'\r' => line = true,
            0xE2 if is_line(input, k) => line = true,
            b'@' | b's' => notes.note(input.get(k..).unwrap_or_default()),
            _ => {}
        }
        k += 1;
    }
}

fn comment(notes: Notes, offset: usize, gap: &mut Gap) -> Result<(), Unchanged> {
    if notes.source_map {
        return Err(Unchanged::SourceMap { offset });
    }
    gap.kept |= notes.licence || notes.script;
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Opened {
    /// A parenthesis, and whether a `/` after its `)` starts a regular
    /// expression (after `if`, `while`, `for`, `with` and `for await`).
    Paren(bool),
    Bracket,
    Brace,
    /// The byte offset of the backtick opening this template substitution.
    Template(u32),
}

/// What the previous token means for a `(` after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Head {
    /// The `(` opens no statement head.
    None,
    /// The `(` opens the head of `if`, `while`, `with` or `for await`.
    Statement,
    /// The keyword `for`: the `(` opens its head, and so does one after
    /// `for await`.
    For,
}

/// What the tokenizer carries from token to token.
#[derive(Clone, Debug, PartialEq, Eq)]
struct State {
    stack: Vec<Opened>,
    slash: Slash,
    head: Head,
    /// The previous token is `.` or `?.`: a name now is a property name.
    dot: bool,
    /// Only whitespace and comments since a line terminator or the start.
    line_start: bool,
}

impl State {
    const fn new() -> Self {
        Self {
            stack: Vec::new(),
            slash: Slash::RegularExpression,
            head: Head::None,
            dot: false,
            line_start: true,
        }
    }

    fn goal(&self) -> Goal {
        Goal {
            regex: self.slash == Slash::RegularExpression,
            template: matches!(self.stack.last(), Some(Opened::Template(_))),
        }
    }

    /// Follows `t`, whose bytes are `bytes`.
    fn advance(&mut self, t: Token, bytes: &[u8], budget: &mut Budget) -> Result<(), Stop> {
        let unbalanced = || Stop::Unchanged(Unchanged::Unbalanced { offset: t.start });
        let mut head = Head::None;
        self.slash = match t.kind {
            Kind::Name if self.dot => Slash::Division,
            Kind::Name => {
                head = match bytes {
                    _ if !matches!(bytes.first(), Some(b'f' | b'i' | b'w' | b'a')) => Head::None,
                    b"for" => Head::For,
                    b"if" | b"while" | b"with" => Head::Statement,
                    b"await" if self.head == Head::For => Head::Statement,
                    _ => Head::None,
                };
                word(bytes)
            }
            Kind::TemplateHead => {
                let opening = u32::try_from(t.start).map_err(|_overflow| Exhausted)?;
                budget.push(&mut self.stack, Opened::Template(opening))?;
                Slash::RegularExpression
            }
            Kind::TemplateMiddle => Slash::RegularExpression,
            Kind::TemplateTail => {
                self.stack.pop();
                Slash::Division
            }
            Kind::Private
            | Kind::Number
            | Kind::String
            | Kind::Template
            | Kind::RegularExpression => Slash::Division,
            Kind::Punctuator => match bytes {
                b"(" => {
                    budget.push(&mut self.stack, Opened::Paren(self.head != Head::None))?;
                    Slash::RegularExpression
                }
                b"[" => {
                    budget.push(&mut self.stack, Opened::Bracket)?;
                    Slash::RegularExpression
                }
                b"{" => {
                    budget.push(&mut self.stack, Opened::Brace)?;
                    Slash::RegularExpression
                }
                b")" => match self.stack.pop() {
                    Some(Opened::Paren(true)) => Slash::RegularExpression,
                    Some(Opened::Paren(false)) => Slash::Division,
                    _ => return Err(unbalanced()),
                },
                b"]" => match self.stack.pop() {
                    Some(Opened::Bracket) => Slash::Division,
                    _ => return Err(unbalanced()),
                },
                b"}" => match self.stack.pop() {
                    Some(Opened::Brace) => Slash::Uncertain,
                    _ => return Err(unbalanced()),
                },
                b"++" | b"--" => Slash::Uncertain,
                _ => Slash::RegularExpression,
            },
        };
        self.dot = t.kind == Kind::Punctuator && matches!(bytes, b"." | b"?.");
        self.head = head;
        self.line_start = false;
        Ok(())
    }
}

/// How a `/` reads after a name that is not a property name.
fn word(bytes: &[u8]) -> Slash {
    let (regex, uncertain): (&[&[u8]], &[&[u8]]) = match bytes.first() {
        Some(b'a') => (&[], &[b"await", b"async"]),
        Some(b'b') => (&[b"break"], &[]),
        Some(b'c') => (&[b"case", b"continue", b"catch", b"class", b"const"], &[]),
        Some(b'd') => (&[b"debugger", b"default", b"delete", b"do"], &[]),
        Some(b'e') => (&[b"else", b"extends", b"export", b"enum"], &[]),
        Some(b'f') => (&[b"for", b"function", b"finally"], &[]),
        Some(b'g') => (&[], &[b"get"]),
        Some(b'i') => (&[b"in", b"instanceof", b"if", b"import"], &[]),
        Some(b'l') => (&[], &[b"let"]),
        Some(b'n') => (&[b"new"], &[]),
        Some(b'o') => (&[], &[b"of"]),
        Some(b'r') => (&[b"return"], &[]),
        Some(b's') => (&[b"switch"], &[b"set", b"static"]),
        Some(b't') => (&[b"throw", b"typeof", b"try"], &[]),
        Some(b'v') => (&[b"void", b"var"], &[]),
        Some(b'w') => (&[b"while", b"with"], &[]),
        Some(b'y') => (&[], &[b"yield"]),
        _ => return Slash::Division,
    };
    if regex.contains(&bytes) {
        Slash::RegularExpression
    } else if uncertain.contains(&bytes) {
        Slash::Uncertain
    } else {
        Slash::Division
    }
}

enum Stop {
    Unchanged(Unchanged),
    Exhausted,
}

impl From<Exhausted> for Stop {
    fn from(_: Exhausted) -> Self {
        Self::Exhausted
    }
}

impl From<Unchanged> for Stop {
    fn from(reason: Unchanged) -> Self {
        Self::Unchanged(reason)
    }
}

/// What one step of the scanner found after its gap; the scanner holds the
/// gap and what follows it until the next step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Token,
    /// The rest of a line after a `/` of uncertain reading, kept byte for byte
    /// (`Scanner::kept`).
    Line,
    /// Everything from `Scanner::kept.0` to the end, kept byte for byte.
    Rest,
    End,
}

/// How one reading of an uncertain line ends.
enum Reading {
    Ends(State),
    /// The reading is not a program in any goal.
    Invalid,
    /// The reading meets another uncertain `/` or an HTML-like comment.
    Unknown,
}

struct Scanner<'a> {
    input: &'a [u8],
    at: usize,
    state: State,
    /// The gap of the last step.
    gap: Gap,
    /// The token of the last step and its goal.
    token: Token,
    goal: Goal,
    /// The kept region of the last step: a line's start and end, or the
    /// start of the rest of the file.
    kept: (usize, usize),
}

impl<'a> Scanner<'a> {
    const fn new(input: &'a [u8]) -> Self {
        Self {
            input,
            at: 0,
            state: State::new(),
            gap: Gap {
                start: 0,
                end: 0,
                line: false,
                kept: false,
            },
            token: Token {
                kind: Kind::Punctuator,
                start: 0,
                end: 0,
            },
            goal: Goal {
                regex: true,
                template: false,
            },
            kept: (0, 0),
        }
    }

    fn step(&mut self, budget: &mut Budget) -> Result<Step, Stop> {
        self.gap = gap(self.input, self.at)?;
        self.at = self.gap.end;
        if self.gap.line {
            self.state.line_start = true;
        }
        if self.at >= self.input.len() {
            if let Some(offset) = self.template_opening() {
                return Err(Unchanged::Unterminated {
                    offset,
                    construct: Construct::Template,
                }
                .into());
            }
            return Ok(Step::End);
        }
        if self.input.at(self.at) == Some(b'/') {
            match self.state.slash {
                Slash::Division if self.gap.line => {
                    return Err(Unchanged::UncertainReading { offset: self.at }.into());
                }
                Slash::Uncertain => return self.uncertain(budget),
                _ => {}
            }
        }
        self.goal = self.state.goal();
        match next(self.input, self.at, self.goal, self.state.line_start) {
            Lexed::Token(t) => {
                let bytes = self.input.get(t.start..t.end).unwrap_or_default();
                self.state.advance(t, bytes, budget)?;
                self.at = t.end;
                self.token = t;
                Ok(Step::Token)
            }
            Lexed::Marker => self.rest(self.at),
            Lexed::Comment => Err(Stop::Unchanged(Unchanged::Unrecognized { offset: self.at })),
            Lexed::Error(Unchanged::Unterminated {
                construct: Construct::Template,
                ..
            }) if self.goal.template && self.input.at(self.at) == Some(b'}') => {
                Err(Unchanged::Unterminated {
                    offset: self.template_opening().unwrap_or(self.at),
                    construct: Construct::Template,
                }
                .into())
            }
            Lexed::Error(reason) => Err(Stop::Unchanged(reason)),
        }
    }

    fn template_opening(&self) -> Option<usize> {
        self.state
            .stack
            .iter()
            .rev()
            .find_map(|opened| match opened {
                Opened::Template(offset) => Some(*offset as usize),
                _ => None,
            })
    }

    /// A `/` that may start a regular expression or be a division.
    fn uncertain(&mut self, budget: &mut Budget) -> Result<Step, Stop> {
        let start = self.at;
        let end = line_end(self.input, start);
        let rest = self.input.get(start..end).unwrap_or_default();
        let marked = rest.iter().any(|b| matches!(b, b'\'' | b'"' | b'`'))
            || [b"/*".as_slice(), b"*/", b"<!--", b"-->"]
                .iter()
                .any(|needle| contains(rest, needle));
        let resolved = if marked {
            None
        } else {
            let regex = self.read_line(start, end, Slash::RegularExpression, budget)?;
            let division = self.read_line(start, end, Slash::Division, budget)?;
            match (regex, division) {
                (Reading::Ends(a), Reading::Ends(b)) if a == b => Some(a),
                (Reading::Ends(state), Reading::Invalid)
                | (Reading::Invalid, Reading::Ends(state)) => Some(state),
                _ => None,
            }
        };
        if let Some(mut state) = resolved {
            state.stack = std::mem::take(&mut self.state.stack);
            self.state = state;
            self.at = end;
            self.kept = (start, end);
            Ok(Step::Line)
        } else {
            self.rest(start)
        }
    }

    /// Everything from `start` on stays; a source map named there still
    /// keeps the whole file unchanged.
    fn rest(&mut self, start: usize) -> Result<Step, Stop> {
        let rest = self.input.get(start..).unwrap_or_default();
        if let Some(offset) = rest
            .windows(b"sourceMappingURL".len())
            .position(|window| window == b"sourceMappingURL")
        {
            return Err(Stop::Unchanged(Unchanged::SourceMap {
                offset: start + offset,
            }));
        }
        if self.template_opening().is_some() {
            return Err(Unchanged::UncertainReading { offset: start }.into());
        }
        self.at = self.input.len();
        self.kept = (start, self.input.len());
        Ok(Step::Rest)
    }

    /// Reads the line from `start` to `end` with the given reading of its
    /// first `/`.
    fn read_line(
        &self,
        start: usize,
        end: usize,
        slash: Slash,
        budget: &Budget,
    ) -> Result<Reading, Stop> {
        // The first slash establishes the local context. Only inspect frames
        // opened on this line. If it needs an outer frame or leaves new frames
        // open, keep the suffix instead of copying the enclosing stack.
        let mut state = State {
            slash,
            ..State::new()
        };
        let mut scratch = Budget::new(budget.left);
        let line = self.input.get(..end).unwrap_or_default();
        let mut at = start;
        loop {
            let Ok(gap) = gap(line, at) else {
                return Ok(Reading::Unknown);
            };
            at = gap.end;
            if at >= end {
                return Ok(if state.stack.is_empty() {
                    state.stack = Vec::new();
                    Reading::Ends(state)
                } else {
                    Reading::Unknown
                });
            }
            if state.stack.is_empty() && matches!(line.at(at), Some(b'}' | b')' | b']')) {
                return Ok(Reading::Unknown);
            }
            if self.input.at(at) == Some(b'/') && state.slash == Slash::Uncertain {
                return Ok(Reading::Unknown);
            }
            match next(line, at, state.goal(), false) {
                Lexed::Token(t) if t.end <= end => {
                    let bytes = self.input.get(t.start..t.end).unwrap_or_default();
                    match state.advance(t, bytes, &mut scratch) {
                        Ok(()) => at = t.end,
                        Err(Stop::Exhausted) => return Err(Stop::Exhausted),
                        Err(Stop::Unchanged(_)) => return Ok(Reading::Invalid),
                    }
                }
                Lexed::Error(_) => return Ok(Reading::Invalid),
                _ => return Ok(Reading::Unknown),
            }
        }
    }
}

/// A neighbour of a gap.
#[derive(Clone, Copy, Debug)]
enum Side {
    Token(Token, Goal),
    /// A line kept byte for byte.
    Kept,
}

/// Whether two tokens stay the same two tokens when nothing separates them.
fn apart(
    input: &[u8],
    (first, first_goal): (Token, Goal),
    (second, second_goal): (Token, Goal),
) -> bool {
    let first_bytes = input.get(first.start..first.end).unwrap_or_default();
    let second_bytes = input.get(second.start..second.end).unwrap_or_default();
    // A closed token never grows, no token grows into a quote, a backtick or
    // a bracket, and no token reads backwards.
    if matches!(
        first.kind,
        Kind::String | Kind::Template | Kind::TemplateTail
    ) || matches!(
        second.kind,
        Kind::String | Kind::Template | Kind::TemplateHead
    ) || (first.kind == Kind::Punctuator
        && matches!(
            first_bytes,
            b"(" | b")" | b"[" | b"]" | b"{" | b"}" | b";" | b"," | b"~" | b":"
        ))
        || matches!(
            second_bytes.first(),
            Some(b'(' | b')' | b'[' | b']' | b'{' | b'}' | b';' | b',' | b'~')
        )
    {
        return true;
    }
    // Name characters never join punctuator characters; two names, or two
    // numbers, always run together.
    let word = |kind| matches!(kind, Kind::Name | Kind::Private);
    match (first.kind, second.kind) {
        (a, b) if word(a) && word(b) => return false,
        (Kind::Number, Kind::Number | Kind::Name | Kind::Private) => return false,
        (a, Kind::Punctuator) | (Kind::Punctuator, a) if word(a) => return true,
        _ => {}
    }
    let joined = Joined {
        first: first_bytes,
        second: second_bytes,
    };
    let total = first_bytes.len() + second_bytes.len();
    matches!(next(&joined, 0, first_goal, false), Lexed::Token(t) if t.kind == first.kind && t.end == first_bytes.len())
        && matches!(next(&joined, first_bytes.len(), second_goal, false), Lexed::Token(t) if t.kind == second.kind && t.end == total)
}

/// Pairs that never lose the whitespace between them, so that no `<!--` or
/// `-->` can form.
fn forbidden(first: &[u8], second: &[u8]) -> bool {
    (first == b"<" && second.starts_with(b"!"))
        || (first == b"!" && second.starts_with(b"--"))
        || (matches!(first, b"-" | b"--") && second.starts_with(b">"))
}

const ASSIGNMENT: [&[u8]; 16] = [
    b"=", b"+=", b"-=", b"*=", b"/=", b"%=", b"**=", b"<<=", b">>=", b">>>=", b"&=", b"|=", b"^=",
    b"&&=", b"||=", b"??=",
];
const BINARY: [&[u8]; 23] = [
    b"+", b"-", b"*", b"/", b"%", b"**", b"<<", b">>", b">>>", b"<", b">", b"<=", b">=", b"==",
    b"!=", b"===", b"!==", b"&", b"|", b"^", b"&&", b"||", b"??",
];
const COMPARISON_OR_LOGICAL: [&[u8]; 11] = [
    b"<", b">", b"<=", b">=", b"==", b"!=", b"===", b"!==", b"&&", b"||", b"??",
];

/// The line-end classes: a line feed between these two tokens is removed
/// when they stay apart: no restricted production crosses such a pair and
/// inserting a semicolon there is invalid, redundant, or an empty statement.
fn line_free(first: Token, first_bytes: &[u8], second: Token, second_bytes: &[u8]) -> bool {
    let after = first.kind == Kind::Punctuator
        && (matches!(
            first_bytes,
            b"{" | b"(" | b"[" | b"," | b";" | b":" | b"?" | b"." | b"?."
        ) || ASSIGNMENT.contains(&first_bytes)
            || BINARY.contains(&first_bytes));
    let before = second.kind == Kind::Punctuator
        && (matches!(
            second_bytes,
            b"}" | b")" | b"]" | b"," | b";" | b":" | b"?" | b"." | b"?."
        ) || ASSIGNMENT.contains(&second_bytes)
            || COMPARISON_OR_LOGICAL.contains(&second_bytes));
    after || before
}

/// Compacts a script.
#[must_use]
pub fn compact(input: &[u8], limits: &Limits) -> Outcome {
    if let Err(reason) = admit(input, limits) {
        return Outcome::Unchanged(reason);
    }
    let mut budget = Budget::new(limits.memory_bytes / 4);
    let mut edits = Edits::with_capacity(&mut budget, input.len() / 8);
    match run(input, &mut budget, &mut edits) {
        Ok(()) => outcome(input, edits, budget),
        Err(Stop::Unchanged(reason)) => Outcome::Unchanged(reason),
        Err(Stop::Exhausted) => Outcome::Unchanged(Unchanged::MemoryBound {
            allowed: budget.allowed(),
        }),
    }
}

fn run(input: &[u8], budget: &mut Budget, edits: &mut Edits) -> Result<(), Stop> {
    let mut scanner = Scanner::new(input);
    let mut previous: Option<Side> = None;
    loop {
        let found = scanner.step(budget)?;
        let gap = scanner.gap;
        match found {
            Step::End => {
                if !gap.is_empty() && !gap.kept {
                    edits.push(budget, gap.start..gap.end, Replacement::Nothing, false)?;
                }
                return Ok(());
            }
            Step::Rest => return Ok(()),
            Step::Line => {
                gap_edit(input, budget, edits, gap, previous, Side::Kept)?;
                previous = Some(Side::Kept);
            }
            Step::Token => {
                let next = Side::Token(scanner.token, scanner.goal);
                gap_edit(input, budget, edits, gap, previous, next)?;
                previous = Some(next);
            }
        }
    }
}

/// Whether the gap between two neighbours may go entirely.
fn removable(input: &[u8], gap: Gap, previous: Side, next: Side) -> bool {
    let (Side::Token(first, first_goal), Side::Token(second, second_goal)) = (previous, next)
    else {
        return false;
    };
    if !apart(input, (first, first_goal), (second, second_goal)) {
        return false;
    }
    if first.kind != Kind::Punctuator && second.kind != Kind::Punctuator {
        // Neither the forbidden pairs nor the line-end classes apply.
        return !gap.line;
    }
    let first_bytes = input.get(first.start..first.end).unwrap_or_default();
    let second_bytes = input.get(second.start..second.end).unwrap_or_default();
    // Two separate joins must not turn three dots into the spread punctuator.
    if first_bytes == b"." && second_bytes == b"." {
        return false;
    }
    !forbidden(first_bytes, second_bytes)
        && (!gap.line || line_free(first, first_bytes, second, second_bytes))
}

fn gap_edit(
    input: &[u8],
    budget: &mut Budget,
    edits: &mut Edits,
    gap: Gap,
    previous: Option<Side>,
    next: Side,
) -> Result<(), Exhausted> {
    if gap.is_empty() || gap.kept {
        return Ok(());
    }
    let range = gap.start..gap.end;
    let Some(previous) = previous else {
        return edits.push(budget, range, Replacement::Nothing, false);
    };
    if removable(input, gap, previous, next) {
        edits.push(budget, range, Replacement::Nothing, false)
    } else if gap.len() > 1 {
        let replacement = if gap.line {
            Replacement::LineFeed
        } else {
            Replacement::Space
        };
        edits.push(budget, range, replacement, false)
    } else {
        Ok(())
    }
}

/// Decides whether `output` is `input` with only the removals and shortenings
/// of the script rules, re-tokenized under the classic reading with HTML-like
/// comments: equal tokens in kind and bytes; for every adjacent pair a line
/// terminator between them in the output exactly where there was one in the
/// input, except for the pairs of the line-end classes. Opaque lines and
/// suffixes are checked by byte equality, not token equivalence.
///
/// # Errors
///
/// The first difference outside the relation.
pub fn check(input: &[u8], output: &[u8], limits: &Limits) -> Result<(), Difference> {
    if input == output {
        return Ok(());
    }
    let differ = |input, output, kind| Difference {
        input,
        output,
        kind,
    };
    if output.len() > input.len() {
        return Err(differ(0, 0, DifferenceKind::Longer));
    }
    if admit(input, limits).is_err() {
        return Err(differ(0, 0, DifferenceKind::Unreadable));
    }
    if let Err(error) = std::str::from_utf8(output) {
        return Err(differ(0, error.valid_up_to(), DifferenceKind::Unreadable));
    }
    // Neither stream borrows a lexical goal or a bracket stack from the other.
    let mut budget = Budget::new(limits.memory_bytes / 8);
    let mut scan = Scanner::new(input);
    let mut candidate = Scanner::new(output);
    let mut previous: Option<Side> = None;
    loop {
        let (at_in, at_out) = (scan.at, candidate.at);
        let failure = |stop| match stop {
            Stop::Exhausted => differ(at_in, at_out, DifferenceKind::MemoryBound),
            Stop::Unchanged(_) => differ(at_in, at_out, DifferenceKind::Unreadable),
        };
        let found = scan.step(&mut budget).map_err(failure)?;
        let other = candidate.step(&mut budget).map_err(failure)?;
        let (gap_in, gap_out) = (scan.gap, candidate.gap);
        if found != other {
            return Err(differ(gap_in.end, gap_out.end, DifferenceKind::Token));
        }
        let gaps = |next: Option<Side>| {
            gap_check(input, output, gap_in, gap_out, previous, next)
                .map_err(|kind| differ(gap_in.start, gap_out.start, kind))
        };
        let (start_in, end_in) = scan.kept;
        match found {
            Step::End => return gaps(None),
            Step::Rest => {
                let same = input.get(gap_in.start..) == output.get(gap_out.start..);
                return if same {
                    Ok(())
                } else {
                    Err(differ(
                        gap_in.start,
                        gap_out.start,
                        DifferenceKind::Verbatim,
                    ))
                };
            }
            Step::Line => {
                gaps(Some(Side::Kept))?;
                let (start_out, end_out) = candidate.kept;
                if input.get(start_in..end_in) != output.get(start_out..end_out) {
                    return Err(differ(start_in, start_out, DifferenceKind::Verbatim));
                }
                previous = Some(Side::Kept);
            }
            Step::Token => {
                let t_in = scan.token;
                let t_out = candidate.token;
                if t_in.kind != t_out.kind
                    || input.get(t_in.start..t_in.end) != output.get(t_out.start..t_out.end)
                {
                    return Err(differ(t_in.start, gap_out.end, DifferenceKind::Token));
                }
                let next = Side::Token(t_in, scan.goal);
                gaps(Some(next))?;
                previous = Some(next);
            }
        }
    }
}

/// Checks the output gap against the input gap between `previous` and `next`
/// (`None`: the start or the end of the file).
fn gap_check(
    input: &[u8],
    output: &[u8],
    gap_in: Gap,
    gap_out: Gap,
    previous: Option<Side>,
    next: Option<Side>,
) -> Result<(), DifferenceKind> {
    let bytes_out = output.get(gap_out.start..gap_out.end).unwrap_or_default();
    if input.get(gap_in.start..gap_in.end) == Some(bytes_out) {
        return Ok(());
    }
    if gap_in.kept {
        return Err(DifferenceKind::Verbatim);
    }
    if gap_out.len() >= gap_in.len() {
        return Err(DifferenceKind::Whitespace);
    }
    let (Some(previous), Some(next)) = (previous, next) else {
        return if bytes_out.is_empty() {
            Ok(())
        } else {
            Err(DifferenceKind::Whitespace)
        };
    };
    match bytes_out {
        b"" => {
            let (Side::Token(first, _), Side::Token(second, _)) = (previous, next) else {
                return Err(DifferenceKind::Whitespace);
            };
            let first_bytes = input.get(first.start..first.end).unwrap_or_default();
            let second_bytes = input.get(second.start..second.end).unwrap_or_default();
            if forbidden(first_bytes, second_bytes) {
                Err(DifferenceKind::Whitespace)
            } else if gap_in.line && !line_free(first, first_bytes, second, second_bytes) {
                Err(DifferenceKind::LineTerminator)
            } else {
                Ok(())
            }
        }
        b"\n" if gap_in.line => Ok(()),
        b" " if !gap_in.line => Ok(()),
        _ => Err(DifferenceKind::LineTerminator),
    }
}
