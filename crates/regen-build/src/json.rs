// SPDX-License-Identifier: Apache-2.0
//! Optional compiled JSON provider. Applications compose it through the same
//! ProviderRegistry used for opaque/custom compiled providers.
use crate::{
    COMMON_SCHEMA_SHA256, DeclarationStorage, ExecutionIdentity, OUTPUT_DECLARATION_ROLE,
    PROFILES_SHA256, ProviderRegistry, operations,
};
use regen_core::{Error, InvocationContext, OperationProvider, OutputSink, Result, contracts::*};
use regen_formats::json::{Document, Value};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
};

fn data_resource(resource: &Resource<'_>) -> bool {
    resource.kind == ResourceKind::Data
        && ![
            "output-declaration",
            "output-declaration-table",
            "evaluation-policy",
            "parser-configuration",
            "output-parser-configuration",
            "format-validator",
        ]
        .contains(&resource.artifact.role.0)
}
pub fn with_descriptor<T>(
    package: &crate::PackageIdentity,
    use_descriptor: impl FnOnce(&AdapterDescriptor<'_>) -> T,
) -> T {
    let id = Id("regen-build");
    let version = Version(env!("CARGO_PKG_VERSION"));
    let package_sha256 = Digest(package.sha256());
    let json_id = Id("json-rfc8259-unique-utf8");
    let profile_version = Version("1.0.0");
    let profile_digest = Digest(PROFILES_SHA256);
    let profile = Binding {
        id: &json_id,
        version: &profile_version,
        sha256: &profile_digest,
    };
    let schema_id = Id("urn:regen:contract:common:1");
    let schema_digest = Digest(COMMON_SCHEMA_SHA256);
    let schema = Binding {
        id: &schema_id,
        version: &profile_version,
        sha256: &schema_digest,
    };
    let media = MediaProfile {
        media_type: "application/json",
        profile: &profile,
    };
    let media_refs = [&media];
    let limits = Limits::bounded();
    let streaming = Bool(false);
    let operations = [Operation::Transform, Operation::Index, Operation::Parse];
    let descriptors: [OperationDescriptor<'_>; 3] = std::array::from_fn(|i| OperationDescriptor {
        operation: &operations[i],
        inputs: &media_refs,
        outputs: &media_refs,
        config_schema: &schema,
        result_schema: &schema,
        determinism: OperationDescriptorDeterminism::PureDeterministic,
        inverse_relations: &[],
        limits: &limits,
        required_capabilities: &[],
        streaming: &streaming,
    });
    let refs: [&OperationDescriptor<'_>; 3] = std::array::from_fn(|i| &descriptors[i]);
    let target = Id("compiled-pure");
    let targets = [&target];
    use_descriptor(&AdapterDescriptor {
        format: AdapterDescriptorFormat,
        id: &id,
        version: &version,
        package_sha256: &package_sha256,
        contract_major: AdapterDescriptorContractMajor,
        minor_min: AdapterDescriptorMinorMin,
        minor_max: AdapterDescriptorMinorMax,
        operations: &refs,
        license_expression: "Apache-2.0",
        notices: &[],
        dependencies: &[],
        targets: &targets,
    })
}
#[derive(Debug, serde::Serialize)]
pub struct Selection {
    pub sources: Vec<String>,
    pub selected_occurrences: Vec<crate::Occurrence>,
    pub excluded_occurrences: Vec<crate::Occurrence>,
}
pub struct JsonProvider<'a> {
    descriptor: &'a AdapterDescriptor<'a>,
    node: &'a BuildNode<'a>,
    selection: RefCell<Option<Selection>>,
    selection_bytes: &'a Cell<u64>,
}
impl std::fmt::Debug for JsonProvider<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JsonProvider")
            .field("node", &self.node.id)
            .finish_non_exhaustive()
    }
}
impl<'a> JsonProvider<'a> {
    pub fn new(
        descriptor: &'a AdapterDescriptor<'a>,
        node: &'a BuildNode<'a>,
        selection_bytes: &'a Cell<u64>,
    ) -> Self {
        Self {
            descriptor,
            node,
            selection: RefCell::new(None),
            selection_bytes,
        }
    }
    pub fn node_id(&self) -> &str {
        self.node.id.0
    }
    pub fn record_selection(&self, observation: &mut crate::NodeObservation) -> Result<()> {
        if observation.node_id != self.node.id.0 {
            return Err(Error::invalid(
                "observation_binding",
                "JSON observation belongs to another node",
            ));
        }
        if observation.implementation.adapter_id != "regen-build" {
            return Ok(());
        }
        if observation
            .memo
            .as_ref()
            .is_some_and(|memo| memo.outcome == crate::memo::Outcome::Reused)
        {
            // The provider did not run: its outputs are the memoised bytes.
            observation.provenance = "memo_reused_selection_not_observed";
            return Ok(());
        }
        let selection = self
            .selection
            .borrow_mut()
            .take()
            .ok_or_else(|| Error::missing("JSON selection observation unavailable"))?;
        observation.sources = selection.sources;
        observation.selected_occurrences = selection.selected_occurrences;
        observation.excluded_occurrences = selection.excluded_occurrences;
        observation.provenance = "json_source_occurrences_not_coverage_or_inverse_proof";
        Ok(())
    }
    fn execute(
        &self,
        context: &InvocationContext<'_>,
        sink: &mut dyn OutputSink,
    ) -> Result<Selection> {
        let invocation = context.invocation;
        let limits = invocation.limits;
        if context.cancellation.is_cancelled() {
            return Err(Error::new(
                Disposition::Cancelled,
                "cancelled",
                "JSON operation cancelled",
            ));
        }
        let n = self.node;
        let has_digest = |digest: &str| {
            invocation
                .resources
                .resources
                .iter()
                .any(|r| r.kind == ResourceKind::Schema && r.artifact.sha256.0 == digest)
        };
        if !has_digest(COMMON_SCHEMA_SHA256) {
            return Err(Error::invalid(
                "config_schema",
                "selected common schema resource is not supplied",
            ));
        }
        if !has_digest(PROFILES_SHA256) {
            return Err(Error::invalid(
                "profile",
                "selected JSON profile resource is not supplied",
            ));
        }
        if invocation.operation.profile.id.0 != "json-rfc8259-unique-utf8"
            || invocation.operation.profile.version.0 != "1.0.0"
            || invocation.operation.profile.sha256.0 != PROFILES_SHA256
        {
            return Err(Error::new(
                Disposition::Unsupported,
                "profile",
                "unknown JSON profile",
            ));
        }
        let mut artifacts = Vec::new();
        artifacts.extend_from_slice(invocation.inputs);
        artifacts.push(invocation.operation.config.artifact);
        if *invocation.operation.operation != Operation::Parse {
            for r in invocation.resources.resources {
                if data_resource(r) {
                    artifacts.push(r.artifact);
                }
            }
        }
        let total = artifacts.iter().try_fold(0u64, |sum, a| {
            sum.checked_add(a.bytes)
                .ok_or_else(|| Error::limit("JSON active input bytes"))
        })?;
        if total > limits.memory_bytes / 8 {
            return Err(Error::limit("JSON active input bytes"));
        }
        let mut captured = BTreeMap::new();
        for a in artifacts {
            if a.media_type != "application/json" {
                return Err(Error::new(
                    Disposition::Unsupported,
                    "input_profile",
                    "JSON provider requires JSON artifacts",
                ));
            }
            if let std::collections::btree_map::Entry::Vacant(entry) = captured.entry(a.id.0) {
                entry.insert(crate::read(context.reader, a, limits.stream_bytes)?);
            }
        }
        let mut documents = BTreeMap::new();
        let mut storage = 0u64;
        for (id, bytes) in &captured {
            let mut budget = *limits;
            budget.memory_bytes = (limits.memory_bytes / 4)
                .checked_sub(storage)
                .filter(|n| *n > 0)
                .ok_or_else(|| Error::limit("JSON active document storage"))?;
            let document = Document::parse(bytes, &budget)?;
            storage = storage
                .checked_add(document.storage_bytes())
                .ok_or_else(|| Error::limit("JSON active storage"))?;
            documents.insert(*id, document);
        }
        let config = documents[invocation.operation.config.artifact.id.0].root();
        let mut inputs = Vec::with_capacity(invocation.inputs.len());
        for (i, a) in invocation.inputs.iter().enumerate() {
            let role = if *invocation.operation.operation == Operation::Parse {
                "format-validity"
            } else {
                n.inputs
                    .get(i)
                    .ok_or_else(|| {
                        Error::invalid(
                            "input_ports",
                            "JSON invocation input is not declared by this node",
                        )
                    })?
                    .role
                    .0
            };
            inputs.push((a.id.0, role, documents[a.id.0].root()));
        }
        let resources = if *invocation.operation.operation == Operation::Parse {
            BTreeMap::new()
        } else {
            invocation
                .resources
                .resources
                .iter()
                .filter(|r| data_resource(r))
                .map(|r| (r.artifact.id.0, documents[r.artifact.id.0].root()))
                .collect()
        };
        let mut bytes = Vec::new();
        let selection = if *invocation.operation.operation == Operation::Parse {
            if inputs.len() != 1 {
                return Err(Error::invalid(
                    "parse_inputs",
                    "JSON parsing requires one input",
                ));
            }
            validate_parse_config(config, invocation.operation.profile)?;
            if invocation.expected_outputs.iter().all(|e| e.maximum == 0) {
                return Ok(Selection {
                    sources: Vec::new(),
                    selected_occurrences: Vec::new(),
                    excluded_occurrences: Vec::new(),
                });
            }
            Value::Source(inputs[0].2)
                .write_json(&mut bytes, limits.output_bytes.min(limits.memory_bytes / 8))?;
            let retained = self
                .selection_bytes
                .get()
                .checked_add(size_of::<crate::Occurrence>() as u64 + 512)
                .ok_or_else(|| Error::limit("JSON aggregate provenance"))?;
            if retained > limits.report_bytes.min(limits.memory_bytes / 8) / 2 {
                return Err(Error::limit("JSON aggregate provenance"));
            }
            self.selection_bytes.set(retained);
            Selection {
                sources: vec![inputs[0].0.into()],
                selected_occurrences: vec![crate::Occurrence {
                    source: 0,
                    occurrence: inputs[0].2.occurrence,
                    start: inputs[0].2.span.start as u64,
                    end: inputs[0].2.span.end as u64,
                }],
                excluded_occurrences: Vec::new(),
            }
        } else {
            operations::validate_config(n.kind, config)?;
            if n.kind == BuildNodeKind::Order {
                for key in config.field("keys")?.array()? {
                    let comparison = crate::wire::binding(key.field("comparison")?)?;
                    if comparison.id() != "json-rfc8259-unique-utf8"
                        || comparison.version() != "1.0.0"
                        || comparison.digest() != PROFILES_SHA256
                    {
                        return Err(Error::invalid(
                            "comparison",
                            "unknown exact scalar comparison profile",
                        ));
                    }
                }
            }
            let result = operations::apply(n.kind, &inputs, &resources, config, limits)?;
            result
                .value
                .write_json(&mut bytes, limits.output_bytes.min(limits.memory_bytes / 8))?;
            let count =
                (result.selected_occurrences.len() + result.excluded_occurrences.len()) as u64;
            if count.saturating_mul(128) > limits.report_bytes.min(limits.memory_bytes / 8) / 2 {
                return Err(Error::limit("JSON occurrence report storage"));
            }
            Selection {
                sources: result.sources,
                selected_occurrences: result.selected_occurrences,
                excluded_occurrences: result.excluded_occurrences,
            }
        };
        if *invocation.operation.operation != Operation::Parse {
            let estimate = ((selection.selected_occurrences.capacity()
                + selection.excluded_occurrences.capacity()) as u64)
                .saturating_mul(size_of::<crate::Occurrence>() as u64)
                .saturating_add((selection.sources.capacity() as u64).saturating_mul(256))
                .saturating_add(256);
            let retained = self
                .selection_bytes
                .get()
                .checked_add(estimate)
                .ok_or_else(|| Error::limit("JSON aggregate provenance"))?;
            if retained > limits.report_bytes.min(limits.memory_bytes / 8) / 2 {
                return Err(Error::limit("JSON aggregate provenance"));
            }
            self.selection_bytes.set(retained);
        }
        emit_declarations(context, sink, &bytes)?;
        Ok(selection)
    }
}

