// SPDX-License-Identifier: Apache-2.0
use crate::{Error, Result, portable_path, valid_digest};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String")]
enum Format {
    #[serde(rename = "regen.copy-binding/1")]
    V1,
}

impl TryFrom<String> for Format {
    type Error = &'static str;
    fn try_from(value: String) -> std::result::Result<Self, Self::Error> {
        if value == "regen.copy-binding/1" {
            Ok(Self::V1)
        } else {
            Err("unknown copy binding format")
        }
    }
}

/// Identity of opaque installed bytes. Not an artifact or authority to parse bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopyBinding {
    format: Format,
    pub destination: String,
    #[serde(serialize_with = "decimal", deserialize_with = "parse_decimal")]
    pub length: u64,
    pub sha256: String,
    pub resource: String,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde field serializer signature"
)]
fn decimal<S: Serializer>(value: &u64, serializer: S) -> std::result::Result<S::Ok, S::Error> {
    serializer.collect_str(value)
}

fn parse_decimal<'de, D: Deserializer<'de>>(decoder: D) -> std::result::Result<u64, D::Error> {
    let value = String::deserialize(decoder)?;
    if value.starts_with(['+', '-']) || (value.len() > 1 && value.starts_with('0')) {
        return Err(D::Error::custom(
            "expected canonical unsigned decimal length",
        ));
    }
    value.parse().map_err(D::Error::custom)
}

impl CopyBinding {
    /// Construct a binding for the bytes written at `destination`.
    ///
    /// # Errors
    /// Refuses nonportable paths and noncanonical digests.
    pub fn new(destination: String, length: u64, sha256: String, resource: String) -> Result<Self> {
        let binding = Self {
            format: Format::V1,
            destination,
            length,
            sha256,
            resource,
        };
        binding.validate()?;
        Ok(binding)
    }

    /// Check the inventory fields. Unknown versions cannot be deserialized.
    ///
    /// # Errors
    /// Refuses nonportable names or an invalid digest.
    pub fn validate(&self) -> Result<()> {
        if !portable_path(&self.destination)
            || !portable_path(&self.resource)
            || !valid_digest(&self.sha256)
        {
            return Err(Error::invalid(
                "copy_binding",
                "expected portable names and lowercase SHA-256",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inventory_has_a_closed_version_and_canonical_wide_decimal_length()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        let binding = CopyBinding::new(
            "a".into(),
            u64::MAX,
            crate::sha256(b"content"),
            "asset".into(),
        )?;
        let wire = serde_json::to_string(&binding)?;
        assert!(wire.contains("\"length\":\"18446744073709551615\""));
        assert_eq!(serde_json::from_str::<CopyBinding>(&wire)?, binding);
        for bad in [
            "18446744073709551615",
            "\"18446744073709551616\"",
            "\"00\"",
            "\"+1\"",
            "\"-1\"",
        ] {
            assert!(
                serde_json::from_str::<CopyBinding>(&wire.replace("\"18446744073709551615\"", bad))
                    .is_err()
            );
        }
        assert!(
            serde_json::from_str::<CopyBinding>(
                &wire.replace("regen.copy-binding/1", "regen.copy-binding/2")
            )
            .is_err()
        );
        assert!(
            serde_json::from_str::<CopyBinding>(&wire.replace(
                "\"regen.copy-binding/1\"",
                "{\"regen.copy-binding/1\":null}"
            ))
            .is_err()
        );
        assert!(serde_json::from_str::<crate::ArtifactStorage>(&wire).is_err());
        Ok(())
    }
}
