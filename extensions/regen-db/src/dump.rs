// SPDX-License-Identifier: Apache-2.0
//! Pure plain dump adapters. A dump describes relations, not a native capture receipt.
mod budget;
mod ddl;
mod jsonb;
mod lex;
mod literal;
mod plain_json;
#[cfg(all(feature = "sql-pg", feature = "sql-sqlite"))]
pub mod project;
pub mod rows;
mod scalar;
mod stream;
mod value;
mod writer;
use crate::{Budget, PG, Result, SQLITE, invalid, json::Json, limit, schema::Schema};
pub use budget::{exceeded, exceeded_input};
use lex::Tokens;
use std::{collections::BTreeMap, ops::Range};
pub use stream::{Collector, Order, Sink};

#[derive(Clone, Copy, Debug)]
pub enum Engine {
    #[cfg(feature = "sql-pg")]
    Postgres,
    #[cfg(feature = "sql-sqlite")]
    Sqlite,
}
impl Engine {
    fn profile(self) -> &'static str {
        match self {
            #[cfg(feature = "sql-pg")]
            Self::Postgres => PG,
            #[cfg(feature = "sql-sqlite")]
            Self::Sqlite => SQLITE,
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct ReadOptions {
    pub strict: bool,
    pub statement_bytes: usize,
    pub cells: usize,
}
impl Default for ReadOptions {
    fn default() -> Self {
        Self {
            strict: false,
            statement_bytes: 16 << 20,
            cells: 4_000_000,
        }
    }
}
/// Native schema and typed-text rows keyed by the schema's stable table id.
#[derive(Debug)]
pub struct Snapshot {
    pub schema: Schema,
    pub rows: BTreeMap<String, Vec<Json>>,
}
/// Half-open input byte ranges, in exactly the same table, row and column order as `snapshot`.
#[derive(Debug)]
pub struct ReadDump {
    pub snapshot: Snapshot,
    pub spans: BTreeMap<String, Vec<Vec<Range<usize>>>>,
    pub omitted: BTreeMap<&'static str, usize>,
    /// The leading keywords of each statement counted as `other`, with its count.
    pub others: BTreeMap<String, usize>,
    /// Tables absent from the snapshot, keyed by (schema name, table name).
    pub excluded: BTreeMap<(String, String), ExcludedTable>,
}
#[derive(Debug)]
pub struct ExcludedTable {
    pub class: &'static str,
    /// Dump rows omitted for this table (not rows inferred from schema or storage).
    pub rows: u64,
}
/// The refusal of an omission of class `c` under `--strict`.
#[must_use]
pub fn strict_refusal(c: &str) -> regen_core::Error {
    crate::unsupported(
        "unsupported_schema_object",
        format!("strict dump reading refuses {c}"),
    )
}
fn bad(s: impl Into<String>) -> regen_core::Error {
    invalid("invalid_dump", s)
}
fn at(mut e: regen_core::Error, n: usize) -> regen_core::Error {
    e.offset.get_or_insert(n as u64);
    e
}
type Name = (String, String);
/// The rows of one `INSERT … VALUES`: a table's, or an excluded table's with its class.
enum Values {
    Rows(Name, Vec<usize>),
    Excluded(Name, &'static str),
}
enum Block {
    Statements,
    Values {
        target: Values,
        start: usize,
        separator: bool,
    },
    Copy {
        name: Name,
        order: Option<Vec<usize>>,
        header: bool,
    },
}
struct Table {
    meta: Json,
    rows: u64,
    nulls: Vec<Option<u64>>,
}
/// Where the reader hands each admitted row: its table, its cells in column order, their
/// source byte ranges and its number within the table in input order.
pub type RowSink<'d> = dyn FnMut(&Json, Json, Vec<Range<usize>>, u64) -> Result<()> + 'd;
/// Borrowed scratch for a streaming consumer. A consumer that retains a row
/// can move it out; otherwise its cell and span buffers serve the next row.
pub type StreamSink<'d> =
    dyn FnMut(&Json, &mut Json, &mut Vec<Range<usize>>, u64) -> Result<()> + 'd;
struct Reader<'b, 'c, 'd> {
    pg: bool,
    opts: ReadOptions,
    budget: &'b Budget<'c>,
    tables: BTreeMap<Name, Table>,
    /// SQLite has only `main` here. Keep the declared spelling for ids and exclusions.
    sqlite_names: BTreeMap<String, String>,
    excluded: BTreeMap<Name, ExcludedTable>,
    omitted: BTreeMap<&'static str, usize>,
    others: BTreeMap<String, usize>,
    metadata: u64,
    row: Json,
    spans: Vec<Range<usize>>,
    /// Schemas a `CREATE SCHEMA` declared, with the statement's offset.
    schemas: BTreeMap<String, usize>,
    rows: u64,
    cells: usize,
    sink: &'d mut StreamSink<'d>,
}
fn pos(source: &str, s: &str) -> usize {
    s.as_ptr() as usize - source.as_ptr() as usize
}
// Check before classifying a setting as omitted: these two govern lexing and decoding.
fn reading_setting(mut t: Tokens<'_, '_>) -> Result<()> {
    let (key, value) = if t.eat("set") {
        if !t.eat("session") {
            t.eat("local");
        }
        let key = t.pop()?;
        if !t.eat("=") {
            t.eat("to");
        }
        (key, t)
    } else if t.eat("reset") {
        let key = t.pop()?;
        if key.eq_ignore_ascii_case("all") {
            return Err(bad(
                "dump reading requires UTF8 and standard-conforming strings",
            ));
        }
        // A reset supplies no known value for either required setting.
        (key, Tokens(&[]))
    } else if t.eat("select") {
        if t.eat("pg_catalog") {
            t.need(".")?;
        }
        if !t.eat("set_config") {
            return Ok(());
        }
        t.need("(")?;
        let key = t.pop()?;
        t.need(",")?;
        (key, t)
    } else {
        return Ok(());
    };
    let key = key.trim_matches(['\'', '"']);
    let expected = if key.eq_ignore_ascii_case("standard_conforming_strings") {
        "on"
    } else if key.eq_ignore_ascii_case("client_encoding") || key.eq_ignore_ascii_case("names") {
        "UTF8"
    } else {
        return Ok(());
    };
    if !value
        .0
        .first()
        .is_some_and(|s| s.trim_matches('\'').eq_ignore_ascii_case(expected))
        || !matches!(value.0.get(1), None | Some(&","))
    {
        return Err(bad(format!("dump reading requires {key} = {expected}")));
    }
    Ok(())
}
fn class(mut t: Tokens<'_, '_>) -> &'static str {
    if t.eat("set") || t.eat("pragma") {
        "session"
    } else if t.eat("analyze") {
        "statistics"
    } else if t.eat("begin") || t.eat("commit") || t.eat("end") || t.eat("rollback") {
        "transaction"
    } else if t.eat("comment") {
        "comment"
    } else if t.eat("grant") || t.eat("revoke") {
        "grant"
    } else if t.eat("select") {
        if t.eat("pg_catalog") {
            t.eat(".");
        }
        if t.eat("setval") {
            "sequence_position"
        } else if t.eat("set_config") {
            "session"
        } else {
            "select"
        }
    } else if t.eat("alter") {
        let pair = |a: &str, b: &str| {
            t.0.windows(2).any(|p| {
                p.first().is_some_and(|s| s.eq_ignore_ascii_case(a))
                    && p.last().is_some_and(|s| s.eq_ignore_ascii_case(b))
            })
        };
        if pair("owner", "to") {
            "owner"
        } else if pair("owned", "by") {
            "sequence_ownership"
        } else if t
            .0
            .first()
            .is_some_and(|s| s.eq_ignore_ascii_case("sequence"))
        {
            "sequence"
        } else if pair("not", "null") {
            "not_null_clause"
        } else if pair("set", "default") {
            "default_clause"
        } else {
            "other"
        }
    } else if t.eat("create") {
        t.eat("unique");
        if t.eat("index") {
            "index"
        } else if t.eat("view") {
            "view"
        } else if t.eat("trigger") {
            "trigger"
        } else if t.eat("sequence") {
            "sequence"
        } else if t.eat("function") {
            "function"
        } else if t.eat("rule") {
            "rule"
        } else {
            "create"
        }
    } else {
        "other"
    }
}
/// The leading keywords of a statement the reader does not recognise: its first two words,
/// or fewer where a name, quoted text or punctuation comes first.
fn keywords(t: Tokens<'_, '_>) -> String {
    t.0.iter()
        .take_while(|s| s.bytes().all(|b| b.is_ascii_alphabetic() || b == b'_'))
        .take(2)
        .map(|s| s.to_ascii_uppercase())
        .collect::<Vec<_>>()
        .join(" ")
}
fn sqlite_system_table(name: &str) -> Option<&'static str> {
    if name.eq_ignore_ascii_case("sqlite_sequence") {
        Some("sequence_position")
    } else if [
        "sqlite_stat1",
        "sqlite_stat2",
        "sqlite_stat3",
        "sqlite_stat4",
    ]
    .iter()
    .any(|s| name.eq_ignore_ascii_case(s))
    {
        Some("statistics")
    } else {
        None
    }
}
fn excluded_insert_rows(mut t: Tokens<'_, '_>) -> Result<u64> {
    if t.0.first() == Some(&"(") {
        t.skip_group()?;
    }
    if t.eat("default") {
        t.need("values")?;
        t.end()?;
        return Ok(1);
    }
    t.need("values")?;
    let mut rows = 0;
    loop {
        t.skip_group()?;
        rows += 1;
        if !t.eat(",") {
            t.end()?;
            return Ok(rows);
        }
    }
}
/// Keep the profile's ordered-key requirement, but bind SQLite references
/// to the spelling of the matching key, including forward references.
fn references_key(key: &mut Json, unique: &[Json], pg: bool) -> bool {
    let Json::Object(fields) = key else {
        return false;
    };
    let Some(Json::Array(references)) = fields.get_mut("referenced_columns") else {
        return false;
    };
    for columns in unique {
        let Json::Array(names) = columns else {
            continue;
        };
        if names.as_slice() == references.as_slice() {
            return true;
        }
        if !pg
            && names.len() == references.len()
            && names.iter().zip(&*references).all(|(a, b)| {
                matches!((a, b), (Json::String(x), Json::String(y)) if x.eq_ignore_ascii_case(y))
            })
        {
            for (reference, name) in references.iter_mut().zip(names) {
                if let (Json::String(reference), Json::String(name)) = (reference, name) {
                    reference.clone_from(name);
                }
            }
            return true;
        }
    }
    false
}

