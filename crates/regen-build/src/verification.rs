// SPDX-License-Identifier: Apache-2.0
//! Pure supplied-byte admission of the frozen AssuranceReport contract.
//!
//! This checks the native schema, original manifest/invocation, complete declared
//! source/resource/output/evidence byte bindings and implementation content
//! identities. It does not execute a provider, repeat comparison, reconstruct
//! omitted originals, authenticate the producer, qualify isolation, establish a
//! reported dimension, or grant acceptance/authority. Original report bytes and
//! native dispositions are retained, including unknown/unsupported/not-run data.
use crate::{assurance::metadata::DimensionStorage, control};
use regen_core::{
    ArtifactReader, ArtifactStorage, Cancellation, CommonContract, Error, Result, contracts::*,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Native binding-validation result, not a fresh assurance execution receipt.
/// `dimensions` and `byte_comparisons` remain supplied producer/host assertions.
/// Provenance, coverage, diagnostics, isolation and independence flags are kept in
/// `report` exactly as supplied; no rewritten report or promoted verdict exists.
pub struct VerifiedAssurance<'a> {
    pub report: &'a [u8],
    pub manifest: &'a [u8],
    pub invocation: &'a [u8],
    pub disposition: Disposition,
    pub dimensions: Vec<DimensionStorage>,
    pub byte_comparisons: Vec<DimensionStorage>,
    /// Requested dimensions omitted by the report remain explicitly missing.
    pub missing_dimensions: Vec<Dimension>,
    pub verified_artifacts: Vec<&'a ArtifactStorage>,
}
impl std::fmt::Debug for VerifiedAssurance<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VerifiedAssurance")
            .field("disposition", &self.disposition)
            .field("dimensions", &self.dimensions.len())
            .field("verified_artifacts", &self.verified_artifacts.len())
            .finish_non_exhaustive()
    }
}

fn invalid(message: impl Into<String>) -> Error {
    Error::invalid("assurance_receipt_binding", message)
}
fn array<'a>(value: &'a Value, name: &str) -> Result<&'a [Value]> {
    value
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| invalid(name))
}
fn decode<T: serde::de::DeserializeOwned>(value: &Value) -> Result<T> {
    T::deserialize(value).map_err(|error| invalid(error.to_string()))
}
fn equal<T: serde::Serialize>(actual: &Value, expected: &T) -> Result<()> {
    // This is only schema-admitted fixed control metadata, never data-format IR.
    if actual != &serde_json::to_value(expected).map_err(|e| invalid(e.to_string()))? {
        return Err(invalid("original native metadata differs from receipt"));
    }
    Ok(())
}

