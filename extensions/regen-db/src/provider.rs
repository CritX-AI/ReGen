// SPDX-License-Identifier: Apache-2.0
//! Selected ordinary providers; the host retains installation and assurance.
use crate::{
    Budget, LAYOUT, Limits, Result,
    codec::{self, ArtifactStream},
    invalid,
    json::Json,
    limit,
    schema::Schema,
    sort::Scratch,
    unsupported,
};
use regen_core::{
    ArtifactStorage, BindingStorage, InvocationContext, OperationProvider, OutputSink, contracts::*,
};
use std::{cell::RefCell, collections::BTreeSet, io::BufReader};
#[cfg(feature = "source-extraction")]
mod extractor;
mod ordinal;
mod policy;
mod receipt;
#[cfg(feature = "source-extraction")]
mod source_reports;
mod validator;
#[cfg(feature = "source-extraction")]
pub use extractor::{SourceExtractor, SourceGrammar};
pub use policy::{validate_codec_policy, validate_snapshot_policy};
pub use receipt::validate_receipt_binding;
pub use validator::{FormatValidator, VALIDATOR_CONFIG_SCHEMA_BYTES};
pub const CONFIG_SCHEMA_BYTES: &[u8] = include_bytes!("../contracts/config.schema.json");
pub const RESULT_SCHEMA_BYTES: &[u8] = include_bytes!("../contracts/result.schema.json");
pub const PROFILES_BYTES: &[u8] = include_bytes!("../contracts/profiles.json");
pub const SPECIFICATION_BYTES: &[u8] = include_bytes!("../contracts/codec-spec.md");
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    format: String,
    action: String,
    snapshots: Vec<String>,
    codec_policy: String,
    common_projection: bool,
    comparison_dimension: Option<String>,
    #[serde(default)]
    input_layout: ordinal::DecodeLayout,
    #[serde(default)]
    output_layout: ordinal::DecodeLayout,
    #[serde(default)]
    comparison_inputs: Vec<ordinal::InputSide>,
    limits: Limits,
    outputs: Vec<Declaration>,
}
fn standard_report_count(config: &Config) -> Result<usize> {
    const ROLES: [&str; 3] = ["output-inventory", "dispositions", "provenance"];
    let count = config
        .outputs
        .iter()
        .filter(|d| d.kind == "report" && ROLES.contains(&d.role.as_str()))
        .count();
    if count == 0 {
        return Ok(0);
    }
    if count != 3 || config.outputs.len() < 3 {
        return Err(invalid(
            "canonicalization_mismatch",
            "complete standard DB report population required",
        ));
    }
    for (declaration, role) in config.outputs[config.outputs.len() - 3..].iter().zip(ROLES) {
        if declaration.role != role
            || declaration.kind != "report"
            || declaration.media_type != "application/json"
            || !declaration
                .profile
                .with_view(|p| binding_matches(p, "regen.db.result/1", RESULT_SCHEMA_BYTES))
        {
            return Err(invalid(
                "canonicalization_mismatch",
                "standard DB reports must follow codec reports with exact schema and order",
            ));
        }
    }
    Ok(3)
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Declaration {
    id: String,
    role: String,
    media_type: String,
    profile: BindingStorage,
    kind: String,
    maximum_bytes: u64,
}
impl Declaration {
    fn kind(&self) -> Result<OutputDeclarationKind> {
        match self.kind.as_str() {
            "primary_required" => Ok(OutputDeclarationKind::PrimaryRequired),
            "primary_optional" => Ok(OutputDeclarationKind::PrimaryOptional),
            "inverse_support" => Ok(OutputDeclarationKind::InverseSupport),
            "report" => Ok(OutputDeclarationKind::Report),
            _ => Err(invalid("canonicalization_mismatch", "output kind")),
        }
    }
    fn with_view<T>(&self, f: impl FnOnce(&OutputDeclaration<'_>) -> Result<T>) -> Result<T> {
        let kind = self.kind()?;
        self.profile.with_view(|profile| {
            f(&OutputDeclaration {
                id: &Id(&self.id),
                role: &Id(&self.role),
                media_type: &self.media_type,
                profile,
                kind,
                maximum_bytes: self.maximum_bytes,
            })
        })
    }
    fn artifact(&self, bytes: u64, sha256: String) -> Result<ArtifactStorage> {
        self.profile.with_view(|profile| {
            ArtifactStorage::from_view(&ArtifactRef {
                id: &Id(&self.id),
                role: &Id(&self.role),
                media_type: &self.media_type,
                profile,
                bytes,
                sha256: &Digest(&sha256),
                display_name: None,
            })
        })
    }
}
pub struct CodecProvider<'a> {
    descriptor: &'a AdapterDescriptor<'a>,
    scratch: RefCell<Scratch>,
    limits: Limits,
}
impl std::fmt::Debug for CodecProvider<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CodecProvider")
            .field("adapter", &self.descriptor.id)
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}
pub struct ComparatorProvider<'a> {
    descriptor: &'a AdapterDescriptor<'a>,
    limits: Limits,
}
impl std::fmt::Debug for ComparatorProvider<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ComparatorProvider")
            .field("adapter", &self.descriptor.id)
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}
impl<'a> CodecProvider<'a> {
    pub fn new(
        descriptor: &'a AdapterDescriptor<'a>,
        scratch: Scratch,
        limits: Limits,
    ) -> Result<Self> {
        limits.validate()?;
        Ok(Self {
            descriptor,
            scratch: RefCell::new(scratch),
            limits,
        })
    }
}
impl<'a> ComparatorProvider<'a> {
    pub fn new(descriptor: &'a AdapterDescriptor<'a>, limits: Limits) -> Result<Self> {
        limits.validate()?;
        Ok(Self { descriptor, limits })
    }
}
fn sink_error(e: regen_core::SinkError) -> regen_core::Error {
    match e {
        regen_core::SinkError::LimitExceeded => limit(),
        regen_core::SinkError::Cancelled => {
            regen_core::Error::new(Disposition::Cancelled, "cancelled", "output cancelled")
        }
        _ => regen_core::Error::new(Disposition::ProviderError, "db_output", format!("{e:?}")),
    }
}
fn find<'a>(config: &'a Config, role: &str) -> Result<&'a Declaration> {
    let mut found = config.outputs.iter().filter(|d| d.role == role);
    let d = found.next().ok_or_else(|| {
        invalid(
            "canonicalization_mismatch",
            format!("missing declared output {role}"),
        )
    })?;
    if found.next().is_some() {
        return Err(invalid("duplicate_identity", "output role"));
    }
    if d.kind
        != if matches!(
            role,
            "comparison"
                | "logical-inventory"
                | "output-metadata"
                | "output-inventory"
                | "dispositions"
                | "provenance"
        ) {
            "report"
        } else {
            "primary_required"
        }
    {
        return Err(invalid(
            "canonicalization_mismatch",
            "DB primary/report output kind",
        ));
    }
    Ok(d)
}
fn emit(
    sink: &mut dyn OutputSink,
    declaration: &Declaration,
    bytes: &[u8],
    budget: &Budget<'_>,
) -> Result<()> {
    if bytes.len() as u64 > declaration.maximum_bytes {
        return Err(limit());
    }
    let stream = declaration.with_view(|d| sink.begin(d).map_err(sink_error))?;
    for chunk in bytes.chunks(budget.limits.frame_bytes as usize) {
        budget.check()?;
        sink.write(stream, chunk).map_err(sink_error)?;
    }
    sink.end(stream).map_err(sink_error)
}
fn json_of<T: serde::Serialize>(value: &T, budget: &Budget<'_>) -> Result<Json> {
    let bytes = serde_json::to_vec(value).map_err(|_| limit())?;
    crate::json::parse(&bytes, budget, false)
}
fn artifact_json(artifact: &ArtifactStorage, budget: &Budget<'_>) -> Result<Json> {
    json_of(artifact, budget)
}
fn named_artifact(
    declaration: &Declaration,
    bytes: u64,
    digest: String,
    source: &ArtifactStorage,
) -> Result<ArtifactStorage> {
    declaration
        .artifact(bytes, digest)?
        .with_display_name(source.with_view(|a| a.display_name.map(str::to_owned)))
}
fn output_metadata(
    context: &InvocationContext<'_>,
    config: &Config,
    outputs: &[ArtifactStorage],
    origins: &[&ArtifactRef<'_>],
    output_reader: Option<&dyn regen_core::ArtifactReader>,
    sink: &mut dyn OutputSink,
    budget: &Budget<'_>,
) -> Result<()> {
    if outputs.len() as u64 > budget.limits.artifacts {
        return Err(limit());
    }
    let entries = outputs
        .iter()
        .map(|a| {
            Ok(Json::object([
                ("artifact", artifact_json(a, budget)?),
                ("kind", Json::string("primary_required")),
            ]))
        })
        .collect::<Result<Vec<_>>>()?;
    let inventory = Json::object([
        ("format", Json::string("regen.outputs/1")),
        ("request_id", Json::string(context.invocation.request_id.0)),
        ("entries", Json::Array(entries)),
        ("inverse_mode", Json::string("primary_output_only")),
        ("disclosure_state", Json::string("unknown")),
        ("disclosures", Json::Array(Vec::new())),
        ("source_carrying_codec", Json::Bool(false)),
    ]);
    emit(
        sink,
        find(config, "output-metadata")?,
        &inventory.canonical(budget.limits.control_bytes)?,
        budget,
    )?;
    #[cfg(feature = "source-extraction")]
    source_reports::emit(
        context,
        config,
        outputs,
        origins,
        output_reader,
        sink,
        budget,
    )
    .map_err(|mut error| {
        error.message = format!("DB structural reports: {}", error.message);
        error
    })?;
    #[cfg(not(feature = "source-extraction"))]
    let _ = (origins, output_reader);
    Ok(())
}
fn resource<'b>(context: &InvocationContext<'b>, id: &str) -> Result<&'b ArtifactRef<'b>> {
    context
        .invocation
        .resources
        .resources
        .iter()
        .find(|r| r.artifact.id.0 == id)
        .map(|r| r.artifact)
        .ok_or_else(|| regen_core::Error::missing("explicit offline DB resource"))
}
fn input<'b>(context: &InvocationContext<'b>, id: &str) -> Result<&'b ArtifactRef<'b>> {
    context
        .invocation
        .inputs
        .iter()
        .copied()
        .find(|r| r.id.0 == id)
        .ok_or_else(|| invalid("inconsistent_snapshot", "snapshot input absent"))
}
fn snapshot(context: &InvocationContext<'_>, id: &str, budget: &Budget<'_>) -> Result<Json> {
    crate::json::parse(
        &codec::read_artifact(
            context.reader,
            input(context, id)?,
            budget,
            budget.limits.control_bytes,
        )?,
        budget,
        false,
    )
}
fn binding_matches(binding: &Binding<'_>, id: &str, bytes: &[u8]) -> bool {
    binding.id.0 == id
        && binding.version.0 == "1.0.0"
        && binding.sha256.0 == regen_core::sha256(bytes)
}
fn admit<'a>(
    context: &'a InvocationContext<'_>,
    descriptor: &AdapterDescriptor<'_>,
    adapter_limits: Limits,
    comparator: bool,
) -> Result<(Config, Budget<'a>)> {
    context.invocation.limits.validate()?;
    let preliminary =
        Limits::effective(context.invocation.limits, adapter_limits, Limits::default())?;
    let budget = Budget::new(preliminary, context.cancellation)?;
    let invocation = context.invocation;
    let op = invocation.operation;
    if op.implementation.adapter_id.0 != descriptor.id.0
        || op.implementation.version.0 != descriptor.version.0
    {
        return Err(invalid(
            "canonicalization_mismatch",
            "selected DB implementation differs",
        ));
    }
    if comparator && *op.operation != Operation::Compare
        || !comparator && !matches!(*op.operation, Operation::Parse | Operation::Serialize)
    {
        return Err(unsupported(
            "unsupported_type",
            "DB operation not supported by selected provider",
        ));
    }
    let mut config = receipt::read_config(
        op,
        invocation.evaluation.expected_relation.is_some(),
        context.reader,
        &budget,
    )?;
    ordinal::bind(context, &mut config)?;
    if config.common_projection && (!comparator || !cfg!(feature = "common-relational")) {
        return Err(unsupported(
            "unsupported_type",
            "explicit common comparison feature not available",
        ));
    }
    let policy_resource = resource(context, &config.codec_policy)?;
    let policy_bytes = codec::read_artifact(
        context.reader,
        policy_resource,
        &budget,
        preliminary.control_bytes,
    )?;
    let (policy, policy_limits) = validate_codec_policy(&policy_bytes, &budget)?;
    let limits = Limits::effective(
        invocation.limits,
        adapter_limits.minimum(config.limits),
        policy_limits,
    )?;
    if !binding_matches(
        op.profile,
        policy.get("type_profile")?.as_str()?,
        PROFILES_BYTES,
    ) {
        return Err(invalid(
            "canonicalization_mismatch",
            "exact semantic profile binding required (not layout)",
        ));
    }
    let mut ids = BTreeSet::new();
    let mut roles = BTreeSet::new();
    let mut total = 0u64;
    if config.outputs.len() as u64 > limits.artifacts {
        return Err(limit());
    }
    for d in &config.outputs {
        if !regen_core::valid_id(&d.id) || !regen_core::valid_id(&d.role) || !ids.insert(&d.id) {
            return Err(invalid("duplicate_identity", "output identity"));
        }
        if invocation.inputs.iter().any(|a| a.id.0 == d.id)
            || invocation
                .resources
                .resources
                .iter()
                .any(|r| r.artifact.id.0 == d.id)
            || invocation.operation.config.artifact.id.0 == d.id
        {
            return Err(invalid(
                "duplicate_identity",
                "output occurrence collides with held input/resource",
            ));
        }
        roles.insert(&d.role);
        d.profile.validate()?;
        d.kind()?;
        if d.maximum_bytes > limits.output_bytes {
            return Err(limit());
        }
        let expected = invocation
            .expected_outputs
            .iter()
            .find(|o| o.role.0 == d.role)
            .ok_or_else(|| invalid("canonicalization_mismatch", "undeclared DB output role"))?;
        let count = config.outputs.iter().filter(|o| o.role == d.role).count() as u64;
        let kind_matches = matches!(
            (expected.kind, d.kind.as_str()),
            (ExpectedOutputKind::PrimaryRequired, "primary_required")
                | (ExpectedOutputKind::PrimaryOptional, "primary_optional")
                | (ExpectedOutputKind::InverseSupport, "inverse_support")
                | (ExpectedOutputKind::Report, "report")
        );
        if expected.maximum != count
            || expected.minimum != count
            || !kind_matches
            || !expected.media_profiles.iter().any(|p| {
                p.media_type == d.media_type
                    && p.profile.id.0 == d.profile.id()
                    && p.profile.version.0 == d.profile.version()
                    && p.profile.sha256.0 == d.profile.digest()
            })
        {
            return Err(invalid(
                "canonicalization_mismatch",
                "exact expected output declaration differs",
            ));
        }
    }
    if invocation.expected_outputs.len() != roles.len() {
        return Err(invalid(
            "canonicalization_mismatch",
            "incomplete DB declarations",
        ));
    }
    for a in invocation
        .inputs
        .iter()
        .copied()
        .chain(invocation.resources.resources.iter().map(|r| r.artifact))
        .chain([op.config.artifact])
    {
        total = total.checked_add(a.bytes).ok_or_else(limit)?;
        if total > limits.input_resource_bytes {
            return Err(limit());
        }
    }
    let operation = descriptor
        .operations
        .iter()
        .find(|d| *d.operation == *op.operation)
        .ok_or_else(|| invalid("canonicalization_mismatch", "descriptor operation absent"))?;
    if !binding_matches(
        operation.result_schema,
        "regen.db.result/1",
        RESULT_SCHEMA_BYTES,
    ) {
        return Err(invalid(
            "canonicalization_mismatch",
            "exact result schema required",
        ));
    }
    let budget = budget.narrowed(limits)?;
    for (id, bytes) in [
        ("regen.db.config/1", CONFIG_SCHEMA_BYTES),
        ("regen.db.result/1", RESULT_SCHEMA_BYTES),
        ("regen.db.profiles/1", PROFILES_BYTES),
    ] {
        let supplied = invocation
            .resources
            .resources
            .iter()
            .find(|r| r.kind == ResourceKind::Schema && r.artifact.profile.id.0 == id)
            .ok_or_else(|| regen_core::Error::missing("exact offline DB contract resource"))?;
        if !binding_matches(supplied.artifact.profile, id, bytes)
            || codec::read_artifact(
                context.reader,
                supplied.artifact,
                &budget,
                limits.control_bytes,
            )? != bytes
        {
            return Err(invalid(
                "canonicalization_mismatch",
                "offline DB contract bytes differ",
            ));
        }
    }
    Ok((config, budget.narrowed(limits)?))
}
fn closed_snapshot(snapshot: &Json) -> Result<()> {
    snapshot.fields(&[
        "format",
        "profile",
        "layout",
        "codec_policy",
        "schema",
        "tables",
        "logical_digest",
        "omissions",
        "capture_receipt",
    ])?;
    if snapshot.get("format")?.as_str()? != "regen.db.snapshot/1"
        || snapshot.get("layout")?.as_str()? != LAYOUT
    {
        return Err(invalid(
            "canonicalization_mismatch",
            "snapshot layout/version",
        ));
    }
    Ok(())
}
fn package_inputs<'b>(
    context: &InvocationContext<'b>,
    snapshot: &Json,
    budget: &Budget<'_>,
) -> Result<Vec<&'b ArtifactRef<'b>>> {
    let receipt_ref = codec::artifact(snapshot.get("capture_receipt")?)?;
    let receipt_bytes = receipt_ref.with_view(|a| {
        codec::read_artifact(context.reader, a, budget, budget.limits.control_bytes)
    })?;
    let receipt = crate::json::parse(&receipt_bytes, budget, false)?;
    let evidence = crate::records::receipt(&receipt, budget)?;
    let mut refs = vec![codec::artifact(snapshot.get("schema")?)?];
    for table in snapshot.get("tables")?.as_array()? {
        refs.push(codec::artifact(table.get("artifact")?)?);
    }
    refs.extend(evidence);
    refs.push(receipt_ref);
    if refs
        .iter()
        .map(ArtifactStorage::id)
        .collect::<BTreeSet<_>>()
        .len()
        != refs.len()
    {
        return Err(invalid("duplicate_identity", "package artifact identity"));
    }
    refs.iter()
        .map(|r| {
            let a = input(context, r.id())?;
            if !r.matches(a) {
                return Err(invalid(
                    "inconsistent_snapshot",
                    "sealed package reference differs",
                ));
            }
            Ok(a)
        })
        .collect()
}
fn copy_artifact(
    context: &InvocationContext<'_>,
    d: &Declaration,
    artifact: &ArtifactRef<'_>,
    sink: &mut dyn OutputSink,
    budget: &Budget<'_>,
) -> Result<ArtifactStorage> {
    if d.kind != "primary_required"
        || d.role != artifact.role.0
        || d.media_type != artifact.media_type
        || d.profile.id() != artifact.profile.id.0
        || d.profile.version() != artifact.profile.version.0
        || d.profile.digest() != artifact.profile.sha256.0
    {
        return Err(invalid(
            "canonicalization_mismatch",
            "copied member metadata differs",
        ));
    }
    let desired = d
        .artifact(artifact.bytes, artifact.sha256.0.into())?
        .with_display_name(artifact.display_name.map(str::to_owned))?;
    let output = d.with_view(|d| sink.begin(d).map_err(sink_error))?;
    let mut input = ArtifactStream::new(context.reader, artifact, budget)?;
    let mut bytes = [0; 8192];
    loop {
        let n = std::io::Read::read(&mut input, &mut bytes).map_err(crate::io)?;
        if n == 0 {
            break;
        }
        for chunk in bytes[..n].chunks(budget.limits.frame_bytes as usize) {
            sink.write(output, chunk).map_err(sink_error)?;
        }
    }
    input.finish()?;
    sink.end(output).map_err(sink_error)?;
    Ok(desired)
}
fn policy_binding(
    snapshot: &Json,
    context: &InvocationContext<'_>,
    config: &Config,
    budget: &Budget<'_>,
) -> Result<()> {
    let expected = snapshot.get("codec_policy")?;
    crate::records::binding(expected)?;
    let digest = expected.get("sha256")?.as_str()?;
    let policy = if config.common_projection {
        context
            .invocation
            .resources
            .resources
            .iter()
            .find(|r| r.artifact.sha256.0 == digest)
            .map(|r| r.artifact)
            .ok_or_else(|| regen_core::Error::missing("native snapshot codec policy resource"))?
    } else {
        resource(context, &config.codec_policy)?
    };
    let bytes = codec::read_artifact(context.reader, policy, budget, budget.limits.control_bytes)?;
    validate_snapshot_policy(snapshot, policy, &bytes, budget)?;
    Ok(())
}
fn execute_codec(
    provider: &CodecProvider<'_>,
    context: &InvocationContext<'_>,
    sink: &mut dyn OutputSink,
) -> Result<()> {
    let (config, budget) =
        admit(context, provider.descriptor, provider.limits, false).map_err(|mut error| {
            error.message = format!("DB codec admission: {}", error.message);
            error
        })?;
    // Supplied receipt admission checks declarations without acquiring the
    // optional extractor. Only actually producing reports requires that feature.
    if !cfg!(feature = "source-extraction") && standard_report_count(&config)? != 0 {
        return Err(unsupported(
            "source_extraction_required",
            "producing complete standard DB reports requires the selected source-extraction feature",
        ));
    }
    let limits = budget.limits;
    let mut bounded_sink = crate::output::BoundedSink::new(sink, &budget);
    let sink: &mut dyn OutputSink = &mut bounded_sink;
    if config.action == "decode" {
        return ordinal::decode(context, &config, sink, &budget);
    }
    let mut snapshot = snapshot(context, &config.snapshots[0], &budget)?;
    closed_snapshot(&snapshot)?;
    policy_binding(&snapshot, context, &config, &budget)?;
    let mut package = package_inputs(context, &snapshot, &budget)?;
    if package.len() + 1 != context.invocation.inputs.len() {
        return Err(invalid(
            "inconsistent_snapshot",
            "extra codec input artifacts",
        ));
    }
    let schema_ref = codec::artifact(snapshot.get("schema")?)?;
    let schema_bytes = schema_ref
        .with_view(|a| codec::read_artifact(context.reader, a, &budget, limits.schema_bytes))?;
    let schema = Schema::decode(&schema_bytes, &budget, false)?;
    drop(schema_bytes);
    if schema.profile()? != snapshot.get("profile")?.as_str()? {
        return Err(invalid(
            "inconsistent_snapshot",
            "source schema/snapshot semantic profile",
        ));
    }
    let tables = schema.tables()?;
    if snapshot.get("tables")?.as_array()?.len() != tables.len() {
        return Err(invalid("inconsistent_snapshot", "table count"));
    }
    // Ordinals describe the final canonical package, not the source snapshot's
    // possibly noncanonical table sequence. Reorder borrowed references only;
    // all original bytes/identities and receipt/evidence order remain intact.
    for (index, table) in tables.iter().enumerate() {
        let role = table.get("id")?.as_str()?;
        let offset = package[index + 1..tables.len() + 1]
            .iter()
            .position(|source| source.role.0 == role)
            .ok_or_else(|| invalid("inconsistent_snapshot", "missing canonical table source"))?;
        package.swap(index + 1, index + 1 + offset);
    }
    for (declaration, source) in config.outputs.iter().zip(
        package
            .iter()
            .copied()
            .chain([input(context, &config.snapshots[0])?]),
    ) {
        if declaration.role != source.role.0
            || declaration.media_type != source.media_type
            || declaration.profile.id() != source.profile.id.0
            || declaration.profile.version() != source.profile.version.0
            || declaration.profile.digest() != source.profile.sha256.0
        {
            return Err(invalid(
                "canonicalization_mismatch",
                "forward occurrence metadata/order differs",
            ));
        }
    }
    let canonical_schema = schema.canonical(&budget)?;
    let schema_decl = find(&config, "schema")?;
    let schema_artifact = named_artifact(
        schema_decl,
        canonical_schema.len() as u64,
        regen_core::sha256(&canonical_schema),
        &schema_ref,
    )?;
    emit(sink, schema_decl, &canonical_schema, &budget)?;
    let receipt_source = codec::artifact(snapshot.get("capture_receipt")?)?;
    let receipt_bytes = receipt_source
        .with_view(|a| codec::read_artifact(context.reader, a, &budget, limits.control_bytes))?;
    let receipt = crate::json::parse(&receipt_bytes, &budget, false)?;
    let evidence = crate::records::receipt(&receipt, &budget)?;
    crate::records::verify_evidence(&evidence, context.reader, &budget)?;
    let captured = receipt.get("captured_inventory")?;
    captured.fields(&["schema", "tables"])?;
    let row_budget = budget.with_reserved(
        schema.value.memory_bytes()
            + snapshot.memory_bytes()
            + canonical_schema.capacity() as u64
            + receipt_bytes.capacity() as u64
            + receipt.memory_bytes()
            + limits.control_bytes * 2,
    )?;
    let mut digests = Vec::new();
    let mut entries = Vec::new();
    let mut total_rows = 0u64;
    let mut total_out = canonical_schema.len() as u64;
    let mut loss = false;
    let mut desired = Vec::with_capacity(schema.tables()?.len() + 3);
    #[cfg(feature = "source-extraction")]
    let mut captured_tables = Vec::with_capacity(schema.tables()?.len());
    let mut scratch = provider
        .scratch
        .try_borrow_mut()
        .map_err(|_| invalid("inconsistent_snapshot", "DB scratch already in use"))?;
    for table in schema.tables()? {
        let entry = snapshot
            .get("tables")?
            .as_array()?
            .iter()
            .find(|e| {
                e.get("id").and_then(Json::as_str).is_ok_and(|id| {
                    table
                        .get("id")
                        .and_then(Json::as_str)
                        .is_ok_and(|expected| id == expected)
                })
            })
            .ok_or_else(|| invalid("inconsistent_snapshot", "missing source table"))?;
        let reference = codec::validate_table_binding(entry, table)?;
        let role = table.get("id")?.as_str()?;
        let declaration = find(&config, role)?;
        if declaration.profile.id() != LAYOUT
            || declaration.profile.digest() != regen_core::sha256(PROFILES_BYTES)
        {
            return Err(invalid(
                "canonicalization_mismatch",
                "table output layout binding",
            ));
        }
        #[cfg(feature = "source-extraction")]
        let mut captured_output = if standard_report_count(&config)? != 0 {
            // The bound receipt is only a capture hint here. Actual final
            // output metadata must still equal its complete inventory below.
            let expected = captured
                .get("tables")?
                .as_array()?
                .iter()
                .find(|entry| {
                    entry
                        .get("id")
                        .and_then(Json::as_str)
                        .is_ok_and(|id| id == role)
                })
                .ok_or_else(|| invalid("inconsistent_snapshot", "native receipt table missing"))?;
            let expected = codec::artifact(expected.get("artifact")?)?;
            if expected.len() != reference.len() || expected.digest() != reference.digest() {
                Some(scratch.capture(declaration.maximum_bytes.min(limits.output_bytes))?)
            } else {
                None
            }
        } else {
            None
        };
        let stream = declaration.with_view(|d| sink.begin(d).map_err(sink_error))?;
        let digest = reference.with_view(|a| {
            let stream_in = ArtifactStream::new(context.reader, a, &row_budget)?;
            let mut buffered = BufReader::with_capacity(8192, stream_in);
            let digest = codec::encode_table(
                &mut buffered,
                table,
                schema.profile()?,
                &mut scratch,
                &row_budget,
                |row| {
                    total_out = total_out.checked_add(row.len() as u64).ok_or_else(limit)?;
                    if total_out > limits.output_bytes {
                        return Err(limit());
                    }
                    #[cfg(feature = "source-extraction")]
                    if let Some(captured) = &mut captured_output {
                        captured.write(row, &row_budget)?;
                    }
                    for chunk in row.chunks(limits.frame_bytes as usize) {
                        sink.write(stream, chunk).map_err(sink_error)?;
                    }
                    Ok(())
                },
            )?;
            buffered.get_mut().finish()?;
            Ok(digest)
        })?;
        sink.end(stream).map_err(sink_error)?;
        #[cfg(feature = "source-extraction")]
        {
            if let Some(captured) = &mut captured_output {
                captured.seal(digest.bytes)?;
            }
            captured_tables.push(captured_output);
        }
        total_rows = total_rows.checked_add(digest.rows).ok_or_else(limit)?;
        if total_rows > limits.rows {
            return Err(limit());
        }
        loss |= digest.losses.nan_payload;
        if entry.get("rows")?.as_i64()? != i64::try_from(digest.rows).map_err(|_| limit())? {
            return Err(invalid("inconsistent_snapshot", "source row count differs"));
        }
        let out = named_artifact(declaration, digest.bytes, digest.sha256.clone(), &reference)?;
        // Embedded package references describe content identities, not the
        // host's distinct output occurrences. Native receipts stay byte-exact.
        let embedded = reference.with_view(|a| {
            ArtifactStorage::from_view(&ArtifactRef {
                bytes: digest.bytes,
                sha256: &Digest(&digest.sha256),
                ..*a
            })
        })?;
        entries.push(Json::object([
            ("id", Json::string(role)),
            ("schema_name", table.get("schema_name")?.clone()),
            ("table_name", table.get("table_name")?.clone()),
            ("rows", codec::number(digest.rows)?),
            ("artifact", artifact_json(&embedded, &budget)?),
        ]));
        digests.push(digest);
        desired.push(out);
    }
    drop(scratch);
    let inventory = codec::logical_inventory(&schema, &canonical_schema, &digests)?;
    if snapshot.get("logical_digest")?.as_str()?
        != crate::logical_digest(&inventory, limits.control_bytes)?
    {
        return Err(invalid(
            "canonicalization_mismatch",
            "source snapshot canonical logical identity differs",
        ));
    }
    for (index, artifact) in evidence.iter().enumerate() {
        let declaration = config
            .outputs
            .get(1 + schema.tables()?.len() + index)
            .ok_or_else(|| invalid("canonicalization_mismatch", "missing evidence occurrence"))?;
        desired
            .push(artifact.with_view(|a| copy_artifact(context, declaration, a, sink, &budget))?);
    }
    let embedded_schema = schema_ref.with_view(|a| {
        ArtifactStorage::from_view(&ArtifactRef {
            bytes: canonical_schema.len() as u64,
            sha256: &Digest(&regen_core::sha256(&canonical_schema)),
            ..*a
        })
    })?;
    let schema_json = artifact_json(&embedded_schema, &budget)?;
    desired.insert(0, schema_artifact);
    if captured.get("schema")? != &schema_json
        || captured.get("tables")? != &Json::Array(entries.clone())
        || receipt.get("relation_counts")? != inventory.get("tables")?
        || receipt.get("schema_sha256")?.as_str()? != regen_core::sha256(&canonical_schema)
    {
        return Err(invalid(
            "inconsistent_snapshot",
            "native receipt must bind complete final canonical schema/table inventory",
        ));
    }
    let receipt_decl = find(&config, "capture-receipt")?;
    let receipt_artifact = named_artifact(
        receipt_decl,
        receipt_bytes.len() as u64,
        regen_core::sha256(&receipt_bytes),
        &receipt_source,
    )?;
    emit(sink, receipt_decl, &receipt_bytes, &budget)?;
    if let Json::Object(map) = &mut snapshot {
        map.insert("schema".into(), schema_json);
        map.insert("tables".into(), Json::Array(entries));
        map.insert(
            "capture_receipt".into(),
            artifact_json(&receipt_source, &budget)?,
        );
        map.insert(
            "logical_digest".into(),
            Json::string(crate::logical_digest(&inventory, limits.control_bytes)?),
        );
    }
    desired.push(receipt_artifact);
    if loss
        && !snapshot.get("omissions")?.as_array()?.iter().any(|o| {
            o.get("kind")
                .and_then(Json::as_str)
                .is_ok_and(|s| s == "nan_payload")
        })
    {
        return Err(invalid(
            "inconsistent_snapshot",
            "NaN normalization requires explicit native loss disclosure",
        ));
    }
    if config.outputs.len()
        != schema.tables()?.len() + 5 + evidence.len() + standard_report_count(&config)?
    {
        return Err(invalid(
            "canonicalization_mismatch",
            "exact final DB output inventory",
        ));
    }
    let snapshot_bytes = snapshot.canonical(limits.control_bytes)?;
    let snapshot_decl = find(&config, "snapshot")?;
    let snapshot_source = ArtifactStorage::from_view(input(context, &config.snapshots[0])?)?;
    desired.push(named_artifact(
        snapshot_decl,
        snapshot_bytes.len() as u64,
        regen_core::sha256(&snapshot_bytes),
        &snapshot_source,
    )?);
    emit(sink, snapshot_decl, &snapshot_bytes, &budget)?;
    emit(
        sink,
        find(&config, "logical-inventory")?,
        &inventory.canonical(limits.control_bytes)?,
        &budget,
    )?;
    let mut origins = package;
    origins.push(input(context, &config.snapshots[0])?);
    #[cfg(feature = "source-extraction")]
    let mut retained = vec![
        (0, source_reports::OutputBytes::Borrowed(&canonical_schema)),
        (
            desired.len() - 1,
            source_reports::OutputBytes::Borrowed(&snapshot_bytes),
        ),
    ];
    #[cfg(feature = "source-extraction")]
    retained.extend(
        captured_tables
            .iter()
            .enumerate()
            .filter_map(|(index, captured)| {
                captured
                    .as_ref()
                    .map(|captured| (index + 1, source_reports::OutputBytes::Captured(captured)))
            }),
    );
    #[cfg(feature = "source-extraction")]
    let output_bytes = source_reports::OutputReader {
        outputs: &desired,
        bytes: &retained,
    };
    #[cfg(feature = "source-extraction")]
    let output_reader: Option<&dyn regen_core::ArtifactReader> = Some(&output_bytes);
    #[cfg(not(feature = "source-extraction"))]
    let output_reader = None;
    let report_budget = row_budget.with_reserved(snapshot_bytes.capacity() as u64)?;
    output_metadata(
        context,
        &config,
        &desired,
        &origins,
        output_reader,
        sink,
        &report_budget,
    )?;
    if loss {
        loss_diagnostic(sink)?;
    }
    Ok(())
}
fn execute_compare(
    provider: &ComparatorProvider<'_>,
    context: &InvocationContext<'_>,
    sink: &mut dyn OutputSink,
) -> Result<()> {
    let (config, budget) = admit(context, provider.descriptor, provider.limits, true)?;
    let limits = budget.limits;
    let mut bounded_sink = crate::output::BoundedSink::new(sink, &budget);
    let sink: &mut dyn OutputSink = &mut bounded_sink;
    let [left_side, right_side] = ordinal::comparison_sides(context, &config, &budget)?;
    let left = &left_side.snapshot;
    let right = &right_side.snapshot;
    let package_budget =
        budget.with_reserved(left_side.memory_bytes() + right_side.memory_bytes())?;
    let mut declared_rows = 0u64;
    for snapshot in [left, right] {
        for table in snapshot.get("tables")?.as_array()? {
            declared_rows = declared_rows
                .checked_add(table.get("rows")?.as_u64()?)
                .ok_or_else(limit)?;
            if declared_rows > limits.rows {
                return Err(limit());
            }
        }
    }
    policy_binding(left, context, &config, &package_budget)?;
    policy_binding(right, context, &config, &package_budget)?;
    let (ls, _, _) = left_side.verify(&package_budget)?;
    let right_budget = package_budget.with_reserved(ls.value.memory_bytes())?;
    let (rs, _, _) = right_side.verify(&right_budget)?;
    let (ls, rs) = if config.common_projection {
        #[cfg(feature = "common-relational")]
        {
            let projection_budget =
                package_budget.with_reserved(ls.value.memory_bytes() + rs.value.memory_bytes())?;
            let left = crate::common::project(&ls, &projection_budget)?;
            let right = crate::common::project(
                &rs,
                &projection_budget.with_reserved(left.value.memory_bytes())?,
            )?;
            drop(ls);
            drop(rs);
            (left, right)
        }
        #[cfg(not(feature = "common-relational"))]
        {
            return Err(unsupported("unsupported_type", "common-relational feature"));
        }
    } else {
        (ls, rs)
    };
    let row_budget = package_budget.with_reserved(
        ls.value.memory_bytes() + rs.value.memory_bytes() + limits.control_bytes * 2,
    )?;
    let mut equal = crate::compare::schemas(&ls, &rs, &package_budget)?;
    if ls.profile()? == rs.profile()? && ls.tables()?.len() == rs.tables()?.len() {
        for (((lt, rt), le), re) in ls
            .tables()?
            .iter()
            .zip(rs.tables()?)
            .zip(left.get("tables")?.as_array()?)
            .zip(right.get("tables")?.as_array()?)
        {
            let la = codec::artifact(le.get("artifact")?)?;
            let ra = codec::artifact(re.get("artifact")?)?;
            let result = la.with_view(|la| {
                ra.with_view(|ra| {
                    let mut l = BufReader::new(ArtifactStream::new(&left_side, la, &row_budget)?);
                    let mut r = BufReader::new(ArtifactStream::new(&right_side, ra, &row_budget)?);
                    let result =
                        crate::compare::rows(&mut l, &mut r, lt, rt, ls.profile()?, &row_budget)?;
                    l.get_mut().finish()?;
                    r.get_mut().finish()?;
                    Ok(result)
                })
            })?;
            equal &= result.schema_equal && result.rows_equal;
        }
    } else {
        equal = false;
    }
    if config.outputs.len() != 1 {
        return Err(invalid(
            "canonicalization_mismatch",
            "comparator declares exactly one comparison report",
        ));
    }
    let dimension = if config.comparison_dimension.as_deref() == Some("forward_domain_validation") {
        Dimension::ForwardDomainValidation
    } else {
        Dimension::SemanticRoundTrip
    };
    let result = DimensionResult {
        dimension: &dimension,
        verdict: if equal {
            &Verdict::Pass
        } else {
            &Verdict::Fail
        },
        reason: &Text(
            "Independent typed schema/row relation: exact tagged values, decimal scale, IEEE sign-zero, JSON lexical content and duplicate multiplicity. Native capture/import and application behavior are not observed.",
        ),
        evidence: &[],
        comparison_artifacts: context.invocation.inputs,
        expected_relation: if dimension == Dimension::ForwardDomainValidation {
            context.invocation.evaluation.expected_relation
        } else {
            None
        },
    };
    let bytes = serde_json::to_vec(&result).map_err(|_| limit())?;
    emit(sink, find(&config, "comparison")?, &bytes, &budget)
}
fn loss_diagnostic(sink: &mut dyn OutputSink) -> Result<()> {
    sink.diagnostic(&Diagnostic {
        code: &Id("nan_payload"),
        severity: DiagnosticSeverity::Warning,
        message: &Text("NaN is canonicalized; original payload/sign cannot be reconstructed"),
        phase: DiagnosticPhase::Operation,
        related_ids: &[],
        spans: &[],
        units: &[],
    })
    .map_err(sink_error)
}
fn disposition(result: Result<()>, sink: &mut dyn OutputSink) -> Disposition {
    match result {
        Ok(()) => Disposition::Completed,
        Err(e) => {
            let _ = sink.diagnostic(&Diagnostic {
                code: &Id(e.code),
                severity: DiagnosticSeverity::Error,
                message: &Text(&e.message),
                phase: e.phase,
                related_ids: &[],
                spans: &[],
                units: &[],
            });
            e.disposition
        }
    }
}
impl OperationProvider for CodecProvider<'_> {
    fn descriptor(&self) -> &AdapterDescriptor<'_> {
        self.descriptor
    }
    fn invoke(&self, c: &InvocationContext<'_>, s: &mut dyn OutputSink) -> Disposition {
        let result = execute_codec(self, c, s);
        disposition(result, s)
    }
}
impl OperationProvider for ComparatorProvider<'_> {
    fn descriptor(&self) -> &AdapterDescriptor<'_> {
        self.descriptor
    }
    fn invoke(&self, c: &InvocationContext<'_>, s: &mut dyn OutputSink) -> Disposition {
        let result = execute_compare(self, c, s);
        disposition(result, s)
    }
}
