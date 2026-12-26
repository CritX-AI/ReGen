// SPDX-License-Identifier: Apache-2.0
//! Deterministic syntax classes for reading views of code.
//!
//! One hand-written, stateful tokenizer per language gives each lexeme its class
//! from where it stands: a JSON string is a key before its colon and a value
//! elsewhere; the first word of a shell command is its name. The emitted text
//! nodes, concatenated, are the source escaped once. Nothing is trimmed,
//! reordered or dropped; text a tokenizer cannot place keeps its position as
//! `tk-err`. This is presentation only: it validates, parses and executes nothing.

mod powershell;

/// The shared token palette for the classes below: a host links it and sets the
/// seven `--tk-*` colours it names.
pub const STYLESHEET: &str = include_str!("syntax/tokens.css");

/// Larger sources stay plain text.
pub const MAX_SOURCE_BYTES: usize = 131_072;
/// Sources with more classified runs stay plain text.
pub const MAX_SPANS: usize = 16_384;
const MAX_DEPTH: usize = 64;
/// A Rust attribute must close within this many bytes to be classified as one.
const MAX_ATTRIBUTE: usize = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Json,
    Toml,
    Yaml,
    Shell,
    PowerShell,
    Console,
    Rust,
    Html,
    Tera,
    Python,
    JavaScript,
    TypeScript,
    Diff,
    Markdown,
    Sql,
    Ini,
}
impl Language {
    pub const ALL: [Self; 16] = [
        Self::Json,
        Self::Toml,
        Self::Yaml,
        Self::Shell,
        Self::PowerShell,
        Self::Console,
        Self::Rust,
        Self::Html,
        Self::Tera,
        Self::Python,
        Self::JavaScript,
        Self::TypeScript,
        Self::Diff,
        Self::Markdown,
        Self::Sql,
        Self::Ini,
    ];
    /// Selects by the first word of a Markdown fence info string, up to
    /// whitespace or a comma. `text` and unknown words select nothing.
    pub fn from_info(info: &str) -> Option<Self> {
        let word = info
            .trim_start()
            .split(|c: char| c.is_whitespace() || c == ',')
            .next()
            .unwrap_or("");
        Some(match word {
            "json" => Self::Json,
            "toml" => Self::Toml,
            "yaml" | "yml" => Self::Yaml,
            "sh" | "bash" | "shell" => Self::Shell,
            "powershell" | "pwsh" | "ps1" => Self::PowerShell,
            "console" => Self::Console,
            "rust" | "rs" => Self::Rust,
            "html" => Self::Html,
            "tera" => Self::Tera,
            "python" | "py" | "python3" => Self::Python,
            "javascript" | "js" | "mjs" | "cjs" | "jsx" => Self::JavaScript,
            "typescript" | "ts" | "tsx" | "mts" => Self::TypeScript,
            "diff" | "patch" => Self::Diff,
            "markdown" | "md" => Self::Markdown,
            "sql" => Self::Sql,
            "ini" | "env" | "dotenv" | "properties" => Self::Ini,
            _ => return None,
        })
    }
    /// Selects by media type essence; parameters are ignored.
    pub fn from_media_type(media: &str) -> Option<Self> {
        let essence = media
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        Some(match essence.as_str() {
            "application/json" => Self::Json,
            "application/toml" => Self::Toml,
            "application/yaml" | "text/yaml" => Self::Yaml,
            "text/x-powershell" | "application/x-powershell" => Self::PowerShell,
            "text/html" => Self::Html,
            "text/x-tera" => Self::Tera,
            "text/x-python" | "text/x-script.python" => Self::Python,
            "application/javascript" | "text/javascript" => Self::JavaScript,
            "application/typescript" | "text/typescript" => Self::TypeScript,
            "text/x-diff" | "text/x-patch" => Self::Diff,
            "text/markdown" => Self::Markdown,
            "application/sql" => Self::Sql,
            _ => return None,
        })
    }
    /// The `data-syntax` value.
    pub fn name(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Toml => "toml",
            Self::Yaml => "yaml",
            Self::Shell => "sh",
            Self::PowerShell => "powershell",
            Self::Console => "console",
            Self::Rust => "rust",
            Self::Html => "html",
            Self::Tera => "tera",
            Self::Python => "python",
            Self::JavaScript => "javascript",
            Self::TypeScript => "typescript",
            Self::Diff => "diff",
            Self::Markdown => "markdown",
            Self::Sql => "sql",
            Self::Ini => "ini",
        }
    }
}

/// The closed set of classes a host styles. `Punct` is reserved: brackets,
/// separators and delimiters keep the default colour and are emitted as text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Key,
    Str,
    Num,
    Lit,
    Kw,
    Type,
    Fn,
    Flag,
    Var,
    Path,
    Op,
    Punct,
    Comment,
    Section,
    Esc,
    Prompt,
    Out,
    Tag,
    Attr,
    Err,
}
impl Class {
    pub const ALL: [Self; 20] = [
        Self::Key,
        Self::Str,
        Self::Num,
        Self::Lit,
        Self::Kw,
        Self::Type,
        Self::Fn,
        Self::Flag,
        Self::Var,
        Self::Path,
        Self::Op,
        Self::Punct,
        Self::Comment,
        Self::Section,
        Self::Esc,
        Self::Prompt,
        Self::Out,
        Self::Tag,
        Self::Attr,
        Self::Err,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Key => "tk-key",
            Self::Str => "tk-str",
            Self::Num => "tk-num",
            Self::Lit => "tk-lit",
            Self::Kw => "tk-kw",
            Self::Type => "tk-type",
            Self::Fn => "tk-fn",
            Self::Flag => "tk-flag",
            Self::Var => "tk-var",
            Self::Path => "tk-path",
            Self::Op => "tk-op",
            Self::Punct => "tk-punct",
            Self::Comment => "tk-comment",
            Self::Section => "tk-section",
            Self::Esc => "tk-esc",
            Self::Prompt => "tk-prompt",
            Self::Out => "tk-out",
            Self::Tag => "tk-tag",
            Self::Attr => "tk-attr",
            Self::Err => "tk-err",
        }
    }
}

fn push_escaped(out: &mut String, text: &str) {
    let mut last = 0;
    for (index, byte) in text.bytes().enumerate() {
        // HTML has no NUL; its replacement character is the one forced substitution.
        let entity = match byte {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' => "&quot;",
            b'\'' => "&#39;",
            0 => "&#xfffd;",
            _ => continue,
        };
        out.push_str(&text[last..index]);
        out.push_str(entity);
        last = index + 1;
    }
    out.push_str(&text[last..]);
}
/// The escaping of every emitted text node, for callers that keep a source plain.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    push_escaped(&mut out, text);
    out
}

/// The inner HTML of a `<code data-syntax="…">` element: the escaped source,
/// with classified runs in `<span class="tk-…">`. `None` leaves the source plain:
/// it exceeds [`MAX_SOURCE_BYTES`] or would need more than [`MAX_SPANS`] runs.
pub fn highlight(language: Language, source: &str) -> Option<String> {
    if source.len() > MAX_SOURCE_BYTES {
        return None;
    }
    let mut sink = Sink {
        source,
        out: String::with_capacity(source.len() + source.len() / 2),
        done: 0,
        held: 0,
        open: None,
        spans: 0,
    };
    match language {
        Language::Json => json(&mut sink),
        Language::Toml => toml(&mut sink),
        Language::Yaml => yaml(&mut sink),
        Language::Shell => Shell::new().lex(&mut sink, 0, source.len()),
        Language::PowerShell => powershell::lex(&mut sink),
        Language::Console => console(&mut sink),
        Language::Rust => rust(&mut sink),
        Language::Html | Language::Tera => html(&mut sink),
        Language::Python => script(&mut sink, &PYTHON),
        Language::JavaScript => script(&mut sink, &JAVASCRIPT),
        Language::TypeScript => script(&mut sink, &TYPESCRIPT),
        Language::Sql => script(&mut sink, &SQL),
        Language::Diff => diff(&mut sink),
        Language::Markdown => markdown(&mut sink),
        Language::Ini => ini(&mut sink),
    }
    sink.finish()
}

/// Writes the source strictly in order. A tokenizer only says how far the next
/// class reaches, so coverage and order hold whatever it decides.
struct Sink<'a> {
    source: &'a str,
    out: String,
    /// Source bytes written so far.
    done: usize,
    /// End of whitespace held back after an open run; it joins the next run of
    /// the same class and otherwise stays outside.
    held: usize,
    open: Option<Class>,
    spans: usize,
}
impl Sink<'_> {
    fn emit(&mut self, class: Option<Class>, end: usize) {
        // Punctuation reads in the default colour, so it needs no element.
        let class = class.filter(|class| *class != Class::Punct);
        let mut end = end.min(self.source.len());
        while !self.source.is_char_boundary(end) {
            end += 1;
        }
        if end <= self.held || self.spans > MAX_SPANS {
            return;
        }
        let start = self.held;
        if class.is_none()
            && self.open.is_some()
            && self.source.as_bytes()[start..end]
                .iter()
                .all(u8::is_ascii_whitespace)
        {
            self.held = end;
            return;
        }
        if class == self.open {
            push_escaped(&mut self.out, &self.source[self.done..end]);
        } else {
            if self.open.take().is_some() {
                self.out.push_str("</span>");
            }
            push_escaped(&mut self.out, &self.source[self.done..start]);
            if let Some(class) = class {
                self.spans += 1;
                if self.spans > MAX_SPANS {
                    return;
                }
                self.out.push_str("<span class=\"");
                self.out.push_str(class.name());
                self.out.push_str("\">");
                self.open = Some(class);
            }
            push_escaped(&mut self.out, &self.source[start..end]);
        }
        self.done = end;
        self.held = end;
    }
    fn finish(mut self) -> Option<String> {
        if self.spans > MAX_SPANS {
            return None;
        }
        if self.open.take().is_some() {
            self.out.push_str("</span>");
        }
        push_escaped(&mut self.out, &self.source[self.done..]);
        Some(self.out)
    }
}

fn at(bytes: &[u8], pos: usize) -> u8 {
    bytes.get(pos).copied().unwrap_or(0)
}
fn starts(bytes: &[u8], pos: usize, pattern: &[u8]) -> bool {
    bytes
        .get(pos..)
        .is_some_and(|rest| rest.starts_with(pattern))
}
fn skip(bytes: &[u8], mut pos: usize, accept: impl Fn(u8) -> bool) -> usize {
    while pos < bytes.len() && accept(bytes[pos]) {
        pos += 1;
    }
    pos
}
fn find(bytes: &[u8], from: usize, pattern: &[u8]) -> Option<usize> {
    bytes
        .get(from..)?
        .windows(pattern.len())
        .position(|window| window == pattern)
        .map(|offset| from + offset)
}
/// Index of the line feed that ends the line at `pos`, or the source length.
fn eol(bytes: &[u8], pos: usize) -> usize {
    skip(bytes, pos, |byte| byte != b'\n')
}
/// End of the line's content: before `\n` or `\r\n`.
fn line_end(bytes: &[u8], pos: usize) -> usize {
    let end = eol(bytes, pos);
    if end > pos && bytes[end - 1] == b'\r' && end < bytes.len() {
        end - 1
    } else {
        end
    }
}
fn char_end(source: &str, pos: usize) -> usize {
    let mut end = (pos + 1).min(source.len());
    while !source.is_char_boundary(end) {
        end += 1;
    }
    end
}
fn blank(byte: u8) -> bool {
    byte == b' ' || byte == b'\t'
}
/// Identifier bytes; every non-ASCII byte joins a word so characters stay whole.
fn word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80
}
fn word_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_' || byte >= 0x80
}