struct Verification<'scope, 'a> {
    known: BTreeMap<&'a str, &'a ArtifactStorage>,
    verified: BTreeMap<&'a str, &'a ArtifactStorage>,
    descriptors: BTreeMap<&'a str, (String, String, String)>,
    reader: &'scope dyn ArtifactReader,
    limits: &'scope Limits,
    cancel: &'scope dyn Cancellation,
    total: u64,
}
impl<'scope, 'a> Verification<'scope, 'a> {
    fn artifact(&mut self, value: &Value) -> Result<()> {
        let metadata: ArtifactStorage = decode(value)?;
        metadata.with_view(|artifact| self.binding(artifact))
    }
    fn binding(&mut self, artifact: &ArtifactRef<'_>) -> Result<()> {
        regen_core::validate_artifact(artifact)?;
        if control::common_contract(artifact.profile.id.0)?.is_some() {
            CommonContract::from_binding(artifact.profile)?;
        }
        let known = *self
            .known
            .get(artifact.id.0)
            .ok_or_else(|| Error::missing("receipt artifact bytes unavailable"))?;
        if !known.matches(artifact) {
            return Err(invalid(
                "artifact identity/role/profile differs from original",
            ));
        }
        if self.verified.contains_key(known.id()) {
            return Ok(());
        }
        crate::check_cancel(self.cancel)?;
        self.total = self
            .total
            .checked_add(known.len())
            .ok_or_else(|| Error::limit("receipt closure bytes"))?;
        if self.total > self.limits.input_resource_bytes || known.len() > self.limits.stream_bytes {
            return Err(Error::limit("receipt closure bytes"));
        }
        let mut hash = regen_core::StreamHasher::new();
        let mut buffer = [0u8; 16_384];
        let mut offset = 0;
        while offset < known.len() {
            crate::check_cancel(self.cancel)?;
            let count = (known.len() - offset).min(buffer.len() as u64) as usize;
            let actual = self
                .reader
                .read_at(artifact, offset, &mut buffer[..count])
                .map_err(|e| Error::missing(format!("receipt artifact read: {e:?}")))?;
            if actual == 0 || actual > count {
                return Err(invalid("short/overlong original artifact read"));
            }
            hash.update(&buffer[..actual]);
            offset += actual as u64;
        }
        if self
            .reader
            .read_at(artifact, offset, &mut buffer[..1])
            .map_err(|e| Error::missing(format!("receipt artifact EOF: {e:?}")))?
            != 0
            || hash.finish() != known.digest()
        {
            return Err(invalid("original artifact length/digest differs"));
        }
        self.verified.insert(known.id(), known);
        Ok(())
    }
    fn content(&mut self, digest: &str, bytes: Option<u64>) -> Result<&'a ArtifactStorage> {
        let known = self
            .known
            .values()
            .copied()
            .find(|a| a.digest() == digest && bytes.is_none_or(|n| a.len() == n))
            .ok_or_else(|| {
                Error::missing("implementation/specification content bytes unavailable")
            })?;
        known.with_view(|artifact| self.binding(artifact))?;
        Ok(known)
    }
    /// The owning frozen schema has already admitted these metadata objects.
    /// No arbitrary payload is parsed or searched for artifact-looking fields.
    fn references(&mut self, value: &Value, depth: u64) -> Result<()> {
        if depth > self.limits.depth {
            return Err(Error::limit("receipt metadata depth"));
        }
        match value {
            Value::Object(object) => {
                if object.contains_key("media_type")
                    && object.contains_key("profile")
                    && object.contains_key("role")
                    && object.contains_key("display_name")
                    && object.contains_key("sha256")
                    && object.contains_key("bytes")
                {
                    return self.artifact(value);
                }
                if object.contains_key("adapter_id") && object.contains_key("package_sha256") {
                    let package = value["package_sha256"]
                        .as_str()
                        .ok_or_else(|| invalid("package digest"))?;
                    let descriptor = value["descriptor_sha256"]
                        .as_str()
                        .ok_or_else(|| invalid("descriptor digest"))?;
                    self.content(package, None)?;
                    let artifact = self.content(descriptor, None)?;
                    if !self.descriptors.contains_key(artifact.id()) {
                        let bytes = artifact.with_view(|a| {
                            crate::read(self.reader, a, self.limits.control_bytes)
                        })?;
                        let decoded = control::parse(&bytes, self.limits)?;
                        control::Schemas::declared(&decoded)?
                            .check("AdapterDescriptor", &decoded)?;
                        self.descriptors.insert(
                            artifact.id(),
                            (
                                decoded["id"]
                                    .as_str()
                                    .ok_or_else(|| invalid("descriptor id"))?
                                    .to_owned(),
                                decoded["version"]
                                    .as_str()
                                    .ok_or_else(|| invalid("descriptor version"))?
                                    .to_owned(),
                                decoded["package_sha256"]
                                    .as_str()
                                    .ok_or_else(|| invalid("descriptor package"))?
                                    .to_owned(),
                            ),
                        );
                    }
                    let observed = &self.descriptors[artifact.id()];
                    if value["adapter_id"].as_str() != Some(observed.0.as_str())
                        || value["version"].as_str() != Some(observed.1.as_str())
                        || package != observed.2.as_str()
                    {
                        return Err(invalid("implementation differs from original descriptor"));
                    }
                }
                // Native ByteBinding references (implementation runtime, relation
                // specification and platform runtime) also require actual bytes.
                if object.len() == 2
                    && object.contains_key("sha256")
                    && object.contains_key("bytes")
                {
                    self.content(
                        value["sha256"]
                            .as_str()
                            .ok_or_else(|| invalid("content digest"))?,
                        Some(
                            value["bytes"]
                                .as_u64()
                                .ok_or_else(|| invalid("content length"))?,
                        ),
                    )?;
                }
                for child in object.values() {
                    self.references(child, depth + 1)?;
                }
            }
            Value::Array(values) => {
                for child in values {
                    self.references(child, depth + 1)?;
                }
            }
            _ => (),
        }
        Ok(())
    }
}

