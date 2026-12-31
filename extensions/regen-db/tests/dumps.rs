// SPDX-License-Identifier: Apache-2.0
#![cfg(any(feature = "sql-pg", feature = "sql-sqlite"))]
use regen_core::NeverCancel;
use regen_db::{
    Budget, Limits,
    dump::{self, Engine, ReadDump, ReadOptions},
    json::Json,
};
use std::{
    io::Write as _,
    process::{Command, Stdio},
};
type Test = Result<(), Box<dyn std::error::Error>>;
fn budget() -> regen_db::Result<Budget<'static>> {
    Budget::new(Limits::default(), &NeverCancel)
}
fn read(e: Engine, s: &[u8]) -> regen_db::Result<ReadDump> {
    dump::read(e, s, ReadOptions::default(), &budget()?)
}
fn roundtrip(e: Engine, d: &ReadDump) -> Result<String, Box<dyn std::error::Error>> {
    let s = dump::write(e, &d.snapshot, &budget()?)?;
    let r = read(e, s.as_bytes())?;
    assert!(r.omitted.is_empty());
    assert_eq!(r.snapshot.schema.value, d.snapshot.schema.value);
    assert_eq!(r.snapshot.rows, d.snapshot.rows);
    Ok(s)
}
fn native(e: Engine, fixture: &[u8], name: &str) -> Test {
    let mut snapshot = read(e, fixture)?;
    if name == "sqlite" {
        // The shell's .dump loses this suffix. Supply the original typed cell to the writer.
        let rows = snapshot
            .snapshot
            .rows
            .get_mut(&regen_db::table_id("main", "nul_text")?)
            .ok_or("missing NUL population")?;
        assert_eq!(
            rows.as_slice(),
            &[Json::Array(vec![Json::object([
                ("t", Json::string("text")),
                ("v", Json::string("before")),
            ])])]
        );
        *rows.first_mut().ok_or("missing NUL row")? = Json::Array(vec![Json::object([
            ("t", Json::string("text")),
            ("v", Json::string("before\0after")),
        ])]);
    }
    let out = roundtrip(e, &snapshot)?;
    let mut command = Command::new("python3");
    command
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/dumps/engines.py"
        ))
        .arg(name);
    if name == "pg-zeros" {
        command
            .arg("--source-sql")
            .arg(std::str::from_utf8(fixture)?);
    }
    let mut child = command.stdin(Stdio::piped()).spawn()?;
    let write = child
        .stdin
        .take()
        .ok_or("missing child stdin")?
        .write_all(out.as_bytes());
    let result = child.wait()?;
    assert!(result.success(), "native {name}: {result}");
    write?;
    Ok(())
}
#[cfg(feature = "sql-sqlite")]
#[test]
#[ignore = "requires python3 and sqlite3; run explicitly for native comparison"]
fn sqlite_engine_capture() -> Test {
    native(Engine::Sqlite, include_bytes!("dumps/sqlite.sql"), "sqlite")
}
#[cfg(feature = "sql-pg")]
#[test]
#[ignore = "requires python3, pg_dump, psql, postgres and initdb; run explicitly for native comparison"]
fn pg_engine_capture() -> Test {
    for (name, fixture) in [
        ("pg-copy", include_bytes!("dumps/pg-copy.sql").as_slice()),
        (
            "pg-inserts",
            include_bytes!("dumps/pg-inserts.sql").as_slice(),
        ),
        (
            "pg-columns",
            include_bytes!("dumps/pg-columns.sql").as_slice(),
        ),
        (
            "pg-zeros",
            b"CREATE TABLE zeros(id integer, f real, d double precision);\
            INSERT INTO zeros VALUES(1,-0,-0),(2,-0.0,-0.0),(3,-0e0,-0e0),\
            (4,-.000E-03,-00.e+1),(5,'-0','-0'),(6,-0.01,-1e-2);",
        ),
    ] {
        native(Engine::Postgres, fixture, name)?;
    }
    Ok(())
}
#[cfg(feature = "sql-pg")]
#[test]
fn pg_reference_rows_follow_the_loaded_spelling() -> Test {
    let mut base = read(Engine::Postgres, include_bytes!("dumps/pg-copy.sql"))?;
    let id = regen_db::table_id("public", "all types")?;
    let real = base
        .snapshot
        .rows
        .get_mut(&id)
        .and_then(|rows| {
            rows.iter_mut().find_map(|r| {
                let Json::Array(cells) = r else { return None };
                cells.get_mut(5).filter(|v| v.get("bits").is_ok())
            })
        })
        .ok_or("missing signed zero")?;
    assert_eq!(real.get("bits")?.as_str()?, "80000000");
    *real = Json::object([
        ("t", Json::string("float")),
        ("width", Json::Integer(32)),
        ("bits", Json::string("00000000")),
    ]);
    assert!(
        base.snapshot
            .rows
            .get(&regen_db::table_id("public", "child")?)
            .is_some_and(Vec::is_empty)
    );
    for f in [
        include_bytes!("dumps/pg-inserts.sql").as_slice(),
        include_bytes!("dumps/pg-columns.sql").as_slice(),
    ] {
        let r = read(Engine::Postgres, f)?;
        assert_eq!(base.snapshot.schema.value, r.snapshot.schema.value);
        assert_eq!(base.snapshot.rows, r.snapshot.rows);
    }
    for k in [
        "session",
        "owner",
        "grant",
        "sequence_position",
        "sequence",
        "index",
        "view",
        "directive",
        "comment",
        "function",
        "rule",
        "table",
    ] {
        assert!(base.omitted.contains_key(k), "{k}");
    }
    Ok(())
}
#[test]
fn comments_after_exponents_are_not_literal_bytes() -> Test {
    let sql =
        b"CREATE TABLE t(a REAL,b REAL);INSERT INTO t VALUES(-1.5E+2/* user's ; */,2e-3-- ; '\n);";
    for engine in [
        #[cfg(feature = "sql-pg")]
        Engine::Postgres,
        #[cfg(feature = "sql-sqlite")]
        Engine::Sqlite,
    ] {
        let d = read(engine, sql)?;
        assert_eq!(d.omitted.get("comment"), Some(&2));
        let fields: Vec<_> = d
            .spans
            .values()
            .flatten()
            .flatten()
            .map(|s| sql.get(s.clone()))
            .collect();
        assert_eq!(
            fields,
            [Some(b"-1.5E+2".as_slice()), Some(b"2e-3".as_slice())]
        );
    }
    Ok(())
}

#[cfg(feature = "sql-sqlite")]
#[test]
fn sqlite_numeral_comment_does_not_insert() -> Test {
    let d = read(
        Engine::Sqlite,
        include_bytes!("dumps/sqlite-numeral-comment.sql"),
    )?;
    assert_eq!(
        d.snapshot.rows.get(&regen_db::table_id("main", "t")?),
        Some(&vec![])
    );
    Ok(())
}

#[cfg(feature = "sql-sqlite")]
#[test]
fn sqlite_numeral_comment_apostrophe_preserves_inserts() -> Test {
    let sql = include_bytes!("dumps/sqlite-numeral-apostrophe.sql");
    let d = read(Engine::Sqlite, sql)?;
    let rows = d
        .spans
        .get(&regen_db::table_id("main", "t")?)
        .ok_or("missing t")?;
    let fields: Vec<_> = rows.iter().flatten().map(|s| sql.get(s.clone())).collect();
    assert_eq!(fields, [Some(b"41".as_slice()), Some(b"42".as_slice())]);
    Ok(())
}