fn decimal(text: &str) -> bool {
    let bytes = text.as_bytes();
    let digits = |from: usize| skip(bytes, from, |byte| byte.is_ascii_digit() || byte == b'_');
    let mut pos = usize::from(matches!(bytes.first(), Some(b'-' | b'+')));
    if !at(bytes, pos).is_ascii_digit() {
        return false;
    }
    pos = digits(pos);
    if at(bytes, pos) == b'.' {
        if !at(bytes, pos + 1).is_ascii_digit() {
            return false;
        }
        pos = digits(pos + 1);
    }
    if matches!(at(bytes, pos), b'e' | b'E') {
        let from = pos + 1 + usize::from(matches!(at(bytes, pos + 1), b'+' | b'-'));
        if !at(bytes, from).is_ascii_digit() {
            return false;
        }
        pos = digits(from);
    }
    pos == bytes.len()
}
fn radix(text: &str) -> bool {
    ["0x", "0o", "0b"].iter().any(|prefix| {
        text.strip_prefix(prefix).is_some_and(|digits| {
            !digits.is_empty()
                && digits
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit() || byte == b'_')
        })
    })
}

struct Escapes {
    single: &'static [u8],
    hex2: bool,
    unicode4: bool,
    unicode8: bool,
    braces: bool,
    newline: bool,
}
const JSON_ESCAPES: Escapes = Escapes {
    single: b"\"\\/bfnrt",
    hex2: false,
    unicode4: true,
    unicode8: false,
    braces: false,
    newline: false,
};
const TOML_ESCAPES: Escapes = Escapes {
    single: b"\"\\bfnrte",
    hex2: true,
    unicode4: true,
    unicode8: true,
    braces: false,
    newline: true,
};
const YAML_ESCAPES: Escapes = Escapes {
    single: b"0abt\tnvfre \"/\\N_LP",
    hex2: true,
    unicode4: true,
    unicode8: true,
    braces: false,
    newline: true,
};
const RUST_ESCAPES: Escapes = Escapes {
    single: b"nrt\\0'\"",
    hex2: true,
    unicode4: false,
    unicode8: false,
    braces: true,
    newline: true,
};
/// End of the escape starting at the backslash `pos`, and whether the language defines it.
fn escape_end(source: &str, pos: usize, rules: &Escapes) -> (usize, bool) {
    let bytes = source.as_bytes();
    let hex = |count: usize| {
        bytes
            .get(pos + 2..pos + 2 + count)
            .is_some_and(|digits| digits.iter().all(u8::is_ascii_hexdigit))
    };
    let fixed = |count: usize| {
        if hex(count) {
            (pos + 2 + count, true)
        } else {
            ((pos + 2).min(bytes.len()), false)
        }
    };
    match at(bytes, pos + 1) {
        _ if pos + 1 >= bytes.len() => (bytes.len(), false),
        b'x' if rules.hex2 => fixed(2),
        b'u' if rules.unicode4 => fixed(4),
        b'U' if rules.unicode8 => fixed(8),
        b'u' if rules.braces => {
            let end = skip(bytes, pos + 3, |byte| {
                byte.is_ascii_hexdigit() || byte == b'_'
            });
            if at(bytes, pos + 2) == b'{' && end > pos + 3 && at(bytes, end) == b'}' {
                (end + 1, true)
            } else {
                (pos + 2, false)
            }
        }
        b'\n' if rules.newline => (pos + 2, true),
        b'\r' if rules.newline && at(bytes, pos + 2) == b'\n' => (pos + 3, true),
        next if rules.single.contains(&next) => (pos + 2, true),
        _ => (char_end(source, pos + 1), false),
    }
}
/// Position past the closing delimiter of a string whose body starts at `pos`.
/// `None`: it does not close, on this line unless `multiline`.
fn string_close(
    bytes: &[u8],
    mut pos: usize,
    close: &[u8],
    escapes: bool,
    multiline: bool,
) -> Option<usize> {
    while pos < bytes.len() {
        if bytes[pos..].starts_with(close) {
            return Some(pos + close.len());
        }
        match bytes[pos] {
            b'\n' if !multiline => return None,
            b'\\' if escapes => {
                if !multiline && at(bytes, pos + 1) == b'\n' {
                    return None;
                }
                pos += 2;
            }
            _ => pos += 1,
        }
    }
    None
}
/// Emits up to `end` as `class`, each escape as its own run.
fn emit_string(
    sink: &mut Sink<'_>,
    start: usize,
    end: usize,
    class: Class,
    rules: Option<&Escapes>,
) {
    let source = sink.source;
    let bytes = source.as_bytes();
    let mut pos = start;
    while let Some(rules) = rules
        && pos < end
    {
        if bytes[pos] != b'\\' {
            pos += 1;
            continue;
        }
        sink.emit(Some(class), pos);
        let (stop, valid) = escape_end(source, pos, rules);
        pos = stop.min(end).max(pos + 1);
        sink.emit(Some(if valid { Class::Esc } else { Class::Err }), pos);
    }
    sink.emit(Some(class), end);
}

fn json(sink: &mut Sink<'_>) {
    let source = sink.source;
    let bytes = source.as_bytes();
    // Open containers, `true` for an object. Deeper nesting is counted only.
    let (mut objects, mut deeper, mut expect_key, mut pos) = (Vec::new(), 0usize, false, 0);
    while pos < bytes.len() {
        let start = pos;
        let class = match bytes[pos] {
            byte if byte.is_ascii_whitespace() => {
                pos = skip(bytes, pos, |byte| byte.is_ascii_whitespace());
                None
            }
            byte @ (b'{' | b'[') => {
                if objects.len() < 4 * MAX_DEPTH {
                    objects.push(byte == b'{');
                } else {
                    deeper += 1;
                }
                expect_key = byte == b'{';
                pos += 1;
                Some(Class::Punct)
            }
            b'}' | b']' => {
                if deeper > 0 {
                    deeper -= 1;
                } else {
                    objects.pop();
                }
                expect_key = false;
                pos += 1;
                Some(Class::Punct)
            }
            b',' => {
                expect_key = deeper == 0 && objects.last() == Some(&true);
                pos += 1;
                Some(Class::Punct)
            }
            b':' => {
                expect_key = false;
                pos += 1;
                Some(Class::Punct)
            }
            b'"' => {
                let key = std::mem::take(&mut expect_key);
                match string_close(bytes, pos + 1, b"\"", true, false) {
                    Some(end) => {
                        emit_string(
                            sink,
                            pos,
                            end,
                            if key { Class::Key } else { Class::Str },
                            Some(&JSON_ESCAPES),
                        );
                        pos = end;
                        None
                    }
                    None => {
                        pos = line_end(bytes, pos);
                        Some(Class::Err)
                    }
                }
            }
            b'-' | b'0'..=b'9' => {
                pos = skip(bytes, pos + 1, |byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'+' | b'-')
                });
                Some(if decimal(&source[start..pos]) {
                    Class::Num
                } else {
                    Class::Err
                })
            }
            byte if byte.is_ascii_alphabetic() => {
                pos = skip(bytes, pos, word);
                Some(
                    if matches!(&source[start..pos], "true" | "false" | "null") {
                        Class::Lit
                    } else {
                        Class::Err
                    },
                )
            }
            _ => {
                pos = char_end(source, pos);
                Some(Class::Err)
            }
        };
        sink.emit(class, pos);
    }
}

fn toml_value(text: &str) -> Class {
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    let date = text.as_bytes().first().is_some_and(u8::is_ascii_digit)
        && text.contains(['-', ':'])
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || b"-:.TtZz+".contains(&byte));
    if matches!(text, "true" | "false") {
        Class::Lit
    } else if matches!(unsigned, "inf" | "nan") || decimal(text) || radix(text) || date {
        Class::Num
    } else {
        Class::Err
    }
}
/// A table header: names are sections wherever a key would be a key.
fn toml_header(sink: &mut Sink<'_>, mut pos: usize) -> usize {
    let source = sink.source;
    let bytes = source.as_bytes();
    let end = line_end(bytes, pos);
    let open = if starts(bytes, pos, b"[[") { 2 } else { 1 };
    pos += open;
    sink.emit(Some(Class::Punct), pos);
    while pos < end {
        let class = match bytes[pos] {
            byte if blank(byte) => {
                pos = skip(bytes, pos, blank);
                None
            }
            b']' => {
                pos += if open == 2 && starts(bytes, pos, b"]]") {
                    2
                } else {
                    1
                };
                sink.emit(Some(Class::Punct), pos);
                return pos;
            }
            b'#' => return pos,
            b'.' => {
                pos += 1;
                Some(Class::Punct)
            }
            quote @ (b'"' | b'\'') => {
                match string_close(bytes, pos + 1, &[quote], quote == b'"', false) {
                    Some(close) => {
                        emit_string(
                            sink,
                            pos,
                            close,
                            Class::Section,
                            (quote == b'"').then_some(&TOML_ESCAPES),
                        );
                        pos = close;
                        None
                    }
                    None => {
                        pos = end;
                        Some(Class::Err)
                    }
                }
            }
            byte if word(byte) || byte == b'-' => {
                pos = skip(bytes, pos, |byte| word(byte) || byte == b'-');
                Some(Class::Section)
            }
            _ => {
                pos = char_end(source, pos);
                Some(Class::Err)
            }
        };
        sink.emit(class, pos);
    }
    pos
}
fn toml(sink: &mut Sink<'_>) {
    let source = sink.source;
    let bytes = source.as_bytes();
    // Open value brackets. A bare word is a key left of `=`, also inside `{}`.
    let (mut nest, mut key_side, mut line_start, mut pos) = (Vec::new(), true, true, 0);
    while pos < bytes.len() {
        let (start, byte) = (pos, bytes[pos]);
        let class = match byte {
            b' ' | b'\t' | b'\r' => {
                pos = skip(bytes, pos, |byte| matches!(byte, b' ' | b'\t' | b'\r'));
                sink.emit(None, pos);
                continue;
            }
            b'\n' => {
                pos += 1;
                sink.emit(None, pos);
                if nest.is_empty() {
                    key_side = true;
                }
                line_start = true;
                continue;
            }
            b'#' => {
                pos = line_end(bytes, pos);
                Some(Class::Comment)
            }
            b'[' if key_side && line_start && nest.is_empty() => {
                pos = toml_header(sink, pos);
                None
            }
            _ if key_side => match byte {
                b'=' => {
                    key_side = false;
                    pos += 1;
                    Some(Class::Op)
                }
                b'.' => {
                    pos += 1;
                    Some(Class::Punct)
                }
                b'}' if nest.last() == Some(&b'{') => {
                    nest.pop();
                    key_side = false;
                    pos += 1;
                    Some(Class::Punct)
                }
                b'"' | b'\'' => match string_close(bytes, pos + 1, &[byte], byte == b'"', false) {
                    Some(close) => {
                        emit_string(
                            sink,
                            pos,
                            close,
                            Class::Key,
                            (byte == b'"').then_some(&TOML_ESCAPES),
                        );
                        pos = close;
                        None
                    }
                    None => {
                        pos = line_end(bytes, pos);
                        Some(Class::Err)
                    }
                },
                _ if word(byte) || byte == b'-' => {
                    pos = skip(bytes, pos, |byte| word(byte) || byte == b'-');
                    Some(Class::Key)
                }
                _ => {
                    pos = char_end(source, pos);
                    Some(Class::Err)
                }
            },
            b'"' | b'\'' => {
                let (triple, basic) = ([byte; 3], byte == b'"');
                let rules = basic.then_some(&TOML_ESCAPES);
                if starts(bytes, pos, &triple) {
                    match string_close(bytes, pos + 3, &triple, basic, true) {
                        Some(mut close) => {
                            // Up to two quotes may sit directly before the closing delimiter.
                            close = skip(bytes, close, |next| next == byte).min(close + 2);
                            emit_string(sink, pos, close, Class::Str, rules);
                            pos = close;
                            None
                        }
                        None => {
                            pos = bytes.len();
                            Some(Class::Err)
                        }
                    }
                } else {
                    match string_close(bytes, pos + 1, &[byte], basic, false) {
                        Some(close) => {
                            emit_string(sink, pos, close, Class::Str, rules);
                            pos = close;
                            None
                        }
                        None => {
                            pos = line_end(bytes, pos);
                            Some(Class::Err)
                        }
                    }
                }
            }
            b'[' | b'{' => {
                if nest.len() < MAX_DEPTH {
                    nest.push(byte);
                }
                key_side = byte == b'{';
                pos += 1;
                Some(Class::Punct)
            }
            b']' | b'}' => {
                nest.pop();
                pos += 1;
                Some(Class::Punct)
            }
            b',' => {
                key_side = nest.last() == Some(&b'{');
                pos += 1;
                Some(Class::Punct)
            }
            _ if word(byte) || matches!(byte, b'+' | b'-' | b'.') => {
                pos = skip(bytes, pos, |byte| {
                    word(byte) || matches!(byte, b'+' | b'-' | b'.' | b':')
                });
                Some(toml_value(&source[start..pos]))
            }
            _ => {
                pos = char_end(source, pos);
                Some(Class::Err)
            }
        };
        sink.emit(class, pos);
        line_start = false;
    }
}

