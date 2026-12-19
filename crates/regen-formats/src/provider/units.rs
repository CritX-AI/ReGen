// SPDX-License-Identifier: Apache-2.0
//! Borrowed frozen control evidence, never a data-format intermediate model.
use crate::{
    json::{Kind, Node},
    source::UNIVERSE_VERSION,
};
use regen_core::unit_identity::universe_name;
use regen_core::{Error, Result, contracts::*};

pub(super) fn matches(node: &Node<'_>, actual: &UnitRef<'_>) -> Result<bool> {
    node.closed(&[
        "id",
        "universe",
        "universe_version",
        "span",
        "occurrence",
        "path",
    ])?;
    if node.field("id")?.string()? != actual.id.0
        || node.field("universe")?.string()? != universe_name(*actual.universe)
        || node.field("universe_version")?.string()? != actual.universe_version.0
        || node.field("occurrence")?.integer(9_007_199_254_740_991)? != actual.occurrence.0
    {
        return Ok(false);
    }
    let path = node.field("path")?.array()?;
    if path.len() != actual.path.len() {
        return Ok(false);
    }
    for (node, actual) in path.iter().zip(actual.path.iter()) {
        if node.string()? != actual.0 {
            return Ok(false);
        }
    }
    let span = node.field("span")?;
    match actual.span {
        None => Ok(std::matches!(span.kind, Kind::Null)),
        Some(actual) => {
            if std::matches!(span.kind, Kind::Null) {
                return Ok(false);
            }
            span.closed(&["artifact_id", "sha256", "start", "end"])?;
            Ok(span.field("artifact_id")?.string()? == actual.artifact_id.0
                && span.field("sha256")?.string()? == actual.sha256.0
                && span.field("start")?.integer(9_007_199_254_740_991)? == actual.start
                && span.field("end")?.integer(9_007_199_254_740_991)? == actual.end)
        }
    }
}
pub(super) fn with_unit<T>(
    node: &Node<'_>,
    use_unit: impl FnOnce(&UnitRef<'_>) -> Result<T>,
) -> Result<T> {
    node.closed(&[
        "id",
        "universe",
        "universe_version",
        "span",
        "occurrence",
        "path",
    ])?;
    let id = Id(node.field("id")?.string()?);
    if !regen_core::valid_id(id.0) {
        return Err(Error::invalid("mapping_unit_id", "invalid frozen unit ID"));
    }
    let universe = match node.field("universe")?.string()? {
        "source_bytes" => Universe::SourceBytes,
        "lexical_trivia" => Universe::LexicalTrivia,
        "syntax" => Universe::Syntax,
        "typed_values" => Universe::TypedValues,
        "domain_obligations" => Universe::DomainObligations,
        "program_branches" => Universe::ProgramBranches,
        _ => return Err(Error::invalid("mapping_universe", "unknown unit universe")),
    };
    let version = Version(node.field("universe_version")?.string()?);
    if version.0 != UNIVERSE_VERSION {
        return Err(Error::invalid(
            "mapping_unit_version",
            "unknown format unit version",
        ));
    }
    let occurrence = Count(node.field("occurrence")?.integer(9_007_199_254_740_991)?);
    let path = node.field("path")?.array()?;
    if path.len() > 64 {
        return Err(crate::source::exceeded(
            "depth",
            "unit path",
            path.len() as u64,
            64,
            regen_core::Quantity::Levels,
        ));
    }
    let mut texts = [const { Text("") }; 64];
    for (slot, node) in texts.iter_mut().zip(path.iter()) {
        *slot = Text(node.string()?);
    }
    let mut references = [&Text(""); 64];
    for (slot, text) in references.iter_mut().zip(texts.iter()).take(path.len()) {
        *slot = text;
    }
    let span = node.field("span")?;
    let known = !std::matches!(span.kind, Kind::Null);
    let artifact = Id(if known {
        span.field("artifact_id")?.string()?
    } else {
        ""
    });
    let digest = Digest(if known {
        span.field("sha256")?.string()?
    } else {
        ""
    });
    let span = if known {
        span.closed(&["artifact_id", "sha256", "start", "end"])?;
        let start = span.field("start")?.integer(9_007_199_254_740_991)?;
        let end = span.field("end")?.integer(9_007_199_254_740_991)?;
        if start > end || !regen_core::valid_id(artifact.0) || !regen_core::valid_digest(digest.0) {
            return Err(Error::invalid(
                "mapping_span",
                "invalid original unit interval",
            ));
        }
        Some(Span {
            artifact_id: &artifact,
            sha256: &digest,
            start,
            end,
        })
    } else {
        None
    };
    crate::source::referenced();
    use_unit(&UnitRef {
        id: &id,
        universe: &universe,
        universe_version: &version,
        span: span.as_ref(),
        occurrence: &occurrence,
        path: &references[..path.len()],
    })
}
