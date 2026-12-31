// SPDX-License-Identifier: Apache-2.0
use super::{Budget, Engine, Json, PG, Result, Snapshot, bad, ddl, literal};
use crate::schema::Schema;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// The only identifier-to-SQL boundary, including constraint and namespace names.
/// PostgreSQL keeps the first 63 bytes of a name (`NAMEDATALEN` - 1) and drops the rest.
pub(super) const PG_IDENTIFIER_BYTES: usize = 63;
/// The refusal of a PostgreSQL name above [`PG_IDENTIFIER_BYTES`], read or written.
pub(super) fn pg_identifier(s: &str) -> regen_core::Error {
    regen_core::Error::new(
        regen_core::contracts::Disposition::LimitExceeded,
        "limit_exceeded",
        format!(
            "SQL dump conversion: bytes of the identifier {:?} above {PG_IDENTIFIER_BYTES}, the most PostgreSQL keeps of a name; rename it to a shorter name",
            s.get(..32).unwrap_or(s)
        ),
    )
}
fn ident(s: &str, pg: bool) -> Result<String> {
    if s.contains('\0') || s.is_empty() {
        return Err(bad("empty or NUL identifier"));
    }
    if pg && s.len() > PG_IDENTIFIER_BYTES {
        return Err(pg_identifier(s));
    }
    Ok(format!("\"{}\"", s.replace('"', "\"\"")))
}
fn qualified(schema: &str, name: &str, pg: bool) -> Result<String> {
    if pg {
        Ok(format!("{}.{}", ident(schema, true)?, ident(name, true)?))
    } else if schema == "main" {
        ident(name, false)
    } else {
        Err(bad("SQLite dump requires the main namespace"))
    }
}
fn text<'a>(j: &'a Json, key: &str) -> Result<&'a str> {
    j.get(key)?.as_str()
}
fn names(j: &Json, key: &str, pg: bool) -> Result<String> {
    Ok(j.get(key)?
        .as_array()?
        .iter()
        .map(|n| ident(n.as_str()?, pg))
        .collect::<Result<Vec<_>>>()?
        .join(", "))
}
fn key_sql(j: &Json, pg: bool, schema: &str) -> Result<String> {
    let k = text(j, "kind")?;
    let mut s = format!(
        "CONSTRAINT {} {} ({})",
        ident(text(j, "name")?, pg)?,
        match k {
            "primary_key" => "PRIMARY KEY",
            "foreign_key" => "FOREIGN KEY",
            "unique" if !j.get("nulls_distinct")?.as_bool()? => "UNIQUE NULLS NOT DISTINCT",
            "unique" => "UNIQUE",
            _ => return Err(bad("unknown key")),
        },
        names(j, "columns", pg)?
    );
    if k == "foreign_key" {
        let rs = text(j, "referenced_schema")?;
        if !pg && rs != schema {
            return Err(bad("SQLite foreign key crosses namespaces"));
        }
        let _ = write!(
            s,
            " REFERENCES {} ({})",
            qualified(rs, text(j, "referenced_table")?, pg)?,
            names(j, "referenced_columns", pg)?
        );
        if text(j, "match")? == "full" {
            s += " MATCH FULL";
        }
        for (key, clause) in [("on_delete", " ON DELETE "), ("on_update", " ON UPDATE ")] {
            let action = text(j, key)?;
            if action != "no_action" {
                s += clause;
                s += &action.replace('_', " ").to_ascii_uppercase();
            }
        }
        if j.get("deferrable")?.as_bool()? {
            s += " DEFERRABLE";
        }
        if j.get("initially_deferred")?.as_bool()? {
            s += " INITIALLY DEFERRED";
        }
    }
    Ok(s)
}
pub(super) fn type_sql(ty: &Json, pg: bool, strict: bool) -> Result<String> {
    if !pg {
        let d = text(ty, "declared_type")?;
        if ddl::affinity(d, strict) != text(ty, "affinity")?
            || strict && !d.eq_ignore_ascii_case(text(ty, "strict_type")?)
        {
            return Err(bad(
                "SQLite declaration disagrees with affinity or STRICT type",
            ));
        }
        return if d.is_empty() {
            Ok(String::new())
        } else {
            ident(d, false)
        };
    }
    let n = text(ty, "name")?;
    Ok(match n {
        "numeric" => {
            if let Json::Integer(p) = ty.get("precision")? {
                format!("numeric({p},{})", ty.get("scale")?.as_i64()?)
            } else {
                n.into()
            }
        }
        "varchar" => {
            if let Json::Integer(p) = ty.get("length")? {
                format!("varchar({p})")
            } else {
                n.into()
            }
        }
        "timestamp" | "timestamptz" => format!("{n}({})", ty.get("precision")?.as_i64()?),
        _ => n.into(),
    })
}
/// All outputs enforce the per-statement limit. Only a retained dump
/// consumes the codec's whole-output allowance.
struct Out<'a, 'b, W> {
    writer: W,
    bytes: u64,
    maximum: u64,
    statement: u64,
    budget: &'a Budget<'b>,
}
impl<W: std::io::Write> Out<'_, '_, W> {
    fn put(&mut self, s: &str) -> Result<()> {
        let needed = self
            .bytes
            .checked_add(s.len() as u64)
            .ok_or_else(crate::limit)?;
        if needed > self.maximum {
            let mut error = super::budget::exceeded_output(self.budget, "the SQL dump");
            let _ = write!(error.message, "; at least {needed} output bytes needed");
            return Err(error);
        }
        self.writer.write_all(s.as_bytes()).map_err(crate::io)?;
        self.bytes = needed;
        Ok(())
    }
    /// One statement or COPY line, without its line feed.
    fn statement(&mut self, s: &str) -> Result<()> {
        if s.len() as u64 > self.statement {
            return Err(super::exceeded(
                self.budget,
                "bytes of one statement or COPY line",
                self.statement,
                true,
                true,
                "this row's values must be shorter together",
            ));
        }
        self.put(s)?;
        self.put("\n")
    }
}
/// Write an ordered sequence of text records. The same quoted INSERT
/// grammar applies to SQLite and PostgreSQL with standard-conforming strings.
pub struct TextTable<'a, 'b> {
    out: Out<'a, 'b, Vec<u8>>,
    columns: usize,
}