impl Reader<'_, '_, '_> {
    fn charge_metadata(&mut self, bytes: u64) -> Result<()> {
        self.metadata = self.metadata.saturating_add(bytes);
        let allowed = (self.budget.limits.rss_bytes / 3).min(self.budget.working_bytes()?);
        if self.metadata > allowed {
            return Err(exceeded(
                self.budget,
                "bytes of retained schema and omission metadata",
                allowed,
                true,
                true,
                "convert the dump in parts with fewer schema objects",
            ));
        }
        Ok(())
    }
    fn too_many_rows(&self) -> regen_core::Error {
        exceeded(
            self.budget,
            "rows",
            self.budget.limits.rows,
            false,
            false,
            "convert the dump in parts",
        )
    }
    /// The tokens one statement may hold: the working memory over a token's size.
    fn many_tokens(&self, most: u64) -> regen_core::Error {
        exceeded(
            self.budget,
            "tokens of one statement",
            most,
            false,
            true,
            "split this statement into smaller ones",
        )
    }
    fn long_statement(&self) -> regen_core::Error {
        exceeded(
            self.budget,
            "bytes of one statement or COPY line",
            self.opts.statement_bytes as u64,
            true,
            true,
            "split this statement into smaller ones",
        )
    }
    fn omit(&mut self, c: &'static str, n: usize) -> Result<()> {
        if self.opts.strict {
            return Err(at(strict_refusal(c), n));
        }
        *self.omitted.entry(c).or_default() += 1;
        Ok(())
    }
    /// What the completed scan did not carry: a foreign key whose table or key is not
    /// carried, and a declared schema that holds no carried table, each counted.
    fn finish(&mut self) -> Result<()> {
        let carried: BTreeMap<Name, Vec<Json>> = self
            .tables
            .iter()
            .map(|(name, t)| {
                let keys = t.meta.get("constraints")?.as_array()?;
                let unique = keys
                    .iter()
                    .filter(|k| {
                        matches!(
                            k.get("kind").and_then(Json::as_str),
                            Ok("primary_key" | "unique")
                        )
                    })
                    .filter_map(|k| k.get("columns").ok().cloned())
                    .collect();
                Ok((name.clone(), unique))
            })
            .collect::<Result<_>>()?;
        for (name, t) in &self.tables {
            budget::keys(self.budget, &t.meta)?;
            // A row read while a column was nullable must hold under the completed table:
            // a NULL in a column a later key made NOT NULL is refused, as PostgreSQL would.
            for (i, c) in t.meta.get("columns")?.as_array()?.iter().enumerate() {
                if !c.get("nullable")?.as_bool()?
                    && let Some(Some(row)) = t.nulls.get(i)
                {
                    return Err(bad(format!(
                        "table {} row {row} column {}: NULL in a column that a later key makes NOT NULL; the dump's rows are carried as inserted",
                        name.1,
                        c.get("name")?.as_str()?
                    )));
                }
            }
        }
        let mut dropped = 0usize;
        for t in self.tables.values_mut() {
            if let Json::Object(m) = &mut t.meta
                && let Some(Json::Array(keys)) = m.get_mut("constraints")
            {
                let before = keys.len();
                keys.retain_mut(|k| {
                    if k.get("kind").and_then(Json::as_str).ok() != Some("foreign_key") {
                        return true;
                    }
                    let mut target = (
                        k.get("referenced_schema")
                            .and_then(Json::as_str)
                            .unwrap_or("")
                            .to_owned(),
                        k.get("referenced_table")
                            .and_then(Json::as_str)
                            .unwrap_or("")
                            .to_owned(),
                    );
                    if !self.pg
                        && let Some(name) = self.sqlite_names.get(&target.1.to_ascii_lowercase())
                        && name != &target.1
                        && let Json::Object(fields) = k
                        && let Some(Json::String(table)) = fields.get_mut("referenced_table")
                    {
                        target.1.clone_from(name);
                        table.clone_from(name);
                    }
                    match carried.get(&target) {
                        Some(unique) => references_key(k, unique, self.pg),
                        // A table never declared leaves the key to the schema's own refusal.
                        None => !self.excluded.contains_key(&target),
                    }
                });
                dropped += before - keys.len();
            }
        }
        for _ in 0..dropped {
            self.omit("foreign_key", 0)?;
        }
        let used: std::collections::BTreeSet<&str> = self
            .tables
            .keys()
            .map(|(schema, _)| schema.as_str())
            .collect();
        let unused: Vec<usize> = self
            .schemas
            .iter()
            .filter(|(name, _)| !used.contains(name.as_str()))
            .map(|(_, at)| *at)
            .collect();
        for at in unused {
            self.omit("schema", at)?;
        }
        Ok(())
    }
    fn admit_table(&mut self, name: &Name) -> Result<()> {
        self.charge_metadata((name.0.len() + name.1.len()) as u64 + 128)?;
        if self.tables.len().saturating_add(self.excluded.len()) as u64 >= self.budget.limits.tables
        {
            return Err(exceeded(
                self.budget,
                "tables",
                self.budget.limits.tables,
                false,
                false,
                "convert the dump in parts with fewer tables",
            ));
        }
        if self.pg {
            if self.excluded.contains_key(name) || self.tables.contains_key(name) {
                return Err(bad("duplicate table"));
            }
        } else {
            self.charge_metadata(2 * name.1.len() as u64 + 128)?;
            if self
                .sqlite_names
                .insert(name.1.to_ascii_lowercase(), name.1.clone())
                .is_some()
            {
                return Err(bad("duplicate SQLite table name"));
            }
        }
        Ok(())
    }
    fn insert_table(&self, t: &mut Tokens<'_, '_>) -> Result<Name> {
        let mut name = t.qualified(self.pg)?;
        if !self.pg
            && !self.tables.contains_key(&name)
            && let Some(declared) = self.sqlite_names.get(&name.1.to_ascii_lowercase())
        {
            name.1.clone_from(declared);
        }
        Ok(name)
    }
    fn columns(&self, name: &Name, t: &mut Tokens<'_, '_>) -> Result<Vec<usize>> {
        let cols = self
            .tables
            .get(name)
            .ok_or_else(|| bad("row references unknown table"))?
            .meta
            .get("columns")?
            .as_array()?;
        if t.0.first() != Some(&"(") {
            return Ok((0..cols.len()).collect());
        }
        let ns = t.names(self.pg)?;
        if ns.len() != cols.len() {
            return Err(bad("incomplete column list"));
        }
        let mut used = vec![false; cols.len()];
        let mut order = vec![];
        for n in ns {
            let i = cols
                .iter()
                .position(|c| {
                    c.get("name")
                        .and_then(Json::as_str)
                        .is_ok_and(|s| s == n || !self.pg && s.eq_ignore_ascii_case(&n))
                })
                .ok_or_else(|| bad("unknown column"))?;
            let v = used.get_mut(i).ok_or_else(limit)?;
            if *v {
                return Err(bad("duplicate column"));
            }
            *v = true;
            order.push(i);
        }
        Ok(order)
    }
    fn row(
        &mut self,
        name: &Name,
        order: &[usize],
        mut field: impl FnMut(&Json, &mut budget::Work, &mut Json) -> Result<Range<usize>>,
    ) -> Result<()> {
        if self.rows >= self.budget.limits.rows {
            return Err(self.too_many_rows());
        }
        if order.len() > self.opts.cells.saturating_sub(self.cells) {
            return Err(exceeded(
                self.budget,
                "cells",
                self.opts.cells as u64,
                false,
                false,
                "convert the dump in parts",
            ));
        }
        self.rows += 1;
        self.cells += order.len();
        let table = self
            .tables
            .get_mut(name)
            .ok_or_else(|| bad("unknown table"))?;
        let number = table.rows;
        table.rows += 1;
        let cols = table.meta.get("columns")?.as_array()?;
        let Json::Array(values) = &mut self.row else {
            return Err(bad("row sink did not return an array"));
        };
        values.resize_with(order.len(), || Json::Null);
        let spans = &mut self.spans;
        spans.resize(order.len(), 0..0);
        let profile = if self.pg { PG } else { SQLITE };
        let mut work = budget::Work::row(self.budget);
        // Array delimiters and LF. For common scalar rows, bound the key
        // while validating instead of encoding it twice before sorting.
        let mut key_bound = 3u64;
        for &idx in order {
            let col = cols.get(idx).ok_or_else(limit)?;
            let ty = col.get("native_type")?;
            // A refused value names its table, row and column, as a refused projection does.
            let place = |e: regen_core::Error| {
                budget::locate(
                    e,
                    &format!(
                        "table {} row {number} column {}",
                        name.1,
                        col.get("name").and_then(Json::as_str).unwrap_or("?")
                    ),
                )
            };
            let v = values.get_mut(idx).ok_or_else(limit)?;
            let span = field(ty, &mut work, v).map_err(place)?;
            let bytes = budget::decoded_bytes(v);
            work.charge(bytes)
                .and_then(|()| {
                    if bytes > self.budget.limits.decoded_cell_bytes {
                        Err(budget::cell_limit(self.budget))
                    } else {
                        Ok(())
                    }
                })
                .and_then(|()| {
                    if self.pg {
                        Ok(())
                    } else {
                        literal::sqlite_storage(v, ty)
                    }
                })
                .and_then(|()| value::cell(v, col, profile, self.budget))
                .map_err(|e| at(place(e), span.start))?;
            let tag = v.get("t")?.as_str()?;
            // Includes the comma and tagged-object syntax. An i64 needs at
            // most 20 digits with sign; control bytes escape as six bytes.
            key_bound = key_bound.saturating_add(match tag {
                "int" | "null" => 40,
                "text" => 20 + 6 * bytes,
                _ => u64::MAX,
            });
            if tag == "null" {
                // A later key can make this column NOT NULL; the first NULL is kept to name.
                table
                    .nulls
                    .get_mut(idx)
                    .ok_or_else(limit)?
                    .get_or_insert(number);
            }
            *spans.get_mut(idx).ok_or_else(limit)? = span;
        }
        // The row as read is held to the encoded-row limit before projection.
        if key_bound > self.budget.limits.encoded_row_bytes {
            budget::key_fits(self.budget, &self.row).map_err(|e| {
                at(
                    budget::locate(e, &format!("table {} row {number}", name.1)),
                    spans.first().map_or(0, |s| s.start),
                )
            })?;
        }
        (self.sink)(&table.meta, &mut self.row, spans, number)
    }
    fn create_table(&mut self, mut t: Tokens<'_, '_>, unlogged: bool, start: usize) -> Result<()> {
        let pg = self.pg;
        if t.eat("if") {
            t.need("not")?;
            t.need("exists")?;
        }
        let key = t.qualified(pg)?;
        self.admit_table(&key)?;
        if !pg && let Some(class) = sqlite_system_table(&key.1) {
            self.excluded.insert(key, ExcludedTable { class, rows: 0 });
            return self.omit(class, start);
        }
        let (meta, omitted) = match ddl::create(&mut t, pg, unlogged, &key, self.budget) {
            Err(e) if e.disposition == regen_core::contracts::Disposition::Unsupported => {
                self.excluded.insert(
                    key,
                    ExcludedTable {
                        class: e.code,
                        rows: 0,
                    },
                );
                return self.omit("table", start);
            }
            result => result?,
        };
        for clause in omitted {
            self.omit(clause, start)?;
        }
        self.charge_metadata(meta.memory_bytes())?;
        budget::keys(self.budget, &meta)?;
        let nulls = vec![None; meta.get("columns")?.as_array()?.len()];
        self.tables.insert(
            key,
            Table {
                meta,
                rows: 0,
                nulls,
            },
        );
        Ok(())
    }
    fn statement(
        &mut self,
        mut t: Tokens<'_, '_>,
        source: &str,
        start: usize,
        block: &mut Block,
    ) -> Result<()> {
        let first = t;
        let pg = self.pg;
        if pg {
            reading_setting(t)?;
        }
        if t.eat("create") {
            let unlogged = pg && t.eat("unlogged");
            if t.eat("table") {
                return self.create_table(t, unlogged, start);
            }
            if pg && t.eat("schema") {
                // Written with its tables; counted at the end if no carried table is in it.
                let name = t.name(pg)?;
                if !self.schemas.contains_key(&name) {
                    self.charge_metadata(name.len() as u64 + 128)?;
                    self.schemas.insert(name, start);
                }
                return t.end();
            }
        } else if pg && t.eat("alter") && t.eat("table") {
            t.eat("only");
            let name = t.qualified(pg)?;
            if t.eat("add")
                && t.0
                    .first()
                    .is_some_and(|s| s.eq_ignore_ascii_case("constraint"))
            {
                // A check added after the data is a check clause, as one in the table is.
                let check = t.0.get(2).is_some_and(|s| s.eq_ignore_ascii_case("check"));
                if self.excluded.contains_key(&name) {
                    return self.omit(if check { "check_clause" } else { "constraint" }, start);
                }
                let table = self
                    .tables
                    .get_mut(&name)
                    .ok_or_else(|| bad("constraint references unknown table"))?;
                if let Json::Object(m) = &mut table.meta
                    && let Some(Json::Array(keys)) = m.get_mut("constraints")
                {
                    match ddl::constraint(&mut t, pg, None, &name.1, keys.len()) {
                        Err(e)
                            if e.disposition == regen_core::contracts::Disposition::Unsupported =>
                        {
                            return self
                                .omit(if check { "check_clause" } else { "constraint" }, start);
                        }
                        k => keys.push(k?),
                    }
                }
                // PostgreSQL makes a primary key's columns NOT NULL when it adds the key.
                budget::keys(self.budget, &table.meta)?;
                ddl::key_columns_not_null(&mut table.meta)?;
                let bytes = table
                    .meta
                    .get("constraints")?
                    .as_array()?
                    .last()
                    .map_or(0, Json::memory_bytes);
                self.charge_metadata(bytes)?;
                return t.end();
            }
        } else if t.eat("insert") {
            return self.insert(t, source, start);
        } else if pg && t.eat("copy") {
            return self.copy(t, block, start);
        }
        let c = class(first);
        if c == "other" {
            let k = keywords(first);
            if self.opts.strict {
                return Err(at(strict_refusal(&format!("other ({k})")), start));
            }
            if !self.others.contains_key(&k) {
                self.charge_metadata(k.len() as u64 + 128)?;
            }
            *self.others.entry(k).or_default() += 1;
        }
        self.omit(c, start)
    }

    fn insert(&mut self, mut t: Tokens<'_, '_>, source: &str, start: usize) -> Result<()> {
        let pg = self.pg;
        t.need("into")?;
        let name = self.insert_table(&mut t)?;
        if !pg && name.1.eq_ignore_ascii_case("sqlite_schema") {
            for token in [
                "(", "type", ",", "name", ",", "tbl_name", ",", "rootpage", ",", "sql", ")",
                "values", "(", "'table'", ",",
            ] {
                t.need(token)?;
            }
            let key = (name.0, t.name(false)?);
            self.admit_table(&key)?;
            self.excluded.insert(
                key,
                ExcludedTable {
                    class: "virtual_table",
                    rows: 0,
                },
            );
            return self.omit("virtual_table", start);
        }
        let system = if pg {
            None
        } else {
            sqlite_system_table(&name.1)
        };
        if let Some(class) = system
            && !self.excluded.contains_key(&name)
        {
            self.admit_table(&name)?;
            self.excluded
                .insert(name.clone(), ExcludedTable { class, rows: 0 });
        }
        if let Some(table) = self.excluded.get_mut(&name) {
            let count = excluded_insert_rows(t)?;
            if count > self.budget.limits.rows.saturating_sub(self.rows) {
                return Err(self.too_many_rows());
            }
            self.rows += count;
            table.rows += count;
            return self.omit(system.unwrap_or("insert"), start);
        }
        let order = self.columns(&name, &mut t)?;
        if !t.eat("values") {
            return self.omit("insert", start);
        }
        loop {
            self.tuple(&name, &order, &mut t, source, start)?;
            if !t.eat(",") {
                break;
            }
        }
        t.end()
    }
    /// One parenthesized row of `INSERT … VALUES`.
    fn tuple(
        &mut self,
        name: &Name,
        order: &[usize],
        t: &mut Tokens<'_, '_>,
        source: &str,
        base: usize,
    ) -> Result<()> {
        let pg = self.pg;
        t.need("(")?;
        let mut first_field = true;
        self.row(name, order, |ty, work, cell| {
            if !first_field {
                t.need(",")?;
            }
            first_field = false;
            let before = t.0;
            let start = base
                + pos(
                    source,
                    before.first().ok_or_else(|| bad("missing literal"))?,
                );
            literal::insert_into(t, pg, ty, work, cell).map_err(|e| at(e, start))?;
            let last = before.get(before.len() - t.0.len() - 1).ok_or_else(limit)?;
            Ok(start..base + pos(source, last) + last.len())
        })?;
        t.need(")")
    }
    /// Where the rows of an `INSERT … VALUES` go, when the tokens before `VALUES` are exactly
    /// `INSERT INTO name [(columns)]`: a table's rows are read tuple by tuple, an excluded
    /// table's counted. Any other form is read as one statement.
    fn values_target(&mut self, mut t: Tokens<'_, '_>) -> Result<Option<Values>> {
        let pg = self.pg;
        if !(t.eat("insert") && t.eat("into")) {
            return Ok(None);
        }
        let name = self.insert_table(&mut t)?;
        if !pg && name.1.eq_ignore_ascii_case("sqlite_schema") {
            return Ok(None);
        }
        let system = if pg {
            None
        } else {
            sqlite_system_table(&name.1)
        };
        if self.excluded.contains_key(&name) || system.is_some() {
            if t.0.first() == Some(&"(") {
                t.skip_group()?;
            }
            if !t.0.is_empty() {
                return Ok(None);
            }
            if let Some(class) = system
                && !self.excluded.contains_key(&name)
            {
                self.admit_table(&name)?;
                self.excluded
                    .insert(name.clone(), ExcludedTable { class, rows: 0 });
            }
            return Ok(Some(Values::Excluded(name, system.unwrap_or("insert"))));
        }
        let order = self.columns(&name, &mut t)?;
        Ok(t.0.is_empty().then_some(Values::Rows(name, order)))
    }
    fn copy(&mut self, mut t: Tokens<'_, '_>, block: &mut Block, start: usize) -> Result<()> {
        let pg = self.pg;
        let name = t.qualified(pg)?;
        let excluded = self.excluded.contains_key(&name);
        let order = if excluded {
            if t.0.first() == Some(&"(") {
                t.names(pg)?;
            }
            Vec::new()
        } else {
            self.columns(&name, &mut t)?
        };
        if !t.eat("from") {
            return self.omit("copy", start);
        }
        t.need("stdin")?;
        t.end()?;
        if excluded {
            self.omit("copy", start)?;
        }
        *block = Block::Copy {
            name,
            order: (!excluded).then_some(order),
            header: true,
        };
        Ok(())
    }

    fn copy_line(
        &mut self,
        name: &Name,
        order: Option<&[usize]>,
        line: &str,
        offset: usize,
    ) -> Result<()> {
        let Some(order) = order else {
            return self.excluded_row(name);
        };
        let mut fields = line.split('\t');
        self.row(name, order, |ty, work, cell| {
            let s = fields.next().ok_or_else(|| bad("short COPY row"))?;
            let n = offset + pos(line, s);
            literal::copy_into(s, ty, work, cell).map_err(|e| at(e, n))?;
            Ok(n..n + s.len())
        })?;
        if fields.next().is_some() {
            return Err(bad("extra COPY field"));
        }
        Ok(())
    }

    fn excluded_row(&mut self, name: &Name) -> Result<()> {
        if self.rows >= self.budget.limits.rows {
            return Err(self.too_many_rows());
        }
        self.rows += 1;
        self.excluded.get_mut(name).ok_or_else(limit)?.rows += 1;
        Ok(())
    }

    fn scan(&mut self, input: &mut dyn std::io::Read) -> Result<()> {
        let mut window = lex::Window::new();
        let mut block = Block::Statements;
        let mut consumed = 0;
        loop {
            window.refill(input, consumed, self.opts.statement_bytes, self.budget)?;
            consumed = self.batch(&window, &mut block)?;
            if window.eof {
                return match block {
                    Block::Statements => Ok(()),
                    Block::Values { start, .. } => {
                        Err(at(bad("unterminated SQL statement"), start))
                    }
                    Block::Copy { .. } => {
                        Err(at(bad("unterminated COPY block"), window.base + consumed))
                    }
                };
            }
            if window.text.len() - consumed > self.opts.statement_bytes.saturating_add(3) {
                return Err(at(self.long_statement(), window.base + consumed));
            }
        }
    }

    fn batch(&mut self, window: &lex::Window, block: &mut Block) -> Result<usize> {
        let mut rest = window.text.as_str();
        let mut tokens = Vec::new();
        let most = self
            .budget
            .working_bytes()?
            .min(self.budget.limits.rss_bytes / 8)
            / size_of::<&str>() as u64;
        while !rest.is_empty() {
            self.budget.check()?;
            if let Block::Copy {
                name,
                order,
                header,
            } = block
            {
                let offset = window.base + pos(&window.text, rest);
                let (line, tail) = match rest.split_once('\n') {
                    Some(pair) => pair,
                    None if !window.eof => break,
                    None if *header => return Err(at(bad("incomplete COPY header"), offset)),
                    None => (rest, ""),
                };
                let line = line.strip_suffix('\r').unwrap_or(line);
                if line.len() > self.opts.statement_bytes {
                    return Err(at(self.long_statement(), offset));
                }
                if *header {
                    if !line.trim().is_empty() {
                        return Err(at(bad("unexpected bytes after COPY header"), offset));
                    }
                    *header = false;
                } else if line == "\\." {
                    *block = Block::Statements;
                } else if window.eof && tail.is_empty() {
                    return Err(at(bad("unterminated COPY block"), offset));
                } else {
                    self.copy_line(name, order.as_deref(), line, offset)
                        .map_err(|e| at(e, offset))?;
                }
                rest = tail;
                continue;
            }
            rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace());
            if rest.is_empty() {
                break;
            }
            let start = window.base + pos(&window.text, rest);
            tokens.clear();
            let Some(len) = self
                .unit(rest, start, window.eof, block, &mut tokens, most)
                .map_err(|e| at(e, start))?
            else {
                break;
            };
            rest = rest.split_at(len).1;
        }
        Ok(window.text.len() - rest.len())
    }

    /// Commit only complete units: retrying an incomplete suffix must not
    /// duplicate rows, comments, omissions or schema changes.
    fn unit<'s>(
        &mut self,
        source: &'s str,
        start: usize,
        eof: bool,
        block: &mut Block,
        tokens: &mut Vec<&'s str>,
        most: u64,
    ) -> Result<Option<usize>> {
        let mut rest = source;
        let mut comments = 0;
        let mut delimiter = lex::Delimiter::default();
        loop {
            rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace());
            let n = start + pos(source, rest);
            if rest.is_empty() {
                return if eof {
                    Err(bad("unterminated SQL statement"))
                } else {
                    Ok(None)
                };
            }
            let Some(tok) = lex::complete(rest, self.pg, eof).map_err(|e| at(e, n))? else {
                return Ok(None);
            };
            rest = rest.split_at(tok.len()).1;
            let len = source.len() - rest.len();
            if len > self.opts.statement_bytes {
                return Err(self.long_statement());
            }
            if tok.starts_with("--") || tok.starts_with("/*") {
                if tokens.is_empty() || self.opts.strict {
                    self.omit("comment", n)?;
                    return Ok(Some(len));
                }
                comments += 1;
                continue;
            }
            if tok.starts_with('\\') {
                if !self.pg
                    || !tokens.is_empty()
                    || !matches!(block, Block::Statements)
                    || !matches!(
                        tok.split_ascii_whitespace().next(),
                        Some("\\restrict" | "\\unrestrict" | "\\connect")
                    )
                {
                    return Err(at(bad("unexpected backslash command in SQL dump"), n));
                }
                self.omit("directive", n)?;
                return Ok(Some(len));
            }
            if let Block::Values {
                target,
                start: header,
                separator,
            } = block
            {
                if *separator {
                    match tok {
                        "," => *separator = false,
                        ";" => {
                            if let Values::Excluded(_, class) = target {
                                self.omit(class, *header)?;
                            }
                            *block = Block::Statements;
                        }
                        _ => return Err(at(bad("unexpected token after a VALUES row"), n)),
                    }
                    return Ok(Some(len));
                }
                if tokens.is_empty() && tok != "(" {
                    return Err(at(bad("expected ( of a VALUES row"), n));
                }
            } else if delimiter.ends_statement(tok, tokens) {
                if !tokens.is_empty() {
                    self.statement(Tokens(tokens), source, start, block)?;
                }
                break;
            } else if delimiter.values(tok, tokens)
                && let Some(target) = self.values_target(Tokens(tokens))?
            {
                *block = Block::Values {
                    target,
                    start,
                    separator: false,
                };
                break;
            }
            if tokens.len() as u64 >= most {
                return Err(at(self.many_tokens(most), n));
            }
            delimiter.note(tok, tokens, self.pg);
            if tokens.len() == tokens.capacity() {
                let more = tokens
                    .len()
                    .max(8)
                    .min(usize::try_from(most).unwrap_or(usize::MAX) - tokens.len());
                tokens
                    .try_reserve_exact(more)
                    .map_err(|_allocation| limit())?;
            }
            tokens.push(tok);
            if let Block::Values {
                target, separator, ..
            } = block
                && delimiter.parens == 0
            {
                match target {
                    Values::Rows(name, order) => {
                        let mut t = Tokens(tokens);
                        self.tuple(name, order, &mut t, source, start)?;
                        t.end()?;
                    }
                    Values::Excluded(name, _) => self.excluded_row(name)?,
                }
                *separator = true;
                break;
            }
        }
        if comments != 0 {
            *self.omitted.entry("comment").or_default() += comments;
        }
        Ok(Some(source.len() - rest.len()))
    }
}
/// What [`scan`] read besides the rows: the admitted schema and what it did not carry.
#[derive(Debug)]
pub struct Scanned {
    pub schema: Schema,
    pub omitted: BTreeMap<&'static str, usize>,
    /// The leading keywords of each statement counted as `other`, with its count.
    pub others: BTreeMap<String, usize>,
    /// Tables absent from the schema, keyed by (schema name, table name).
    pub excluded: BTreeMap<(String, String), ExcludedTable>,
}
/// Read a UTF-8 dump without executing SQL, handing each admitted row to `sink` as soon
/// as it is read; nothing of the rows is kept.
///
/// # Errors
/// Refuses malformed carried data, invalid schema, exceeded limits, strict omissions and
/// the sink's error.
pub fn scan(
    engine: Engine,
    input: &[u8],
    options: ReadOptions,
    budget: &Budget<'_>,
    sink: &mut RowSink<'_>,
) -> Result<Scanned> {
    if input.len() as u64 > budget.limits.input_resource_bytes {
        return Err(exceeded_input(budget));
    }
    scan_stream(
        engine,
        &mut std::io::Cursor::new(input),
        options,
        budget,
        &mut |table, row, spans, n| {
            sink(
                table,
                std::mem::replace(row, Json::Array(Vec::new())),
                std::mem::take(spans),
                n,
            )
        },
    )
}

