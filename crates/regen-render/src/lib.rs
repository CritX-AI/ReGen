// SPDX-License-Identifier: Apache-2.0
#![cfg_attr(regen_api_no_source, doc(html_no_source))]
#![cfg_attr(
    test,
    expect(
        dead_code_pub_in_binary,
        reason = "J-TEST: the unit test binary has no downstream callers of the library's public API"
    )
)]
//! Render a report from a template and data, assemble a site or draw a diagram from a structured description.
//!
//! For the `regen` command, install [`regen-cli`](https://crates.io/crates/regen-cli)
//! with `cargo install --locked regen-cli`. See the [installation guide](https://regen.critx.ai/guide/start/#install).
#[cfg(feature = "html")]
pub mod compact;
pub mod encode;
mod evidence;
#[cfg(feature = "fonts")]
pub mod fonts;
pub mod icons;
pub mod mathml;
pub mod provider;
#[cfg(feature = "review")]
pub mod review;
#[cfg(feature = "highlight")]
pub mod syntax;
#[cfg(feature = "terms")]
pub mod terms;
pub use evidence::{CONSUMPTION_SCHEMA, RAW_SOURCE_ENCODING};
#[cfg(feature = "diagram")]
pub mod diagram;
#[cfg(feature = "exploration")]
pub mod exploration;
#[cfg(feature = "diagram")]
pub mod explorer;
#[cfg(feature = "graph")]
pub mod graph;
#[cfg(feature = "html")]
pub mod html;
#[cfg(feature = "diagram")]
pub mod showcase;
#[cfg(feature = "site")]
pub mod site;
#[cfg(feature = "tera")]
pub mod template;
#[cfg(all(feature = "html", feature = "tera"))]
pub mod template_measure;
#[cfg(any(feature = "diagram", feature = "exploration"))]
pub mod viewport;
#[cfg(all(test, any(feature = "site", feature = "exploration")))]
mod tests {
    #[test]
    fn nested_blob_origin_is_opaque() -> Result<(), url::ParseError> {
        for nested in ["blob:blob:https://example.org/", "blob:ws://example.org/"] {
            assert!(!url::Url::parse(nested)?.origin().is_tuple(), "{nested}");
        }
        Ok(())
    }
}
use regen_core::{Cancellation, Error, Result, contracts::Disposition};
use serde::{Deserialize, Serialize};
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceSpan {
    pub artifact_id: String,
    pub sha256: String,
    pub start: usize,
    pub end: usize,
}
impl SourceSpan {
    pub fn bind(artifact: &str, bytes: &[u8], range: Range<usize>) -> Result<Self> {
        if !regen_core::valid_id(artifact) || range.start > range.end || range.end > bytes.len() {
            return Err(Error::invalid(
                "source_span",
                "invalid original source occurrence",
            ));
        }
        Ok(Self {
            artifact_id: artifact.into(),
            sha256: regen_core::sha256(bytes),
            start: range.start,
            end: range.end,
        })
    }
}
pub(crate) fn check(cancel: &dyn Cancellation) -> Result<()> {
    if cancel.is_cancelled() {
        Err(Error::new(
            Disposition::Cancelled,
            "cancelled",
            "document operation cancelled",
        ))
    } else {
        Ok(())
    }
}
pub(crate) fn json(value: &impl Serialize, maximum: u64) -> Result<Vec<u8>> {
    let mut out = regen_core::BoundedBytes::new(maximum);
    serde_json::to_writer(&mut out, value).map_err(|e| Error::limit(e.to_string()))?;
    Ok(out.into_bytes())
}
// Data and control strings have different domains. Preserve data containing
// NUL without placing NUL in the host's closed control transport.
#[cfg(any(feature = "html", feature = "tera"))]
pub(crate) fn serialize_text<S: serde::Serializer>(
    text: &str,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    use serde::ser::SerializeStruct;
    if !text.contains('\0') {
        return serializer.serialize_str(text);
    }
    struct Hex<'a>(&'a str);
    impl std::fmt::Display for Hex<'_> {
        fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            for byte in self.0.as_bytes() {
                write!(out, "{byte:02x}")?;
            }
            Ok(())
        }
    }
    struct Encoded<'a>(&'a str);
    impl Serialize for Encoded<'_> {
        fn serialize<S: serde::Serializer>(
            &self,
            serializer: S,
        ) -> std::result::Result<S::Ok, S::Error> {
            serializer.collect_str(&Hex(self.0))
        }
    }
    let mut object = serializer.serialize_struct("EncodedText", 2)?;
    object.serialize_field("encoding", "utf8_hex")?;
    object.serialize_field("bytes", &Encoded(text))?;
    object.end()
}
#[cfg(any(feature = "html", feature = "tera"))]
pub(crate) fn serialize_optional_text<S: serde::Serializer>(
    text: &Option<String>,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    match text {
        None => serializer.serialize_none(),
        Some(text) => serialize_text(text, serializer),
    }
}
#[cfg(feature = "html")]
pub(crate) fn serialize_attributes<S: serde::Serializer>(
    attributes: &[(String, String, String)],
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    use serde::ser::{SerializeSeq, SerializeTuple};
    struct Text<'a>(&'a str);
    impl Serialize for Text<'_> {
        fn serialize<S: serde::Serializer>(
            &self,
            serializer: S,
        ) -> std::result::Result<S::Ok, S::Error> {
            serialize_text(self.0, serializer)
        }
    }
    struct Attribute<'a>(&'a (String, String, String));
    impl Serialize for Attribute<'_> {
        fn serialize<S: serde::Serializer>(
            &self,
            serializer: S,
        ) -> std::result::Result<S::Ok, S::Error> {
            let mut tuple = serializer.serialize_tuple(3)?;
            tuple.serialize_element(&Text(&self.0.0))?;
            tuple.serialize_element(&Text(&self.0.1))?;
            tuple.serialize_element(&Text(&self.0.2))?;
            tuple.end()
        }
    }
    let mut sequence = serializer.serialize_seq(Some(attributes.len()))?;
    for attribute in attributes {
        sequence.serialize_element(&Attribute(attribute))?;
    }
    sequence.end()
}
#[cfg(feature = "tera")]
pub(crate) fn admit<'a>(
    bytes: &'a [u8],
    limits: &regen_core::contracts::Limits,
    cancel: &dyn Cancellation,
) -> Result<&'a str> {
    // Reserve the Tera grammar's dependency-owned AST and occurrence inventory
    // before entering its parser. This is admission, not measured RSS. HTML
    // derives its own admission per storage domain (`html::parse`,
    // `html::validate`).
    regen_formats::source::admit(bytes, limits, 512, cancel)
}