impl std::fmt::Debug for TextTable<'_, '_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextTable")
            .field("columns", &self.columns)
            .finish_non_exhaustive()
    }
}

impl<'a, 'b> TextTable<'a, 'b> {
    /// # Errors
    /// The column identifiers must be distinct and fit the engine's limits.
    pub fn new<'c>(
        engine: Engine,
        header: impl Iterator<Item = &'c str>,
        budget: &'a Budget<'b>,
    ) -> Result<Self> {
        let mut out = Out {
            writer: Vec::new(),
            bytes: 0,
            maximum: budget.limits.output_bytes.min(budget.limits.rss_bytes / 2),
            statement: super::budget::statement_bytes(budget) as u64,
            budget,
        };
        let pg = engine.profile() == PG;
        let mut names = BTreeSet::new();
        out.put("CREATE TABLE \"records\" (")?;
        for name in header {
            if !names.is_empty() {
                out.put(", ")?;
            }
            if !names.insert(if pg {
                name.to_owned()
            } else {
                name.to_ascii_lowercase()
            }) {
                return Err(bad("use distinct column names for this engine"));
            }
            out.put(&ident(name, pg)?)?;
            out.put(" TEXT NOT NULL")?;
            if out.bytes + 2 > out.statement {
                return Err(crate::limit());
            }
        }
        if names.is_empty() {
            return Err(bad("supply a header"));
        }
        out.put(");\n")?;
        Ok(Self {
            out,
            columns: names.len(),
        })
    }

    /// # Errors
    /// Refuses a ragged row, NUL, cancellation or output above the budget.
    pub fn row<'c>(&mut self, values: impl Iterator<Item = &'c str>) -> Result<()> {
        self.out.budget.check()?;
        let start = self.out.bytes;
        self.out.put("INSERT INTO \"records\" VALUES (")?;
        let mut width = 0;
        for value in values {
            if value.contains('\0') {
                return Err(bad("remove NUL from text"));
            }
            if width > 0 {
                self.out.put(", ")?;
            }
            self.out.put("'")?;
            for part in value.split_inclusive('\'') {
                self.out.put(part)?;
                if part.ends_with('\'') {
                    self.out.put("'")?;
                }
            }
            self.out.put("'")?;
            if self.out.bytes - start + 2 > self.out.statement {
                return Err(crate::limit());
            }
            width += 1;
        }
        if width != self.columns {
            return Err(bad("use the header field count"));
        }
        self.out.put(");\n")
    }

    #[must_use]
    pub fn finish(self) -> Vec<u8> {
        self.out.writer
    }
}