/// Admit an exact supplied AssuranceReport through its owning frozen schema and
/// verify original byte closure without executing or recomputing claimed outcomes.
/// `bindings` must include implementation package/descriptor/runtime bytes as
/// well as referenced inputs, resources, declarations, outputs and evidence.
/// Unavailable bytes fail closed; equal content does not collapse artifact roles.
pub fn verify_assurance_json<'a>(
    report_bytes: &'a [u8],
    manifest_bytes: &'a [u8],
    invocation_bytes: &'a [u8],
    bindings: &[&'a ArtifactStorage],
    reader: &dyn ArtifactReader,
    limits: &Limits,
    cancellation: &dyn Cancellation,
) -> Result<VerifiedAssurance<'a>> {
    limits.validate()?;
    crate::check_cancel(cancellation)?;
    if report_bytes.len() as u64 > limits.report_bytes
        || manifest_bytes.len() as u64 > regen_core::site_accounting::plan_bytes(limits)
        || invocation_bytes.len() as u64 > limits.control_bytes
        || bindings.len() as u64
            > limits
                .artifacts
                .saturating_add(limits.resources)
                .saturating_add(limits.outputs)
                .saturating_add(limits.streams)
    {
        return Err(Error::limit("receipt control bytes/population"));
    }
    let mut report_limits = *limits;
    report_limits.control_bytes = limits.report_bytes;
    let (report, report_storage) = control::parse_with_storage(report_bytes, &report_limits)?;
    let plan_limits = Limits {
        control_bytes: regen_core::site_accounting::plan_bytes(limits),
        ..*limits
    };
    let (manifest, manifest_storage) = control::parse_with_storage(manifest_bytes, &plan_limits)?;
    let (invocation, invocation_storage) = control::parse_with_storage(invocation_bytes, limits)?;
    if report_storage
        .checked_add(manifest_storage)
        .and_then(|n| n.checked_add(invocation_storage))
        .is_none_or(|n| n > limits.memory_bytes / 2)
    {
        return Err(Error::limit("receipt aggregate metadata storage"));
    }
    let schemas = control::Schemas::new()?;
    schemas.check("AssuranceReport", &report)?;
    control::Schemas::declared(&invocation)?.check("Invocation", &invocation)?;
    let mut verification = Verification {
        known: BTreeMap::new(),
        verified: BTreeMap::new(),
        reader,
        limits,
        cancel: cancellation,
        total: 0,
        descriptors: BTreeMap::new(),
    };
    for artifact in bindings {
        artifact.validate()?;
        if verification.known.insert(artifact.id(), artifact).is_some() {
            return Err(invalid("duplicate supplied artifact identity"));
        }
    }
    let config_schemas: Vec<regen_core::BindingStorage> = decode(&report["config_schemas"])?;
    for binding in &config_schemas {
        binding.validate()?;
        verification.content(binding.digest(), None)?;
    }
    let manifest_artifact: ArtifactStorage = decode(&report["scope"]["manifest"])?;
    manifest_artifact.verify(manifest_bytes)?;
    let manifest_contract = manifest_artifact
        .profile()
        .with_view(CommonContract::from_binding)?;
    control::Schemas::for_contract(manifest_contract)?.check("BuildPlan", &manifest)?;
    let invocation_artifact: ArtifactStorage = decode(&report["invocation"])?;
    invocation_artifact.verify(invocation_bytes)?;
    let invocation_contract = invocation_artifact
        .profile()
        .with_view(CommonContract::from_binding)?;
    if invocation.get("contract_major").and_then(Value::as_u64) != Some(invocation_contract.major())
    {
        return Err(invalid(
            "invocation profile differs from its declared common contract",
        ));
    }
    let document =
        regen_formats::json::Document::parse_with_cancel(manifest_bytes, limits, cancellation)?;
    crate::wire::with_plan(&document, |plan| {
        if !plan.destinations.is_empty() {
            return Err(invalid("assurance manifest cannot install outputs"));
        }
        let mut forwards = plan.nodes.iter().copied().filter(|n| n.id.0 == "forward");
        let forward = forwards
            .next()
            .ok_or_else(|| invalid("original forward stage required"))?;
        if forwards.next().is_some() {
            return Err(invalid("duplicate original forward stage"));
        }
        plan.limits.validate()?;
        equal(
            &manifest["limits"],
            &crate::selected_limits(plan.limits, limits),
        )?;
        equal(&report["host"]["limits"], plan.limits)?;
        let effective: Limits = decode(&invocation["limits"])?;
        effective.validate()?;
        equal(
            &invocation["limits"],
            &crate::selected_limits(&effective, plan.limits),
        )?;
        let mut platforms = forward
            .resources
            .resources
            .iter()
            .filter(|r| r.artifact.role.0 == "platform");
        let platform = platforms
            .next()
            .ok_or_else(|| invalid("original platform resource required"))?;
        if platforms.next().is_some() {
            return Err(invalid("duplicate original platform resource"));
        }
        let platform_bytes = crate::read(reader, platform.artifact, limits.control_bytes)?;
        let platform = control::parse(&platform_bytes, limits)?;
        schemas.check("Platform", &platform)?;
        for key in [
            "os",
            "architecture",
            "target",
            "toolchain",
            "runtime_closure",
            "environment_sha256",
        ] {
            if report["host"]["platform"][key] != platform[key] {
                return Err(invalid("reported platform differs from original resource"));
            }
        }
        equal(&report["forward"], forward.operation)?;
        equal(&invocation["operation"], forward.operation)?;
        equal(&report["resources"], forward.resources)?;
        equal(&invocation["resources"], forward.resources)?;
        equal(&invocation["expected_outputs"], &forward.outputs)?;
        if report["host"]["outputs"] != report["output_inventory"]
            || report["output_inventory"]["request_id"] != invocation["request_id"]
        {
            return Err(invalid("host/output inventory or original request differs"));
        }
        let mut originals = Vec::with_capacity(forward.inputs.len());
        let mut ids = BTreeSet::new();
        for port in forward.inputs {
            let artifact = plan
                .inputs
                .iter()
                .copied()
                .find(|a| a.id.0 == port.artifact_id.0)
                .ok_or_else(|| invalid("forward source missing from manifest"))?;
            if artifact.role.0 != port.role.0 || !ids.insert(artifact.id.0) {
                return Err(invalid("original source role/order/population differs"));
            }
            originals.push(artifact);
        }
        if originals.is_empty() || originals.len() != plan.inputs.len() {
            return Err(invalid("complete original input population required"));
        }
        equal(&invocation["inputs"], &originals)?;
        equal(&report["host"]["inputs"], &originals)?;
        let mut sources = originals;
        for resource in forward.resources.resources.iter().filter(|r| {
            matches!(
                r.kind,
                ResourceKind::Template
                    | ResourceKind::Include
                    | ResourceKind::Import
                    | ResourceKind::Partial
            ) || r.artifact.role.0 == "structural-source"
        }) {
            if !sources.iter().any(|a| a.id.0 == resource.artifact.id.0) {
                sources.push(resource.artifact);
            }
        }
        equal(&report["source_inventory"], &sources)?;
        let policy_artifact = crate::bound_policy_resource(forward)?;
        let policy_bytes = crate::read(reader, policy_artifact, limits.control_bytes)?;
        let policy = control::parse(&policy_bytes, limits)?;
        control::Schemas::for_contract(CommonContract::from_binding(policy_artifact.profile)?)?
            .check("EvaluationPolicy", &policy)?;
        if invocation["evaluation"] != policy {
            return Err(invalid("original invocation policy differs"));
        }
        for key in ["inverse", "comparator", "extractor", "expected_relation"] {
            if report[key] != policy[key] {
                return Err(invalid(
                    "selected auxiliary/relation differs from original policy",
                ));
            }
        }
        if report["output_inventory"]["inverse_mode"] != policy["inverse_mode"] {
            return Err(invalid("inverse payload mode differs from original policy"));
        }
        // Every precommitted stage/resource remains in the required closure,
        // including an auxiliary that reported unsupported or did not execute.
        for node in plan.nodes {
            if crate::resource_closure_sha256(node.resources)? != node.resources.closure_sha256.0 {
                return Err(invalid("original stage resource closure digest differs"));
            }
            verification.binding(node.operation.config.artifact)?;
            if !config_schemas.iter().any(|binding| {
                binding.with_view(|b| crate::binding_equal(b, node.operation.config.schema))
            }) {
                return Err(invalid("original configuration schema omitted/rebound"));
            }
        }
        Ok(())
    })?;
    drop(document);
    verification.references(&manifest, 0)?;
    verification.references(&invocation, 0)?;
    verification.references(&report, 0)?;
    validate_outputs(
        &report,
        &invocation,
        &mut verification,
        &schemas,
        reader,
        limits,
    )?;
    validate_spans(&report, &verification, 0)?;
    let disposition = decode(&report["disposition"])?;
    let dimensions: Vec<DimensionStorage> = decode(&report["provider"]["dimensions"])?;
    let byte_comparisons: Vec<DimensionStorage> = decode(&report["host"]["byte_comparisons"])?;
    let requested: Vec<Dimension> = decode(&invocation["evaluation"]["dimensions"])?;
    let mut seen = BTreeSet::new();
    for dimension in dimensions.iter().chain(&byte_comparisons) {
        if !seen.insert(dimension.dimension) {
            return Err(invalid("duplicate dimension disposition"));
        }
    }
    let missing_dimensions = requested
        .into_iter()
        .filter(|dimension| !seen.contains(dimension))
        .collect();
    // Free decoded metadata before returning borrowed originals and typed native
    // dispositions. The original report, not this temporary view, owns fidelity.
    drop(report);
    crate::check_cancel(cancellation)?;
    Ok(VerifiedAssurance {
        report: report_bytes,
        manifest: manifest_bytes,
        invocation: invocation_bytes,
        disposition,
        dimensions,
        byte_comparisons,
        missing_dimensions,
        verified_artifacts: verification.verified.into_values().collect(),
    })
}

