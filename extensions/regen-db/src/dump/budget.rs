// SPDX-License-Identifier: Apache-2.0
//! Limits for a cell, row, statement header, identifier, schema and mapping.
//! Only retained inputs and outputs also have a whole-file limit.
use super::{Json, ReadOptions};
use crate::{Budget, OFFLINE_MEMORY};
use regen_core::{Error, contracts::Disposition};

const MIB: u64 = 1 << 20;
fn spelled(value: u64, bytes: bool) -> String {
    if bytes && value >= MIB && value.is_multiple_of(MIB) {
        format!("{value} bytes ({} MiB)", value / MIB)
    } else if bytes {
        format!("{value} bytes")
    } else {
        value.to_string()
    }
}
/// A dump limit exceeded where it was exceeded: the dimension, its maximum under the selected
/// capacity and what must change. `scales` says whether `--capacity large` raises it, and the
/// larger value is offered only then.
#[must_use]
pub fn exceeded(
    b: &Budget<'_>,
    what: &str,
    maximum: u64,
    bytes: bool,
    scales: bool,
    change: &str,
) -> Error {
    let memory = b.limits.rss_bytes;
    let capacity = match memory {
        m if m == 256 * MIB => " under --capacity bounded",
        OFFLINE_MEMORY => " under --capacity large",
        _ => "",
    };
    let larger = if scales && memory < OFFLINE_MEMORY && !capacity.is_empty() {
        let larger = u128::from(maximum) * u128::from(OFFLINE_MEMORY) / u128::from(memory.max(1));
        format!(
            "; --capacity large (MCP: capacity large) allows {} for this limit",
            spelled(u64::try_from(larger).unwrap_or(u64::MAX), bytes)
        )
    } else {
        String::new()
    };
    Error::new(
        Disposition::LimitExceeded,
        "limit_exceeded",
        format!(
            "SQL dump conversion: {what} above {}{capacity}; {change}{larger}",
            spelled(maximum, bytes)
        ),
    )
}
/// The refusal of an input file above the budget's input limit.
#[must_use]
pub fn exceeded_input(b: &Budget<'_>) -> Error {
    exceeded(
        b,
        "input file bytes",
        b.limits.input_resource_bytes,
        true,
        true,
        "split the input into smaller files",
    )
}
pub(super) fn exceeded_output(b: &Budget<'_>, what: &str) -> Error {
    exceeded(
        b,
        &format!("output file bytes of {what}"),
        b.limits.output_bytes,
        true,
        true,
        "convert fewer tables at a time",
    )
}
impl ReadOptions {
    /// The reader's options under `b`. The statement limit holds the longest statement the
    /// writer may emit for one row within `encoded_row_bytes`, and the writer checks each
    /// statement against the same value.
    #[must_use]
    pub fn within(b: &Budget<'_>, strict: bool) -> Self {
        Self {
            strict,
            statement_bytes: statement_bytes(b),
            cells: usize::MAX,
        }
    }
}
pub(super) fn statement_bytes(b: &Budget<'_>) -> usize {
    usize::try_from(
        b.limits
            .encoded_row_bytes
            .saturating_mul(2)
            .saturating_add(65_536),
    )
    .unwrap_or(usize::MAX)
}
/// The bytes a cell's value decodes to, as `decoded_cell_bytes` bounds it.
pub(super) fn decoded_bytes(cell: &Json) -> u64 {
    let text = || cell.get("v").and_then(Json::as_str).unwrap_or("");
    match cell.get("t").and_then(Json::as_str) {
        Ok("text" | "json" | "uuid") => text().len() as u64,
        Ok("bytes") => crate::cell::base64_decoded_len(text()),
        _ => 0,
    }
}
pub(super) fn decoded_cell(b: &Budget<'_>, cell: &Json) -> crate::Result<()> {
    if decoded_bytes(cell) > b.limits.decoded_cell_bytes {
        return Err(cell_limit(b));
    }
    Ok(())
}
pub(super) fn cell_limit(b: &Budget<'_>) -> Error {
    exceeded(
        b,
        "decoded bytes of one cell",
        b.limits.decoded_cell_bytes,
        true,
        true,
        "this value must be shorter",
    )
}
/// A row's canonical encoding: its sort key on every path, bounded by `encoded_row_bytes`.
pub(super) fn key(b: &Budget<'_>, value: &Json) -> crate::Result<Vec<u8>> {
    value
        .canonical(b.limits.encoded_row_bytes)
        .map_err(|e| row_limit(b, e))
}
/// [`key`]'s refusal where the encoding is not needed, only its bound.
pub(super) fn key_fits(b: &Budget<'_>, value: &Json) -> crate::Result<()> {
    value
        .canonical_fits(b.limits.encoded_row_bytes)
        .map_err(|e| row_limit(b, e))
}
fn row_limit(b: &Budget<'_>, e: Error) -> Error {
    match e.disposition {
        Disposition::LimitExceeded => exceeded(
            b,
            "encoded bytes of one row",
            b.limits.encoded_row_bytes,
            true,
            true,
            "this row's values must be shorter together",
        ),
        _ => e,
    }
}
/// The schema's canonical size, the same limit on every path that writes or reads one.
pub(super) fn schema_size(b: &Budget<'_>, schema: &crate::schema::Schema) -> crate::Result<()> {
    schema
        .value
        .canonical(b.limits.schema_bytes)
        .map(drop)
        .map_err(|e| match e.disposition {
            Disposition::LimitExceeded => exceeded(
                b,
                "schema bytes",
                b.limits.schema_bytes,
                true,
                false,
                "convert the dump in parts with fewer tables or columns",
            ),
            _ => e,
        })
}
/// The most keys (primary, unique and foreign) one table holds, as the schema admits them.
pub(super) const TABLE_KEYS: u64 = 768;
pub(super) fn keys(b: &Budget<'_>, table: &Json) -> crate::Result<()> {
    if table.get("constraints")?.as_array()?.len() as u64 > TABLE_KEYS {
        return Err(exceeded(
            b,
            &format!("keys of table {}", table.get("table_name")?.as_str()?),
            TABLE_KEYS,
            false,
            false,
            "keep the keys this table needs",
        ));
    }
    Ok(())
}
pub(super) fn identifier(b: &Budget<'_>, name: &str) -> crate::Result<()> {
    if name.len() as u64 > b.limits.identifier_bytes {
        return Err(exceeded(
            b,
            &format!(
                "bytes of the identifier {:?}",
                name.get(..32).unwrap_or(name)
            ),
            b.limits.identifier_bytes,
            true,
            false,
            "rename it to a shorter name",
        ));
    }
    Ok(())
}
/// The decoded content of one row: four times the decoded-cell limit for the whole row.
/// Each value is charged what it decodes to, whatever the input's spelling: its text and
/// binary values' decoded bytes and, for a JSONB value, 1024 bytes for each node (charged
/// before the node is allocated) and its strings', keys' and numbers' decoded bytes. Every
/// route charges the same, so whatever the command wrote it reads back. It counts content;
/// it is not a bound on the memory of the process.
pub(super) struct Work {
    left: u64,
    maximum: u64,
    memory: u64,
}
/// What one decoded JSONB node is charged: its tagged object, its entry and slot, rounded up.
pub(super) const JSONB_NODE: u64 = 1024;
impl Work {
    pub(super) fn row(b: &Budget<'_>) -> Self {
        let maximum = b.limits.decoded_cell_bytes.saturating_mul(4);
        Self {
            left: maximum,
            maximum,
            memory: b.limits.rss_bytes,
        }
    }
    /// Charge one cell's decoded content; a JSONB value is charged while it is decoded.
    pub(super) fn cell(&mut self, cell: &Json) -> crate::Result<()> {
        self.charge(decoded_bytes(cell))
    }
    /// Charge `bytes` of decoded content.
    pub(super) fn charge(&mut self, bytes: u64) -> crate::Result<()> {
        if bytes > self.left {
            let capacity = match self.memory {
                m if m == 256 * MIB => " under --capacity bounded",
                OFFLINE_MEMORY => " under --capacity large",
                _ => "",
            };
            let larger = if capacity == " under --capacity bounded" {
                format!(
                    "; --capacity large (MCP: capacity large) allows {} for this limit",
                    spelled(self.maximum.saturating_mul(4), true)
                )
            } else {
                String::new()
            };
            return Err(Error::new(
                Disposition::LimitExceeded,
                "limit_exceeded",
                format!(
                    "SQL dump conversion: decoded content of one row above {}{capacity} (its text and binary values' bytes, and {JSONB_NODE} bytes for each JSONB node and the bytes of its strings, keys and numbers); this row's values must be smaller{larger}",
                    spelled(self.maximum, true)
                ),
            ));
        }
        self.left -= bytes;
        Ok(())
    }
}
/// Prefix where a refusal happened (table, row, column) to its message, after the dump
/// conversion's own prefix where it has one.
pub(crate) fn locate(mut e: Error, place: &str) -> Error {
    const PREFIX: &str = "SQL dump conversion: ";
    e.message = match e.message.strip_prefix(PREFIX) {
        Some(rest) => format!("{PREFIX}{place}: {rest}"),
        None => format!("{place}: {}", e.message),
    };
    e
}