/// Schema indices are in (schema name, table name) order. Use that order
/// to break ties between ready tables and for any cyclic remainder.
fn sqlite_order(tables: &[Json], budget: &Budget<'_>) -> Result<Vec<usize>> {
    let names = tables
        .iter()
        .enumerate()
        .map(|(i, t)| Ok(((text(t, "schema_name")?, text(t, "table_name")?), i)))
        .collect::<Result<BTreeMap<_, _>>>()?;
    let mut children = vec![Vec::new(); tables.len()];
    let mut pending = vec![0_usize; tables.len()];
    let mut ready = BTreeSet::new();
    for (child, (table, count)) in tables.iter().zip(&mut pending).enumerate() {
        budget.check()?;
        for key in table.get("constraints")?.as_array()? {
            if text(key, "kind")? == "foreign_key" {
                let target = (
                    text(key, "referenced_schema")?,
                    text(key, "referenced_table")?,
                );
                let parent = *names
                    .get(&target)
                    .ok_or_else(|| bad("unknown foreign key table"))?;
                if parent != child {
                    children
                        .get_mut(parent)
                        .ok_or_else(crate::limit)?
                        .push(child);
                    *count += 1;
                }
            }
        }
        if *count == 0 {
            ready.insert(child);
        }
    }
    let mut order = Vec::with_capacity(tables.len());
    while let Some(parent) = ready.pop_first() {
        budget.check()?;
        order.push(parent);
        for &child in children.get(parent).ok_or_else(crate::limit)? {
            let count = pending.get_mut(child).ok_or_else(crate::limit)?;
            *count -= 1;
            if *count == 0 {
                ready.insert(child);
            }
        }
    }
    order.extend(
        pending
            .iter()
            .enumerate()
            .filter_map(|(i, &n)| (n != 0).then_some(i)),
    );
    Ok(order)
}

/// Writes SQLite tables before their rows, with parents first where possible.
/// PostgreSQL writes each table with its rows, then all keys, foreign keys last.
pub struct SqlSink<'a, 'b, W = Vec<u8>> {
    out: Out<'a, 'b, W>,
    name: String,
    line: String,
    pg: bool,
    sqlite_order: Option<Vec<usize>>,
    schemas: BTreeSet<String>,
    keys: Vec<String>,
    fks: Vec<String>,
    rows: u64,
    total: u64,
}
impl<W> std::fmt::Debug for SqlSink<'_, '_, W> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SqlSink")
            .field("bytes", &self.out.bytes)
            .finish_non_exhaustive()
    }
}
impl<'a, 'b> SqlSink<'a, 'b> {
    /// A writer for `schema`, which must have `engine`'s native profile.
    ///
    /// # Errors
    /// Refuses a schema of the other engine.
    pub fn new(engine: Engine, schema: &Schema, budget: &'a Budget<'b>) -> Result<Self> {
        Self::with_writer(
            engine,
            schema,
            budget,
            Vec::new(),
            budget.limits.output_bytes,
        )
    }
    /// The retained dump, including any deferred PostgreSQL keys.
    ///
    /// # Errors
    /// Refuses output above the budget.
    pub fn finish(mut self) -> Result<String> {
        self.keys()?;
        String::from_utf8(self.out.writer).map_err(|e| bad(e.to_string()))
    }
}
impl<'a, 'b, W: std::io::Write> SqlSink<'a, 'b, W> {
    /// Write SQL to the caller's staged file without retaining the dump.
    ///
    /// # Errors
    /// Refuses a schema of the other engine.
    pub fn streaming(
        engine: Engine,
        schema: &Schema,
        budget: &'a Budget<'b>,
        writer: W,
    ) -> Result<Self> {
        Self::with_writer(engine, schema, budget, writer, u64::MAX)
    }

