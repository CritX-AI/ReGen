// SPDX-License-Identifier: Apache-2.0
//! Rows in their canonical encoding, ordered by the extension's merge sorter and handed to a
//! writer table by table. Spilling, the sorter keeps bounded runs in a scratch directory;
//! in memory, it keeps every row within a fixed allowance and writes nothing.
use super::{Budget, Json, Result, bad, budget};
use crate::{schema::Schema, sort::Sorter};
use std::collections::BTreeMap;

/// Group rows by schema and table name, or by table id for the typed form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Names,
    Ids,
}
/// The most bytes a row's table prefix may take, budgeted apart from the row: two names of
/// at most the identifier limit and their terminators fit well within it.
pub const KEY_PREFIX_BYTES: u64 = 4096;
fn prefix(order: Order, table: &Json) -> Result<Vec<u8>> {
    let mut key = Vec::new();
    // Identifiers hold no NUL, so NUL ends each name and the byte order is the name order.
    let fields: &[&str] = match order {
        Order::Names => &["schema_name", "table_name"],
        Order::Ids => &["id"],
    };
    for name in fields {
        key.extend_from_slice(table.get(name)?.as_str()?.as_bytes());
        key.push(0);
    }
    if key.len() as u64 > KEY_PREFIX_BYTES {
        return Err(bad("a table's names are longer than a sort key admits"));
    }
    Ok(key)
}
/// A writer fed one table at a time, including tables without rows.
pub trait Sink {
    /// Schema indices in load order when the output needs a specific table sequence.
    /// Otherwise the collector's grouping determines the order.
    fn table_order(&self) -> Option<&[usize]> {
        None
    }
    /// # Errors
    /// Refuses what the representation cannot hold.
    fn begin(&mut self, table: &Json) -> Result<()>;
    /// # Errors
    /// Refuses what the representation cannot hold.
    fn row(&mut self, table: &Json, row: Json) -> Result<()>;
    /// Consume a sorted row, leaving its storage for reuse when possible.
    ///
    /// # Errors
    /// As [`Self::row`].
    fn row_mut(&mut self, table: &Json, row: &mut Json) -> Result<()> {
        self.row(table, std::mem::replace(row, Json::Array(Vec::new())))
    }
    /// # Errors
    /// Refuses what the representation cannot hold.
    fn end(&mut self, table: &Json) -> Result<()>;
}
fn ordered_tables<'a>(schema: &'a Schema, order: Order, sink: &dyn Sink) -> Result<Vec<&'a Json>> {
    let tables = schema.tables()?;
    if let Some(indices) = sink.table_order() {
        if indices.len() != tables.len() {
            return Err(bad("table order differs from schema inventory"));
        }
        let mut available: Vec<_> = tables.iter().map(Some).collect();
        return indices
            .iter()
            .map(|&i| {
                available
                    .get_mut(i)
                    .and_then(Option::take)
                    .ok_or_else(|| bad("unknown or repeated table in load order"))
            })
            .collect();
    }
    let mut tables: Vec<_> = tables.iter().collect();
    if order == Order::Ids {
        tables.sort_by_key(|t| t.get("id").and_then(Json::as_str).unwrap_or(""));
    }
    Ok(tables)
}

fn table_key(
    line: &[u8],
    order: Order,
    index: &BTreeMap<Vec<u8>, usize>,
) -> Result<(usize, usize)> {
    // The prefix ends at the first NUL (ids) or the second (names).
    let end = line
        .iter()
        .enumerate()
        .filter(|(_, b)| **b == 0)
        .nth(usize::from(order == Order::Names))
        .map(|(n, _)| n + 1)
        .ok_or_else(|| bad("a sorted row has no table prefix"))?;
    let rank = *index
        .get(line.split_at(end).0)
        .ok_or_else(|| bad("a sorted row belongs to no table of the schema"))?;
    Ok((rank, end))
}