struct Yaml {
    /// Least indentation of the lines that continue an open block scalar.
    block: Option<usize>,
    /// The quote of a scalar that continues on the next line.
    quote: Option<u8>,
    flow: usize,
}
fn yaml_scalar(text: &str) -> Class {
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    if matches!(
        text,
        "true" | "True" | "TRUE" | "false" | "False" | "FALSE" | "null" | "Null" | "NULL" | "~"
    ) {
        Class::Lit
    } else if decimal(text)
        || radix(text)
        || matches!(
            unsigned,
            ".inf" | ".Inf" | ".INF" | ".nan" | ".NaN" | ".NAN"
        )
    {
        Class::Num
    } else {
        Class::Str
    }
}
fn yaml_close(bytes: &[u8], mut pos: usize, end: usize, quote: u8) -> Option<usize> {
    while pos < end {
        match bytes[pos] {
            b'\\' if quote == b'"' => pos += 2,
            byte if byte == quote => {
                if quote == b'\'' && pos + 1 < end && bytes[pos + 1] == b'\'' {
                    pos += 2;
                } else {
                    return Some(pos + 1);
                }
            }
            _ => pos += 1,
        }
    }
    None
}
/// Emits one line's part of a quoted scalar. `opened` and `closed` say whether
/// the part carries the delimiters, which are never escapes.
fn yaml_string(
    sink: &mut Sink<'_>,
    start: usize,
    end: usize,
    quote: u8,
    class: Class,
    opened: bool,
    closed: bool,
) {
    if quote == b'"' {
        return emit_string(sink, start, end, class, Some(&YAML_ESCAPES));
    }
    let bytes = sink.source.as_bytes();
    let (mut pos, body) = (start + usize::from(opened), end - usize::from(closed));
    while pos + 1 < body {
        if bytes[pos] == b'\'' && bytes[pos + 1] == b'\'' {
            sink.emit(Some(class), pos);
            pos += 2;
            sink.emit(Some(Class::Esc), pos);
        } else {
            pos += 1;
        }
    }
    sink.emit(Some(class), end);
}
/// A mapping key that ends on this line: the end of its text and its colon.
fn yaml_key(bytes: &[u8], pos: usize, end: usize) -> Option<(usize, usize)> {
    let colon = |index: usize| {
        index < end && bytes[index] == b':' && (index + 1 == end || blank(bytes[index + 1]))
    };
    if matches!(bytes[pos], b'"' | b'\'') {
        let close = yaml_close(bytes, pos + 1, end, bytes[pos])?;
        let after = skip(bytes, close, blank);
        return colon(after).then_some((close, after));
    }
    if matches!(bytes[pos], b'[' | b'{' | b'#' | b'|' | b'>') {
        return None;
    }
    let mut index = pos;
    while index < end {
        if colon(index) {
            let mut key_end = index;
            while key_end > pos && blank(bytes[key_end - 1]) {
                key_end -= 1;
            }
            return (key_end > pos).then_some((key_end, index));
        }
        if bytes[index] == b'#' && index > pos && blank(bytes[index - 1]) {
            return None;
        }
        index += 1;
    }
    None
}
/// Tag, anchor and alias properties before a node.
fn yaml_properties(sink: &mut Sink<'_>, mut pos: usize, end: usize) -> usize {
    let bytes = sink.source.as_bytes();
    loop {
        let start = skip(bytes, pos, blank).min(end);
        sink.emit(None, start);
        if start >= end || !matches!(bytes[start], b'!' | b'&' | b'*') {
            return start;
        }
        pos = skip(bytes, start + 1, |byte| {
            !byte.is_ascii_whitespace() && !b",[]{}".contains(&byte)
        })
        .min(end);
        if pos == start + 1 && bytes[start] != b'!' {
            return start;
        }
        sink.emit(
            Some(if bytes[start] == b'!' {
                Class::Type
            } else {
                Class::Var
            }),
            pos,
        );
    }
}
/// The rest of a line after a scalar: blanks, a comment, anything else as text.
fn yaml_tail(sink: &mut Sink<'_>, pos: usize, end: usize) {
    let bytes = sink.source.as_bytes();
    let start = skip(bytes, pos, blank).min(end);
    sink.emit(None, start);
    if start < end {
        sink.emit(
            Some(if bytes[start] == b'#' && start > pos {
                Class::Comment
            } else {
                Class::Err
            }),
            end,
        );
    }
}
fn yaml_flow(sink: &mut Sink<'_>, state: &mut Yaml, mut pos: usize, end: usize) {
    let source = sink.source;
    let bytes = source.as_bytes();
    let stops = |byte: u8| b",[]{}".contains(&byte);
    let colon = |index: usize| {
        index < end
            && bytes[index] == b':'
            && (index + 1 == end || blank(bytes[index + 1]) || stops(bytes[index + 1]))
    };
    while pos < end {
        pos = yaml_properties(sink, pos, end);
        if pos >= end {
            return;
        }
        let start = pos;
        let class = match bytes[pos] {
            b'#' if pos == 0 || bytes[pos - 1].is_ascii_whitespace() => {
                pos = end;
                Some(Class::Comment)
            }
            b'[' | b'{' => {
                state.flow += 1;
                pos += 1;
                Some(Class::Punct)
            }
            b']' | b'}' => {
                state.flow = state.flow.saturating_sub(1);
                pos += 1;
                sink.emit(Some(Class::Punct), pos);
                if state.flow == 0 {
                    return yaml_tail(sink, pos, end);
                }
                continue;
            }
            b',' | b':' | b'?' => {
                pos += 1;
                Some(Class::Punct)
            }
            quote @ (b'"' | b'\'') => match yaml_close(bytes, pos + 1, end, quote) {
                Some(close) => {
                    let class = if colon(skip(bytes, close, blank)) {
                        Class::Key
                    } else {
                        Class::Str
                    };
                    yaml_string(sink, pos, close, quote, class, true, true);
                    pos = close;
                    None
                }
                None => {
                    yaml_string(sink, pos, end, quote, Class::Str, true, false);
                    state.quote = Some(quote);
                    return;
                }
            },
            _ => {
                while pos < end
                    && !stops(bytes[pos])
                    && !colon(pos)
                    && !(bytes[pos] == b'#' && blank(bytes[pos - 1]))
                {
                    pos += 1;
                }
                let key = colon(pos);
                while pos > start + 1 && blank(bytes[pos - 1]) {
                    pos -= 1;
                }
                if pos == start {
                    pos = char_end(source, pos);
                }
                Some(if key {
                    Class::Key
                } else {
                    yaml_scalar(&source[start..pos])
                })
            }
        };
        sink.emit(class, pos);
    }
}
/// A node value up to the end of its line.
fn yaml_value(sink: &mut Sink<'_>, state: &mut Yaml, pos: usize, end: usize, least: usize) {
    let source = sink.source;
    let bytes = source.as_bytes();
    let pos = yaml_properties(sink, pos, end);
    if pos >= end {
        return;
    }
    match bytes[pos] {
        b'#' => sink.emit(Some(Class::Comment), end),
        b'[' | b'{' => yaml_flow(sink, state, pos, end),
        quote @ (b'"' | b'\'') => match yaml_close(bytes, pos + 1, end, quote) {
            Some(close) => {
                yaml_string(sink, pos, close, quote, Class::Str, true, true);
                yaml_tail(sink, close, end);
            }
            None => {
                yaml_string(sink, pos, end, quote, Class::Str, true, false);
                state.quote = Some(quote);
            }
        },
        b'|' | b'>'
            if {
                let after = skip(
                    bytes,
                    skip(bytes, pos + 1, |byte| {
                        byte.is_ascii_digit() || matches!(byte, b'+' | b'-')
                    }),
                    blank,
                );
                after >= end || bytes[after] == b'#'
            } =>
        {
            let header = skip(bytes, pos + 1, |byte| {
                byte.is_ascii_digit() || matches!(byte, b'+' | b'-')
            });
            sink.emit(Some(Class::Op), header);
            state.block = Some(least);
            yaml_tail(sink, header, end);
        }
        _ => {
            let mut stop = pos;
            while stop < end && !(bytes[stop] == b'#' && blank(bytes[stop - 1])) {
                stop += 1;
            }
            let comment = stop;
            while stop > pos + 1 && blank(bytes[stop - 1]) {
                stop -= 1;
            }
            sink.emit(Some(yaml_scalar(&source[pos..stop])), stop);
            sink.emit(None, comment);
            sink.emit(Some(Class::Comment), end);
        }
    }
}
fn yaml(sink: &mut Sink<'_>) {
    let source = sink.source;
    let bytes = source.as_bytes();
    let mut state = Yaml {
        block: None,
        quote: None,
        flow: 0,
    };
    let mut line = 0;
    while line < bytes.len() {
        let end = line_end(bytes, line);
        let next = (eol(bytes, line) + 1).min(bytes.len());
        let mut pos = skip(bytes, line, |byte| byte == b' ').min(end);
        let indent = pos - line;
        let marker = indent == 0
            && (starts(bytes, pos, b"---") || starts(bytes, pos, b"..."))
            && (pos + 3 >= end || blank(bytes[pos + 3]));
        if let Some(quote) = state.quote {
            // A quoted scalar continues from the line start, indentation included.
            match yaml_close(bytes, line, end, quote) {
                Some(close) => {
                    yaml_string(sink, line, close, quote, Class::Str, false, true);
                    state.quote = None;
                    if state.flow > 0 {
                        yaml_flow(sink, &mut state, close, end);
                    } else {
                        yaml_tail(sink, close, end);
                    }
                }
                None => yaml_string(sink, line, end, quote, Class::Str, false, false),
            }
        } else if state
            .block
            .is_some_and(|least| pos == end || (indent >= least && !marker))
        {
            sink.emit(Some(Class::Str), end);
        } else {
            state.block = None;
            sink.emit(None, pos);
            if pos == end {
                // A blank line carries no node.
            } else if state.flow > 0 {
                yaml_flow(sink, &mut state, pos, end);
            } else if bytes[pos] == b'#' {
                sink.emit(Some(Class::Comment), end);
            } else if indent == 0 && bytes[pos] == b'%' {
                sink.emit(Some(Class::Kw), end);
            } else {
                // Where a block scalar opened on this line may continue.
                let mut least = 0;
                if marker {
                    pos += 3;
                    sink.emit(Some(Class::Section), pos);
                }
                loop {
                    pos = skip(bytes, pos, blank).min(end);
                    sink.emit(None, pos);
                    if pos < end
                        && matches!(bytes[pos], b'-' | b'?' | b':')
                        && (pos + 1 == end || blank(bytes[pos + 1]))
                    {
                        least = pos - line + 1;
                        pos += 1;
                        sink.emit(Some(Class::Punct), pos);
                    } else {
                        break;
                    }
                }
                pos = yaml_properties(sink, pos, end);
                if pos < end
                    && let Some((key_end, colon)) = yaml_key(bytes, pos, end)
                {
                    least = pos - line + 1;
                    if matches!(bytes[pos], b'"' | b'\'') {
                        yaml_string(sink, pos, key_end, bytes[pos], Class::Key, true, true);
                    } else {
                        sink.emit(Some(Class::Key), key_end);
                    }
                    sink.emit(None, colon);
                    pos = colon + 1;
                    sink.emit(Some(Class::Punct), pos);
                }
                yaml_value(sink, &mut state, pos, end, least);
            }
        }
        sink.emit(None, next);
        line = next;
    }
}

