// SPDX-License-Identifier: Apache-2.0
//! Closed frozen record admission; references stay ordinary artifact references.
use crate::{Budget, COMMON, PG, Result, SQLITE, codec, invalid, json::Json, limit};
use regen_core::{ArtifactReader, ArtifactStorage};
pub fn binding(v: &Json) -> Result<()> {
    v.fields(&["id", "version", "sha256"])?;
    if !regen_core::valid_id(v.get("id")?.as_str()?)
        || !regen_core::valid_version(v.get("version")?.as_str()?)
        || !regen_core::valid_digest(v.get("sha256")?.as_str()?)
    {
        return Err(invalid("canonicalization_mismatch", "binding"));
    }
    Ok(())
}
fn id(v: &Json) -> Result<()> {
    if !regen_core::valid_id(v.as_str()?) {
        return Err(invalid("canonicalization_mismatch", "ID"));
    }
    Ok(())
}
fn digest(v: &Json) -> Result<()> {
    if !regen_core::valid_digest(v.as_str()?) {
        return Err(invalid("canonicalization_mismatch", "DB digest"));
    }
    Ok(())
}
fn text(v: &Json, min: usize, max: usize) -> Result<()> {
    let n = v.as_str()?.chars().count();
    if n < min || n > max {
        return Err(limit());
    }
    Ok(())
}
fn timestamp(v: &Json) -> Result<()> {
    let b = v.as_str()?.as_bytes();
    if b.len() != 20
        || !b.iter().enumerate().all(|(i, b)| match i {
            4 | 7 => *b == b'-',
            10 => *b == b'T',
            13 | 16 => *b == b':',
            19 => *b == b'Z',
            _ => b.is_ascii_digit(),
        })
    {
        return Err(invalid("canonicalization_mismatch", "timestamp"));
    }
    Ok(())
}
pub fn omissions(v: &Json, budget: &Budget<'_>) -> Result<()> {
    let a = v.as_array()?;
    if a.len() as u64 > budget.limits.diagnostics {
        return Err(limit());
    }
    for o in a {
        o.fields(&["object", "kind", "reason"])?;
        text(o.get("object")?, 1, 1024)?;
        text(o.get("reason")?, 1, 16384)?;
        if ![
            "schema_object",
            "type",
            "rowid_behavior",
            "nan_payload",
            "capture_metadata",
        ]
        .contains(&o.get("kind")?.as_str()?)
        {
            return Err(invalid("canonicalization_mismatch", "omission kind"));
        }
    }
    Ok(())
}
/// Local table-inventory grammar and identities only; referenced bytes are not
/// read here. Complete relational closure is verified by codec::verify_package.
pub fn table_inventory(value: &Json, budget: &Budget<'_>) -> Result<Vec<ArtifactStorage>> {
    let entries = value.as_array()?;
    if entries.len() as u64 > budget.limits.tables {
        return Err(limit());
    }
    let mut ids = std::collections::BTreeSet::new();
    let mut names = std::collections::BTreeSet::new();
    let mut references = Vec::new();
    references
        .try_reserve_exact(entries.len())
        .map_err(|_| limit())?;
    let mut rows = 0u64;
    for entry in entries {
        entry.fields(&["id", "schema_name", "table_name", "rows", "artifact"])?;
        let schema = entry.get("schema_name")?.as_str()?;
        let table = entry.get("table_name")?.as_str()?;
        for name in [schema, table] {
            if name.is_empty()
                || name.len() as u64 > budget.limits.identifier_bytes
                || name.contains('\0')
            {
                return Err(invalid("canonicalization_mismatch", "table inventory name"));
            }
        }
        let table_id = entry.get("id")?.as_str()?;
        if table_id != crate::table_id(schema, table)? || !names.insert((schema, table)) {
            return Err(invalid("duplicate_identity", "table inventory identity"));
        }
        rows = rows
            .checked_add(entry.get("rows")?.as_u64()?)
            .ok_or_else(limit)?;
        if rows > budget.limits.rows {
            return Err(limit());
        }
        let reference = codec::artifact(entry.get("artifact")?)?;
        if !reference.with_view(|a| {
            a.role.0 == table_id
                && a.media_type == "application/x-ndjson"
                && a.profile.id.0 == crate::LAYOUT
                && a.profile.version.0 == "1.0.0"
                && a.profile.sha256.0 == regen_core::sha256(crate::provider::PROFILES_BYTES)
        }) || !ids.insert(reference.id().to_owned())
        {
            return Err(invalid(
                "canonicalization_mismatch",
                "table inventory reference",
            ));
        }
        references.push(reference);
    }
    Ok(references)
}
/// Local closed request grammar. This admits supplied data only, never Read
/// authority, a native selection, or an observation of a database transaction.
pub fn capture_request(v: &Json, budget: &Budget<'_>) -> Result<()> {
    v.fields(&[
        "format",
        "request_id",
        "source_binding_id",
        "selection_policy_sha256",
        "consistency",
        "profile",
        "limits",
    ])?;
    if v.get("format")?.as_str()? != "regen.db.capture-request/1" {
        return Err(invalid(
            "canonicalization_mismatch",
            "capture request version",
        ));
    }
    for key in ["request_id", "source_binding_id"] {
        id(v.get(key)?)?;
    }
    digest(v.get("selection_policy_sha256")?)?;
    crate::semantic_profile(v.get("profile")?.as_str()?)?;
    if ![
        "pg_readonly_repeatable_read",
        "sqlite_read_transaction",
        "sqlite_consistent_backup",
    ]
    .contains(&v.get("consistency")?.as_str()?)
    {
        return Err(invalid(
            "canonicalization_mismatch",
            "capture consistency method",
        ));
    }
    let limits: crate::Limits =
        serde_json::from_slice(&v.get("limits")?.canonical(budget.limits.control_bytes)?)
            .map_err(|e| invalid("canonicalization_mismatch", e.to_string()))?;
    limits.validate()?;
    budget.check()
}
pub fn receipt(v: &Json, budget: &Budget<'_>) -> Result<Vec<ArtifactStorage>> {
    v.fields(&[
        "format",
        "request_id",
        "request_sha256",
        "profile",
        "selection_sha256",
        "schema_sha256",
        "source_binding_id",
        "native",
        "consistency_method",
        "consistency_scope",
        "started_at",
        "completed_at",
        "native_evidence",
        "captured_inventory",
        "relation_counts",
        "omissions",
        "losses",
        "diagnostics",
    ])?;
    if v.get("format")?.as_str()? != "regen.db.capture-receipt/1" {
        return Err(invalid("canonicalization_mismatch", "receipt version"));
    }
    for k in ["request_id", "source_binding_id"] {
        id(v.get(k)?)?;
    }
    for k in ["request_sha256", "selection_sha256", "schema_sha256"] {
        digest(v.get(k)?)?;
    }
    let profile = v.get("profile")?.as_str()?;
    if ![PG, SQLITE, COMMON].contains(&profile) {
        return Err(invalid("canonicalization_mismatch", "receipt profile"));
    }
    let native = v.get("native")?;
    native.fields(&["engine", "version", "library", "driver", "locale"])?;
    let engine = native.get("engine")?.as_str()?;
    if !["postgresql", "sqlite"].contains(&engine)
        || profile == PG && engine != "postgresql"
        || profile == SQLITE && engine != "sqlite"
    {
        return Err(invalid("inconsistent_snapshot", "native/profile engine"));
    }
    if !regen_core::valid_version(native.get("version")?.as_str()?) {
        return Err(invalid("canonicalization_mismatch", "native version"));
    }
    for k in ["library", "driver", "locale"] {
        binding(native.get(k)?)?;
    }
    let consistency = v.get("consistency_method")?.as_str()?;
    if engine == "postgresql" && consistency != "pg_readonly_repeatable_read"
        || engine == "sqlite"
            && !["sqlite_read_transaction", "sqlite_consistent_backup"].contains(&consistency)
    {
        return Err(invalid(
            "inconsistent_snapshot",
            "native consistency method",
        ));
    }
    timestamp(v.get("started_at")?)?;
    timestamp(v.get("completed_at")?)?;
    if v.get("started_at")?.as_str()? > v.get("completed_at")?.as_str()? {
        return Err(invalid("inconsistent_snapshot", "capture time order"));
    }
    omissions(v.get("omissions")?, budget)?;
    let losses = v.get("losses")?.as_array()?;
    if losses.len() as u64 > budget.limits.diagnostics {
        return Err(limit());
    }
    for loss in losses {
        id(loss)?;
    }
    let diagnostics = v.get("diagnostics")?.as_array()?;
    if diagnostics.len() as u64 > budget.limits.diagnostics {
        return Err(limit());
    }
    for d in diagnostics {
        d.fields(&[
            "code",
            "severity",
            "message",
            "phase",
            "related_ids",
            "spans",
            "units",
        ])?;
        id(d.get("code")?)?;
        text(d.get("message")?, 1, 16384)?;
        if !["info", "warning", "error"].contains(&d.get("severity")?.as_str()?)
            || ![
                "admission",
                "negotiation",
                "input",
                "operation",
                "comparison",
                "output",
                "installation",
                "recovery",
            ]
            .contains(&d.get("phase")?.as_str()?)
        {
            return Err(invalid(
                "canonicalization_mismatch",
                "diagnostic vocabulary",
            ));
        }
        for id_value in d.get("related_ids")?.as_array()? {
            id(id_value)?;
        }
        // Native diagnostics cannot smuggle a second opaque object model.
        for span in d.get("spans")?.as_array()? {
            span.fields(&["artifact_id", "sha256", "start", "end"])?;
            id(span.get("artifact_id")?)?;
            digest(span.get("sha256")?)?;
            if span.get("end")?.as_u64()? < span.get("start")?.as_u64()? {
                return Err(invalid("canonicalization_mismatch", "diagnostic span"));
            }
        }
        for unit in d.get("units")?.as_array()? {
            unit.fields(&[
                "id",
                "universe",
                "universe_version",
                "span",
                "occurrence",
                "path",
            ])?;
            id(unit.get("id")?)?;
            if ![
                "source_bytes",
                "lexical_trivia",
                "syntax",
                "typed_values",
                "domain_obligations",
                "program_branches",
            ]
            .contains(&unit.get("universe")?.as_str()?)
                || !regen_core::valid_version(unit.get("universe_version")?.as_str()?)
            {
                return Err(invalid("canonicalization_mismatch", "diagnostic unit"));
            }
            unit.get("occurrence")?.as_u64()?;
            if !matches!(unit.get("span")?, Json::Null) {
                let span = unit.get("span")?;
                span.fields(&["artifact_id", "sha256", "start", "end"])?;
                id(span.get("artifact_id")?)?;
                digest(span.get("sha256")?)?;
                if span.get("end")?.as_u64()? < span.get("start")?.as_u64()? {
                    return Err(invalid("canonicalization_mismatch", "unit span"));
                }
            }
            for path in unit.get("path")?.as_array()? {
                text(path, 1, 16384)?;
            }
        }
    }
    let evidence = v.get("native_evidence")?.as_array()?;
    if evidence.is_empty() || evidence.len() > 128 {
        return Err(limit());
    }
    let mut refs = vec![codec::artifact(v.get("consistency_scope")?)?];
    for a in evidence {
        let a = codec::artifact(a)?;
        if let Some(existing) = refs.iter().find(|r| r.id() == a.id()) {
            if !a.with_view(|a| existing.matches(a)) {
                return Err(invalid("duplicate_identity", "native evidence ID reused"));
            }
        } else {
            refs.push(a);
        }
    }
    let captured = v.get("captured_inventory")?;
    captured.fields(&["schema", "tables"])?;
    let schema = codec::artifact(captured.get("schema")?)?;
    if !schema.with_view(|a| {
        a.role.0 == "schema"
            && a.media_type == "application/json"
            && a.profile.id.0 == profile
            && a.profile.version.0 == "1.0.0"
            && a.profile.sha256.0 == regen_core::sha256(crate::provider::PROFILES_BYTES)
    }) || schema.digest() != v.get("schema_sha256")?.as_str()?
    {
        return Err(invalid("inconsistent_snapshot", "receipt schema reference"));
    }
    let tables = table_inventory(captured.get("tables")?, budget)?;
    let counts = v.get("relation_counts")?.as_array()?;
    if counts.len() != tables.len() {
        return Err(invalid("inconsistent_snapshot", "receipt count arity"));
    }
    let mut identities = std::collections::BTreeSet::from([schema.id()]);
    for ((count, table), entry) in counts
        .iter()
        .zip(&tables)
        .zip(captured.get("tables")?.as_array()?)
    {
        count.fields(&["id", "rows", "sha256", "bytes"])?;
        if count.get("id")? != entry.get("id")?
            || count.get("rows")? != entry.get("rows")?
            || count.get("sha256")?.as_str()? != table.digest()
            || count.get("bytes")?.as_u64()? != table.len()
            || !identities.insert(table.id())
        {
            return Err(invalid(
                "inconsistent_snapshot",
                "receipt table counts/reference",
            ));
        }
    }
    for evidence in &refs {
        if !identities.insert(evidence.id()) {
            return Err(invalid(
                "duplicate_identity",
                "receipt evidence overlaps content",
            ));
        }
    }
    Ok(refs)
}
pub fn verify_evidence(
    refs: &[ArtifactStorage],
    reader: &dyn ArtifactReader,
    budget: &Budget<'_>,
) -> Result<()> {
    let mut total = 0u64;
    for a in refs {
        total = total.checked_add(a.len()).ok_or_else(limit)?;
        if total > budget.limits.evidence_bytes {
            return Err(limit());
        }
        a.with_view(|a| codec::ArtifactStream::new(reader, a, budget)?.finish())?;
    }
    Ok(())
}
