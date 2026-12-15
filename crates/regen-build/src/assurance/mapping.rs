// SPDX-License-Identifier: Apache-2.0
//! Check mapped spans in their original artifacts. A substring can depend on
//! its surrounding grammar even when its bytes match the expected output.
use super::*;

pub(super) struct Proof {
    pub checked: BTreeSet<String>,
    pub authorized: BTreeSet<String>,
    pub verdict: Verdict,
    pub evidence: Vec<AcceptedArtifact>,
    pub dimension: Option<DimensionStorage>,
}
pub(super) struct Inputs<'a> {
    pub sources: &'a [(&'a ArtifactStorage, &'a dyn ArtifactReader)],
    pub outputs: &'a [(&'a ArtifactStorage, &'a dyn ArtifactReader)],
    pub source_ledger: &'a UnitLedger<'a>,
    pub output_ledger: &'a UnitLedger<'a>,
    pub source_index: &'a UnitIndex<'a>,
    pub output_index: &'a UnitIndex<'a>,
    pub forward: &'a StageResult<'a>,
    pub held: &'a [AcceptedArtifact],
    pub manifest: &'a AcceptedArtifact,
}
impl Proof {
    pub fn absent() -> Self {
        Self {
            checked: BTreeSet::new(),
            authorized: BTreeSet::new(),
            verdict: Verdict::NotRun,
            evidence: Vec::new(),
            dimension: None,
        }
    }
}
pub(super) fn ports(
    originals: &[&ArtifactStorage],
    outputs: &[&DeclarationStorage],
) -> Vec<(String, &'static str)> {
    let mut ports: Vec<_> = originals
        .iter()
        .map(|a| (a.id().to_owned(), "mapping-original"))
        .chain(outputs.iter().map(|d| (d.id.clone(), "mapping-output")))
        .collect();
    for (prefix, role, count) in [
        (
            "mapping-source-units",
            "mapping-source-units",
            originals.len(),
        ),
        (
            "mapping-output-units",
            "mapping-output-units",
            outputs.len(),
        ),
    ] {
        for index in 0..count {
            ports.push((format!("{prefix}-{index}"), role));
        }
    }
    for role in [
        "mapping-dispositions",
        "mapping-provenance",
        "mapping-manifest",
    ] {
        ports.push((role.into(), role));
    }
    ports
}
pub(super) fn prebind(
    stage: &Stage<'_>,
    originals: &[&ArtifactStorage],
    outputs: &[&DeclarationStorage],
) -> Result<()> {
    let expected = ports(originals, outputs);
    if expected
        .iter()
        .map(|(id, _)| id)
        .collect::<BTreeSet<_>>()
        .len()
        != expected.len()
    {
        return Err(Error::invalid(
            "mapping_context",
            "contextual source/target/report artifact IDs collide",
        ));
    }
    if stage.node.inputs.len() != expected.len()
        || !stage
            .node
            .inputs
            .iter()
            .zip(&expected)
            .all(|(port, (id, role))| port.artifact_id.0 == id && port.role.0 == *role)
    {
        return Err(Error::invalid(
            "mapping_context",
            "mapping comparator must bind the complete exact ordered contextual alias inventory before F",
        ));
    }
    if stage
        .node
        .resources
        .resources
        .iter()
        .any(|resource| expected.iter().any(|(id, _)| resource.artifact.id.0 == id))
        || expected
            .iter()
            .any(|(id, _)| stage.node.operation.config.artifact.id.0 == id)
    {
        return Err(Error::invalid(
            "mapping_context",
            "reserved contextual input aliases collide with prebound resources/config",
        ));
    }
    if *stage.node.operation.operation != Operation::Compare {
        return Err(Error::invalid(
            "mapping_operation",
            "contextual mapping checker must be a selected Compare operation",
        ));
    }
    let reports: Vec<_> = stage
        .declarations
        .iter()
        .filter(|d| d.role == "checked-policy-dispositions")
        .collect();
    if reports.len() > 1 || reports.iter().any(|d| d.kind != "report") {
        return Err(Error::invalid(
            "policy_check_declaration",
            "policy checker must predeclare one closed report inventory",
        ));
    }
    if !reports.is_empty()
        && !stage
            .node
            .outputs
            .iter()
            .any(|o| o.role.0 == "checked-policy-dispositions" && o.minimum == 1 && o.maximum == 1)
    {
        return Err(Error::invalid(
            "policy_check_declaration",
            "policy checker report must have exact required cardinality one",
        ));
    }
    Ok(())
}
struct Aliases<'a> {
    metadata: Vec<ArtifactStorage>,
    sources: Vec<(&'a ArtifactStorage, &'a dyn ArtifactReader)>,
}
impl ArtifactReader for Aliases<'_> {
    fn read_at(
        &self,
        artifact: &ArtifactRef<'_>,
        offset: u64,
        buffer: &mut [u8],
    ) -> std::result::Result<usize, ReadError> {
        let index = self
            .metadata
            .iter()
            .position(|a| a.matches(artifact))
            .ok_or(ReadError::UnknownHandle)?;
        let (original, reader) = self.sources[index];
        original.with_view(|a| reader.read_at(a, offset, buffer))
    }
}
pub(super) fn alias(artifact: &ArtifactStorage, id: &str, role: &str) -> Result<ArtifactStorage> {
    artifact.with_view(|a| {
        let id = Id(id);
        let role = Id(role);
        ArtifactStorage::from_view(&ArtifactRef {
            id: &id,
            role: &role,
            media_type: a.media_type,
            profile: a.profile,
            sha256: a.sha256,
            bytes: a.bytes,
            display_name: None,
        })
    })
}
fn append<'a>(
    aliases: &mut Aliases<'a>,
    artifact: &'a ArtifactStorage,
    reader: &'a dyn ArtifactReader,
    id: &str,
    role: &str,
) -> Result<()> {
    aliases.metadata.push(alias(artifact, id, role)?);
    aliases.sources.push((artifact, reader));
    Ok(())
}
pub(super) fn verify(
    stage: &Stage<'_>,
    population: &Inputs<'_>,
    context: &EvaluationContext<'_, '_, '_>,
) -> Result<Proof> {
    let Inputs {
        sources,
        outputs,
        source_ledger,
        output_ledger,
        source_index,
        output_index,
        forward,
        held,
        manifest,
    } = *population;
    let EvaluationContext {
        policy,
        schemas,
        cancel,
        limits,
        ..
    } = *context;
    let held_reader = OutputsReader(held);
    let forward_reader = OutputsReader(forward.outputs());
    let manifest_reader = OutputsReader(std::slice::from_ref(manifest));
    let mut aliases = Aliases {
        metadata: Vec::new(),
        sources: Vec::new(),
    };
    for (artifact, reader) in sources {
        append(
            &mut aliases,
            artifact,
            *reader,
            artifact.id(),
            "mapping-original",
        )?;
    }
    for (artifact, reader) in outputs {
        append(
            &mut aliases,
            artifact,
            *reader,
            artifact.id(),
            "mapping-output",
        )?;
    }
    for (prefix, role, reports) in [
        (
            "mapping-source-units",
            "mapping-source-units",
            &source_ledger.reports,
        ),
        (
            "mapping-output-units",
            "mapping-output-units",
            &output_ledger.reports,
        ),
    ] {
        for (index, binding) in reports.iter().enumerate() {
            let artifact = held
                .iter()
                .find(|a| a.metadata.with_view(|view| binding.matches(view)))
                .ok_or_else(|| {
                    Error::missing("actual independently emitted source-unit report missing")
                })?;
            append(
                &mut aliases,
                &artifact.metadata,
                &held_reader,
                &format!("{prefix}-{index}"),
                role,
            )?;
        }
    }
    for (role, source_role) in [
        ("mapping-dispositions", "dispositions"),
        ("mapping-provenance", "provenance"),
    ] {
        let artifact = report(forward, source_role)?;
        append(
            &mut aliases,
            &artifact.metadata,
            &forward_reader,
            role,
            role,
        )?;
    }
    append(
        &mut aliases,
        &manifest.metadata,
        &manifest_reader,
        "mapping-manifest",
        "mapping-manifest",
    )?;
    let inputs: Vec<_> = aliases
        .metadata
        .iter()
        .map(|a| (a, &aliases as &dyn ArtifactReader))
        .collect();
    let result = match run(stage, &inputs, context) {
        Ok(result) => result,
        Err(error) if error.disposition == Disposition::Unsupported => {
            let dimension = DimensionStorage::new(
                Dimension::StructuralPreservation,
                Verdict::Unsupported,
                format!(
                    "selected contextual mapping check unsupported: {}; mappings remain unverified",
                    error.message
                ),
                aliases.metadata,
            );
            return Ok(Proof {
                checked: BTreeSet::new(),
                authorized: BTreeSet::new(),
                verdict: Verdict::Unsupported,
                evidence: Vec::new(),
                dimension: Some(dimension),
            });
        }
        Err(error) => return Err(error),
    };
    let metadata: Vec<_> = aliases.metadata.iter().collect();
    let mut dimension = admit_dimension(
        &result,
        Dimension::StructuralPreservation,
        &metadata,
        None,
        schemas,
        limits,
    )?;
    let mut report_limits = *limits;
    report_limits.control_bytes = limits.report_bytes;
    let disposition_bytes = report_body(report(forward, "dispositions")?, limits)?;
    let disposition_records =
        compact::Records::decode_bytes(&disposition_bytes, &report_limits, schemas, cancel)?;
    drop(disposition_bytes);
    let resident = source_ledger
        .retained_unit_bytes()
        .saturating_add(output_ledger.retained_unit_bytes())
        .saturating_add(source_index.retained_bytes())
        .saturating_add(output_index.retained_bytes());
    let dispositions = disposition_records.resolve(source_index, output_index, limits, resident)?;
    report_limits.memory_bytes = limits
        .memory_bytes
        .checked_sub(resident.saturating_add(dispositions.retained_bytes()))
        .ok_or_else(|| Error::limit("checked mapping provenance storage"))?;
    let artifact = report(&result, "checked-mappings")?;
    let provenance_bytes = report_body(artifact, limits)?;
    let provenance = control::ProvenanceRows::new(&provenance_bytes, &report_limits, schemas)?;
    if provenance.invocation() != result.invocation.metadata.digest() {
        return Err(Error::invalid(
            "mapping_invocation",
            "checked mappings replayed from a different exact C invocation",
        ));
    }
    let mut pairs = BTreeSet::new();
    let expected_operation = crate::operation_json(stage.node.operation, limits.control_bytes)?;
    provenance.visit(&report_limits, schemas, cancel, |value| {
        let edge: EdgeStorage = serde_json::from_value(value)
            .map_err(|error| Error::invalid("mapping_schema", error.to_string()))?;
        if edge.reason.is_empty()
            || edge.sources.len() != 1
            || ![
                ProvenanceEdgeRelation::Copy,
                ProvenanceEdgeRelation::Normalization,
            ]
            .contains(&edge.relation)
            || edge
                .operation
                .with_view(|op| crate::operation_json(op, limits.control_bytes))?
                != expected_operation
        {
            return Err(Error::invalid(
                "mapping_relation",
                "checked mapping must bind one exact independently checked source/target pair and selected comparator operation",
            ));
        }
        let source = location(&edge.sources[0],source_index)?;
        let output = location(&edge.output,output_index)?;
        let (Some((_,source)), Some((_,output))) = (source, output) else {
            return Ok(());
        };
        // Coarse/unknown locations never establish per-unit preservation. Raw
        // byte/lexical ownership is verified directly by the host, not by C.
        if [Universe::SourceBytes, Universe::LexicalTrivia].contains(&source.universe) {
            return Ok(());
        }
        if source.universe != output.universe
            || !dispositions.iter().any(|r| {
                r.unit == source
                    && matches!(
                        r.disposition,
                        DispositionRecordDisposition::Mapped
                            | DispositionRecordDisposition::Passthrough
                    )
                    && r.outputs.iter().any(|u| u == output)
            })
        {
            return Err(Error::invalid(
                "mapping_pair",
                "comparator attests a pair absent from the exact requested mapping dispositions",
            ));
        }
        if !pairs.insert((source.id.as_str(), output.id.as_str())) {
            return Err(Error::invalid(
                "mapping_pair",
                "duplicate checked mapping pair",
            ));
        }
        Ok(())
    })?;
    let mut checked = BTreeSet::new();
    if dimension.verdict == Verdict::Pass {
        for record in &dispositions {
            if matches!(
                record.disposition,
                DispositionRecordDisposition::Mapped | DispositionRecordDisposition::Passthrough
            ) && record.outputs.len() == 1
                && record.outputs.iter().next().is_some_and(|output| {
                    pairs.contains(&(record.unit.id.as_str(), output.id.as_str()))
                })
            {
                checked.insert(record.unit.id.clone());
            }
        }
    }
    let mut authorized = BTreeSet::new();
    if stage
        .declarations
        .iter()
        .any(|d| d.role == "checked-policy-dispositions")
    {
        let losses = report(&result, "checked-policy-dispositions")?;
        if !losses.metadata.with_view(|expected| {
            dimension
                .evidence
                .iter()
                .any(|binding| binding.matches(expected))
        }) {
            return Err(Error::invalid(
                "policy_check_binding",
                "comparison must bind the exact companion policy-check report in its evidence inventory",
            ));
        }
        let value = schema_value(&report_body(losses, limits)?, &report_limits)?;
        for row in value.as_array().ok_or_else(|| {
            Error::invalid(
                "policy_check_schema",
                "checked policy dispositions must be a closed array",
            )
        })? {
            schemas.check("DispositionRecord", row)?;
        }
        let rows: Vec<DispositionStorage> =
            decode(&report_body(losses, limits)?, limits, limits.report_bytes)?;
        for row in &rows {
            crate::check_cancel(cancel)?;
            if !matches!(
                row.disposition,
                DispositionRecordDisposition::Consumed | DispositionRecordDisposition::Excluded
            ) || !authorized.insert(row.unit.id.clone())
            {
                return Err(Error::invalid(
                    "policy_check_unit",
                    "policy evidence repeats a unit or attests a non-loss disposition",
                ));
            }
            let original = dispositions
                .iter()
                .find(|record| record.unit.id == row.unit.id)
                .ok_or_else(|| {
                    Error::invalid(
                        "policy_check_unit",
                        "policy evidence names a foreign original unit",
                    )
                })?;
            if !original.matches(row) {
                return Err(Error::invalid(
                    "policy_check_record",
                    "policy evidence rebinds the exact F unit/disposition/policy/output record",
                ));
            }
            if !source_index
                .get(&row.unit.id)
                .is_some_and(|unit| *unit == &row.unit)
            {
                return Err(Error::invalid(
                    "policy_check_unit",
                    "policy evidence does not match independently extracted source unit",
                ));
            }
            let bound = row.policy.as_ref().ok_or_else(|| {
                Error::invalid(
                    "policy_check_policy",
                    "policy evidence omits selected loss policy",
                )
            })?;
            if !policy
                .equivalence
                .allowed_losses
                .iter()
                .any(|id| id.0 == bound.id())
                || !stage.node.resources.resources.iter().any(|resource| {
                    resource.artifact.id.0 == bound.id()
                        && resource.artifact.profile.version.0 == bound.version()
                        && resource.artifact.sha256.0 == bound.digest()
                })
            {
                return Err(Error::invalid(
                    "policy_check_policy",
                    "independent checker must select the same exact allowed loss-policy artifact",
                ));
            }
        }
        if dimension.verdict != Verdict::Pass {
            authorized.clear();
        }
    }
    dimension.evidence.extend([
        result.invocation.metadata.clone(),
        artifact.metadata.clone(),
    ]);
    let verdict = dimension.verdict;
    let result = result.into_completed();
    let mut evidence = vec![result.invocation];
    evidence.extend(result.process);
    evidence.extend(result.transport);
    evidence.extend(result.generation.outputs);
    Ok(Proof {
        checked,
        authorized,
        verdict,
        evidence,
        dimension: Some(dimension),
    })
}