const SHELL_KEYWORDS: &[&str] = &[
    "if", "then", "else", "elif", "fi", "for", "in", "do", "done", "while", "until", "case",
    "esac", "function", "select", "time",
];
#[derive(Clone, Copy, PartialEq, Eq)]
enum Frame {
    Group,
    Double,
    Single,
    Tick,
}
/// Position in a command decides a word's class; quotes, substitutions and
/// here-documents carry across lines.
struct Shell {
    frames: Vec<Frame>,
    /// The next word names a command.
    command: bool,
    /// After `for`, `case` or `select`: `in` is a keyword.
    head: bool,
    /// The last token was a line continuation.
    continued: bool,
    /// Here-document delimiters awaiting the end of their line, then the open one.
    pending: Vec<(usize, usize, bool)>,
    heredoc: Option<(usize, usize, bool)>,
}
fn shell_assignment(text: &str) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    if !bytes
        .first()
        .is_some_and(|byte| byte.is_ascii_alphabetic() || *byte == b'_')
    {
        return None;
    }
    let name = skip(bytes, 0, |byte| {
        byte.is_ascii_alphanumeric() || byte == b'_'
    });
    let equals = name + usize::from(at(bytes, name) == b'+');
    (at(bytes, equals) == b'=').then_some((name, equals + 1))
}
fn shell_path(text: &str) -> bool {
    if text.contains('/') || text.starts_with('~') {
        return true;
    }
    text.rsplit_once('.').is_some_and(|(stem, extension)| {
        (1..=8).contains(&extension.len())
            && extension.bytes().all(|byte| byte.is_ascii_alphanumeric())
            && extension.bytes().any(|byte| byte.is_ascii_alphabetic())
            && !stem.ends_with('.')
            && stem.bytes().any(|byte| byte.is_ascii_alphanumeric())
    })
}
/// `<NAME>` written where a reader substitutes a value.
fn shell_placeholder(bytes: &[u8], pos: usize, end: usize) -> Option<usize> {
    let name = skip(bytes, pos + 1, |byte| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.' | b':')
    })
    .min(end);
    (name > pos + 1 && bytes[pos + 1].is_ascii_alphabetic() && name < end && bytes[name] == b'>')
        .then_some(name + 1)
}
impl Shell {
    fn new() -> Self {
        Self {
            frames: Vec::new(),
            command: true,
            head: false,
            continued: false,
            pending: Vec::new(),
            heredoc: None,
        }
    }
    fn open(&self) -> bool {
        self.continued
            || self.heredoc.is_some()
            || !self.pending.is_empty()
            || !self.frames.is_empty()
    }
    fn push(&mut self, frame: Frame) {
        if self.frames.len() < MAX_DEPTH {
            self.frames.push(frame);
        }
    }
    fn lex(&mut self, sink: &mut Sink<'_>, mut pos: usize, end: usize) {
        let bytes = sink.source.as_bytes();
        while pos < end {
            if let Some((from, to, strip)) = self.heredoc {
                let stop = line_end(bytes, pos).min(end);
                let body = if strip {
                    skip(bytes, pos, |byte| byte == b'\t').min(stop)
                } else {
                    pos
                };
                if bytes[body..stop] == bytes[from..to] {
                    sink.emit(None, body);
                    sink.emit(Some(Class::Op), stop);
                    self.heredoc = (!self.pending.is_empty()).then(|| self.pending.remove(0));
                    self.command = true;
                } else {
                    sink.emit(Some(Class::Str), stop);
                }
                pos = (eol(bytes, pos) + 1).min(end);
                sink.emit(None, pos);
                continue;
            }
            self.continued = false;
            pos = match self.frames.last() {
                Some(Frame::Single) => {
                    let close = bytes[pos..end].iter().position(|&byte| byte == b'\'');
                    if close.is_some() {
                        self.frames.pop();
                    }
                    let stop = close.map_or(end, |offset| pos + offset + 1);
                    sink.emit(Some(Class::Str), stop);
                    stop
                }
                Some(Frame::Double) => self.double(sink, pos, end),
                _ => self.plain(sink, pos, end),
            };
        }
    }
    fn double(&mut self, sink: &mut Sink<'_>, pos: usize, end: usize) -> usize {
        let bytes = sink.source.as_bytes();
        match bytes[pos] {
            b'"' => {
                self.frames.pop();
                sink.emit(Some(Class::Str), pos + 1);
                pos + 1
            }
            b'\\' if pos + 1 < end && b"$`\"\\\n".contains(&bytes[pos + 1]) => {
                sink.emit(Some(Class::Esc), pos + 2);
                pos + 2
            }
            b'$' => self.dollar(sink, pos, end, Some(Class::Str)),
            b'`' => {
                self.push(Frame::Tick);
                self.command = true;
                sink.emit(Some(Class::Punct), pos + 1);
                pos + 1
            }
            _ => {
                let stop = pos
                    + 1
                    + bytes[pos + 1..end]
                        .iter()
                        .position(|byte| b"\"\\$`".contains(byte))
                        .unwrap_or(end - pos - 1);
                sink.emit(Some(Class::Str), stop);
                stop
            }
        }
    }
    /// `$(` opens a command; `$NAME`, `${…}` and the special parameters are variables.
    fn dollar(
        &mut self,
        sink: &mut Sink<'_>,
        pos: usize,
        end: usize,
        alone: Option<Class>,
    ) -> usize {
        let bytes = sink.source.as_bytes();
        let next = if pos + 1 < end { bytes[pos + 1] } else { 0 };
        if next == b'(' {
            self.push(Frame::Group);
            self.command = true;
            sink.emit(Some(Class::Punct), pos + 2);
            return pos + 2;
        }
        let stop = if next == b'{' {
            bytes[pos..end]
                .iter()
                .position(|&byte| byte == b'}')
                .map_or(end, |offset| pos + offset + 1)
        } else if next.is_ascii_alphabetic() || next == b'_' {
            skip(bytes, pos + 1, |byte| {
                byte.is_ascii_alphanumeric() || byte == b'_'
            })
            .min(end)
        } else if next.is_ascii_digit() || b"@*#?$!-".contains(&next) {
            pos + 2
        } else {
            sink.emit(alone, pos + 1);
            return pos + 1;
        };
        self.command = false;
        sink.emit(Some(Class::Var), stop);
        stop
    }
    fn plain(&mut self, sink: &mut Sink<'_>, pos: usize, end: usize) -> usize {
        let source = sink.source;
        let bytes = source.as_bytes();
        let byte = bytes[pos];
        let next = if pos + 1 < end { bytes[pos + 1] } else { 0 };
        let (class, stop) = match byte {
            b' ' | b'\t' | b'\r' => (
                None,
                skip(bytes, pos, |byte| matches!(byte, b' ' | b'\t' | b'\r')).min(end),
            ),
            b'\n' => {
                self.command = true;
                self.head = false;
                if self.heredoc.is_none() && !self.pending.is_empty() {
                    self.heredoc = Some(self.pending.remove(0));
                }
                (None, pos + 1)
            }
            b'\\' if next == b'\n' => {
                self.continued = true;
                (Some(Class::Esc), pos + 2)
            }
            b'\\' if next == b'\r' && pos + 2 < end && bytes[pos + 2] == b'\n' => {
                self.continued = true;
                (Some(Class::Esc), pos + 3)
            }
            b'\\' => (
                Some(Class::Esc),
                if pos + 1 < end {
                    char_end(source, pos + 1)
                } else {
                    pos + 1
                },
            ),
            b'#' => (Some(Class::Comment), line_end(bytes, pos).min(end)),
            b'\'' => {
                self.push(Frame::Single);
                self.command = false;
                (Some(Class::Str), pos + 1)
            }
            b'"' => {
                self.push(Frame::Double);
                self.command = false;
                (Some(Class::Str), pos + 1)
            }
            b'`' => {
                if self.frames.last() == Some(&Frame::Tick) {
                    self.frames.pop();
                    self.command = false;
                } else {
                    self.push(Frame::Tick);
                    self.command = true;
                }
                (Some(Class::Punct), pos + 1)
            }
            b'$' => return self.dollar(sink, pos, end, None),
            b'(' => {
                self.push(Frame::Group);
                self.command = true;
                (Some(Class::Punct), pos + 1)
            }
            b')' => {
                if self.frames.last() == Some(&Frame::Group) {
                    self.frames.pop();
                }
                self.command = false;
                (Some(Class::Punct), pos + 1)
            }
            b'&' if next == b'>' => (
                Some(Class::Op),
                skip(bytes, pos + 1, |byte| byte == b'>')
                    .min(pos + 3)
                    .min(end),
            ),
            b';' | b'&' | b'|' => {
                self.command = true;
                self.head = false;
                (
                    Some(Class::Op),
                    pos + 1 + usize::from(next == byte || (byte == b'|' && next == b'&')),
                )
            }
            b'<' if shell_placeholder(bytes, pos, end).is_some() => {
                self.command = false;
                (
                    Some(Class::Var),
                    shell_placeholder(bytes, pos, end).unwrap_or(pos + 1),
                )
            }
            b'<' | b'>' => return self.redirect(sink, pos, end),
            b'0'..=b'9'
                if matches!(
                    at(bytes, skip(bytes, pos, |byte| byte.is_ascii_digit())),
                    b'<' | b'>'
                ) && skip(bytes, pos, |byte| byte.is_ascii_digit()) < end =>
            {
                return self.redirect(sink, pos, end);
            }
            _ => return self.word(sink, pos, end),
        };
        sink.emit(class, stop);
        stop
    }
    /// A redirection operator and, for a here-document, its delimiter.
    fn redirect(&mut self, sink: &mut Sink<'_>, pos: usize, end: usize) -> usize {
        let bytes = sink.source.as_bytes();
        let operator = skip(bytes, pos, |byte| byte.is_ascii_digit()).min(end);
        let heredoc = starts(bytes, operator, b"<<")
            && !starts(bytes, operator, b"<<<")
            && operator + 2 <= end;
        let mut stop = skip(bytes, operator, |byte| matches!(byte, b'<' | b'>'))
            .min(operator + 3)
            .min(end);
        let strip = heredoc && stop < end && bytes[stop] == b'-';
        if stop < end && matches!(bytes[stop], b'&' | b'|' | b'-') {
            stop += 1;
            stop = skip(bytes, stop, |byte| byte.is_ascii_digit() || byte == b'-').min(end);
        }
        sink.emit(Some(Class::Op), stop);
        if !heredoc {
            return stop;
        }
        let start = skip(bytes, stop, blank).min(end);
        sink.emit(None, start);
        let quote = if start < end && matches!(bytes[start], b'\'' | b'"') {
            Some(bytes[start])
        } else {
            None
        };
        let (from, to, after) = match quote {
            Some(quote) => {
                let close = bytes[start + 1..end]
                    .iter()
                    .position(|&byte| byte == quote || byte == b'\n')
                    .map_or(end, |offset| start + 1 + offset);
                (start + 1, close, (close + 1).min(end))
            }
            None => {
                let from = start + usize::from(start < end && bytes[start] == b'\\');
                let to = skip(bytes, from, |byte| {
                    !byte.is_ascii_whitespace() && !b";&|<>()".contains(&byte)
                })
                .min(end);
                (from, to, to)
            }
        };
        if to > from && self.pending.len() < 8 {
            self.pending.push((from, to, strip));
        }
        sink.emit(Some(Class::Op), after);
        after
    }
    fn word(&mut self, sink: &mut Sink<'_>, pos: usize, end: usize) -> usize {
        let source = sink.source;
        let bytes = source.as_bytes();
        let stop = skip(bytes, pos, |byte| {
            !byte.is_ascii_whitespace() && !b";&|()<>\"'`$\\".contains(&byte)
        })
        .min(end);
        if stop == pos {
            let stop = char_end(source, pos).min(end).max(pos + 1);
            sink.emit(Some(Class::Err), stop);
            return stop;
        }
        let text = &source[pos..stop];
        if !self.command {
            if self.head && text == "in" {
                sink.emit(Some(Class::Kw), stop);
            } else {
                self.argument(sink, pos, stop);
            }
        } else if let Some((name, value)) = shell_assignment(text) {
            // An assignment before a command keeps the command position.
            sink.emit(Some(Class::Var), pos + name);
            sink.emit(Some(Class::Op), pos + value);
            self.value(sink, pos + value, stop);
        } else if text.len() > 1 && text.starts_with('-') {
            sink.emit(Some(Class::Flag), stop);
        } else if matches!(text, "{" | "}" | "!") {
            self.command = text != "}";
            sink.emit(
                Some(if text == "!" { Class::Op } else { Class::Punct }),
                stop,
            );
        } else if SHELL_KEYWORDS.contains(&text) {
            self.command = matches!(
                text,
                "if" | "then" | "else" | "elif" | "do" | "while" | "until" | "time"
            );
            self.head = matches!(text, "for" | "case" | "select");
            sink.emit(Some(Class::Kw), stop);
        } else {
            // A wrapper passes the command position to the word it runs.
            self.command = matches!(
                text,
                "sudo" | "exec" | "command" | "env" | "nohup" | "nice" | "builtin" | "eval"
            );
            sink.emit(Some(Class::Fn), stop);
        }
        stop
    }
    fn argument(&mut self, sink: &mut Sink<'_>, pos: usize, stop: usize) {
        let text = &sink.source[pos..stop];
        if text.len() > 1 && text.starts_with('-') {
            let name = text.find('=').map_or(stop, |offset| pos + offset);
            sink.emit(Some(Class::Flag), name);
            if name < stop {
                sink.emit(Some(Class::Op), name + 1);
                self.value(sink, name + 1, stop);
            }
        } else if let Some((name, value)) = shell_assignment(text) {
            sink.emit(Some(Class::Var), pos + name);
            sink.emit(Some(Class::Op), pos + value);
            self.value(sink, pos + value, stop);
        } else {
            self.value(sink, pos, stop);
        }
    }
    fn value(&mut self, sink: &mut Sink<'_>, pos: usize, stop: usize) {
        let text = &sink.source[pos..stop];
        sink.emit(
            if decimal(text) {
                Some(Class::Num)
            } else if shell_path(text) {
                Some(Class::Path)
            } else {
                None
            },
            stop,
        );
    }
}
/// A line that starts with `$` is a command; every other line is output,
/// unless the command before it is still open.
fn console(sink: &mut Sink<'_>) {
    let bytes = sink.source.as_bytes();
    let mut shell = Shell::new();
    let mut line = 0;
    while line < bytes.len() {
        let next = (eol(bytes, line) + 1).min(bytes.len());
        let end = line_end(bytes, line);
        let start = skip(bytes, line, blank).min(end);
        let prompt =
            start < end && bytes[start] == b'$' && (start + 1 == end || blank(bytes[start + 1]));
        if prompt && shell.heredoc.is_none() {
            sink.emit(None, start);
            sink.emit(Some(Class::Prompt), start + 1);
            shell = Shell::new();
            shell.lex(sink, start + 1, next);
        } else if shell.open() {
            shell.lex(sink, line, next);
        } else {
            sink.emit(Some(Class::Out), end);
            sink.emit(None, next);
        }
        line = next;
    }
}

