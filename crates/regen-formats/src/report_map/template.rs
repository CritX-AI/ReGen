// SPDX-License-Identifier: Apache-2.0
//! Dialect row templates borrow the located values; no second report tree.
use super::{Fields, Row};
use serde::{Serialize, Serializer, ser::SerializeMap};
use serde_json::Value;

pub(super) fn value_set(dialect: &str) -> (&'static str, &'static [&'static str]) {
    if dialect == "sarif@2.1.0" {
        ("level", &["none", "note", "warning", "error"])
    } else {
        ("outcome", &["passed", "failed", "skipped", "error"])
    }
}
/// One SARIF result or one JUnit case. Missing slots stay absent.
#[derive(Debug)]
pub struct Item<'a>(pub(super) &'a Row);
impl Serialize for Item<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let row = self.0;
        let value = |key| row.fields.get(key).map(|s| &s.value);
        let mut m = serializer.serialize_map(None)?;
        if row.sarif {
            if let Some(rule) = value("rule") {
                m.serialize_entry("ruleId", rule)?;
            }
            for key in [
                "kind",
                "level",
                "baselineState",
                "partialFingerprints",
                "suppressions",
            ] {
                if let Some(v) = value(key) {
                    m.serialize_entry(key, v)?;
                }
            }
            if let Some(text) = value("text") {
                m.serialize_entry(
                    "message",
                    &Message {
                        text,
                        arguments: value("arguments"),
                    },
                )?;
            }
            if !row.locations.is_empty() {
                m.serialize_entry("locations", &Sites(&row.locations))?;
            }
        } else {
            for (slot, key) in [
                ("suite", "suite"),
                ("class", "classname"),
                ("case", "name"),
                ("outcome", "outcome"),
                ("text", "message"),
            ] {
                if let Some(v) = value(slot) {
                    m.serialize_entry(key, v)?;
                }
            }
            #[cfg(feature = "xml")]
            if matches!(row.implicit, Some(super::junit::Implicit::Passed)) {
                m.serialize_entry("outcome", "passed")?;
                m.serialize_entry("outcome_basis", "junit_implicit_pass")?;
            }
        }
        m.end()
    }
}
#[derive(Serialize)]
struct Message<'a> {
    text: &'a Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    arguments: Option<&'a Value>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Site<'a> {
    physical_location: Physical<'a>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Physical<'a> {
    artifact_location: Artifact<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    region: Option<Region<'a>>,
}
#[derive(Serialize)]
struct Artifact<'a> {
    uri: &'a Value,
    #[serde(rename = "uriBaseId", skip_serializing_if = "Option::is_none")]
    base: Option<&'a Value>,
}
#[derive(Serialize)]
#[serde(untagged)]
enum Region<'a> {
    Reported(&'a Value),
    Bytes {
        #[serde(rename = "byteOffset")]
        byte_offset: u64,
        #[serde(rename = "byteLength")]
        byte_length: u64,
    },
}
struct Sites<'a>(&'a [Fields]);
impl Serialize for Sites<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::{Error, SerializeSeq};
        let mut seq = s.serialize_seq(Some(self.0.len()))?;
        for site in self.0 {
            let invalid = || S::Error::custom("invalid byte location");
            let offset = |key| {
                site.get(key)
                    .and_then(|s| s.value.as_u64())
                    .ok_or_else(invalid)
            };
            // An unbound diagnostic can still report a file and line.
            let region = if let Some(r) = site.get("reported_region") {
                Some(Region::Reported(&r.value))
            } else if site.contains_key("basis") {
                None
            } else {
                let byte_offset = offset("byte_start")?;
                Some(Region::Bytes {
                    byte_offset,
                    byte_length: offset("byte_end")?
                        .checked_sub(byte_offset)
                        .ok_or_else(invalid)?,
                })
            };
            seq.serialize_element(&Site {
                physical_location: Physical {
                    artifact_location: Artifact {
                        uri: &site.get("file").ok_or_else(invalid)?.value,
                        base: site.get("uriBaseId").map(|s| &s.value),
                    },
                    region,
                },
            })?;
        }
        seq.end()
    }
}
impl Row {
    pub fn item(&self) -> Item<'_> {
        Item(self)
    }
}
impl Serialize for Row {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(None)?;
        if let Some(index) = self.run_index {
            m.serialize_entry("run_index", &index)?;
        }
        if self.non_file_locations != 0 {
            m.serialize_entry("non_file_locations", &self.non_file_locations)?;
        }
        #[cfg(feature = "xml")]
        if let Some(super::junit::Implicit::AmbiguousAt(at)) = self.implicit {
            m.serialize_entry("ambiguous_outcome_at", &at)?;
        }
        m.serialize_entry("bytes", &self.bytes)?;
        m.serialize_entry("fields", &self.fields)?;
        m.serialize_entry("locations", &self.locations)?;
        m.serialize_entry(if self.sarif { "result" } else { "case" }, &self.item())?;
        m.end()
    }
}