fn validate_outputs(
    report: &Value,
    invocation: &Value,
    verification: &mut Verification<'_, '_>,
    schemas: &control::Schemas,
    reader: &dyn ArtifactReader,
    limits: &Limits,
) -> Result<()> {
    let resources = array(&invocation["resources"]["resources"], "original resources")?;
    crate::assurance::individual_declarations(
        resources
            .iter()
            .filter_map(|r| r.pointer("/artifact/role").and_then(Value::as_str)),
    )?;
    let mut declarations = Vec::new();
    for resource in resources {
        if resource["artifact"]["role"] != crate::OUTPUT_DECLARATION_ROLE {
            continue;
        }
        let metadata: ArtifactStorage = decode(&resource["artifact"])?;
        let bytes = metadata.with_view(|a| crate::read(reader, a, limits.control_bytes))?;
        let value = control::parse(&bytes, limits)?;
        schemas.check("OutputDeclaration", &value)?;
        declarations.push(crate::DeclarationStorage::from_json(&bytes)?);
        let declaration = declarations.last().expect("just inserted declaration");
        declaration.with_view(|d| {
            if d.kind != OutputDeclarationKind::Report
                || !["output-inventory", "provenance"].contains(&d.role.0)
            {
                return Ok(());
            }
            let original = *verification
                .known
                .get(d.id.0)
                .ok_or_else(|| Error::missing("original declared forward Report unavailable"))?;
            original.with_view(|a| {
                if a.role.0 != d.role.0
                    || a.media_type != d.media_type
                    || !crate::binding_equal(a.profile, d.profile)
                    || a.bytes > d.maximum_bytes
                {
                    return Err(invalid("original Report differs from declaration"));
                }
                verification.binding(a)?;
                let bytes = crate::read(reader, a, limits.report_bytes)?;
                let mut report_limits = *limits;
                report_limits.control_bytes = limits.report_bytes;
                if d.role.0 == "output-inventory" {
                    let value = control::parse(&bytes, &report_limits)?;
                    schemas.check("OutputInventory", &value)?;
                    if value != report["output_inventory"] {
                        return Err(invalid("original output Report differs"));
                    }
                } else {
                    let provenance = control::ProvenanceRows::new(&bytes, &report_limits, schemas)?;
                    let cancel = verification.cancel;
                    provenance.visit(&report_limits, schemas, cancel, |edge| {
                        validate_spans(&edge, verification, 2)
                    })?;
                    equal(&report["provider"]["provenance"], a)?;
                    if Some(provenance.invocation()) != report["invocation"]["sha256"].as_str() {
                        return Err(invalid("provenance names another original invocation"));
                    }
                }
                Ok(())
            })
        })?;
    }
    let entries = array(&report["output_inventory"]["entries"], "output entries")?;
    let mut ids = BTreeSet::new();
    for entry in entries {
        let artifact: ArtifactStorage = decode(&entry["artifact"])?;
        if !ids.insert(artifact.id().to_owned()) {
            return Err(invalid("duplicate output occurrence"));
        }
        let declaration = declarations
            .iter()
            .find(|d| d.id() == artifact.id())
            .ok_or_else(|| invalid("output absent from original declarations"))?;
        declaration.with_view(|d| {
            artifact.with_view(|a| {
                equal(&entry["kind"], &d.kind)?;
                if a.role.0 != d.role.0
                    || a.media_type != d.media_type
                    || !crate::binding_equal(a.profile, d.profile)
                    || a.bytes > d.maximum_bytes
                {
                    return Err(invalid("output binding differs from original declaration"));
                }
                Ok(())
            })
        })?;
    }
    for declaration in &declarations {
        declaration.with_view(|d| {
            if d.kind == OutputDeclarationKind::PrimaryRequired && !ids.contains(d.id.0) {
                return Err(invalid("required declared output omitted"));
            }
            Ok(())
        })?;
    }
    if entries.len() as u64 > limits.outputs || verification.total > limits.input_resource_bytes {
        return Err(Error::limit("receipt output population"));
    }
    Ok(())
}