const RUST_KEYWORDS: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern",
    "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref",
    "return", "self", "static", "struct", "super", "trait", "type", "unsafe", "use", "where",
    "while",
];
const RUST_PRIMITIVES: &[&str] = &[
    "bool", "char", "str", "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64",
    "i128", "isize", "f32", "f64",
];
const RUST_OPERATORS: &[u8] = b"+-*/%^!&|<>=?@~";
/// A string literal with its prefix: the quote position, the raw hashes and rawness.
fn rust_string(bytes: &[u8], pos: usize) -> Option<(usize, usize, bool)> {
    let mut quote = pos + usize::from(matches!(at(bytes, pos), b'b' | b'c'));
    let raw = at(bytes, quote) == b'r';
    quote += usize::from(raw);
    let hashes = if raw {
        skip(bytes, quote, |byte| byte == b'#') - quote
    } else {
        0
    };
    (at(bytes, quote + hashes) == b'"').then_some((quote + hashes, hashes, raw))
}
/// A character literal opening at the quote `pos`: its end and any escape.
fn rust_char(source: &str, pos: usize) -> Option<(usize, Option<(usize, bool)>)> {
    let bytes = source.as_bytes();
    if at(bytes, pos + 1) == b'\\' {
        let (stop, valid) = escape_end(source, pos + 1, &RUST_ESCAPES);
        return (at(bytes, stop) == b'\'').then_some((stop + 1, Some((stop, valid))));
    }
    if pos + 1 >= bytes.len() || matches!(bytes[pos + 1], b'\'' | b'\n') {
        return None;
    }
    let stop = char_end(source, pos + 1);
    (at(bytes, stop) == b'\'').then_some((stop + 1, None))
}
fn rust_attribute(bytes: &[u8], pos: usize) -> Option<usize> {
    let limit = bytes.len().min(pos + MAX_ATTRIBUTE);
    let (mut index, mut depth) = (pos, 0usize);
    while index < limit {
        match bytes[index] {
            b'"' => index = string_close(&bytes[..limit], index + 1, b"\"", true, true)? - 1,
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(index + 1);
                }
            }
            _ => (),
        }
        index += 1;
    }
    None
}
fn rust(sink: &mut Sink<'_>) {
    let source = sink.source;
    let bytes = source.as_bytes();
    // The keyword directly before a name decides what the name declares.
    let (mut after, mut pos) = ("", 0);
    while pos < bytes.len() {
        let (start, byte) = (pos, bytes[pos]);
        let mut keyword = "";
        // A character literal, with or without the byte prefix.
        let quote = pos + usize::from(byte == b'b' && at(bytes, pos + 1) == b'\'');
        let literal = if bytes[quote] == b'\'' {
            rust_char(source, quote)
        } else {
            None
        };
        let class = if byte.is_ascii_whitespace() {
            pos = skip(bytes, pos, |byte| byte.is_ascii_whitespace());
            sink.emit(None, pos);
            continue;
        } else if starts(bytes, pos, b"//") {
            pos = line_end(bytes, pos);
            Some(Class::Comment)
        } else if starts(bytes, pos, b"/*") {
            let mut depth = 1usize;
            pos += 2;
            while pos < bytes.len() && depth > 0 {
                if starts(bytes, pos, b"/*") {
                    depth += 1;
                    pos += 2;
                } else if starts(bytes, pos, b"*/") {
                    depth -= 1;
                    pos += 2;
                } else {
                    pos += 1;
                }
            }
            Some(Class::Comment)
        } else if byte == b'#' && (starts(bytes, pos, b"#[") || starts(bytes, pos, b"#![")) {
            match rust_attribute(bytes, pos) {
                Some(end) => {
                    pos = end;
                    Some(Class::Attr)
                }
                None => {
                    pos += 1;
                    Some(Class::Punct)
                }
            }
        } else if let Some((quote, hashes, raw)) = rust_string(bytes, pos) {
            let close = if raw {
                let mut from = quote + 1;
                loop {
                    match find(bytes, from, b"\"") {
                        Some(index)
                            if skip(bytes, index + 1, |byte| byte == b'#') - index > hashes =>
                        {
                            break Some(index + 1 + hashes);
                        }
                        Some(index) => from = index + 1,
                        None => break None,
                    }
                }
            } else {
                string_close(bytes, quote + 1, b"\"", true, true)
            };
            match close {
                Some(end) => {
                    emit_string(sink, pos, end, Class::Str, (!raw).then_some(&RUST_ESCAPES));
                    pos = end;
                    None
                }
                // An unclosed literal takes the rest; nothing after it can be placed.
                None => {
                    pos = bytes.len();
                    Some(Class::Err)
                }
            }
        } else if let Some((end, escape)) = literal {
            if let Some((stop, valid)) = escape {
                sink.emit(Some(Class::Str), quote + 1);
                sink.emit(Some(if valid { Class::Esc } else { Class::Err }), stop);
            }
            pos = end;
            Some(Class::Str)
        } else if byte == b'\'' {
            // A lifetime or label names a region, as a variable names a value.
            pos = if word_start(at(bytes, pos + 1)) {
                skip(bytes, pos + 1, word)
            } else {
                pos + 1
            };
            Some(if pos > start + 1 {
                Class::Var
            } else {
                Class::Err
            })
        } else if byte.is_ascii_digit() {
            pos = skip(bytes, pos, |byte| {
                byte.is_ascii_alphanumeric() || byte == b'_'
            });
            let prefixed = starts(bytes, start, b"0x")
                || starts(bytes, start, b"0b")
                || starts(bytes, start, b"0o");
            if !prefixed && at(bytes, pos) == b'.' && at(bytes, pos + 1).is_ascii_digit() {
                pos = skip(bytes, pos + 1, |byte| {
                    byte.is_ascii_alphanumeric() || byte == b'_'
                });
            }
            if !prefixed
                && matches!(bytes[pos - 1], b'e' | b'E')
                && matches!(at(bytes, pos), b'+' | b'-')
                && at(bytes, pos + 1).is_ascii_digit()
            {
                pos = skip(bytes, pos + 1, |byte| {
                    byte.is_ascii_alphanumeric() || byte == b'_'
                });
            }
            Some(Class::Num)
        } else if word_start(byte) {
            pos = skip(bytes, pos, word);
            let text = &source[start..pos];
            if text == "r" && at(bytes, pos) == b'#' && word_start(at(bytes, pos + 1)) {
                pos = skip(bytes, pos + 1, word);
                None
            } else if RUST_KEYWORDS.contains(&text) {
                keyword = text;
                Some(Class::Kw)
            } else if matches!(text, "true" | "false") {
                Some(Class::Lit)
            } else if text == "Self"
                || RUST_PRIMITIVES.contains(&text)
                || matches!(after, "struct" | "enum" | "trait" | "type")
            {
                Some(Class::Type)
            } else if after == "fn" {
                Some(Class::Fn)
            } else if at(bytes, pos) == b'!' && at(bytes, pos + 1) != b'=' {
                pos += 1;
                Some(Class::Fn)
            } else if byte.is_ascii_uppercase()
                && text.bytes().any(|byte| byte.is_ascii_lowercase())
            {
                Some(Class::Type)
            } else if at(bytes, pos) == b'(' {
                Some(Class::Fn)
            } else {
                None
            }
        } else if byte == b'$' && word_start(at(bytes, pos + 1)) {
            pos = skip(bytes, pos + 1, word);
            Some(Class::Var)
        } else if b"(){}[],;".contains(&byte) {
            pos += 1;
            Some(Class::Punct)
        } else if byte == b':' {
            pos += 1 + usize::from(at(bytes, pos + 1) == b':');
            Some(Class::Punct)
        } else if byte == b'.' {
            let dots = skip(bytes, pos, |byte| byte == b'.').min(pos + 3);
            pos = if dots - pos > 1 {
                dots + usize::from(at(bytes, dots) == b'=')
            } else {
                dots
            };
            Some(if pos - start > 1 {
                Class::Op
            } else {
                Class::Punct
            })
        } else if RUST_OPERATORS.contains(&byte) {
            pos += 1;
            while pos < bytes.len()
                && RUST_OPERATORS.contains(&bytes[pos])
                && !starts(bytes, pos, b"//")
                && !starts(bytes, pos, b"/*")
            {
                pos += 1;
            }
            Some(Class::Op)
        } else {
            pos = char_end(source, pos);
            Some(Class::Err)
        };
        sink.emit(class, pos);
        after = keyword;
    }
}

