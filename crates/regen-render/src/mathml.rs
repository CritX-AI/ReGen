// SPDX-License-Identifier: Apache-2.0
//! Bounded TeX expressions for native `MathML` Core. The grammar accepts at most
//! 8192 UTF-8 bytes, 1024 non-whitespace tokens and 32 nested groups, fences
//! or environments. Commands have fixed arity and cannot expand other input.

mod symbols;
#[cfg(test)]
mod tests;

use std::fmt;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MathError {
    /// Zero-based UTF-8 byte in the expression, or its length for missing input.
    pub offset: usize,
    pub message: String,
}

impl fmt::Display for MathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "math byte {}: {}", self.offset, self.message)
    }
}
impl std::error::Error for MathError {}

type Result<T> = std::result::Result<T, MathError>;

/// Render one inline expression without its dollar delimiters.
///
/// # Errors
/// Returns the first invalid token, missing argument or exceeded limit.
pub fn render_inline(tex: &str) -> Result<String> {
    let body = expression(tex, false)?;
    Ok(format!("<math>{body}</math>"))
}

/// Render a display expression with limits under and over large operators.
///
/// # Errors
/// Returns the first invalid token, missing argument or exceeded limit.
pub fn render_display(tex: &str) -> Result<String> {
    let body = expression(tex, true)?;
    Ok(format!(
        r#"<span class="guide-math-block"><math display="block">{body}</math></span>"#
    ))
}

fn error(offset: usize, message: impl Into<String>) -> MathError {
    MathError {
        offset,
        message: message.into(),
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[derive(Clone, Copy)]
struct Token<'a> {
    at: usize,
    value: &'a str,
}

fn tokenize(tex: &str) -> Result<Vec<Token<'_>>> {
    if tex.len() > 8192 {
        return Err(error(
            8192,
            format!("{} bytes exceed 8192; split the expression", tex.len()),
        ));
    }
    if let Some((at, _)) = tex
        .char_indices()
        .find(|&(_, c)| c.is_ascii_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(error(at, "remove the control character"));
    }
    let mut tokens = Vec::new();
    let mut rest = tex.trim_start();
    while let Some(first) = rest.chars().next() {
        let at = tex.len() - rest.len();
        if tokens.len() == 1024 {
            return Err(error(at, "token 1025 exceeds 1024; split the expression"));
        }
        let tail = rest.split_at(first.len_utf8()).1;
        let end = match first {
            '\\' => match tail.chars().next() {
                None => return Err(error(at, "supply a command after the backslash")),
                Some('a'..='z' | 'A'..='Z') => {
                    tail.trim_start_matches(|c: char| c.is_ascii_alphabetic())
                }
                Some(c) => tail.split_at(c.len_utf8()).1,
            },
            'a'..='z' | 'A'..='Z' => tail.trim_start_matches(|c: char| c.is_ascii_alphabetic()),
            '0'..='9' => {
                let digits = |s: char| s.is_ascii_digit();
                let after = tail.trim_start_matches(digits);
                after
                    .strip_prefix('.')
                    .filter(|s| s.starts_with(digits))
                    .map_or(after, |s| s.trim_start_matches(digits))
            }
            _ => tail,
        };
        tokens.push(Token {
            at,
            value: rest.split_at(rest.len() - end.len()).0,
        });
        rest = end.trim_start();
    }
    Ok(tokens)
}

fn expression(tex: &str, display: bool) -> Result<String> {
    let tokens = tokenize(tex)?;
    let mut parser = Parser {
        tex,
        tokens: &tokens,
        display,
    };
    let body = parser.row(0, false)?;
    if parser.peek() != "" {
        return Err(parser.problem("remove the unmatched closing token or supply its opener"));
    }
    Ok(body)
}

struct Parser<'a> {
    tex: &'a str,
    tokens: &'a [Token<'a>],
    display: bool,
}