#[cfg(feature = "sql-sqlite")]
#[test]
fn sqlite_dump_binds_keys_to_declaration_spelling() -> Test {
    let source = br#"CREATE TABLE Child(Ref INT, Site TEXT,
        FOREIGN KEY(ref, SITE) REFERENCES "parent"(id, site) not deferrable);
        CREATE TABLE Parent(Id INT, Site TEXT, PRIMARY KEY("ID", site)) STRICT;
        INSERT INTO MAIN.parent(site, id) VALUES('west',7);
        INSERT INTO Child VALUES(7,'west');"#;
    let strict = ReadOptions {
        strict: true,
        ..ReadOptions::default()
    };
    let dump = dump::read(Engine::Sqlite, source, strict, &budget()?)?;
    let [child, parent] = dump.snapshot.schema.tables()? else {
        return Err("missing SQLite relation".into());
    };
    let [fk] = child.get("constraints")?.as_array()? else {
        return Err("missing SQLite foreign key".into());
    };
    assert_eq!(fk.get("referenced_table")?.as_str()?, "Parent");
    assert_eq!(
        fk.get("columns")?.as_array()?,
        [Json::string("Ref"), Json::string("Site")]
    );
    assert_eq!(
        fk.get("referenced_columns")?.as_array()?,
        [Json::string("Id"), Json::string("Site")]
    );
    for column in parent.get("columns")?.as_array()? {
        assert!(!column.get("nullable")?.as_bool()?);
    }
    let spans = dump
        .spans
        .get(&regen_db::table_id("main", "Parent")?)
        .ok_or("lost table spelling")?;
    let fields: Vec<_> = spans
        .iter()
        .flatten()
        .map(|s| source.get(s.clone()))
        .collect();
    assert_eq!(fields, [Some(b"7".as_slice()), Some(b"'west'".as_slice())]);
    roundtrip(Engine::Sqlite, &dump)?;
    Ok(())
}

#[cfg(feature = "sql-sqlite")]
#[test]
fn sqlite_load_order_matches_for_snapshots_memory_and_spilled_runs() -> Test {
    use dump::{Collector, Order, SqlSink};
    use regen_db::sort::{Scratch, Sorter};

    // The parent refers to itself. Two child columns depend on it, and
    // the two cyclic tables must follow the ready tables in name order.
    let mut sql = String::from(
        "CREATE TABLE a(ref INTEGER REFERENCES b(id));
         CREATE TABLE b(id INTEGER PRIMARY KEY, l INTEGER REFERENCES z(id), r INTEGER REFERENCES z(id));
         CREATE TABLE c(id INTEGER PRIMARY KEY, d INTEGER REFERENCES d(id));
         CREATE TABLE d(id INTEGER PRIMARY KEY, c INTEGER REFERENCES c(id));
         CREATE TABLE empty(v TEXT);
         CREATE TABLE z(id INTEGER PRIMARY KEY, prev INTEGER REFERENCES z(id));
         INSERT INTO d VALUES(1,NULL);
         INSERT INTO c VALUES(1,NULL);
         INSERT INTO b VALUES(2,1,1),(10,1,1);
         INSERT INTO z VALUES(1,NULL);",
    );
    sql.push_str(&"INSERT INTO a VALUES(2),(10);".repeat(64));
    let limits = Limits {
        sort_run_bytes: 512,
        sort_fan_in: 3,
        ..Limits::default()
    };
    let b = Budget::new(limits, &NeverCancel)?;
    let engine = Engine::Sqlite;
    let source = read(engine, sql.as_bytes())?;
    let expected = dump::write(engine, &source.snapshot, &b)?;
    let (ddl, inserts) = expected.split_once("INSERT INTO").ok_or("no inserts")?;
    let names = |s: &str| {
        s.lines()
            .filter_map(|line| line.split('"').nth(1).map(str::to_owned))
            .collect::<Vec<_>>()
    };
    assert_eq!(names(ddl), ["empty", "z", "b", "a", "c", "d"]);
    let mut blocks = names(inserts);
    blocks.dedup();
    assert_eq!(blocks, ["z", "b", "a", "c", "d"]);
    assert_eq!(
        inserts.matches("INSERT INTO \"a\" VALUES (10);").count(),
        64
    );
    assert_eq!(inserts.matches("INSERT INTO \"a\" VALUES (2);").count(), 64);
    assert!(inserts.rfind("\"a\" VALUES (10)") < inserts.find("\"a\" VALUES (2)"));

    for spill in [false, true] {
        let mut scratch = if spill {
            Some(Scratch::create_private(
                &std::env::temp_dir(),
                "sqlite-order",
                limits.spool_bytes,
            )?)
        } else {
            None
        };
        let sorter = match scratch.as_mut() {
            Some(s) => Sorter::spilling(s, &b)?,
            None => Sorter::in_memory(&b, 1 << 20),
        };
        let mut rows = Collector::new(sorter, Order::Names, &b);
        let scanned = dump::scan(
            engine,
            sql.as_bytes(),
            ReadOptions::default(),
            &b,
            &mut |table, row, _, _| rows.push(table, &row),
        )?;
        let mut output = Vec::new();
        let mut sink = SqlSink::streaming(engine, &scanned.schema, &b, &mut output)?;
        rows.drain(&scanned.schema, &mut sink)?;
        sink.finish_stream()?;
        assert_eq!(String::from_utf8(output)?, expected);
        if let Some(scratch) = scratch {
            assert_eq!(scratch.live_bytes(), 0);
            scratch.close()?;
        }
    }
    Ok(())
}

#[cfg(feature = "sql-sqlite")]
#[test]
fn sqlite_name_matching_preserves_exclusions_and_rejects_ambiguity() -> Test {
    let source = b"CREATE TABLE Skip(id TEXT COLLATE NOCASE PRIMARY KEY);
        INSERT INTO SKIP VALUES('a'),('b');
        CREATE TABLE Kept(ref TEXT REFERENCES skip(ID));";
    let dump = read(Engine::Sqlite, source)?;
    let excluded = dump
        .excluded
        .get(&("main".into(), "Skip".into()))
        .ok_or("lost excluded table")?;
    assert_eq!(
        (excluded.class, excluded.rows),
        ("unsupported_schema_object", 2)
    );
    assert_eq!(dump.omitted.get("foreign_key"), Some(&1));
    for sql in [
        "CREATE TABLE t(id,ID);",
        "CREATE TABLE t(id); CREATE TABLE T(a);",
        "CREATE TABLE t(id,other); INSERT INTO t(id,ID) VALUES(1,2);",
    ] {
        let err = read(Engine::Sqlite, sql.as_bytes())
            .err()
            .ok_or("ambiguous SQLite name accepted")?;
        assert!(err.message.contains("duplicate"), "{err}");
    }
    let distinct = read(
        Engine::Sqlite,
        "CREATE TABLE ä(c,CÖ,Cö); CREATE TABLE Ä(x);".as_bytes(),
    )?;
    assert_eq!(distinct.snapshot.schema.tables()?.len(), 2);
    roundtrip(Engine::Sqlite, &distinct)?;
    Ok(())
}