/// Refill short scalar cells directly from the sorter's own canonical bytes.
/// Escapes and richer type tags go through the general bounded JSON decoder.
fn flat_row(bytes: &[u8], row: &mut Json, columns: usize) -> Option<()> {
    let Json::Array(values) = row else {
        return None;
    };
    let mut rest = std::str::from_utf8(bytes).ok()?.strip_prefix('[')?;
    values.resize_with(columns, || Json::Null);
    for (i, v) in values.iter_mut().enumerate() {
        if i != 0 {
            rest = rest.strip_prefix(',')?;
        }
        let kind = if let Some(tail) = rest.strip_prefix(r#"{"t":"int","v":""#) {
            rest = tail;
            "int"
        } else {
            rest = rest.strip_prefix(r#"{"t":"text","v":""#)?;
            "text"
        };
        let (s, tail) = rest.split_once('"')?;
        if s.bytes().any(|b| b == b'\\' || b < 32) {
            return None;
        }
        rest = tail.strip_prefix('}')?;
        super::scalar::set_string(v, kind, s);
    }
    (rest == "]\n").then_some(())
}

/// Rows of every table, admitted one at a time with their cost charged before they are kept.
#[derive(Debug)]
pub struct Collector<'s, 'b, 'c> {
    sorter: Sorter<'s, 'b, 'c>,
    order: Order,
    budget: &'b Budget<'c>,
    allowance: u64,
}
impl<'s, 'b, 'c> Collector<'s, 'b, 'c> {
    #[must_use]
    pub fn new(sorter: Sorter<'s, 'b, 'c>, order: Order, budget: &'b Budget<'c>) -> Self {
        Self {
            allowance: sorter.allowance(),
            sorter: sorter.with_key_prefix(KEY_PREFIX_BYTES),
            order,
            budget,
        }
    }
    /// Admit one row of `table`.
    ///
    /// # Errors
    /// Refuses a row above `encoded_row_bytes`, an exhausted in-memory allowance or a failed
    /// spill, naming which.
    pub fn push(&mut self, table: &Json, row: &Json) -> Result<()> {
        let mut key = prefix(self.order, table)?;
        let encoded = budget::key(self.budget, row)?;
        key.try_reserve_exact(encoded.len())
            .map_err(|_reserve| crate::limit())?;
        key.extend_from_slice(&encoded);
        let spills = self.sorter.spills();
        let (budget, allowance) = (self.budget, self.allowance);
        self.sorter
            .push(key)
            .map_err(|e| Self::refusal_of(budget, e, spills, allowance))
    }
    /// Hand every table of `schema` to `sink` in load order, with its rows in the
    /// order of their canonical encoding.
    ///
    /// # Errors
    /// Refuses a row of a table outside `schema`, and the sink's or the sorter's error.
    pub fn drain(self, schema: &Schema, sink: &mut dyn Sink) -> Result<()> {
        let tables = ordered_tables(schema, self.order, sink)?;
        let index: BTreeMap<Vec<u8>, usize> = tables
            .iter()
            .enumerate()
            .map(|(i, t)| Ok((prefix(self.order, t)?, i)))
            .collect::<Result<_>>()?;
        let mut next = 0usize;
        let mut open: Option<usize> = None;
        let budget = self.budget;
        let spills = self.sorter.spills();
        let allowance = self.allowance;
        let refuse = |e| Self::refusal_of(budget, e, spills, allowance);
        // A dump can add foreign keys after the rows. Replace the name prefix
        // only if the completed schema requires a different table sequence.
        let ranked = !index.values().is_sorted();
        let mut sorter = self.sorter;
        if ranked {
            sorter
                .rekey(|line| {
                    let (rank, end) = table_key(line, self.order, &index)?;
                    let rank = u32::try_from(rank).map_err(|_overflow| crate::limit())?;
                    line.splice(..end, rank.to_be_bytes());
                    Ok(())
                })
                .map_err(refuse)?;
        }
        let mut row = Json::Array(Vec::new());
        sorter
            .finish(|line| {
                let (i, rest) = if ranked {
                    let (key, rest) = line.split_first_chunk().ok_or_else(crate::limit)?;
                    (u32::from_be_bytes(*key) as usize, rest)
                } else {
                    let (i, end) = table_key(line, self.order, &index)?;
                    (i, line.split_at(end).1)
                };
                if open != Some(i) {
                    if let Some(o) = open {
                        sink.end(tables.get(o).ok_or_else(crate::limit)?)?;
                    }
                    while next <= i {
                        let table = tables.get(next).ok_or_else(crate::limit)?;
                        sink.begin(table)?;
                        if next < i {
                            sink.end(table)?;
                        }
                        next += 1;
                    }
                    open = Some(i);
                }
                let table = tables.get(i).ok_or_else(crate::limit)?;
                let columns = table.get("columns")?.as_array()?.len();
                if flat_row(rest, &mut row, columns).is_none() {
                    row = crate::json::parse_row(rest, budget, true)?;
                }
                sink.row_mut(table, &mut row)
            })
            .map_err(refuse)?;
        if let Some(o) = open {
            sink.end(tables.get(o).ok_or_else(crate::limit)?)?;
        }
        while let Some(table) = tables.get(next) {
            sink.begin(table)?;
            sink.end(table)?;
            next += 1;
        }
        Ok(())
    }
    /// Name the sorter's refusal: a row, the memory of a run or of a merge, or the spool.
    fn refusal_of(
        b: &Budget<'_>,
        e: regen_core::Error,
        spills: bool,
        allowance: u64,
    ) -> regen_core::Error {
        use crate::sort::{SORT_MERGE, SORT_ROW, SORT_RUN, SORT_SPOOL};
        if e.disposition != regen_core::contracts::Disposition::LimitExceeded {
            return e;
        }
        match e.message.as_str() {
            SORT_ROW => budget::exceeded(
                b,
                "encoded bytes of one row",
                b.limits.encoded_row_bytes,
                true,
                true,
                "this row's values must be shorter together",
            ),
            SORT_RUN if !spills => budget::exceeded(
                b,
                "bytes of rows held in memory by the MCP tool",
                allowance,
                true,
                false,
                "convert this dump with the command, regen convert, which sorts its rows on disk",
            ),
            SORT_RUN => budget::exceeded(
                b,
                "bytes of one sorted run in memory",
                b.limits.sort_run_bytes,
                true,
                true,
                "this row's values must be shorter together",
            ),
            SORT_MERGE => budget::exceeded(
                b,
                "bytes of rows held in memory while merging sorted runs",
                b.working_bytes().unwrap_or(0),
                true,
                true,
                "rows this long must be fewer",
            ),
            SORT_SPOOL => budget::exceeded(
                b,
                "bytes of rows spooled for sorting",
                b.limits.spool_bytes,
                true,
                false,
                "split the dump into smaller files",
            ),
            _ => e,
        }
    }
}
/// Feed rows held in memory in the same table and row order as the collector.
///
/// # Errors
/// Refuses a table without its rows, and the sink's error.
pub(super) fn feed(
    schema: &Schema,
    data: &BTreeMap<String, Vec<Json>>,
    order: Order,
    budget: &Budget<'_>,
    sink: &mut dyn Sink,
) -> Result<()> {
    for table in ordered_tables(schema, order, sink)? {
        let rows = data
            .get(table.get("id")?.as_str()?)
            .ok_or_else(|| bad("missing table rows"))?;
        let mut ordered = rows
            .iter()
            .map(|r| Ok((budget::key(budget, r)?, r)))
            .collect::<Result<Vec<_>>>()?;
        ordered.sort_by(|a, b| a.0.cmp(&b.0));
        sink.begin(table)?;
        for (_, row) in ordered {
            budget.check()?;
            sink.row(table, row.clone())?;
        }
        sink.end(table)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Limits,
        dump::{self, Engine, ReadOptions},
        io, limit, sort,
    };
    use std::{fs, path::Path};
    struct Count(u64, Vec<String>);
    impl Sink for Count {
        fn begin(&mut self, table: &Json) -> Result<()> {
            self.1.push(table.get("table_name")?.as_str()?.to_owned());
            Ok(())
        }
        fn row(&mut self, _: &Json, _: Json) -> Result<()> {
            self.0 += 1;
            Ok(())
        }
        fn end(&mut self, _: &Json) -> Result<()> {
            Ok(())
        }
    }
    /// The same rows spilled through scratch runs and held in memory reach the sink alike;
    /// an exhausted in-memory allowance names the MCP tool and the command.
    #[test]
    fn spilled_and_held_rows_reach_the_sink_alike() -> Result<()> {
        let limits = Limits {
            sort_run_bytes: 4096,
            ..Limits::default()
        };
        let b = Budget::new(limits, &regen_core::NeverCancel)?;
        let sql = format!(
            "CREATE TABLE z(v integer);CREATE TABLE a(v integer);INSERT INTO z VALUES {};",
            (0..500)
                .map(|i| format!("({i})"))
                .collect::<Vec<_>>()
                .join(",")
        );
        let options = ReadOptions::within(&b, false);
        let mut sinks = vec![];
        let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("stream-unit-{}", std::process::id()));
        fs::create_dir_all(directory.parent().ok_or_else(limit)?).map_err(io)?;
        for spill in [true, false] {
            let mut scratch = if spill {
                Some(sort::Scratch::create(&directory)?)
            } else {
                None
            };
            let sorter = match scratch.as_mut() {
                Some(s) => Sorter::spilling(s, &b)?,
                None => Sorter::in_memory(&b, 1 << 20),
            };
            let mut rows = Collector::new(sorter, Order::Names, &b);
            let scanned = dump::scan(
                Engine::Postgres,
                sql.as_bytes(),
                options,
                &b,
                &mut |t, row, _, _| rows.push(t, &row),
            )?;
            let mut sink = Count(0, vec![]);
            rows.drain(&scanned.schema, &mut sink)?;
            sinks.push((sink.0, sink.1));
        }
        assert!(!directory.exists());
        assert_eq!(sinks.first(), sinks.get(1));
        assert_eq!(sinks.first().map(|s| s.0), Some(500));
        let mut small = Collector::new(Sorter::in_memory(&b, 64), Order::Names, &b);
        let scanned = dump::scan(
            Engine::Postgres,
            sql.as_bytes(),
            options,
            &b,
            &mut |t, row, _, _| small.push(t, &row),
        );
        let message = scanned.err().map_or_else(String::new, |e| e.message);
        assert!(
            message.contains("rows held in memory by the MCP tool")
                && message.contains("regen convert"),
            "{message}"
        );
        Ok(())
    }
}