/// Read SQL from a refillable byte source. Only the current statement header,
/// tuple or COPY line needs to fit the window. The caller owns input custody.
///
/// # Errors
/// As [`scan`], except that the input need not fit in memory. I/O errors abort the scan.
pub fn scan_stream(
    engine: Engine,
    input: &mut dyn std::io::Read,
    options: ReadOptions,
    budget: &Budget<'_>,
    sink: &mut StreamSink<'_>,
) -> Result<Scanned> {
    let profile = engine.profile();
    let mut r = Reader {
        pg: profile == PG,
        opts: options,
        budget,
        tables: BTreeMap::new(),
        sqlite_names: BTreeMap::new(),
        excluded: BTreeMap::new(),
        omitted: BTreeMap::new(),
        others: BTreeMap::new(),
        metadata: 0,
        row: Json::Array(Vec::new()),
        spans: Vec::new(),
        schemas: BTreeMap::new(),
        rows: 0,
        cells: 0,
        sink,
    };
    r.scan(input)?;
    r.finish()?;
    let tables = r.tables.into_values().map(|t| t.meta).collect();
    let schema = Schema::admit(
        Json::object([
            ("format", Json::string("regen.db.schema/1")),
            ("profile", Json::string(profile)),
            ("tables", Json::Array(tables)),
        ]),
        budget,
        false,
    )?;
    budget::schema_size(budget, &schema)?;
    Ok(Scanned {
        schema,
        omitted: r.omitted,
        others: r.others,
        excluded: r.excluded,
    })
}
/// Read a dump into memory: [`scan`], keeping every row, each table's rows in the order of
/// their canonical encoding. For dumps that fit in memory; the command streams instead.
///
/// # Errors
/// As [`scan`].
pub fn read(
    engine: Engine,
    input: &[u8],
    options: ReadOptions,
    budget: &Budget<'_>,
) -> Result<ReadDump> {
    type Kept = Vec<(Vec<u8>, Json, Vec<Range<usize>>)>;
    let mut kept: BTreeMap<String, Kept> = BTreeMap::new();
    let scanned = scan(
        engine,
        input,
        options,
        budget,
        &mut |table, row, spans, _| {
            let key = budget::key(budget, &row)?;
            kept.entry(table.get("id")?.as_str()?.to_owned())
                .or_default()
                .push((key, row, spans));
            Ok(())
        },
    )?;
    let mut rows = BTreeMap::new();
    let mut spans = BTreeMap::new();
    for table in scanned.schema.tables()? {
        let id = table.get("id")?.as_str()?.to_owned();
        let mut entries = kept.remove(&id).unwrap_or_default();
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        let (v, s) = entries.into_iter().map(|(_, r, s)| (r, s)).unzip();
        rows.insert(id.clone(), v);
        spans.insert(id, s);
    }
    Ok(ReadDump {
        snapshot: Snapshot {
            schema: scanned.schema,
            rows,
        },
        spans,
        omitted: scanned.omitted,
        others: scanned.others,
        excluded: scanned.excluded,
    })
}
pub use writer::{SqlSink, TextTable, write};