impl<'a> Parser<'a> {
    fn current(&self) -> Token<'a> {
        self.tokens.first().copied().unwrap_or(Token {
            at: self.tex.len(),
            value: "",
        })
    }

    fn peek(&self) -> &'a str {
        self.current().value
    }

    fn take(&mut self) -> Token<'a> {
        let token = self.current();
        if let Some((_, rest)) = self.tokens.split_first() {
            self.tokens = rest;
        }
        token
    }

    fn problem(&self, message: impl Into<String>) -> MathError {
        error(self.current().at, message)
    }

    fn require(&mut self, value: &str) -> Result<Token<'a>> {
        if self.peek() != value {
            return Err(self.problem(format!("expected {value}, found {:?}", self.peek())));
        }
        Ok(self.take())
    }

    fn deeper(&self, depth: u8) -> Result<u8> {
        if depth >= 32 {
            Err(self.problem("depth 33 exceeds 32; simplify the nested expression"))
        } else {
            Ok(depth + 1)
        }
    }

    fn row(&mut self, depth: u8, group: bool) -> Result<String> {
        let mut out = String::new();
        let mut count = 0;
        while !matches!(self.peek(), "" | "}" | r"\right" | r"\end" | "&" | r"\\") {
            let limits = self.display && symbols::large(self.peek()).is_some();
            let base = self.atom(depth)?;
            out.push_str(&self.scripts(depth, base, limits)?);
            count += 1;
        }
        if count == 0 {
            return Err(self.problem("supply a nonempty math expression"));
        }
        if group && count > 1 {
            Ok(format!("<mrow>{out}</mrow>"))
        } else {
            Ok(out)
        }
    }

    fn group(&mut self, depth: u8) -> Result<String> {
        let depth = self.deeper(depth)?;
        self.require("{")?;
        let body = self.row(depth, true)?;
        self.require("}")?;
        Ok(body)
    }

    fn scripts(&mut self, depth: u8, base: String, limits: bool) -> Result<String> {
        let (mut sub, mut sup) = (None, None);
        while matches!(self.peek(), "_" | "^") {
            let script = self.take();
            let slot = if script.value == "_" {
                &mut sub
            } else {
                &mut sup
            };
            if slot.is_some() {
                return Err(error(
                    script.at,
                    "use one subscript and one superscript per base",
                ));
            }
            *slot = Some(self.atom(depth)?);
        }
        let (lower, upper, both) = if limits {
            ("munder", "mover", "munderover")
        } else {
            ("msub", "msup", "msubsup")
        };
        Ok(match (sub, sup) {
            (Some(a), Some(b)) => format!("<{both}>{base}{a}{b}</{both}>"),
            (Some(a), None) => format!("<{lower}>{base}{a}</{lower}>"),
            (None, Some(b)) => format!("<{upper}>{base}{b}</{upper}>"),
            (None, None) => base,
        })
    }

    // Text arguments are literal, except for the fixed escaped punctuation.
    // Preserve spaces between tokens, including leading and trailing spaces.
    fn literal(&mut self, depth: u8) -> Result<String> {
        self.deeper(depth)?;
        let mut start = self.require("{")?.at + 1;
        let mut out = String::new();
        loop {
            let token = self.take();
            out.push_str(self.tex.split_at(token.at).0.split_at(start).1);
            match token.value {
                "}" if out.trim().is_empty() => {
                    return Err(error(token.at, "supply a nonempty text argument"));
                }
                "}" => return Ok(out),
                "" | "{" => {
                    return Err(error(
                        token.at,
                        "close the text argument with } or escape literal braces",
                    ));
                }
                r"\_" | r"\%" | r"\&" | r"\#" | r"\{" | r"\}" | r"\ " => {
                    out.push_str(token.value.split_at(1).1);
                }
                t if t.starts_with('\\') => {
                    return Err(error(
                        token.at,
                        format!("remove unsupported text command {t}"),
                    ));
                }
                t => out.push_str(t),
            }
            start = token.at + token.value.len();
        }
    }

    fn atom(&mut self, depth: u8) -> Result<String> {
        if self.peek() == "{" {
            return self.group(depth);
        }
        let Token { at, value } = self.take();
        match value {
            "" | "_" | "^" | "}" | "&" | r"\\" | r"\end" | r"\right" => {
                Err(error(at, "supply an operand or a braced argument here"))
            }
            r"\left" => {
                let depth = self.deeper(depth)?;
                let left = self.fence()?;
                let row = self.row(depth, false)?;
                self.require(r"\right")?;
                let right = self.fence()?;
                Ok(format!("<mrow>{left}{row}{right}</mrow>"))
            }
            r"\begin" => self.environment(depth),
            r"\frac" | r"\underset" | r"\overset" => {
                let a = self.group(depth)?;
                let b = self.group(depth)?;
                Ok(match value {
                    r"\frac" => format!("<mfrac>{a}{b}</mfrac>"),
                    r"\underset" => format!("<munder>{b}{a}</munder>"),
                    _ => format!("<mover>{b}{a}</mover>"),
                })
            }
            r"\sqrt" => Ok(format!("<msqrt>{}</msqrt>", self.group(depth)?)),
            r"\overline" | r"\bar" | r"\hat" | r"\tilde" | r"\vec" => {
                let accent = match value {
                    r"\hat" => "^",
                    r"\tilde" => "~",
                    r"\vec" => "→",
                    _ => "¯",
                };
                Ok(format!(
                    r#"<mover accent="true">{}<mo>{accent}</mo></mover>"#,
                    self.group(depth)?
                ))
            }
            r"\mathbb" => {
                let symbol = match self.literal(depth)?.trim() {
                    "N" => "ℕ",
                    "Z" => "ℤ",
                    "B" => "𝔹",
                    "Q" => "ℚ",
                    "R" => "ℝ",
                    _ => return Err(error(at, r"use \mathbb with N, Z, B, Q or R")),
                };
                Ok(format!("<mi>{symbol}</mi>"))
            }
            r"\text" => Ok(format!("<mtext>{}</mtext>", escape(&self.literal(depth)?))),
            r"\mathtt" | r"\mathbf" | r"\mathsf" | r"\mathrm" | r"\operatorname" => {
                let variant = match value {
                    r"\mathtt" => "monospace",
                    r"\mathbf" => "bold",
                    r"\mathsf" => "sans-serif",
                    _ => "normal",
                };
                Ok(format!(
                    r#"<mi mathvariant="{variant}">{}</mi>"#,
                    escape(&self.literal(depth)?)
                ))
            }
            _ => symbols::render(value).ok_or_else(|| {
                error(
                    at,
                    format!("replace unsupported math token {value:?} with a supported symbol"),
                )
            }),
        }
    }

    fn fence(&mut self) -> Result<String> {
        let Token { at, value } = self.take();
        if value == "." {
            return Ok(String::new());
        }
        let mark = symbols::delimiter(value)
            .ok_or_else(|| error(at, "use a delimiter or . for an invisible delimiter"))?;
        Ok(format!("<mo>{mark}</mo>"))
    }

    fn environment(&mut self, depth: u8) -> Result<String> {
        let name = self.literal(depth)?;
        let depth = self.deeper(depth)?;
        if !matches!(name.as_str(), "cases" | "aligned") {
            return Err(self.problem("use a cases or aligned environment"));
        }
        let mut out = String::from("<mtable><mtr>");
        loop {
            out.push_str("<mtd>");
            out.push_str(&self.row(depth, false)?);
            out.push_str("</mtd>");
            match self.take().value {
                "&" => (),
                r"\\" => out.push_str("</mtr><mtr>"),
                r"\end" => {
                    self.require("{")?;
                    self.require(&name)?;
                    self.require("}")?;
                    break;
                }
                _ => {
                    return Err(self.problem(format!(r"close the environment with \end{{{name}}}")));
                }
            }
        }
        out.push_str("</mtr></mtable>");
        if name == "cases" {
            Ok(format!("<mrow><mo>{{</mo>{out}</mrow>"))
        } else {
            Ok(out)
        }
    }
}
