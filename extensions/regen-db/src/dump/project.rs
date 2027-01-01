// SPDX-License-Identifier: Apache-2.0
//! Project admitted dump data between the native profiles. Never infer a type from text.
use super::{Budget, Engine, Json, Result, Snapshot, bad, scalar};
use crate::{PG, SQLITE, limit, schema::Schema, table_id, unsupported};
use std::collections::{BTreeMap, BTreeSet};

/// Native source and destination types and the change to their domain. `id` is also
/// the key of the non-null value counts returned by [`project`].
#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Rule {
    pub id: &'static str,
    pub from: &'static str,
    pub to: &'static str,
    pub loss: &'static str,
}
macro_rules! rules {
    ($($id:literal: $from:literal => $to:literal, $loss:literal);+ $(;)?) => {
        &[$(Rule { id: $id, from: $from, to: $to, loss: $loss }),+]
    };
}
macro_rules! pg_to_sqlite_rules {
    ($integer:literal, $widen:literal, $int8:literal) => {
        rules! {
            "int2-to-int": "int2" => $integer, $widen;
            "int4-to-int": "int4" => $integer, $widen;
            "int8-to-int": "int8" => $integer, $int8;
            "text-to-text": "text" => "TEXT", "None in the common projection";
            "varchar-to-text": "varchar" => "TEXT", "Length constraint not carried";
            "bytea-to-blob": "bytea" => "BLOB", "None in the common projection";
            "numeric-to-text": "numeric" => "TEXT", "Decimal as positional text with its stored scale (3.140, -0.001); NaN, Infinity and -Infinity by name; numeric domain, precision and scale of the type and ordering not carried";
            "float4-to-real": "float4" => "REAL", "Single precision widens exactly to double; the float4 width is not carried; the infinities are written as SQLite's overflow literals; NaN (SQLite stores it as NULL) and negative zero (SQLite stores it as zero) refuse with table, row and column";
            "float8-to-real": "float8" => "REAL", "The same bits, written with Rust's shortest round-trip spelling and the infinities as SQLite's overflow literals; NaN (SQLite stores it as NULL) and negative zero (SQLite stores it as zero) refuse with table, row and column";
            "date-to-text": "date" => "TEXT", "Finite dates only (PostgreSQL's infinity refuses in the reader); ISO 8601 date as text, a year before 1 as a signed astronomical year; date domain not carried";
            "timestamp-to-text": "timestamp" => "TEXT", "Finite timestamps only; local date and time as ISO 8601 text with six fractional digits and no zone; timestamp domain and precision not carried";
            "instant-to-text": "timestamptz" => "TEXT", "Finite timestamps only; the UTC instant as ISO 8601 text ending in Z; the input's offset spelling, timestamp domain and precision not carried";
            "boolean-to-int": "bool" => "INT", "False and true become 0 and 1; boolean constraint not carried";
            "uuid-to-text": "uuid" => "TEXT", "UUID domain not carried";
            "json-to-text": "json" => "TEXT", "JSON text kept byte for byte; JSON domain not carried";
            "jsonb-to-text": "jsonb" => "TEXT", "JSONB written again as compact JSON text (keys sorted, numbers as coefficient and exponent); the input's presentation and the JSONB domain not carried";
        }
    };
}
pub const PG_TO_SQLITE: &[Rule] = pg_to_sqlite_rules!(
    "INTEGER",
    "Widens to 64 bits. A single-column primary key aliases the SQLite rowid",
    "A single-column primary key aliases the SQLite rowid"
);
pub const PG_TO_SQLITE_EXPLICIT_KEYS: &[Rule] =
    pg_to_sqlite_rules!("INT", "Widens to 64 bits", "None in the common projection");

/// How PostgreSQL integer columns behave as single-column primary keys in SQLite.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SqliteIntegerKeys {
    /// Declare integers as `INTEGER` so SQLite generates omitted keys.
    #[default]
    Rowid,
    /// Declare integers as `INT` so inserts must supply the key.
    Explicit,
}

impl SqliteIntegerKeys {
    /// The PostgreSQL type rules for this choice of SQLite integer declaration.
    #[must_use]
    pub const fn pg_to_sqlite_rules(self) -> &'static [Rule] {
        match self {
            Self::Rowid => PG_TO_SQLITE,
            Self::Explicit => PG_TO_SQLITE_EXPLICIT_KEYS,
        }
    }
}