#[cfg(feature = "sql-pg")]
#[test]
fn pg_quoted_names_remain_distinct() -> Test {
    let sql = br#"CREATE TABLE t(id integer PRIMARY KEY, "ID" integer UNIQUE);
        CREATE TABLE "T"(r integer REFERENCES t("ID"));
        INSERT INTO t("ID",id) VALUES(1,2);"#;
    let dump = read(Engine::Postgres, sql)?;
    let [child, _] = dump.snapshot.schema.tables()? else {
        return Err("case-distinct PostgreSQL tables conflated".into());
    };
    let [fk] = child.get("constraints")?.as_array()? else {
        return Err("missing PostgreSQL foreign key".into());
    };
    assert_eq!(
        fk.get("referenced_columns")?.as_array()?,
        [Json::string("ID")]
    );
    roundtrip(Engine::Postgres, &dump)?;
    Ok(())
}

#[cfg(feature = "sql-sqlite")]
#[test]
fn sqlite_omissions() -> Test {
    let e = Engine::Sqlite;
    let r = read(e, include_bytes!("dumps/sqlite.sql"))?;
    for k in ["session", "transaction", "index", "view", "trigger"] {
        assert!(r.omitted.contains_key(k), "{k}");
    }
    assert_eq!(r.omitted.get("trigger"), Some(&1));
    assert_eq!(r.omitted.get("statistics"), Some(&4));
    assert_eq!(r.omitted.get("virtual_table"), Some(&1));
    for (name, class, count) in [
        ("bounds", "virtual_table", 0),
        ("sqlite_stat1", "statistics", 1),
        ("sqlite_stat4", "statistics", 1),
    ] {
        let excluded = r
            .excluded
            .get(&("main".into(), name.into()))
            .ok_or("missing omission")?;
        assert_eq!((excluded.class, excluded.rows), (class, count));
    }
    let seq = read(e, b"CREATE TABLE kept(x); CREATE TABLE IF NOT EXISTS sqlite_sequence(name,seq); DELETE FROM sqlite_sequence; INSERT INTO sqlite_sequence VALUES('a',11);")?;
    let table = seq
        .excluded
        .get(&("main".into(), "sqlite_sequence".into()))
        .ok_or("missing sequence")?;
    assert_eq!((table.class, table.rows), ("sequence_position", 1));
    assert!(
        !seq.snapshot
            .rows
            .contains_key(&regen_db::table_id("main", "sqlite_sequence")?)
    );
    assert!(
        r.snapshot
            .rows
            .get(&regen_db::table_id("main", "log")?)
            .is_some_and(Vec::is_empty)
    );
    let catalog = b"INSERT INTO sqlite_schema(type,name,tbl_name,rootpage,sql) VALUES('table','bounds','bounds',0,'CREATE VIRTUAL TABLE bounds USING rtree(id,lo,hi)');";
    let strict = ReadOptions {
        strict: true,
        ..Default::default()
    };
    let err = dump::read(e, catalog, strict, &budget()?)
        .err()
        .ok_or("virtual table accepted")?;
    assert_eq!(err.offset, Some(0));
    assert!(err.message.contains("virtual_table"));
    let unknown = b"VACUUM; create table t(a);";
    assert_eq!(read(e, unknown)?.omitted.get("other"), Some(&1));
    assert_eq!(
        dump::read(
            e,
            unknown,
            ReadOptions {
                strict: true,
                ..ReadOptions::default()
            },
            &budget()?
        )
        .err()
        .ok_or("expected strict refusal")?
        .offset,
        Some(0)
    );
    Ok(())
}
#[cfg(feature = "sql-pg")]
#[test]
fn copy_fields_column_order_and_refusals() -> Test {
    let engine = Engine::Postgres;
    let s = b"CREATE TABLE t(a text,b text);COPY t(b,a) FROM stdin;\n\\\\N\t\n\\.\n";
    let r = read(engine, s)?;
    let spans = r.spans.values().flatten().next().ok_or("missing spans")?;
    let [a, b] = spans.as_slice() else {
        return Err("wrong span count".into());
    };
    assert_eq!(s.get(a.clone()), Some(b"".as_slice()));
    assert_eq!(s.get(b.clone()), Some(b"\\\\N".as_slice()));
    for (s, n) in [
        (b"-- a\xff".as_slice(), 4),
        (b"CREATE TABLE t(a text);INSERT INTO t VALUES ('A\0B');", 47),
        (
            b"CREATE TABLE t(a text);COPY t(a) FROM stdin;\n\\000\n\\.\n",
            45,
        ),
    ] {
        assert_eq!(
            read(engine, s)
                .err()
                .ok_or("expected located refusal")?
                .offset,
            Some(n)
        );
    }
    Ok(())
}
fn text_property(e: Engine, pg: bool) -> Test {
    let schema=b"CREATE TABLE \"a; weird\"\"name\"(v TEXT); INSERT INTO \"a; weird\"\"name\" VALUES ('x');";
    let mut r = read(e, schema)?;
    let rows = r.snapshot.rows.values_mut().next().ok_or("missing table")?;
    rows.clear();
    let alphabet = [
        '\'', '"', '\\', ';', 'N', '.', '\t', '\n', '\r', '🐇', 'a', '\0',
    ];
    for a in alphabet {
        for b in alphabet {
            for c in alphabet {
                let s = String::from_iter([a, b, c]);
                if pg && s.contains('\0') {
                    continue;
                }
                rows.push(Json::Array(vec![Json::object([
                    ("t", Json::string("text")),
                    ("v", Json::string(s)),
                ])]));
            }
        }
    }
    let b = budget()?;
    let mut original = rows
        .iter()
        .map(|r| r.canonical(b.limits.encoded_row_bytes))
        .collect::<regen_db::Result<Vec<_>>>()?;
    original.sort();
    let text = dump::write(e, &r.snapshot, &b)?;
    let decoded = read(e, text.as_bytes())?;
    let actual = decoded
        .snapshot
        .rows
        .values()
        .flatten()
        .map(|r| r.canonical(b.limits.encoded_row_bytes))
        .collect::<regen_db::Result<Vec<_>>>()?;
    assert_eq!(actual, original);
    if pg {
        r.snapshot
            .rows
            .values_mut()
            .next()
            .ok_or("missing table")?
            .push(Json::Array(vec![Json::object([
                ("t", Json::string("text")),
                ("v", Json::string("\0")),
            ])]));
        let err = dump::write(e, &r.snapshot, &b)
            .err()
            .ok_or("expected NUL refusal")?;
        assert!(err.message.contains("column v") && err.message.contains("NUL"));
    }
    Ok(())
}
#[cfg(feature = "sql-pg")]
#[test]
fn pg_literal_property() -> Test {
    text_property(Engine::Postgres, true)
}
#[cfg(feature = "sql-sqlite")]
#[test]
fn sqlite_literal_property() -> Test {
    text_property(Engine::Sqlite, false)
}

#[cfg(feature = "sql-pg")]
#[test]
fn typed_scalar_round_trips() -> Test {
    use std::fmt::Write as _;
    let mut sql = String::from(
        "CREATE TABLE t(b boolean,i2 smallint,i4 integer,i8 bigint,n numeric,f real,g double precision,s varchar(8),x bytea,u uuid,d date,ts timestamp,z timestamptz,j json,jb jsonb);\n",
    );
    for seed in 0..96_u32 {
        let bits = seed.wrapping_mul(2_654_435_761);
        let [_, _, hi, lo] = bits.to_be_bytes();
        let small = i16::from_be_bytes([hi, lo]);
        let int = i32::from_be_bytes(bits.to_be_bytes());
        let big = i64::from(int) * i64::from(u32::MAX);
        let day = seed % 28 + 1;
        let fraction = bits % 1_000_000;
        let date = format!("{:04}-02-{day:02}", seed + 1);
        let era = if seed % 2 == 0 { " BC" } else { "" };
        let ts = format!("{date} 23:59:58.{fraction:06}");
        let f = f32::from_bits(bits);
        let g = f64::from_bits(u64::from(bits) << 32 | u64::from(seed));
        writeln!(
            sql,
            "INSERT INTO t VALUES ({},{small},{int},{big},{int}.00,'{f}','{g}','🐇','\\x{bits:08x}','12345678-9abc-4def-8012-{seed:012x}','{date}{era}','{ts}{era}','{ts}-02:30{era}','{{\"x\":{int}, \"x\":null}}','[{{\"k\":{int}.000}},false,\"🐇\"]');",
            seed % 2 == 0
        )?;
    }
    roundtrip(Engine::Postgres, &read(Engine::Postgres, sql.as_bytes())?)?;
    Ok(())
}