#[test]
fn a_table_and_empty_inventory_cannot_admit_an_assurance_receipt() -> Result<()> {
    let schemas = control::Schemas::new()?;
    let limits = Limits::bounded();
    let reader = regen_core::BorrowedReader::default();
    let mut verification = Verification {
        known: BTreeMap::new(),
        verified: BTreeMap::new(),
        descriptors: BTreeMap::new(),
        limits: &limits,
        reader: &reader,
        cancel: &regen_core::NeverCancel,
        total: 0,
    };
    let invocation = serde_json::json!({"resources":{"resources":[{"artifact":{"role":crate::OUTPUT_DECLARATION_TABLE_ROLE,"bytes":0}}]}});
    let report = serde_json::json!({"output_inventory":{"entries":[]}});
    assert!(
        matches!(validate_outputs(&report, &invocation, &mut verification, &schemas, &reader, &limits), Err(error) if error.disposition == Disposition::Unsupported)
    );
    Ok(())
}
fn validate_spans(value: &Value, verification: &Verification<'_, '_>, depth: u64) -> Result<()> {
    if depth > verification.limits.depth {
        return Err(Error::limit("receipt span depth"));
    }
    match value {
        Value::Object(object) => {
            if object.contains_key("artifact_id")
                && object.contains_key("sha256")
                && object.contains_key("start")
                && object.contains_key("end")
            {
                let id = value["artifact_id"]
                    .as_str()
                    .ok_or_else(|| invalid("span owner"))?;
                let artifact = verification
                    .verified
                    .get(id)
                    .ok_or_else(|| invalid("span owner outside verified closure"))?;
                let start = value["start"]
                    .as_u64()
                    .ok_or_else(|| invalid("span start"))?;
                let end = value["end"].as_u64().ok_or_else(|| invalid("span end"))?;
                if value["sha256"].as_str() != Some(artifact.digest())
                    || start > end
                    || end > artifact.len()
                {
                    return Err(invalid("original source span differs from verified bytes"));
                }
            }
            for child in object.values() {
                validate_spans(child, verification, depth + 1)?;
            }
        }
        Value::Array(values) => {
            for child in values {
                validate_spans(child, verification, depth + 1)?;
            }
        }
        _ => (),
    }
    Ok(())
}