/// What stands before a Tera name: a pipe makes it a filter, `is` a test.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Before {
    Other,
    Pipe,
    Test,
}
fn tera_open(bytes: &[u8], pos: usize) -> bool {
    at(bytes, pos) == b'{' && matches!(at(bytes, pos + 1), b'{' | b'%' | b'#')
}
/// One Tera comment, expression or statement. A `raw` statement sets `verbatim`.
fn tera(sink: &mut Sink<'_>, pos: usize, verbatim: &mut bool) -> usize {
    let source = sink.source;
    let bytes = source.as_bytes();
    if bytes[pos + 1] == b'#' {
        let stop = find(bytes, pos + 2, b"#}").map_or(bytes.len(), |index| index + 2);
        sink.emit(Some(Class::Comment), stop);
        return stop;
    }
    let statement = bytes[pos + 1] == b'%';
    let close: &[u8] = if statement { b"%}" } else { b"}}" };
    let mut cursor = pos + 2 + usize::from(at(bytes, pos + 2) == b'-');
    sink.emit(Some(Class::Punct), cursor);
    // The statement word, the token before this one and the open parentheses
    // decide whether a name is a variable, a filter, a test or an argument.
    let (mut tag, mut first, mut previous, mut depth) = ("", statement, Before::Other, 0usize);
    while cursor < bytes.len() {
        let (start, byte) = (cursor, bytes[cursor]);
        if byte.is_ascii_whitespace() {
            cursor = skip(bytes, cursor, |byte| byte.is_ascii_whitespace());
            sink.emit(None, cursor);
            continue;
        }
        let trim = usize::from(byte == b'-' && starts(bytes, cursor + 1, close));
        if starts(bytes, cursor + trim, close) {
            cursor += trim + 2;
            sink.emit(Some(Class::Punct), cursor);
            *verbatim = statement && tag == "raw";
            return cursor;
        }
        let mut token = if byte == b'|' {
            Before::Pipe
        } else {
            Before::Other
        };
        let class = match byte {
            b'"' | b'\'' | b'`' => match string_close(bytes, cursor + 1, &[byte], false, false) {
                // After a template statement a string names a template.
                Some(end) => {
                    cursor = end;
                    if matches!(tag, "include" | "import" | "extends") {
                        Class::Var
                    } else {
                        Class::Str
                    }
                }
                None => {
                    cursor = line_end(bytes, cursor);
                    Class::Err
                }
            },
            b'0'..=b'9' => {
                cursor = skip(bytes, cursor, |byte| byte.is_ascii_digit());
                if at(bytes, cursor) == b'.' && at(bytes, cursor + 1).is_ascii_digit() {
                    cursor = skip(bytes, cursor + 1, |byte| byte.is_ascii_digit());
                }
                Class::Num
            }
            _ if byte.is_ascii_alphabetic() || byte == b'_' => {
                cursor = skip(bytes, cursor, |byte| {
                    byte.is_ascii_alphanumeric() || byte == b'_'
                });
                let text = &source[start..cursor];
                let next = skip(bytes, cursor, blank);
                if first {
                    tag = text;
                    Class::Kw
                } else if matches!(
                    text,
                    "and"
                        | "or"
                        | "not"
                        | "in"
                        | "is"
                        | "as"
                        | "if"
                        | "else"
                        | "ignore"
                        | "missing"
                ) {
                    if text == "is" || (text == "not" && previous == Before::Test) {
                        token = Before::Test;
                    }
                    Class::Kw
                } else if matches!(text, "true" | "false" | "True" | "False") {
                    Class::Lit
                } else if previous != Before::Other || at(bytes, next) == b'(' {
                    Class::Fn
                } else if depth > 0 && at(bytes, next) == b'=' && at(bytes, next + 1) != b'=' {
                    Class::Key
                } else {
                    Class::Var
                }
            }
            b'(' | b'[' => {
                depth += 1;
                cursor += 1;
                Class::Punct
            }
            b')' | b']' => {
                depth = depth.saturating_sub(1);
                cursor += 1;
                Class::Punct
            }
            b',' | b'.' => {
                cursor += 1;
                Class::Punct
            }
            b':' => {
                cursor += 1 + usize::from(at(bytes, cursor + 1) == b':');
                Class::Punct
            }
            b'|' | b'=' | b'!' | b'<' | b'>' | b'+' | b'-' | b'*' | b'/' | b'%' | b'~' => {
                cursor += 1 + usize::from(
                    at(bytes, cursor + 1) == b'=' && matches!(byte, b'=' | b'!' | b'<' | b'>'),
                );
                Class::Op
            }
            _ => {
                cursor = char_end(source, cursor);
                Class::Err
            }
        };
        sink.emit(Some(class), cursor);
        previous = token;
        first = false;
    }
    cursor
}
/// A quoted attribute value; Tera inside it keeps its own classes.
fn html_value(sink: &mut Sink<'_>, pos: usize, verbatim: &mut bool) -> usize {
    let bytes = sink.source.as_bytes();
    let (quote, mut cursor) = (bytes[pos], pos + 1);
    loop {
        let stop = (cursor..bytes.len())
            .find(|&index| bytes[index] == quote || tera_open(bytes, index))
            .unwrap_or(bytes.len());
        sink.emit(Some(Class::Str), stop);
        if stop >= bytes.len() {
            return stop;
        }
        if bytes[stop] == quote {
            sink.emit(Some(Class::Str), stop + 1);
            return stop + 1;
        }
        cursor = tera(sink, stop, verbatim);
    }
}
/// Markup opening at `<`. A `script` or `style` start tag sets `raw` to its name.
fn html_markup(
    sink: &mut Sink<'_>,
    pos: usize,
    raw: &mut Option<&'static [u8]>,
    verbatim: &mut bool,
) -> usize {
    let source = sink.source;
    let bytes = source.as_bytes();
    if starts(bytes, pos, b"<!--") {
        let stop = find(bytes, pos + 4, b"-->").map_or(bytes.len(), |index| index + 3);
        sink.emit(Some(Class::Comment), stop);
        return stop;
    }
    if matches!(at(bytes, pos + 1), b'!' | b'?') {
        let stop = find(bytes, pos, b">").map_or(bytes.len(), |index| index + 1);
        sink.emit(Some(Class::Tag), stop);
        return stop;
    }
    let closing = at(bytes, pos + 1) == b'/';
    let name = pos + 1 + usize::from(closing);
    if !at(bytes, name).is_ascii_alphabetic() {
        sink.emit(None, pos + 1);
        return pos + 1;
    }
    sink.emit(Some(Class::Punct), name);
    let name_end = skip(bytes, name, |byte| {
        byte.is_ascii_alphanumeric() || b"-_:.".contains(&byte)
    });
    sink.emit(Some(Class::Tag), name_end);
    let (mut cursor, mut self_closed) = (name_end, false);
    while cursor < bytes.len() {
        if tera_open(bytes, cursor) {
            cursor = tera(sink, cursor, verbatim);
            continue;
        }
        let byte = bytes[cursor];
        let class = match byte {
            b'>' => {
                sink.emit(Some(Class::Punct), cursor + 1);
                if !closing && !self_closed {
                    let tag = &bytes[name..name_end];
                    *raw = if tag.eq_ignore_ascii_case(b"script") {
                        Some(b"script")
                    } else if tag.eq_ignore_ascii_case(b"style") {
                        Some(b"style")
                    } else {
                        None
                    };
                }
                return cursor + 1;
            }
            b'/' => {
                self_closed = at(bytes, cursor + 1) == b'>';
                cursor += 1;
                Some(Class::Punct)
            }
            _ if byte.is_ascii_whitespace() => {
                cursor = skip(bytes, cursor, |byte| byte.is_ascii_whitespace());
                None
            }
            b'"' | b'\'' => {
                cursor = html_value(sink, cursor, verbatim);
                None
            }
            b'=' => {
                sink.emit(Some(Class::Op), cursor + 1);
                cursor = skip(bytes, cursor + 1, |byte| byte.is_ascii_whitespace());
                sink.emit(None, cursor);
                if !matches!(at(bytes, cursor), b'"' | b'\'' | b'>' | 0)
                    && !tera_open(bytes, cursor)
                {
                    cursor = skip(bytes, cursor, |byte| {
                        !byte.is_ascii_whitespace() && byte != b'>'
                    });
                    Some(Class::Str)
                } else {
                    None
                }
            }
            _ => {
                let stop = skip(bytes, cursor, |byte| {
                    !byte.is_ascii_whitespace() && !b"=>/\"'{".contains(&byte)
                });
                cursor = if stop == cursor {
                    char_end(source, cursor)
                } else {
                    stop
                };
                Some(Class::Attr)
            }
        };
        sink.emit(class, cursor);
    }
    cursor
}
/// HTML with embedded Tera. Text, script and style content stay unclassified.
fn html(sink: &mut Sink<'_>) {
    let source = sink.source;
    let bytes = source.as_bytes();
    let (mut raw, mut verbatim, mut pos) = (None::<&'static [u8]>, false, 0);
    while pos < bytes.len() {
        if verbatim {
            // A raw block ends only at its `endraw` statement.
            let mut stop = pos;
            loop {
                match find(bytes, stop, b"{%") {
                    Some(index)
                        if starts(
                            bytes,
                            skip(
                                bytes,
                                index + 2 + usize::from(at(bytes, index + 2) == b'-'),
                                |byte| byte.is_ascii_whitespace(),
                            ),
                            b"endraw",
                        ) =>
                    {
                        stop = index;
                        break;
                    }
                    Some(index) => stop = index + 2,
                    None => {
                        stop = bytes.len();
                        break;
                    }
                }
            }
            sink.emit(None, stop);
            verbatim = false;
            pos = stop;
            if pos < bytes.len() {
                pos = tera(sink, pos, &mut verbatim);
                verbatim = false;
            }
            continue;
        }
        if tera_open(bytes, pos) {
            pos = tera(sink, pos, &mut verbatim);
            continue;
        }
        if let Some(close) = raw {
            let closes = |index: usize| {
                bytes[index] == b'<'
                    && at(bytes, index + 1) == b'/'
                    && bytes
                        .get(index + 2..index + 2 + close.len())
                        .is_some_and(|name| name.eq_ignore_ascii_case(close))
            };
            let stop = (pos..bytes.len())
                .find(|&index| closes(index) || tera_open(bytes, index))
                .unwrap_or(bytes.len());
            if stop > pos {
                sink.emit(None, stop);
                pos = stop;
                continue;
            }
            raw = None;
        }
        match bytes[pos] {
            b'<' => pos = html_markup(sink, pos, &mut raw, &mut verbatim),
            b'&' => {
                let name = skip(bytes, pos + 1, |byte| {
                    byte.is_ascii_alphanumeric() || byte == b'#'
                });
                let entity = name > pos + 1 && name - pos <= 32 && at(bytes, name) == b';';
                pos = if entity { name + 1 } else { pos + 1 };
                sink.emit(entity.then_some(Class::Esc), pos);
            }
            _ => {
                pos = (pos + 1..bytes.len())
                    .find(|&index| b"<&{".contains(&bytes[index]))
                    .unwrap_or(bytes.len());
                sink.emit(None, pos);
            }
        }
    }
}

/// What a scripting language's words and delimiters are: one table drives Python,
/// JavaScript, TypeScript and SQL. Words are classed by membership and position only.
struct Lexicon {
    line_comments: &'static [&'static str],
    block_comment: Option<(&'static str, &'static str)>,
    /// Quote bytes; a backtick string spans lines.
    quotes: &'static [u8],
    /// Tripled quotes (Python) open strings that span lines.
    triple: bool,
    /// Letters that may prefix a string (Python's r, b, f, u); `r` makes it raw.
    prefixes: &'static [u8],
    /// A doubled quote stands for itself (SQL) instead of a backslash escape.
    doubled: bool,
    keywords: &'static [&'static str],
    literals: &'static [&'static str],
    types: &'static [&'static str],
    /// Keywords whose next word is a function, and whose next word is a type.
    functions: &'static [&'static str],
    declarations: &'static [&'static str],
    /// Words match keywords regardless of case (SQL).
    caseless: bool,
    /// `@name` is a decorator.
    decorators: bool,
    /// A capitalised word reads as a type.
    capitals: bool,
    operators: &'static [u8],
}
const SCRIPT_ESCAPES: Escapes = Escapes {
    single: b"\\'\"`nrtbfv0a$\n",
    hex2: true,
    unicode4: true,
    unicode8: true,
    braces: true,
    newline: true,
};
const PYTHON: Lexicon = Lexicon {
    line_comments: &["#"],
    block_comment: None,
    quotes: b"\"'",
    triple: true,
    prefixes: b"rRbBfFuU",
    doubled: false,
    keywords: &[
        "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del",
        "elif", "else", "except", "finally", "for", "from", "global", "if", "import", "in", "is",
        "lambda", "match", "case", "nonlocal", "not", "or", "pass", "raise", "return", "try",
        "while", "with", "yield",
    ],
    literals: &["True", "False", "None"],
    types: &[
        "int", "float", "str", "bytes", "bool", "list", "dict", "set", "tuple", "object", "type",
    ],
    functions: &["def"],
    declarations: &["class"],
    caseless: false,
    decorators: true,
    capitals: true,
    operators: b"+-*/%=<>!&|^~@:",
};
const JAVASCRIPT: Lexicon = Lexicon {
    line_comments: &["//"],
    block_comment: Some(("/*", "*/")),
    quotes: b"\"'`",
    triple: false,
    prefixes: b"",
    doubled: false,
    keywords: &[
        "async",
        "await",
        "break",
        "case",
        "catch",
        "class",
        "const",
        "continue",
        "debugger",
        "default",
        "delete",
        "do",
        "else",
        "export",
        "extends",
        "finally",
        "for",
        "from",
        "function",
        "if",
        "import",
        "in",
        "instanceof",
        "let",
        "new",
        "of",
        "return",
        "static",
        "super",
        "switch",
        "this",
        "throw",
        "try",
        "typeof",
        "var",
        "void",
        "while",
        "with",
        "yield",
    ],
    literals: &["true", "false", "null", "undefined", "NaN", "Infinity"],
    types: &[],
    functions: &["function"],
    declarations: &["class", "extends"],
    caseless: false,
    decorators: false,
    capitals: true,
    operators: b"+-*/%=<>!&|^~?:",
};
const TYPESCRIPT: Lexicon = Lexicon {
    keywords: &[
        "abstract",
        "as",
        "async",
        "await",
        "break",
        "case",
        "catch",
        "class",
        "const",
        "continue",
        "declare",
        "default",
        "delete",
        "do",
        "else",
        "enum",
        "export",
        "extends",
        "finally",
        "for",
        "from",
        "function",
        "if",
        "implements",
        "import",
        "in",
        "instanceof",
        "interface",
        "is",
        "keyof",
        "let",
        "namespace",
        "new",
        "of",
        "private",
        "protected",
        "public",
        "readonly",
        "return",
        "satisfies",
        "static",
        "super",
        "switch",
        "this",
        "throw",
        "try",
        "type",
        "typeof",
        "var",
        "void",
        "while",
        "yield",
    ],
    types: &[
        "string", "number", "boolean", "bigint", "symbol", "object", "unknown", "never", "any",
    ],
    declarations: &[
        "class",
        "extends",
        "implements",
        "interface",
        "type",
        "enum",
    ],
    decorators: true,
    ..JAVASCRIPT
};
const SQL: Lexicon = Lexicon {
    line_comments: &["--"],
    block_comment: Some(("/*", "*/")),
    quotes: b"'",
    triple: false,
    prefixes: b"",
    doubled: true,
    keywords: &[
        "add",
        "all",
        "alter",
        "and",
        "as",
        "asc",
        "begin",
        "between",
        "by",
        "case",
        "check",
        "commit",
        "constraint",
        "create",
        "cross",
        "default",
        "delete",
        "desc",
        "distinct",
        "drop",
        "else",
        "end",
        "exists",
        "foreign",
        "from",
        "full",
        "group",
        "having",
        "if",
        "in",
        "index",
        "inner",
        "insert",
        "into",
        "is",
        "join",
        "key",
        "left",
        "like",
        "limit",
        "not",
        "offset",
        "on",
        "or",
        "order",
        "outer",
        "primary",
        "references",
        "returning",
        "right",
        "rollback",
        "select",
        "set",
        "table",
        "then",
        "transaction",
        "union",
        "unique",
        "update",
        "using",
        "values",
        "view",
        "when",
        "where",
        "with",
    ],
    literals: &["true", "false", "null"],
    types: &[
        "integer",
        "int",
        "bigint",
        "smallint",
        "text",
        "varchar",
        "char",
        "boolean",
        "real",
        "numeric",
        "decimal",
        "date",
        "timestamp",
        "timestamptz",
        "jsonb",
        "json",
        "bytea",
        "uuid",
        "serial",
        "blob",
    ],
    functions: &[],
    declarations: &["table", "view", "index"],
    caseless: true,
    decorators: false,
    capitals: false,
    operators: b"+-*/%=<>!|:",
};
fn listed(list: &[&str], word: &str, caseless: bool) -> bool {
    list.iter().any(|item| {
        if caseless {
            item.eq_ignore_ascii_case(word)
        } else {
            *item == word
        }
    })
}
/// End of a string whose quote stands at `quote`, and whether it closed.
fn script_string(bytes: &[u8], quote: usize, lexicon: &Lexicon) -> (usize, bool) {
    let byte = bytes[quote];
    if lexicon.triple && at(bytes, quote + 1) == byte && at(bytes, quote + 2) == byte {
        return match string_close(bytes, quote + 3, &[byte; 3], true, true) {
            Some(end) => (end, true),
            None => (bytes.len(), false),
        };
    }
    if lexicon.doubled {
        let mut pos = quote + 1;
        while pos < bytes.len() {
            if bytes[pos] == byte {
                if at(bytes, pos + 1) == byte {
                    pos += 2;
                    continue;
                }
                return (pos + 1, true);
            }
            pos += 1;
        }
        return (bytes.len(), false);
    }
    match string_close(bytes, quote + 1, &[byte], true, byte == b'`') {
        Some(end) => (end, true),
        None => (line_end(bytes, quote).max(quote + 1), false),
    }
}
fn script(sink: &mut Sink<'_>, lexicon: &Lexicon) {
    let source = sink.source;
    let bytes = source.as_bytes();
    // The keyword before a name decides whether it names a function or a type.
    let (mut after, mut pos) = ("", 0);
    while pos < bytes.len() {
        let (start, byte) = (pos, bytes[pos]);
        let mut keyword = "";
        // A string prefix is at most two letters directly before a quote, at a word start.
        let prefix = skip(bytes, pos, |byte| lexicon.prefixes.contains(&byte));
        let quoted = lexicon.quotes.contains(&at(bytes, prefix))
            && prefix - pos <= 2
            && (pos == 0 || !word(bytes[pos - 1]) || prefix == pos);
        let class = if byte.is_ascii_whitespace() {
            pos = skip(bytes, pos, |byte| byte.is_ascii_whitespace());
            sink.emit(None, pos);
            continue;
        } else if lexicon
            .line_comments
            .iter()
            .any(|marker| starts(bytes, pos, marker.as_bytes()))
        {
            pos = line_end(bytes, pos).max(pos + 1);
            Some(Class::Comment)
        } else if let Some((open, close)) = lexicon
            .block_comment
            .filter(|(open, _)| starts(bytes, pos, open.as_bytes()))
        {
            pos = find(bytes, pos + open.len(), close.as_bytes())
                .map_or(bytes.len(), |index| index + close.len());
            Some(Class::Comment)
        } else if quoted {
            let raw = bytes[pos..prefix]
                .iter()
                .any(|byte| matches!(byte, b'r' | b'R'));
            let (end, closed) = script_string(bytes, prefix, lexicon);
            if closed {
                emit_string(
                    sink,
                    pos,
                    end,
                    Class::Str,
                    (!raw && !lexicon.doubled).then_some(&SCRIPT_ESCAPES),
                );
                pos = end;
                None
            } else {
                // An unclosed string takes the rest of its line; nothing in it can be placed.
                pos = end;
                Some(Class::Err)
            }
        } else if byte.is_ascii_digit() || (byte == b'.' && at(bytes, pos + 1).is_ascii_digit()) {
            pos = skip(bytes, pos, |byte| {
                byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'.'
            });
            if matches!(bytes[pos - 1], b'e' | b'E')
                && matches!(at(bytes, pos), b'+' | b'-')
                && at(bytes, pos + 1).is_ascii_digit()
            {
                pos = skip(bytes, pos + 1, |byte| {
                    byte.is_ascii_alphanumeric() || byte == b'_'
                });
            }
            Some(Class::Num)
        } else if lexicon.decorators && byte == b'@' && word_start(at(bytes, pos + 1)) {
            pos = skip(bytes, pos + 1, |byte| word(byte) || byte == b'.');
            Some(Class::Attr)
        } else if word_start(byte) || byte == b'$' {
            pos = skip(bytes, pos + 1, |byte| word(byte) || byte == b'$');
            let text = &source[start..pos];
            let member = start > 0 && bytes[start - 1] == b'.';
            if !member && listed(lexicon.keywords, text, lexicon.caseless) {
                keyword = text;
                Some(Class::Kw)
            } else if listed(lexicon.literals, text, lexicon.caseless) {
                Some(Class::Lit)
            } else if listed(lexicon.functions, after, lexicon.caseless) {
                Some(Class::Fn)
            } else if listed(lexicon.declarations, after, lexicon.caseless)
                || listed(lexicon.types, text, lexicon.caseless)
            {
                Some(Class::Type)
            } else if at(bytes, skip(bytes, pos, blank)) == b'(' {
                Some(Class::Fn)
            } else if lexicon.capitals
                && byte.is_ascii_uppercase()
                && text.bytes().any(|byte| byte.is_ascii_lowercase())
            {
                Some(Class::Type)
            } else {
                None
            }
        } else if lexicon.operators.contains(&byte) {
            pos += 1;
            while pos < bytes.len()
                && lexicon.operators.contains(&bytes[pos])
                && !lexicon
                    .line_comments
                    .iter()
                    .any(|marker| starts(bytes, pos, marker.as_bytes()))
                && !lexicon
                    .block_comment
                    .is_some_and(|(open, _)| starts(bytes, pos, open.as_bytes()))
            {
                pos += 1;
            }
            Some(Class::Op)
        } else if b"(){}[],;.".contains(&byte) {
            pos += 1;
            Some(Class::Punct)
        } else {
            pos = char_end(source, pos);
            None
        };
        sink.emit(class, pos);
        after = keyword;
    }
}