#[cfg(feature = "sql-sqlite")]
#[test]
fn sorted_insert_spans_follow_cells() -> Test {
    let sql = b"CREATE TABLE t(a,b);INSERT INTO t(b,a) VALUES (X'ff',2),(unistr('a\\u000a'),1);";
    let r = read(Engine::Sqlite, sql)?;
    let got: Vec<_> = r
        .spans
        .values()
        .flatten()
        .map(|row| {
            row.iter()
                .filter_map(|s| sql.get(s.clone()))
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(
        got,
        vec![
            vec![b"1".as_slice(), b"unistr('a\\u000a')"],
            vec![b"2".as_slice(), b"X'ff'"]
        ]
    );
    Ok(())
}

#[cfg(feature = "sql-pg")]
#[test]
fn omitted_copy_does_not_contribute_sql_statements() -> Test {
    let sql = b"CREATE TABLE skipped(t interval);COPY skipped(t) FROM stdin;\nCREATE TABLE spurious(v text);\n\\.\nCREATE TABLE kept(v text);";
    let r = read(Engine::Postgres, sql)?;
    assert_eq!(r.omitted.get("table"), Some(&1));
    assert_eq!(r.omitted.get("copy"), Some(&1));
    let [table] = r.snapshot.schema.tables()? else {
        return Err("unexpected table inventory".into());
    };
    assert_eq!(table.get("table_name")?.as_str()?, "kept");
    Ok(())
}

#[cfg(feature = "sql-pg")]
#[test]
fn nonordinary_tables_and_types_are_counted() -> Test {
    for (column, tail, class) in [
        (
            "integer",
            "PARTITION BY RANGE (a)",
            "unsupported_schema_object",
        ),
        ("integer", "INHERITS (parent)", "unsupported_schema_object"),
        (
            "integer",
            "WITH (fillfactor='70')",
            "unsupported_schema_object",
        ),
        ("character(10)", "", "unsupported_type"),
        ("integer[]", "", "unsupported_type"),
    ] {
        let sql = format!(
            "CREATE TABLE skip(a {column}) {tail}; INSERT INTO skip(a) VALUES(NULL),(f(1,2)),('),('); INSERT INTO skip DEFAULT VALUES; COPY skip FROM stdin;\nrow1\nrow2\n\\.\nCREATE TABLE kept(a integer);"
        );
        let r = read(Engine::Postgres, sql.as_bytes())?;
        assert_eq!(r.omitted.get("table"), Some(&1), "{sql}");
        assert_eq!(r.omitted.get("insert"), Some(&2));
        assert_eq!(r.snapshot.schema.tables()?.len(), 1);
        let skipped = r
            .excluded
            .get(&("public".into(), "skip".into()))
            .ok_or("missing skip")?;
        assert_eq!((skipped.class, skipped.rows), (class, 6));
        assert_eq!(r.excluded.len(), 1);
        assert_eq!(
            dump::read(
                Engine::Postgres,
                sql.as_bytes(),
                ReadOptions {
                    strict: true,
                    ..Default::default()
                },
                &budget()?
            )
            .err()
            .ok_or("expected strict refusal")?
            .offset,
            Some(0)
        );
    }
    Ok(())
}

#[cfg(feature = "sql-pg")]
#[test]
fn incompatible_reader_settings_refuse_at_statement_start() -> Test {
    for setting in [
        "SET standard_conforming_strings = off",
        "SET SESSION client_encoding TO 'LATIN1'",
        "RESET client_encoding",
        "RESET \"standard_conforming_strings\"",
        "ReSeT ALL",
        "SELECT pg_catalog.set_config('standard_conforming_strings','off',false)",
        "SELECT set_config('client_encoding','WIN1252',true)",
    ] {
        for strict in [false, true] {
            let sql = format!("  {setting}; SELECT 'later';");
            let err = dump::read(
                Engine::Postgres,
                sql.as_bytes(),
                ReadOptions {
                    strict,
                    ..Default::default()
                },
                &budget()?,
            )
            .err()
            .ok_or("incompatible reading cannot continue")?;
            assert_eq!(err.offset, Some(2));
            assert!(err.message.contains("requires"), "{err}");
        }
    }
    Ok(())
}

fn refused_cell(e: Engine, decl: &str, cell: Json) -> Test {
    let mut r = read(e, format!("CREATE TABLE t(v {decl});").as_bytes())?;
    r.snapshot
        .rows
        .values_mut()
        .next()
        .ok_or("missing table")?
        .push(Json::Array(vec![cell]));
    let err = dump::write(e, &r.snapshot, &budget()?)
        .err()
        .ok_or("engine would convert cell")?;
    assert!(err.message.contains("\"t\" row 0 column v"), "{err}");
    Ok(())
}

#[cfg(feature = "sql-sqlite")]
#[test]
fn sqlite_writer_refuses_affinity_changes() -> Test {
    let tag = |t, v| Json::object([("t", Json::string(t)), ("v", Json::string(v))]);
    let real = Json::object([
        ("t", Json::string("float")),
        ("width", Json::Integer(64)),
        ("bits", Json::string("3ff0000000000000")),
    ]);
    for (ty, v) in [
        ("REAL", tag("int", "1")),
        ("TEXT", tag("int", "2")),
        ("TEXT", real.clone()),
        ("INTEGER", real.clone()),
        ("NUMERIC", real),
        ("INTEGER", tag("text", " 1e0 ")),
        ("REAL", tag("text", ".25")),
        ("NUMERIC", tag("text", "5")),
    ] {
        refused_cell(Engine::Sqlite, ty, v)?;
    }
    Ok(())
}

#[cfg(feature = "sql-pg")]
#[test]
fn pg_writer_refuses_non_native_decimal_scale() -> Test {
    let dec = Json::object([("c", Json::string("5")), ("e", Json::Integer(2))]);
    refused_cell(
        Engine::Postgres,
        "numeric",
        Json::object([
            ("t", Json::string("decimal")),
            ("c", Json::string("5")),
            ("e", Json::Integer(2)),
        ]),
    )?;
    refused_cell(
        Engine::Postgres,
        "jsonb",
        Json::object([
            ("t", Json::string("jsonb")),
            (
                "v",
                Json::object([
                    ("kind", Json::string("array")),
                    (
                        "value",
                        Json::Array(vec![Json::object([
                            ("kind", Json::string("decimal")),
                            ("value", dec),
                        ])]),
                    ),
                ]),
            ),
        ]),
    )
}

#[test]
fn quoted_names_and_json_strings() -> Test {
    for (e, pg) in [
        #[cfg(feature = "sql-pg")]
        (Engine::Postgres, true),
        #[cfg(feature = "sql-sqlite")]
        (Engine::Sqlite, false),
    ] {
        for a in [
            '\'', '"', '\\', ';', 'N', '.', '\t', '\n', '\r', '🐇', 'a', '\0',
        ] {
            let name = format!("a{a}z");
            let ident = format!("\"{}\"", name.replace('"', "\"\""));
            let table = if pg {
                format!("{ident}.{ident}")
            } else {
                ident.clone()
            };
            let value = serde_json::to_string(&name)?.replace('\'', "''");
            let (cols, vals) = if pg {
                (
                    format!("{ident} json,b jsonb"),
                    format!("'{value}','{value}'"),
                )
            } else {
                (format!("{ident} TEXT"), format!("'{value}'"))
            };
            let sql = format!(
                "CREATE TABLE {table}({cols});INSERT INTO {table} VALUES({vals}),({vals});"
            );
            if a == '\0' {
                assert!(read(e, sql.as_bytes()).is_err());
                continue;
            }
            let r = read(e, sql.as_bytes())?;
            roundtrip(e, &r)?;
            let table = r.snapshot.schema.tables()?.first().ok_or("missing table")?;
            assert_eq!(table.get("table_name")?.as_str()?, name);
            assert_eq!(
                table
                    .get("columns")?
                    .as_array()?
                    .first()
                    .ok_or("missing column")?
                    .get("name")?
                    .as_str()?,
                name
            );
            if pg {
                assert_eq!(table.get("schema_name")?.as_str()?, name);
            }
        }
    }
    Ok(())
}

#[test]
fn backslash_commands_are_dialect_specific() -> Test {
    for engine in [
        #[cfg(feature = "sql-pg")]
        Engine::Postgres,
        #[cfg(feature = "sql-sqlite")]
        Engine::Sqlite,
    ] {
        for (prefix, command) in [
            ("  ", "\\encoding LATIN1"),
            ("", "\\restrict_extra k"),
            ("SELECT '🐇' ", "\\unknown"),
            ("", "\\."),
        ] {
            let sql = format!("{prefix}{command}\n;");
            let err = read(engine, sql.as_bytes())
                .err()
                .ok_or("command accepted")?;
            assert_eq!(err.code, "invalid_dump");
            assert_eq!(err.offset, Some(prefix.len() as u64));
        }
    }
    #[cfg(feature = "sql-pg")]
    {
        let allowed = b"\\restrict Key\r\n\\unrestrict Key\n\\connect \"db\\name\"\nCREATE TABLE t(v integer);";
        let r = read(Engine::Postgres, allowed)?;
        assert_eq!(r.omitted.get("directive"), Some(&3));
        assert_eq!(r.snapshot.schema.tables()?.len(), 1);
        let prefix = "\\connect db ";
        let sql = format!("{prefix}\\encoding LATIN1\n");
        assert_eq!(
            read(Engine::Postgres, sql.as_bytes())
                .err()
                .ok_or("second command accepted")?
                .offset,
            Some(prefix.len() as u64)
        );
    }
    #[cfg(feature = "sql-sqlite")]
    assert_eq!(
        read(Engine::Sqlite, b" \\restrict Key\n")
            .err()
            .ok_or("SQLite directive accepted")?
            .offset,
        Some(1)
    );
    Ok(())
}

fn boundary<T>(exact: usize, run: impl Fn(usize) -> regen_db::Result<T>) -> Test {
    run(exact)?;
    assert_eq!(
        run(exact - 1)
            .err()
            .ok_or("one past the limit accepted")?
            .code,
        "limit_exceeded"
    );
    Ok(())
}

fn shared_limit(
    e: Engine,
    sql: &[u8],
    r: &ReadDump,
    exact: usize,
    limits: impl Fn(u64) -> Limits,
) -> Test {
    boundary(exact, |n| {
        dump::read(
            e,
            sql,
            ReadOptions::default(),
            &Budget::new(limits(n as u64), &NeverCancel)?,
        )
    })?;
    boundary(exact, |n| {
        dump::write(
            e,
            &r.snapshot,
            &Budget::new(limits(n as u64), &NeverCancel)?,
        )
    })
}

/// Writing checks each schema object against the limit; reading checks the whole schema
/// too, as every route does.
fn schema_boundaries(e: Engine, sql: &[u8], r: &ReadDump, key: usize) -> Test {
    let defaults = Limits::default();
    boundary(key, |schema_bytes| {
        dump::write(
            e,
            &r.snapshot,
            &Budget::new(
                Limits {
                    schema_bytes: schema_bytes as u64,
                    ..defaults
                },
                &NeverCancel,
            )?,
        )
    })?;
    let whole = r.snapshot.schema.value.canonical(u64::MAX)?.len();
    boundary(whole, |schema_bytes| {
        dump::read(
            e,
            sql,
            ReadOptions::default(),
            &Budget::new(
                Limits {
                    schema_bytes: schema_bytes as u64,
                    ..defaults
                },
                &NeverCancel,
            )?,
        )
    })
}

#[test]
fn dump_limit_boundaries() -> Test {
    let insert = "INSERT INTO long_table VALUES('abcd','xy'),('efgh','ij');";
    let sql = format!(
        "CREATE TABLE t(a text);CREATE TABLE long_table(a text,b text,CONSTRAINT uq UNIQUE(a));{insert}"
    );
    for e in [
        #[cfg(feature = "sql-pg")]
        Engine::Postgres,
        #[cfg(feature = "sql-sqlite")]
        Engine::Sqlite,
    ] {
        let sql = sql.as_bytes();
        let r = read(e, sql)?;
        let width = r
            .snapshot
            .rows
            .values()
            .flatten()
            .next()
            .ok_or("missing row")?
            .canonical(u64::MAX)?
            .len();
        let key = r
            .snapshot
            .schema
            .tables()?
            .first()
            .ok_or("missing long_table")?
            .get("constraints")?
            .as_array()?
            .first()
            .ok_or("missing constraint")?
            .canonical(u64::MAX)?
            .len();
        let defaults = Limits::default();
        shared_limit(e, sql, &r, 2, |tables| Limits { tables, ..defaults })?;
        shared_limit(e, sql, &r, 2, |columns| Limits {
            columns,
            ..defaults
        })?;
        shared_limit(e, sql, &r, 2, |rows| Limits { rows, ..defaults })?;
        shared_limit(e, sql, &r, 10, |identifier_bytes| Limits {
            identifier_bytes,
            ..defaults
        })?;
        shared_limit(e, sql, &r, 4, |decoded_cell_bytes| Limits {
            decoded_cell_bytes,
            ..defaults
        })?;
        shared_limit(e, sql, &r, width, |encoded_row_bytes| Limits {
            encoded_row_bytes,
            ..defaults
        })?;
        schema_boundaries(e, sql, &r, key)?;
        let statement = sql
            .split_inclusive(|&b| b == b';')
            .map(<[u8]>::len)
            .max()
            .ok_or("missing statement")?;
        let output = dump::write(e, &r.snapshot, &budget()?)?;
        let opts = ReadOptions::default();
        let b = budget()?;
        let limited = |limits| Budget::new(limits, &NeverCancel);
        boundary(sql.len(), |n| {
            let b = limited(Limits {
                input_resource_bytes: n as u64,
                ..defaults
            })?;
            dump::read(e, sql, opts, &b)
        })?;
        boundary(output.len(), |n| {
            let b = limited(Limits {
                output_bytes: n as u64,
                ..defaults
            })?;
            dump::write(e, &r.snapshot, &b)
        })?;
        boundary(statement, |statement_bytes| {
            dump::read(
                e,
                sql,
                ReadOptions {
                    statement_bytes,
                    ..opts
                },
                &b,
            )
        })?;
        boundary(4, |cells| {
            dump::read(e, sql, ReadOptions { cells, ..opts }, &b)
        })?;
    }
    Ok(())
}

#[cfg(feature = "sql-pg")]
#[test]
fn malformed_directive_refuses_before_the_statement_limit() -> Test {
    let mut sql = b"\\restrict 'unterminated\nCREATE TABLE t(v integer);\n".to_vec();
    sql.extend(b"INSERT INTO t VALUES (1);\n".repeat(3000));
    let options = ReadOptions {
        statement_bytes: 32,
        ..ReadOptions::default()
    };
    let error = dump::read(Engine::Postgres, &sql, options, &budget()?)
        .err()
        .ok_or("malformed directive accepted")?;
    assert_eq!(error.code, "invalid_dump");
    assert!(
        error
            .message
            .contains("unterminated psql directive argument")
    );
    Ok(())
}

#[cfg(feature = "sql-pg")]
#[test]
fn refill_keeps_absolute_spans_across_tuples_and_copy_lines() -> Test {
    struct Short<'a>(&'a [u8]);
    impl std::io::Read for Short<'_> {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            let n = out.len().min(7);
            self.0.read(out.split_at_mut(n).0)
        }
    }

    let mut sql = "CREATE TABLE t(v text, n integer);\nINSERT INTO t(n,v) VALUES ".to_owned();
    for i in 0..8000 {
        if i != 0 {
            sql.push(',');
        }
        sql.push_str("(1,/* comment */'x''Δ')");
    }
    sql.push_str(";\nCOPY t FROM stdin;\r\n");
    sql.push_str(&"x\\tΔ\t2\r\n".repeat(9000));
    sql.push_str("\\.\r\n");
    let opts = ReadOptions {
        statement_bytes: 64,
        ..Default::default()
    };
    let mut seen = 0;
    let mut previous = 0;
    let b = Budget::new(
        Limits {
            input_resource_bytes: 128,
            ..Default::default()
        },
        &NeverCancel,
    )?;
    let scanned = dump::scan_stream(
        Engine::Postgres,
        &mut Short(sql.as_bytes()),
        opts,
        &b,
        &mut |_, row, spans, n| {
            assert_eq!(seen, n);
            let span = spans.first().ok_or_else(regen_db::limit)?;
            assert!(span.start > previous);
            previous = span.end;
            let (literal, decoded) = if n < 8000 {
                ("'x''Δ'", "x'Δ")
            } else {
                ("x\\tΔ", "x\tΔ")
            };
            assert_eq!(sql.get(span.clone()), Some(literal));
            assert_eq!(
                row.as_array()?
                    .first()
                    .ok_or_else(regen_db::limit)?
                    .get("v")?
                    .as_str()?,
                decoded
            );
            seen += 1;
            Ok(())
        },
    )?;
    assert_eq!(seen, 17000);
    assert_eq!(scanned.omitted.get("comment"), Some(&8000));
    let offset = sql.len();
    for suffix in [
        "\0",
        "INSERT INTO t VALUES ('v',bad);",
        "COPY t FROM stdin;\nshort\n\\.\n",
    ] {
        let invalid = format!("{sql}{suffix}");
        let e = dump::scan_stream(
            Engine::Postgres,
            &mut Short(invalid.as_bytes()),
            opts,
            &b,
            &mut |_, _, _, _| Ok(()),
        )
        .err()
        .ok_or("invalid final row accepted")?;
        let at = suffix
            .find("bad")
            .or_else(|| suffix.find("short"))
            .unwrap_or(0);
        assert_eq!(e.offset, Some((offset + at) as u64));
    }
    Ok(())
}