/// Text for one admitted scalar in a string-only table.
///
/// # Errors
/// Null has no distinct CSV spelling and binary values require a typed dump.
pub fn record_text(cell: &Json) -> Result<String> {
    if matches!(cell.get("t")?.as_str()?, "bytes" | "null") {
        return Err(bad("use the typed dump for binary or NULL cells"));
    }
    scalar::plain(cell)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn binary_literals_preserve_each_octet_and_padding() -> Result<()> {
        let budget = Budget::new(crate::Limits::default(), &regen_core::NeverCancel)?;
        let bytes: Vec<_> = (0..=u8::MAX).collect();
        for (engine, sql) in [
            #[cfg(feature = "sql-pg")]
            (Engine::Postgres, "CREATE TABLE t(v bytea);"),
            #[cfg(feature = "sql-sqlite")]
            (Engine::Sqlite, "CREATE TABLE t(v BLOB);"),
        ] {
            let mut data = read(engine, sql.as_bytes(), ReadOptions::default(), &budget)?;
            let rows = data.snapshot.rows.values_mut().next().ok_or_else(limit)?;
            for length in 0..=bytes.len() {
                rows.push(Json::Array(vec![scalar::bytes_cell(
                    bytes.get(..length).ok_or_else(limit)?,
                )?]));
            }
            let sql = write(engine, &data.snapshot, &budget)?;
            let recovered = read(engine, sql.as_bytes(), ReadOptions::default(), &budget)?;
            assert!(recovered.omitted.is_empty());
            assert_eq!(
                recovered.spans.values().map(Vec::len).sum::<usize>(),
                bytes.len() + 1
            );
            assert_eq!(sql, write(engine, &recovered.snapshot, &budget)?);
            let mut expected = data
                .snapshot
                .rows
                .into_values()
                .flatten()
                .map(|r| r.canonical(budget.limits.encoded_row_bytes))
                .collect::<Result<Vec<_>>>()?;
            expected.sort();
            let actual = recovered
                .snapshot
                .rows
                .into_values()
                .flatten()
                .map(|r| r.canonical(budget.limits.encoded_row_bytes))
                .collect::<Result<Vec<_>>>()?;
            assert_eq!(actual, expected);
        }
        Ok(())
    }
}
