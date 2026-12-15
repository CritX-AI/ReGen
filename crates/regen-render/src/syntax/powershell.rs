// SPDX-License-Identifier: Apache-2.0
use super::{
    Class, MAX_DEPTH, MAX_SPANS, Sink, at, blank, char_end, find, line_end, listed, shell_path,
    skip, starts, word, word_start,
};

const KEYWORDS: &[&str] = &[
    "begin",
    "break",
    "catch",
    "class",
    "clean",
    "continue",
    "data",
    "do",
    "dynamicparam",
    "else",
    "elseif",
    "end",
    "enum",
    "exit",
    "filter",
    "finally",
    "for",
    "foreach",
    "from",
    "function",
    "if",
    "in",
    "param",
    "process",
    "return",
    "switch",
    "throw",
    "trap",
    "try",
    "until",
    "using",
    "while",
    "workflow",
];
const OPERATORS: &[&str] = &[
    "and", "or", "xor", "not", "band", "bor", "bxor", "bnot", "shl", "shr", "as", "is", "isnot",
    "join", "f",
];
// Comparison and string operators also accept an explicit case choice, e.g. -ceq or -imatch.
const COMPARISONS: &[&str] = &[
    "eq",
    "ne",
    "lt",
    "le",
    "gt",
    "ge",
    "like",
    "notlike",
    "match",
    "notmatch",
    "contains",
    "notcontains",
    "in",
    "notin",
    "replace",
    "split",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Command,
    Argument,
    Expression,
    Key,
    Member,
    Quoted { delimiter: u8, here: bool },
}

/// Parentheses, script blocks and quotes resume their surrounding context. In
/// particular, `$(...)` inside a double-quoted string reads as code again.
struct Lexer {
    mode: Mode,
    // Each frame remembers the outer mode and whether it opened a hashtable.
    resume: Vec<(Mode, bool)>,
}

pub(super) fn lex(sink: &mut Sink<'_>) {
    let mut lexer = Lexer {
        mode: Mode::Command,
        resume: Vec::new(),
    };
    let mut pos = 0;
    while pos < sink.source.len() && sink.spans <= MAX_SPANS {
        let (class, end) = match lexer.mode {
            Mode::Quoted { delimiter, here } => lexer.quoted(sink.source, pos, delimiter, here),
            _ => lexer.code(sink.source, pos),
        };
        sink.emit(class, end);
        pos = end;
    }
}

type Token = (Option<Class>, usize);

impl Lexer {
    fn value(&mut self) {
        if matches!(self.mode, Mode::Command | Mode::Key | Mode::Member) {
            self.mode = Mode::Expression;
        }
    }

    fn open(&mut self, mode: Mode) {
        self.value();
        if self.resume.len() < MAX_DEPTH {
            self.resume.push((self.mode, mode == Mode::Key));
        }
        self.mode = mode;
    }

    fn close(&mut self) {
        self.mode = self
            .resume
            .pop()
            .map_or(Mode::Expression, |(outer, _)| outer);
    }

    fn code(&mut self, source: &str, pos: usize) -> Token {
        let bytes = source.as_bytes();
        let byte = at(bytes, pos);
        let next = at(bytes, pos + 1);
        match byte {
            b'\n' | b';' => {
                self.mode = if matches!(self.resume.last(), Some((_, true))) {
                    Mode::Key
                } else {
                    Mode::Command
                };
                (None, pos + 1)
            }
            b' ' | b'\t' | b'\r' => (None, skip(bytes, pos, |b| blank(b) || b == b'\r')),
            b'#' => (Some(Class::Comment), line_end(bytes, pos)),
            b'<' if next == b'#' => (
                Some(Class::Comment),
                find(bytes, pos + 2, b"#>").map_or(bytes.len(), |end| end + 2),
            ),
            b'`' => escape(source, pos),
            b'$' => self.dollar(source, pos),
            b'@' if next == b'{' => {
                self.open(Mode::Key);
                (None, pos + 2)
            }
            b'@' if matches!(next, b'\'' | b'"') => {
                self.open(Mode::Quoted {
                    delimiter: next,
                    here: true,
                });
                (Some(Class::Str), pos + 2)
            }
            b'\'' | b'"' => {
                self.open(Mode::Quoted {
                    delimiter: byte,
                    here: false,
                });
                (Some(Class::Str), pos + 1)
            }
            b'(' | b'{' => {
                self.open(Mode::Command);
                (None, pos + 1)
            }
            b')' | b'}' => {
                self.close();
                (None, pos + 1)
            }
            b'[' if word_start(next) => {
                let end = skip(bytes, pos + 1, |b| word(b) || b == b'.');
                let end = end + 2 * usize::from(starts(bytes, end, b"[]"));
                self.value();
                if at(bytes, end) == b']' {
                    (Some(Class::Type), end + 1)
                } else {
                    (None, pos + 1)
                }
            }
            b'=' if self.mode == Mode::Argument => (None, pos + 1),
            b'|' | b'&' | b'=' => {
                self.mode = Mode::Command;
                (Some(Class::Op), pos + 1)
            }
            b':' if next == b':' => {
                self.mode = Mode::Member;
                (Some(Class::Op), pos + 2)
            }
            b'.' if next == b'.' && self.mode == Mode::Expression => (Some(Class::Op), pos + 2),
            b'.' if word_start(next) && pos > 0 && !at(bytes, pos - 1).is_ascii_whitespace() => {
                self.mode = Mode::Member;
                (Some(Class::Op), pos + 1)
            }
            b'-' if word_start(next) || (next == b'-' && word_start(at(bytes, pos + 2))) => {
                self.dash(source, pos)
            }
            b'+' | b'-' | b'*' | b'/' | b'%' | b'!' | b'<' | b'>' | b'?' | b':' => {
                self.value();
                (Some(Class::Op), pos + 1)
            }
            b'0'..=b'9' => {
                self.value();
                let end = skip(bytes, pos, |b| b.is_ascii_alphanumeric());
                let fraction = at(bytes, end) == b'.' && at(bytes, end + 1).is_ascii_digit();
                let end = if fraction {
                    skip(bytes, end + 1, |b| b.is_ascii_digit())
                } else {
                    end
                };
                (Some(Class::Num), end)
            }
            _ if word_start(byte) || matches!(byte, b'.' | b'\\' | b'~') => self.name(source, pos),
            _ => (None, pos + 1),
        }
    }