#[cfg(feature = "sql-pg")]
#[test]
fn refill_does_not_expose_sql_in_split_quotes_or_comments() -> Test {
    for s in [
        "$tag$;DELETE FROM t;$tag$",
        "E'a\\';DELETE FROM t;'",
        "'a'';DELETE FROM t;'",
        "/* a /* ; */ ; */ 1",
        "1.2e-05",
    ] {
        for split in 0..=s.len() {
            let sql = format!("{}SELECT {s};", " ".repeat(65536 - 7 - split));
            let read = read(Engine::Postgres, sql.as_bytes())?;
            assert_eq!(read.omitted.get("select"), Some(&1));
            assert!(read.others.is_empty());
        }
    }
    let mut bytes = vec![b' '; 65535];
    bytes.extend_from_slice(&[0xe2, 0x82]);
    let e = read(Engine::Postgres, &bytes)
        .err()
        .ok_or("truncated scalar accepted")?;
    assert_eq!(e.offset, Some(65535));
    Ok(())
}

#[test]
fn statement_token_working_memory_boundary() -> Test {
    let b = budget()?;
    let b = b.with_reserved(b.working_bytes()? - 4096)?;
    let pairs = 4096 / size_of::<&str>() / 2;
    let values = format!("{}1", "1,".repeat(pairs - 1));
    for engine in [
        #[cfg(feature = "sql-pg")]
        Engine::Postgres,
        #[cfg(feature = "sql-sqlite")]
        Engine::Sqlite,
    ] {
        let read = |s: &str| dump::read(engine, s.as_bytes(), ReadOptions::default(), &b);
        assert_eq!(
            read(&format!("SELECT {values};"))?.omitted.get("select"),
            Some(&1)
        );
        let err = read(&format!("SELECT DISTINCT {values};"))
            .err()
            .ok_or("extra token accepted")?;
        assert_eq!(err.code, "limit_exceeded");
    }
    Ok(())
}

