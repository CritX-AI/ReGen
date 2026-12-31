// SPDX-License-Identifier: Apache-2.0
use super::{Json as J, Result, Tokens, bad};

pub(super) fn affinity(declared: &str, strict: bool) -> &'static str {
    let t = declared.to_ascii_uppercase();
    if t.contains("INT") {
        "INTEGER"
    } else if ["CHAR", "CLOB", "TEXT"].iter().any(|s| t.contains(s)) {
        "TEXT"
    } else if t.is_empty() || t.contains("BLOB") || strict && t == "ANY" {
        "BLOB"
    } else if ["REAL", "FLOA", "DOUB"].iter().any(|s| t.contains(s)) {
        "REAL"
    } else {
        "NUMERIC"
    }
}
fn param(t: &mut Tokens<'_, '_>) -> Result<J> {
    Ok(J::Integer(t.pop()?.parse().map_err(|cause| {
        bad(format!("invalid type parameter: {cause}"))
    })?))
}
pub(super) fn pg_type(t: &mut Tokens<'_, '_>) -> Result<J> {
    if t.eat("pg_catalog") {
        t.need(".")?;
    }
    let raw = t.name(true)?;
    let mut fields = vec![
        ("engine", J::string("postgresql")),
        ("namespace", J::string("pg_catalog")),
    ];
    let name = match raw.as_str() {
        "boolean" => "bool",
        "smallint" => "int2",
        "integer" => "int4",
        "bigint" => "int8",
        "real" => "float4",
        "double" => {
            t.need("precision")?;
            "float8"
        }
        "character" | "varchar" => {
            if raw == "character" && !t.eat("varying") {
                return Err(crate::unsupported(
                    "unsupported_type",
                    "fixed-width character column",
                ));
            }
            let length = if t.eat("(") {
                let v = param(t)?;
                t.need(")")?;
                v
            } else {
                J::Null
            };
            fields.push(("length", length));
            "varchar"
        }
        "timestamp" | "timestamptz" => {
            let p = if t.eat("(") {
                let v = param(t)?;
                t.need(")")?;
                v
            } else {
                J::Integer(6)
            };
            fields.push(("precision", p));
            if t.eat("with") {
                t.need("time")?;
                t.need("zone")?;
                "timestamptz"
            } else {
                if t.eat("without") {
                    t.need("time")?;
                    t.need("zone")?;
                }
                raw.as_str()
            }
        }
        "numeric" | "decimal" => {
            let (p, s) = if t.eat("(") {
                let p = param(t)?;
                let s = if t.eat(",") { param(t)? } else { J::Integer(0) };
                t.need(")")?;
                (p, s)
            } else {
                (J::Null, J::Null)
            };
            fields.extend([("precision", p), ("scale", s)]);
            "numeric"
        }
        n => n,
    };
    fields.push(("name", J::string(name)));
    Ok(J::object(fields))
}
fn names(ns: Vec<String>) -> J {
    J::Array(ns.into_iter().map(J::string).collect())
}
fn action(t: &mut Tokens<'_, '_>) -> Result<&'static str> {
    if t.eat("no") {
        t.need("action")?;
        Ok("no_action")
    } else if t.eat("restrict") {
        Ok("restrict")
    } else if t.eat("cascade") {
        Ok("cascade")
    } else if t.eat("set") {
        if t.eat("null") {
            Ok("set_null")
        } else {
            t.need("default")?;
            Ok("set_default")
        }
    } else {
        Err(bad("unknown foreign-key action"))
    }
}
pub(super) fn constraint(
    t: &mut Tokens<'_, '_>,
    pg: bool,
    inline: Option<&str>,
    table: &str,
    ordinal: usize,
) -> Result<J> {
    let name = if t.eat("constraint") {
        Some(t.name(pg)?)
    } else {
        None
    };
    if t.eat("check") || t.eat("exclude") {
        return Err(crate::unsupported(
            "unsupported_schema_object",
            "non-key constraint",
        ));
    }
    let mut extra = vec![];
    let kind = if t.eat("primary") {
        t.need("key")?;
        "primary_key"
    } else if t.eat("unique") {
        let distinct = if t.eat("nulls") {
            let distinct = !t.eat("not");
            t.need("distinct")?;
            distinct
        } else {
            true
        };
        extra.push(("nulls_distinct", J::Bool(distinct)));
        "unique"
    } else {
        if inline.is_none() {
            t.need("foreign")?;
            t.need("key")?;
        }
        "foreign_key"
    };
    let cols = if let Some(c) = inline {
        vec![c.to_owned()]
    } else {
        t.names(pg)?
    };
    if kind == "foreign_key" {
        t.need("references")?;
        let (schema, table) = t.qualified(pg)?;
        let refs = t.names(pg)?;
        let (mut del, mut upd, mut mt, mut def, mut initially) =
            ("no_action", "no_action", "simple", false, false);
        loop {
            if t.eat("on") {
                if t.eat("delete") {
                    del = action(t)?;
                } else {
                    t.need("update")?;
                    upd = action(t)?;
                }
            } else if t.eat("match") {
                mt = if t.eat("full") {
                    "full"
                } else {
                    t.need("simple")?;
                    "simple"
                };
            } else if t.eat("deferrable") {
                def = true;
            } else if matches!(t.0, [a, b, ..] if a.eq_ignore_ascii_case("not") && b.eq_ignore_ascii_case("deferrable"))
            {
                t.pop()?;
                t.pop()?;
            } else if t.eat("initially") {
                initially = t.eat("deferred");
                if !initially {
                    t.need("immediate")?;
                }
            } else {
                break;
            }
        }
        extra.extend([
            ("referenced_schema", J::string(schema)),
            ("referenced_table", J::string(table)),
            ("referenced_columns", names(refs)),
            ("on_delete", J::string(del)),
            ("on_update", J::string(upd)),
            ("match", J::string(mt)),
            ("deferrable", J::Bool(def)),
            ("initially_deferred", J::Bool(initially)),
        ]);
    }
    extra.extend([
        (
            "name",
            J::string(name.unwrap_or_else(|| {
                let name = format!("{table}_{kind}_{ordinal}");
                if name.len() <= 63 {
                    name
                } else {
                    format!("key_{:.48}", regen_core::sha256(name.as_bytes()))
                }
            })),
        ),
        ("kind", J::string(kind)),
        ("columns", names(cols)),
    ]);
    Ok(J::object(extra))
}
fn is_constraint(t: &str) -> bool {
    ["constraint", "primary", "unique", "foreign", "references"]
        .iter()
        .any(|s| t.eq_ignore_ascii_case(s))
}
fn sqlite_type(t: &mut Tokens<'_, '_>, strict: bool) -> Result<J> {
    let mut decl = String::new();
    while t.0.first().is_some_and(|s| {
        ![
            ",",
            ")",
            "not",
            "null",
            "default",
            "check",
            "collate",
            "generated",
            "as",
        ]
        .iter()
        .any(|x| x.eq_ignore_ascii_case(s))
            && !is_constraint(s)
    }) {
        if t.eat("(") {
            decl.push('(');
            decl.push_str(&param(t)?.as_i64()?.to_string());
            if t.eat(",") {
                decl.push(',');
                decl.push_str(&param(t)?.as_i64()?.to_string());
            }
            t.need(")")?;
            decl.push(')');
            break;
        }
        if !decl.is_empty() {
            decl.push(' ');
        }
        decl.push_str(&t.name(false)?);
    }
    Ok(J::object([
        ("engine", J::string("sqlite")),
        ("affinity", J::string(affinity(&decl, strict))),
        (
            "strict_type",
            if strict {
                J::string(decl.to_ascii_uppercase())
            } else {
                J::Null
            },
        ),
        ("declared_type", J::string(decl)),
    ]))
}
pub(super) fn create(
    t: &mut Tokens<'_, '_>,
    pg: bool,
    unlogged: bool,
    key: &(String, String),
    budget: &crate::Budget<'_>,
) -> Result<(J, Vec<&'static str>)> {
    if t.eat("as") || t.eat("of") || t.eat("partition") {
        return Err(crate::unsupported(
            "unsupported_schema_object",
            "nonordinary table definition",
        ));
    }
    t.need("(")?;
    let mut depth = 1usize;
    let end =
        t.0.iter()
            .position(|token| {
                match *token {
                    "(" => depth += 1,
                    ")" => depth -= 1,
                    _ => (),
                }
                depth == 0
            })
            .ok_or_else(|| bad("unclosed table definition"))?;
    let (body, options) = t.0.split_at(end + 1);
    let mut tail = Tokens(options);
    let (mut strict, mut without) = (false, false);
    while !tail.0.is_empty() {
        if pg {
            return Err(crate::unsupported(
                "unsupported_schema_object",
                "PostgreSQL table options",
            ));
        }
        if tail.eat("strict") {
            strict = true;
        } else {
            tail.need("without")?;
            tail.need("rowid")?;
            without = true;
        }
        if !tail.eat(",") {
            break;
        }
    }
    tail.end()?;
    super::budget::identifier(budget, &key.0)?;
    super::budget::identifier(budget, &key.1)?;
    let (cols, keys, omitted) = columns(&mut Tokens(body), pg, strict, without, &key.1, budget)?;
    t.0 = tail.0;
    let flags = if pg {
        J::object([
            ("engine", J::string("postgresql")),
            ("relation_kind", J::string("ordinary")),
            (
                "persistence",
                J::string(if unlogged { "unlogged" } else { "permanent" }),
            ),
        ])
    } else {
        J::object([
            ("engine", J::string("sqlite")),
            ("strict", J::Bool(strict)),
            ("without_rowid", J::Bool(without)),
            ("rowid_behavior", J::string("outside_reconstruction_scope")),
        ])
    };
    let table = J::object([
        ("schema_name", J::string(&key.0)),
        ("table_name", J::string(&key.1)),
        ("id", J::string(crate::table_id(&key.0, &key.1)?)),
        ("columns", J::Array(cols)),
        ("constraints", J::Array(keys)),
        ("flags", flags),
    ]);
    Ok((table, omitted))
}
/// Make the columns of a table's primary key NOT NULL, as PostgreSQL does when the key is
/// added to the table after its definition.
pub(super) fn key_columns_not_null(table: &mut J) -> Result<()> {
    let mut members: Vec<J> = vec![];
    for k in table.get("constraints")?.as_array()? {
        if k.get("kind")?.as_str()? == "primary_key" {
            members.extend(k.get("columns")?.as_array()?.iter().cloned());
        }
    }
    if let J::Object(m) = table
        && let Some(J::Array(cols)) = m.get_mut("columns")
    {
        for c in cols {
            if members.contains(c.get("name")?)
                && let J::Object(col) = c
            {
                col.insert("nullable".into(), J::Bool(false));
            }
        }
    }
    Ok(())
}
/// Skip a `CHECK (...)` clause, named or not. The table and its rows are carried; the
/// constraint is no longer enforced, which the reader counts as an omitted clause.
fn check_clause(t: &mut Tokens<'_, '_>) -> Result<bool> {
    let named =
        t.0.first()
            .is_some_and(|s| s.eq_ignore_ascii_case("constraint"))
            && t.0.get(2).is_some_and(|s| s.eq_ignore_ascii_case("check"));
    if !named && !t.0.first().is_some_and(|s| s.eq_ignore_ascii_case("check")) {
        return Ok(false);
    }
    if named {
        t.pop()?;
        t.pop()?;
    }
    t.need("check")?;
    t.skip_group()?;
    Ok(true)
}
/// Consume `CONSTRAINT name DEFAULT`, a named inline default, leaving its expression.
fn named_default(t: &mut Tokens<'_, '_>) -> Result<bool> {
    if !(t
        .0
        .first()
        .is_some_and(|s| s.eq_ignore_ascii_case("constraint"))
        && t.0
            .get(2)
            .is_some_and(|s| s.eq_ignore_ascii_case("default")))
    {
        return Ok(false);
    }
    t.pop()?;
    t.pop()?;
    t.need("default")?;
    Ok(true)
}
/// Skip a column's `DEFAULT` expression up to the next column clause or column. The column
/// and its values are carried; the default is no longer generated.
fn default_clause(t: &mut Tokens<'_, '_>) -> Result<()> {
    const STOP: [&str; 10] = [
        "not",
        "null",
        "primary",
        "unique",
        "references",
        "constraint",
        "check",
        "collate",
        "generated",
        "default",
    ];
    let mut first = true;
    while let Some(token) = t.0.first() {
        if matches!(*token, "," | ")")
            || !first && STOP.iter().any(|s| token.eq_ignore_ascii_case(s))
        {
            break;
        }
        if *token == "(" {
            t.skip_group()?;
        } else {
            t.pop()?;
        }
        first = false;
    }
    if first {
        return Err(bad("DEFAULT without an expression"));
    }
    Ok(())
}

