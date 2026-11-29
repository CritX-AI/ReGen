// SPDX-License-Identifier: Apache-2.0
//! Encoders are selected by the caller, never inferred from a file extension.
use regen_core::{Cancellation, Error, Result, contracts::Limits};
use regen_formats::json::{Document, Kind, Node};
use serde::{Deserialize, Serialize};
use std::io::Write;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Context {
    HtmlText,
    JsonDocument,
    CssString,
    JsString,
    JsModule,
    PlainText,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Conversion {
    StringOnly,
    ExactJson,
}

/// Encode an exact, unique-key JSON value. String-only rejects all other types;
/// ExactJson renders null/false/empty containers as values, never absence.
/// JS module output is `export default <JSON>;` and is NOT an HTML script body.
pub fn encode(
    bytes: &[u8],
    context: Context,
    conversion: Conversion,
    embedded_html: bool,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    if embedded_html {
        return Err(Error::invalid(
            "embedded_html",
            "standalone JSON/CSS/JS encodings do not authorize embedded HTML script/style insertion",
        ));
    }
    let document = Document::parse_with_cancel(bytes, limits, cancel)?;
    let root = document.root();
    let mut out = regen_core::BoundedBytes::new(limits.output_bytes.min(limits.memory_bytes / 4));
    let text = match &root.kind {
        Kind::String(s) => Some(s.as_ref()),
        _ if conversion == Conversion::StringOnly => {
            return Err(Error::invalid(
                "conversion",
                "selected string-only encoder requires a string",
            )
            .at(root.span.start));
        }
        _ => None,
    };
    match context {
        Context::JsonDocument | Context::JsModule => {
            if context == Context::JsModule {
                javascript_values(root, cancel)?;
                put(&mut out, b"export default ")?;
            }
            exact_json(root, &document, &mut out, cancel)?;
            if context == Context::JsModule {
                put(&mut out, b";\n")?;
            }
        }
        Context::CssString | Context::JsString => {
            let text = text.ok_or_else(|| Error::invalid("conversion", "CSS/JS string contexts require a string; no implicit container stringification"))?;
            put(&mut out, b"\"")?;
            for c in text.chars() {
                super::check(cancel)?;
                if context == Context::CssString {
                    match c {
                        '\0' => {
                            return Err(Error::invalid(
                                "css_nul",
                                "CSS cannot round-trip a U+0000 string",
                            ));
                        }
                        '"' | '\\' | '\n' | '\r' | '\u{c}' | '<' | '>' | '&' => {
                            put(&mut out, format!("\\{:x} ", c as u32).as_bytes())?
                        }
                        c if c.is_control() => {
                            put(&mut out, format!("\\{:x} ", c as u32).as_bytes())?
                        }
                        c => character(&mut out, c)?,
                    }
                } else {
                    match c {
                        '"' => put(&mut out, b"\\\"")?,
                        '\\' => put(&mut out, b"\\\\")?,
                        '\n' => put(&mut out, b"\\n")?,
                        '\r' => put(&mut out, b"\\r")?,
                        '\t' => put(&mut out, b"\\t")?,
                        '<' => put(&mut out, b"\\u003c")?,
                        '>' => put(&mut out, b"\\u003e")?,
                        '&' => put(&mut out, b"\\u0026")?,
                        '\u{2028}' => put(&mut out, b"\\u2028")?,
                        '\u{2029}' => put(&mut out, b"\\u2029")?,
                        c if c.is_control() => {
                            put(&mut out, format!("\\u{:04x}", c as u32).as_bytes())?
                        }
                        c => character(&mut out, c)?,
                    }
                }
            }
            put(&mut out, b"\"")?;
        }
        Context::HtmlText | Context::PlainText => {
            if let Some(text) = text {
                for c in text.chars() {
                    super::check(cancel)?;
                    if context == Context::HtmlText {
                        match c {
                            '&' => put(&mut out, b"&amp;")?,
                            '<' => put(&mut out, b"&lt;")?,
                            '>' => put(&mut out, b"&gt;")?,
                            '"' => put(&mut out, b"&quot;")?,
                            '\'' => put(&mut out, b"&#39;")?,
                            c => character(&mut out, c)?,
                        }
                    } else {
                        character(&mut out, c)?;
                    }
                }
            } else {
                let mut value =
                    regen_core::BoundedBytes::new(limits.output_bytes.min(limits.memory_bytes / 8));
                exact_json(root, &document, &mut value, cancel)?;
                let value = value.into_bytes();
                // Explicit ExactJson conversion precedes HTML-text encoding.
                if context == Context::HtmlText {
                    for c in std::str::from_utf8(&value).expect("JSON UTF-8").chars() {
                        super::check(cancel)?;
                        match c {
                            '&' => put(&mut out, b"&amp;")?,
                            '<' => put(&mut out, b"&lt;")?,
                            '>' => put(&mut out, b"&gt;")?,
                            '"' => put(&mut out, b"&quot;")?,
                            '\'' => put(&mut out, b"&#39;")?,
                            c => character(&mut out, c)?,
                        }
                    }
                } else {
                    put(&mut out, &value)?;
                }
            }
        }
    }
    Ok(out.into_bytes())
}
fn put(out: &mut impl Write, bytes: &[u8]) -> Result<()> {
    out.write_all(bytes)
        .map_err(|_| Error::limit("context output"))
}
fn character(out: &mut impl Write, c: char) -> Result<()> {
    put(out, c.encode_utf8(&mut [0; 4]).as_bytes())
}
fn exact_json(
    node: &Node<'_>,
    document: &Document<'_>,
    out: &mut impl Write,
    cancel: &dyn Cancellation,
) -> Result<()> {
    super::check(cancel)?;
    match &node.kind {
        Kind::Null => put(out, b"null"),
        Kind::Bool(v) => put(out, if *v { b"true" } else { b"false" }),
        Kind::Number(_) => put(out, document.raw(node)?.as_bytes()),
        Kind::String(s) => {
            serde_json::to_writer(out, s).map_err(|_| Error::limit("JSON string output"))
        }
        Kind::Array(values) => {
            put(out, b"[")?;
            for (i, value) in values.iter().enumerate() {
                if i != 0 {
                    put(out, b",")?;
                }
                exact_json(value, document, out, cancel)?;
            }
            put(out, b"]")
        }
        Kind::Object(values) => {
            put(out, b"{")?;
            for (i, member) in values.iter().enumerate() {
                if i != 0 {
                    put(out, b",")?;
                }
                serde_json::to_writer(&mut *out, &member.key)
                    .map_err(|_| Error::limit("JSON member output"))?;
                put(out, b":")?;
                exact_json(&member.value, document, out, cancel)?;
            }
            put(out, b"}")
        }
    }
}

fn javascript_values(node: &Node<'_>, cancel: &dyn Cancellation) -> Result<()> {
    super::check(cancel)?;
    match &node.kind {
        Kind::Number(token) => {
            let value: f64 = token.parse().map_err(|_| {
                Error::invalid("javascript_number", "number is outside binary64")
                    .at(node.span.start)
            })?;
            if !value.is_finite()
                || regen_formats::json::Decimal::from_token(token)
                    != regen_formats::json::Decimal::from_token(&format!("{value:.1074}"))
            {
                return Err(Error::invalid(
                    "javascript_number",
                    "module conversion would round an exact typed number",
                )
                .at(node.span.start));
            }
        }
        Kind::Array(values) => {
            for value in values {
                javascript_values(value, cancel)?;
            }
        }
        Kind::Object(values) => {
            for member in values {
                if member.key == "__proto__" {
                    return Err(Error::invalid("javascript_prototype", "JSON __proto__ member is not an equivalent JavaScript object-literal property").at(member.key_span.start));
                }
                javascript_values(&member.value, cancel)?;
            }
        }
        _ => {}
    }
    Ok(())
}