/// Unified and context diffs, one line at a time: headers, hunks, additions and removals.
fn diff(sink: &mut Sink<'_>) {
    let bytes = sink.source.as_bytes();
    let mut line = 0;
    while line < bytes.len() {
        let next = (eol(bytes, line) + 1).min(bytes.len());
        let end = line_end(bytes, line);
        let text = &bytes[line..end];
        let header = |prefixes: &[&str]| {
            prefixes
                .iter()
                .any(|prefix| text.starts_with(prefix.as_bytes()))
        };
        let class = if header(&["+++ ", "--- ", "*** "]) {
            Some(Class::Path)
        } else if text.starts_with(b"@@") {
            Some(Class::Section)
        } else if header(&[
            "diff ",
            "index ",
            "new file",
            "deleted file",
            "similarity ",
            "rename ",
            "Binary files",
            "\\ ",
        ]) {
            Some(Class::Comment)
        } else if header(&["+", ">"]) {
            Some(Class::Str)
        } else if header(&["-", "<"]) {
            // Removed lines read quietly, as output does; their sign carries the meaning.
            Some(Class::Out)
        } else {
            None
        };
        if end > line {
            sink.emit(class, end);
        }
        sink.emit(None, next);
        line = next;
    }
}

/// Markdown structure: headings, fences and their bodies, inline code, list and quote
/// markers and link targets. Emphasis stays text.
fn markdown(sink: &mut Sink<'_>) {
    let source = sink.source;
    let bytes = source.as_bytes();
    let (mut fence, mut line) = (None::<(u8, usize)>, 0);
    while line < bytes.len() {
        let next = (eol(bytes, line) + 1).min(bytes.len());
        let end = line_end(bytes, line);
        let indent = skip(bytes, line, blank).min(end);
        let marker = if indent < end { bytes[indent] } else { 0 };
        let run = if indent < end {
            skip(bytes, indent, |byte| byte == marker).min(end) - indent
        } else {
            0
        };
        sink.emit(None, indent);
        if let Some((delimiter, length)) = fence {
            if marker == delimiter
                && run >= length
                && bytes[indent + run..end].iter().all(|byte| blank(*byte))
            {
                sink.emit(Some(Class::Tag), indent + run);
                fence = None;
            } else if end > indent {
                sink.emit(Some(Class::Out), end);
            }
        } else if matches!(marker, b'`' | b'~') && run >= 3 {
            sink.emit(Some(Class::Tag), indent + run);
            let info = skip(bytes, indent + run, blank).min(end);
            sink.emit(None, info);
            if end > info {
                sink.emit(Some(Class::Attr), end);
            }
            fence = Some((marker, run));
        } else if marker == b'#' && run <= 6 && (indent + run == end || blank(bytes[indent + run]))
        {
            sink.emit(Some(Class::Section), end);
        } else {
            let mut pos = indent;
            if marker == b'>' {
                pos += 1;
                sink.emit(Some(Class::Punct), pos);
            } else if matches!(marker, b'-' | b'*' | b'+') && blank(at(bytes, indent + 1)) {
                pos += 1;
                sink.emit(Some(Class::Op), pos);
            } else if marker.is_ascii_digit() {
                let digits = skip(bytes, indent, |byte| byte.is_ascii_digit());
                if digits < end
                    && matches!(bytes[digits], b'.' | b')')
                    && blank(at(bytes, digits + 1))
                {
                    pos = digits + 1;
                    sink.emit(Some(Class::Op), pos);
                }
            }
            while pos < end {
                match bytes[pos] {
                    b'`' => {
                        let ticks = skip(bytes, pos, |byte| byte == b'`').min(end) - pos;
                        let close = (pos + ticks..end).find(|&index| {
                            bytes[index..end].starts_with(&bytes[pos..pos + ticks])
                                && at(bytes, index + ticks) != b'`'
                        });
                        match close {
                            Some(close) => {
                                sink.emit(None, pos);
                                pos = close + ticks;
                                sink.emit(Some(Class::Str), pos);
                            }
                            None => pos += ticks,
                        }
                    }
                    b']' if at(bytes, pos + 1) == b'(' => {
                        match find(&bytes[..end], pos + 2, b")") {
                            Some(close) => {
                                sink.emit(None, pos + 2);
                                if close > pos + 2 {
                                    sink.emit(Some(Class::Path), close);
                                }
                                pos = close + 1;
                            }
                            None => pos += 2,
                        }
                    }
                    _ => pos = char_end(source, pos),
                }
            }
        }
        sink.emit(None, next);
        line = next;
    }
}

