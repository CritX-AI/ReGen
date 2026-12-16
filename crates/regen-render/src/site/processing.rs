// SPDX-License-Identifier: Apache-2.0
//! Build observations and complete-record edits for the delivered site bytes.
use serde::{Deserialize, Serialize};
use std::{borrow::Cow, collections::BTreeMap, ops::Range};

pub const SCHEMA: &[u8] = include_bytes!("../../contracts/site-processing.schema.json");
pub const FORMAT: &str = "regen.site-processing/1";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub bytes: u64,
    pub sha256: String,
}
impl Binding {
    #[must_use]
    pub fn of(bytes: &[u8]) -> Self {
        Self {
            bytes: bytes.len() as u64,
            sha256: regen_core::sha256(bytes),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub start: usize,
    pub end: usize,
    pub replacement: Cow<'static, str>,
}
impl Edit {
    #[must_use]
    pub fn new(range: Range<usize>, replacement: &[u8]) -> Self {
        // All three compactors only delete bytes or insert one ASCII whitespace byte.
        let replacement = match replacement {
            b"" => Cow::Borrowed(""),
            b" " => Cow::Borrowed(" "),
            b"\n" => Cow::Borrowed("\n"),
            b"\r" => Cow::Borrowed("\r"),
            b"\t" => Cow::Borrowed("\t"),
            other => Cow::Owned(String::from_utf8_lossy(other).into_owned()),
        };
        Self {
            start: range.start,
            end: range.end,
            replacement,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Derived {
    pub key: String,
    pub inputs: Vec<String>,
    pub recipe: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub path: String,
    pub processor: String,
    pub input: Binding,
    pub delivered: Binding,
    pub edits: Vec<Edit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub derived: Option<Derived>,
}

#[derive(Debug, Serialize)]
pub struct Notice {
    pub path: String,
    pub reason: String,
}
#[derive(Debug, Serialize)]
pub struct Guard {
    pub path: String,
    pub offset: usize,
}
#[derive(Debug, Default, Serialize)]
pub struct Counts {
    /// Compactor invocations, including attempts that deliver the original.
    pub processed: u64,
    /// Image variants installed (new and reused); absent for compactors.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variants: Option<u64>,
    pub unchanged: Vec<Notice>,
    pub discarded: Vec<Notice>,
    pub bytes_before: u64,
    pub bytes_after: u64,
    pub derived_created: u64,
    pub derived_reused: u64,
}

#[derive(Debug, Default)]
pub struct Processing {
    pub processors: BTreeMap<&'static str, Counts>,
    pub guards: Vec<Guard>,
    /// Only complete evidence retains edit lists.
    pub records: Vec<Record>,
    /// Checked helper records and their derivation inputs, at complete only.
    pub derived_images: Vec<DerivedImage>,
}

#[derive(Debug, Serialize)]
pub struct DerivedImage {
    pub key: String,
    pub inputs: [String; 1],
    pub normalized_recipe: serde_json::Value,
    pub helper_identity: String,
    pub record: serde_json::Value,
}