/// Exact declared types first; every other declared type, and a column without one, by the
/// affinity SQLite itself gives it.
pub const SQLITE_TO_PG: &[Rule] = rules! {
    "int-to-int8": "INT" => "int8", "Single-column primary-key distinction from INTEGER (non-rowid explicit key) not carried in int8; a stored value that is not an integer refuses with table, row and column";
    "integer-to-int8": "INTEGER" => "int8", "Single-column primary-key SQLite rowid generation not carried in int8; a stored value that is not an integer refuses with table, row and column";
    "real-to-float8": "REAL" => "float8", "The same bits, infinities included; a stored value that is not a real refuses with table, row and column";
    "text-to-text": "TEXT" => "text", "None in the common projection; NUL refused; a stored value that is not text refuses with table, row and column";
    "blob-to-bytea": "BLOB" => "bytea", "None in the common projection; a stored value that is not a BLOB refuses with table, row and column";
    "date-text-to-text": "DATE or DATETIME holding only text" => "text", "Declared type not carried; the text is kept as written; no time zone, epoch or calendar meaning is inferred";
    "json-text-to-text": "JSON holding only text" => "text", "Declared type not carried; the JSON text is kept byte for byte; its JSON meaning is not checked";
    "integer-affinity-to-int8": "INTEGER affinity" => "int8", "Declared type name not carried; a stored value that is not an integer refuses with table, row and column";
    "text-affinity-to-text": "TEXT affinity" => "text", "Declared type name and length not carried; NUL refused; a stored value that is not text refuses with table, row and column";
    "real-affinity-to-float8": "REAL affinity" => "float8", "Declared type name not carried; the same bits, infinities included; a stored value that is not a real refuses with table, row and column";
    "numeric-affinity-to-numeric": "NUMERIC affinity" => "numeric", "Declared type name and any declared scale not carried; an integer becomes its exact decimal, a real the decimal of its shortest round-trip spelling (binary becomes decimal), an infinite real PostgreSQL's numeric infinity; a stored TEXT or BLOB value refuses with table, row and column";
    "blob-affinity-to-bytea": "BLOB affinity" => "bytea", "Untyped columns and STRICT ANY; declared type name not carried; a stored value that is not a BLOB refuses with table, row and column";
};