/// SQLite stores the original DDL, so even quoted key members need not have
/// the spelling of their declarations. Only ASCII letters fold.
pub(super) fn sqlite_columns(cols: &[J]) -> Result<std::collections::BTreeMap<String, &str>> {
    let mut names = std::collections::BTreeMap::new();
    for col in cols {
        let name = col.get("name")?.as_str()?;
        if names.insert(name.to_ascii_lowercase(), name).is_some() {
            return Err(bad("duplicate SQLite column name"));
        }
    }
    Ok(names)
}

fn sqlite_key_columns(cols: &[J], keys: &mut [J]) -> Result<()> {
    let names = sqlite_columns(cols)?;
    for key in keys {
        if let J::Object(fields) = key
            && let Some(J::Array(members)) = fields.get_mut("columns")
        {
            for member in members {
                if let J::String(name) = member {
                    name.make_ascii_lowercase();
                    let &declared = names
                        .get(name)
                        .ok_or_else(|| bad("constraint references unknown column"))?;
                    declared.clone_into(name);
                }
            }
        }
    }
    Ok(())
}

fn columns(
    t: &mut Tokens<'_, '_>,
    pg: bool,
    strict: bool,
    without: bool,
    table: &str,
    budget: &crate::Budget<'_>,
) -> Result<(Vec<J>, Vec<J>, Vec<&'static str>)> {
    let mut cols = vec![];
    let mut keys = vec![];
    let mut omitted = vec![];
    loop {
        if check_clause(t)? {
            omitted.push("check_clause");
        } else if t.0.first().is_some_and(|s| is_constraint(s)) {
            keys.push(constraint(t, pg, None, table, keys.len())?);
        } else {
            if cols.len() as u64 >= budget.limits.columns {
                return Err(super::exceeded(
                    budget,
                    &format!("columns of table {table}"),
                    budget.limits.columns,
                    false,
                    false,
                    "split the table",
                ));
            }
            let name = t.name(pg)?;
            super::budget::identifier(budget, &name)?;
            let ty = if pg {
                pg_type(t)?
            } else {
                sqlite_type(t, strict)?
            };
            let mut nullable = true;
            loop {
                if t.eat("not") {
                    t.need("null")?;
                    nullable = false;
                } else if t.eat("null") {
                } else if check_clause(t)? {
                    omitted.push("check_clause");
                } else if t.eat("default") || named_default(t)? {
                    default_clause(t)?;
                    omitted.push("default_clause");
                } else if t.0.first().is_some_and(|s| is_constraint(s)) {
                    keys.push(constraint(t, pg, Some(&name), table, keys.len())?);
                } else if ["collate", "generated", "as", "autoincrement"]
                    .iter()
                    .any(|kw| t.eat(kw))
                {
                    return Err(crate::unsupported(
                        "unsupported_schema_object",
                        "non-profile column clause",
                    ));
                } else {
                    if pg && t.0.first().is_some_and(|s| !matches!(*s, "," | ")")) {
                        return Err(crate::unsupported(
                            "unsupported_type",
                            "non-profile column type or clause",
                        ));
                    }
                    break;
                }
            }
            crate::schema::native_type(&ty, if pg { crate::PG } else { crate::SQLITE }, budget)?;
            cols.push(J::object([
                (
                    "ordinal",
                    J::Integer(i64::try_from(cols.len()).map_err(|_overflow| crate::limit())?),
                ),
                ("name", J::string(name)),
                ("nullable", J::Bool(nullable)),
                ("native_type", ty),
            ]));
        }
        if !t.eat(",") {
            break;
        }
    }
    t.need(")")?;
    if !pg {
        sqlite_key_columns(&cols, &mut keys)?;
    }
    if pg || strict || without {
        for k in &keys {
            if k.get("kind")?.as_str()? == "primary_key" {
                for c in &mut cols {
                    if k.get("columns")?.as_array()?.contains(c.get("name")?)
                        && let J::Object(m) = c
                    {
                        m.insert("nullable".into(), J::Bool(false));
                    }
                }
            }
        }
    }
    Ok((cols, keys, omitted))
}
