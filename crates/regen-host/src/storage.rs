// SPDX-License-Identifier: Apache-2.0
use crate::{Limits, time, time::Budget};
use regen_core::{Error, Result};
use regen_state::{store::*, wire};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Payload {
    encoding: Encoding,
    data: std::sync::Arc<str>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Encoding {
    Utf8,
    Hex,
}
impl Payload {
    pub fn capture(bytes: &[u8]) -> Self {
        match std::str::from_utf8(bytes) {
            Ok(s) => Self {
                encoding: Encoding::Utf8,
                data: s.into(),
            },
            Err(_) => {
                let mut data = String::with_capacity(bytes.len() * 2);
                const HEX: &[u8] = b"0123456789abcdef";
                for b in bytes {
                    data.push(HEX[(b >> 4) as usize] as char);
                    data.push(HEX[(b & 15) as usize] as char);
                }
                Self {
                    encoding: Encoding::Hex,
                    data: data.into(),
                }
            }
        }
    }
    pub fn bytes(&self, maximum: usize) -> Result<std::borrow::Cow<'_, [u8]>> {
        match self.encoding {
            Encoding::Utf8 => {
                if self.data.len() > maximum {
                    return Err(Error::limit("state payload"));
                }
                Ok(std::borrow::Cow::Borrowed(self.data.as_bytes()))
            }
            Encoding::Hex => {
                if !self.data.len().is_multiple_of(2) || self.data.len() / 2 > maximum {
                    return Err(Error::limit("binary state payload"));
                }
                let digit = |b: u8| -> Result<u8> {
                    match b {
                        b'0'..=b'9' => Ok(b - b'0'),
                        b'a'..=b'f' => Ok(b - b'a' + 10),
                        _ => Err(Error::invalid("payload_encoding", "invalid hex")),
                    }
                };
                self.data
                    .as_bytes()
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|p| Ok(digit(p[0])? * 16 + digit(p[1])?))
                    .collect::<Result<Vec<_>>>()
                    .map(std::borrow::Cow::Owned)
            }
        }
    }
}
/// A leaf storage contract, not a changed regen.state/1 wire shape. Artifact payloads are
/// exact bytes; receipts have independent canonical byte custody and never get rewritten.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stored {
    pub storage_format: StorageFormat,
    pub schema_version: u32,
    pub envelope: StateEnvelope,
    pub state_payload: Payload,
    pub receipt_bytes: Vec<std::sync::Arc<str>>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum StorageFormat {
    #[serde(rename = "regen.host.storage/1")]
    V1,
}
impl Stored {
    pub fn payload(&self, limits: &Limits) -> Result<Vec<u8>> {
        Ok(self.state_payload.bytes(limits.state_bytes)?.into_owned())
    }
    pub fn seal(&mut self) -> Result<()> {
        self.envelope.head.receipt_inventory_sha256 = receipt_inventory(&self.envelope.receipts)?;
        self.envelope.head.seal()
    }
    pub fn append(&mut self, receipt: MutationReceipt) -> Result<()> {
        self.receipt_bytes.push(
            String::from_utf8(regen_state::metadata_json(&receipt)?)
                .map_err(|_| Error::invalid("receipt", "UTF8"))?
                .into(),
        );
        self.envelope.receipts.push(receipt);
        Ok(())
    }
    pub fn validate(&self, limits: &Limits, budget: &Budget<'_>) -> Result<()> {
        budget.check()?;
        if self.schema_version != 1 {
            return Err(Error::invalid(
                "migration_required",
                "unsupported storage schema version; explicit migration required",
            ));
        }
        let e = &self.envelope;
        e.head.validate()?;
        e.sync_profile.validate()?;
        e.state.artifact.validate()?;
        e.state.schema.validate()?;
        if e.backend == Backend::Delegated
            || e.state.schema != e.head.model.state_schema
            || e.state.artifact.digest() != e.head.state_sha256
            || e.state.artifact.len() > limits.state_bytes as u64
            || e.receipts.len() > limits.receipts
            || self.receipt_bytes.len() != e.receipts.len()
        {
            return Err(Error::invalid("corrupt_state", "state envelope binding"));
        }
        let payload = self.state_payload.bytes(limits.state_bytes)?;
        e.state.artifact.verify(&payload)?;
        time::seconds(&e.receipt_floor)?;
        let mut ids = std::collections::BTreeSet::new();
        for (r, bytes) in e.receipts.iter().zip(&self.receipt_bytes) {
            budget.check()?;
            if !ids.insert((
                &r.expected_head.workspace,
                &r.expected_head.epoch,
                &r.request_id,
            )) || !regen_core::valid_id(&r.request_id)
                || !regen_core::valid_digest(&r.request_sha256)
                || r.expected_head.workspace != e.head.workspace
                || r.expected_head.epoch != e.head.epoch
                || r.expected_head.lineage != e.head.lineage
                || r.expected_head.model != e.head.model
                || regen_state::metadata_json(r)? != bytes.as_bytes()
            {
                return Err(Error::invalid("corrupt_state", "receipt byte custody"));
            }
            r.expected_head.validate()?;
            for b in [&r.actor_binding, &r.session_binding] {
                if !regen_core::valid_digest(&b.sha256) || b.bytes > 2_147_483_648 {
                    return Err(Error::invalid("corrupt_state", "actor/session identity"));
                }
            }
            let recorded = time::seconds(&r.recorded_at)?;
            let until = time::seconds(&r.retain_until)?;
            if until
                != recorded
                    .checked_add(86400)
                    .ok_or_else(|| Error::limit("retention timestamp"))?
                || recorded < time::seconds(&e.receipt_floor)?
                || r.expected_head.metadata_revision >= e.head.metadata_revision
            {
                return Err(Error::invalid("corrupt_state", "receipt retention/order"));
            }
            match &r.disposition {
                MutationDisposition::Unresolved(_) => {
                    return Err(Error::invalid(
                        "corrupt_state",
                        "unresolved cannot replace recorded disposition",
                    ));
                }
                MutationDisposition::Committed(c) => {
                    if c.head.workspace != e.head.workspace
                        || c.head.epoch != e.head.epoch
                        || c.head.lineage != e.head.lineage
                        || c.head.model != e.head.model.model
                        || c.head.revision > e.head.revision
                        || c.head.metadata_revision > e.head.metadata_revision
                        || c.head.metadata_revision != r.expected_head.metadata_revision + 1
                        || c.head.revision < r.expected_head.revision
                        || c.head.revision > r.expected_head.revision + 1
                        || !regen_core::valid_digest(&c.head.state_sha256)
                    {
                        return Err(Error::invalid("corrupt_state", "committed state binding"));
                    }
                }
                MutationDisposition::Conflict(c) => {
                    c.actual_head.validate()?;
                    if c.actual_head.workspace != e.head.workspace
                        || c.actual_head.epoch != e.head.epoch
                        || c.actual_head.lineage != e.head.lineage
                        || c.actual_head.model != e.head.model
                    {
                        return Err(Error::invalid("corrupt_state", "conflict head context"));
                    }
                }
                MutationDisposition::Rejected(r) => {
                    if r.diagnostics.len() > 128 {
                        return Err(Error::limit("receipt diagnostics"));
                    }
                    for diagnostic in &r.diagnostics {
                        diagnostic.validate()?;
                    }
                }
            }
        }
        if receipt_inventory(&e.receipts)? != e.head.receipt_inventory_sha256 {
            return Err(Error::invalid("corrupt_state", "receipt inventory digest"));
        }
        budget.check()
    }
}
/// Bounded serializer: refuses output growth, rather than checking after a giant allocation.
pub(crate) struct BoundedWriter {
    pub bytes: Vec<u8>,
    maximum: usize,
    exceeded: bool,
}
impl BoundedWriter {
    pub fn new(maximum: usize) -> Self {
        Self {
            bytes: Vec::new(),
            maximum,
            exceeded: false,
        }
    }
    pub(crate) fn json(&mut self, value: &impl Serialize) -> Result<()> {
        self.bytes.clear();
        self.exceeded = false;
        let result = serde_json::to_writer(&mut *self, value);
        if self.exceeded {
            return Err(Error::limit("selected envelope/marker byte bound"));
        }
        result.map_err(wire::json_error)
    }
}
impl std::io::Write for BoundedWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > self.maximum.saturating_sub(self.bytes.len()) {
            self.exceeded = true;
            return Err(std::io::Error::other("envelope byte bound"));
        }
        let required = self.bytes.len() + bytes.len();
        if required > self.bytes.capacity() {
            let capacity = self
                .bytes
                .capacity()
                .saturating_mul(2)
                .max(required)
                .min(self.maximum);
            if self
                .bytes
                .try_reserve_exact(capacity - self.bytes.len())
                .is_err()
            {
                self.exceeded = true;
                return Err(std::io::Error::other("envelope allocation bound"));
            }
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
pub fn encode_json(stored: &Stored, limits: &Limits) -> Result<Vec<u8>> {
    use std::io::Write;
    let mut out = BoundedWriter::new(limits.envelope_bytes);
    let result = serde_json::to_writer_pretty(&mut out, stored);
    if out.exceeded {
        return Err(Error::limit("envelope byte bound"));
    }
    result.map_err(wire::json_error)?;
    out.write_all(b"\n")
        .map_err(|_| Error::limit("envelope byte bound"))?;
    Ok(out.bytes)
}
pub fn decode_json(bytes: &[u8], limits: &Limits, budget: &Budget<'_>) -> Result<Stored> {
    if bytes.len() > limits.envelope_bytes {
        return Err(Error::limit("envelope byte bound"));
    }
    let policy = limits.model_limits();
    // Native parser rejects duplicate keys and excessive nesting before typed serde decoding.
    let stored: Stored = wire::decode_storage_limited(bytes, &policy, budget)?;
    stored.validate(limits, budget)?;
    Ok(stored)
}
#[cfg(feature = "yaml")]
pub fn encode_yaml(stored: &Stored, limits: &Limits) -> Result<Vec<u8>> {
    let mut out = BoundedWriter::new(limits.envelope_bytes);
    let result = serde_saphyr::to_io_writer(&mut out, stored);
    if out.exceeded {
        return Err(Error::limit("envelope byte bound"));
    }
    result.map_err(|e| Error::invalid("yaml", e.to_string()))?;
    Ok(out.bytes)
}
#[cfg(feature = "yaml")]
pub fn decode_yaml(bytes: &[u8], limits: &Limits, budget: &Budget<'_>) -> Result<Stored> {
    if bytes.len() > limits.envelope_bytes {
        return Err(Error::limit("envelope byte bound"));
    }
    let policy = limits.model_limits();
    let document = regen_formats::yaml::Document::parse_with_cancel(bytes, &policy, budget)?;
    let mut options = serde_saphyr::Options::default();
    options.strict_booleans = true;
    options.legacy_octal_numbers = false;
    options.duplicate_keys = serde_saphyr::DuplicateKeyPolicy::Error;
    options.merge_keys = serde_saphyr::MergeKeyPolicy::AsOrdinary;
    options.reject_unsupported_tags = true;
    options.with_snippet = false;
    let mut quota = serde_saphyr::Budget::default();
    quota.max_documents = 1;
    quota.max_depth = limits.depth as usize;
    quota.max_events = 1_000_000;
    quota.max_total_scalar_bytes = limits.envelope_bytes;
    quota.max_recorded_anchor_bytes = limits.envelope_bytes;
    options.budget = Some(quota);
    options.alias_limits.max_total_replayed_events = 1_000_000;
    options.alias_limits.max_replay_stack_depth = 32;
    let stored: Stored = serde_saphyr::from_str_with_options(document.source(), options)
        .map_err(|e| Error::invalid("yaml", e.to_string()))?;
    stored.validate(limits, budget)?;
    Ok(stored)
}
