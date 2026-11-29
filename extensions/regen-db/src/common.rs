// SPDX-License-Identifier: Apache-2.0
//! Explicit /1 projection. No implicit affinity/default/collation inference,
//! table renaming, bool/date interpretation, or application-equivalence claim.
use crate::{
    Budget, COMMON, PG, Result, SQLITE,
    json::Json,
    schema::{Schema, common_constraint},
    unsupported,
};
/// This operation must be requested by the caller; ordinary PG/SQLite comparison
/// never calls it. Source schemas have already rejected unmodeled objects.
pub fn project(source: &Schema, budget: &Budget<'_>) -> Result<Schema> {
    let profile = source.profile()?;
    if ![PG, SQLITE, COMMON].contains(&profile) {
        return Err(unsupported("unsupported_type", "common projection source"));
    }
    if source.value.memory_bytes() > budget.working_bytes()? / 2 {
        return Err(crate::limit());
    }
    let mut value = source.value.clone();
    let Json::Object(root) = &mut value else {
        return Err(unsupported("unsupported_schema_object", "schema object"));
    };
    root.insert("profile".into(), Json::string(COMMON));
    let Some(Json::Array(tables)) = root.get_mut("tables") else {
        return Err(unsupported("unsupported_schema_object", "tables"));
    };
    for table in tables {
        let Json::Object(t) = table else {
            return Err(unsupported("unsupported_schema_object", "table"));
        };
        if profile == SQLITE
            && !t
                .get("flags")
                .ok_or_else(|| unsupported("unsupported_schema_object", "flags"))?
                .get("strict")?
                .as_bool()?
        {
            return Err(unsupported(
                "unsupported_type",
                "common SQLite projection requires explicit STRICT storage semantics",
            ));
        }
        let Some(Json::Array(columns)) = t.get_mut("columns") else {
            return Err(unsupported("unsupported_schema_object", "columns"));
        };
        for col in columns {
            let Json::Object(c) = col else {
                return Err(unsupported("unsupported_schema_object", "column"));
            };
            let ty = c
                .get("native_type")
                .ok_or_else(|| unsupported("unsupported_type", "native type"))?;
            let name = if profile == PG {
                match ty.get("name")?.as_str()? {
                    "int2" | "int4" | "int8" => "int64",
                    "text" | "varchar" => "text",
                    "bytea" => "binary",
                    _ => {
                        return Err(unsupported(
                            "unsupported_type",
                            "native PG type has no /1 common projection",
                        ));
                    }
                }
            } else if profile == SQLITE {
                let strict = ty.get("strict_type")?.as_str()?;
                let declared = ty.get("declared_type")?.as_str()?;
                let affinity = ty.get("affinity")?.as_str()?;
                if !declared.trim().eq_ignore_ascii_case(strict) {
                    return Err(unsupported(
                        "unsupported_type",
                        "common projection requires explicit declared STRICT type",
                    ));
                }
                match (strict, affinity) {
                    ("INT" | "INTEGER", "INTEGER") => "int64",
                    ("TEXT", "TEXT") => "text",
                    ("BLOB", "BLOB") => "binary",
                    _ => {
                        return Err(unsupported(
                            "unsupported_type",
                            "no native affinity/declared type inference in common /1",
                        ));
                    }
                }
            } else {
                ty.get("name")?.as_str()?
            };
            c.insert(
                "native_type".into(),
                Json::object([
                    ("engine", Json::string("common")),
                    ("name", Json::string(name)),
                ]),
            );
        }
        for constraint in t
            .get("constraints")
            .ok_or_else(|| unsupported("unsupported_schema_object", "constraints"))?
            .as_array()?
        {
            common_constraint(constraint)?;
        }
        t.insert(
            "flags".into(),
            Json::object([
                ("engine", Json::string("common")),
                ("ordinary_table", Json::Bool(true)),
            ]),
        );
    }
    Schema::admit(value, budget, true)
}
