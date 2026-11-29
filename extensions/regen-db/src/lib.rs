// SPDX-License-Identifier: Apache-2.0
#![cfg_attr(regen_api_no_source, doc(html_no_source))]
//! Pure DB02 codecs and separately selected DB03 typed comparison.
//! No SQL, capture, import, Git, source handles, discovery or SDK.
pub mod cell;
pub mod codec;
#[cfg(feature = "common-relational")]
pub mod common;
pub mod compare;
pub mod json;
mod output;
pub mod provider;
pub mod records;
pub mod schema;
pub mod sort;
pub mod views;
use regen_core::contracts::Disposition;
use regen_core::{Cancellation, Error};
use std::time::Instant;
pub type Result<T, E = regen_core::Error> = std::result::Result<T, E>;
pub const PG: &str = "regen.db.pg-relational/1";
pub const SQLITE: &str = "regen.db.sqlite-relational/1";
pub const COMMON: &str = "regen.db.common-relational/1";
pub const LAYOUT: &str = "regen.db.typed-text/1";
pub const CANONICAL: &str = "regen.db.canonical-json/1";
pub fn invalid(code: &'static str, message: impl Into<String>) -> Error {
    Error::invalid(code, message)
}
pub fn unsupported(code: &'static str, message: impl Into<String>) -> Error {
    Error::new(Disposition::Unsupported, code, message)
}
pub fn limit() -> Error {
    Error::new(
        Disposition::LimitExceeded,
        "limit_exceeded",
        "DB bounded capacity exhausted; no truncation",
    )
}
pub(crate) fn io(error: std::io::Error) -> Error {
    if error.get_ref().is_some_and(|inner| inner.is::<Error>()) {
        if let Some(inner) = error.into_inner()
            && let Ok(error) = inner.downcast::<Error>()
        {
            return *error;
        }
        return Error::new(Disposition::ProviderError, "db_io", "unavailable IO error");
    }
    Error::new(Disposition::ProviderError, "db_spool", error.to_string())
}

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub control_bytes: u64,
    pub schema_bytes: u64,
    pub frame_bytes: u64,
    pub artifacts: u64,
    pub diagnostics: u64,
    pub tables: u64,
    pub columns: u64,
    pub rows: u64,
    pub identifier_bytes: u64,
    pub decoded_cell_bytes: u64,
    pub encoded_row_bytes: u64,
    pub coefficient_digits: u64,
    pub exponent_abs: u64,
    pub depth: u64,
    pub input_resource_bytes: u64,
    pub output_bytes: u64,
    pub evidence_bytes: u64,
    pub rss_bytes: u64,
    pub spool_bytes: u64,
    pub capture_ms: u64,
    pub statement_ms: u64,
    pub lock_wait_ms: u64,
    pub invocation_ms: u64,
    pub cancel_grace_ms: u64,
    pub sort_fan_in: u64,
    pub sort_run_bytes: u64,
}
macro_rules! fields {
    ($m:ident) => {
        $m!(
            control_bytes,
            schema_bytes,
            frame_bytes,
            artifacts,
            diagnostics,
            tables,
            columns,
            rows,
            identifier_bytes,
            decoded_cell_bytes,
            encoded_row_bytes,
            coefficient_digits,
            exponent_abs,
            depth,
            input_resource_bytes,
            output_bytes,
            evidence_bytes,
            rss_bytes,
            spool_bytes,
            capture_ms,
            statement_ms,
            lock_wait_ms,
            invocation_ms,
            cancel_grace_ms,
            sort_fan_in,
            sort_run_bytes
        )
    };
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            control_bytes: 1 << 20,
            schema_bytes: 8 << 20,
            frame_bytes: 1 << 20,
            artifacts: 1024,
            diagnostics: 1024,
            tables: 256,
            columns: 256,
            rows: 1_000_000,
            identifier_bytes: 256,
            decoded_cell_bytes: 8 << 20,
            encoded_row_bytes: 16 << 20,
            coefficient_digits: 1024,
            exponent_abs: 1024,
            depth: regen_core::contracts::DB_JSONB_DEPTH_LIMIT as u64,
            input_resource_bytes: 1 << 30,
            output_bytes: 1 << 30,
            evidence_bytes: 16 << 20,
            rss_bytes: 64 << 20,
            spool_bytes: 2 << 30,
            capture_ms: 120_000,
            statement_ms: 30_000,
            lock_wait_ms: 2000,
            invocation_ms: 300_000,
            cancel_grace_ms: 5000,
            sort_fan_in: 16,
            sort_run_bytes: 32 << 20,
        }
    }
}
impl Limits {
    pub fn from_contract(value: &regen_core::contracts::DbLimits) -> Result<Self> {
        macro_rules! convert {($($f:ident),*)=>{Self{$($f:value.$f),*}};}
        let result = fields!(convert);
        result.validate()?;
        Ok(result)
    }
    pub fn contract(&self) -> regen_core::contracts::DbLimits {
        macro_rules! convert {($($f:ident),*)=>{regen_core::contracts::DbLimits{$($f:self.$f),*}};}
        fields!(convert)
    }
    pub fn minimum(self, other: Self) -> Self {
        let mut result = self;
        macro_rules! minimum {($($f:ident),*)=>{$(result.$f=result.$f.min(other.$f);)*};}
        fields!(minimum);
        result
    }
    pub fn effective(
        host: &regen_core::contracts::Limits,
        adapter: Self,
        profile: Self,
    ) -> Result<Self> {
        let mut r = Self::default().minimum(adapter).minimum(profile);
        r.control_bytes = r.control_bytes.min(host.control_bytes);
        r.frame_bytes = r.frame_bytes.min(host.frame_bytes);
        r.input_resource_bytes = r.input_resource_bytes.min(host.input_resource_bytes);
        r.output_bytes = r.output_bytes.min(host.output_bytes);
        r.rss_bytes = r.rss_bytes.min(host.memory_bytes);
        r.spool_bytes = r.spool_bytes.min(host.spool_bytes);
        r.evidence_bytes = r.evidence_bytes.min(host.report_bytes);
        r.artifacts = r.artifacts.min(host.artifacts);
        r.diagnostics = r.diagnostics.min(host.diagnostics);
        r.depth = r.depth.min(host.depth);
        r.rows = r.rows.min(host.units);
        r.invocation_ms = r.invocation_ms.min(host.wall_ms).min(host.cpu_ms);
        r.cancel_grace_ms = r.cancel_grace_ms.min(host.cancel_grace_ms);
        r.validate()?;
        Ok(r)
    }
    pub fn validate(&self) -> Result<()> {
        let cap = Self::default();
        macro_rules! validate {($($f:ident),*)=>{$(if self.$f==0||self.$f>cap.$f{return Err(limit());})*};}
        fields!(validate);
        Ok(())
    }
}
pub struct Budget<'a> {
    pub limits: Limits,
    pub cancellation: &'a dyn Cancellation,
    start: Instant,
    reserved: u64,
}
impl<'a> Budget<'a> {
    pub fn new(limits: Limits, cancellation: &'a dyn Cancellation) -> Result<Self> {
        limits.validate()?;
        Ok(Self {
            limits,
            cancellation,
            start: Instant::now(),
            reserved: 0,
        })
    }
    pub fn check(&self) -> Result<()> {
        if self.cancellation.is_cancelled() {
            return Err(Error::new(
                Disposition::Cancelled,
                "cancelled",
                "DB invocation cancelled",
            ));
        }
        if self.start.elapsed().as_millis() >= u128::from(self.limits.invocation_ms) {
            return Err(Error::new(
                Disposition::Timeout,
                "timeout",
                "DB invocation deadline",
            ));
        }
        Ok(())
    }
    pub fn working_bytes(&self) -> Result<u64> {
        self.limits
            .rss_bytes
            .checked_sub(self.limits.sort_run_bytes)
            .and_then(|n| n.checked_sub(self.reserved))
            .filter(|n| *n >= 4096)
            .ok_or_else(limit)
    }
    pub fn with_reserved(&self, bytes: u64) -> Result<Self> {
        let reserved = self.reserved.checked_add(bytes).ok_or_else(limit)?;
        let result = Self {
            limits: self.limits,
            cancellation: self.cancellation,
            start: self.start,
            reserved,
        };
        result.working_bytes()?;
        Ok(result)
    }
    pub fn narrowed(&self, limits: Limits) -> Result<Self> {
        let result = Self {
            limits: self.limits.minimum(limits),
            cancellation: self.cancellation,
            start: self.start,
            reserved: self.reserved,
        };
        result.check()?;
        result.working_bytes()?;
        Ok(result)
    }
}
pub fn table_id(schema: &str, table: &str) -> Result<String> {
    let mut hash = regen_core::StreamHasher::new();
    hash.update(b"regen.db.table-file/1\n");
    for name in [schema, table] {
        let len = u32::try_from(name.len()).map_err(|_| limit())?;
        hash.update(&len.to_be_bytes());
        hash.update(name.as_bytes());
    }
    Ok(format!("table-{}", hash.finish()))
}
pub fn logical_digest(inventory: &json::Json, maximum: u64) -> Result<String> {
    let mut h = regen_core::StreamHasher::new();
    h.update(b"regen.db.logical-inventory/1\n");
    h.update(&inventory.canonical(maximum)?);
    Ok(h.finish())
}

pub(crate) fn semantic_profile(profile: &str) -> Result<()> {
    if ![PG, SQLITE, COMMON].contains(&profile) {
        return Err(unsupported("unsupported_type", "semantic profile"));
    }
    if profile == COMMON && !cfg!(feature = "common-relational") {
        return Err(unsupported(
            "unsupported_type",
            "common-relational feature is required",
        ));
    }
    Ok(())
}
