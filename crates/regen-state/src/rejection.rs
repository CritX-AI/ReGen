// SPDX-License-Identifier: Apache-2.0
//! The generic rejection boundary validates only common metadata, not domain schemas.
use crate::{Declaration, DeclarationKind, Emitted, binding_matches, contracts::*};
use regen_core::{Error, Result};
use regen_formats::json::{Document, Kind, Node};

fn invalid() -> Error {
    Error::invalid(
        "model_output",
        "rejected model exposed proposed outputs or unbound result",
    )
}
fn id(node: &Node<'_>) -> Result<()> {
    if !regen_core::valid_id(node.string()?) {
        return Err(invalid());
    }
    Ok(())
}
fn text(node: &Node<'_>) -> Result<()> {
    let value = node.string()?;
    if value.contains('\0') || value.chars().count() > 16_384 {
        return Err(invalid());
    }
    Ok(())
}
fn binding(node: &Node<'_>, expected: &Binding<'_>) -> Result<()> {
    node.closed(&["id", "version", "sha256"])?;
    if node.field("id")?.string()? != expected.id.0
        || node.field("version")?.string()? != expected.version.0
        || node.field("sha256")?.string()? != expected.sha256.0
    {
        return Err(invalid());
    }
    Ok(())
}
fn document(node: &Node<'_>, expected: Option<&BoundDocument<'_>>) -> Result<()> {
    let Some(expected) = expected else {
        return if matches!(node.kind, Kind::Null) {
            Ok(())
        } else {
            Err(invalid())
        };
    };
    node.closed(&["artifact", "schema"])?;
    binding(node.field("schema")?, expected.schema)?;
    let node = node.field("artifact")?;
    node.closed(&[
        "id",
        "role",
        "media_type",
        "profile",
        "bytes",
        "sha256",
        "display_name",
    ])?;
    let artifact = expected.artifact;
    binding(node.field("profile")?, artifact.profile)?;
    if node.field("id")?.string()? != artifact.id.0
        || node.field("role")?.string()? != artifact.role.0
        || node.field("media_type")?.string()? != artifact.media_type
        || node.field("sha256")?.string()? != artifact.sha256.0
        || node.field("bytes")?.integer(1_073_741_824)? != artifact.bytes
    {
        return Err(invalid());
    }
    match artifact.display_name {
        Some(name) if node.field("display_name")?.string()? == name => (),
        None if matches!(node.field("display_name")?.kind, Kind::Null) => (),
        _ => return Err(invalid()),
    }
    Ok(())
}
fn span(node: &Node<'_>) -> Result<()> {
    node.closed(&["artifact_id", "sha256", "start", "end"])?;
    id(node.field("artifact_id")?)?;
    if !regen_core::valid_digest(node.field("sha256")?.string()?)
        || node.field("start")?.integer(2_147_483_648)?
            > node.field("end")?.integer(2_147_483_648)?
    {
        return Err(invalid());
    }
    Ok(())
}
fn diagnostic(node: &Node<'_>) -> Result<()> {
    node.closed(&[
        "code",
        "severity",
        "message",
        "phase",
        "related_ids",
        "spans",
        "units",
    ])?;
    id(node.field("code")?)?;
    text(node.field("message")?)?;
    if !["info", "warning", "error"].contains(&node.field("severity")?.string()?)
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
        .contains(&node.field("phase")?.string()?)
    {
        return Err(invalid());
    }
    let related = node.field("related_ids")?.array()?;
    let spans = node.field("spans")?.array()?;
    let units = node.field("units")?.array()?;
    if related.len() > 128 || spans.len() > 128 || units.len() > 128 {
        return Err(invalid());
    }
    let mut ids = std::collections::BTreeSet::new();
    for value in related {
        id(value)?;
        if !ids.insert(value.string()?) {
            return Err(invalid());
        }
    }
    for value in spans {
        span(value)?;
    }
    for unit in units {
        unit.closed(&[
            "id",
            "universe",
            "universe_version",
            "span",
            "occurrence",
            "path",
        ])?;
        id(unit.field("id")?)?;
        if ![
            "source_bytes",
            "lexical_trivia",
            "syntax",
            "typed_values",
            "domain_obligations",
            "program_branches",
        ]
        .contains(&unit.field("universe")?.string()?)
            || !regen_core::valid_version(unit.field("universe_version")?.string()?)
        {
            return Err(invalid());
        }
        unit.field("occurrence")?.integer(9_007_199_254_740_991)?;
        let location = unit.field("span")?;
        if !matches!(location.kind, Kind::Null) {
            span(location)?;
        }
        let path = unit.field("path")?.array()?;
        if path.len() > 64 {
            return Err(invalid());
        }
        for segment in path {
            text(segment)?;
        }
    }
    Ok(())
}
pub(crate) fn reconcile(
    call: &ModelCall<'_>,
    declarations: &[Declaration],
    outputs: &[Emitted],
) -> Result<()> {
    if outputs.is_empty() {
        return Ok(());
    }
    // Every emitted byte on a rejection must belong to the one common ModelResult report.
    if outputs.len() != 1 {
        return Err(invalid());
    }
    let output = &outputs[0];
    let declaration = declarations
        .iter()
        .find(|d| d.id == output.artifact.id())
        .ok_or_else(invalid)?;
    let profile_matches = declaration
        .profile
        .with_view(|profile| binding_matches(profile, call.model.model));
    if declaration.kind != DeclarationKind::Report
        || declaration.role != "model-result"
        || declaration.media_type != "application/json"
        || !profile_matches
    {
        return Err(invalid());
    }
    let mut limits = *call.limits;
    // Parser accounting includes the report source bytes; charge unused retained capacity too.
    limits.memory_bytes = limits
        .memory_bytes
        .saturating_sub(output.bytes.capacity().saturating_sub(output.bytes.len()) as u64);
    let parsed = Document::parse(&output.bytes, &limits)?;
    let root = parsed.root();
    root.closed(&[
        "format",
        "disposition",
        "state",
        "projection",
        "snapshot",
        "semantic_changed",
        "invalidated_snapshots",
        "diagnostics",
    ])?;
    root.field("format")?.constant("regen.model-result/1")?;
    root.field("disposition")?.constant("invalid_input")?;
    document(root.field("state")?, Some(call.state))?;
    document(root.field("snapshot")?, call.prior_snapshot)?;
    document(root.field("projection")?, None)?;
    if root.field("semantic_changed")?.boolean()?
        || !root.field("invalidated_snapshots")?.array()?.is_empty()
    {
        return Err(invalid());
    }
    let diagnostics = root.field("diagnostics")?.array()?;
    if diagnostics.len() as u64 > call.limits.diagnostics {
        return Err(Error::limit("rejection diagnostics"));
    }
    for value in diagnostics {
        diagnostic(value)?;
    }
    Ok(())
}
