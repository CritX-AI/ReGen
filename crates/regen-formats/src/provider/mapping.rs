// SPDX-License-Identifier: Apache-2.0
//! Whole-document native mapping proof. Actual typed traversal binds identities
//! and semantic addresses; no substring, opaque path, or ID is reinterpreted.
//! Nullable semantic units retain null owned spans and real context selectors.
use super::mapping_carriers::{Dispositions, Index, UnitMetadata};
use super::units::matches;
use super::{FormatProvider, Report, bounded_json, declarations, metadata_equal, read};
use crate::{
    json::{Document, Kind, Node},
    source::check_cancel,
};
use regen_core::{ArtifactStorage, Error, InvocationContext, OutputSink, Result, contracts::*};
use std::collections::BTreeMap;

struct Ledger<'a> {
    alias: &'a ArtifactRef<'a>,
    owner: &'a str,
    bytes: Vec<u8>,
    units: Vec<u8>,
}
fn group<'a>(
    inputs: &'a [&'a ArtifactRef<'a>],
    at: &mut usize,
    role: &str,
    prefix: &str,
) -> Result<&'a [&'a ArtifactRef<'a>]> {
    let begin = *at;
    while inputs
        .get(*at)
        .is_some_and(|artifact| artifact.role.0 == role)
    {
        if !matches!(role, "mapping-original" | "mapping-output")
            && inputs[*at].id.0 != format!("{prefix}-{}", *at - begin)
        {
            return Err(Error::invalid(
                "mapping_alias",
                "report alias order/identity differs from prebound protocol",
            ));
        }
        *at += 1;
    }
    Ok(&inputs[begin..*at])
}
fn owner<'a>(manifest: &'a Node<'a>, prefix: &str, ordinal: usize) -> Result<&'a str> {
    let id = if ordinal == 0 {
        prefix.to_owned()
    } else {
        format!("{prefix}-{ordinal}")
    };
    let mut matching = manifest
        .field("nodes")?
        .array()?
        .iter()
        .filter(|node| node.get("id").and_then(|node| node.string().ok()) == Some(id.as_str()));
    let node = matching
        .next()
        .ok_or_else(|| Error::missing("mapping ledger extractor node"))?;
    if matching.next().is_some() {
        return Err(Error::invalid("mapping_ledger", "duplicate extractor node"));
    }
    let inputs = node.field("inputs")?.array()?;
    if inputs.len() != 1 {
        return Err(Error::invalid(
            "mapping_ledger",
            "extractor ledger must be independently single-artifact",
        ));
    }
    inputs[0].field("artifact_id")?.string()
}
fn load<'a>(
    context: &InvocationContext<'a>,
    data: &[&'a ArtifactRef<'a>],
    units: &[&'a ArtifactRef<'a>],
    manifest: &'a Node<'a>,
    prefix: &str,
) -> Result<Vec<Ledger<'a>>> {
    if data.len() != units.len() {
        return Err(Error::invalid(
            "mapping_ledger",
            "every artifact requires one independently emitted source-unit report",
        ));
    }
    let mut result = Vec::with_capacity(data.len());
    for (ordinal, (data, units)) in data.iter().zip(units.iter()).enumerate() {
        check_cancel(context.cancellation)?;
        let owner = owner(manifest, prefix, ordinal)?;
        if data.id.0 != owner {
            return Err(Error::invalid(
                "mapping_artifact_identity",
                "data port must retain the exact original/declaration artifact ID from its independent extractor node",
            ));
        }
        result.push(Ledger {
            alias: data,
            owner,
            bytes: read(context, data, context.invocation.limits.stream_bytes)?,
            units: read(context, units, context.invocation.limits.report_bytes)?,
        });
    }
    Ok(result)
}
fn models<'a>(
    provider: &FormatProvider<'a>,
    ledgers: &'a [Ledger<'_>],
    context: &InvocationContext<'_>,
    limits: &Limits,
) -> Result<Vec<Option<crate::semantic::Model<'a>>>> {
    ledgers
        .iter()
        .map(|ledger| {
            let profile = super::profile_from_id(
                ledger.alias.profile.id.0,
                provider.profile,
                Some(&ledger.bytes),
                None,
            )?;
            super::check_profile(
                ledger.alias.profile,
                profile.id(),
                profile.contract_digest(),
            )?;
            let bound = crate::Context {
                #[cfg(feature = "html-convert")]
                html: provider.html,
                ..crate::Context::default()
            };
            crate::semantic::Model::parse_in(
                profile,
                &ledger.bytes,
                &bound,
                limits,
                context.cancellation,
            )
        })
        .collect()
}
/// The reports, unit metadata and semantic indices of verified ledgers.
type Verified<'a, 'm> = (
    Vec<Document<'a>>,
    Vec<UnitMetadata>,
    Vec<Option<crate::semantic::Index<'m>>>,
);
fn verify<'a, 'm>(
    provider: &FormatProvider<'_>,
    ledgers: &'a [Ledger<'_>],
    models: &'m [Option<crate::semantic::Model<'a>>],
    context: &InvocationContext<'_>,
    limits: &Limits,
    index_limits: &Limits,
) -> Result<Verified<'a, 'm>> {
    let mut reports = Vec::with_capacity(ledgers.len());
    let mut indices = Vec::with_capacity(ledgers.len());
    let mut metadata = Vec::with_capacity(ledgers.len());
    for (ledger, model) in ledgers.iter().zip(models) {
        let profile = super::profile_from_id(
            ledger.alias.profile.id.0,
            provider.profile,
            Some(&ledger.bytes),
            None,
        )?;
        let report = Document::parse_with_cancel(&ledger.units, limits, context.cancellation)?;
        let mut unit_metadata =
            UnitMetadata::inspect(report.root(), &ledger.units, ledger.alias, limits)?;
        let units = unit_metadata.rows(report.root())?;
        let mut at = 0;
        let mut verify = |unit: &UnitRef<'_>| {
            if !unit_metadata.verify(
                units.get(at).ok_or_else(|| {
                    Error::invalid("mapping_inventory", "independent unit report is incomplete")
                })?,
                unit,
            )? {
                return Err(Error::invalid(
                    "mapping_inventory",
                    "actual native extraction differs from independent unit report",
                ));
            }
            at += 1;
            Ok(())
        };
        let index = if let Some(model) = model {
            Some(model.index(
                profile,
                &ledger.bytes,
                ledger.owner,
                index_limits,
                context.cancellation,
                &mut verify,
            )?)
        } else {
            crate::source_units(
                profile,
                &ledger.bytes,
                ledger.owner,
                limits,
                context.cancellation,
                &mut verify,
            )?;
            None
        };
        if at != units.len() {
            return Err(Error::invalid(
                "mapping_inventory",
                "independent report contains surplus units",
            ));
        }
        reports.push(report);
        indices.push(index);
        metadata.push(unit_metadata);
    }
    Ok((reports, metadata, indices))
}
fn contains(container: &Node<'_>, unit: &UnitRef<'_>, context: &Span<'_>) -> Result<bool> {
    let span = unit.span.unwrap_or(context);
    if container.field("kind")?.string()? != "known" {
        return Ok(false);
    }
    let source = container.field("selector")?.field("span")?;
    let start = source.field("start")?.integer(1_073_741_824)?;
    let end = source.field("end")?.integer(1_073_741_824)?;
    Ok(source.field("artifact_id")?.string()? == span.artifact_id.0
        && source.field("sha256")?.string()? == span.sha256.0
        && start <= span.start
        && end >= span.end
        && start >= context.start
        && end <= context.end
        && start <= end)
}
struct EdgeIndex<'a> {
    units: BTreeMap<&'a str, Vec<&'a Node<'a>>>,
    coarse: Vec<&'a Node<'a>>,
}
impl<'a> EdgeIndex<'a> {
    fn new(
        edges: &'a [Node<'a>],
        forward: &Node<'_>,
        context: &InvocationContext<'_>,
    ) -> Result<Self> {
        let mut index = Self {
            units: BTreeMap::new(),
            coarse: Vec::new(),
        };
        for edge in edges {
            check_cancel(context.cancellation)?;
            if !metadata_equal(
                edge.field("operation")?,
                forward,
                context.invocation.evaluation.equivalence,
                context.cancellation,
            )? {
                return Err(Error::invalid(
                    "mapping_provenance",
                    "forward edge names a different prebound operation",
                ));
            }
            let output = edge.field("output")?;
            if output.field("kind")?.string()? != "known" {
                continue;
            }
            let unit = output.field("unit")?;
            if std::matches!(unit.kind, Kind::Null) {
                index.coarse.push(edge);
            } else {
                index
                    .units
                    .entry(unit.field("id")?.string()?)
                    .or_default()
                    .push(edge);
            }
        }
        Ok(index)
    }
}
fn provenance(
    edges: &EdgeIndex<'_>,
    original: &UnitRef<'_>,
    output: &UnitRef<'_>,
    source_context: &Span<'_>,
    output_context: &Span<'_>,
) -> Result<bool> {
    for edge in edges
        .units
        .get(output.id.0)
        .into_iter()
        .flatten()
        .chain(edges.coarse.iter())
    {
        if !contains(edge.field("output")?, output, output_context)? {
            continue;
        }
        let declared = edge.field("output")?.field("unit")?;
        if if std::matches!(declared.kind, Kind::Null) {
            output.span.is_none()
        } else {
            !matches(declared, output)?
        } {
            continue;
        }
        for source in edge.field("sources")?.array()? {
            if !contains(source, original, source_context)? {
                continue;
            }
            let declared = source.field("unit")?;
            if if std::matches!(declared.kind, Kind::Null) {
                original.span.is_some()
            } else {
                matches(declared, original)?
            } {
                return Ok(true);
            }
        }
    }
    Ok(false)
}
fn root(unit: &UnitRef<'_>, bytes: &[u8]) -> bool {
    *unit.universe == Universe::TypedValues
        && unit.path.is_empty()
        && unit
            .span
            .is_some_and(|span| span.start == 0 && span.end == bytes.len() as u64)
}
pub(super) fn execute(
    provider: &FormatProvider<'_>,
    context: &InvocationContext<'_>,
    sink: &mut dyn OutputSink,
) -> Result<()> {
    let invocation = context.invocation;
    let limits = invocation.limits;
    let inputs = invocation.inputs;
    let sink = &std::cell::RefCell::new(sink);
    let mut at = 0;
    let originals = group(inputs, &mut at, "mapping-original", "mapping-original")?;
    let outputs = group(inputs, &mut at, "mapping-output", "mapping-output")?;
    let original_reports = group(
        inputs,
        &mut at,
        "mapping-source-units",
        "mapping-source-units",
    )?;
    let output_reports = group(
        inputs,
        &mut at,
        "mapping-output-units",
        "mapping-output-units",
    )?;
    if originals.is_empty() || outputs.is_empty() || inputs.len() != at + 3 {
        return Err(Error::invalid(
            "mapping_inputs",
            "mapping batch lacks exact complete artifact/report groups",
        ));
    }
    for (artifact, expected) in inputs[at..].iter().zip([
        "mapping-dispositions",
        "mapping-provenance",
        "mapping-manifest",
    ]) {
        if artifact.id.0 != expected || artifact.role.0 != expected {
            return Err(Error::invalid(
                "mapping_inputs",
                "mapping control aliases differ from prebound order",
            ));
        }
    }
    // Account for all retained control trees and data before growth or parsing.
    let aggregate = inputs.iter().try_fold(0u64, |sum, artifact| {
        sum.checked_add(artifact.bytes)
            .ok_or_else(|| Error::limit("mapping input bytes"))
    })?;
    if aggregate.saturating_mul(64) > limits.memory_bytes {
        return Err(crate::source::exceeded(
            "memory_bytes",
            "contextual mapping memory admission",
            aggregate.saturating_mul(64),
            limits.memory_bytes,
            regen_core::Quantity::Bytes,
        ));
    }
    let manifest_bytes = read(context, inputs[at + 2], limits.control_bytes)?;
    let manifest = Document::parse_with_cancel(&manifest_bytes, limits, context.cancellation)?;
    manifest
        .root()
        .field("format")?
        .constant("regen.build-plan/1")?;
    let forward = manifest
        .root()
        .field("nodes")?
        .array()?
        .iter()
        .find(|node| node.get("id").and_then(|node| node.string().ok()) == Some("forward"))
        .ok_or_else(|| Error::missing("forward node in exact mapping build manifest"))?
        .field("operation")?;
    let originals = load(
        context,
        originals,
        original_reports,
        manifest.root(),
        "extractor",
    )?;
    let outputs = load(
        context,
        outputs,
        output_reports,
        manifest.root(),
        "output-extractor",
    )?;
    let mut working = *limits;
    working.memory_bytes /= 2;
    let count = (originals.len() + outputs.len()).max(1) as u64;
    let mut native_limits = *limits;
    native_limits.memory_bytes /= 3 * count;
    let mut index_limits = *limits;
    index_limits.memory_bytes /= 6 * count;
    let original_models = models(provider, &originals, context, &native_limits)?;
    let output_models = models(provider, &outputs, context, &native_limits)?;
    let (original_reports, original_metadata, original_semantics) = verify(
        provider,
        &originals,
        &original_models,
        context,
        &working,
        &index_limits,
    )?;
    let (output_reports, output_metadata, output_semantics) = verify(
        provider,
        &outputs,
        &output_models,
        context,
        &working,
        &index_limits,
    )?;
    let original_aliases = originals
        .iter()
        .map(|ledger| ledger.alias)
        .collect::<Vec<_>>();
    let output_aliases = outputs
        .iter()
        .map(|ledger| ledger.alias)
        .collect::<Vec<_>>();
    let original_index = Index::new(
        &original_reports,
        &original_metadata,
        &original_aliases,
        &working,
    )?;
    let output_index = Index::new(&output_reports, &output_metadata, &output_aliases, &working)?;
    let disposition_bytes = read(context, inputs[at], limits.report_bytes)?;
    let dispositions =
        Document::parse_with_cancel(&disposition_bytes, &working, context.cancellation)?;
    let records = Dispositions::new(
        dispositions.root(),
        &disposition_bytes,
        &original_aliases,
        &output_aliases,
    )?;
    let provenance_bytes = read(context, inputs[at + 1], limits.report_bytes)?;
    let provenance_report =
        Document::parse_with_cancel(&provenance_bytes, &working, context.cancellation)?;
    provenance_report
        .root()
        .field("format")?
        .constant("regen.provenance/1")?;
    if !regen_core::valid_digest(
        provenance_report
            .root()
            .field("invocation_sha256")?
            .string()?,
    ) {
        return Err(Error::invalid(
            "mapping_provenance",
            "forward provenance lacks an exact invocation digest",
        ));
    }
    let edges = provenance_report.root().field("edges")?.array()?;
    let edges = EdgeIndex::new(edges, forward, context)?;
    let policy = super::policy::forward(provider, context, forward)?;
    let policy_scope = match (
        policy.as_ref(),
        original_semantics.first().and_then(Option::as_ref),
        output_semantics.first().and_then(Option::as_ref),
    ) {
        (Some(policy), Some(a), Some(b)) if originals.len() == 1 && outputs.len() == 1 => {
            policy.permits(a.profile(), b.profile())
        }
        _ => false,
    };
    let declarations = declarations(context)?;
    let report = declarations
        .iter()
        .find(|report| report.role == "checked-mappings")
        .ok_or_else(|| Error::missing("checked-mappings report declaration"))?;
    let comparison = declarations
        .iter()
        .find(|report| report.role == "comparison")
        .ok_or_else(|| Error::missing("comparison report declaration"))?;
    let mut policy_declarations = declarations
        .iter()
        .filter(|report| report.role == "checked-policy-dispositions");
    let policy_report = policy_declarations.next();
    if policy_declarations.next().is_some() {
        return Err(Error::invalid(
            "mapping_policy_report",
            "loss checker report role must be unique",
        ));
    }
    if policy_report.is_some_and(|report| report.kind != OutputDeclarationKind::Report) {
        return Err(Error::invalid(
            "mapping_policy_report",
            "loss checker output must be a report",
        ));
    }
    let mut policy_rows = Vec::new();
    if policy_report.is_some() {
        crate::source::append(&mut policy_rows, b"[", limits.report_bytes)?;
    }
    let mut stream = Report::begin(
        report,
        sink,
        limits.report_bytes,
        context.cancellation,
        provider.audit,
    )?;
    let digest = regen_core::sha256(&bounded_json(invocation, limits.control_bytes)?);
    stream.write(b"{\"format\":\"regen.provenance/1\",\"invocation_sha256\":")?;
    stream.json(&digest)?;
    stream.write(b",\"edges\":[")?;
    let mut first = true;
    let mut checked = 0u64;
    let mut proposals = 0u64;
    let mut unknown = 0u64;
    let mut failed = false;
    let mut comparisons = BTreeMap::new();
    let mut seen = BTreeMap::new();
    let mut policy_checked = 0u64;
    for record in records.rows() {
        check_cancel(context.cancellation)?;
        let record = record?;
        let (source_index, source_node, expected_source) = record.source(&original_index)?;
        let source_id = source_node.id()?;
        if seen.insert(source_id, ()).is_some() {
            return Err(Error::invalid(
                "mapping_disposition",
                "duplicate original disposition",
            ));
        }
        source_node.with_view(|source| {
            if !expected_source.matches(source)? {
                return Err(Error::invalid(
                    "mapping_disposition",
                    "disposition changes original unit metadata",
                ));
            }
            match record.disposition()? {
                "mapped" | "passthrough" => (),
                "failed" => {
                    failed = true;
                    return Ok(());
                }
                "unknown" | "consumed" => {
                    unknown += 1;
                    return Ok(());
                }
                "excluded" => {
                    // Normalization excludes representation only. It cannot
                    // authorize consumed values, domain/branch obligations or
                    // arbitrary typed units, even if the documents compare equal.
                    if !record.targets()?.is_empty() {
                        return Err(Error::invalid(
                            "mapping_policy_outputs",
                            "excluded normalization occurrence has output claims",
                        ));
                    }
                    let eligible = matches!(
                        source.universe,
                        Universe::SourceBytes | Universe::LexicalTrivia | Universe::Syntax
                    ) || original_semantics[source_index]
                        .as_ref()
                        .is_some_and(|index| index.is_reference(source));
                    if !eligible || outputs.len() != 1 || originals.len() != 1 {
                        unknown += 1;
                        return Ok(());
                    }
                    let Some(policy) = policy.as_ref() else {
                        unknown += 1;
                        return Ok(());
                    };
                    if !policy_scope {
                        unknown += 1;
                        return Ok(());
                    }
                    if !policy.authorizes(record.policy()?, context)? {
                        unknown += 1;
                        return Ok(());
                    }
                    let key = (source_index, 0);
                    let result = if let Some(result) = comparisons.get(&key) {
                        *result
                    } else {
                        let result = match (&original_semantics[source_index], &output_semantics[0])
                        {
                            (Some(a), Some(b)) => {
                                let cross = policy.permits(
                                    super::profile_from_id(
                                        originals[source_index].alias.profile.id.0,
                                        provider.profile,
                                        Some(&originals[source_index].bytes),
                                        None,
                                    )?,
                                    super::profile_from_id(
                                        outputs[0].alias.profile.id.0,
                                        provider.profile,
                                        Some(&outputs[0].bytes),
                                        None,
                                    )?,
                                );
                                let selected = invocation.evaluation.equivalence;
                                let normalization = EquivalencePolicy {
                                    number: if selected.number == EquivalencePolicyNumber::IeeeBits
                                    {
                                        EquivalencePolicyNumber::ExactValue
                                    } else {
                                        selected.number
                                    },
                                    negative_zero: EquivalencePolicyNegativeZero::Distinct,
                                    ..*selected
                                };
                                match a.compare(
                                    a.document()?,
                                    b,
                                    b.document()?,
                                    &normalization,
                                    cross,
                                    context.cancellation,
                                ) {
                                    Ok(value) => Some(value),
                                    Err(error) if error.disposition == Disposition::Unsupported => {
                                        None
                                    }
                                    Err(error) => return Err(error),
                                }
                            }
                            _ => None,
                        };
                        comparisons.insert(key, result);
                        result
                    };
                    match result {
                        Some(true) => {
                            if policy_report.is_some() {
                                if policy_checked != 0 {
                                    crate::source::append(
                                        &mut policy_rows,
                                        b",",
                                        limits.report_bytes,
                                    )?;
                                }
                                record.write_checked_exclusion(source,&mut policy_rows,limits.report_bytes.min(limits.memory_bytes/8))?;
                            }
                            policy_checked += 1;
                        }
                        Some(false) => failed = true,
                        None => unknown += 1,
                    }
                    return Ok(());
                }
                _ => {
                    return Err(Error::invalid(
                        "mapping_disposition",
                        "unknown frozen disposition",
                    ));
                }
            }
            let targets = record.targets()?;
            if targets.is_empty() {
                return Err(Error::invalid(
                    "mapping_disposition",
                    "mapped occurrence lacks targets",
                ));
            }
            for target in targets {
                proposals += 1;
                let (output_index_number,target,expected_output)=record.target(target,&output_index)?;
                target.with_view(|output| {
                    if !expected_output.matches(output)? {
                        return Err(Error::invalid(
                            "mapping_disposition",
                            "target unit metadata differs from independent extraction",
                        ));
                    }
                    let source_context = Span {
                        artifact_id: &Id(originals[source_index].owner),
                        sha256: originals[source_index].alias.sha256,
                        start: 0,
                        end: originals[source_index].bytes.len() as u64,
                    };
                    let output_context = Span {
                        artifact_id: &Id(outputs[output_index_number].owner),
                        sha256: outputs[output_index_number].alias.sha256,
                        start: 0,
                        end: outputs[output_index_number].bytes.len() as u64,
                    };
                    let source_span = source.span.unwrap_or(&source_context);
                    let output_span = output.span.unwrap_or(&output_context);
                    if (source.span.is_none() || output.span.is_none())
                        && *source.universe != Universe::TypedValues
                    {
                        unknown += 1;
                        return Ok(());
                    }
                    if source.universe != output.universe
                        || !provenance(&edges, source, output, &source_context, &output_context)?
                    {
                        unknown += 1;
                        return Ok(());
                    }
                    let a = &originals[source_index].bytes;
                    let b = &outputs[output_index_number].bytes;
                    let ar = usize::try_from(source_span.start)
                        .ok()
                        .zip(usize::try_from(source_span.end).ok())
                        .and_then(|(start, end)| a.get(start..end))
                        .ok_or_else(|| {
                            Error::invalid(
                                "mapping_span",
                                "original interval exceeds original source",
                            )
                        })?;
                    let br = usize::try_from(output_span.start)
                        .ok()
                        .zip(usize::try_from(output_span.end).ok())
                        .and_then(|(start, end)| b.get(start..end))
                        .ok_or_else(|| {
                            Error::invalid("mapping_span", "output interval exceeds actual output")
                        })?;
                    let exact = ar == br;
                    let established = if *source.universe == Universe::TypedValues {
                        match (
                            &original_semantics[source_index],
                            &output_semantics[output_index_number],
                        ) {
                            (Some(a_index), Some(b_index)) => {
                                let source_node = a_index.unit(source).ok_or_else(|| {
                                    Error::invalid(
                                        "mapping_native_unit",
                                        "source identity lacks its actual emitted native node",
                                    )
                                })?;
                                let output_node = b_index.unit(output).ok_or_else(|| {
                                    Error::invalid(
                                        "mapping_native_unit",
                                        "target identity lacks its actual emitted native node",
                                    )
                                })?;
                                let source_profile = super::profile_from_id(
                                    originals[source_index].alias.profile.id.0,
                                    provider.profile,
                                    Some(&originals[source_index].bytes),
                                    None,
                                )?;
                                let target_profile = super::profile_from_id(
                                    outputs[output_index_number].alias.profile.id.0,
                                    provider.profile,
                                    Some(&outputs[output_index_number].bytes),
                                    None,
                                )?;
                                let cross = policy
                                    .as_ref()
                                    .is_some_and(|p| p.permits(source_profile, target_profile));
                                let result = if invocation.evaluation.equivalence.trivia
                                    == EquivalencePolicyTrivia::Significant
                                    && !exact
                                {
                                    if source.span.is_none() || output.span.is_none() {
                                        None
                                    } else {
                                        Some(false)
                                    }
                                } else {
                                    match a_index.compare(
                                        source_node,
                                        b_index,
                                        output_node,
                                        invocation.evaluation.equivalence,
                                        cross,
                                        context.cancellation,
                                    ) {
                                        Ok(value) => Some(value),
                                        Err(error)
                                            if error.disposition == Disposition::Unsupported =>
                                        {
                                            let span = Span {
                                                artifact_id: originals[source_index].alias.id,
                                                sha256: originals[source_index].alias.sha256,
                                                start: source_span.start,
                                                end: source_span.end,
                                            };
                                            stream
                                                .sink
                                                .borrow_mut()
                                                .diagnostic(&Diagnostic {
                                                    code: &Id(error.code),
                                                    severity: DiagnosticSeverity::Warning,
                                                    message: &Text(&error.message),
                                                    phase: DiagnosticPhase::Comparison,
                                                    related_ids: &[],
                                                    spans: &[&span],
                                                    units: &[],
                                                })
                                                .map_err(super::sink_error)?;
                                            None
                                        }
                                        Err(error) => return Err(error),
                                    }
                                };
                                if result == Some(false) {
                                    failed = true
                                }
                                result == Some(true)
                            }
                            _ if exact
                                && a == b
                                && source.occurrence.0 == output.occurrence.0
                                && source
                                    .path
                                    .iter()
                                    .map(|p| p.0)
                                    .eq(output.path.iter().map(|p| p.0)) =>
                            {
                                true
                            }
                            _ if root(source, a)
                                && root(output, b)
                                && originals[source_index].alias.profile.id.0
                                    == outputs[output_index_number].alias.profile.id.0 =>
                            {
                                match provider.compare(
                                    a,
                                    b,
                                    &crate::Context::default(),
                                        invocation.evaluation.equivalence,
                                    &working,
                                    context.cancellation,
                                ) {
                                    Ok(value) => {
                                        if !value {
                                            failed = true
                                        }
                                        value
                                    }
                                    Err(error) if error.disposition == Disposition::Unsupported => {
                                        false
                                    }
                                    Err(error) => return Err(error),
                                }
                            }
                            _ => false,
                        }
                    } else {
                        exact
                    };
                    if !established {
                        unknown += 1;
                        return Ok(());
                    }
                    let source_selector = Selector {
                        span: source_span,
                        json_pointer: None,
                    };
                    let source_location = KnownLocation {
                        kind: KnownLocationKind,
                        selector: &source_selector,
                        unit: Some(source),
                    };
                    let source_location = Location::V0(&source_location);
                    let output_selector = Selector {
                        span: output_span,
                        json_pointer: None,
                    };
                    let output_location = KnownLocation {
                        kind: KnownLocationKind,
                        selector: &output_selector,
                        unit: Some(output),
                    };
                    let output_location = Location::V0(&output_location);
                    let edge = ProvenanceEdge {
                        output: &output_location,
                        sources: &[&source_location],
                        relation: if exact && source.span.is_some() && output.span.is_some() {
                            ProvenanceEdgeRelation::Copy
                        } else {
                            ProvenanceEdgeRelation::Normalization
                        },
                        operation: invocation.operation,
                        reason: &Text(if source.span.is_none() || output.span.is_none() {
                            "Exact independently emitted nullable native units compare at actual semantic addresses; selector spans identify real whole-artifact contexts, not unit-owned intervals."
                        } else if exact {
                            "Checked actual unit interval bytes and exact native semantic address/context."
                        } else {
                            "Resolved actual independently emitted native nodes and compared complete semantic addresses under pinned policy and conversion."
                        }),
                    };
                    if !first {
                        stream.write(b",")?;
                    }
                    first = false;
                    stream.json(&edge)?;
                    checked += 1;
                    Ok(())
                })?;
            }
            Ok(())
        })?;
    }
    if seen.len() != original_index.len() {
        return Err(Error::invalid(
            "mapping_disposition",
            "original disposition denominator is incomplete",
        ));
    }
    stream.write(b"]}")?;
    stream.finish()?;
    let verdict = if failed {
        Verdict::Fail
    } else if unknown > 0 {
        Verdict::Unknown
    } else if proposals == 0 && policy_checked == 0 {
        Verdict::NotApplicable
    } else {
        Verdict::Pass
    };
    let reason = format!(
        "Checked {checked}/{proposals} native/byte mapping pairs and {policy_checked} independently authorized normalization exclusions; {unknown} remain unknown. Native identity/address comes from complete extraction, never opaque path/ordinal guesses. Nullable typed units require actual native proof and real contextual selectors; coarse origins and CommonMark non-root rendering remain unknown. Independent selection is not implementation independence."
    );
    let policy_artifact = if let Some(declaration) = policy_report {
        crate::source::append(&mut policy_rows, b"]", limits.report_bytes)?;
        let artifact = ArtifactStorage::capture(
            &declaration.id,
            &declaration.role,
            &declaration.media_type,
            declaration.profile.clone(),
            &policy_rows,
        )?;
        let mut report = Report::begin(
            declaration,
            sink,
            limits.report_bytes,
            context.cancellation,
            provider.audit,
        )?;
        report.write(&policy_rows)?;
        report.finish()?;
        Some(artifact)
    } else {
        None
    };
    let emit = |evidence: &[&ArtifactRef<'_>], sink: super::SharedSink<'_, '_>| {
        let result = DimensionResult {
            dimension: &Dimension::StructuralPreservation,
            verdict: &verdict,
            reason: &Text(&reason),
            evidence,
            comparison_artifacts: invocation.inputs,
            expected_relation: None,
        };
        // A comparison's result is the operation's product, not a record of it.
        let mut report = Report::begin(
            comparison,
            sink,
            limits.report_bytes,
            context.cancellation,
            None,
        )?;
        report.json(&result)?;
        report.finish()
    };
    if let Some(artifact) = policy_artifact {
        artifact.with_view(|artifact| {
            let mut evidence = Vec::new();
            evidence
                .try_reserve_exact(invocation.inputs.len() + 1)
                .map_err(|_| Error::limit("mapping policy evidence inventory"))?;
            evidence.extend_from_slice(invocation.inputs);
            evidence.push(artifact);
            emit(&evidence, sink)
        })
    } else {
        emit(invocation.inputs, sink)
    }
}
