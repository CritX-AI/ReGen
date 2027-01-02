// SPDX-License-Identifier: Apache-2.0
//! Compose the format provider with the offline native dump codecs. The only SQL
//! dump writer is `dump::SqlSink`. Neither the CLI nor MCP constructs SQL text.
use super::{Args, bounded_message};
use regen_core::{
    Cancellation, Error, Result,
    contracts::{Disposition, Limits},
};
use regen_db::{
    Budget,
    dump::{self, Engine, ReadOptions, project, rows},
};
use regen_formats::{
    Profile,
    sql::{self as route, Options, is_dump},
};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    io::{self, Read, Write},
};

pub(super) fn options(args: &Args, source: Profile, target: Profile, mode: &str) -> Result<()> {
    if args.values.contains_key("--strict") && !is_dump(source) {
        return Err(Error::invalid("usage", "--strict requires a dump source"));
    }
    if !is_dump(source) && !is_dump(target) {
        return Ok(());
    }
    if (mode == route::FROM_ROWS) != args.values.contains_key("--mapping") {
        return Err(Error::invalid(
            "usage",
            format!(
                "plain JSON rows convert to a dump with --conversion {} --mapping tables.toml; no other dump conversion takes a mapping",
                route::FROM_ROWS
            ),
        ));
    }
    if ["--needs-config", "--loss"]
        .iter()
        .any(|k| args.values.contains_key(*k))
    {
        return Err(Error::invalid(
            "usage",
            "a dump conversion takes no --needs-config or --loss",
        ));
    }
    Ok(())
}
fn engine(p: Profile) -> Result<Engine> {
    match p {
        Profile::SqlPg => Ok(Engine::Postgres),
        Profile::SqlSqlite => Ok(Engine::Sqlite),
        _ => Err(Error::invalid(
            "conversion_profile",
            "expected a SQL dump profile",
        )),
    }
}
/// The dump conversion's own budget under the selected capacity, not the capture ceiling.
fn budget<'a>(limits: &Limits, cancel: &'a dyn Cancellation) -> Result<Budget<'a>> {
    Budget::offline(regen_db::Limits::offline_dump(limits)?, cancel)
}
/// The input file of a dump conversion, checked when it is read so its refusal names the
/// limit (the host holds at most this much of an input in memory).
pub(super) fn admit_input(
    source: Profile,
    target: Profile,
    length: usize,
    limits: &Limits,
) -> Result<()> {
    if !is_dump(source) && !is_dump(target) {
        return Ok(());
    }
    let b = budget(limits, &regen_core::NeverCancel)?;
    if length as u64 > b.limits.input_resource_bytes {
        return Err(dump::exceeded_input(&b));
    }
    Ok(())
}
/// A limit of the shared schema and value checks, which do not name themselves, still names
/// the dump conversion and gets no records hint.
fn named(mut error: Error) -> Error {
    if error.disposition == Disposition::LimitExceeded
        && !error.message.starts_with("SQL dump conversion")
    {
        error.message = format!(
            "SQL dump conversion: {}; a limit of the schema and value checks shared with database captures, which the selected capacity does not change",
            error.message
        );
    }
    error
}
fn sqlite_integer_keys(mode: &str) -> project::SqliteIntegerKeys {
    match mode {
        route::TO_SQLITE_EXPLICIT_KEYS => project::SqliteIntegerKeys::Explicit,
        _ => project::SqliteIntegerKeys::Rowid,
    }
}
pub(super) fn rule_report(mut report: Value, mode: &str) -> Result<Value> {
    let rules = match mode {
        route::TO_SQLITE | route::TO_SQLITE_EXPLICIT_KEYS => {
            sqlite_integer_keys(mode).pg_to_sqlite_rules()
        }
        route::TO_PG => project::SQLITE_TO_PG,
        _ => return Ok(report),
    };
    report
        .as_object_mut()
        .ok_or_else(|| Error::missing("rule table report"))?
        .insert("type_rules".into(), json!(rules));
    Ok(report)
}
pub(super) fn append_summary(out: &mut String, summary: &Value) {
    use std::fmt::Write as _;
    let start = out.len();
    if let Some(tables) = summary["excluded"].as_array() {
        for t in tables {
            // JSON quoting keeps even names containing line breaks on one output line.
            let _ = writeln!(
                out,
                "Excluded {}.{}: {}, rows: {}.",
                t["schema"], t["table"], t["class"], t["rows"]
            );
        }
    }
    for (field, label) in [
        ("omitted", "Omitted statements and clauses"),
        ("rules", "Rules used"),
    ] {
        if let Some(counts) = summary[field].as_object().filter(|v| !v.is_empty()) {
            let _ = write!(out, "{label}: ");
            for (i, (name, count)) in counts.iter().enumerate() {
                if i != 0 {
                    out.push_str(", ");
                }
                let _ = write!(out, "{name} {count}");
            }
            out.push_str(".\n");
        }
    }
    let omitted = &summary["omitted"];
    for (clause, loss) in [
        (
            "default_clause",
            "Omitted defaults are no longer generated.\n",
        ),
        (
            "check_clause",
            "Omitted check constraints are no longer enforced.\n",
        ),
        (
            "foreign_key",
            "Omitted foreign keys are not written: what they name is not carried, or their two sides differ in type after the rules.\n",
        ),
    ] {
        if omitted.get(clause).is_some() {
            out.push_str(loss);
        }
    }
    if let Some(others) = summary["other"].as_object().filter(|v| !v.is_empty()) {
        let _ = writeln!(
            out,
            "Statements counted as other, by their leading keywords: {}.",
            others
                .iter()
                .map(|(k, n)| format!("{k} {n}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    if let Some(ignored) = summary["mapping_ignored"]
        .as_array()
        .filter(|v| !v.is_empty())
    {
        let _ = writeln!(
            out,
            "Mapping fields of the other engine ignored: {}.",
            ignored
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("; ")
        );
    }
    if out.len() != start {
        out.push_str("--strict refuses omissions, not type conversions.\n");
    }
}

// The typed dump sink sorts by value. For records we consume the scanner's
// original statement order, including repeated rows and empty relations.
#[cfg(feature = "csv")]
fn records(
    pair: (Profile, Profile),
    bytes: &[u8],
    strict: bool,
    limits: &Limits,
    b: &Budget<'_>,
) -> Result<Vec<u8>> {
    use regen_formats::csv;
    if pair.0 == Profile::Csv {
        let dialect = engine(pair.1)?;
        let mut input = csv::Reader::new(bytes, limits, b.cancellation)?;
        let mut table = dump::TextTable::new(dialect, input.header().iter(), b)?;
        while let Some(row) = input.next_record()? {
            table.row(row.iter())?;
        }
        let out = table.finish();
        // Check the generated DDL and all rows against the actual dump bounds.
        dump::scan(
            dialect,
            &out,
            ReadOptions::within(b, true),
            b,
            &mut |_, _, _, _| Ok(()),
        )?;
        return Ok(out);
    }
    let mut out = Vec::new();
    let maximum = limits.output_bytes.min(limits.memory_bytes / 2);
    let header = |table: &regen_db::json::Json, out: &mut Vec<u8>| -> Result<()> {
        let names = table
            .get("columns")?
            .as_array()?
            .iter()
            .map(|column| column.get("name")?.as_str())
            .collect::<Result<Vec<_>>>()?;
        csv::append_record(out, names.into_iter(), maximum)
    };
    let scanned = dump::scan(
        engine(pair.0)?,
        bytes,
        ReadOptions::within(b, strict),
        b,
        &mut |table, row, _, _| {
            if out.is_empty() {
                header(table, &mut out)?;
            }
            let cells = row
                .as_array()?
                .iter()
                .map(dump::record_text)
                .collect::<Result<Vec<_>>>()?;
            csv::append_record(&mut out, cells.iter().map(String::as_str), maximum)
        },
    )?;
    let [table] = scanned.schema.tables()? else {
        return Err(Error::invalid(
            "sql_table_count",
            "supply exactly one table for CSV or use a typed dump",
        ));
    };
    if !scanned.excluded.is_empty() {
        return Err(Error::invalid(
            "sql_table_count",
            "remove excluded tables before exporting CSV",
        ));
    }
    if out.is_empty() {
        header(table, &mut out)?;
    }
    csv::Document::parse(&out, limits, b.cancellation)?;
    Ok(out)
}

/// The dump codec. Given a parent directory (the command's: the system's temporary
/// directory), a conversion sorts its rows on disk in a new private directory there and
/// removes it on every path; without one (the MCP tool), it keeps them in memory within a
/// fixed allowance and writes nothing.
#[derive(Debug, Default)]
pub(super) struct Codec {
    pub(super) summary: RefCell<Option<Value>>,
    pub(super) sort_in: Option<std::path::PathBuf>,
}
/// The name every sort directory starts with, followed by the process and a unique suffix.
pub(super) const SORT_PREFIX: &str = "regen-sort";
/// The sort directory of one conversion: removed when dropped on a refusal, and by
/// [`Sorting::close`] on success, which says when that failed.
struct Sorting(Option<regen_db::sort::Scratch>);
impl Sorting {
    fn create(parent: Option<&std::path::Path>, b: &Budget<'_>) -> Result<Self> {
        parent
            .map(|parent| {
                regen_db::sort::Scratch::create_private(parent, SORT_PREFIX, b.limits.spool_bytes)
                    .map_err(|e| {
                        Error::invalid(
                            "sort_directory",
                            format!(
                                "SQL dump conversion: could not create the private sort directory ({}); set TMPDIR to a writable directory",
                                e.message
                            ),
                        )
                    })
            })
            .transpose()
            .map(Self)
    }
    fn close(mut self) -> Result<()> {
        let Some(scratch) = self.0.take() else {
            return Ok(());
        };
        let directory = scratch.directory().to_path_buf();
        scratch.close().map_err(|e| {
            Error::invalid(
                "sort_directory",
                format!(
                    "SQL dump conversion: the sort directory {} could not be removed ({}); remove it, it holds only sorted rows of this run",
                    directory.display(),
                    e.message
                ),
            )
        })
    }
}
impl Drop for Sorting {
    fn drop(&mut self) {
        if let Some(scratch) = self.0.take() {
            let directory = scratch.directory().to_path_buf();
            if scratch.close().is_err() {
                // The refusal that dropped this is the run's answer; the residue is named.
                notice!(
                    "regen: warning: the sort directory {} could not be removed; remove it, it holds only sorted rows of this run",
                    bounded_message(&directory.to_string_lossy())
                );
            }
        }
    }
}
fn mapping_toml(mapping: &rows::Mapping, b: &Budget<'_>) -> Result<Vec<u8>> {
    let text =
        toml::to_string(mapping).map_err(|e| Error::invalid("sql_mapping", e.to_string()))?;
    // A mapping holds no more than the schema it describes, so this limit is never the one
    // that refuses; it is checked all the same.
    if text.len() as u64 > b.limits.schema_bytes {
        return Err(dump::exceeded(
            b,
            "bytes of the table mapping",
            b.limits.schema_bytes,
            true,
            false,
            "convert the dump in parts with fewer tables or columns",
        ));
    }
    Ok(text.into_bytes())
}
fn typed_dump_format_limits(b: &Budget<'_>) -> Limits {
    let mut limits = Limits::bounded();
    limits.stream_bytes = b.limits.input_resource_bytes;
    limits.input_resource_bytes = b.limits.input_resource_bytes;
    limits.output_bytes = b.limits.output_bytes;
    limits.memory_bytes = limits.memory_bytes.max(b.limits.rss_bytes);
    limits.units = limits.units.max(1 << 22);
    limits
}

fn typed_json_to_toml(typed_json: &[u8], b: &Budget<'_>) -> Result<Vec<u8>> {
    let mut val: Value = serde_json::from_slice(typed_json)
        .map_err(|e| Error::invalid("sql_typed_toml", e.to_string()))?;
    if let Some(tables) = val
        .get_mut("schema")
        .and_then(|s| s.get_mut("tables"))
        .and_then(Value::as_array_mut)
    {
        for table in tables {
            if let Some(columns) = table.get_mut("columns").and_then(Value::as_array_mut) {
                for col in columns {
                    if let Some(nt) = col.get_mut("native_type").and_then(Value::as_object_mut) {
                        for key in ["precision", "scale", "length", "strict_type"] {
                            if nt.get(key) == Some(&Value::Null) {
                                nt.remove(key);
                            }
                        }
                    }
                }
            }
        }
    }
    let stripped =
        serde_json::to_vec(&val).map_err(|e| Error::invalid("sql_typed_toml", e.to_string()))?;
    let limits = typed_dump_format_limits(b);
    let doc = regen_formats::json::Document::parse_with_cancel(&stripped, &limits, b.cancellation)?;
    regen_formats::toml::from_json_checked(&doc, &limits, b.cancellation)
}

fn typed_toml_to_json(toml_bytes: &[u8], b: &Budget<'_>) -> Result<Vec<u8>> {
    let limits = typed_dump_format_limits(b);
    let doc =
        regen_formats::toml::Document::parse_with_cancel(toml_bytes, &limits, b.cancellation)?;
    let json_bytes = doc.to_json_checked(&limits, b.cancellation)?;
    let mut val: Value = serde_json::from_slice(&json_bytes)
        .map_err(|e| Error::invalid("sql_typed_toml", e.to_string()))?;
    if let Some(tables) = val
        .get_mut("schema")
        .and_then(|s| s.get_mut("tables"))
        .and_then(Value::as_array_mut)
    {
        for table in tables {
            if let Some(columns) = table.get_mut("columns").and_then(Value::as_array_mut) {
                for col in columns {
                    if let Some(nt) = col.get_mut("native_type").and_then(Value::as_object_mut) {
                        match nt.get("engine").and_then(Value::as_str) {
                            Some("postgresql") => match nt.get("name").and_then(Value::as_str) {
                                Some("numeric") => {
                                    nt.entry("precision").or_insert(Value::Null);
                                    nt.entry("scale").or_insert(Value::Null);
                                }
                                Some("varchar") => {
                                    nt.entry("length").or_insert(Value::Null);
                                }
                                _ => {}
                            },
                            Some("sqlite") => {
                                nt.entry("strict_type").or_insert(Value::Null);
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }
    serde_json::to_vec(&val).map_err(|e| Error::invalid("sql_typed_toml", e.to_string()))
}

fn file_error(error: io::Error) -> Error {
    Error::invalid("host_io", error.to_string())
}
fn sorter<'s, 'b, 'c>(
    scratch: Option<&'s mut regen_db::sort::Scratch>,
    b: &'b Budget<'c>,
) -> Result<regen_db::sort::Sorter<'s, 'b, 'c>> {
    Ok(match scratch {
        Some(scratch) => regen_db::sort::Sorter::spilling(scratch, b)?,
        None => regen_db::sort::Sorter::in_memory(b, b.limits.rss_bytes / 4),
    })
}

/// Sort before opening the host stage. A killed scan then leaves only
/// its private, uniquely named runs, never a partial destination.
struct Prepared<'s, 'b, 'c> {
    rows: dump::Collector<'s, 'b, 'c>,
    schema: regen_db::schema::Schema,
    summary: serde_json::Map<String, Value>,
    budget: &'b Budget<'c>,
}

// Only SQLite tables with storage-dependent projections require a rewind.
trait DumpInput: Read + io::Seek {}
impl<T: Read + io::Seek> DumpInput for T {}

#[derive(Clone, Copy)]
struct Conversion<'a> {
    pair: (Profile, Profile),
    mode: &'a str,
    options: Options<'a>,
}

enum Input<'a> {
    Dump(&'a mut dyn DumpInput),
    Document(&'a [u8]),
}

impl<'s, 'b, 'c> Prepared<'s, 'b, 'c> {
    fn read_stream<R: Read + io::Seek>(
        conversion: Conversion<'_>,
        file: &mut R,
        length: u64,
        ceilings: &regen_formats::source::Ceilings,
        sorting: &'s mut Sorting,
        b: &'b Budget<'c>,
    ) -> Result<Self> {
        let mut document = Vec::new();
        let input = if is_dump(conversion.pair.0) {
            Input::Dump(file)
        } else {
            if length > b.limits.input_resource_bytes {
                return Err(dump::exceeded_input(b));
            }
            if let Some(ceiling) = ceilings.input {
                ceiling.admit(length, "input bytes")?;
            }
            document
                .try_reserve_exact(
                    usize::try_from(length).map_err(|e| Error::limit(e.to_string()))?,
                )
                .map_err(|e| Error::limit(e.to_string()))?;
            file.take(length)
                .read_to_end(&mut document)
                .map_err(file_error)?;
            Input::Document(&document)
        };
        let prepared = Self::read(conversion, input, sorting, b).map_err(named)?;
        if file.stream_position().map_err(file_error)? != length {
            return Err(Error::invalid(
                "changed_source",
                "input length changed while streaming; run again with a stable input file",
            ));
        }
        Ok(prepared)
    }

    fn read(
        conversion: Conversion<'_>,
        input: Input<'_>,
        sorting: &'s mut Sorting,
        b: &'b Budget<'c>,
    ) -> Result<Self> {
        let Conversion {
            pair: (source, target),
            mode,
            options,
        } = conversion;
        let mut summary = serde_json::Map::from_iter([
            ("omitted".into(), json!({})),
            ("excluded".into(), json!([])),
            ("rules".into(), json!({})),
        ]);
        if (mode == route::FROM_ROWS) != options.tables.is_some() {
            return Err(Error::invalid(
                "sql_mapping",
                format!(
                    "{} requires the table mapping; no other dump conversion takes one",
                    route::FROM_ROWS
                ),
            ));
        }
        if !matches!(
            mode,
            route::TYPED
                | route::TYPED_TOML
                | route::ROWS
                | route::MAPPING
                | route::TO_SQLITE
                | route::TO_SQLITE_EXPLICIT_KEYS
                | route::TO_PG
                | route::FROM_TYPED
                | route::FROM_TYPED_TOML
                | route::FROM_ROWS
                | "same-profile"
        ) {
            return Err(Error::invalid(
                "conversion_profile",
                "unknown SQL conversion",
            ));
        }
        // SQLite's SqlSink supplies the final load order at drain, once
        // all constraints (including those after COPY) are known.
        let order = if matches!(mode, route::TYPED | route::TYPED_TOML) {
            dump::Order::Ids
        } else {
            dump::Order::Names
        };
        let mut rows = dump::Collector::new(sorter(sorting.0.as_mut(), b)?, order, b);
        let schema = match input {
            Input::Dump(input) => {
                let options = ReadOptions::within(b, options.strict);
                let cross = is_dump(target) && source != target;
                let (schema, mut omitted, others, excluded) = if cross {
                    let mut projection = project::Projection::with_sqlite_integer_keys(
                        engine(target)?,
                        project::Classes::new(),
                        sqlite_integer_keys(mode),
                    );
                    let scanned = projection.scan(input, options, b, &mut rows)?;
                    let (schema, counts, dropped) = projection.schema(&scanned.schema, b)?;
                    summary.insert("rules".into(), json!(counts));
                    let mut omitted = scanned.omitted;
                    for (class, n) in dropped {
                        if options.strict {
                            return Err(dump::strict_refusal(class));
                        }
                        *omitted.entry(class).or_default() += n;
                    }
                    (schema, omitted, scanned.others, scanned.excluded)
                } else {
                    let scanned = dump::scan_stream(
                        engine(source)?,
                        input,
                        options,
                        b,
                        &mut |table, row, _, _| rows.push(table, row),
                    )?;
                    (
                        scanned.schema,
                        scanned.omitted,
                        scanned.others,
                        scanned.excluded,
                    )
                };
                omitted.retain(|_, n| *n > 0);
                summary.insert("omitted".into(), json!(omitted));
                summary.insert("other".into(), json!(others));
                summary.insert("excluded".into(),json!(excluded.into_iter().map(|((schema,table),e)|json!({"schema":schema,"table":table,"class":e.class,"rows":e.rows})).collect::<Vec<_>>()));
                schema
            }
            Input::Document(bytes) => {
                if let Some(config) = options.tables {
                    let mapping = toml::from_str(
                        std::str::from_utf8(config)
                            .map_err(|e| Error::invalid("sql_mapping", e.to_string()))?,
                    )
                    .map_err(|e| Error::invalid("sql_mapping", format!("table mapping: {e}")))?;
                    let read = rows::plain_rows(
                        bytes,
                        &mapping,
                        engine(target)?,
                        b,
                        &mut |table, row| rows.push(table, &row),
                    )?;
                    summary.insert("rules".into(), json!(read.counts));
                    summary.insert("mapping_ignored".into(), json!(read.ignored));
                    read.schema
                } else if mode == route::FROM_TYPED_TOML {
                    let json_bytes = typed_toml_to_json(bytes, b)?;
                    rows::typed_rows(&json_bytes, b, &mut |table, row| rows.push(table, &row))?
                } else {
                    rows::typed_rows(bytes, b, &mut |table, row| rows.push(table, &row))?
                }
            }
        };
        Ok(Self {
            rows,
            schema,
            summary,
            budget: b,
        })
    }

    fn emit(
        self,
        conversion: Conversion<'_>,
        output: Option<&mut dyn Write>,
    ) -> Result<(Vec<u8>, Value)> {
        let Self {
            rows,
            schema,
            mut summary,
            budget: b,
        } = self;
        let target = conversion.pair.1;
        let out = match conversion.mode {
            route::TYPED => {
                summary.insert(
                    "plain_rows".into(),
                    json!({"to":"json","conversion":route::ROWS,"mapping":{"to":"toml","conversion":route::MAPPING}}),
                );
                let mut sink = rows::TypedSink::new(&schema, b)?;
                rows.drain(&schema, &mut sink)?;
                sink.finish()?
            }
            route::TYPED_TOML => {
                summary.insert(
                    "plain_rows".into(),
                    json!({"to":"json","conversion":route::ROWS,"mapping":{"to":"toml","conversion":route::MAPPING}}),
                );
                let mut sink = rows::TypedSink::new(&schema, b)?;
                rows.drain(&schema, &mut sink)?;
                let typed_json = sink.finish()?;
                typed_json_to_toml(&typed_json, b)?
            }
            route::ROWS | route::MAPPING => {
                let mut sink = rows::PlainSink::new(&schema, target != Profile::Toml, b)?;
                rows.drain(&schema, &mut sink)?;
                let (plain, mapping, counts) = sink.finish()?;
                summary.insert("rules".into(), json!(counts));
                let toml = mapping_toml(&mapping, b)?;
                if target == Profile::Toml {
                    toml
                } else {
                    summary.insert(
                        "starter_mapping".into(),
                        json!({"to":"toml","conversion":route::MAPPING}),
                    );
                    plain
                }
            }
            _ => {
                if let Some(writer) = output {
                    let mut sink = dump::SqlSink::streaming(engine(target)?, &schema, b, writer)?;
                    rows.drain(&schema, &mut sink)?;
                    sink.finish_stream()?;
                    Vec::new()
                } else {
                    let mut sink = dump::SqlSink::new(engine(target)?, &schema, b)?;
                    rows.drain(&schema, &mut sink)?;
                    sink.finish()?.into_bytes()
                }
            }
        };
        Ok((out, Value::Object(summary)))
    }
}

impl regen_formats::sql::Codec for Codec {
    fn convert_stream<R: Read + io::Seek, T>(
        &self,
        (mode, source, target): (&str, Profile, Profile),
        (file, length): (&mut R, u64),
        options: Options<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
        install: impl FnOnce(
            &R,
            Box<dyn FnOnce(&mut dyn Write) -> Result<()> + '_>,
        ) -> Result<Result<T>>,
    ) -> Result<Result<T>> {
        use regen_formats::source::{Holding, RunPath};
        let conversion = Conversion {
            pair: (source, target),
            mode,
            options,
        };
        let setup = budget(limits, cancel).and_then(|b| {
            let sorting = Sorting::create(self.sort_in.as_deref(), &b)?;
            Ok((b, sorting))
        });
        let (b, mut sorting) = match setup {
            Ok(resources) => resources,
            Err(error) => return Ok(Err(error)),
        };
        let ceilings = Holding::Tree.ceilings(RunPath::Plain, limits);
        let prepared = Prepared::read_stream(conversion, file, length, &ceilings, &mut sorting, &b);
        let prepared = match prepared {
            Ok(prepared) => prepared,
            Err(error) => return Ok(Err(error)),
        };
        install(
            file,
            Box::new(move |writer| {
                let (bytes, summary) = prepared.emit(conversion, Some(writer)).map_err(named)?;
                if !is_dump(conversion.pair.1) {
                    let newline = !bytes.ends_with(b"\n");
                    let len = bytes.len() as u64 + u64::from(newline);
                    for ceiling in [ceilings.output, ceilings.staging].into_iter().flatten() {
                        ceiling.admit(len, "converted output bytes")?;
                    }
                    writer.write_all(&bytes).map_err(file_error)?;
                    if newline {
                        writer.write_all(b"\n").map_err(file_error)?;
                    }
                }
                self.summary.replace(Some(summary));
                Ok(())
            }),
        )
    }
    fn validate(
        &self,
        p: Profile,
        bytes: &[u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<()> {
        let b = budget(limits, cancel)?;
        dump::scan(
            engine(p)?,
            bytes,
            ReadOptions::within(&b, false),
            &b,
            &mut |_, _, _, _| Ok(()),
        )
        .map(drop)
        .map_err(named)
    }
    fn equal(
        &self,
        p: Profile,
        left: &[u8],
        right: &[u8],
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<bool> {
        struct Keys(Vec<Vec<u8>>, u64);
        impl dump::Sink for Keys {
            fn begin(&mut self, table: &regen_db::json::Json) -> regen_db::Result<()> {
                self.0.push(table.get("id")?.as_str()?.as_bytes().to_vec());
                Ok(())
            }
            fn row(
                &mut self,
                _: &regen_db::json::Json,
                row: regen_db::json::Json,
            ) -> regen_db::Result<()> {
                self.0.push(row.canonical(self.1)?);
                Ok(())
            }
            fn end(&mut self, _: &regen_db::json::Json) -> regen_db::Result<()> {
                Ok(())
            }
        }
        let b = budget(limits, cancel)?;
        let read = |bytes| -> Result<(regen_db::json::Json, Vec<Vec<u8>>)> {
            let mut rows = dump::Collector::new(sorter(None, &b)?, dump::Order::Names, &b);
            let scanned = dump::scan(
                engine(p)?,
                bytes,
                ReadOptions::within(&b, false),
                &b,
                &mut |table, row, _, _| rows.push(table, &row),
            )?;
            let mut keys = Keys(vec![], b.limits.encoded_row_bytes);
            rows.drain(&scanned.schema, &mut keys)?;
            Ok((scanned.schema.value, keys.0))
        };
        let left = read(left).map_err(named)?;
        let right = read(right).map_err(named)?;
        Ok(left == right)
    }
    fn convert(
        &self,
        pair: (Profile, Profile),
        mode: &str,
        bytes: &[u8],
        options: Options<'_>,
        limits: &Limits,
        cancel: &dyn Cancellation,
    ) -> Result<Vec<u8>> {
        let conversion = Conversion {
            pair,
            mode,
            options,
        };
        let b = budget(limits, cancel)?;
        if bytes.len() as u64 > b.limits.input_resource_bytes {
            return Err(dump::exceeded_input(&b));
        }
        #[cfg(feature = "csv")]
        if matches!(mode, route::CSV | route::FROM_CSV) {
            return records(pair, bytes, options.strict, limits, &b).map_err(named);
        }
        let mut sorting = Sorting::create(self.sort_in.as_deref(), &b)?;
        let mut cursor = io::Cursor::new(bytes);
        let input = if is_dump(pair.0) {
            Input::Dump(&mut cursor)
        } else {
            Input::Document(bytes)
        };
        let prepared = Prepared::read(conversion, input, &mut sorting, &b).map_err(named)?;
        let (out, summary) = prepared.emit(conversion, None).map_err(named)?;
        sorting.close()?;
        self.summary.replace(Some(summary));
        Ok(out)
    }
}
