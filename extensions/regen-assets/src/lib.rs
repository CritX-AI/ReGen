// SPDX-License-Identifier: Apache-2.0
#![cfg_attr(regen_api_no_source, doc(html_no_source))]
//! Register an asset provider to inventory or copy files in a build plan.
//!
//! For the `regen` command, install [`regen-cli`](https://crates.io/crates/regen-cli)
//! with `cargo install --locked regen-cli`. See the [installation guide](https://regen.critx.ai/guide/start/#install).
use regen_core::{Cancellation, Error, Result, contracts::*};
use serde::{Deserialize, Serialize};
pub mod inventory;
#[cfg(feature = "native")]
pub mod native;
pub mod provider;
pub use provider::AssetProvider;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    Copy,
    Css,
    Javascript,
    Scss,
    Sass,
}
impl Language {
    pub fn profile(self) -> &'static str {
        match self {
            Self::Copy => "asset-inventory-and-opaque-copy",
            Self::Javascript => "javascript-pinned-asset-transform",
            Self::Css | Self::Scss | Self::Sass => "css-pinned-asset-transform",
        }
    }
}
#[derive(Serialize)]
pub struct NativeResource<'a> {
    pub path: &'a str,
    pub source: &'a str,
    pub syntax: &'a str,
    pub mode: &'a str,
    pub aliases: &'a [String],
}
#[derive(Serialize)]
pub struct NativeRequest<'a> {
    pub format: &'static str,
    pub language: Language,
    pub mode: &'a str,
    pub path: &'a str,
    pub source: &'a str,
    pub transform: bool,
    pub minify: bool,
    pub maximum_units: u64,
    pub resources: &'a [NativeResource<'a>],
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub universe: Universe,
    pub kind: String,
    pub start: Option<usize>,
    pub end: Option<usize>,
    pub path: Vec<String>,
    pub value: String,
    pub value_encoding: String,
    pub path_encodings: Vec<String>,
    #[serde(default)]
    pub artifact: Option<String>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Import {
    pub request: String,
    pub request_encoding: String,
    pub kind: String,
    pub start: Option<usize>,
    pub end: Option<usize>,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub artifact: Option<String>,
    #[serde(default)]
    pub language: Option<Language>,
}
impl Import {
    pub fn decoded_request(&self) -> Result<std::borrow::Cow<'_, str>> {
        decode_text(&self.request, &self.request_encoding)
    }
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DependencyFragment {
    pub css: String,
    pub css_encoding: String,
    pub artifact: String,
    pub start: usize,
    pub end: usize,
    pub import_rule: bool,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeResult {
    pub format: String,
    pub disposition: Disposition,
    pub output: String,
    pub output_encoding: String,
    pub events: Vec<Event>,
    pub imports: Vec<Import>,
    pub diagnostics: Vec<String>,
    pub dependency_fragments: Vec<DependencyFragment>,
}
impl NativeResult {
    pub fn decoded_output(&self) -> Result<std::borrow::Cow<'_, str>> {
        decode_text(&self.output, &self.output_encoding)
    }
}
fn decode_text<'a>(value: &'a str, encoding: &str) -> Result<std::borrow::Cow<'a, str>> {
    use std::borrow::Cow;
    match encoding {
        "text" => Ok(Cow::Borrowed(value)),
        "utf8-bytes-hex" => {
            let length = decoded_length(value, encoding)?;
            let mut bytes = Vec::new();
            bytes
                .try_reserve_exact(length)
                .map_err(|_| Error::limit("native decoded text allocation"))?;
            for pair in value.as_bytes().as_chunks::<2>().0 {
                bytes.push(hex_byte(pair)?);
            }
            String::from_utf8(bytes)
                .map(Cow::Owned)
                .map_err(|_| Error::invalid("native_encoding", "output is not UTF8"))
        }
        "utf16-code-units-hex" => {
            let length = decoded_length(value, encoding)?;
            let mut text = String::new();
            text.try_reserve_exact(length)
                .map_err(|_| Error::limit("native decoded text allocation"))?;
            let units = value
                .as_bytes()
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| Ok(u16::from_be_bytes([hex_byte(&p[..2])?, hex_byte(&p[2..])?])));
            let mut validated = units.map(|u: Result<u16>| {
                u.expect("decoded_length already validated hexadecimal units")
            });
            for scalar in char::decode_utf16(&mut validated) {
                text.push(scalar.map_err(|_|Error::invalid("native_encoding","generated text contains unpaired UTF16; encoded observations remain intact"))?);
            }
            Ok(Cow::Owned(text))
        }
        _ => Err(Error::invalid("native_encoding", "unknown text encoding")),
    }
}
fn hex_byte(pair: &[u8]) -> Result<u8> {
    let digit = |byte: u8| match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        _ => Err(Error::invalid("native_encoding", "noncanonical hex digit")),
    };
    Ok((digit(pair[0])? << 4) | digit(pair[1])?)
}
fn decoded_length(value: &str, encoding: &str) -> Result<usize> {
    match encoding {
        "text" => Ok(value.len()),
        "utf8-bytes-hex" => {
            if !value.len().is_multiple_of(2) {
                return Err(Error::invalid("native_encoding", "odd hexadecimal length"));
            }
            for p in value.as_bytes().as_chunks::<2>().0 {
                hex_byte(p)?;
            }
            Ok(value.len() / 2)
        }
        "utf16-code-units-hex" => {
            if !value.len().is_multiple_of(4) {
                return Err(Error::invalid(
                    "native_encoding",
                    "invalid UTF16 code unit encoding",
                ));
            }
            for p in value.as_bytes().as_chunks::<2>().0 {
                hex_byte(p)?;
            }
            let units = value.as_bytes().as_chunks::<4>().0.iter().map(|p| {
                u16::from_be_bytes([
                    hex_byte(&p[..2]).expect("validated hex"),
                    hex_byte(&p[2..]).expect("validated hex"),
                ])
            });
            char::decode_utf16(units).try_fold(0usize,|length,c|length.checked_add(c.map_err(|_|Error::invalid("native_encoding","generated text contains unpaired UTF16; encoded observations remain intact"))?.len_utf8()).ok_or_else(||Error::limit("native decoded text length")))
        }
        _ => Err(Error::invalid("native_encoding", "unknown text encoding")),
    }
}
/// A native parser/transform execution binding, separate from adapter identity.
/// Implementations must inspect only request bytes, not original source paths.
pub trait Engine {
    fn closure_sha256(&self) -> &str;
    fn start<'a>(
        &'a self,
        limits: &'a Limits,
        cancel: &'a dyn Cancellation,
    ) -> Result<Box<dyn EngineSession + 'a>>;
}
/// One invocation owns verification, deadlines and every recursive parser call.
pub trait EngineSession {
    fn evaluate(&mut self, request: &NativeRequest<'_>) -> Result<NativeResult>;
    fn evidence(&self, maximum: u64, cancel: &dyn Cancellation) -> Result<Vec<u8>>;
    /// Original invocation failure and already-decoded recursive prefixes.
    /// Absence means no failure / no detached prefix, never assumed completeness.
    fn failure(&self) -> Option<&Error>;
    fn retained_results(&self) -> &[NativeResult];
}
pub(crate) fn copy_error(error: &Error) -> Error {
    error.clone()
}
pub fn cancelled(cancel: &dyn Cancellation) -> Result<()> {
    if cancel.is_cancelled() {
        Err(Error::new(
            Disposition::Cancelled,
            "cancelled",
            "asset operation cancelled",
        ))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod decoding_tests {
    use super::*;
    #[test]
    fn encoded_text_uses_one_exact_output_buffer() {
        for (value, encoding, expected) in [
            ("6100f09f9880", "utf8-bytes-hex", "a\0😀"),
            ("00610000d83dde00", "utf16-code-units-hex", "a\0😀"),
        ] {
            assert_eq!(decoded_length(value, encoding).unwrap(), expected.len());
            assert_eq!(&*decode_text(value, encoding).unwrap(), expected);
        }
        assert!(matches!(
            decode_text("ordinary", "text").unwrap(),
            std::borrow::Cow::Borrowed(_)
        ));
        for value in ["d800", "dc00", "d8000061", "ffff0", "GGGG"] {
            assert!(decode_text(value, "utf16-code-units-hex").is_err());
        }
        assert!(decode_text("ff", "utf8-bytes-hex").is_err());
    }
    #[test]
    fn fixed_hex_chunks_reject_trailing_fragments_instead_of_dropping_them() {
        for (value, encoding) in [
            ("6", "utf8-bytes-hex"),
            ("616", "utf8-bytes-hex"),
            ("006", "utf16-code-units-hex"),
            ("0061006", "utf16-code-units-hex"),
        ] {
            let error = decode_text(value, encoding).unwrap_err();
            assert_eq!(error.code, "native_encoding");
            assert_eq!(error.disposition, Disposition::InvalidInput);
        }
        for encoding in ["utf8-bytes-hex", "utf16-code-units-hex"] {
            assert_eq!(&*decode_text("", encoding).unwrap(), "");
        }
    }
    #[test]
    fn failure_copy_preserves_budget_identity_and_location() {
        let error = Error::limit("native retained data").at(7);
        let copied = copy_error(&error);
        assert_eq!(
            (copied.disposition, copied.code, copied.offset, copied.phase),
            (error.disposition, error.code, error.offset, error.phase)
        );
        assert_eq!(copied.message, error.message);
    }
}
