// SPDX-License-Identifier: Apache-2.0
//! The summary reader accepts whitespace and any field order. Typed objects reject repeated and unknown fields.
use super::{MAX_COUNT, SUMMARY_BYTES, invalid, measurement_operation, options};
use crate::{Result, valid_digest, valid_version};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Producer {
    version: String,
    #[serde(default, deserialize_with = "present_digest")]
    sha256: Option<String>,
}
impl super::Summary {
    /// Disclose how a conversion counted lexical and syntax units in a summary.
    /// The version 1 encoder also serves operations that do not group those units.
    ///
    /// # Errors
    ///
    /// Returns an error if the input is invalid or the updated summary exceeds its byte limit.
    pub fn with_lexical_grouping(bytes: &[u8], active: bool) -> Result<Vec<u8>> {
        operation(bytes)?;
        let mut document: serde_json::Map<String, serde_json::Value> =
            serde_json::from_slice(bytes).map_err(|e| invalid(&e.to_string()))?;
        document.insert("format".into(), "regen.run-summary/2".into());
        document.insert(
            "lexical_grouping".into(),
            serde_json::json!({"active": active, "threshold_bytes": Self::LEXICAL_THRESHOLD_BYTES}),
        );
        super::summary_bytes(&document)
    }
    pub const LEXICAL_THRESHOLD_BYTES: usize = 131_072;
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grouping {
    #[serde(rename = "active")]
    _active: bool,
    threshold_bytes: usize,
}

fn present_grouping<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Grouping>, D::Error> {
    Grouping::deserialize(d).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    basis: String,
    checks: String,
    counts: Universes,
    evidence: String,
    format: String,
    inputs: Files,
    #[serde(default, deserialize_with = "present_grouping")]
    lexical_grouping: Option<Grouping>,
    operation: String,
    outputs: Files,
    per_element: String,
    producer: Producer,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Files {
    bytes: u64,
    count: u64,
    set_sha256: String,
    #[serde(default, deserialize_with = "present_digest")]
    sha256: Option<String>,
}

fn present_digest<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

impl Files {
    fn valid(&self) -> bool {
        self.bytes <= MAX_COUNT
            && self.count <= MAX_COUNT
            && valid_digest(&self.set_sha256)
            && (self.count != 0 || (self.bytes == 0 && self.set_sha256 == crate::sha256(b"[]")))
            && (self.count == 1) == self.sha256.is_some()
            && self.sha256.as_deref().is_none_or(valid_digest)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Universes {
    domain_obligations: Universe,
    lexical_trivia: Universe,
    program_branches: Universe,
    source_bytes: Universe,
    syntax: Universe,
    typed_values: Universe,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Universe {
    Unmeasured(String),
    Measured {
        consumed: u64,
        denominator: u64,
        excluded: u64,
        failed: u64,
        mapped: u64,
        passthrough: u64,
        unknown: u64,
    },
}

impl Universe {
    fn valid(self) -> bool {
        match self {
            Self::Unmeasured(s) => s == "not_measured",
            Self::Measured {
                consumed,
                denominator,
                excluded,
                failed,
                mapped,
                passthrough,
                unknown,
            } => {
                denominator <= MAX_COUNT
                    && [consumed, excluded, failed, mapped, passthrough, unknown]
                        .into_iter()
                        .try_fold(0u64, u64::checked_add)
                        == Some(denominator)
            }
        }
    }
}

pub(super) fn operation(bytes: &[u8]) -> Result<String> {
    if bytes.len() as u64 > SUMMARY_BYTES {
        return Err(invalid("summary exceeds 4096 bytes"));
    }
    // Serde also accepts positional arrays for structs. Neither arrays nor '['
    // in any of the closed string fields are valid in this format.
    if bytes.contains(&b'[') {
        return Err(invalid("summary fields must be named"));
    }
    let doc: Document = serde_json::from_slice(bytes).map_err(|e| invalid(&e.to_string()))?;
    let c = doc.counts;
    if doc.basis != "producer"
        || doc.checks != "not_recorded"
        || doc.evidence != "summary"
        || !match (doc.format.as_str(), doc.lexical_grouping) {
            ("regen.run-summary/1", None) => true,
            ("regen.run-summary/2", Some(grouping)) => {
                grouping.threshold_bytes == super::Summary::LEXICAL_THRESHOLD_BYTES
            }
            _ => false,
        }
        || doc.per_element != "not_recorded"
        || options(&doc.operation).is_none()
        || !doc
            .producer
            .sha256
            .as_deref()
            .map_or_else(|| measurement_operation(&doc.operation), valid_digest)
        || !valid_version(&doc.producer.version)
        || !doc.inputs.valid()
        || !doc.outputs.valid()
        || ![
            c.domain_obligations,
            c.lexical_trivia,
            c.program_branches,
            c.source_bytes,
            c.syntax,
            c.typed_values,
        ]
        .into_iter()
        .all(Universe::valid)
    {
        return Err(invalid("invalid run summary"));
    }
    Ok(doc.operation)
}