#[cfg(feature = "sql-pg")]
#[test]
fn pg_value_and_copy_limits() -> Test {
    let e = Engine::Postgres;
    let sql = b"CREATE TABLE t(n numeric, j jsonb);INSERT INTO t VALUES(1.23,'[[0]]');";
    let r = read(e, sql)?;
    shared_limit(e, sql, &r, 3, |coefficient_digits| Limits {
        coefficient_digits,
        ..Default::default()
    })?;
    shared_limit(e, sql, &r, 2, |exponent_abs| Limits {
        exponent_abs,
        ..Default::default()
    })?;
    shared_limit(e, sql, &r, 2, |depth| Limits {
        depth,
        ..Default::default()
    })?;
    let line = "x".repeat(48);
    let sql = format!("CREATE TABLE t(v text);COPY t FROM stdin;\n{line}\n\\.\n");
    let opts = |statement_bytes| ReadOptions {
        statement_bytes,
        ..Default::default()
    };
    assert_eq!(
        dump::read(e, sql.as_bytes(), opts(48), &budget()?)?
            .snapshot
            .rows
            .values()
            .flatten()
            .count(),
        1
    );
    let err = dump::read(e, sql.as_bytes(), opts(47), &budget()?)
        .err()
        .ok_or("long COPY line accepted")?;
    assert_eq!(err.code, "limit_exceeded");
    assert_eq!(err.offset, sql.find(&line).map(|p| p as u64));
    Ok(())
}