    fn with_writer(
        engine: Engine,
        schema: &Schema,
        budget: &'a Budget<'b>,
        writer: W,
        maximum: u64,
    ) -> Result<Self> {
        if schema.profile()? != engine.profile() {
            return Err(bad("dump writer requires its native schema profile"));
        }
        let mut sink = Self {
            out: Out {
                writer,
                maximum,
                bytes: 0,
                statement: super::budget::statement_bytes(budget) as u64,
                budget,
            },
            line: String::new(),
            name: String::new(),
            pg: engine.profile() == PG,
            sqlite_order: None,
            schemas: BTreeSet::new(),
            keys: vec![],
            fks: vec![],
            rows: 0,
            total: 0,
        };
        if !sink.pg {
            let tables = schema.tables()?;
            let order = sqlite_order(tables, budget)?;
            let mut names = BTreeSet::new();
            for &i in &order {
                let table = tables.get(i).ok_or_else(crate::limit)?;
                if !names.insert(text(table, "table_name")?.to_ascii_lowercase()) {
                    return Err(bad("duplicate SQLite table name"));
                }
                ddl::sqlite_columns(table.get("columns")?.as_array()?)?;
                sink.create_table(table)?;
            }
            sink.sqlite_order = Some(order);
        }
        Ok(sink)
    }
    /// Finish the staged dump, including the final newline for an empty schema.
    ///
    /// # Errors
    /// Propagates a failed write or an oversized key statement.
    pub fn finish_stream(mut self) -> Result<()> {
        self.keys()?;
        if self.out.bytes == 0 {
            self.out.put("\n")?;
        }
        self.out.writer.flush().map_err(crate::io)
    }
    fn keys(&mut self) -> Result<()> {
        for k in std::mem::take(&mut self.keys)
            .into_iter()
            .chain(std::mem::take(&mut self.fks))
        {
            self.out.statement(&k)?;
        }
        Ok(())
    }
    fn create_table(&mut self, t: &Json) -> Result<()> {
        self.out.budget.check()?;
        let pg = self.pg;
        let ns = text(t, "schema_name")?;
        self.name = qualified(ns, text(t, "table_name")?, pg)?;
        let name = &self.name;
        if pg && ns != "public" && self.schemas.insert(ns.to_owned()) {
            self.out
                .statement(&format!("CREATE SCHEMA {};", ident(ns, pg)?))?;
        }
        let flags = t.get("flags")?;
        let strict = !pg && flags.get("strict")?.as_bool()?;
        let unlogged = pg && text(flags, "persistence")? == "unlogged";
        let mut defs = vec![];
        for c in t.get("columns")?.as_array()? {
            let mut d = ident(text(c, "name")?, pg)?;
            let ty = type_sql(c.get("native_type")?, pg, strict)?;
            if !ty.is_empty() {
                d.push(' ');
                d += &ty;
            }
            if !c.get("nullable")?.as_bool()? {
                d += " NOT NULL";
            }
            defs.push(d);
        }
        for k in t.get("constraints")?.as_array()? {
            let s = key_sql(k, pg, ns)?;
            if pg {
                let statement = format!("ALTER TABLE ONLY {name} ADD {s};");
                if text(k, "kind")? == "foreign_key" {
                    self.fks.push(statement);
                } else {
                    self.keys.push(statement);
                }
            } else {
                defs.push(s);
            }
        }
        let mut create = format!(
            "CREATE {}TABLE {name} ({})",
            if unlogged { "UNLOGGED " } else { "" },
            defs.join(", ")
        );
        if strict {
            create += " STRICT";
        }
        if !pg && flags.get("without_rowid")?.as_bool()? {
            create += if strict {
                ", WITHOUT ROWID"
            } else {
                " WITHOUT ROWID"
            };
        }
        create.push(';');
        self.out.statement(&create)
    }
}
impl<W: std::io::Write> super::Sink for SqlSink<'_, '_, W> {
    fn table_order(&self) -> Option<&[usize]> {
        self.sqlite_order.as_deref()
    }
    fn begin(&mut self, t: &Json) -> Result<()> {
        self.rows = 0;
        if self.pg {
            self.create_table(t)
        } else {
            self.out.budget.check()?;
            self.name = qualified(text(t, "schema_name")?, text(t, "table_name")?, false)?;
            Ok(())
        }
    }
    fn row(&mut self, t: &Json, mut row: Json) -> Result<()> {
        self.row_mut(t, &mut row)
    }
    fn row_mut(&mut self, t: &Json, row: &mut Json) -> Result<()> {
        let pg = self.pg;
        let budget = self.out.budget;
        budget.check()?;
        let name = &self.name;
        let columns = t.get("columns")?.as_array()?;
        if pg && self.rows == 0 {
            let names = columns
                .iter()
                .map(|c| ident(text(c, "name")?, pg))
                .collect::<Result<Vec<_>>>()?;
            self.out
                .statement(&format!("COPY {name} ({}) FROM stdin;", names.join(", ")))?;
        }
        let i = self.rows;
        self.rows += 1;
        self.total += 1;
        if self.total > budget.limits.rows {
            return Err(super::exceeded(
                budget,
                "rows",
                budget.limits.rows,
                false,
                false,
                "convert the dump in parts",
            ));
        }
        let profile = if pg { PG } else { crate::SQLITE };
        let values = row.as_array()?;
        if values.len() != columns.len() {
            return Err(bad(format!("{name} row {i}: column count differs")));
        }
        let line = &mut self.line;
        line.clear();
        if !pg {
            line.push_str("INSERT INTO ");
            line.push_str(name);
            line.push_str(" VALUES (");
        }
        for (index, (col, v)) in columns.iter().zip(values).enumerate() {
            if index != 0 {
                line.push_str(if pg { "\t" } else { ", " });
            }
            let mut spell = || {
                super::value::cell(v, col, profile, budget)?;
                literal::write(line, v, pg, col.get("native_type")?)
            };
            spell().map_err(|e| {
                super::budget::locate(
                    e,
                    &format!(
                        "{name} row {i} column {}",
                        col.get("name").and_then(Json::as_str).unwrap_or("?")
                    ),
                )
            })?;
        }
        if !pg {
            line.push_str(");");
        }
        self.out.statement(line)
    }
    fn end(&mut self, _: &Json) -> Result<()> {
        if self.pg && self.rows != 0 {
            self.out.statement("\\.")?;
        }
        Ok(())
    }
}
/// Write a dump of rows held in memory, each table's rows in the order of their canonical
/// encoding.
///
/// # Errors
/// Refuses a mismatched native profile, an inconsistent row or an unrepresentable literal/name.
pub fn write(engine: Engine, snapshot: &Snapshot, budget: &Budget<'_>) -> Result<String> {
    let schema = Schema::admit(snapshot.schema.value.clone(), budget, false)?;
    if schema.tables()?.len() != snapshot.rows.len() {
        return Err(bad("row inventory differs from schema"));
    }
    let mut sink = SqlSink::new(engine, &schema, budget)?;
    super::stream::feed(
        &schema,
        &snapshot.rows,
        super::Order::Names,
        budget,
        &mut sink,
    )?;
    sink.finish()
}