fn emit_declarations(
    context: &InvocationContext<'_>,
    sink: &mut dyn OutputSink,
    bytes: &[u8],
) -> Result<()> {
    let limits = context.invocation.limits;
    let resources = context.invocation.resources.resources;
    let mut kind = None;
    for r in resources {
        let table = r.artifact.role.0 == crate::OUTPUT_DECLARATION_TABLE_ROLE;
        if !table && r.artifact.role.0 != OUTPUT_DECLARATION_ROLE {
            continue;
        }
        if kind
            .replace(table)
            .is_some_and(|previous| previous || table)
        {
            return Err(Error::invalid(
                "output_declaration_table",
                "supply one table or individual output declarations, never both",
            ));
        }
        let profile = r.artifact.profile;
        if r.kind != ResourceKind::Data
            || r.artifact.media_type
                != if table {
                    crate::OUTPUT_DECLARATION_TABLE_MEDIA
                } else {
                    "application/json"
                }
            || !crate::common_profile(profile)?
        {
            return Err(Error::invalid(
                "output_declaration_schema",
                "JSON output declarations must be common-schema data",
            ));
        }
    }
    if kind.is_none() {
        return Ok(());
    }
    let mut charged = 0u64;
    for r in resources {
        let mut emit = |declaration: DeclarationStorage| -> Result<()> {
            let stream = declaration
                .with_view(|d| sink.begin(d))
                .map_err(crate::sink_error)?;
            sink.write(stream, bytes).map_err(crate::sink_error)?;
            sink.end(stream).map_err(crate::sink_error)
        };
        if r.kind == ResourceKind::Data && r.artifact.role.0 == OUTPUT_DECLARATION_ROLE {
            let declaration_bytes = crate::read(context.reader, r.artifact, limits.control_bytes)?;
            charged = charged.saturating_add(
                declaration_bytes.len() as u64 + size_of::<DeclarationStorage>() as u64,
            );
            if charged > limits.memory_bytes / 8 {
                return Err(Error::limit("output declaration storage"));
            }
            let document =
                Document::parse_with_cancel(&declaration_bytes, limits, context.cancellation)?;
            emit(DeclarationStorage::from_node(document.root())?)?;
        }
        if r.kind == ResourceKind::Data && r.artifact.role.0 == crate::OUTPUT_DECLARATION_TABLE_ROLE
        {
            let table = crate::read(
                context.reader,
                r.artifact,
                crate::declaration_table_bytes(limits),
            )?;
            let schemas = crate::control::Schemas::new()?;
            crate::table_entries(&table, limits, &mut charged, |position, entry| {
                emit(crate::checked_entry(entry, position, limits, &schemas)?)
            })?;
        }
    }
    Ok(())
}
impl OperationProvider for JsonProvider<'_> {
    fn descriptor(&self) -> &AdapterDescriptor<'_> {
        self.descriptor
    }
    fn invoke(&self, context: &InvocationContext<'_>, sink: &mut dyn OutputSink) -> Disposition {
        match self.execute(context, sink) {
            Ok(selection) => {
                if *context.invocation.operation.operation != Operation::Parse
                    || context
                        .invocation
                        .expected_outputs
                        .iter()
                        .any(|e| e.maximum > 0)
                {
                    *self.selection.borrow_mut() = Some(selection);
                }
                Disposition::Completed
            }
            Err(error) => {
                let code = Id(error.code);
                let message = Text(&error.message);
                let diagnostic = Diagnostic {
                    code: &code,
                    severity: DiagnosticSeverity::Error,
                    message: &message,
                    phase: DiagnosticPhase::Operation,
                    related_ids: &[],
                    spans: &[],
                    units: &[],
                };
                let _ = sink.diagnostic(&diagnostic);
                error.disposition
            }
        }
    }
}
/// Explicit caller-owned providers admitted before the scoped built-ins are
/// created. No provider discovery or lifetime extension is performed.
pub struct CompiledRegistration<'a> {
    pub node: Option<&'a str>,
    pub provider: &'a dyn OperationProvider,
    pub identity: &'a ExecutionIdentity<'a>,
}
impl std::fmt::Debug for CompiledRegistration<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompiledRegistration")
            .field("node", &self.node)
            .field("identity", &self.identity)
            .finish_non_exhaustive()
    }
}