#[cfg(feature = "sql-pg")]
#[test]
fn pg_identifier_byte_boundary() -> Test {
    let e = Engine::Postgres;
    let name = format!("{}x", "é".repeat(31));
    for quote in ["", "\""] {
        let sql = |suffix| format!("CREATE TABLE t({quote}{name}{suffix}{quote} integer);");
        let mut r = read(e, sql("").as_bytes())?;
        assert!(dump::write(e, &r.snapshot, &budget()?)?.contains(&format!("\"{name}\"")));
        assert_eq!(
            read(e, sql("x").as_bytes())
                .err()
                .ok_or("long identifier read")?
                .code,
            "limit_exceeded"
        );
        // A caller can supply a snapshot without going through the SQL reader.
        let Json::Object(schema) = &mut r.snapshot.schema.value else {
            return Err("missing schema".into());
        };
        let Some(Json::Array(tables)) = schema.get_mut("tables") else {
            return Err("missing tables".into());
        };
        let Some(Json::Object(table)) = tables.first_mut() else {
            return Err("missing table".into());
        };
        let Some(Json::Array(columns)) = table.get_mut("columns") else {
            return Err("missing columns".into());
        };
        let Some(Json::Object(col)) = columns.first_mut() else {
            return Err("missing column".into());
        };
        col.insert("name".into(), Json::string(format!("{name}x")));
        let refused = dump::write(e, &r.snapshot, &budget()?)
            .err()
            .ok_or("long identifier written")?;
        assert_eq!(refused.code, "limit_exceeded");
        assert!(
            refused
                .message
                .contains("above 63, the most PostgreSQL keeps of a name"),
            "{}",
            refused.message
        );
    }
    Ok(())
}

#[test]
fn numeric_extremes_from_snapshot_bits() -> Test {
    for (e, small, ty) in [
        #[cfg(feature = "sql-pg")]
        (Engine::Postgres, true, "real"),
        #[cfg(feature = "sql-pg")]
        (Engine::Postgres, false, "double precision"),
        #[cfg(feature = "sql-sqlite")]
        (Engine::Sqlite, false, "BLOB"),
    ] {
        let mut r = read(e, format!("CREATE TABLE t(v {ty});").as_bytes())?;
        let rows = r.snapshot.rows.values_mut().next().ok_or("missing table")?;
        for bits in if small {
            &[
                "00000001", "00800000", "7f7fffff", "ff7fffff", "80000000", "7fc00000",
            ][..]
        } else {
            &[
                "0000000000000001",
                "0010000000000000",
                "7fefffffffffffff",
                "ffefffffffffffff",
                "8000000000000000",
            ][..]
        } {
            rows.push(Json::Array(vec![Json::object([
                ("t", Json::string("float")),
                ("width", Json::Integer(if small { 32 } else { 64 })),
                ("bits", Json::string(*bits)),
            ])]));
        }
        if ty == "BLOB" {
            for i in [i64::MIN, i64::MAX] {
                rows.push(Json::Array(vec![Json::object([
                    ("t", Json::string("int")),
                    ("v", Json::string(i.to_string())),
                ])]));
            }
        }
        let mut keyed = rows
            .drain(..)
            .map(|row| Ok((row.canonical(4096)?, row)))
            .collect::<regen_db::Result<Vec<_>>>()?;
        keyed.sort_by(|a, b| a.0.cmp(&b.0));
        rows.extend(keyed.into_iter().map(|(_, row)| row));
        roundtrip(e, &r)?;
    }
    Ok(())
}

/// Rows stream through the extension's merge sorter: with a run allowance far below the
/// rows, they are spilled to scratch runs and merged, and the dump written from the sorted
/// stream equals the dump written from rows held in memory. The scratch directory is gone
/// afterwards.
#[cfg(all(feature = "sql-pg", feature = "sql-sqlite"))]
#[test]
fn spilled_rows_write_the_dump_rows_in_memory_write() -> Test {
    use dump::{Collector, Order, SqlSink};
    use regen_core::capacity::SiteCapacity;
    use std::fmt::Write as _;
    let limits = Limits {
        sort_run_bytes: 64 << 10,
        ..Limits::offline_dump(&SiteCapacity::BoundedV1.limits())?
    };
    let b = Budget::offline(limits, &NeverCancel)?;
    let mut sql = String::from(
        "CREATE TABLE b(v integer, w text);\nCREATE TABLE a(v integer);\nCOPY b (v, w) FROM stdin;\n",
    );
    for i in 0..20_000u32 {
        writeln!(sql, "{}\tx{}", (i * 7919) % 1000, i % 13)?;
    }
    sql.push_str("\\.\nCOPY a (v) FROM stdin;\n");
    for i in 0..5_000u32 {
        writeln!(sql, "{}", 5000 - i)?;
    }
    sql.push_str("\\.\n");
    let expected = dump::write(
        Engine::Postgres,
        &dump::read(
            Engine::Postgres,
            sql.as_bytes(),
            ReadOptions::within(&b, false),
            &b,
        )?
        .snapshot,
        &b,
    )?;
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(format!("dump-spill-{}", std::process::id()));
    std::fs::create_dir_all(directory.parent().ok_or("parent")?)?;
    {
        let mut scratch = regen_db::sort::Scratch::create(&directory)?;
        let sorter = regen_db::sort::Sorter::spilling(&mut scratch, &b)?;
        let mut rows = Collector::new(sorter, Order::Names, &b);
        let scanned = dump::scan(
            Engine::Postgres,
            sql.as_bytes(),
            ReadOptions::within(&b, false),
            &b,
            &mut |table, row, _, _| rows.push(table, &row),
        )?;
        let mut sink = SqlSink::new(Engine::Postgres, &scanned.schema, &b)?;
        rows.drain(&scanned.schema, &mut sink)?;
        assert_eq!(sink.finish()?, expected);
        assert_eq!(scratch.live_bytes(), 0);
    }
    assert!(!directory.exists());
    Ok(())
}
/// The static guarantee that replaces measuring an inverse: at each capacity, every input
/// limit is at least the matching output limit, so a written file is admitted back.
#[cfg(all(feature = "sql-pg", feature = "sql-sqlite"))]
#[test]
fn input_limits_admit_what_the_outputs_may_write() -> Test {
    use regen_core::capacity::SiteCapacity;
    for capacity in SiteCapacity::ALL {
        let l = Limits::offline_dump(&capacity.limits())?;
        let b = Budget::offline(l, &NeverCancel)?;
        assert!(
            l.input_resource_bytes >= l.output_bytes,
            "{}",
            capacity.name()
        );
        assert!(ReadOptions::within(&b, false).statement_bytes as u64 >= 2 * l.encoded_row_bytes);
    }
    Ok(())
}
/// Each dump limit refuses where it is exceeded, naming itself and its value, and admits its
/// boundary. The budget is the bounded capacity's with one limit narrowed at a time.
#[cfg(all(feature = "sql-pg", feature = "sql-sqlite"))]
#[test]
fn dump_limits_are_named_where_exceeded() -> Test {
    use regen_core::capacity::SiteCapacity;
    let base = Limits::offline_dump(&SiteCapacity::BoundedV1.limits())?;
    let check = |limits: Limits, within: &[u8], past: &[u8], named: &str| -> Test {
        let b = Budget::offline(limits, &NeverCancel)?;
        let options = ReadOptions::within(&b, false);
        dump::read(Engine::Postgres, within, options, &b)?;
        let refused = dump::read(Engine::Postgres, past, options, &b)
            .err()
            .ok_or(named.to_owned())?;
        assert!(
            refused.message.starts_with("SQL dump conversion: ")
                && refused.message.contains(&format!("{named} above"))
                && refused.message.contains("under --capacity bounded"),
            "{named}: {}",
            refused.message
        );
        Ok(())
    };
    let sql = |values: &str| format!("CREATE TABLE t(v text); INSERT INTO t VALUES {values};");
    let input = sql("('x')");
    check(
        Limits {
            input_resource_bytes: input.len() as u64,
            ..base
        },
        input.as_bytes(),
        sql("('xx')").as_bytes(),
        "input file bytes",
    )?;
    check(
        Limits {
            decoded_cell_bytes: 10,
            ..base
        },
        sql(&format!("('{}')", "x".repeat(10))).as_bytes(),
        sql(&format!("('{}')", "x".repeat(11))).as_bytes(),
        "decoded bytes of one cell",
    )?;
    let row = |n: usize| format!("[{{\"t\":\"text\",\"v\":\"{}\"}}]\n", "x".repeat(n)).len() as u64;
    check(
        Limits {
            encoded_row_bytes: row(100),
            ..base
        },
        sql(&format!("('{}')", "x".repeat(100))).as_bytes(),
        sql(&format!("('{}')", "x".repeat(101))).as_bytes(),
        "encoded bytes of one row",
    )?;
    // DDL still has a statement ceiling; a VALUES list is bounded tuple by tuple.
    let statement = usize::try_from(2 * row(100) + 65_536)?;
    let ddl = |n: usize| format!("SELECT{}1;", " ".repeat(n - 8));
    check(
        Limits {
            encoded_row_bytes: row(100),
            ..base
        },
        ddl(statement).as_bytes(),
        ddl(statement + 1).as_bytes(),
        "bytes of one statement or COPY line",
    )?;
    check(
        Limits { tables: 1, ..base },
        b"CREATE TABLE a(v text);",
        b"CREATE TABLE a(v text); CREATE TABLE b(v text);",
        "tables",
    )?;
    // Rows of an excluded table are counted, not retained.
    let excluded = |n: usize| {
        format!(
            "CREATE TABLE p(v character(3)); INSERT INTO p VALUES {};",
            vec!["('a')"; n].join(",")
        )
    };
    check(
        Limits { rows: 2, ..base },
        excluded(2).as_bytes(),
        excluded(3).as_bytes(),
        "rows",
    )?;
    Ok(())
}
/// Each writer bounds its output and names it, admitting the exact length it writes.
#[cfg(all(feature = "sql-pg", feature = "sql-sqlite"))]
#[test]
fn dump_writers_name_their_output_limit() -> Test {
    use dump::rows;
    use regen_core::capacity::SiteCapacity;
    let base = Limits::offline_dump(&SiteCapacity::BoundedV1.limits())?;
    let b = Budget::offline(base, &NeverCancel)?;
    let read = dump::read(
        Engine::Postgres,
        b"CREATE TABLE t(v text); INSERT INTO t VALUES ('x');",
        ReadOptions::within(&b, false),
        &b,
    )?
    .snapshot;
    let write = |named: &str, at: &Budget<'_>| -> regen_db::Result<u64> {
        Ok(match named {
            "the SQL dump" => dump::write(Engine::Postgres, &read, at)?.len(),
            "the plain rows" => rows::plain(&read, true, at)?.0.len(),
            _ => rows::typed(&read, at)?.len(),
        } as u64)
    };
    for named in ["the SQL dump", "the plain rows", "the typed JSON"] {
        let length = write(named, &b)?;
        let at = Budget::offline(
            Limits {
                output_bytes: length,
                ..base
            },
            &NeverCancel,
        )?;
        let past = Budget::offline(
            Limits {
                output_bytes: length - 1,
                ..base
            },
            &NeverCancel,
        )?;
        assert_eq!(write(named, &at)?, length);
        let message = write(named, &past).err().ok_or(named)?.message;
        assert!(
            message.contains(&format!("at least {length} output bytes needed")),
            "{message}"
        );
        assert!(
            message.starts_with(&format!(
                "SQL dump conversion: output file bytes of {named} above {} bytes",
                length - 1
            )),
            "{message}"
        );
    }
    Ok(())
}