/// INI, `.env` and properties files: sections, keys, values and comments.
fn ini(sink: &mut Sink<'_>) {
    let source = sink.source;
    let bytes = source.as_bytes();
    let mut line = 0;
    while line < bytes.len() {
        let next = (eol(bytes, line) + 1).min(bytes.len());
        let end = line_end(bytes, line);
        let start = skip(bytes, line, blank).min(end);
        sink.emit(None, start);
        if start < end {
            match bytes[start] {
                b';' | b'#' | b'!' => sink.emit(Some(Class::Comment), end),
                b'[' => {
                    let close = find(&bytes[..end], start, b"]").map_or(end, |index| index + 1);
                    sink.emit(Some(Class::Section), close);
                }
                _ => ini_entry(sink, start, end),
            }
        }
        sink.emit(None, next);
        line = next;
    }
}
fn ini_entry(sink: &mut Sink<'_>, mut pos: usize, end: usize) {
    let source = sink.source;
    let bytes = source.as_bytes();
    if bytes[pos..end].starts_with(b"export") && blank(at(bytes, pos + 6)) && pos + 6 < end {
        sink.emit(Some(Class::Kw), pos + 6);
        pos = skip(bytes, pos + 6, blank).min(end);
        sink.emit(None, pos);
    }
    let Some(equals) = (pos..end).find(|&index| matches!(bytes[index], b'=' | b':')) else {
        sink.emit(Some(Class::Key), end);
        return;
    };
    let key_end = (pos..equals)
        .rev()
        .find(|&index| !blank(bytes[index]))
        .map_or(pos, |index| index + 1);
    if key_end > pos {
        sink.emit(Some(Class::Key), key_end);
    }
    sink.emit(None, equals);
    sink.emit(Some(Class::Op), equals + 1);
    let value = skip(bytes, equals + 1, blank).min(end);
    sink.emit(None, value);
    let text = source[value..end].trim_end();
    let value_end = value + text.len();
    if value_end == value {
        return;
    }
    let quote = bytes[value];
    if matches!(quote, b'"' | b'\'') && text.len() > 1 && text.ends_with(char::from(quote)) {
        emit_string(
            sink,
            value,
            value_end,
            Class::Str,
            (quote == b'"').then_some(&SCRIPT_ESCAPES),
        );
    } else {
        let class = if decimal(text) || radix(text) {
            Class::Num
        } else if ["true", "false", "yes", "no", "on", "off", "null", "none"]
            .iter()
            .any(|word| word.eq_ignore_ascii_case(text))
        {
            Class::Lit
        } else {
            Class::Str
        };
        sink.emit(Some(class), value_end);
    }
}

#[cfg(test)]
#[path = "syntax_tests.rs"]
mod tests;
