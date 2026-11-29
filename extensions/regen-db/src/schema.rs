// SPDX-License-Identifier: Apache-2.0
use crate::{
    Budget, COMMON, PG, Result, SQLITE, invalid, json::Json, limit, table_id, unsupported,
};
use std::collections::BTreeSet;
#[derive(Debug)]
pub struct Schema {
    pub value: Json,
}
impl Schema {
    pub fn decode(bytes: &[u8], budget: &Budget<'_>, canonical: bool) -> Result<Self> {
        if bytes.len() as u64 > budget.limits.schema_bytes {
            return Err(limit());
        }
        let value = crate::json::parse(bytes, budget, canonical)?;
        Self::admit(value, budget, canonical)
    }
    pub fn admit(mut value: Json, budget: &Budget<'_>, ordered: bool) -> Result<Self> {
        schema_fields(&value, &["format", "profile", "tables"])?;
        if value.get("format")?.as_str()? != "regen.db.schema/1" {
            return Err(invalid("canonicalization_mismatch", "schema version"));
        }
        let profile = value.get("profile")?.as_str()?;
        crate::semantic_profile(profile)?;
        let tables = value.get("tables")?.as_array()?;
        if tables.len() as u64 > budget.limits.tables {
            return Err(limit());
        }
        let mut names = BTreeSet::new();
        let mut ids = BTreeSet::new();
        let mut previous = None;
        for table in tables {
            budget.check()?;
            schema_fields(
                table,
                &[
                    "id",
                    "schema_name",
                    "table_name",
                    "columns",
                    "constraints",
                    "flags",
                ],
            )?;
            let schema = name(table.get("schema_name")?, budget)?;
            let table_name = name(table.get("table_name")?, budget)?;
            let pair = (schema, table_name);
            if !names.insert(pair) || !ids.insert(table.get("id")?.as_str()?) {
                return Err(invalid("duplicate_identity", "table identity"));
            }
            if ordered && previous.is_some_and(|p| p >= pair) {
                return Err(invalid("canonicalization_mismatch", "table order"));
            }
            previous = Some(pair);
            if table.get("id")?.as_str()? != table_id(schema, table_name)? {
                return Err(invalid("canonicalization_mismatch", "table name digest"));
            }
            let columns = table.get("columns")?.as_array()?;
            if columns.is_empty() || columns.len() as u64 > budget.limits.columns {
                return Err(limit());
            }
            let mut cn = BTreeSet::new();
            for (i, c) in columns.iter().enumerate() {
                schema_fields(c, &["name", "ordinal", "native_type", "nullable"])?;
                if !cn.insert(name(c.get("name")?, budget)?) {
                    return Err(invalid("duplicate_identity", "column name"));
                }
                if c.get("ordinal")?.as_i64()? != i as i64 {
                    return Err(invalid("canonicalization_mismatch", "column ordinal"));
                }
                c.get("nullable")?.as_bool()?;
                native_type(c.get("native_type")?, profile, budget)?;
            }
            flags(table.get("flags")?, profile)?;
            let mut constraints = BTreeSet::new();
            let mut pk = false;
            let mut prev: Option<Vec<u8>> = None;
            if table.get("constraints")?.as_array()?.len() > 768 {
                return Err(limit());
            }
            for c in table.get("constraints")?.as_array()? {
                let kind = c.get("kind")?.as_str()?;
                match kind {
                    "primary_key" => {
                        schema_fields(c, &["kind", "name", "columns"])?;
                        if pk {
                            return Err(invalid("duplicate_identity", "multiple primary keys"));
                        }
                        pk = true;
                    }
                    "unique" => {
                        schema_fields(c, &["kind", "name", "columns", "nulls_distinct"])?;
                        c.get("nulls_distinct")?.as_bool()?;
                        if profile == SQLITE && !c.get("nulls_distinct")?.as_bool()? {
                            return Err(unsupported(
                                "unsupported_schema_object",
                                "SQLite NULLS NOT DISTINCT",
                            ));
                        }
                    }
                    "foreign_key" => {
                        schema_fields(
                            c,
                            &[
                                "kind",
                                "name",
                                "columns",
                                "referenced_schema",
                                "referenced_table",
                                "referenced_columns",
                                "on_delete",
                                "on_update",
                                "match",
                                "deferrable",
                                "initially_deferred",
                            ],
                        )?;
                        for f in ["on_delete", "on_update"] {
                            if ![
                                "no_action",
                                "restrict",
                                "cascade",
                                "set_null",
                                "set_default",
                            ]
                            .contains(&c.get(f)?.as_str()?)
                            {
                                return Err(unsupported("unsupported_schema_object", "FK action"));
                            }
                        }
                        if !["simple", "full"].contains(&c.get("match")?.as_str()?) {
                            return Err(unsupported("unsupported_schema_object", "FK match"));
                        }
                        if profile == SQLITE && c.get("match")?.as_str()? == "full" {
                            return Err(unsupported(
                                "unsupported_schema_object",
                                "SQLite MATCH FULL is not enforced",
                            ));
                        }
                        let def = c.get("deferrable")?.as_bool()?;
                        if c.get("initially_deferred")?.as_bool()? && !def {
                            return Err(invalid(
                                "inconsistent_snapshot",
                                "initially deferred nondeferrable FK",
                            ));
                        }
                    }
                    _ => return Err(unsupported("unsupported_schema_object", "constraint")),
                }
                if !constraints.insert(name(c.get("name")?, budget)?) {
                    return Err(invalid("duplicate_identity", "constraint name"));
                }
                let refs = column_refs(c.get("columns")?, budget)?;
                for n in &refs {
                    if !cn.contains(n) {
                        return Err(invalid(
                            "inconsistent_snapshot",
                            "constraint references unknown column",
                        ));
                    }
                }
                if kind == "primary_key"
                    && (profile != SQLITE
                        || table.get("flags")?.get("strict")?.as_bool()?
                        || table.get("flags")?.get("without_rowid")?.as_bool()?)
                    && columns.iter().any(|col| {
                        refs.contains(&col.get("name").and_then(Json::as_str).unwrap_or(""))
                            && col.get("nullable").and_then(Json::as_bool).unwrap_or(true)
                    })
                {
                    return Err(invalid("inconsistent_snapshot", "nullable primary key"));
                }
                if kind == "foreign_key" {
                    let rs = name(c.get("referenced_schema")?, budget)?;
                    let rt = name(c.get("referenced_table")?, budget)?;
                    let target = tables
                        .iter()
                        .find(|t| {
                            t.get("schema_name")
                                .and_then(Json::as_str)
                                .is_ok_and(|s| s == rs)
                                && t.get("table_name")
                                    .and_then(Json::as_str)
                                    .is_ok_and(|s| s == rt)
                        })
                        .ok_or_else(|| invalid("inconsistent_snapshot", "unknown FK table"))?;
                    let target_refs = column_refs(c.get("referenced_columns")?, budget)?;
                    if target_refs.len() != refs.len() {
                        return Err(invalid("inconsistent_snapshot", "foreign-key arity"));
                    }
                    for n in &target_refs {
                        if !target.get("columns")?.as_array()?.iter().any(|col| {
                            col.get("name")
                                .and_then(Json::as_str)
                                .is_ok_and(|s| s == *n)
                        }) {
                            return Err(invalid("inconsistent_snapshot", "unknown FK column"));
                        }
                    }
                    if !target.get("constraints")?.as_array()?.iter().any(|key| {
                        matches!(
                            key.get("kind").and_then(Json::as_str),
                            Ok("primary_key" | "unique")
                        ) && key
                            .get("columns")
                            .is_ok_and(|r| r == c.get("referenced_columns").unwrap_or(&Json::Null))
                    }) {
                        return Err(invalid(
                            "inconsistent_snapshot",
                            "FK target lacks matching ordered key",
                        ));
                    }
                }
                if profile == COMMON {
                    common_constraint(c)?;
                }
                let bytes = c.canonical(budget.limits.schema_bytes)?;
                if ordered && prev.as_ref().is_some_and(|p| p >= &bytes) {
                    return Err(invalid("canonicalization_mismatch", "constraint order"));
                }
                prev = Some(bytes);
            }
            if profile == SQLITE {
                if table.get("flags")?.get("without_rowid")?.as_bool()? && !pk {
                    return Err(invalid(
                        "inconsistent_snapshot",
                        "WITHOUT ROWID requires declared primary key",
                    ));
                }
                let strict = table.get("flags")?.get("strict")?.as_bool()?;
                for c in columns {
                    let ty = c.get("native_type")?;
                    if strict == matches!(ty.get("strict_type")?, Json::Null) {
                        return Err(invalid(
                            "inconsistent_snapshot",
                            "STRICT flag/type disagreement",
                        ));
                    }
                }
            }
        }
        if !ordered
            && let Json::Object(root) = &mut value
            && let Some(Json::Array(tables)) = root.get_mut("tables")
        {
            for table in tables.iter_mut() {
                if let Json::Object(t) = table
                    && let Some(Json::Array(cs)) = t.get_mut("constraints")
                {
                    let mut keyed = cs
                        .drain(..)
                        .map(|c| Ok((c.canonical(budget.limits.schema_bytes)?, c)))
                        .collect::<Result<Vec<_>>>()?;
                    keyed.sort_by(|a, b| a.0.cmp(&b.0));
                    *cs = keyed.into_iter().map(|(_, c)| c).collect();
                }
            }
            tables.sort_by(|a, b| {
                a.get("schema_name")
                    .and_then(Json::as_str)
                    .unwrap_or("")
                    .cmp(b.get("schema_name").and_then(Json::as_str).unwrap_or(""))
                    .then_with(|| {
                        a.get("table_name")
                            .and_then(Json::as_str)
                            .unwrap_or("")
                            .cmp(b.get("table_name").and_then(Json::as_str).unwrap_or(""))
                    })
            });
        }
        Ok(Self { value })
    }
    pub fn profile(&self) -> Result<&str> {
        self.value.get("profile")?.as_str()
    }
    pub fn tables(&self) -> Result<&[Json]> {
        self.value.get("tables")?.as_array()
    }
    pub fn canonical(&self, budget: &Budget<'_>) -> Result<Vec<u8>> {
        self.value
            .canonical_bounded(budget, budget.limits.schema_bytes)
    }
}
fn schema_fields(value: &Json, names: &[&str]) -> Result<()> {
    if value
        .as_object()?
        .keys()
        .any(|key| !names.contains(&key.as_str()))
    {
        return Err(unsupported(
            "unsupported_schema_object",
            "unmodeled schema object/member",
        ));
    }
    value.fields(names)
}
pub fn name<'a>(v: &'a Json, budget: &Budget<'_>) -> Result<&'a str> {
    let s = v.as_str()?;
    if s.is_empty() || s.contains('\0') {
        return Err(invalid("canonicalization_mismatch", "empty/NUL identifier"));
    }
    if s.len() as u64 > budget.limits.identifier_bytes {
        return Err(limit());
    }
    Ok(s)
}
fn column_refs<'a>(v: &'a Json, budget: &Budget<'_>) -> Result<Vec<&'a str>> {
    let a = v.as_array()?;
    if a.is_empty() || a.len() as u64 > budget.limits.columns {
        return Err(limit());
    }
    let mut out = Vec::new();
    for v in a {
        let n = name(v, budget)?;
        if out.contains(&n) {
            return Err(invalid("duplicate_identity", "duplicate constraint column"));
        }
        out.push(n);
    }
    Ok(out)
}
pub fn native_type(v: &Json, profile: &str, budget: &Budget<'_>) -> Result<()> {
    let engine = v.get("engine")?.as_str()?;
    if engine == "postgresql" && profile == PG {
        if v.get("namespace")?.as_str()? != "pg_catalog" {
            return Err(unsupported("unsupported_type", "unqualified native type"));
        }
        let n = v.get("name")?.as_str()?;
        match n {
            "bool" | "int2" | "int4" | "int8" | "float4" | "float8" | "text" | "bytea" | "uuid"
            | "date" | "json" | "jsonb" => schema_fields(v, &["engine", "namespace", "name"]),
            "numeric" => {
                schema_fields(v, &["engine", "namespace", "name", "precision", "scale"])?;
                let p = v.get("precision")?;
                let s = v.get("scale")?;
                match (p, s) {
                    (Json::Null, Json::Null) => Ok(()),
                    (Json::Integer(p), Json::Integer(s))
                        if *p >= 1 && *p <= 1024 && s.unsigned_abs() <= 1024 =>
                    {
                        Ok(())
                    }
                    _ => Err(unsupported("unsupported_type", "numeric parameters")),
                }
            }
            "varchar" => {
                schema_fields(v, &["engine", "namespace", "name", "length"])?;
                match v.get("length")? {
                    Json::Null => Ok(()),
                    Json::Integer(n) if *n > 0 && *n <= 8_388_608 => Ok(()),
                    _ => Err(unsupported("unsupported_type", "varchar length")),
                }
            }
            "timestamp" | "timestamptz" => {
                schema_fields(v, &["engine", "namespace", "name", "precision"])?;
                if !(0..=6).contains(&v.get("precision")?.as_i64()?) {
                    return Err(unsupported("unsupported_type", "timestamp precision"));
                }
                Ok(())
            }
            _ => Err(unsupported("unsupported_type", "native PG type")),
        }
    } else if engine == "sqlite" && profile == SQLITE {
        schema_fields(v, &["engine", "declared_type", "affinity", "strict_type"])?;
        if v.get("declared_type")?.as_str()?.len() as u64 > budget.limits.identifier_bytes {
            return Err(limit());
        }
        if !["INTEGER", "REAL", "TEXT", "BLOB", "NUMERIC"].contains(&v.get("affinity")?.as_str()?) {
            return Err(unsupported("unsupported_type", "SQLite affinity"));
        }
        match v.get("strict_type")? {
            Json::Null => {}
            Json::String(s)
                if ["INT", "INTEGER", "REAL", "TEXT", "BLOB", "ANY"].contains(&s.as_str()) => {}
            _ => return Err(unsupported("unsupported_type", "SQLite STRICT type")),
        }
        Ok(())
    } else if engine == "common" && profile == COMMON {
        schema_fields(v, &["engine", "name"])?;
        if !["int64", "text", "binary"].contains(&v.get("name")?.as_str()?) {
            return Err(unsupported("unsupported_type", "common type"));
        }
        Ok(())
    } else {
        Err(unsupported(
            "unsupported_type",
            "type engine/profile mismatch",
        ))
    }
}
fn flags(v: &Json, profile: &str) -> Result<()> {
    match profile {
        PG => {
            schema_fields(v, &["engine", "relation_kind", "persistence"])?;
            if v.get("engine")?.as_str()? != "postgresql"
                || v.get("relation_kind")?.as_str()? != "ordinary"
                || !["permanent", "unlogged"].contains(&v.get("persistence")?.as_str()?)
            {
                return Err(unsupported("unsupported_schema_object", "PG table flags"));
            }
        }
        SQLITE => {
            schema_fields(v, &["engine", "strict", "without_rowid", "rowid_behavior"])?;
            if v.get("engine")?.as_str()? != "sqlite"
                || v.get("rowid_behavior")?.as_str()? != "outside_reconstruction_scope"
            {
                return Err(unsupported(
                    "unsupported_schema_object",
                    "SQLite table flags",
                ));
            }
            v.get("strict")?.as_bool()?;
            v.get("without_rowid")?.as_bool()?;
        }
        COMMON => {
            schema_fields(v, &["engine", "ordinary_table"])?;
            if v.get("engine")?.as_str()? != "common" || !v.get("ordinary_table")?.as_bool()? {
                return Err(unsupported(
                    "unsupported_schema_object",
                    "common table flags",
                ));
            }
        }
        _ => return Err(unsupported("unsupported_schema_object", "table profile")),
    }
    Ok(())
}
pub fn common_constraint(c: &Json) -> Result<()> {
    match c.get("kind")?.as_str()? {
        "unique" if !c.get("nulls_distinct")?.as_bool()? => {
            return Err(unsupported(
                "unsupported_schema_object",
                "NULLS NOT DISTINCT is not common",
            ));
        }
        "foreign_key"
            if c.get("match")?.as_str()? != "simple"
                || c.get("deferrable")?.as_bool()?
                || c.get("initially_deferred")?.as_bool()?
                || ["on_delete", "on_update"].iter().any(|f| {
                    c.get(f)
                        .and_then(Json::as_str)
                        .is_ok_and(|s| s == "set_default")
                }) =>
        {
            return Err(unsupported(
                "unsupported_schema_object",
                "noncommon FK enforcement",
            ));
        }
        _ => {}
    }
    Ok(())
}