/// One row's decoded content is shared by its cells: two JSONB values that each fit refuse
/// together, named as the row's decoded content. A value's charge is what it decodes to, so
/// a value spelled with escapes costs what the same value spelled plainly costs.
#[cfg(feature = "sql-pg")]
#[test]
fn a_row_charges_its_decoded_content_whatever_the_spelling() -> Test {
    let limits = Limits {
        decoded_cell_bytes: 4096,
        ..Limits::default()
    };
    let b = Budget::new(limits, &NeverCancel)?;
    // Nine nodes of 1024 bytes: within 16384 bytes once, not twice.
    let cell = "[null,null,null,null,null,null,null,null]";
    let one =
        format!("CREATE TABLE t(a jsonb, b jsonb);\nCOPY t (a, b) FROM stdin;\n{cell}\t\\N\n\\.\n");
    let two = format!(
        "CREATE TABLE t(a jsonb, b jsonb);\nCOPY t (a, b) FROM stdin;\n{cell}\t{cell}\n\\.\n"
    );
    dump::read(Engine::Postgres, one.as_bytes(), ReadOptions::default(), &b)?;
    let refused = dump::read(Engine::Postgres, two.as_bytes(), ReadOptions::default(), &b)
        .err()
        .ok_or("a row above its decoded content was read")?;
    assert_eq!(refused.code, "limit_exceeded");
    assert!(
        refused
            .message
            .contains("table t row 0 column b: decoded content of one row")
            && refused.message.contains("above 16384 bytes"),
        "{}",
        refused.message
    );
    // Thirteen nodes and 3072 bytes of string are exactly 16384, plainly or with escapes;
    // one byte more is refused either way.
    let read = |text: &str| {
        let sql = format!(
            "CREATE TABLE t(a jsonb);\nCOPY t (a) FROM stdin;\n[{}\"{text}\"]\n\\.\n",
            "null,".repeat(11)
        );
        dump::read(Engine::Postgres, sql.as_bytes(), ReadOptions::default(), &b)
    };
    let plain = "s".repeat(3072);
    let escaped = format!("{}{}", "\\\\u0073".repeat(100), "s".repeat(2972));
    read(&plain)?;
    read(&escaped)?;
    for past in [format!("{plain}s"), format!("{escaped}s")] {
        assert!(
            read(&past)
                .err()
                .ok_or("one byte past the row's decoded content was read")?
                .message
                .contains("decoded content of one row")
        );
    }
    Ok(())
}

/// A multi-row INSERT is read one tuple at a time: more tuples than the statement's tokens
/// could hold in working memory are read, and every row arrives.
#[test]
fn a_multi_row_insert_keeps_one_tuple_at_a_time() -> Test {
    let b = budget()?;
    let b = b.with_reserved(b.working_bytes()? - 4096)?;
    let tuples = 4096 / size_of::<&str>();
    let sql = format!(
        "CREATE TABLE t(v integer); INSERT INTO t VALUES {};",
        vec!["(0)"; tuples].join(",")
    );
    for engine in [
        #[cfg(feature = "sql-pg")]
        Engine::Postgres,
        #[cfg(feature = "sql-sqlite")]
        Engine::Sqlite,
    ] {
        let read = dump::read(engine, sql.as_bytes(), ReadOptions::default(), &b)?;
        assert_eq!(read.snapshot.rows.values().flatten().count(), tuples);
        // What follows the last tuple is still checked.
        let trailing = format!("{} ON CONFLICT DO NOTHING;", sql.trim_end_matches(';'));
        assert!(dump::read(engine, trailing.as_bytes(), ReadOptions::default(), &b).is_err());
    }
    Ok(())
}
