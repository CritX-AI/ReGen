// SPDX-License-Identifier: Apache-2.0
//! Separately selectable serde-saphyr typed observation. Its finite/i64/u64
//! visitor limits are reported as Unsupported, never converted to strings/null.
//! Exact-number correspondence remains checked by the source-lexeme comparator.
use super::{Document, Kind, NumberKind};
use crate::source::*;
use regen_core::{Cancellation, Error, Result, contracts::*};
use serde::de::{DeserializeSeed, MapAccess, SeqAccess, Visitor};
use std::fmt;

#[derive(Clone, Copy)]
struct Check<'a, 's> {
    document: &'a Document<'s>,
    index: usize,
    cancel: &'a dyn Cancellation,
    maximum: u64,
}
impl<'de> DeserializeSeed<'de> for Check<'_, '_> {
    type Value = bool;
    fn deserialize<D: serde::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> std::result::Result<bool, D::Error> {
        check_cancel(self.cancel).map_err(serde::de::Error::custom)?;
        deserializer.deserialize_any(self)
    }
}
impl<'de> Visitor<'de> for Check<'_, '_> {
    type Value = bool;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the exact YAML core typed node")
    }
    fn visit_unit<E: serde::de::Error>(self) -> std::result::Result<bool, E> {
        Ok(matches!(
            self.document.nodes[self.document.resolved(self.index)].kind,
            Kind::Null
        ))
    }
    fn visit_none<E: serde::de::Error>(self) -> std::result::Result<bool, E> {
        self.visit_unit()
    }
    fn visit_bool<E: serde::de::Error>(self, value: bool) -> std::result::Result<bool, E> {
        Ok(
            matches!(self.document.nodes[self.document.resolved(self.index)].kind, Kind::Bool(expected) if expected == value),
        )
    }
    fn visit_i64<E: serde::de::Error>(self, value: i64) -> std::result::Result<bool, E> {
        self.integer(&value.to_string())
    }
    fn visit_u64<E: serde::de::Error>(self, value: u64) -> std::result::Result<bool, E> {
        self.integer(&value.to_string())
    }
    fn visit_f64<E: serde::de::Error>(self, value: f64) -> std::result::Result<bool, E> {
        let Kind::Number {
            kind,
            value: expected,
        } = &self.document.nodes[self.document.resolved(self.index)].kind
        else {
            return Ok(false);
        };
        Ok(match kind {
            NumberKind::Float => expected
                .parse::<f64>()
                .is_ok_and(|expected| expected.to_bits() == value.to_bits()),
            NumberKind::PositiveInfinity => value == f64::INFINITY,
            NumberKind::NegativeInfinity => value == f64::NEG_INFINITY,
            NumberKind::Nan => value.is_nan(),
            NumberKind::Integer => false,
        })
    }
    fn visit_str<E: serde::de::Error>(self, value: &str) -> std::result::Result<bool, E> {
        Ok(
            matches!(&self.document.nodes[self.document.resolved(self.index)].kind, Kind::String(expected) if expected == value),
        )
    }
    fn visit_borrowed_str<E: serde::de::Error>(
        self,
        value: &'de str,
    ) -> std::result::Result<bool, E> {
        self.visit_str(value)
    }
    fn visit_string<E: serde::de::Error>(self, value: String) -> std::result::Result<bool, E> {
        self.visit_str(&value)
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut access: A) -> std::result::Result<bool, A::Error> {
        let Kind::Sequence(values) = &self.document.nodes[self.document.resolved(self.index)].kind
        else {
            return Err(serde::de::Error::custom("YAML sequence type disagreement"));
        };
        let mut matched = true;
        for index in values {
            matched &= access
                .next_element_seed(Check {
                    index: *index,
                    ..self
                })?
                .ok_or_else(|| {
                    serde::de::Error::custom("YAML sequence cardinality disagreement")
                })?;
        }
        if access.next_element::<serde::de::IgnoredAny>()?.is_some() {
            return Err(serde::de::Error::custom("extra YAML sequence value"));
        }
        Ok(matched)
    }
    fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> std::result::Result<bool, A::Error> {
        let Kind::Mapping(values) = &self.document.nodes[self.document.resolved(self.index)].kind
        else {
            return Err(serde::de::Error::custom("YAML mapping type disagreement"));
        };
        let mut count = 0;
        let mut matched = true;
        while let Some(key) = access.next_key::<String>()? {
            check_cancel(self.cancel).map_err(serde::de::Error::custom)?;
            let (_, index) = values.iter().find(|(index, _)| matches!(&self.document.nodes[self.document.resolved(*index)].kind, Kind::String(expected) if expected == &key)).ok_or_else(|| serde::de::Error::custom("YAML mapping key disagreement"))?;
            matched &= access.next_value_seed(Check {
                index: *index,
                ..self
            })?;
            count += 1;
        }
        Ok(matched && count == values.len())
    }
}
impl Check<'_, '_> {
    fn integer<E: serde::de::Error>(self, value: &str) -> std::result::Result<bool, E> {
        let Kind::Number {
            kind: NumberKind::Integer,
            value: expected,
        } = &self.document.nodes[self.document.resolved(self.index)].kind
        else {
            return Ok(false);
        };
        let expected = super::integer_decimal(expected, self.maximum, self.cancel)
            .map_err(serde::de::Error::custom)?;
        Ok(expected == value || (expected == "-0" && value == "0"))
    }
}
fn observe(source: &[u8], limits: &Limits, cancel: &dyn Cancellation) -> Result<bool> {
    let document = Document::parse_with_cancel(source, limits, cancel)?;
    let mut options = serde_saphyr::Options::default();
    options.strict_booleans = true;
    options.legacy_octal_numbers = false;
    options.duplicate_keys = serde_saphyr::DuplicateKeyPolicy::Error;
    options.merge_keys = serde_saphyr::MergeKeyPolicy::AsOrdinary;
    options.reject_unsupported_tags = true;
    options.with_snippet = false;
    options.non_finite_float_policy = serde_saphyr::NonFiniteFloatPolicy::PassThrough;
    options.alias_limits.max_total_replayed_events = limits.expansion_nodes as usize;
    options.alias_limits.max_replay_stack_depth = limits.alias_depth as usize;
    let mut budget = serde_saphyr::Budget::default();
    budget.max_documents = 1;
    budget.max_depth = limits.depth as usize;
    budget.max_events = limits.units.min(limits.memory_bytes / 256) as usize;
    budget.max_total_scalar_bytes = (limits.memory_bytes / 4) as usize;
    budget.max_recorded_anchor_bytes = (limits.memory_bytes / 4) as usize;
    options.budget = Some(budget);
    let observed = serde_saphyr::with_deserializer_from_str_with_options(
        document.source(),
        options,
        |deserializer| {
            Check {
                document: &document,
                index: document.root,
                cancel,
                maximum: limits.memory_bytes / 4,
            }
            .deserialize(deserializer)
        },
    )
    .map_err(|error| {
        if cancel.is_cancelled() {
            Error::new(
                Disposition::Cancelled,
                "cancelled",
                "YAML comparator cancelled",
            )
        } else {
            unsupported(
                "yaml_saphyr_typed_range",
                format!("separate typed parser cannot establish this input: {error}"),
                0,
            )
        }
    })?;
    if !observed {
        return Err(unsupported(
            "yaml_saphyr_type_disagreement",
            "the separate typed implementation disagrees with core-schema typing; no equivalence verdict is established",
            0,
        ));
    }
    Ok(true)
}
pub fn compare(
    left: &[u8],
    right: &[u8],
    policy: &EquivalencePolicy<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<bool> {
    if !super::compare(left, right, policy, limits, cancel)? {
        return Ok(false);
    }
    Ok(observe(left, limits, cancel)? && observe(right, limits, cancel)?)
}
