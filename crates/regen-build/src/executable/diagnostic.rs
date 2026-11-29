// SPDX-License-Identifier: Apache-2.0
use crate::control::{number, protocol, text};
use regen_core::{Result, contracts::*};
use serde_json::Value;
struct S<'a> {
    id: Id<'a>,
    digest: Digest<'a>,
    start: u64,
    end: u64,
}
impl<'a> S<'a> {
    fn read(v: &'a Value) -> Result<Self> {
        Ok(Self {
            id: Id(text(v, "artifact_id")?),
            digest: Digest(text(v, "sha256")?),
            start: number(v, "start")?,
            end: number(v, "end")?,
        })
    }
    fn view(&self) -> Span<'_> {
        Span {
            artifact_id: &self.id,
            sha256: &self.digest,
            start: self.start,
            end: self.end,
        }
    }
}
struct U<'a> {
    id: Id<'a>,
    universe: Universe,
    version: Version<'a>,
    span: Option<S<'a>>,
    occurrence: Count,
    path: Vec<Text<'a>>,
}
impl<'a> U<'a> {
    fn read(v: &'a Value) -> Result<Self> {
        let universe = match text(v, "universe")? {
            "source_bytes" => Universe::SourceBytes,
            "lexical_trivia" => Universe::LexicalTrivia,
            "syntax" => Universe::Syntax,
            "typed_values" => Universe::TypedValues,
            "domain_obligations" => Universe::DomainObligations,
            "program_branches" => Universe::ProgramBranches,
            _ => return Err(protocol("diagnostic universe")),
        };
        Ok(Self {
            id: Id(text(v, "id")?),
            universe,
            version: Version(text(v, "universe_version")?),
            span: if v["span"].is_null() {
                None
            } else {
                Some(S::read(&v["span"])?)
            },
            occurrence: Count(number(v, "occurrence")?),
            path: v["path"]
                .as_array()
                .ok_or_else(|| protocol("unit path"))?
                .iter()
                .map(|v| {
                    v.as_str()
                        .map(Text)
                        .ok_or_else(|| protocol("unit path text"))
                })
                .collect::<Result<_>>()?,
        })
    }
}
pub(super) fn with_view<T>(d: &Value, f: impl FnOnce(&Diagnostic<'_>) -> T) -> Result<T> {
    let code = Id(text(d, "code")?);
    let message = Text(text(d, "message")?);
    let related: Vec<_> = d["related_ids"]
        .as_array()
        .ok_or_else(|| protocol("related IDs"))?
        .iter()
        .map(|v| v.as_str().map(Id).ok_or_else(|| protocol("related ID")))
        .collect::<Result<_>>()?;
    let refs: Vec<_> = related.iter().collect();
    let spans: Vec<_> = d["spans"]
        .as_array()
        .ok_or_else(|| protocol("diagnostic spans"))?
        .iter()
        .map(S::read)
        .collect::<Result<_>>()?;
    let span_views: Vec<_> = spans.iter().map(S::view).collect();
    let span_refs: Vec<_> = span_views.iter().collect();
    let units: Vec<_> = d["units"]
        .as_array()
        .ok_or_else(|| protocol("diagnostic units"))?
        .iter()
        .map(U::read)
        .collect::<Result<_>>()?;
    let unit_spans: Vec<_> = units.iter().map(|u| u.span.as_ref().map(S::view)).collect();
    let paths: Vec<Vec<_>> = units.iter().map(|u| u.path.iter().collect()).collect();
    let unit_views: Vec<_> = units
        .iter()
        .enumerate()
        .map(|(i, u)| UnitRef {
            id: &u.id,
            universe: &u.universe,
            universe_version: &u.version,
            span: unit_spans[i].as_ref(),
            occurrence: &u.occurrence,
            path: &paths[i],
        })
        .collect();
    let unit_refs: Vec<_> = unit_views.iter().collect();
    let severity = match text(d, "severity")? {
        "info" => DiagnosticSeverity::Info,
        "warning" => DiagnosticSeverity::Warning,
        _ => DiagnosticSeverity::Error,
    };
    let phase = match text(d, "phase")? {
        "admission" => DiagnosticPhase::Admission,
        "negotiation" => DiagnosticPhase::Negotiation,
        "input" => DiagnosticPhase::Input,
        "comparison" => DiagnosticPhase::Comparison,
        "output" => DiagnosticPhase::Output,
        "installation" => DiagnosticPhase::Installation,
        "recovery" => DiagnosticPhase::Recovery,
        _ => DiagnosticPhase::Operation,
    };
    Ok(f(&Diagnostic {
        code: &code,
        severity,
        message: &message,
        phase,
        related_ids: &refs,
        spans: &span_refs,
        units: &unit_refs,
    }))
}