    fn name(&mut self, source: &str, pos: usize) -> Token {
        let bytes = source.as_bytes();
        if self.mode == Mode::Member && word_start(at(bytes, pos)) {
            let end = skip(bytes, pos, word);
            self.value();
            let method = at(bytes, end) == b'(';
            return (Some(if method { Class::Fn } else { Class::Attr }), end);
        }
        let end = skip(bytes, pos, |b| word(b) || b"-.\\/:~".contains(&b));
        let text = source.get(pos..end).unwrap_or_default();
        let class = if self.mode == Mode::Key {
            self.mode = Mode::Expression;
            Some(Class::Key)
        } else if self.mode != Mode::Argument && listed(KEYWORDS, text, true) {
            self.mode = Mode::Command;
            Some(Class::Kw)
        } else if self.mode == Mode::Command {
            self.mode = Mode::Argument;
            Some(Class::Fn)
        } else if text.contains('\\') || shell_path(text) {
            Some(Class::Path)
        } else {
            None
        };
        (class, end)
    }

    fn dash(&mut self, source: &str, pos: usize) -> Token {
        let bytes = source.as_bytes();
        let end = skip(bytes, pos + 1, |b| word(b) || b == b'-');
        let name = source.get(pos + 1..end).unwrap_or_default();
        let op = self.mode != Mode::Argument
            && (listed(OPERATORS, name, true)
                || listed(COMPARISONS, name, true)
                || name
                    .strip_prefix(['c', 'C', 'i', 'I'])
                    .is_some_and(|comparison| listed(COMPARISONS, comparison, true)));
        if !op && self.mode == Mode::Command {
            self.mode = Mode::Argument;
        }
        (Some(if op { Class::Op } else { Class::Flag }), end)
    }

    fn dollar(&mut self, source: &str, pos: usize) -> Token {
        let bytes = source.as_bytes();
        let end = match at(bytes, pos + 1) {
            b'(' => {
                self.open(Mode::Command);
                return (None, pos + 2);
            }
            b'{' => find(bytes, pos + 2, b"}").map_or(bytes.len(), |end| end + 1),
            b'?' | b'^' | b'$' => pos + 2,
            first if word(first) => {
                let end = skip(bytes, pos + 1, word);
                if at(bytes, end) == b':' && word(at(bytes, end + 1)) {
                    skip(bytes, end + 1, word)
                } else {
                    end
                }
            }
            _ => {
                let quoted = matches!(self.mode, Mode::Quoted { .. });
                return (quoted.then_some(Class::Str), pos + 1);
            }
        };
        self.value();
        let name = source.get(pos..end).unwrap_or_default();
        let literal = listed(&["$true", "$false", "$null"], name, true);
        (Some(if literal { Class::Lit } else { Class::Var }), end)
    }

    fn quoted(&mut self, source: &str, pos: usize, delimiter: u8, here: bool) -> Token {
        let bytes = source.as_bytes();
        let expandable = delimiter == b'"';
        let byte = at(bytes, pos);
        if byte == delimiter {
            let next = at(bytes, pos + 1);
            if here {
                if next == b'@' && at(bytes, pos - 1) == b'\n' {
                    self.close();
                    return (Some(Class::Str), pos + 2);
                }
            } else if next == delimiter {
                return (Some(Class::Esc), pos + 2);
            } else {
                self.close();
                return (Some(Class::Str), pos + 1);
            }
        } else if expandable && byte == b'`' {
            return escape(source, pos);
        } else if expandable && byte == b'$' {
            return self.dollar(source, pos);
        }
        let end = skip(bytes, pos + 1, |b| {
            b != delimiter && !(expandable && matches!(b, b'`' | b'$'))
        });
        (Some(Class::Str), end)
    }
}

fn escape(source: &str, pos: usize) -> Token {
    let end = if starts(source.as_bytes(), pos + 1, b"\r\n") {
        pos + 3
    } else {
        char_end(source, pos + 1)
    };
    (Some(Class::Esc), end)
}
