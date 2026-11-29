// SPDX-License-Identifier: Apache-2.0
//! Any JSON root per nonempty physical line; record ordinals are identities.
use crate::{json, json_support, source::*};
use regen_core::{Cancellation, Error, Result, contracts::*};
use std::ops::Range;

#[derive(Debug)]
pub struct Record<'a> {
    pub ordinal: u64,
    pub span: Range<usize>,
    pub delimiter: Range<usize>,
    pub document: json::Document<'a>,
}
#[derive(Debug)]
pub struct Document<'a> {
    source: &'a str,
    records: Vec<Record<'a>>,
}
impl<'a> Document<'a> {
    pub fn parse(bytes: &'a [u8], limits: &Limits) -> Result<Self> {
        Self::parse_with_cancel(bytes, limits, &regen_core::NeverCancel)
    }
    pub fn parse_with_cancel(
        bytes: &'a [u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Self> {
        let source = admit(bytes, limits, 1, cancel)?;
        if source.starts_with('\u{feff}') {
            return Err(Error::invalid("bom", "JSONL BOM is not admitted").at(0));
        }
        let mut budget = Budget::new(limits, cancel, bytes.len() as u64)?;
        let mut records = Vec::new();
        let mut start = 0;
        let mut storage = bytes.len() as u64;
        while start < bytes.len() {
            check_cancel(cancel)?;
            let end = bytes[start..]
                .iter()
                .position(|b| *b == b'\n')
                .map_or(bytes.len(), |n| start + n);
            let content_end = if end < bytes.len() && end > start && bytes[end - 1] == b'\r' {
                end - 1
            } else {
                end
            };
            if source[start..content_end]
                .bytes()
                .all(|b| b" \t\r".contains(&b))
            {
                return Err(Error::invalid(
                    "jsonl_blank_line",
                    "blank JSONL record is not admitted",
                )
                .at(start));
            }
            let mut sublimits = *limits;
            sublimits.memory_bytes = limits
                .memory_bytes
                .checked_sub(storage)
                .ok_or_else(|| Error::limit("JSONL document storage"))?;
            let document =
                json::Document::parse_with_cancel(&bytes[start..content_end], &sublimits, cancel)
                    .map_err(|mut e| {
                    e.offset = e.offset.map(|n| n + start as u64);
                    e
                })?;
            storage = storage
                .checked_add(document.storage_bytes())
                .ok_or_else(|| Error::limit("JSONL storage arithmetic"))?;
            budget.unit()?;
            let ordinal = records.len() as u64;
            budget.push(
                &mut records,
                Record {
                    ordinal,
                    span: start..content_end,
                    delimiter: content_end..if end < bytes.len() { end + 1 } else { end },
                    document,
                },
            )?;
            if storage
                .checked_add((records.capacity() * std::mem::size_of::<Record<'_>>()) as u64)
                .is_none_or(|n| n > limits.memory_bytes)
            {
                return Err(Error::limit("JSONL aggregate storage"));
            }
            start = if end < bytes.len() { end + 1 } else { end };
        }
        Ok(Self { source, records })
    }
    pub fn source(&self) -> &'a str {
        self.source
    }
    pub fn records(&self) -> &[Record<'a>] {
        &self.records
    }
    pub fn final_newline(&self) -> bool {
        self.source.ends_with('\n')
    }
    pub fn inventory<F: FnMut(&UnitRef<'_>) -> Result<()>>(
        &self,
        inventory: &mut Inventory<'_, F>,
    ) -> Result<()> {
        self.inventory_bound(inventory, &mut crate::semantic::Ignore, None)
    }
    pub(crate) fn inventory_bound<
        'd,
        F: FnMut(&UnitRef<'_>) -> Result<()>,
        B: crate::semantic::Binder<'d>,
    >(
        &'d self,
        inventory: &mut Inventory<'_, F>,
        bindings: &mut B,
        parent: Option<usize>,
    ) -> Result<()> {
        use crate::semantic::{Native, Step};
        inventory.emit(
            Universe::Syntax,
            Some(0..self.source.len()),
            &["jsonl", "stream"],
        )?;
        let mut stream = 0;
        inventory.emit_bound(
            Universe::TypedValues,
            Some(0..self.source.len()),
            &["jsonl", "ordered-record-stream"],
            |unit| {
                stream = bindings.bind(unit, Native::Stream, parent, Step::Stream)?;
                Ok(())
            },
        )?;
        for record in &self.records {
            let ordinal = CounterText::new(record.ordinal);
            inventory.emit(
                Universe::Syntax,
                Some(record.span.clone()),
                &["jsonl", "record", ordinal.as_str()],
            )?;
            inventory.emit(
                Universe::Syntax,
                Some(record.delimiter.clone()),
                &["jsonl", "delimiter", ordinal.as_str()],
            )?;
            json_support::inventory_bound(
                &record.document,
                record.span.start,
                inventory,
                bindings,
                Some(stream),
                Step::Record(record.ordinal),
            )?;
        }
        inventory.emit(
            Universe::Syntax,
            Some(self.source.len()..self.source.len()),
            &[
                "jsonl",
                if self.final_newline() {
                    "terminal-lf"
                } else {
                    "no-terminal-lf"
                },
            ],
        )
    }
    /// Collect ordered records without flattening array-valued records.
    ///
    /// # Errors
    /// The output exceeds the selected limits or the conversion is cancelled.
    pub fn to_json_checked(&self, limits: &Limits, cancel: &dyn Cancellation) -> Result<Vec<u8>> {
        let maximum = limits.output_bytes.min(limits.memory_bytes / 2);
        let mut output = Vec::new();
        append(&mut output, b"[", maximum)?;
        for (ordinal, record) in self.records.iter().enumerate() {
            check_cancel(cancel)?;
            if ordinal != 0 {
                append(&mut output, json::VALUE_SEPARATOR, maximum)?;
            }
            json::Value::Source(record.document.root()).write_json(&mut output, maximum)?;
        }
        append(&mut output, b"]", maximum)?;
        Ok(output)
    }
    /// Normalizes record JSON and separators to LF. The caller explicitly chooses
    /// final-LF policy; this operation does not promise source-byte reconstruction.
    pub fn serialize(
        &self,
        final_newline: bool,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>> {
        let mut output = Vec::new();
        for (ordinal, record) in self.records.iter().enumerate() {
            check_cancel(cancel)?;
            if ordinal != 0 {
                append(&mut output, b"\n", limits.output_bytes)?;
            }
            json::Value::Source(record.document.root()).write_json(
                &mut output,
                limits.output_bytes.min(limits.memory_bytes / 2),
            )?;
        }
        if final_newline && !self.records.is_empty() {
            append(&mut output, b"\n", limits.output_bytes)?;
        }
        Ok(output)
    }
}
/// Write one compact record per array element; an empty array is an empty stream.
///
/// # Errors
/// The root is not an array, the output exceeds the limits, or the conversion is cancelled.
pub fn from_json_checked(
    doc: &json::Document<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    let json::Kind::Array(items) = &doc.root().kind else {
        return Err(unsupported(
            "json_jsonl_root",
            "supply an array with one element per record",
            doc.root().span.start,
        ));
    };
    let maximum = limits.output_bytes.min(limits.memory_bytes / 2);
    let mut output = Vec::new();
    for item in items {
        check_cancel(cancel)?;
        json::Value::Source(item).write_json(&mut output, maximum)?;
        append(&mut output, b"\n", maximum)?;
    }
    Ok(output)
}
pub fn compare(
    left: &[u8],
    right: &[u8],
    policy: &EquivalencePolicy<'_>,
    limits: &Limits,
    cancel: &dyn Cancellation,
) -> Result<bool> {
    json_support::validate_policy(policy)?;
    let mut limits = *limits;
    limits.memory_bytes /= 2;
    let a = Document::parse_with_cancel(left, &limits, cancel)?;
    let b = Document::parse_with_cancel(right, &limits, cancel)?;
    if a.records.len() != b.records.len() {
        return Ok(false);
    }
    if policy.trivia == EquivalencePolicyTrivia::Significant && left != right {
        return Ok(false);
    }
    for (a, b) in a.records.iter().zip(&b.records) {
        if !json_support::nodes(a.document.root(), b.document.root(), policy, cancel)? {
            return Ok(false);
        }
    }
    Ok(true)
}
