// SPDX-License-Identifier: Apache-2.0
//! The typed form and plain table arrays, written and read one row at a time. The mapping
//! declares the native schema; a SQLite value whose storage class differs from its column's
//! is written as a one-member object naming its class, so the mapping does not grow with rows.
use super::plain_json::{Output, members};
use super::{
    Budget, Engine, Json as J, PG, Result, Sink, Snapshot, Tokens, bad, ddl, lex, scalar, value,
    writer,
};
use crate::{json::parse, limit, schema::Schema, table_id};
use serde::{Deserialize, Serialize};
use serde_json::{Value, value::RawValue};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    /// The engine whose dump the mapping describes, `postgresql` or `sqlite`. Read by the
    /// other engine, the two default namespaces (`public`, `main`) are exchanged; read by
    /// its own engine, or without an engine, every namespace stays as written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<String>,
    pub tables: Vec<Table>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Table {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows_key: Option<String>,
    #[serde(default)]
    pub strict: bool,
    #[serde(default)]
    pub without_rowid: bool,
    #[serde(default)]
    pub unlogged: bool,
    pub columns: Vec<Column>,
    #[serde(default)]
    pub keys: Vec<Value>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Column {
    pub name: String,
    #[serde(rename = "type")]
    pub native: String,
    pub nullable: bool,
    /// SQLite only: the storage class of the column's untagged values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage: Option<String>,
}
const SAFE: u64 = (1 << 53) - 1;
const CLASSES: [&str; 4] = ["int", "float", "text", "bytes"];
fn tag(v: &J) -> Result<&str> {
    v.get("t")?.as_str()
}
fn field<'a>(v: &'a J, name: &str) -> Result<&'a str> {
    v.get(name)?.as_str()
}
/// The format identifier of the typed JSON form. It is not the capture package
/// (`regen.db.snapshot/1`): nothing was observed of the source but its dump text.
pub const FORMAT: &str = "regen.db.typed-dump/1";
/// What the typed form rests on: dump text read by this reader, without an observation of
/// the source database or its consistency.
fn basis(profile: &str) -> J {
    J::object([
        ("source", J::string("dump_text")),
        (
            "format",
            J::string(if profile == PG {
                "sql-pg"
            } else {
                "sql-sqlite"
            }),
        ),
        ("reader", J::string("regen")),
        ("consistency", J::string("not_observed")),
    ])
}
fn bare(mut line: Vec<u8>) -> Vec<u8> {
    if line.last() == Some(&b'\n') {
        line.pop();
    }
    line
}
/// Writes the typed form as a [`Sink`] fed in table-id order: its bytes are the canonical
/// JSON of `{basis, format, rows, schema}`.
#[derive(Debug)]
pub struct TypedSink<'b, 'c> {
    out: Output,
    budget: &'b Budget<'c>,
    schema: Vec<u8>,
    tables: u64,
    rows: u64,
}
impl<'b, 'c> TypedSink<'b, 'c> {
    /// # Errors
    /// Refuses a schema above its limit or output above the budget.
    pub fn new(schema: &Schema, budget: &'b Budget<'c>) -> Result<Self> {
        super::budget::schema_size(budget, schema)?;
        let mut out = Output::new(
            true,
            budget.limits.output_bytes,
            super::budget::exceeded_output(budget, "the typed JSON"),
        );
        out.raw(b"{\"basis\":")?;
        out.raw(&bare(
            basis(schema.profile()?).canonical(budget.limits.control_bytes)?,
        ))?;
        out.raw(b",\"format\":")?;
        out.json(&FORMAT)?;
        out.raw(b",\"rows\":{")?;
        Ok(Self {
            out,
            budget,
            schema: bare(schema.canonical(budget)?),
            tables: 0,
            rows: 0,
        })
    }
    /// # Errors
    /// Refuses output above the budget.
    pub fn finish(mut self) -> Result<Vec<u8>> {
        self.out.raw(b"},\"schema\":")?;
        let schema = std::mem::take(&mut self.schema);
        self.out.raw(&schema)?;
        self.out.raw(b"}\n")?;
        self.out.bytes.ok_or_else(limit)
    }
}
impl Sink for TypedSink<'_, '_> {
    fn begin(&mut self, table: &J) -> Result<()> {
        if self.tables != 0 {
            self.out.put(b',')?;
        }
        self.tables += 1;
        self.rows = 0;
        self.out.json(&field(table, "id")?)?;
        self.out.raw(b":[")
    }
    fn row(&mut self, table: &J, mut row: J) -> Result<()> {
        self.row_mut(table, &mut row)
    }
    fn row_mut(&mut self, table: &J, row: &mut J) -> Result<()> {
        // The typed form writes a JSONB value as a tree of objects, two JSON levels a level;
        // the JSON reader reads at most 64, so the typed form holds a value nested 28 deep.
        for (cell, column) in row
            .as_array()?
            .iter()
            .zip(table.get("columns")?.as_array()?)
        {
            if tag(cell)? == "jsonb" && value::jsonb_depth(cell.get("v")?)? > TYPED_JSONB_NESTING {
                return Err(regen_core::Error::new(
                    regen_core::contracts::Disposition::LimitExceeded,
                    "limit_exceeded",
                    format!(
                        "SQL dump conversion: table {} column {}: nesting of one JSONB value in the typed form above {TYPED_JSONB_NESTING}, the most ReGen's JSON reader reads back; convert this table to plain rows, where the value is JSON text, or between dumps",
                        field(table, "table_name")?,
                        field(column, "name")?
                    ),
                ));
            }
        }
        if self.rows != 0 {
            self.out.put(b',')?;
        }
        self.rows += 1;
        self.out.raw(&bare(super::budget::key(self.budget, row)?))
    }
    fn end(&mut self, _: &J) -> Result<()> {
        self.out.put(b']')
    }
}
/// The deepest JSONB value the typed form holds: the JSON reader admits 64 levels.
pub const TYPED_JSONB_NESTING: u64 = 28;
/// Write the typed form of rows held in memory.
///
/// # Errors
/// Refuses a row or output above the budget.
pub fn typed(snapshot: &Snapshot, b: &Budget<'_>) -> Result<Vec<u8>> {
    let mut sink = TypedSink::new(&snapshot.schema, b)?;
    super::stream::feed(
        &snapshot.schema,
        &snapshot.rows,
        super::Order::Ids,
        b,
        &mut sink,
    )?;
    sink.finish()
}
/// Visit each element of a JSON array without collecting them.
fn each<'de>(
    raw: &'de RawValue,
    what: &str,
    mut f: impl FnMut(usize, &'de RawValue) -> Result<()>,
) -> Result<()> {
    use serde::de::{Deserializer as _, Error as _, SeqAccess, Visitor};
    struct Each<'f, 'de> {
        f: &'f mut dyn FnMut(usize, &'de RawValue) -> Result<()>,
        failed: &'f mut Option<regen_core::Error>,
    }
    impl<'de> Visitor<'de> for Each<'_, 'de> {
        type Value = ();
        fn expecting(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            out.write_str("an array")
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> std::result::Result<(), A::Error> {
            let mut i = 0;
            while let Some(v) = seq.next_element::<&'de RawValue>()? {
                if let Err(e) = (self.f)(i, v) {
                    *self.failed = Some(e);
                    return Err(A::Error::custom("refused"));
                }
                i += 1;
            }
            Ok(())
        }
    }
    let mut failed = None;
    let mut de = serde_json::Deserializer::from_str(raw.get());
    let result = de.deserialize_seq(Each {
        f: &mut f,
        failed: &mut failed,
    });
    if let Some(e) = failed {
        return Err(e);
    }
    result
        .and_then(|()| de.end())
        .map_err(|e| bad(format!("expected an array for {what}: {e}")))
}
/// Read the typed form one row at a time: the schema, then each row against its table,
/// handed to `push` with its table.
///
/// # Errors
/// Refuses another format or basis, an invalid schema, row or cell, and exceeded limits.
pub fn typed_rows(
    bytes: &[u8],
    b: &Budget<'_>,
    push: &mut dyn FnMut(&J, J) -> Result<()>,
) -> Result<Schema> {
    if bytes.len() as u64 > b.limits.input_resource_bytes {
        return Err(super::budget::exceeded_input(b));
    }
    let mut root = members(bytes, 5)?;
    let hint = || {
        bad(format!(
            "expected {FORMAT} with basis, format, rows and schema; for plain rows select --conversion json-rows-to-sql with --mapping tables.toml"
        ))
    };
    if root.len() != 4 {
        return Err(hint());
    }
    let mut member = |name: &str| root.remove(name).ok_or_else(hint);
    let format: String = serde_json::from_str(member("format")?.get()).map_err(|_shape| hint())?;
    if format != FORMAT {
        return Err(bad(format!(
            "expected {FORMAT}, found {format:?}; a capture package is not a dump's typed form"
        )));
    }
    let basis_raw = member("basis")?;
    let schema_raw = member("schema")?;
    if schema_raw.get().len() as u64 > b.limits.schema_bytes {
        return Err(super::exceeded(
            b,
            "schema bytes",
            b.limits.schema_bytes,
            true,
            false,
            "convert the dump in parts with fewer tables or columns",
        ));
    }
    let value = parse(schema_raw.get().as_bytes(), b, false)?;
    for t in value.get("tables")?.as_array()? {
        super::budget::keys(b, t)?;
    }
    let schema = Schema::admit(value, b, false)?;
    let profile = schema.profile()?.to_owned();
    if parse(basis_raw.get().as_bytes(), b, false)? != basis(&profile) {
        return Err(bad(
            "the typed form's basis is dump text read by regen, consistency not observed",
        ));
    }
    let tables: BTreeMap<&str, &J> = schema
        .tables()?
        .iter()
        .map(|t| Ok((field(t, "id")?, t)))
        .collect::<Result<_>>()?;
    let rows = members(member("rows")?.get().as_bytes(), b.limits.tables + 1)?;
    for (id, array) in &rows {
        let table = tables
            .get(id.as_str())
            .ok_or_else(|| bad(format!("rows for table id {id} not in the schema")))?;
        let name = field(table, "table_name")?;
        let columns = table.get("columns")?.as_array()?;
        each(array, name, |i, raw| {
            b.check()?;
            let cells = typed_cells(raw, name, i, columns, b)?;
            let row = J::Array(cells);
            for (v, c) in row.as_array()?.iter().zip(columns) {
                super::budget::decoded_cell(b, v)
                    .and_then(|()| value::cell(v, c, &profile, b))
                    .map_err(|e| {
                        super::budget::locate(
                            e,
                            &format!(
                                "table {name} row {i} column {}",
                                field(c, "name").unwrap_or("?")
                            ),
                        )
                    })?;
            }
            push(table, row)
        })?;
    }
    if rows.len() != tables.len() {
        return Err(bad("every table of the schema needs its rows array"));
    }
    Ok(schema)
}
/// The cells of one typed row, read one at a time, each charged to the row's decoded content
/// as every other route charges it, before the next is read.
fn typed_cells(
    raw: &RawValue,
    name: &str,
    i: usize,
    columns: &[J],
    b: &Budget<'_>,
) -> Result<Vec<J>> {
    let texts: Vec<&RawValue> =
        serde_json::from_str(raw.get()).map_err(|e| bad(format!("table {name} row {i}: {e}")))?;
    if texts.len() != columns.len() {
        return Err(bad(format!("table {name} row {i}: column count differs")));
    }
    let mut work = super::budget::Work::row(b);
    let mut cells = Vec::new();
    cells
        .try_reserve_exact(texts.len())
        .map_err(|_reserve| limit())?;
    for (text, c) in texts.iter().zip(columns) {
        let v = crate::json::parse_cell(text.get().as_bytes(), b, false)?;
        work.cell(&v)
            .and_then(|()| {
                if tag(&v)? == "jsonb" {
                    work.charge(super::jsonb::charge_of(v.get("v")?)?)
                } else {
                    Ok(())
                }
            })
            .map_err(|e| {
                super::budget::locate(
                    e,
                    &format!(
                        "table {name} row {i} column {}",
                        field(c, "name").unwrap_or("?")
                    ),
                )
            })?;
        cells.push(v);
    }
    Ok(cells)
}
/// Read the typed form into memory.
///
/// # Errors
/// As [`typed_rows`].
pub fn from_typed(bytes: &[u8], b: &Budget<'_>) -> Result<Snapshot> {
    let mut rows: BTreeMap<String, Vec<J>> = BTreeMap::new();
    let schema = typed_rows(bytes, b, &mut |t, row| {
        rows.entry(field(t, "id")?.to_owned())
            .or_default()
            .push(row);
        Ok(())
    })?;
    for t in schema.tables()? {
        rows.entry(field(t, "id")?.to_owned()).or_default();
    }
    Ok(Snapshot { schema, rows })
}
fn storage(native: &str) -> Option<&'static str> {
    if native.eq_ignore_ascii_case("INT") || native.eq_ignore_ascii_case("INTEGER") {
        Some("int")
    } else if native.eq_ignore_ascii_case("TEXT") {
        Some("text")
    } else if native.eq_ignore_ascii_case("REAL") {
        Some("float")
    } else if native.eq_ignore_ascii_case("BLOB") {
        Some("bytes")
    } else {
        None
    }
}
fn plain_value(v: &J, out: &mut Option<Output>) -> Result<&'static str> {
    macro_rules! emit {
        ($value:expr,$rule:expr) => {{
            if let Some(out) = out {
                out.json(&$value)?;
            }
            $rule
        }};
    }
    Ok(match tag(v)? {
        "null" => emit!(Value::Null, "null"),
        "bool" => emit!(v.get("v")?.as_bool()?, "boolean"),
        "int" => {
            let n = field(v, "v")?
                .parse::<i64>()
                .map_err(|e| bad(format!("invalid integer: {e}")))?;
            if n.unsigned_abs() <= SAFE {
                emit!(n, "integer")
            } else {
                emit!(field(v, "v")?, "large-integer-string")
            }
        }
        "decimal" => emit!(scalar::plain(v)?, "decimal-string"),
        scalar::NONFINITE => emit!(scalar::plain(v)?, "nonfinite-string"),
        "float" => {
            let spelling = scalar::plain(v)?;
            if matches!(spelling.as_str(), "NaN" | "Infinity" | "-Infinity") {
                emit!(spelling, "nonfinite-string")
            } else {
                emit!(
                    spelling
                        .parse::<serde_json::Number>()
                        .map_err(|e| bad(e.to_string()))?,
                    "float-number"
                )
            }
        }
        "date" | "timestamp" | "instant" => emit!(scalar::plain(v)?, "datetime-text"),
        "bytes" => emit!(field(v, "v")?, "binary-base64"),
        "jsonb" => emit!(scalar::plain(v)?, "json-text"),
        "json" => emit!(field(v, "v")?, "json-text"),
        "text" | "uuid" => emit!(field(v, "v")?, "text"),
        _ => return Err(bad("unknown cell type")),
    })
}
pub type Counts = BTreeMap<&'static str, u64>;
/// Writes plain rows as a [`Sink`] fed in name order, and the mapping that reads them back.
/// Without output it builds only the mapping.
#[derive(Debug)]
pub struct PlainSink<'b, 'c> {
    out: Option<Output>,
    budget: &'b Budget<'c>,
    pg: bool,
    unique: bool,
    mapping: Mapping,
    counts: Counts,
    current: Option<Table>,
    rows: u64,
}
impl<'b, 'c> PlainSink<'b, 'c> {
    /// # Errors
    /// Refuses an invalid schema.
    pub fn new(schema: &Schema, rows: bool, budget: &'b Budget<'c>) -> Result<Self> {
        let mut names = BTreeSet::new();
        let mut unique = true;
        for t in schema.tables()? {
            unique &= names.insert(field(t, "table_name")?);
        }
        let mut out = rows.then(|| {
            Output::new(
                true,
                budget.limits.output_bytes,
                super::budget::exceeded_output(budget, "the plain rows"),
            )
        });
        if let Some(out) = &mut out {
            out.put(b'{')?;
        }
        Ok(Self {
            out,
            budget,
            pg: schema.profile()? == PG,
            unique,
            mapping: Mapping {
                engine: Some(engine_name(schema.profile()? == PG).into()),
                tables: vec![],
            },
            counts: Counts::new(),
            current: None,
            rows: 0,
        })
    }
    /// The plain rows (empty without output), their mapping and the count of values per kind.
    ///
    /// # Errors
    /// Refuses output above the budget.
    pub fn finish(mut self) -> Result<(Vec<u8>, Mapping, Counts)> {
        if let Some(out) = &mut self.out {
            out.put(b'}')?;
        }
        Ok((
            self.out.and_then(|out| out.bytes).unwrap_or_default(),
            self.mapping,
            self.counts,
        ))
    }
}
impl Sink for PlainSink<'_, '_> {
    fn begin(&mut self, t: &J) -> Result<()> {
        let table = mapping_table(t, self.pg, self.unique, self.budget)?;
        if let Some(out) = &mut self.out {
            if !self.mapping.tables.is_empty() {
                out.put(b',')?;
            }
            out.json(&table.rows_key.as_deref().unwrap_or(&table.name))?;
            out.raw(b":[")?;
        }
        self.current = Some(table);
        self.rows = 0;
        Ok(())
    }
    fn row(&mut self, table: &J, mut row: J) -> Result<()> {
        self.row_mut(table, &mut row)
    }
    fn row_mut(&mut self, _: &J, row: &mut J) -> Result<()> {
        self.budget.check()?;
        let table = self.current.as_mut().ok_or_else(limit)?;
        if let Some(out) = &mut self.out {
            if self.rows != 0 {
                out.put(b',')?;
            }
            out.put(b'{')?;
        }
        self.rows += 1;
        for (index, (v, c)) in row.as_array()?.iter().zip(&mut table.columns).enumerate() {
            if let Some(out) = &mut self.out {
                if index != 0 {
                    out.put(b',')?;
                }
                out.json(&c.name)?;
                out.put(b':')?;
            }
            // A SQLite value of another class than its column's is tagged with its class.
            let mut tagged = false;
            if !self.pg && tag(v)? != "null" {
                let actual = tag(v)?;
                if storage(&c.native).is_none() && c.storage.is_none() {
                    c.storage = Some(actual.into());
                }
                tagged = c.storage.as_deref().or_else(|| storage(&c.native)) != Some(actual);
                if tagged && let Some(out) = &mut self.out {
                    out.put(b'{')?;
                    out.json(&actual)?;
                    out.put(b':')?;
                }
            }
            *self
                .counts
                .entry(plain_value(v, &mut self.out)?)
                .or_default() += 1;
            if tagged && let Some(out) = &mut self.out {
                out.put(b'}')?;
            }
        }
        if let Some(out) = &mut self.out {
            out.put(b'}')?;
        }
        Ok(())
    }
    fn end(&mut self, _: &J) -> Result<()> {
        if let Some(out) = &mut self.out {
            out.put(b']')?;
        }
        self.mapping
            .tables
            .push(self.current.take().ok_or_else(limit)?);
        Ok(())
    }
}
/// Write plain rows held in memory, or only their mapping.
///
/// # Errors
/// Refuses a malformed native cell or output outside the budget.
pub fn plain(
    snapshot: &Snapshot,
    emit_rows: bool,
    b: &Budget<'_>,
) -> Result<(Vec<u8>, Mapping, Counts)> {
    let mut sink = PlainSink::new(&snapshot.schema, emit_rows, b)?;
    super::stream::feed(
        &snapshot.schema,
        &snapshot.rows,
        super::Order::Names,
        b,
        &mut sink,
    )?;
    sink.finish()
}
fn mapping_table(t: &J, pg: bool, unique: bool, b: &Budget<'_>) -> Result<Table> {
    let flags = t.get("flags")?;
    let strict = !pg && flags.get("strict")?.as_bool()?;
    let keys = t
        .get("constraints")?
        .as_array()?
        .iter()
        .map(|k| {
            serde_json::from_slice(&k.canonical(b.limits.schema_bytes)?)
                .map_err(|e| bad(e.to_string()))
        })
        .collect::<Result<_>>()?;
    let columns = t
        .get("columns")?
        .as_array()?
        .iter()
        .map(|c| {
            let ty = c.get("native_type")?;
            Ok(Column {
                name: field(c, "name")?.into(),
                native: if pg {
                    writer::type_sql(ty, true, false)?
                } else {
                    field(ty, "declared_type")?.into()
                },
                nullable: c.get("nullable")?.as_bool()?,
                storage: None,
            })
        })
        .collect::<Result<_>>()?;
    Ok(Table {
        name: field(t, "table_name")?.into(),
        schema: Some(field(t, "schema_name")?.into()),
        rows_key: if unique {
            None
        } else {
            Some(field(t, "id")?.into())
        },
        strict,
        without_rowid: !pg && flags.get("without_rowid")?.as_bool()?,
        unlogged: pg && field(flags, "persistence")? == "unlogged",
        columns,
        keys,
    })
}
fn native(c: &Column, pg: bool, strict: bool, b: &Budget<'_>) -> Result<J> {
    super::budget::identifier(b, &c.native)?;
    if pg {
        let mut s = c.native.trim();
        let mut tokens = vec![];
        while !s.is_empty() {
            let t = lex::token(s, true)?;
            tokens.push(t);
            s = s.get(t.len()..).ok_or_else(limit)?.trim_start();
        }
        let mut t = Tokens(&tokens);
        let ty = ddl::pg_type(&mut t)?;
        t.end()?;
        Ok(ty)
    } else {
        Ok(J::object([
            ("engine", J::string("sqlite")),
            ("affinity", J::string(ddl::affinity(&c.native, strict))),
            ("declared_type", J::string(&c.native)),
            (
                "strict_type",
                if strict {
                    J::string(c.native.to_ascii_uppercase())
                } else {
                    J::Null
                },
            ),
        ]))
    }
}
fn decode(
    v: Option<&RawValue>,
    ty: &J,
    c: &Column,
    pg: bool,
    work: &mut super::budget::Work,
) -> Result<J> {
    let mut raw = v.map_or("null", RawValue::get);
    if raw == "null" {
        return Ok(scalar::null());
    }
    let tagged;
    let name = if raw.starts_with('{') {
        // A SQLite value of another class than its column's names its class.
        tagged = members(raw.as_bytes(), 2)?;
        let (class, inner) = tagged
            .first_key_value()
            .filter(|_| tagged.len() == 1)
            .ok_or_else(|| bad("a tagged SQLite value has one member naming its class"))?;
        let class = CLASSES
            .iter()
            .find(|k| *k == class)
            .ok_or_else(|| bad("a SQLite storage class is int, float, text or bytes"))?;
        raw = inner.get();
        if raw == "null" {
            return Err(bad("a tagged SQLite value is not null"));
        }
        if pg {
            // PostgreSQL takes a tagged value where its class is the column type's own.
            let column = field(ty, "name")?;
            let fits = match *class {
                "int" => matches!(column, "int2" | "int4" | "int8"),
                "float" => matches!(column, "float4" | "float8"),
                "bytes" => column == "bytea",
                _ => !matches!(
                    column,
                    "int2" | "int4" | "int8" | "float4" | "float8" | "bytea" | "bool"
                ),
            };
            if !fits {
                return Err(bad(format!(
                    "the SQLite {class} value {{\"{class}\": ...}} is not a PostgreSQL {column} value; replace the object in the plain rows by a value of type {column}, or give the column a type that takes {class} values in the mapping"
                )));
            }
            column
        } else {
            class
        }
    } else if pg {
        field(ty, "name")?
    } else {
        c.storage
            .as_deref()
            .or_else(|| storage(&c.native))
            .ok_or_else(|| bad("declare the SQLite storage class in the mapping"))?
    };
    let string =
        || serde_json::from_str::<String>(raw).map_err(|e| bad(format!("expected string: {e}")));
    Ok(match name {
        "int" | "int2" | "int4" | "int8" => {
            let n = if raw.starts_with('"') {
                let s = string()?;
                s.parse::<i64>()
                    .ok()
                    .filter(|n| n.unsigned_abs() > SAFE && n.to_string() == s)
                    .ok_or_else(|| {
                        bad("expected a canonical integer string outside JSON's safe range")
                    })?
            } else {
                raw.parse::<i64>()
                    .ok()
                    .filter(|n| n.unsigned_abs() <= SAFE)
                    .ok_or_else(|| bad("expected safe integer or large integer string"))?
            };
            scalar::tag("int", J::string(n.to_string()))
        }
        "bool" => scalar::tag(
            "bool",
            J::Bool(
                serde_json::from_str::<bool>(raw)
                    .map_err(|e| bad(format!("expected boolean: {e}")))?,
            ),
        ),
        "bytes" | "bytea" => scalar::tag("bytes", J::string(string()?)),
        "float" | "float4" | "float8" => {
            let spelling = if raw.starts_with('"') {
                let s = string()?;
                if !matches!(s.as_str(), "Infinity" | "-Infinity" | "NaN") {
                    return Err(bad("expected a JSON number or named nonfinite float"));
                }
                std::borrow::Cow::Owned(s)
            } else {
                std::borrow::Cow::Borrowed(raw)
            };
            let value = scalar::float(&spelling, name == "float4")?;
            if !raw.starts_with('"')
                && matches!(scalar::plain(&value)?.as_str(), "Infinity" | "-Infinity")
            {
                return Err(bad("float out of range"));
            }
            value
        }
        "text" => scalar::tag("text", J::string(string()?)),
        _ if pg => scalar::pg_cell(&string()?, ty, work)?,
        _ => return Err(bad("unknown SQLite storage class")),
    })
}
fn mapping_flags(t: &Table, pg: bool) -> J {
    if pg {
        J::object([
            ("engine", J::string("postgresql")),
            ("relation_kind", J::string("ordinary")),
            (
                "persistence",
                J::string(if t.unlogged { "unlogged" } else { "permanent" }),
            ),
        ])
    } else {
        J::object([
            ("engine", J::string("sqlite")),
            ("strict", J::Bool(t.strict)),
            ("without_rowid", J::Bool(t.without_rowid)),
            ("rowid_behavior", J::string("outside_reconstruction_scope")),
        ])
    }
}
const fn engine_name(pg: bool) -> &'static str {
    if pg { "postgresql" } else { "sqlite" }
}
/// Whether a mapping describes the other engine's dump: only then are the two default
/// namespaces exchanged.
fn mapping_crosses(mapping: &Mapping, pg: bool) -> Result<bool> {
    match mapping.engine.as_deref() {
        None => Ok(false),
        Some(e) if e == engine_name(pg) => Ok(false),
        Some(e) if e == engine_name(!pg) => Ok(true),
        Some(_) => Err(bad("a mapping's engine is postgresql or sqlite")),
    }
}
/// The target engine's namespace for a mapping table: as written, except that a mapping of
/// the other engine's dump has its default namespace become the target's.
fn mapping_namespace<'t>(
    t: &'t Table,
    pg: bool,
    crosses: bool,
    note: &mut dyn FnMut(&str),
) -> &'t str {
    match t.schema.as_deref() {
        None => {
            if pg {
                "public"
            } else {
                "main"
            }
        }
        Some("main") if pg && crosses => {
            note("schema main (SQLite's) becomes public");
            "public"
        }
        Some("public") if !pg && crosses => {
            note("schema public (PostgreSQL's) becomes main");
            "main"
        }
        Some(ns) => ns,
    }
}
/// A table of the mapping as the target engine reads it. Fields that belong to the other
/// engine are not refused: they are ignored, and each is named in `ignored`.
fn mapping_schema(
    t: &Table,
    engine: Engine,
    crosses: bool,
    b: &Budget<'_>,
    ignored: &mut Vec<String>,
) -> Result<J> {
    let profile = engine.profile();
    let pg = profile == PG;
    let name = &t.name;
    let mut note = |what: &str| ignored.push(format!("table {name}: {what}"));
    if pg && t.strict {
        note("strict (SQLite only)");
    }
    if pg && t.without_rowid {
        note("without_rowid (SQLite only)");
    }
    if !pg && t.unlogged {
        note("unlogged (PostgreSQL only)");
    }
    if t.columns.len() as u64 > b.limits.columns {
        return Err(super::exceeded(
            b,
            &format!("columns of table {name}"),
            b.limits.columns,
            false,
            false,
            "split the table",
        ));
    }
    let ns = mapping_namespace(t, pg, crosses, &mut note);
    super::budget::identifier(b, ns)?;
    super::budget::identifier(b, name)?;
    let strict = !pg && t.strict;
    let columns = t
        .columns
        .iter()
        .enumerate()
        .map(|(i, c)| {
            super::budget::identifier(b, &c.name)?;
            if pg && c.storage.is_some() {
                note(&format!("column {} storage (SQLite only)", c.name));
            }
            let ty = native(c, pg, strict, b)?;
            crate::schema::native_type(&ty, profile, b)?;
            Ok(J::object([
                ("name", J::string(&c.name)),
                ("nullable", J::Bool(c.nullable)),
                (
                    "ordinal",
                    J::Integer(i64::try_from(i).map_err(|_overflow| limit())?),
                ),
                ("native_type", ty),
            ]))
        })
        .collect::<Result<_>>()?;
    let flags = mapping_flags(t, pg);
    let keys = t
        .keys
        .iter()
        .map(|key| {
            let mut key = parse(
                &serde_json::to_vec(key).map_err(|e| bad(e.to_string()))?,
                b,
                false,
            )?;
            // A foreign key to the same namespace follows that namespace's renaming.
            if let J::Object(m) = &mut key
                && let Some(J::String(rs)) = m.get_mut("referenced_schema")
                && crosses
                && (rs == "main" && pg || rs == "public" && !pg)
            {
                ns.clone_into(rs);
            }
            Ok(key)
        })
        .collect::<Result<_>>()?;
    let table = J::object([
        ("id", J::string(table_id(ns, name)?)),
        ("table_name", J::string(name)),
        ("schema_name", J::string(ns)),
        ("columns", J::Array(columns)),
        ("constraints", J::Array(keys)),
        ("flags", flags),
    ]);
    super::budget::keys(b, &table)?;
    Ok(table)
}
/// What reading plain rows produced besides the rows.
#[derive(Debug)]
pub struct PlainRead {
    pub schema: Schema,
    pub counts: Counts,
    /// Mapping fields of the other engine, ignored by name.
    pub ignored: Vec<String>,
}
/// Read plain rows one at a time by their mapping, handing each to `push` with its table.
///
/// # Errors
/// Refuses unlisted members, missing required values, incompatible types and limits.
pub fn plain_rows(
    bytes: &[u8],
    mapping: &Mapping,
    engine: Engine,
    b: &Budget<'_>,
    push: &mut dyn FnMut(&J, J) -> Result<()>,
) -> Result<PlainRead> {
    if bytes.len() as u64 > b.limits.input_resource_bytes {
        return Err(super::budget::exceeded_input(b));
    }
    let mut data = members(bytes, b.limits.tables)?;
    let profile = engine.profile();
    let pg = profile == PG;
    if mapping.tables.len() as u64 > b.limits.tables {
        return Err(super::exceeded(
            b,
            "tables",
            b.limits.tables,
            false,
            false,
            "convert the dump in parts with fewer tables",
        ));
    }
    let mut ignored = vec![];
    let crosses = mapping_crosses(mapping, pg)?;
    let built = mapping
        .tables
        .iter()
        .map(|t| mapping_schema(t, engine, crosses, b, &mut ignored))
        .collect::<Result<Vec<_>>>()?;
    let ids = built
        .iter()
        .map(|t| Ok(field(t, "id")?.to_owned()))
        .collect::<Result<Vec<_>>>()?;
    let schema = Schema::admit(
        J::object([
            ("format", J::string("regen.db.schema/1")),
            ("profile", J::string(profile)),
            ("tables", J::Array(built)),
        ]),
        b,
        false,
    )?;
    super::budget::schema_size(b, &schema)?;
    let admitted: BTreeMap<&str, &J> = schema
        .tables()?
        .iter()
        .map(|t| Ok((field(t, "id")?, t)))
        .collect::<Result<_>>()?;
    let mut counts = Counts::new();
    for (t, id) in mapping.tables.iter().zip(&ids) {
        let table = *admitted.get(id.as_str()).ok_or_else(limit)?;
        let columns = table.get("columns")?.as_array()?;
        let key = t.rows_key.as_deref().unwrap_or(&t.name);
        let array = data
            .remove(key)
            .ok_or_else(|| bad(format!("missing rows array for table {key}")))?;
        each(array, key, |i, r| {
            b.check()?;
            let mut obj = members(r.get().as_bytes(), b.limits.columns + 1)
                .map_err(|e| bad(format!("table {key} row {i}: {}", e.message)))?;
            let mut values = Vec::with_capacity(columns.len());
            let mut work = super::budget::Work::row(b);
            for (c, col) in t.columns.iter().zip(columns) {
                let value = obj.remove(&c.name);
                let v = (|| {
                    let v = decode(value, col.get("native_type")?, c, pg, &mut work)?;
                    work.cell(&v)?;
                    super::budget::decoded_cell(b, &v)?;
                    value::cell(&v, col, profile, b)?;
                    Ok(v)
                })()
                .map_err(|e: regen_core::Error| {
                    super::budget::locate(e, &format!("table {key} row {i} column {}", c.name))
                })?;
                *counts.entry(plain_value(&v, &mut None)?).or_default() += 1;
                values.push(v);
            }
            if let Some((unknown, _)) = obj.first_key_value() {
                return Err(bad(format!(
                    "table {key} row {i} column {unknown}: not in mapping"
                )));
            }
            push(table, J::Array(values))
        })?;
    }
    if let Some((k, _)) = data.first_key_value() {
        return Err(bad(format!("table {k} not in mapping")));
    }
    Ok(PlainRead {
        schema,
        counts,
        ignored,
    })
}
/// Read plain rows into memory.
///
/// # Errors
/// As [`plain_rows`].
pub fn from_plain(
    bytes: &[u8],
    mapping: &Mapping,
    engine: Engine,
    b: &Budget<'_>,
) -> Result<(Snapshot, Counts)> {
    let mut rows: BTreeMap<String, Vec<J>> = BTreeMap::new();
    let read = plain_rows(bytes, mapping, engine, b, &mut |t, row| {
        rows.entry(field(t, "id")?.to_owned())
            .or_default()
            .push(row);
        Ok(())
    })?;
    for t in read.schema.tables()? {
        rows.entry(field(t, "id")?.to_owned()).or_default();
    }
    Ok((
        Snapshot {
            schema: read.schema,
            rows,
        },
        read.counts,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dump::ReadOptions;
    #[test]
    fn plain_and_typed_preserve_storage() -> Result<()> {
        let b = Budget::new(crate::Limits::default(), &regen_core::NeverCancel)?;
        for (engine, sql) in [
            #[cfg(feature = "sql-pg")]
            (
                Engine::Postgres,
                "CREATE TABLE t(s bigint,b bytea,f double precision,d numeric(4,2),dt date,ts timestamp,j jsonb); INSERT INTO t VALUES (9007199254740991,'\\x00ff','-0.0','1.20','2000-01-02','2000-01-01 01:02:03','{\"x\":1}'); INSERT INTO t VALUES (-9007199254740992,NULL,'Infinity',NULL,NULL,NULL,NULL);",
            ),
            #[cfg(feature = "sql-sqlite")]
            (
                Engine::Sqlite,
                "CREATE TABLE t(v ANY) STRICT; INSERT INTO t VALUES ('9007199254740992'),(9007199254740992),(x'0102'),('AQI='),(1.25),(NULL);",
            ),
        ] {
            let snapshot =
                super::super::read(engine, sql.as_bytes(), ReadOptions::default(), &b)?.snapshot;
            let (bytes, mapping, counts) = plain(&snapshot, true, &b)?;
            let (restored, reverse) = from_plain(&bytes, &mapping, engine, &b)?;
            assert_eq!(counts, reverse);
            assert_eq!(snapshot.schema.value, restored.schema.value);
            assert_eq!(snapshot.rows, restored.rows);
            let typed = from_typed(&typed(&restored, &b)?, &b)?;
            assert_eq!(typed.rows, snapshot.rows);
        }
        Ok(())
    }
    #[cfg(all(feature = "sql-pg", feature = "sql-sqlite"))]
    #[test]
    fn decimals_are_positional_and_nonfinite_by_name() -> Result<()> {
        let b = Budget::new(crate::Limits::default(), &regen_core::NeverCancel)?;
        let sql = b"CREATE TABLE t(id int8, n numeric, s numeric(6,3)); INSERT INTO t VALUES (1,'3.140','-0.001'),(2,'NaN','0.000'),(3,'Infinity',NULL),(4,'-Infinity','12.500'),(5,'500',NULL);";
        let snapshot =
            super::super::read(Engine::Postgres, sql, ReadOptions::default(), &b)?.snapshot;
        let (bytes, mapping, counts) = plain(&snapshot, true, &b)?;
        assert_eq!(
            std::str::from_utf8(&bytes).map_err(|e| bad(e.to_string()))?,
            r#"{"t":[{"id":1,"n":"3.140","s":"-0.001"},{"id":2,"n":"NaN","s":"0.000"},{"id":3,"n":"Infinity","s":null},{"id":4,"n":"-Infinity","s":"12.500"},{"id":5,"n":"500","s":null}]}"#
        );
        assert_eq!(counts.get("nonfinite-string"), Some(&3));
        let (back, _) = from_plain(&bytes, &mapping, Engine::Postgres, &b)?;
        assert_eq!(back.rows, snapshot.rows);
        let (sqlite, _, _) = super::super::project::project(&snapshot, Engine::Sqlite, &b)?;
        let written = super::super::write(Engine::Sqlite, &sqlite, &b)?;
        for text in [
            "'3.140'",
            "'-0.001'",
            "'NaN'",
            "'Infinity'",
            "'-Infinity'",
            "'12.500'",
            "'500'",
        ] {
            assert!(written.contains(text), "{text}: {written}");
        }
        Ok(())
    }
}