fn fields(value: &mut Json) -> Result<&mut BTreeMap<String, Json>> {
    match value {
        Json::Object(map) => Ok(map),
        _ => Err(bad("expected schema object")),
    }
}
fn items<'a>(map: &'a mut BTreeMap<String, Json>, key: &str) -> Result<&'a mut Vec<Json>> {
    match map.get_mut(key) {
        Some(Json::Array(items)) => Ok(items),
        _ => Err(bad(format!("expected {key} array"))),
    }
}
fn native(name: &str, pg: bool) -> Json {
    if pg && name == "numeric" {
        Json::object([
            ("engine", Json::string("postgresql")),
            ("namespace", Json::string("pg_catalog")),
            ("name", Json::string(name)),
            ("precision", Json::Null),
            ("scale", Json::Null),
        ])
    } else if pg {
        Json::object([
            ("engine", Json::string("postgresql")),
            ("namespace", Json::string("pg_catalog")),
            ("name", Json::string(name)),
        ])
    } else {
        Json::object([
            ("engine", Json::string("sqlite")),
            ("affinity", Json::string(super::ddl::affinity(name, true))),
            ("declared_type", Json::string(name)),
            ("strict_type", Json::string(name)),
        ])
    }
}
fn flags(pg: bool) -> Json {
    if pg {
        Json::object([
            ("engine", Json::string("postgresql")),
            ("relation_kind", Json::string("ordinary")),
            ("persistence", Json::string("permanent")),
        ])
    } else {
        Json::object([
            ("engine", Json::string("sqlite")),
            ("strict", Json::Bool(true)),
            ("without_rowid", Json::Bool(false)),
            (
                "rowid_behavior",
                Json::string("outside_reconstruction_scope"),
            ),
        ])
    }
}
/// PostgreSQL's date and time text as ISO 8601: a year before 1 as a signed astronomical
/// year, `T` between date and time, `Z` for UTC.
fn iso(pg: &str, zone: bool) -> Result<String> {
    let (text, bc) = pg.strip_suffix(" BC").map_or((pg, false), |s| (s, true));
    let (year, rest) = text
        .split_once('-')
        .ok_or_else(|| bad("expected ISO date"))?;
    let year = year.parse::<i64>().map_err(|e| bad(e.to_string()))?;
    let y = if bc { 1 - year } else { year };
    let year = if y < 0 {
        format!("-{:04}", y.unsigned_abs())
    } else if y > 9999 {
        format!("+{y}")
    } else {
        format!("{y:04}")
    };
    let rest = rest.replacen(' ', "T", 1);
    Ok(if zone {
        let time = rest
            .strip_suffix("+00")
            .ok_or_else(|| bad("expected UTC instant"))?;
        format!("{year}-{time}Z")
    } else {
        format!("{year}-{rest}")
    })
}
fn real(v: &Json, rule: &Rule) -> Result<Json> {
    let bits = v.get("bits")?.as_str()?;
    let value = if v.get("width")?.as_i64()? == 32 {
        f64::from(f32::from_bits(
            u32::from_str_radix(bits, 16).map_err(|e| bad(e.to_string()))?,
        ))
    } else {
        f64::from_bits(u64::from_str_radix(bits, 16).map_err(|e| bad(e.to_string()))?)
    };
    if value.is_nan() {
        return Err(bad(format!(
            "{} refuses NaN: SQLite stores it as NULL",
            rule.id
        )));
    }
    if value.to_bits() == (-0.0f64).to_bits() {
        return Err(bad(format!(
            "{} refuses negative zero: SQLite stores it as zero",
            rule.id
        )));
    }
    Ok(Json::object([
        ("t", Json::string("float")),
        ("width", Json::Integer(64)),
        ("bits", Json::string(format!("{:016x}", value.to_bits()))),
    ]))
}
/// A SQLite integer or real as the exact decimal PostgreSQL stores without precision and scale.
fn numeric(v: &Json) -> Result<Json> {
    let spelling = match v.get("t")?.as_str()? {
        "int" => v.get("v")?.as_str()?.to_owned(),
        "float" => {
            let value = f64::from_bits(
                u64::from_str_radix(v.get("bits")?.as_str()?, 16)
                    .map_err(|e| bad(e.to_string()))?,
            );
            if value.is_infinite() {
                return Ok(scalar::tag(
                    scalar::NONFINITE,
                    Json::string(if value > 0.0 { "Infinity" } else { "-Infinity" }),
                ));
            }
            format!("{value:?}")
        }
        tag => return Err(bad(format!("SQLite stored a {tag} value"))),
    };
    let mut d = scalar::decimal(&spelling)?;
    if let Json::Object(m) = &mut d {
        let e = m.get("e").map_or(Ok(0), Json::as_i64)?;
        if e > 0 {
            let c = m.get("c").map_or(Ok(""), Json::as_str)?.to_owned();
            let zeros = usize::try_from(e).map_err(|_overflow| limit())?;
            m.insert(
                "c".into(),
                Json::string(format!("{c}{}", "0".repeat(zeros))),
            );
            m.insert("e".into(), Json::Integer(0));
        }
        m.insert("t".into(), Json::string("decimal"));
    }
    Ok(d)
}
fn project_cell(v: &mut Json, rule: &Rule, from_pg: bool) -> Result<()> {
    if !from_pg {
        let stored = v.get("t")?.as_str()?;
        let expected = match rule.to {
            "int8" => "int",
            "text" => "text",
            "float8" => "float",
            "bytea" => "bytes",
            _ => {
                *v = numeric(v)?;
                return Ok(());
            }
        };
        if stored != expected {
            return Err(bad(format!(
                "SQLite stored a {stored} value; {} takes only {expected} values",
                rule.id
            )));
        }
        return Ok(());
    }
    match rule.id {
        "instant-to-text" | "timestamp-to-text" | "date-to-text" => {
            let text = iso(&scalar::plain(v)?, rule.id == "instant-to-text")?;
            *v = scalar::tag("text", Json::string(text));
        }
        "numeric-to-text" | "uuid-to-text" | "jsonb-to-text" | "json-to-text" => {
            *v = scalar::tag("text", Json::string(scalar::plain(v)?));
        }
        "float4-to-real" | "float8-to-real" => *v = real(v, rule)?,
        "boolean-to-int" => {
            *v = scalar::tag(
                "int",
                Json::string(if v.get("v")?.as_bool()? { "1" } else { "0" }),
            );
        }
        _ => (),
    }
    Ok(())
}
/// The storage classes each column of a SQLite table holds, by table id: what a first pass
/// over the dump found, so a declared date or JSON column holding only text keeps it.
pub type Classes = BTreeMap<String, Vec<BTreeSet<&'static str>>>;
/// The text route of a SQLite `DATE`, `DATETIME` or `JSON` column that holds only text (or
/// nothing), if the column is one.
fn text_route(declared: &str, held: Option<&BTreeSet<&'static str>>) -> Option<&'static str> {
    let only_text = held.is_none_or(|h| h.iter().all(|c| *c == "text"));
    match declared.trim().to_ascii_uppercase().as_str() {
        "DATE" | "DATETIME" if only_text => Some("date-text-to-text"),
        "JSON" if only_text => Some("json-text-to-text"),
        _ => None,
    }
}
fn select_columns(
    columns: &mut [Json],
    pg: bool,
    rules: &'static [Rule],
    held: Option<&Vec<BTreeSet<&'static str>>>,
    missing: impl Fn(&str) -> regen_core::Error,
) -> Result<Vec<&'static Rule>> {
    let mut names = BTreeSet::new();
    columns
        .iter_mut()
        .enumerate()
        .map(|(i, c)| {
            let ty = c.get("native_type")?;
            let from = ty
                .get(if pg { "declared_type" } else { "name" })?
                .as_str()?;
            let column = c.get("name")?.as_str()?;
            if !pg && !names.insert(column.to_ascii_lowercase()) {
                return Err(missing("case-colliding column names"));
            }
            let affinity = if pg {
                format!("{} affinity", ty.get("affinity")?.as_str()?)
            } else {
                String::new()
            };
            let route = if pg {
                text_route(from, held.and_then(|h| h.get(i)))
            } else {
                None
            };
            let rule = rules
                .iter()
                .find(|r| route.is_some_and(|id| r.id == id))
                .or_else(|| rules.iter().find(|r| r.from.eq_ignore_ascii_case(from)))
                .or_else(|| rules.iter().find(|r| pg && r.from == affinity))
                .ok_or_else(|| missing(&format!("column {column} type {from:?} has no rule")))?;
            fields(c)?.insert("native_type".into(), native(rule.to, pg));
            Ok(rule)
        })
        .collect()
}
// SQLite need not declare a primary key's columns NOT NULL (its INTEGER rowid alias never
// holds NULL; another key may). PostgreSQL needs them NOT NULL: they are written so, and a
// NULL in one is refused with its table, row and column.
fn project_rowid_key(table: &mut BTreeMap<String, Json>) -> Result<()> {
    let mut keys = items(table, "constraints")?.iter();
    let Some(key) =
        keys.find(|k| matches!(k.get("kind").and_then(Json::as_str), Ok("primary_key")))
    else {
        return Ok(());
    };
    let members: Vec<String> = key
        .get("columns")?
        .as_array()?
        .iter()
        .map(|m| Ok(m.as_str()?.to_owned()))
        .collect::<Result<_>>()?;
    for column in items(table, "columns")? {
        let name = column.get("name")?.as_str()?.to_owned();
        if members.contains(&name) {
            fields(column)?.insert("nullable".into(), Json::Bool(false));
        }
    }
    Ok(())
}
fn project_keys(
    table: &mut BTreeMap<String, Json>,
    pg: bool,
    ns: &str,
    dest: &str,
    missing: impl Fn(&str) -> regen_core::Error,
) -> Result<()> {
    if pg {
        project_rowid_key(table)?;
    }
    for key in items(table, "constraints")? {
        crate::schema::common_constraint(key).map_err(|e| missing(&e.message))?;
        if key.get("kind")?.as_str()? == "foreign_key" {
            if key.get("referenced_schema")?.as_str()? != ns {
                return Err(missing("cross-namespace foreign key"));
            }
            fields(key)?.insert("referenced_schema".into(), Json::string(dest));
        }
    }
    Ok(())
}
fn formats(pg: bool) -> (&'static str, &'static str) {
    if pg {
        ("sql-sqlite", "sql-pg")
    } else {
        ("sql-pg", "sql-sqlite")
    }
}
fn refusal(pg: bool, table: &str, why: &str) -> regen_core::Error {
    let (from, to) = formats(pg);
    unsupported(
        "sql_rule_missing",
        format!(
            "{from} to {to}, table {table}: {why}; convert to plain rows (--conversion sql-to-json-rows), name the destination type in their mapping and convert them with --conversion json-rows-to-sql --mapping tables.toml"
        ),
    )
}
/// The count of non-null values each rule converted.
pub type RuleCounts = BTreeMap<&'static str, u64>;
/// What a projection did not carry, by class.
pub type Omitted = BTreeMap<&'static str, usize>;
/// Projects tables and rows between the engines by the named rules, one row at a time.
/// Every column needs a rule, in an empty table too: the written table needs a type. Only
/// the rules are cached per table; the destination schema is built from the completed scan.
#[derive(Debug)]
pub struct Projection {
    target: Engine,
    sqlite_integer_keys: SqliteIntegerKeys,
    classes: Classes,
    tables: BTreeMap<String, (Json, Vec<&'static Rule>)>,
    counts: BTreeMap<&'static str, u64>,
}
impl Projection {
    /// A projection into `target`; `classes` are the storage classes of a SQLite source's
    /// columns (empty for a PostgreSQL source).
    #[must_use]
    pub const fn new(target: Engine, classes: Classes) -> Self {
        Self::with_sqlite_integer_keys(target, classes, SqliteIntegerKeys::Rowid)
    }
    /// Select the integer declaration for a SQLite destination. A PostgreSQL
    /// destination always uses [`SQLITE_TO_PG`].
    #[must_use]
    pub const fn with_sqlite_integer_keys(
        target: Engine,
        classes: Classes,
        keys: SqliteIntegerKeys,
    ) -> Self {
        Self {
            target,
            sqlite_integer_keys: keys,
            classes,
            tables: BTreeMap::new(),
            counts: BTreeMap::new(),
        }
    }
    /// Project rows as they arrive. Only a SQLite table with a storage-dependent
    /// rule needs a second pass. Its rows are counted in the first pass, then
    /// projected once in the second, even when table blocks are interleaved.
    ///
    /// # Errors
    /// Propagates scan, projection, rewind and collector errors.
    pub fn scan<R: std::io::Read + std::io::Seek + ?Sized>(
        &mut self,
        input: &mut R,
        options: super::ReadOptions,
        budget: &Budget<'_>,
        rows: &mut super::Collector<'_, '_, '_>,
    ) -> Result<super::Scanned> {
        let sqlite = self.target.profile() == PG;
        let engine = if sqlite {
            Engine::Sqlite
        } else {
            Engine::Postgres
        };
        let mut reader = input;
        let scanned = super::scan_stream(
            engine,
            &mut reader,
            options,
            budget,
            &mut |table, row, _, n| {
                if sqlite {
                    let id = table.get("id")?.as_str()?;
                    if n == 0 {
                        for column in table.get("columns")?.as_array()? {
                            let declared =
                                column.get("native_type")?.get("declared_type")?.as_str()?;
                            if text_route(declared, None).is_some() {
                                self.classes.insert(id.to_owned(), Vec::new());
                                break;
                            }
                        }
                    }
                    if let Some(held) = self.classes.get_mut(id) {
                        note_classes(held, row);
                        return Ok(());
                    }
                }
                let target = self.row_in_place(table, row, n, budget)?;
                rows.push(target, row)
            },
        )?;
        if !self.classes.is_empty() {
            reader.rewind().map_err(crate::io)?;
            super::scan_stream(
                engine,
                &mut reader,
                options,
                budget,
                &mut |table, row, _, n| {
                    if self.classes.contains_key(table.get("id")?.as_str()?) {
                        let target = self.row_in_place(table, row, n, budget)?;
                        rows.push(target, row)?;
                    }
                    Ok(())
                },
            )?;
        }
        Ok(scanned)
    }
    fn table(&mut self, source: &Json) -> Result<&(Json, Vec<&'static Rule>)> {
        let id = source.get("id")?.as_str()?;
        if !self.tables.contains_key(id) {
            let projected = self.project_table(source)?;
            for rule in &projected.1 {
                self.counts.entry(rule.id).or_default();
            }
            self.tables.insert(id.to_owned(), projected);
        }
        self.tables.get(id).ok_or_else(limit)
    }
    fn project_table(&self, source: &Json) -> Result<(Json, Vec<&'static Rule>)> {
        let pg = self.target.profile() == PG;
        let (ns, dest, rules) = if pg {
            ("main", "public", SQLITE_TO_PG)
        } else {
            (
                "public",
                "main",
                self.sqlite_integer_keys.pg_to_sqlite_rules(),
            )
        };
        let mut t = source.clone();
        let name = t.get("table_name")?.as_str()?.to_owned();
        let missing = |why: &str| refusal(pg, &name, why);
        if t.get("schema_name")?.as_str()? != ns {
            return Err(missing("non-default namespace"));
        }
        if !pg && t.get("flags")?.get("persistence")?.as_str()? != "permanent" {
            return Err(missing("unlogged table"));
        }
        let held = self.classes.get(source.get("id")?.as_str()?);
        let table = fields(&mut t)?;
        table.insert("schema_name".into(), Json::string(dest));
        table.insert("id".into(), Json::string(table_id(dest, &name)?));
        table.insert("flags".into(), flags(pg));
        project_keys(table, pg, ns, dest, missing)?;
        let columns = items(table, "columns")?;
        let selected = select_columns(columns, pg, rules, held, missing)?;
        Ok((t, selected))
    }
    /// Project one row of `source`; `n` numbers it within its table for a refusal.
    ///
    /// # Errors
    /// Refuses a value the destination cannot hold, naming table, row and column.
    pub fn row(
        &mut self,
        source: &Json,
        mut row: Json,
        n: u64,
        budget: &Budget<'_>,
    ) -> Result<(&Json, Json)> {
        let table = self.row_in_place(source, &mut row, n, budget)?;
        Ok((table, row))
    }
    /// Project a reusable reader row, returning the destination table.
    ///
    /// # Errors
    /// As [`Self::row`].
    fn row_in_place(
        &mut self,
        source: &Json,
        row: &mut Json,
        n: u64,
        budget: &Budget<'_>,
    ) -> Result<&Json> {
        let target = self.target;
        let pg = target.profile() == PG;
        let id = source.get("id")?.as_str()?;
        self.table(source)?;
        let (table, selected) = self.tables.get(id).ok_or_else(limit)?;
        let counts = &mut self.counts;
        let name = table.get("table_name")?.as_str()?;
        let columns = table.get("columns")?.as_array()?;
        let Json::Array(values) = row else {
            return Err(bad("expected row array"));
        };
        if values.len() != selected.len() {
            return Err(bad("row arity"));
        }
        for ((v, rule), c) in values.iter_mut().zip(selected).zip(columns) {
            let column = || c.get("name").and_then(Json::as_str).unwrap_or("?");
            if v.get("t")?.as_str()? == "null" {
                if !c.get("nullable")?.as_bool()? {
                    return Err(refusal(
                        pg,
                        name,
                        &format!("row {n} column {}: NULL in destination key", column()),
                    ));
                }
                continue;
            }
            project_cell(v, rule, !pg)
                .and_then(|()| super::value::cell(v, c, target.profile(), budget))
                .map_err(|e| {
                    refusal(
                        pg,
                        name,
                        &format!(
                            "row {n} column {} under {}: {}",
                            column(),
                            rule.id,
                            e.message
                        ),
                    )
                })?;
            *counts.get_mut(rule.id).ok_or_else(limit)? += 1;
        }
        Ok(table)
    }
    /// The projected schema of every table of `source`, with the relation and key names
    /// checked across tables, the count of non-null values per rule (zero for a selected
    /// rule whose columns held none), and what the projection did not carry, by class:
    /// `foreign_key` for a key whose two sides have different types after the rules, and
    /// `strict_table` and `without_rowid_table` for those SQLite clauses, which PostgreSQL
    /// does not have.
    ///
    /// # Errors
    /// Refuses an unpaired type, namespace or key, or colliding names.
    pub fn schema(
        mut self,
        source: &Schema,
        budget: &Budget<'_>,
    ) -> Result<(Schema, RuleCounts, Omitted)> {
        let pg = self.target.profile() == PG;
        let mut omitted = Omitted::new();
        let mut relations = BTreeSet::new();
        let mut keys = BTreeSet::new();
        let mut tables = vec![];
        for t in source.tables()? {
            budget.check()?;
            // The destination schema comes from the completed scan: a key a later statement
            // added (as pg_dump writes them, after the data) is part of the table here. Rows
            // were projected with rules that depend only on column types, which a later
            // statement does not change.
            let (projected, rules) = self.project_table(t)?;
            if pg {
                // The flags of a SQLite table that PostgreSQL has no clause for.
                for (flag, class) in [
                    ("strict", "strict_table"),
                    ("without_rowid", "without_rowid_table"),
                ] {
                    if t.get("flags")?.get(flag)?.as_bool()? {
                        *omitted.entry(class).or_default() += 1;
                    }
                }
            }
            let id = t.get("id")?.as_str()?;
            if let Some((_, used)) = self.tables.get(id)
                && used.iter().map(|r| r.id).ne(rules.iter().map(|r| r.id))
            {
                return Err(bad(
                    "a table's column rules changed after its rows were projected",
                ));
            }
            for rule in &rules {
                self.counts.entry(rule.id).or_default();
            }
            let name = projected.get("table_name")?.as_str()?;
            let relation = if pg {
                name.to_owned()
            } else {
                name.to_ascii_lowercase()
            };
            if !pg && relation.starts_with("sqlite_") || !relations.insert(relation) {
                return Err(refusal(pg, name, "reserved or colliding relation name"));
            }
            for key in projected.get("constraints")?.as_array()? {
                if pg
                    && key.get("kind")?.as_str()? != "foreign_key"
                    && !keys.insert(key.get("name")?.as_str()?.to_owned())
                {
                    return Err(refusal(pg, name, "key index name already used in public"));
                }
            }
            tables.push(projected);
        }
        let keys = omit_mismatched_keys(&mut tables)?;
        if keys > 0 {
            omitted.insert("foreign_key", keys);
        }
        let schema = Schema::admit(
            Json::object([
                ("format", Json::string("regen.db.schema/1")),
                ("profile", Json::string(self.target.profile())),
                ("tables", Json::Array(tables)),
            ]),
            budget,
            false,
        )?;
        Ok((schema, self.counts, omitted))
    }
}
/// Remove each foreign key whose referencing and referenced columns have different types
/// after the rules: the other engine would refuse it or compare its sides differently.
fn omit_mismatched_keys(tables: &mut [Json]) -> Result<usize> {
    let mut types: BTreeMap<(String, String), BTreeMap<String, Json>> = BTreeMap::new();
    for t in tables.iter() {
        let columns = t
            .get("columns")?
            .as_array()?
            .iter()
            .map(|c| {
                Ok((
                    c.get("name")?.as_str()?.to_owned(),
                    c.get("native_type")?.clone(),
                ))
            })
            .collect::<Result<_>>()?;
        types.insert(
            (
                t.get("schema_name")?.as_str()?.to_owned(),
                t.get("table_name")?.as_str()?.to_owned(),
            ),
            columns,
        );
    }
    let mut omitted = 0;
    for t in tables.iter_mut() {
        let key = (
            t.get("schema_name")?.as_str()?.to_owned(),
            t.get("table_name")?.as_str()?.to_owned(),
        );
        let own = types.get(&key).ok_or_else(limit)?;
        let constraints = items(fields(t)?, "constraints")?;
        let before = constraints.len();
        let mut kept = Vec::with_capacity(before);
        for k in std::mem::take(constraints) {
            if k.get("kind")?.as_str()? == "foreign_key" {
                let target = (
                    k.get("referenced_schema")?.as_str()?.to_owned(),
                    k.get("referenced_table")?.as_str()?.to_owned(),
                );
                let same = types.get(&target).is_some_and(|theirs| {
                    k.get("columns")
                        .and_then(Json::as_array)
                        .into_iter()
                        .flatten()
                        .zip(
                            k.get("referenced_columns")
                                .and_then(Json::as_array)
                                .into_iter()
                                .flatten(),
                        )
                        .all(|(mine, other)| {
                            let a = mine.as_str().ok().and_then(|n| own.get(n));
                            let b = other.as_str().ok().and_then(|n| theirs.get(n));
                            a.is_some() && a == b
                        })
                });
                if !same {
                    continue;
                }
            }
            kept.push(k);
        }
        omitted += before - kept.len();
        *constraints = kept;
    }
    Ok(omitted)
}
/// The storage classes held by each column of each table of rows in memory.
#[must_use]
pub fn classes(snapshot: &Snapshot) -> Classes {
    let mut out = Classes::new();
    for (id, rows) in &snapshot.rows {
        let entry: &mut Vec<BTreeSet<&'static str>> = out.entry(id.clone()).or_default();
        for row in rows {
            note_classes(entry, row);
        }
    }
    out
}
/// Note the storage classes of one row's cells.
pub fn note_classes(held: &mut Vec<BTreeSet<&'static str>>, row: &Json) {
    if let Json::Array(values) = row {
        if held.len() < values.len() {
            held.resize_with(values.len(), BTreeSet::new);
        }
        for (set, v) in held.iter_mut().zip(values) {
            if let Ok(t) = v.get("t").and_then(Json::as_str)
                && let Some(class) = ["int", "float", "text", "bytes"]
                    .into_iter()
                    .find(|c| *c == t)
            {
                set.insert(class);
            }
        }
    }
}
/// Project rows held in memory; besides the projected rows, the count of values per rule and
/// what the projection did not carry, by class, as [`Projection::schema`] returns them.
///
/// # Errors
/// Refuses an unpaired type, namespace, key or value rather than coercing it.
pub fn project(
    snapshot: &Snapshot,
    target: Engine,
    budget: &Budget<'_>,
) -> Result<(Snapshot, RuleCounts, Omitted)> {
    let source = if target.profile() == PG { SQLITE } else { PG };
    if snapshot.schema.profile()? != source {
        return Err(bad(
            "cross-engine projection needs the opposite native profile",
        ));
    }
    let mut projection = Projection::new(
        target,
        if target.profile() == PG {
            classes(snapshot)
        } else {
            Classes::new()
        },
    );
    let mut rows = BTreeMap::new();
    for t in snapshot.schema.tables()? {
        let data = snapshot
            .rows
            .get(t.get("id")?.as_str()?)
            .ok_or_else(|| bad("missing table rows"))?;
        let mut out = Vec::with_capacity(data.len());
        let mut id = String::new();
        for (n, row) in data.iter().enumerate() {
            budget.check()?;
            let (table, row) = projection.row(t, row.clone(), n as u64, budget)?;
            table.get("id")?.as_str()?.clone_into(&mut id);
            out.push(row);
        }
        if data.is_empty() {
            let (table, _) = projection.table(t)?;
            table.get("id")?.as_str()?.clone_into(&mut id);
        }
        rows.insert(id, out);
    }
    let (schema, counts, omitted) = projection.schema(&snapshot.schema, budget)?;
    Ok((Snapshot { schema, rows }, counts, omitted))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn common_projection_preserves_keys_nulls_and_duplicate_rows() -> Result<()> {
        let b = Budget::new(crate::Limits::default(), &regen_core::NeverCancel)?;
        let original=super::super::read(Engine::Postgres,b"CREATE TABLE p(id bigint PRIMARY KEY); CREATE TABLE c(v bigint, CONSTRAINT fk FOREIGN KEY(v) REFERENCES p(id)); INSERT INTO c VALUES(NULL),(NULL);",super::super::ReadOptions::default(),&b)?.snapshot;
        let expected = super::super::write(Engine::Postgres, &original, &b)?;
        let (sqlite, forward, omitted) = project(&original, Engine::Sqlite, &b)?;
        assert!(omitted.is_empty());
        assert_eq!(forward.get("int8-to-int"), Some(&0));
        let (pg, reverse, omitted) = project(&sqlite, Engine::Postgres, &b)?;
        assert_eq!(omitted.get("strict_table"), Some(&2));
        assert_eq!(reverse.get("integer-to-int8"), Some(&0));
        assert_eq!(super::super::write(Engine::Postgres, &pg, &b)?, expected);
        Ok(())
    }
}
