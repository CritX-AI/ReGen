// SPDX-License-Identifier: Apache-2.0
//! One held artifact, no primary outputs and no package/ambient reads.
use super::*;

pub const VALIDATOR_CONFIG_SCHEMA_BYTES: &[u8] =
    include_bytes!("../../contracts/validator-config.schema.json");

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ValidatorConfig {
    format: String,
    grammar: String,
    media_type: String,
    profile: BindingStorage,
    canonical: bool,
    table_schemas: Option<Vec<TableSchema>>,
    limits: Limits,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct TableSchema {
    artifacts: Vec<String>,
    schema: String,
}

/// Local grammar/type validity only. Receipt references are admitted as data;
/// this provider cannot establish relational package closure or native events.
pub struct FormatValidator<'a> {
    descriptor: &'a AdapterDescriptor<'a>,
    limits: Limits,
}
impl std::fmt::Debug for FormatValidator<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FormatValidator")
            .field("adapter", &self.descriptor.id)
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}
impl<'a> FormatValidator<'a> {
    pub fn new(descriptor: &'a AdapterDescriptor<'a>, limits: Limits) -> Result<Self> {
        limits.validate()?;
        Ok(Self { descriptor, limits })
    }
}
fn same_binding(left: &Binding<'_>, right: &Binding<'_>) -> bool {
    left.id.0 == right.id.0 && left.version.0 == right.version.0 && left.sha256.0 == right.sha256.0
}
fn selected_resource<'a>(context: &'a InvocationContext<'_>, id: &str) -> Result<&'a Resource<'a>> {
    let mut entries = context
        .invocation
        .resources
        .resources
        .iter()
        .filter(|r| r.artifact.id.0 == id);
    let entry = entries
        .next()
        .ok_or_else(|| regen_core::Error::missing("declared validator resource"))?;
    if entries.next().is_some() {
        return Err(invalid("duplicate_identity", "validator resource identity"));
    }
    Ok(entry)
}
fn contract_resource(
    context: &InvocationContext<'_>,
    id: &str,
    bytes: &[u8],
    budget: &Budget<'_>,
) -> Result<()> {
    let mut entries = context
        .invocation
        .resources
        .resources
        .iter()
        .filter(|r| r.kind == ResourceKind::Schema && r.artifact.profile.id.0 == id);
    let entry = entries
        .next()
        .ok_or_else(|| regen_core::Error::missing("exact validator schema resource"))?;
    if entries.next().is_some()
        || !binding_matches(entry.artifact.profile, id, bytes)
        || codec::read_artifact(
            context.reader,
            entry.artifact,
            budget,
            budget.limits.control_bytes,
        )? != bytes
    {
        return Err(invalid(
            "canonicalization_mismatch",
            "validator schema resource differs/ambiguous",
        ));
    }
    Ok(())
}
fn snapshot_format(value: &Json, budget: &Budget<'_>) -> Result<()> {
    closed_snapshot(value)?;
    crate::semantic_profile(value.get("profile")?.as_str()?)?;
    crate::records::binding(value.get("codec_policy")?)?;
    if value.get("codec_policy")?.get("id")?.as_str()? != "regen.db.codec-policy/1"
        || value.get("codec_policy")?.get("version")?.as_str()? != "1.0.0"
        || !regen_core::valid_digest(value.get("logical_digest")?.as_str()?)
    {
        return Err(invalid(
            "canonicalization_mismatch",
            "snapshot policy/digest",
        ));
    }
    crate::records::omissions(value.get("omissions")?, budget)?;
    let schema = codec::artifact(value.get("schema")?)?;
    let receipt = codec::artifact(value.get("capture_receipt")?)?;
    if !schema.with_view(|a| {
        a.role.0 == "schema"
            && a.media_type == "application/json"
            && binding_matches(
                a.profile,
                value.get("profile").and_then(Json::as_str).unwrap_or(""),
                PROFILES_BYTES,
            )
    }) || !receipt.with_view(|a| {
        a.role.0 == "capture-receipt"
            && a.media_type == "application/json"
            && binding_matches(a.profile, "regen.db.capture-receipt/1", PROFILES_BYTES)
    }) {
        return Err(invalid(
            "canonicalization_mismatch",
            "snapshot reference media/profile",
        ));
    }
    let mut ids = BTreeSet::from([schema.id(), receipt.id()]);
    if ids.len() != 2 {
        return Err(invalid("duplicate_identity", "snapshot references"));
    }
    let entries = crate::records::table_inventory(value.get("tables")?, budget)?;
    for reference in &entries {
        if !ids.insert(reference.id()) {
            return Err(invalid("duplicate_identity", "snapshot member identity"));
        }
    }
    Ok(())
}
fn utf8(
    context: &InvocationContext<'_>,
    artifact: &ArtifactRef<'_>,
    budget: &Budget<'_>,
) -> Result<()> {
    let mut stream = ArtifactStream::new(context.reader, artifact, budget)?;
    let mut buffer = [0; 8196];
    let mut carry = 0;
    loop {
        let n = stream.read_checked(&mut buffer[carry..8192])?;
        let length = carry + n;
        match std::str::from_utf8(&buffer[..length]) {
            Ok(_) => carry = 0,
            Err(error) => {
                if error.error_len().is_some() || n == 0 {
                    return Err(invalid(
                        "canonicalization_mismatch",
                        "invalid UTF-8 evidence",
                    ));
                }
                carry = length - error.valid_up_to();
                buffer.copy_within(error.valid_up_to()..length, 0);
            }
        }
        if n == 0 {
            break;
        }
    }
    stream.finish()
}
fn execute(provider: &FormatValidator<'_>, context: &InvocationContext<'_>) -> Result<()> {
    let invocation = context.invocation;
    let op = invocation.operation;
    invocation.limits.validate()?;
    let preliminary = Limits::effective(invocation.limits, provider.limits, Limits::default())?;
    let budget = Budget::new(preliminary, context.cancellation)?;
    if *op.operation != Operation::Parse
        || invocation.inputs.len() != 1
        || invocation.expected_outputs.iter().any(|o| {
            o.minimum != 0 || o.maximum != 0 || o.kind != ExpectedOutputKind::PrimaryOptional
        })
        || op.implementation.adapter_id.0 != provider.descriptor.id.0
        || op.implementation.version.0 != provider.descriptor.version.0
        || op.implementation.package_sha256.0 != provider.descriptor.package_sha256.0
    {
        return Err(invalid(
            "canonicalization_mismatch",
            "isolated one-artifact zero-output validator required",
        ));
    }
    let mut operations = provider
        .descriptor
        .operations
        .iter()
        .filter(|d| *d.operation == Operation::Parse);
    let descriptor = operations.next().ok_or_else(|| {
        invalid(
            "canonicalization_mismatch",
            "validator Parse descriptor absent",
        )
    })?;
    if operations.next().is_some()
        || descriptor.outputs.is_empty()
        || !binding_matches(
            op.config.schema,
            "regen.db.validator-config/1",
            VALIDATOR_CONFIG_SCHEMA_BYTES,
        )
        || !same_binding(op.config.schema, descriptor.config_schema)
        || !binding_matches(
            descriptor.result_schema,
            "regen.db.result/1",
            RESULT_SCHEMA_BYTES,
        )
    {
        return Err(invalid(
            "canonicalization_mismatch",
            "exact validator descriptor/config/result required",
        ));
    }
    let artifact = invocation.inputs[0];
    regen_core::validate_artifact(artifact)?;
    if !same_binding(op.profile, artifact.profile)
        || !descriptor.inputs.iter().any(|p| {
            p.media_type == artifact.media_type && same_binding(p.profile, artifact.profile)
        })
    {
        return Err(unsupported(
            "unsupported_type",
            "validator does not advertise supplied media/profile",
        ));
    }
    let config_resource = selected_resource(context, op.config.artifact.id.0)?;
    let supplied = config_resource.artifact;
    let expected = op.config.artifact;
    if config_resource.kind != ResourceKind::Data
        || supplied.media_type != "application/json"
        || supplied.id.0 != expected.id.0
        || supplied.role.0 != expected.role.0
        || supplied.media_type != expected.media_type
        || !same_binding(supplied.profile, expected.profile)
        || supplied.bytes != expected.bytes
        || supplied.sha256.0 != expected.sha256.0
        || supplied.display_name != expected.display_name
    {
        return Err(invalid(
            "canonicalization_mismatch",
            "validator config is not exact declared resource",
        ));
    }
    let bytes = codec::read_artifact(
        context.reader,
        op.config.artifact,
        &budget,
        preliminary.control_bytes,
    )?;
    let has_tables = crate::json::parse(&bytes, &budget, false)?
        .as_object()?
        .contains_key("table_schemas");
    let config: ValidatorConfig = serde_json::from_slice(&bytes)
        .map_err(|e| invalid("canonicalization_mismatch", e.to_string()))?;
    config.profile.validate()?;
    if config.format != "regen.db.validator-config/1"
        || config.media_type != artifact.media_type
        || !config
            .profile
            .with_view(|p| same_binding(p, artifact.profile))
        || (config.grammar == "table") != config.table_schemas.is_some()
        || has_tables != config.table_schemas.is_some()
    {
        return Err(invalid(
            "canonicalization_mismatch",
            "validator exact grammar/media/profile/config",
        ));
    }
    let effective = Limits::effective(
        invocation.limits,
        provider.limits.minimum(config.limits),
        Limits::default(),
    )?;
    let budget = budget.narrowed(effective)?;
    let total = invocation
        .resources
        .resources
        .iter()
        .try_fold(artifact.bytes, |n, r| {
            n.checked_add(r.artifact.bytes).ok_or_else(limit)
        })?;
    if total > effective.input_resource_bytes
        || invocation.resources.resources.len() as u64 > invocation.limits.resources
        || (invocation.resources.resources.len() as u64)
            .checked_add(1)
            .is_none_or(|n| n > effective.artifacts)
    {
        return Err(limit());
    }
    for (id, bytes) in [
        ("regen.db.validator-config/1", VALIDATOR_CONFIG_SCHEMA_BYTES),
        ("regen.db.result/1", RESULT_SCHEMA_BYTES),
        ("regen.db.profiles/1", PROFILES_BYTES),
        (
            "urn:regen:contract:common:1",
            regen_core::COMMON_SCHEMA_BYTES,
        ),
    ] {
        contract_resource(context, id, bytes, &budget)?;
    }
    match config.grammar.as_str() {
        "table" => {
            if artifact.media_type != "application/x-ndjson"
                || !binding_matches(artifact.profile, LAYOUT, PROFILES_BYTES)
            {
                return Err(unsupported("unsupported_type", "typed table media/profile"));
            }
            let mut seen = BTreeSet::new();
            let mut selected = None;
            let groups = config.table_schemas.as_deref().unwrap();
            if groups.is_empty() || groups.len() as u64 > effective.artifacts {
                return Err(limit());
            }
            for group in groups {
                if group.artifacts.is_empty() || !regen_core::valid_id(&group.schema) {
                    return Err(invalid("canonicalization_mismatch", "table schema mapping"));
                }
                // Admit each declared resource capability without reading any
                // unselected schema or another package member.
                let resource = selected_resource(context, &group.schema)?;
                if resource.kind != ResourceKind::Data
                    || resource.artifact.role.0 != "schema"
                    || resource.artifact.media_type != "application/json"
                    || !binding_matches(
                        resource.artifact.profile,
                        resource.artifact.profile.id.0,
                        PROFILES_BYTES,
                    )
                {
                    return Err(invalid(
                        "canonicalization_mismatch",
                        "table schema resource metadata",
                    ));
                }
                crate::semantic_profile(resource.artifact.profile.id.0)?;
                for id in &group.artifacts {
                    if !regen_core::valid_id(id) || !seen.insert(id) {
                        return Err(invalid(
                            "duplicate_identity",
                            "table occurrence schema mapping",
                        ));
                    }
                    if seen.len() as u64 > effective.artifacts {
                        return Err(limit());
                    }
                    if id == artifact.id.0 {
                        selected = Some(group.schema.as_str());
                    }
                }
            }
            let schema_resource = selected_resource(
                context,
                selected.ok_or_else(|| {
                    invalid(
                        "inconsistent_snapshot",
                        "table occurrence has no explicit schema mapping",
                    )
                })?,
            )?;
            if schema_resource.kind != ResourceKind::Data
                || schema_resource.artifact.media_type != "application/json"
                || schema_resource.artifact.role.0 != "schema"
            {
                return Err(invalid(
                    "canonicalization_mismatch",
                    "explicit table schema resource required",
                ));
            }
            let raw = codec::read_artifact(
                context.reader,
                schema_resource.artifact,
                &budget,
                effective.schema_bytes,
            )?;
            let schema = Schema::decode(&raw, &budget, false)?;
            if !binding_matches(
                schema_resource.artifact.profile,
                schema.profile()?,
                PROFILES_BYTES,
            ) {
                return Err(invalid(
                    "canonicalization_mismatch",
                    "table schema semantic profile binding",
                ));
            }
            drop(raw);
            let table = schema
                .tables()?
                .iter()
                .find(|t| {
                    t.get("id")
                        .and_then(Json::as_str)
                        .is_ok_and(|s| s == artifact.role.0)
                })
                .ok_or_else(|| {
                    invalid(
                        "inconsistent_snapshot",
                        "validator table role absent from schema",
                    )
                })?;
            let row_budget = budget.with_reserved(schema.value.memory_bytes())?;
            let mut reader = BufReader::with_capacity(
                8192,
                ArtifactStream::new(context.reader, artifact, &row_budget)?,
            );
            if config.canonical {
                codec::decode_table(&mut reader, table, schema.profile()?, &row_budget, |_| {
                    Ok(())
                })?;
            } else {
                let mut count = 0u64;
                while let Some(raw) = codec::read_row(&mut reader, &row_budget)? {
                    count = count.checked_add(1).ok_or_else(limit)?;
                    if count > effective.rows {
                        return Err(limit());
                    }
                    let mut row = crate::json::parse_row(&raw, &row_budget, false)?;
                    drop(raw);
                    crate::cell::row(&mut row, table, schema.profile()?, &row_budget, false)?;
                }
            }
            reader.get_mut().finish()?;
        }
        "relational-metadata" => {
            if artifact.media_type != "application/json"
                || !binding_matches(artifact.profile, artifact.profile.id.0, PROFILES_BYTES)
            {
                return Err(unsupported("unsupported_type", "DB metadata media/profile"));
            }
            crate::semantic_profile(artifact.profile.id.0)?;
            let bytes =
                codec::read_artifact(context.reader, artifact, &budget, effective.schema_bytes)?;
            let value = crate::json::parse(&bytes, &budget, config.canonical)?;
            if value.get("profile")?.as_str()? != artifact.profile.id.0 {
                return Err(invalid(
                    "inconsistent_snapshot",
                    "metadata semantic profile",
                ));
            }
            match value.get("format")?.as_str()? {
                "regen.db.schema/1" => {
                    Schema::admit(value, &budget, config.canonical)?;
                }
                "regen.db.snapshot/1" => {
                    if bytes.len() as u64 > effective.control_bytes {
                        return Err(limit());
                    }
                    snapshot_format(&value, &budget)?;
                }
                _ => {
                    return Err(unsupported(
                        "unsupported_type",
                        "unknown relational metadata grammar",
                    ));
                }
            }
        }
        "snapshot" | "capture-request" => {
            let profile = if config.grammar == "snapshot" {
                "regen.db.snapshot/1"
            } else {
                "regen.db.capture-request/1"
            };
            if artifact.media_type != "application/json"
                || !binding_matches(artifact.profile, profile, PROFILES_BYTES)
            {
                return Err(unsupported(
                    "unsupported_type",
                    "native DB record media/profile",
                ));
            }
            let bytes =
                codec::read_artifact(context.reader, artifact, &budget, effective.control_bytes)?;
            let value = crate::json::parse(&bytes, &budget, config.canonical)?;
            if config.grammar == "snapshot" {
                snapshot_format(&value, &budget)?;
            } else {
                crate::records::capture_request(&value, &budget)?;
            }
        }
        "capture-receipt" => {
            if artifact.media_type != "application/json"
                || !binding_matches(
                    artifact.profile,
                    "regen.db.capture-receipt/1",
                    PROFILES_BYTES,
                )
            {
                return Err(unsupported("unsupported_type", "receipt media/profile"));
            }
            let bytes =
                codec::read_artifact(context.reader, artifact, &budget, effective.control_bytes)?;
            let value = crate::json::parse(&bytes, &budget, config.canonical)?;
            crate::records::receipt(&value, &budget)?;
        }
        "metadata-json" | "utf8" => {
            // Explicit caller-selected evidence grammar only. A DB profile may
            // never escape its stronger grammar through this branch.
            if artifact.profile.id.0.starts_with("regen.db.") {
                return Err(unsupported(
                    "unsupported_type",
                    "DB profile requires DB grammar",
                ));
            }
            let profile_resource = invocation
                .resources
                .resources
                .iter()
                .find(|r| {
                    r.kind == ResourceKind::Schema
                        && same_binding(r.artifact.profile, artifact.profile)
                        && r.artifact.sha256.0 == artifact.profile.sha256.0
                })
                .ok_or_else(|| {
                    regen_core::Error::missing("caller-owned exact evidence profile resource")
                })?;
            ArtifactStream::new(context.reader, profile_resource.artifact, &budget)?.finish()?;
            if config.grammar == "utf8" {
                if config.canonical || artifact.media_type != "text/plain" {
                    return Err(unsupported("unsupported_type", "UTF-8 evidence selection"));
                }
                utf8(context, artifact, &budget)?;
            } else {
                if artifact.media_type != "application/json" {
                    return Err(unsupported(
                        "unsupported_type",
                        "metadata JSON evidence selection",
                    ));
                }
                let bytes = codec::read_artifact(
                    context.reader,
                    artifact,
                    &budget,
                    effective.control_bytes,
                )?;
                crate::json::parse(&bytes, &budget, config.canonical)?;
            }
        }
        _ => {
            return Err(unsupported(
                "unsupported_type",
                "unsupported validator grammar",
            ));
        }
    }
    budget.check()
}
impl OperationProvider for FormatValidator<'_> {
    fn descriptor(&self) -> &AdapterDescriptor<'_> {
        self.descriptor
    }
    fn invoke(&self, context: &InvocationContext<'_>, sink: &mut dyn OutputSink) -> Disposition {
        disposition(execute(self, context), sink)
    }
}