/// The original DB wrapper, including its unmodified losses and finite case
/// assertions. Validation is not a new DB capture, import, comparison or proof.
pub struct VerifiedDbVerification<'a> {
    pub receipt: &'a [u8],
    pub profile: DbProfile,
    pub codec_policy: regen_core::BindingStorage,
    /// Supplied content witness. The DB owner resolves the exact native-config
    /// resource occurrence; shared-schema admission alone does not select it.
    pub codec_policy_artifact: &'a ArtifactStorage,
    pub cases: Vec<&'a ArtifactStorage>,
    pub assurance: VerifiedAssurance<'a>,
    pub verified_artifacts: Vec<&'a ArtifactStorage>,
}
impl std::fmt::Debug for VerifiedDbVerification<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VerifiedDbVerification")
            .field("profile", &self.profile)
            .field("cases", &self.cases.len())
            .field("assurance", &self.assurance)
            .finish_non_exhaustive()
    }
}

/// Closed native transformation-receipt family; neither variant grants a
/// passing assurance result merely because its schema and bindings validate.
#[derive(Debug)]
pub enum VerifiedTransformation<'a> {
    Assurance(VerifiedAssurance<'a>),
    Database(VerifiedDbVerification<'a>),
}

/// Admit the two frozen supplied transformation receipt families. A DB wrapper's
/// embedded report is borrowed from its exact original byte span, never generated
/// by serializing a decoded JSON value. Unknown formats fail closed.
/// This generic layer admits frozen shared-schema and original byte bindings.
/// For the DB variant, the codec owner must additionally admit the exact policy
/// and original native config/package selection (regen-db's pure
/// `provider::validate_receipt_binding`); a wrapper label is not DB evidence.
pub fn verify_transformation_json<'a>(
    receipt_bytes: &'a [u8],
    manifest_bytes: &'a [u8],
    invocation_bytes: &'a [u8],
    bindings: &[&'a ArtifactStorage],
    reader: &dyn ArtifactReader,
    limits: &Limits,
    cancellation: &dyn Cancellation,
) -> Result<VerifiedTransformation<'a>> {
    limits.validate()?;
    crate::check_cancel(cancellation)?;
    if receipt_bytes.len() as u64 > limits.report_bytes {
        return Err(Error::limit("transformation receipt bytes"));
    }
    let mut report_limits = *limits;
    report_limits.control_bytes = limits.report_bytes;
    let document =
        regen_formats::json::Document::parse_with_cancel(receipt_bytes, limits, cancellation)?;
    match document.root().field("format")?.string()? {
        "regen.assurance/1" => {
            drop(document);
            Ok(VerifiedTransformation::Assurance(verify_assurance_json(
                receipt_bytes,
                manifest_bytes,
                invocation_bytes,
                bindings,
                reader,
                limits,
                cancellation,
            )?))
        }
        "regen.db.verification/1" => {
            let embedded = document.root().field("assurance")?.span.clone();
            let report_bytes = receipt_bytes
                .get(embedded)
                .ok_or_else(|| invalid("embedded original assurance span unavailable"))?;
            drop(document);
            let receipt = control::parse(receipt_bytes, &report_limits)?;
            let schemas = control::Schemas::new()?;
            schemas.check("DbVerification", &receipt)?;
            let profile: DbProfile = decode(&receipt["profile"])?;
            let codec_policy: regen_core::BindingStorage = decode(&receipt["codec_policy"])?;
            codec_policy.validate()?;
            if codec_policy.id() != "regen.db.codec-policy/1" || codec_policy.version() != "1.0.0" {
                return Err(invalid(
                    "unsupported native DB codec policy identity/version",
                ));
            }
            let assurance = verify_assurance_json(
                report_bytes,
                manifest_bytes,
                invocation_bytes,
                bindings,
                reader,
                limits,
                cancellation,
            )?;
            let mut verification = Verification {
                known: BTreeMap::new(),
                verified: assurance
                    .verified_artifacts
                    .iter()
                    .map(|a| (a.id(), *a))
                    .collect(),
                reader,
                limits,
                cancel: cancellation,
                descriptors: BTreeMap::new(),
                total: assurance
                    .verified_artifacts
                    .iter()
                    .try_fold(0u64, |total, artifact| {
                        total
                            .checked_add(artifact.len())
                            .ok_or_else(|| Error::limit("DB receipt closure"))
                    })?,
            };
            for artifact in bindings {
                if verification.known.insert(artifact.id(), artifact).is_some() {
                    return Err(invalid("duplicate DB receipt artifact identity"));
                }
            }
            // Binding IDs/versions are retained verbatim. The digest must identify
            // the actual policy bytes, not a label attached to another document.
            let policy_artifact = verification
                .known
                .values()
                .copied()
                .find(|a| a.digest() == codec_policy.digest())
                .ok_or_else(|| Error::missing("original DB codec policy bytes unavailable"))?;
            policy_artifact.with_view(|a| verification.binding(a))?;
            let policy_bytes =
                policy_artifact.with_view(|a| crate::read(reader, a, limits.control_bytes))?;
            let policy = control::parse(&policy_bytes, limits)?;
            schemas.check("DbCodecPolicy", &policy)?;
            if policy["type_profile"] != receipt["profile"]
                || policy["reconstruction_support"]
                    != receipt["assurance"]["output_inventory"]["inverse_mode"]
            {
                return Err(invalid(
                    "DB profile/inverse support differs from original codec policy",
                ));
            }
            verification.references(&policy, 0)?;
            for schema in array(&policy["schemas"], "DB policy schema inventory")? {
                let binding: regen_core::BindingStorage = decode(schema)?;
                binding.validate()?;
                verification.content(binding.digest(), None)?;
            }
            let mut cases = Vec::new();
            let mut ids = BTreeSet::new();
            for case in array(&receipt["cases"], "DB finite case inventory")? {
                let artifact: ArtifactStorage = decode(case)?;
                if !ids.insert(artifact.id().to_owned()) {
                    return Err(invalid("duplicate DB case occurrence"));
                }
                artifact.with_view(|a| verification.binding(a))?;
                cases.push(
                    *verification
                        .known
                        .get(artifact.id())
                        .ok_or_else(|| Error::missing("original DB case bytes unavailable"))?,
                );
            }
            crate::check_cancel(cancellation)?;
            Ok(VerifiedTransformation::Database(VerifiedDbVerification {
                receipt: receipt_bytes,
                profile,
                codec_policy,
                codec_policy_artifact: policy_artifact,
                cases,
                assurance,
                verified_artifacts: verification.verified.into_values().collect(),
            }))
        }
        _ => Err(Error::new(
            Disposition::Unsupported,
            "transformation_receipt_format",
            "unknown native transformation receipt format",
        )),
    }
}