/// Compose per-node providers with explicit, resource-bound format-validity
/// policies. Actual inputs/outputs are checked by the registered Parse path;
/// independent source-unit, semantic, round-trip and coverage assurance is not run.
pub fn with_registry<T>(
    plan: &BuildPlan<'_>,
    identity: &ExecutionIdentity<'_>,
    reader: &dyn regen_core::ArtifactReader,
    additional: &[CompiledRegistration<'_>],
    use_registry: impl FnOnce(
        &mut ProviderRegistry<'_>,
        &[JsonProvider<'_>],
        &crate::text::TextProvider<'_>,
    ) -> Result<T>,
) -> Result<T> {
    with_registry_store(plan, identity, reader, additional, None, use_registry)
}

/// Compose providers with the caller's payload store, including its shared byte ledger.
/// `None` selects the same bounded memory store as [`with_registry`].
///
/// # Errors
/// Refuses invalid plan, provider or policy bindings.
///
/// There is no separate callback registration that can vouch for a parser:
/// ```compile_fail
/// let _ = regen_build::ParseBroker::default();
/// ```
pub fn with_registry_store<T>(
    plan: &BuildPlan<'_>,
    identity: &ExecutionIdentity<'_>,
    reader: &dyn regen_core::ArtifactReader,
    additional: &[CompiledRegistration<'_>],
    store: Option<crate::PayloadStore>,
    use_registry: impl FnOnce(
        &mut ProviderRegistry<'_>,
        &[JsonProvider<'_>],
        &crate::text::TextProvider<'_>,
    ) -> Result<T>,
) -> Result<T> {
    with_composition(
        plan,
        identity,
        reader,
        additional,
        store,
        #[cfg(feature = "executable")]
        None,
        use_registry,
    )
}

/// Payload storage for one composition; `None` selects the bounded memory store.
pub(crate) type Hosting = Option<crate::PayloadStore>;
pub(crate) fn with_composition<T>(
    plan: &BuildPlan<'_>,
    identity: &ExecutionIdentity<'_>,
    reader: &dyn regen_core::ArtifactReader,
    additional: &[CompiledRegistration<'_>],
    store: Hosting,
    #[cfg(feature = "executable")] executable: Option<(
        &crate::executable::ExecutableProvider<'_>,
        &ExecutionIdentity<'_>,
    )>,
    use_registry: impl FnOnce(
        &mut ProviderRegistry<'_>,
        &[JsonProvider<'_>],
        &crate::text::TextProvider<'_>,
    ) -> Result<T>,
) -> Result<T> {
    plan.limits.validate()?;
    let slots = (plan.nodes.len() as u64)
        .saturating_add(additional.len() as u64)
        .saturating_add(1);
    use regen_core::site_accounting::{admit_count, dag_admission_charge, dag_admission_share};
    admit_count(
        "compiled application nodes",
        plan.nodes.len() as u64,
        plan.limits,
        |limits| limits.dag_nodes,
    )?;
    admit_count(
        "compiled application registration bytes",
        dag_admission_charge(slots, 0, 0, 0, 0),
        plan.limits,
        dag_admission_share,
    )?;
    with_descriptor(identity.package, |descriptor| {
        crate::text::with_descriptor(identity.package, |text_descriptor| {
            let selection_bytes = Cell::new(0);
            let providers: Vec<_> = plan
                .nodes
                .iter()
                .map(|n| JsonProvider::new(descriptor, n, &selection_bytes))
                .collect();
            let mut registry = ProviderRegistry::with_store(
                store.unwrap_or_else(|| crate::PayloadStore::memory_bounded(plan.limits)),
            );
            let text_descriptor_bytes = crate::descriptor_json(
                text_descriptor,
                plan.limits
                    .control_bytes
                    .min(plan.limits.memory_bytes / 128),
            )?;
            let text_identity = ExecutionIdentity {
                adapter_id: "regen-text",
                version: env!("CARGO_PKG_VERSION"),
                package: identity.package,
                descriptor: &text_descriptor_bytes,
                runtime_closure: identity.runtime_closure,
            };
            let text_provider = crate::text::TextProvider::new(text_descriptor);
            #[cfg(feature = "executable")]
            if let Some((provider, identity)) = executable {
                registry.register_executable(None, provider, identity, plan.limits)?;
            }
            for registration in additional {
                registry.register(
                    registration.node,
                    registration.provider,
                    registration.identity,
                    plan.limits,
                )?;
            }
            registry.register(None, &text_provider, &text_identity, plan.limits)?;
            for (node, provider) in plan.nodes.iter().zip(&providers) {
                registry.register(Some(node.id.0), provider, identity, plan.limits)?;
                let policy = crate::bound_policy_resource(node)?;
                let bytes = crate::read(
                    reader,
                    policy,
                    plan.limits
                        .control_bytes
                        .min(plan.limits.memory_bytes / 128),
                )?;
                registry.bind_policy_bytes(node.id.0, &bytes, plan.limits)?;
            }
            use_registry(&mut registry, &providers, &text_provider)
        })
    })
}

fn equivalence<'a>(profile: &'a Binding<'a>) -> EquivalencePolicy<'a> {
    EquivalencePolicy {
        id: profile,
        object_order: EquivalencePolicyObjectOrder::Significant,
        number: EquivalencePolicyNumber::ExactSpelling,
        negative_zero: EquivalencePolicyNegativeZero::Distinct,
        nan: EquivalencePolicyNan::Unsupported,
        unicode: EquivalencePolicyUnicode,
        absence: EquivalencePolicyAbsence,
        record_order: EquivalencePolicyRecordOrder,
        multiplicity: EquivalencePolicyMultiplicity,
        trivia: EquivalencePolicyTrivia::Ignored,
        datetime: EquivalencePolicyDatetime::TypedComponents,
        allowed_losses: &[],
    }
}
fn parser_config<'a>(node: &'a BuildNode<'a>) -> Result<BoundDocument<'a>> {
    let mut configs =
        node.resources.resources.iter().filter(|r| {
            r.kind == ResourceKind::Data && r.artifact.role.0 == "parser-configuration"
        });
    let artifact = configs
        .next()
        .ok_or_else(|| Error::missing("explicit parser-configuration resource is required"))?
        .artifact;
    if configs.next().is_some() || !crate::common_profile(artifact.profile)? {
        return Err(Error::invalid(
            "parser_configuration",
            "one common-schema parser configuration is required",
        ));
    }
    Ok(BoundDocument {
        artifact,
        schema: artifact.profile,
    })
}
static FORMAT_DIMENSIONS: [&Dimension; 1] = [&Dimension::FormatValidity];
static NO_DISCLOSURE: Bool = Bool(false);
fn format_policy<'a>(
    equivalence: &'a EquivalencePolicy<'a>,
    extractor: &'a OperationBinding<'a>,
) -> EvaluationPolicy<'a> {
    EvaluationPolicy {
        dimensions: &FORMAT_DIMENSIONS,
        equivalence,
        inverse_mode: &InverseMode::PrimaryOutputOnly,
        inverse: None,
        comparator: None,
        extractor,
        expected_relation: None,
        isolation: EvaluationPolicyIsolation::TrustedInProcess,
        payload_disclosure_required: &NO_DISCLOSURE,
    }
}
/// Construct the exact supported policy to serialize as an evaluation-policy
/// resource before closing the node's ResourceSet. No policy bytes are hidden.
pub fn with_policy<T>(
    node: &BuildNode<'_>,
    use_policy: impl FnOnce(&EvaluationPolicy<'_>) -> Result<T>,
) -> Result<T> {
    let equivalence = equivalence(node.operation.profile);
    let config = parser_config(node)?;
    let extractor = OperationBinding {
        implementation: node.operation.implementation,
        operation: &Operation::Parse,
        profile: node.operation.profile,
        config: &config,
    };
    use_policy(&format_policy(&equivalence, &extractor))
}

pub(crate) fn validate_parse_config(
    config: &regen_formats::json::Node<'_>,
    expected: &Binding<'_>,
) -> Result<()> {
    config.closed(&[
        "format",
        "profile",
        "mode",
        "frontmatter",
        "unicode",
        "lossless_source",
    ])?;
    config.field("format")?.constant("regen.parse-config/1")?;
    let profile = crate::wire::binding(config.field("profile")?)?;
    if !profile.with_view(|profile| crate::binding_equal(profile, expected)) {
        return Err(Error::invalid(
            "parse_profile",
            "parser configuration selects a different profile",
        ));
    }
    for (key, value) in [
        ("mode", "strict"),
        ("frontmatter", "none"),
        ("unicode", "scalar_exact"),
        ("lossless_source", "not_requested"),
    ] {
        if config.field(key)?.string()? != value {
            return Err(Error::new(
                Disposition::Unsupported,
                "parse_config",
                "only strict scalar-exact parsing without frontmatter or source-codec support is implemented",
            ));
        }
    }
    Ok(())
}
