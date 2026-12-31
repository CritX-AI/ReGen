// SPDX-License-Identifier: Apache-2.0
//! Ordinary OperationProvider implementations. The embedding registers these in
//! its existing ProviderRegistry and pins package/config/schema bytes itself.
use crate::{
    Profile,
    json::{Document, Kind, Node},
    source::*,
};
use regen_core::unit_identity::{unit_id, universe_name};
use regen_core::{
    ArtifactStorage, BindingStorage, Error, InvocationContext, OperationProvider, OutputSink,
    Result, StreamHandle, contracts::*,
};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
pub(crate) mod decisions;
mod mapping;
mod mapping_carriers;
mod policy;
mod units;

pub struct FormatProvider<'a> {
    /// Bind source validation and the conversion to the same RST model.
    pub rst_markup: bool,
    descriptor: &'a AdapterDescriptor<'a>,
    profile: Profile,
    /// Only a per-unit dispositions or provenance writer sets this at its declared byte limit.
    #[doc(hidden)]
    pub per_unit_overflow: Option<&'a AtomicBool>,
    /// Set after the primary output and inventory, before addressing the optional records.
    #[doc(hidden)]
    pub records_started: Option<&'a AtomicBool>,
    /// Counts the record work of a run: `[0]` each record stream begun (an inventory, dispositions,
    /// provenance, a unit table) and each record model built, `[1]` each value written into one of those
    /// streams. A run that declares no record leaves both at zero.
    #[doc(hidden)]
    pub audit: Option<&'a [AtomicU64; 2]>,
    /// Writes the compact rows a complete run record requires. Between profiles without a typed-value
    /// address model the rows state units by occurrence: a carried value names the output's root value,
    /// and the run is refused where the output's unit table holds none (otherwise such a run is refused
    /// as before). Every output unit is the location of an edge of its own: where nobody resolved its
    /// origin, the edge's source states that, instead of the edge leaving the unit unnamed.
    #[doc(hidden)]
    pub complete_rows: bool,
    /// Counts each source unit's outcome where it is decided, for a summary: the decision of a record's
    /// dispositions runs, and no row, table or record stream is written unless one is declared.
    pub tally: Option<&'a crate::records::Tally>,
    /// The path the run takes, chosen by the embedding before anything is read ([`RunPath`]). On the plain path a
    /// parse checks the artifact with its reader alone ([`crate::check`]) and a serialization writes its result
    /// alone: no inventory, unit reference, record, address index or output digest is built, and no ceiling on
    /// source units applies. A plain provider refuses a declared record, inventory or tally instead of building
    /// one. The default is the evidence path, which is what every provider was before.
    pub path: RunPath,
    /// The evaluation owns this slot across the disposition-only provider boundary.
    pub refusal: Option<&'a std::cell::OnceCell<regen_core::LimitRefusal>>,
    /// The run's slot for what a plain check read ([`crate::Handoff`]): the check of the source artifact leaves its
    /// validated view there and the conversion of that artifact takes it. The embedding owns it for one run.
    pub handoff: Option<&'a crate::Handoff>,
    #[cfg(feature = "html-convert")]
    pub html: Option<&'a dyn crate::html_conversion::Reader>,
    #[cfg(feature = "sql")]
    pub sql: Option<&'a dyn crate::sql::Codec>,
    #[cfg(feature = "yaml")]
    saphyr: bool,
}

impl std::fmt::Debug for FormatProvider<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FormatProvider")
            .field("profile", &self.profile)
            .finish_non_exhaustive()
    }
}
impl<'a> FormatProvider<'a> {
    pub fn new(descriptor: &'a AdapterDescriptor<'a>, profile: Profile) -> Result<Self> {
        if !profile.available() {
            return Err(unsupported(
                "format_feature",
                "selected format is not installed",
                0,
            ));
        }
        Ok(Self {
            descriptor,
            profile,
            per_unit_overflow: None,
            records_started: None,
            audit: None,
            complete_rows: false,
            tally: None,
            refusal: None,
            path: RunPath::Evidence,
            handoff: None,
            rst_markup: false,
            #[cfg(feature = "html-convert")]
            html: None,
            #[cfg(feature = "sql")]
            sql: None,
            #[cfg(feature = "yaml")]
            saphyr: false,
        })
    }
    #[cfg(feature = "yaml")]
    pub fn new_saphyr_comparator(descriptor: &'a AdapterDescriptor<'a>) -> Result<Self> {
        if descriptor.id.0 != "regen-formats-yaml-saphyr" {
            return Err(Error::invalid(
                "comparator_identity",
                "separate YAML typed comparator requires its own exact descriptor identity",
            ));
        }
        Ok(Self {
            descriptor,
            profile: Profile::Yaml,
            per_unit_overflow: None,
            records_started: None,
            audit: None,
            complete_rows: false,
            tally: None,
            refusal: None,
            path: RunPath::Evidence,
            handoff: None,
            rst_markup: false,
            #[cfg(feature = "html-convert")]
            html: None,
            #[cfg(feature = "sql")]
            sql: None,
            saphyr: true,
        })
    }
    fn compare(
        &self,
        left: &[u8],
        right: &[u8],
        bound: &crate::Context<'_>,
        policy: &EquivalencePolicy<'_>,
        limits: &Limits,
        cancel: &dyn regen_core::Cancellation,
    ) -> Result<bool> {
        #[cfg(feature = "yaml")]
        if self.saphyr {
            return crate::yaml::saphyr::compare(left, right, policy, limits, cancel);
        }
        crate::compare_in(self.profile, left, right, bound, policy, limits, cancel)
    }
    pub fn profile(&self) -> Profile {
        self.profile
    }
    fn execute<'i>(
        &self,
        context: &InvocationContext<'i>,
        sink: &mut dyn OutputSink,
        error_source: &mut Option<&'i ArtifactRef<'i>>,
    ) -> Result<()> {
        let invocation = context.invocation;
        let limits = invocation.limits;
        check_cancel(context.cancellation)?;
        // Two reports of one run are written side by side (a record and the unit table it refers to).
        let sink = &std::cell::RefCell::new(sink);
        let profiles_digest = self.profile.contract_digest();
        check_profile(
            invocation.operation.profile,
            self.profile.id(),
            profiles_digest,
        )?;
        let config_bytes = read(
            context,
            invocation.operation.config.artifact,
            limits.control_bytes,
        )?;
        let config = Document::parse_with_cancel(&config_bytes, limits, context.cancellation)
            .map_err(|error| error.in_phase(DiagnosticPhase::Admission))?;
        let declarations = declarations(context)?;
        // The resources a requirements format reads beside the artifact, by the role the run binds them under.
        let resource = |role: &str| -> Result<Option<Vec<u8>>> {
            // A dump's table mapping may be as large as the schema it describes.
            #[cfg(feature = "sql")]
            let maximum = if role == "sql-tables" {
                crate::sql::MAPPING_BYTES.max(limits.control_bytes)
            } else {
                limits.control_bytes
            };
            #[cfg(not(feature = "sql"))]
            let maximum = limits.control_bytes;
            let mut found = invocation
                .resources
                .resources
                .iter()
                .filter(|resource| resource.artifact.role.0 == role);
            match (found.next(), found.next()) {
                (None, _) => Ok(None),
                (Some(resource), None) => read(context, resource.artifact, maximum).map(Some),
                _ => Err(Error::invalid(
                    "format_resources",
                    format!("more than one resource has the role {role}"),
                )),
            }
        };
        let [needs_configuration, requirements_mapping, requirements_loss] =
            crate::RESOURCE_ROLES.map(resource);
        let (needs_configuration, requirements_mapping, requirements_loss) = (
            needs_configuration?,
            requirements_mapping?,
            requirements_loss?,
        );
        // What a conversion states it dropped under a named policy; recorded with the units below.
        let exclusions = crate::Exclusions::default();
        // Only a run that writes records, or counts their outcomes, collects what a conversion states it dropped
        // or moved.
        let recorded = self.tally.is_some()
            || declarations.iter().any(|declared| {
                matches!(declared.role.as_str(), "dispositions" | "provenance")
                    || declared.role == crate::records::SOURCE_UNITS_ROLE
                    || declared.role == crate::records::OUTPUT_UNITS_ROLE
                    || declared.role == "source-units"
            });
        #[cfg(feature = "sql")]
        let tables = resource("sql-tables")?;
        let bound = crate::Context {
            #[cfg(feature = "html-convert")]
            html: self.html,
            #[cfg(feature = "sql")]
            sql: crate::sql::Context {
                codec: self.sql,
                options: crate::sql::Options {
                    tables: tables.as_deref(),
                    strict: match resource("sql-strict")?.as_deref() {
                        None => false,
                        Some(b"true") => true,
                        Some(_) => {
                            return Err(Error::invalid(
                                "sql_options",
                                "expected sql-strict resource to contain true",
                            ));
                        }
                    },
                },
            },
            needs_configuration: needs_configuration.as_deref(),
            mapping: requirements_mapping.as_deref(),
            loss: requirements_loss.as_deref(),
            excluded: recorded.then_some(&exclusions),
            // Set per artifact below, where a plain run hands a check's reading to its conversion.
            handoff: None,
            rst_markup: self.rst_markup,
        };
        match *invocation.operation.operation {
            Operation::Parse | Operation::Index => {
                if invocation.inputs.len() != 1 {
                    return Err(Error::invalid(
                        "format_inputs",
                        "parse/index requires exactly one input",
                    ));
                }
                let extract = *invocation.operation.operation == Operation::Index;
                let root = config.root();
                let mut universes = [true; 6];
                if extract {
                    root.closed(&[
                        "format",
                        "profile",
                        "universes",
                        "include_unexecuted_branches",
                        "malformed_intervals",
                    ])?;
                    root.field("format")?.constant("regen.extract-config/1")?;
                    if !root.field("include_unexecuted_branches")?.boolean()? {
                        return Err(Error::invalid(
                            "extract_branches",
                            "static unexecuted branch inventory cannot be omitted",
                        ));
                    }
                    root.field("malformed_intervals")?
                        .constant("retain_unknown")?;
                    universes = [false; 6];
                    let selected = root.field("universes")?.array()?;
                    if selected.is_empty() {
                        return Err(Error::invalid(
                            "extract_universes",
                            "at least one universe is required",
                        ));
                    }
                    for universe in selected {
                        let index = universe_index(universe.string()?)?;
                        if universes[index] {
                            return Err(Error::invalid("extract_universes", "duplicate universe"));
                        }
                        universes[index] = true;
                    }
                } else {
                    self.parse_config(root, invocation.operation.profile)?;
                }
                binding_equal(root.field("profile")?, invocation.operation.profile)?;
                let input = invocation.inputs[0];
                check_profile(input.profile, self.profile.id(), profiles_digest)?;
                *error_source = Some(input);
                let bytes = read(context, input, limits.stream_bytes)?;
                if self.path == RunPath::Evidence
                    && let Some(declaration) =
                        declarations.iter().find(|d| d.role == "source-units")
                {
                    let mut stream = Report::begin(
                        declaration,
                        sink,
                        limits.report_bytes,
                        context.cancellation,
                        self.audit,
                    )?;
                    stream.write(b"[")?;
                    let mut first = true;
                    let result = crate::source_units_in(
                        self.profile,
                        &bytes,
                        &bound,
                        input.id.0,
                        limits,
                        context.cancellation,
                        |unit| {
                            if !universes[universe_index(universe_name(*unit.universe))?] {
                                return Ok(());
                            }
                            if !first {
                                stream.write(b",")?;
                            }
                            first = false;
                            stream.json(unit)
                        },
                    );
                    result?;
                    stream.write(b"]")?;
                    stream.finish()?;
                } else if self.path == RunPath::Plain {
                    // A plain conversion's check: the reader alone, under the plain path's limits. It inventories
                    // nothing, so it refuses to be asked for units.
                    if extract
                        || declarations
                            .iter()
                            .any(|declared| declared.role == "source-units")
                    {
                        return Err(Error::invalid(
                            "format_output",
                            "a plain conversion checks an artifact and reports nothing about it",
                        ));
                    }
                    // The check of the source artifact leaves what it read for its conversion; an output's is dropped.
                    #[cfg(feature = "requirements")]
                    let bound = crate::Context {
                        handoff: self
                            .handoff
                            .filter(|_| input.role.0 == "source")
                            .map(|slot| crate::Handed {
                                verified: Some(input.sha256.0),
                                ..slot.bind(&bytes)
                            }),
                        ..bound
                    };
                    crate::check(
                        self.profile,
                        &bytes,
                        &bound,
                        &RunPath::Plain.limits(limits),
                        context.cancellation,
                    )?;
                } else {
                    if extract {
                        return Err(Error::missing(
                            "index requires a bound source-units report declaration",
                        ));
                    }
                    // Nothing is reported: the artifact is read to its end and its units are counted against the
                    // unit limit, without building a unit reference. Above the size of per-unit records its leaves
                    // and syntax are counted as the groups a record of it states, so the unit limit bounds its
                    // typed values and not its characters.
                    crate::source_units_checked(
                        self.profile,
                        &bytes,
                        &bound,
                        bytes.len() > crate::records::PER_UNIT_SOURCE_BYTES,
                        input.id.0,
                        limits,
                        context.cancellation,
                    )?;
                }
                Ok(())
            }
            Operation::Compare => {
                let root = config.root();
                root.closed(&["format", "policy", "expected_relation"])?;
                root.field("format")?.constant("regen.compare-config/1")?;
                // The policy in config must equal the independently prebound
                // invocation policy in every field, not merely in its ID.
                let policy_bytes =
                    bounded_json(invocation.evaluation.equivalence, limits.control_bytes)?;
                let exact =
                    Document::parse_with_cancel(&policy_bytes, limits, context.cancellation)?;
                if !metadata_equal(
                    root.field("policy")?,
                    exact.root(),
                    invocation.evaluation.equivalence,
                    context.cancellation,
                )? {
                    return Err(Error::invalid(
                        "comparison_policy",
                        "CompareConfig differs from prebound equivalence policy",
                    ));
                }
                let relation = root.field("expected_relation")?;
                let domain = !matches!(relation.kind, Kind::Null);
                if domain {
                    return Err(unsupported(
                        "domain_relation",
                        "a generic format comparator does not implement an arbitrary application domain oracle",
                        relation.span.start,
                    ));
                }
                if declarations
                    .iter()
                    .any(|declaration| declaration.role == "checked-mappings")
                {
                    return mapping::execute(self, context, &mut **sink.borrow_mut())
                        .map_err(|error| error.in_phase(DiagnosticPhase::Comparison));
                }
                if invocation.inputs.is_empty() || !invocation.inputs.len().is_multiple_of(2) {
                    return Err(Error::invalid(
                        "comparison_inputs",
                        "comparison requires ordered [original..., reconstruction...] pairs",
                    ));
                }
                let half = invocation.inputs.len() / 2;
                let mut equivalent = true;
                for (left, right) in invocation.inputs[..half]
                    .iter()
                    .zip(&invocation.inputs[half..])
                {
                    check_profile(left.profile, self.profile.id(), profiles_digest)?;
                    check_profile(right.profile, self.profile.id(), profiles_digest)?;
                    if left.role.0 != right.role.0 || left.profile.id.0 != right.profile.id.0 {
                        equivalent = false;
                    }
                    let left_bytes = read(context, left, limits.stream_bytes)?;
                    let right_bytes = read(context, right, limits.stream_bytes)?;
                    if !self.compare(
                        &left_bytes,
                        &right_bytes,
                        &bound,
                        invocation.evaluation.equivalence,
                        limits,
                        context.cancellation,
                    )? {
                        equivalent = false;
                    }
                }
                let declaration = declarations
                    .iter()
                    .find(|d| d.role == "comparison")
                    .ok_or_else(|| Error::missing("comparison report declaration"))?;
                let result = DimensionResult {
                    dimension: &Dimension::SemanticRoundTrip,
                    verdict: if equivalent {
                        &Verdict::Pass
                    } else {
                        &Verdict::Fail
                    },
                    reason: &Text(
                        "Pinned complete typed relation; parser implementation correlation disclosed in format documentation. Host byte equality is separate.",
                    ),
                    evidence: &[],
                    comparison_artifacts: invocation.inputs,
                    expected_relation: None,
                };
                // A comparison's result is the operation's product, not a record of it.
                let mut report = Report::begin(
                    declaration,
                    sink,
                    limits.report_bytes,
                    context.cancellation,
                    None,
                )?;
                report.json(&result)?;
                report.finish()
            }
            Operation::Serialize | Operation::Render => {
                if invocation.inputs.len() != 1 {
                    return Err(Error::invalid(
                        "format_inputs",
                        "serialization/render requires exactly one input",
                    ));
                }
                let root = config.root();
                let final_newline;
                let loss;
                let conversion;
                if *invocation.operation.operation == Operation::Serialize {
                    root.closed(&[
                        "format",
                        "profile",
                        "unsupported",
                        "conversion_policy",
                        "loss_policy",
                        "final_newline",
                    ])?;
                    root.field("format")?.constant("regen.serialize-config/1")?;
                    root.field("unsupported")?.constant("reject")?;
                    binding_equal(root.field("profile")?, invocation.operation.profile)?;
                    final_newline = root.field("final_newline")?.boolean()?;
                    let (contract_id, contract) = crate::conversion_contract(
                        profile_from_id(
                            invocation
                                .inputs
                                .first()
                                .ok_or_else(|| Error::missing("serialization input"))?
                                .profile
                                .id
                                .0,
                            self.profile,
                            None,
                            None,
                        )?,
                        self.profile,
                    );
                    let (_, mode) = bound_document(
                        context,
                        root.field("conversion_policy")?,
                        contract_id,
                        contract,
                        |policy| {
                            policy.closed(&["format", "mode"])?;
                            policy
                                .field("format")?
                                .constant("regen.format-conversion/1")?;
                            let mode = policy.field("mode")?.string()?;
                            if mode != "same-profile"
                                && !crate::data_conversions().any(|(id, _, _)| *id == mode)
                                && !crate::REQUIREMENTS_MODES.contains(&mode)
                            {
                                return Err(unsupported(
                                    "conversion_mode",
                                    "unknown checked conversion policy",
                                    policy.span.start,
                                ));
                            }
                            Ok(mode.to_owned())
                        },
                    )?;
                    conversion = mode;
                    let (binding, ()) = bound_document(
                        context,
                        root.field("loss_policy")?,
                        "urn:regen:formats:loss:1",
                        crate::LOSS_SCHEMA_BYTES,
                        |policy| {
                            policy.closed(&["format", "normalization", "aliases", "references"])?;
                            policy.field("format")?.constant("regen.format-loss/1")?;
                            policy
                                .field("normalization")?
                                .constant("syntax-and-trivia")?;
                            policy.field("aliases")?.constant("expand")?;
                            policy.field("references")?.constant("inline")
                        },
                    )?;
                    loss = Some(binding);
                } else {
                    // RenderConfig is host-admitted offline. Its selected profile
                    // and resource closure are checked without assuming HTML
                    // escaping is a serializer for other output languages.
                    root.closed(&[
                        "format",
                        "profile",
                        "context",
                        "template",
                        "escaping_policy",
                        "trusted_safe_inputs",
                        "domain_schema",
                    ])?;
                    root.field("format")?.constant("regen.render-config/1")?;
                    binding_equal(root.field("profile")?, invocation.operation.profile)?;
                    root.field("context")?.constant("html_text")?;
                    if !matches!(root.field("template")?.kind, Kind::Null)
                        || !root.field("trusted_safe_inputs")?.array()?.is_empty()
                    {
                        return Err(unsupported(
                            "markdown_render_template",
                            "CommonMark is not a template or trusted-safe interpolation operation",
                            0,
                        ));
                    }
                    render_policy(context, root.field("escaping_policy")?)?;
                    let schema_digest = root.field("domain_schema")?.field("sha256")?.string()?;
                    if !invocation.resources.resources.iter().any(|r| {
                        r.kind == ResourceKind::Schema && r.artifact.sha256.0 == schema_digest
                    }) {
                        return Err(Error::missing(
                            "render domain schema must be supplied offline",
                        ));
                    }
                    final_newline = true;
                    loss = None;
                    conversion = "same-profile".to_owned();
                }
                let input = invocation.inputs[0];
                let source = read(context, input, limits.stream_bytes)?;
                let source_profile = profile_from_id(
                    input.profile.id.0,
                    self.profile,
                    Some(&source),
                    Some(&conversion),
                )?;
                check_profile(
                    input.profile,
                    source_profile.id(),
                    source_profile.contract_digest(),
                )?;
                let primary: Vec<_> = declarations
                    .iter()
                    .filter(|d| {
                        matches!(
                            d.kind,
                            OutputDeclarationKind::PrimaryRequired
                                | OutputDeclarationKind::PrimaryOptional
                        )
                    })
                    .collect();
                if primary.len() != 1 {
                    return Err(Error::invalid(
                        "format_output",
                        "format serialization/render requires exactly one primary declaration",
                    ));
                }
                let declaration = primary[0];
                declaration.profile.with_view(|binding| {
                    check_profile(
                        binding,
                        if *invocation.operation.operation == Operation::Render {
                            "html-pinned-tree-construction"
                        } else {
                            self.profile.id()
                        },
                        profiles_digest,
                    )
                })?;
                if *invocation.operation.operation == Operation::Serialize
                    && declaration.profile.id() != self.profile.id()
                {
                    return Err(unsupported(
                        "conversion_profile",
                        "select an explicit checked format conversion API for cross-profile conversion",
                        0,
                    ));
                }
                *error_source = Some(input);
                // A plain run declares its result alone and states no exclusion, before anything is read.
                if self.path == RunPath::Plain && (declarations.len() != 1 || self.tally.is_some())
                {
                    return Err(Error::invalid(
                        "format_output",
                        "a plain conversion declares its result alone and writes no record",
                    ));
                }
                let run_limits = self.path.limits(limits);
                // A plain conversion takes what the check of this artifact read, where the run's slot holds it.
                #[cfg(feature = "requirements")]
                let bound = crate::Context {
                    rst_markup: crate::rst_markup_pair(source_profile, self.profile),
                    handoff: self
                        .handoff
                        .filter(|_| self.path == RunPath::Plain)
                        .map(|slot| crate::Handed {
                            verified: Some(input.sha256.0),
                            ..slot.bind(&source)
                        }),
                    ..bound
                };
                // In grouped JSON normalization all typed occurrences precede the spelling
                // groups and the writer preserves their order. Only the depth cut of the
                // provenance edges is needed; do not build two address maps to recover it.
                let aligned = source_profile == Profile::Json
                    && self.profile == Profile::Json
                    && conversion == "same-profile"
                    && source.len() > crate::records::PER_UNIT_SOURCE_BYTES
                    && invocation.evaluation.equivalence.trivia == EquivalencePolicyTrivia::Ignored
                    && invocation.evaluation.equivalence.number
                        != EquivalencePolicyNumber::IeeeBits
                    && declarations
                        .iter()
                        .any(|d| d.role == crate::records::SOURCE_UNITS_ROLE);
                let mut deep = Vec::new();
                let output = if aligned {
                    let mut out = Vec::new();
                    let mut depth = 0;
                    // Source bytes, syntax root and document root occupy slots 0 through 2.
                    deep.extend([false; 3]);
                    crate::json::stream_with(
                        &source,
                        &run_limits,
                        context.cancellation,
                        Some(&mut out),
                        run_limits.output_bytes,
                        &mut |event, budget| {
                            use crate::json::Event;
                            if matches!(event, Event::Close { .. }) {
                                depth -= 1;
                                return Ok(());
                            }
                            if deep.len() as u64 >= run_limits.units {
                                return Err(exceeded(
                                    "units",
                                    "source unit population",
                                    deep.len() as u64 + 1,
                                    run_limits.units,
                                    Quantity::Records,
                                ));
                            }
                            budget.push(&mut deep, depth > 2)?;
                            if matches!(event, Event::Open { .. }) {
                                depth += 1;
                            }
                            Ok(())
                        },
                    )?;
                    crate::finish_lines(
                        out,
                        final_newline,
                        source.len(),
                        &run_limits,
                        context.cancellation,
                    )?
                } else if *invocation.operation.operation == Operation::Serialize {
                    conversion_bytes(
                        &conversion,
                        self.profile,
                        source_profile,
                        &source,
                        &bound,
                        &run_limits,
                        context.cancellation,
                        final_newline,
                    )?
                } else {
                    crate::render_markdown(
                        self.profile,
                        &source,
                        &run_limits,
                        context.cancellation,
                    )?
                };
                // A plain conversion writes its result and is done: the host stages and digests it for installation,
                // under the output ceiling the conversion's holding declares.
                if self.path == RunPath::Plain {
                    if let Some(ceiling) = crate::holding(&conversion, source_profile, self.profile)
                        .ceilings(RunPath::Plain, limits)
                        .output
                    {
                        ceiling.admit(output.len() as u64, "serialized output bytes")?;
                    }
                    declaration.with_view(|d| -> Result<()> {
                        let mut sink = sink.borrow_mut();
                        let handle = sink.begin(d).map_err(sink_error)?;
                        sink.write(handle, &output).map_err(sink_error)?;
                        sink.end(handle).map_err(sink_error)
                    })?;
                    return check_cancel(context.cancellation);
                }
                let metadata = ArtifactStorage::capture(
                    &declaration.id,
                    &declaration.role,
                    &declaration.media_type,
                    declaration.profile.clone(),
                    &output,
                )?;
                declaration.with_view(|d| -> Result<()> {
                    let mut sink = sink.borrow_mut();
                    let handle = sink.begin(d).map_err(sink_error)?;
                    sink.write(handle, &output).map_err(sink_error)?;
                    sink.end(handle).map_err(sink_error)
                })?;
                if let Some(report) = declarations.iter().find(|d| d.role == "output-inventory") {
                    metadata.with_view(|artifact| -> Result<()> {
                        let entry = OutputEntry {
                            artifact,
                            kind: if declaration.kind == OutputDeclarationKind::PrimaryRequired {
                                OutputEntryKind::PrimaryRequired
                            } else {
                                OutputEntryKind::PrimaryOptional
                            },
                        };
                        let entries = [&entry];
                        let inventory = OutputInventory {
                            format: OutputInventoryFormat,
                            request_id: invocation.request_id,
                            entries: &entries,
                            inverse_mode: &InverseMode::PrimaryOutputOnly,
                            disclosure_state: OutputInventoryDisclosureState::Complete,
                            disclosures: &[],
                            source_carrying_codec: &Bool(false),
                        };
                        let mut stream = Report::begin(
                            report,
                            sink,
                            limits.report_bytes,
                            context.cancellation,
                            self.audit,
                        )?;
                        stream.json(&inventory)?;
                        stream.finish()
                    })?;
                }

                // A named policy is bound by the loss selection the run supplied, else by the bytes of the conversion contract.
                let stated_digest = regen_core::sha256(
                    requirements_loss
                        .as_deref()
                        .unwrap_or(crate::conversion_contract(source_profile, self.profile).1),
                );
                let exact_output = source_profile == self.profile
                    && conversion == "same-profile"
                    && source == output;
                // A conversion with a requirements format records the lexical leaves and syntax units of both
                // artifacts as groups with exact counts, and each typed value as a unit of its own.
                // A compact run states each unit once, in the unit table of its artifact, and refers to it from its
                // dispositions and its provenance. Above the size of per-unit records it records every format grouped.
                let table_of =
                    |role: &str| declarations.iter().find(|declared| declared.role == role);
                let (source_table, output_table) = (
                    table_of(crate::records::SOURCE_UNITS_ROLE),
                    table_of(crate::records::OUTPUT_UNITS_ROLE),
                );
                let compact = source_table.is_some() || output_table.is_some();
                if compact
                    && (source_table.is_none()
                        || output_table.is_none()
                        || table_of("dispositions").is_none()
                        || table_of("provenance").is_none()
                        || *invocation.operation.operation != Operation::Serialize)
                {
                    return Err(Error::invalid(
                        "format_output",
                        "a compact run declares its dispositions, its provenance and both unit tables together",
                    ));
                }
                // A dump conversion records whole documents, not relations between individual values.
                let documents = matches!(source_profile, Profile::SqlPg | Profile::SqlSqlite)
                    || matches!(self.profile, Profile::SqlPg | Profile::SqlSqlite);
                // A counted run groups as a compact record does, so that it counts the rows that record has.
                let grouped = crate::has_document_view(source_profile)
                    || crate::has_document_view(self.profile)
                    || ((compact || self.tally.is_some())
                        && source.len() > crate::records::PER_UNIT_SOURCE_BYTES);
                if let Some(tally) = self.tally {
                    tally.grouped.set(grouped && !documents);
                }
                let recording = declarations
                    .iter()
                    .any(|report| matches!(report.role.as_str(), "dispositions" | "provenance"));
                let need_native = *invocation.operation.operation == Operation::Serialize
                    && !documents
                    && (recording || self.tally.is_some());
                // A counted run builds the comparison a record's dispositions need, and no record.
                if need_native
                    && recording
                    && let Some(started) = self.records_started
                {
                    started.store(true, Ordering::Relaxed);
                }
                if need_native
                    && recording
                    && let Some([collectors, _]) = self.audit
                {
                    collectors.fetch_add(1, Ordering::Relaxed);
                }
                if need_native
                    && (source.len() as u64).saturating_add(output.len() as u64)
                        > limits.memory_bytes / 8
                {
                    return Err(exceeded(
                        "memory_bytes",
                        "simultaneous native mapping input/output storage",
                        (source.len() as u64).saturating_add(output.len() as u64),
                        limits.memory_bytes / 8,
                        Quantity::Bytes,
                    )
                    .for_record());
                }
                let mut native_limits = *limits;
                native_limits.memory_bytes /= 4;
                // The address index of an artifact has the share the measuring host gives it: a quarter.
                let mut index_limits = *limits;
                index_limits.memory_bytes /= 4;
                // A refusal from here to the indexes belongs to the record or the summary: `--evidence none` avoids it.
                // The typed-value models and address indexes a record or a summary needs are one collector.
                if need_native {
                    collector();
                }
                let source_model = if need_native {
                    crate::semantic::Model::parse_in(
                        source_profile,
                        &source,
                        &bound,
                        &native_limits,
                        context.cancellation,
                    )
                    .map_err(Error::for_record)?
                } else {
                    None
                };
                let output_model = if need_native && !exact_output {
                    crate::semantic::Model::parse_in(
                        self.profile,
                        &output,
                        &bound,
                        &native_limits,
                        context.cancellation,
                    )
                    .map_err(Error::for_record)?
                } else {
                    None
                };
                let output_model_view = if exact_output {
                    source_model.as_ref()
                } else {
                    output_model.as_ref()
                };
                // Without an address model on either side, a run that admits it states its rows by occurrence, and a
                // carried value names the output's root value, which the output's own unit table must then hold.
                let addressless = compact
                    && self.complete_rows
                    && source_model.is_none()
                    && output_model_view.is_none();
                let rooted = std::cell::Cell::new(false);
                if compact
                    && !addressless
                    && (source_model.is_none() || output_model_view.is_none())
                {
                    return Err(unsupported(
                        "compact_records",
                        "compact records refer to typed values by their address, and this profile has no typed-value address model; its records are written per unit",
                        0,
                    ));
                }
                let source_index = source_model
                    .as_ref()
                    .filter(|_| !aligned)
                    .map(|model| {
                        model.index_rows(
                            source_profile,
                            &source,
                            grouped,
                            input.id.0,
                            &index_limits,
                            context.cancellation,
                            |_| Ok(()),
                        )
                    })
                    .transpose()
                    .map_err(Error::for_record)?;
                let output_index = output_model_view
                    .filter(|_| !aligned)
                    .map(|model| {
                        model.index_rows(
                            self.profile,
                            &output,
                            grouped,
                            &declaration.id,
                            &index_limits,
                            context.cancellation,
                            |_| Ok(()),
                        )
                    })
                    .transpose()
                    .map_err(Error::for_record)?;
                let decisions = decisions::Decisions::new(
                    &exclusions,
                    &conversion,
                    source_profile,
                    self.profile,
                    source_index.as_ref(),
                    output_index.as_ref(),
                    *invocation.operation.operation == Operation::Serialize
                        && conversion != "same-profile",
                );
                let moves = &decisions.moves;
                // Actual native semantic addresses bind normalized data nodes.
                // Host/C independently re-extract and recheck these assertions.
                let dispositions = declarations.iter().find(|d| d.role == "dispositions");
                if dispositions.is_some() || self.tally.is_some() {
                    let equivalent = if exact_output {
                        true
                    } else if !documents
                        && source_model.is_none()
                        && *invocation.operation.operation == Operation::Serialize
                        && source_profile == self.profile
                    {
                        match crate::compare_in(
                            self.profile,
                            &source,
                            &output,
                            &bound,
                            invocation.evaluation.equivalence,
                            limits,
                            context.cancellation,
                        ) {
                            Ok(value) => value,
                            Err(error) if error.disposition == Disposition::Unsupported => false,
                            Err(error) => return Err(error),
                        }
                    } else {
                        false
                    };

                    let permitted = loss.as_ref().is_some_and(|p| {
                        invocation
                            .evaluation
                            .equivalence
                            .allowed_losses
                            .iter()
                            .any(|id| id.0 == p.id())
                    });
                    let output_digest = metadata.digest();
                    let output_identity = regen_core::sha256(
                        format!("{}\0{output_digest}\0{}", declaration.id, UNIVERSE_VERSION)
                            .as_bytes(),
                    );
                    let mut rows = dispositions
                        .map(|report| {
                            Report::begin(
                                report,
                                sink,
                                limits.report_bytes,
                                context.cancellation,
                                self.audit,
                            )
                        })
                        .transpose()?;
                    if source_table.is_none()
                        && let Some(stream) = rows.as_mut()
                    {
                        stream.overflow = self.per_unit_overflow;
                    }
                    let mut table = source_table
                        .map(|table| {
                            Report::begin(
                                table,
                                sink,
                                limits.report_bytes,
                                context.cancellation,
                                self.audit,
                            )
                        })
                        .transpose()?;
                    if let Some(stream) = rows.as_mut() {
                        stream.write(b"[")?;
                    }
                    if let (Some(table), Some(stream)) = (table.as_mut(), rows.as_mut()) {
                        table.write(b"[")?;
                        table.row(&crate::records::UNITS_FORMAT)?;
                        table.row(input)?;
                        table.row(&UNIVERSE_VERSION)?;
                        stream.row(&crate::records::DISPOSITIONS_FORMAT)?;
                        stream.row(&UNIVERSE_VERSION)?;
                        stream.row(&[input])?;
                        metadata.with_view(|output| stream.row(&[output]))?;
                        stream.row(&decisions.reasons().collect::<Vec<_>>())?;
                    }
                    let mut first = true;
                    let mut emit = |unit: &UnitRef<'_>| -> Result<()> {
                        if let Some(table) = table.as_mut() {
                            table.row(&crate::records::unit_row(unit))?;
                        } else if let Some(stream) = rows.as_mut() {
                            if !first {
                                stream.write(b",")?
                            }
                            first = false;
                        }
                        let node = source_index.as_ref().and_then(|index| {
                            if compact {
                                index.row(unit)
                            } else {
                                index.unit(unit)
                            }
                        });
                        let alias = node
                            .zip(source_index.as_ref())
                            .is_some_and(|(node, index)| index.is_reference_node(node))
                            || unit.path.iter().any(|part| part.0 == "alias-expansion");
                        let decisions::Decision {
                            disposition,
                            target,
                            dropped,
                            reason,
                            reason_index,
                        } = if aligned && *unit.universe == Universe::TypedValues {
                            let reason_index = usize::from(!exact_output);
                            decisions::Decision {
                                disposition: if exact_output {
                                    "passthrough"
                                } else {
                                    "mapped"
                                },
                                target: None,
                                dropped: None,
                                reason: decisions::DISPOSITION_REASONS
                                    .get(reason_index)
                                    .ok_or_else(|| Error::missing("JSON disposition reason"))?,
                                reason_index,
                            }
                        } else {
                            decisions.decide(
                                node,
                                *unit.universe,
                                unit.span.map(|span| (span.start, span.end)),
                                alias,
                                &source,
                                &output,
                                exact_output,
                                equivalent,
                                permitted,
                                documents,
                                invocation.evaluation.equivalence,
                                context.cancellation,
                                |error| {
                                    // Compact table rows omit their derived UnitId. A diagnostic is a full
                                    // reference, so reconstruct that one identity on the exceptional path.
                                    let emit = |reference: &UnitRef<'_>| {
                                        sink.borrow_mut()
                                            .diagnostic(&Diagnostic {
                                                code: &Id(error.code),
                                                severity: DiagnosticSeverity::Warning,
                                                message: &Text(&error.message),
                                                phase: DiagnosticPhase::Comparison,
                                                related_ids: &[],
                                                spans: &[],
                                                units: &[reference],
                                            })
                                            .map_err(sink_error)
                                    };
                                    if compact
                                        && let Some((index, node)) = source_index.as_ref().zip(node)
                                    {
                                        index.with_unit(node, emit)
                                    } else {
                                        emit(unit)
                                    }
                                },
                            )?
                        };
                        if let Some(tally) = self.tally {
                            let path: Vec<&str> = unit.path.iter().map(|part| part.0).collect();
                            tally.add(*unit.universe, &path, disposition)?;
                        }
                        // The row of the decision, where the run writes its dispositions.
                        let Some(stream) = rows.as_mut() else {
                            return Ok(());
                        };
                        let byte_passthrough = disposition == "passthrough";
                        let mapped = disposition == "mapped";
                        let native_pair = output_index.as_ref().zip(target);
                        if compact {
                            use regen_core::unit_identity::OccurrenceRef;
                            let target =
                                if byte_passthrough || (mapped && (exact_output || aligned)) {
                                    Some(crate::records::reference(unit))
                                } else if mapped {
                                    rooted.set(rooted.get() || native_pair.is_none());
                                    // The typed value at the same address of the output, or its root value where no pair is known.
                                    Some(OccurrenceRef {
                                        owner: 0,
                                        universe: Universe::TypedValues,
                                        occurrence: native_pair
                                            .map_or(2, |(index, target)| index.occurrence(target)),
                                    })
                                } else {
                                    None
                                };
                            let stated_policy = dropped
                                .map(|policy| {
                                    BindingStorage::new(policy, "1.0.0", stated_digest.as_str())
                                })
                                .transpose()?;
                            let policy = stated_policy.as_ref().or(if disposition == "excluded" {
                                loss.as_ref()
                            } else {
                                None
                            });
                            return stream.row(&(
                                crate::records::reference(unit),
                                disposition,
                                target.as_slice(),
                                policy,
                                reason_index,
                            ));
                        }
                        stream.write(b"{\"unit\":")?;
                        stream.json(unit)?;
                        stream.write(b",\"disposition\":")?;
                        stream.json(&disposition)?;
                        stream.write(b",\"outputs\":[")?;
                        if byte_passthrough || (mapped && exact_output) {
                            stream.json(&rebind_unit(
                                unit,
                                &declaration.id,
                                output_digest,
                                &output_identity,
                            ))?;
                        } else if mapped {
                            if let Some((index, target)) = native_pair {
                                index.with_unit(target, |target| stream.json(target))?
                            } else {
                                stream.json(&output_root(
                                    &declaration.id,
                                    output_digest,
                                    &output_identity,
                                    output.len() as u64,
                                ))?;
                            }
                        }
                        stream.write(b"],\"policy\":")?;
                        if let Some(policy) = dropped {
                            stream.json(&BindingStorage::new(
                                policy,
                                "1.0.0",
                                stated_digest.as_str(),
                            )?)?;
                        } else {
                            stream.json(&if disposition == "excluded" {
                                loss.as_ref()
                            } else {
                                None
                            })?;
                        }
                        stream.write(b",\"reason\":")?;
                        stream.json(&reason)?;
                        stream.write(b"}")
                    };
                    if documents {
                        let mut inventory = Inventory::new(
                            input.id.0,
                            &source,
                            limits,
                            context.cancellation,
                            &mut emit,
                        )?;
                        inventory.root(source_profile.id())?;
                    } else if let Some(model) = &source_model {
                        if compact {
                            model.visit_rows(
                                source_profile,
                                &source,
                                grouped,
                                input.id.0,
                                limits,
                                context.cancellation,
                                &mut emit,
                            )?;
                        } else {
                            model.visit_as(
                                source_profile,
                                &source,
                                grouped,
                                input.id.0,
                                limits,
                                context.cancellation,
                                &mut emit,
                            )?
                        }
                    } else {
                        crate::source_units_in(
                            source_profile,
                            &source,
                            &bound,
                            input.id.0,
                            limits,
                            context.cancellation,
                            &mut emit,
                        )?
                    }
                    if let Some(mut stream) = rows {
                        stream.write(b"]")?;
                        stream.finish()?;
                    }
                    if let Some(mut table) = table {
                        table.write(b"]")?;
                        table.finish()?;
                    }
                }
                let mut reached: std::collections::BTreeMap<usize, usize> =
                    std::collections::BTreeMap::new();
                for (source, moved) in &decisions.moved_nodes {
                    if let Some(target) = moved.target {
                        reached.entry(target).or_insert(*source);
                    }
                }
                if let Some(report) = declarations.iter().find(|d| d.role == "provenance") {
                    // Provenance needs membership only, not a copy of each full endpoint pointer.
                    let returned: std::collections::BTreeSet<_> =
                        moves.values().flatten().map(|(to, _)| to.key()).collect();
                    let was_moved = |pointer: &str| {
                        let mut at = pointer;
                        loop {
                            if returned.contains(&crate::Destination::flat_key(at)) {
                                return true;
                            }
                            let Some((parent, _)) = at.rsplit_once('/') else {
                                return false;
                            };
                            at = parent;
                        }
                    };
                    let mut stream = Report::begin(
                        report,
                        sink,
                        limits.report_bytes,
                        context.cancellation,
                        self.audit,
                    )?;
                    if output_table.is_none() {
                        stream.overflow = self.per_unit_overflow;
                    }
                    let mut table = output_table
                        .map(|table| {
                            Report::begin(
                                table,
                                sink,
                                limits.report_bytes,
                                context.cancellation,
                                self.audit,
                            )
                        })
                        .transpose()?;
                    let compact_edges = table.is_some();
                    let invocation_digest =
                        regen_core::sha256(&bounded_json(invocation, limits.control_bytes)?);
                    let serialize = *invocation.operation.operation == Operation::Serialize;
                    let input_span = Span {
                        artifact_id: input.id,
                        sha256: input.sha256,
                        start: 0,
                        end: input.bytes,
                    };
                    let output_id = Id(&declaration.id);
                    let output_context_span = Span {
                        artifact_id: &output_id,
                        sha256: &Digest(metadata.digest()),
                        start: 0,
                        end: output.len() as u64,
                    };
                    // The whole input as a contributor; a JSON source is also addressed by the pointer of its root.
                    let whole_input =
                        At::Whole(input.bytes, (source_profile == Profile::Json).then_some(""));
                    let whole_output = At::Whole(output.len() as u64, None);
                    // In a grouped record an edge states a container: the root, its members and their
                    // members (each item, each link type, each document). A typed value below one is
                    // covered by that edge and counted; its own disposition record names its output.
                    let below = if aligned {
                        deep.iter().filter(|value| **value).count() as u64
                    } else if grouped {
                        output_index.as_ref().map_or(0, |index| {
                            (0..index.len())
                                .filter(|node| index.depth(*node) > 2)
                                .count() as u64
                        })
                    } else {
                        0
                    };
                    let covers = |count: u64| {
                        format!(
                            "{count} typed values lie below the containers stated by the edges of this record; each is covered by its container's edge and has a disposition record of its own."
                        )
                    };
                    if let Some(table) = table.as_mut() {
                        table.write(b"[")?;
                        table.row(&crate::records::UNITS_FORMAT)?;
                        metadata.with_view(|output| table.row(output))?;
                        table.row(&UNIVERSE_VERSION)?;
                        // Every reason an edge can state is known before the first edge: the dictionary precedes the rows.
                        let covered = covers(below);
                        let mut reasons = vec![CONTRIBUTORS, UNRESOLVED_ORIGIN];
                        if below > 0 {
                            reasons.push(&covered);
                        }
                        stream.write(b"[")?;
                        stream.row(&crate::records::PROVENANCE_FORMAT)?;
                        stream.row(&UNIVERSE_VERSION)?;
                        stream.row(&invocation_digest)?;
                        stream.row(&[input])?;
                        metadata.with_view(|output| stream.row(&[output]))?;
                        stream.row(&[invocation.operation])?;
                        stream.row(&reasons)?;
                    } else {
                        stream
                            .write(b"{\"format\":\"regen.provenance/1\",\"invocation_sha256\":")?;
                        stream.json(&invocation_digest)?;
                        stream.write(b",\"edges\":[")?;
                    }
                    let relation = if serialize {
                        ProvenanceEdgeRelation::Normalization
                    } else {
                        ProvenanceEdgeRelation::Derived
                    };
                    // One edge in the form of the record; `reason` is its index in a compact record and its text.
                    let emit = |stream: &mut Report<'_, '_>,
                                location: &At<'_>,
                                contributor: &At<'_>,
                                reason: (usize, &str)|
                     -> Result<()> {
                        if compact_edges {
                            return stream.row(&(location, [contributor], relation, 0, reason.0));
                        }
                        with_location(location, &output_context_span, &output_id, |location| {
                            with_location(contributor, &input_span, input.id, |contributor| {
                                let sources = [contributor];
                                stream.row(&ProvenanceEdge {
                                    output: location,
                                    sources: &sources,
                                    relation,
                                    operation: invocation.operation,
                                    reason: &Text(reason.1),
                                })
                            })
                        })
                    };
                    if documents {
                        Inventory::new(&declaration.id, &output, limits, context.cancellation, |unit| {
                            // A compact record names the output document by its row of the output's unit table.
                            if let Some(table) = table.as_mut() {
                                table.row(&crate::records::unit_row(unit))?;
                            }
                            emit(&mut stream, &At::Unit(unit), &whole_input, (0,
                                "The output document derives from the input document. Individual tables, rows and values are not traced."
                            ))
                        })?.root(self.profile.id())?;
                    } else if serialize {
                        let mut covered = 0u64;
                        let mut root_held = false;
                        let mut pointer = String::new();
                        let mut output_unit = |unit: &UnitRef<'_>| -> Result<()> {
                            if let Some(table) = table.as_mut() {
                                table.row(&crate::records::unit_row(unit))?;
                            }
                            root_held |= *unit.universe == Universe::TypedValues
                                && unit.occurrence.0 == 2
                                && unit.path.is_empty()
                                && unit.span.is_some_and(|span| {
                                    span.start == 0 && span.end == output.len() as u64
                                });
                            let native_output = output_index.as_ref().and_then(|index| {
                                let node = if compact_edges {
                                    index.row(unit)
                                } else {
                                    index.unit(unit)
                                };
                                node.map(|node| (index, node))
                            });
                            if aligned && *unit.universe == Universe::TypedValues {
                                if *usize::try_from(unit.occurrence.0)
                                    .ok()
                                    .and_then(|at| deep.get(at))
                                    .ok_or_else(|| {
                                        Error::invalid(
                                            "format_report",
                                            "output population differs from the JSON writer",
                                        )
                                    })?
                                {
                                    covered += 1;
                                    return Ok(());
                                }
                                return stream.row(&(
                                    At::Unit(unit),
                                    [crate::records::reference(unit)],
                                    relation,
                                    0,
                                    0,
                                ));
                            }
                            if grouped
                                && native_output.is_some_and(|(index, node)| index.depth(node) > 2)
                            {
                                covered += 1;
                                return Ok(());
                            }
                            // A value the conversion moved here comes from the address its statement names, and from
                            // nothing else; any other value from the source unit at its own address.
                            let native_source = source_index.as_ref().zip(native_output).and_then(
                                |(a, (b, node))| {
                                    if let Some(source) = reached.get(&node) {
                                        return Some((a, *source));
                                    }
                                    if !returned.is_empty() {
                                        b.pointer_into(node, &mut pointer);
                                        if was_moved(&pointer) {
                                            return None;
                                        }
                                    }
                                    b.corresponding(node, a).map(|source| (a, source))
                                },
                            );
                            // A unit that owns an interval, or has an actual source, is a known location: its own
                            // interval, or the whole output where it owns none. Any other origin is unresolved.
                            let location = if unit.span.is_some() || native_source.is_some() {
                                At::Unit(unit)
                            } else {
                                At::Unknown(1, UNRESOLVED_ORIGIN)
                            };
                            if compact_edges
                                && self.complete_rows
                                && matches!(location, At::Unknown(..))
                            {
                                return emit(
                                    &mut stream,
                                    &At::Unit(unit),
                                    &At::Unknown(1, UNRESOLVED_ORIGIN),
                                    (1, UNRESOLVED_ORIGIN),
                                );
                            }
                            match native_source {
                                Some((index, node)) if compact_edges => stream.row(&(
                                    &location,
                                    [regen_core::unit_identity::OccurrenceRef {
                                        owner: 0,
                                        universe: Universe::TypedValues,
                                        occurrence: index.occurrence(node),
                                    }],
                                    relation,
                                    0,
                                    0,
                                )),
                                Some((index, node)) => index.with_unit(node, |source| {
                                    emit(
                                        &mut stream,
                                        &location,
                                        &At::Unit(source),
                                        (0, CONTRIBUTORS),
                                    )
                                }),
                                None => {
                                    emit(&mut stream, &location, &whole_input, (0, CONTRIBUTORS))
                                }
                            }
                        };
                        if let Some(model) = output_model_view {
                            if compact_edges {
                                model.visit_rows(
                                    self.profile,
                                    &output,
                                    grouped,
                                    &declaration.id,
                                    limits,
                                    context.cancellation,
                                    &mut output_unit,
                                )?;
                            } else {
                                model.visit_as(
                                    self.profile,
                                    &output,
                                    grouped,
                                    &declaration.id,
                                    limits,
                                    context.cancellation,
                                    &mut output_unit,
                                )?
                            }
                        } else {
                            crate::source_units_in(
                                self.profile,
                                &output,
                                &bound,
                                &declaration.id,
                                limits,
                                context.cancellation,
                                &mut output_unit,
                            )?
                        }
                        if addressless && rooted.get() && !root_held {
                            return Err(unsupported(
                                "compact_records",
                                "this output holds no root value for the carried values of its compact records to name; its records are written per unit",
                                0,
                            ));
                        }
                        if compact_edges && covered != below {
                            return Err(Error::invalid(
                                "format_report",
                                "the containers of the output cover other typed values than its address index states",
                            ));
                        }
                        if covered > 0 {
                            emit(
                                &mut stream,
                                &whole_output,
                                &whole_input,
                                (2, &covers(covered)),
                            )?;
                        }
                    } else {
                        emit(&mut stream, &whole_output, &whole_input, (0, CONTRIBUTORS))?;
                        emit(
                            &mut stream,
                            &At::Unknown(1, HTML_ORIGIN),
                            &whole_input,
                            (0, CONTRIBUTORS),
                        )?;
                    }
                    stream.write(if compact_edges { &b"]"[..] } else { &b"]}"[..] })?;
                    stream.finish()?;
                    if let Some(mut table) = table {
                        table.write(b"]")?;
                        table.finish()?;
                    }
                }
                check_cancel(context.cancellation)
            }
            _ => Err(unsupported(
                "format_operation",
                "selected operation is not implemented by this format provider",
                0,
            )),
        }
    }
    fn parse_config(&self, root: &Node<'_>, profile: &Binding<'_>) -> Result<()> {
        root.closed(&[
            "format",
            "profile",
            "mode",
            "frontmatter",
            "unicode",
            "lossless_source",
        ])?;
        root.field("format")?.constant("regen.parse-config/1")?;
        root.field("mode")?.constant("strict")?;
        root.field("unicode")?.constant("scalar_exact")?;
        root.field("lossless_source")?.constant("not_requested")?;
        root.field("frontmatter")?.constant(match self.profile {
            Profile::YamlFrontmatter => "yaml-frontmatter",
            Profile::TomlFrontmatter => "toml-frontmatter",
            _ => "none",
        })?;
        binding_equal(root.field("profile")?, profile)
    }
}
impl OperationProvider for FormatProvider<'_> {
    fn descriptor(&self) -> &AdapterDescriptor<'_> {
        self.descriptor
    }
    fn invoke(&self, context: &InvocationContext<'_>, sink: &mut dyn OutputSink) -> Disposition {
        let mut error_source = None;
        match self.execute(context, sink, &mut error_source) {
            Ok(()) => Disposition::Completed,
            Err(error) => {
                if let (Some(slot), Some(charge)) = (self.refusal, error.refusal.as_deref()) {
                    let _ = slot.set(*charge);
                }
                let span = diagnostic_span(context, error_source, self.profile, &error);
                let spans = span.as_ref().map(|span| [span]);
                let diagnostic = Diagnostic {
                    code: &Id(error.code),
                    severity: DiagnosticSeverity::Error,
                    message: &Text(&error.message),
                    phase: error.phase,
                    related_ids: &[],
                    spans: spans.as_ref().map_or(&[], |spans| &spans[..]),
                    units: &[],
                };
                let _ = sink.diagnostic(&diagnostic);
                error.disposition
            }
        }
    }
}

const CONTRIBUTORS: &str = "Actual typed contributors are resolved at native semantic addresses. Other syntax/rendering contributions remain whole-document or artifact-scoped and are not asserted as checked preservation.";
const UNRESOLVED_ORIGIN: &str =
    "Unresolved implied output origin is artifact-scoped; no unit-owned interval is invented.";
const HTML_ORIGIN: &str = "CommonMark emits an HTML artifact. Its independently selected HTML extractor, including implied units, owns the output grammar; this artifact-scoped contributor is not invented HTML syntax coverage.";
/// A location of a provenance edge, before it is written in the form of its record.
enum At<'u> {
    /// A unit: its own interval, or its whole artifact where it owns none.
    Unit(&'u UnitRef<'u>),
    /// A whole artifact of that many bytes, with the JSON pointer of its root where it is addressed by one.
    Whole(u64, Option<&'static str>),
    /// An origin nobody resolved: the index of its reason in a compact record, and the reason.
    Unknown(usize, &'static str),
}
impl Serialize for At<'_> {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        match self {
            Self::Unit(unit) => crate::records::reference(unit).serialize(serializer),
            Self::Whole(end, pointer) => (0u8, 0u64, end, pointer).serialize(serializer),
            Self::Unknown(reason, _) => (0u8, reason).serialize(serializer),
        }
    }
}
/// `at` as the location of the per-unit form, in the artifact whose whole span and id are given.
fn with_location<T>(
    at: &At<'_>,
    whole: &Span<'_>,
    artifact: &Id<'_>,
    visit: impl FnOnce(&Location<'_>) -> T,
) -> T {
    match at {
        At::Unit(unit) => {
            let selector = Selector {
                span: unit.span.unwrap_or(whole),
                json_pointer: None,
            };
            let known = KnownLocation {
                kind: KnownLocationKind,
                selector: &selector,
                unit: Some(*unit),
            };
            visit(&Location::V0(&known))
        }
        At::Whole(_, pointer) => {
            let selector = Selector {
                span: whole,
                json_pointer: *pointer,
            };
            let known = KnownLocation {
                kind: KnownLocationKind,
                selector: &selector,
                unit: None,
            };
            visit(&Location::V0(&known))
        }
        At::Unknown(_, reason) => {
            let unknown = UnknownLocation {
                kind: UnknownLocationKind,
                artifact_id: artifact,
                reason: &Text(reason),
            };
            visit(&Location::V1(&unknown))
        }
    }
}
fn universe_index(name: &str) -> Result<usize> {
    match name {
        "source_bytes" => Ok(0),
        "lexical_trivia" => Ok(1),
        "syntax" => Ok(2),
        "typed_values" => Ok(3),
        "domain_obligations" => Ok(4),
        "program_branches" => Ok(5),
        _ => Err(Error::invalid("universe", "unknown unit universe")),
    }
}
fn binding_equal(node: &Node<'_>, expected: &Binding<'_>) -> Result<()> {
    node.closed(&["id", "version", "sha256"])?;
    if node.field("id")?.string()? != expected.id.0
        || node.field("version")?.string()? != expected.version.0
        || node.field("sha256")?.string()? != expected.sha256.0
    {
        return Err(Error::invalid(
            "profile_binding",
            "config profile differs from exact prebound profile",
        )
        .at(node.span.start));
    }
    Ok(())
}
fn bound_document<T>(
    context: &InvocationContext<'_>,
    node: &Node<'_>,
    schema_id: &str,
    supported_schema: &[u8],
    inspect: impl FnOnce(&Node<'_>) -> Result<T>,
) -> Result<(BindingStorage, T)> {
    node.closed(&["artifact", "schema"])?;
    let artifact = node.field("artifact")?;
    let id = artifact.field("id")?.string()?;
    let expected = context
        .invocation
        .resources
        .resources
        .iter()
        .map(|r| r.artifact)
        .find(|a| a.id.0 == id)
        .ok_or_else(|| Error::missing("bound serialization policy is not a declared resource"))?;
    let expected_json = bounded_json(expected, context.invocation.limits.control_bytes)?;
    let expected_document = Document::parse(&expected_json, context.invocation.limits)?;
    if !metadata_equal(
        artifact,
        expected_document.root(),
        context.invocation.evaluation.equivalence,
        context.cancellation,
    )? {
        return Err(Error::invalid(
            "policy_binding",
            "policy resource metadata differs from config",
        ));
    }
    let schema = node.field("schema")?;
    schema.closed(&["id", "version", "sha256"])?;
    let schema_digest = schema.field("sha256")?.string()?;
    if schema.field("id")?.string()? != schema_id
        || schema.field("version")?.string()? != "1.0.0"
        || schema_digest != regen_core::sha256(supported_schema)
    {
        return Err(unsupported(
            "policy_schema",
            "serialization policy schema is not the exact supported closed schema",
            schema.span.start,
        ));
    }
    let schema_resource = context
        .invocation
        .resources
        .resources
        .iter()
        .find(|r| r.kind == ResourceKind::Schema && r.artifact.sha256.0 == schema_digest)
        .ok_or_else(|| {
            Error::missing("bound serialization policy schema bytes not supplied offline")
        })?;
    let bytes = read(context, expected, context.invocation.limits.control_bytes)?;
    let schema_bytes = read(
        context,
        schema_resource.artifact,
        context.invocation.limits.control_bytes,
    )?;
    let policy_document =
        Document::parse_with_cancel(&bytes, context.invocation.limits, context.cancellation)?;
    if schema_bytes != supported_schema {
        return Err(Error::invalid(
            "policy_schema_bytes",
            "supplied policy schema differs from pinned supported bytes",
        ));
    }
    let parsed = inspect(policy_document.root())?;
    Ok((
        BindingStorage::new(expected.id.0, expected.profile.version.0, expected.sha256.0)?,
        parsed,
    ))
}
fn read(
    context: &InvocationContext<'_>,
    artifact: &ArtifactRef<'_>,
    maximum: u64,
) -> Result<Vec<u8>> {
    regen_core::validate_artifact(artifact)?;
    if artifact.bytes > maximum || artifact.bytes > context.invocation.limits.memory_bytes / 4 {
        let memory = context.invocation.limits.memory_bytes / 4;
        return Err(exceeded(
            if memory < maximum {
                "memory_bytes"
            } else {
                "input_resource_bytes"
            },
            "format captured input storage",
            artifact.bytes,
            maximum.min(memory),
            Quantity::Bytes,
        ));
    }
    let length = usize::try_from(artifact.bytes)
        .map_err(|_| Error::limit("format platform input length"))?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(length)
        .map_err(|_| Error::limit("format input allocation"))?;
    bytes.resize(length, 0);
    let mut offset = 0;
    while offset < length {
        check_cancel(context.cancellation)?;
        let end = (offset + 65536).min(length);
        let count = context
            .reader
            .read_at(artifact, offset as u64, &mut bytes[offset..end])
            .map_err(|e| Error::invalid("format_reader", format!("{e:?}")))?;
        if count == 0 || count > end - offset {
            return Err(Error::invalid(
                "format_reader",
                "captured input ended early or exceeded request",
            ));
        }
        offset += count;
    }
    if regen_core::sha256(&bytes) != artifact.sha256.0 {
        return Err(Error::invalid(
            "digest_mismatch",
            "captured format input digest changed",
        ));
    }
    Ok(bytes)
}
struct Declaration {
    id: String,
    role: String,
    media_type: String,
    profile: BindingStorage,
    kind: OutputDeclarationKind,
    maximum_bytes: u64,
}
impl Declaration {
    fn with_view<T>(&self, f: impl FnOnce(&OutputDeclaration<'_>) -> T) -> T {
        self.profile.with_view(|profile| {
            f(&OutputDeclaration {
                id: &Id(&self.id),
                role: &Id(&self.role),
                media_type: &self.media_type,
                profile,
                kind: self.kind,
                maximum_bytes: self.maximum_bytes,
            })
        })
    }
}
fn declarations(context: &InvocationContext<'_>) -> Result<Vec<Declaration>> {
    let mut declarations = Vec::new();
    for resource in context.invocation.resources.resources {
        if resource.kind != ResourceKind::Data || resource.artifact.role.0 != "output-declaration" {
            continue;
        }
        if declarations.len() as u64 >= context.invocation.limits.outputs {
            return Err(exceeded(
                "outputs",
                "format output declarations",
                declarations.len() as u64 + 1,
                context.invocation.limits.outputs,
                Quantity::Records,
            ));
        }
        let bytes = read(
            context,
            resource.artifact,
            context.invocation.limits.control_bytes,
        )?;
        let document =
            Document::parse_with_cancel(&bytes, context.invocation.limits, context.cancellation)?;
        let root = document.root();
        root.closed(&[
            "id",
            "role",
            "media_type",
            "profile",
            "kind",
            "maximum_bytes",
        ])?;
        let profile = root.field("profile")?;
        profile.closed(&["id", "version", "sha256"])?;
        let kind = match root.field("kind")?.string()? {
            "primary_required" => OutputDeclarationKind::PrimaryRequired,
            "primary_optional" => OutputDeclarationKind::PrimaryOptional,
            "inverse_support" => OutputDeclarationKind::InverseSupport,
            "report" => OutputDeclarationKind::Report,
            _ => return Err(Error::invalid("output_kind", "unknown output kind")),
        };
        let id = root.field("id")?.string()?;
        let role = root.field("role")?.string()?;
        if !regen_core::valid_id(id)
            || !regen_core::valid_id(role)
            || declarations.iter().any(|d: &Declaration| d.id == id)
        {
            return Err(Error::invalid(
                "output_id",
                "invalid or duplicate output identity",
            ));
        }
        declarations.push(Declaration {
            id: id.into(),
            role: role.into(),
            media_type: root.field("media_type")?.string()?.into(),
            profile: BindingStorage::new(
                profile.field("id")?.string()?,
                profile.field("version")?.string()?,
                profile.field("sha256")?.string()?,
            )?,
            kind,
            maximum_bytes: root
                .field("maximum_bytes")?
                .integer(context.invocation.limits.output_bytes)?,
        });
    }
    Ok(declarations)
}
fn sink_error(error: regen_core::SinkError) -> Error {
    match error {
        regen_core::SinkError::Cancelled => {
            Error::new(Disposition::Cancelled, "cancelled", "format sink cancelled")
        }
        regen_core::SinkError::LimitExceeded => Error::limit("format output sink"),
        _ => Error::new(
            Disposition::ProviderError,
            "format_sink",
            format!("{error:?}"),
        ),
    }
}

/// The sink of one invocation, shared by the reports written side by side.
type SharedSink<'a, 's> = &'a std::cell::RefCell<&'s mut dyn OutputSink>;
struct Report<'a, 's> {
    sink: SharedSink<'a, 's>,
    handle: StreamHandle,
    maximum: u64,
    written: u64,
    overflow: Option<&'a AtomicBool>,
    audit: Option<&'a [AtomicU64; 2]>,
    cancel: &'a dyn regen_core::Cancellation,
    /// Whether a row was written: the separator of the next one.
    rows: bool,
    /// Pending serialized bytes, flushed in bounded chunks or after the final row.
    scratch: Vec<u8>,
}
impl<'a, 's> Report<'a, 's> {
    /// Begin a report stream. With `audit`, the stream is one record collector of the run, counted where it
    /// begins, and each value it writes is one row.
    fn begin(
        declaration: &Declaration,
        sink: SharedSink<'a, 's>,
        maximum: u64,
        cancel: &'a dyn regen_core::Cancellation,
        audit: Option<&'a [AtomicU64; 2]>,
    ) -> Result<Self> {
        if let Some([collectors, _]) = audit {
            collectors.fetch_add(1, Ordering::Relaxed);
        }
        // A comparison's result is the operation's product; every other report stream is a record of the run.
        if declaration.role != "comparison" {
            collector();
        }
        let handle = declaration
            .with_view(|d| sink.borrow_mut().begin(d))
            .map_err(sink_error)?;
        Ok(Self {
            sink,
            handle,
            maximum: maximum.min(declaration.maximum_bytes),
            written: 0,
            overflow: None,
            audit,
            cancel,
            rows: false,
            scratch: Vec::new(),
        })
    }
    /// One row of an array report, after the separator its place needs.
    fn row(&mut self, value: &impl Serialize) -> Result<()> {
        if self.rows {
            self.write(b",")?;
        }
        self.rows = true;
        self.json(value)
    }
    fn byte_limit(&self, observed: u64) -> Error {
        if let Some(overflow) = self.overflow {
            overflow.store(true, Ordering::Relaxed);
        }
        exceeded(
            "report_bytes",
            "format report bytes",
            observed,
            self.maximum,
            Quantity::Bytes,
        )
    }
    fn write(&mut self, bytes: &[u8]) -> Result<()> {
        check_cancel(self.cancel)?;
        self.written = self
            .written
            .checked_add(bytes.len() as u64)
            .filter(|n| *n <= self.maximum)
            .ok_or_else(|| self.byte_limit(self.written.saturating_add(bytes.len() as u64)))?;
        self.scratch.extend_from_slice(bytes);
        self.drain(false)
    }
    fn drain(&mut self, finish: bool) -> Result<()> {
        if !self.scratch.is_empty() && (finish || self.scratch.len() >= 32 * 1024) {
            self.sink
                .borrow_mut()
                .write(self.handle, &self.scratch)
                .map_err(sink_error)?;
            self.scratch.clear();
        }
        Ok(())
    }
    /// Charge each value before appending it and hand the sink a chunk at a time.
    fn json(&mut self, value: &impl Serialize) -> Result<()> {
        struct Capped<'a> {
            bytes: &'a mut Vec<u8>,
            maximum: u64,
            exceeded: Option<u64>,
        }
        impl std::io::Write for Capped<'_> {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                let observed = (self.bytes.len() as u64).saturating_add(bytes.len() as u64);
                if observed > self.maximum {
                    self.exceeded = Some(observed);
                    return Err(std::io::Error::other("format report write failed"));
                }
                self.bytes.extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        if let Some([_, rows]) = self.audit {
            rows.fetch_add(1, Ordering::Relaxed);
        }
        check_cancel(self.cancel)?;
        let before = self.scratch.len();
        let mut writer = Capped {
            bytes: &mut self.scratch,
            maximum: self.maximum - self.written + before as u64,
            exceeded: None,
        };
        let result = serde_json::to_writer(&mut writer, value);
        if let Some(observed) = writer.exceeded {
            return Err(self.byte_limit((self.written - before as u64).saturating_add(observed)));
        }
        match result {
            Ok(()) => {
                self.written += (self.scratch.len() - before) as u64;
                self.drain(false)
            }
            Err(error) => Err(Error::new(
                Disposition::ProviderError,
                "format_report_json",
                error.to_string(),
            )),
        }
    }
    fn finish(mut self) -> Result<()> {
        check_cancel(self.cancel)?;
        self.drain(true)?;
        check_cancel(self.cancel)?;
        self.sink.borrow_mut().end(self.handle).map_err(sink_error)
    }
}
fn bounded_json(value: &impl Serialize, maximum: u64) -> Result<Vec<u8>> {
    let mut out = regen_core::BoundedBytes::new(maximum);
    serde_json::to_writer(&mut out, value)
        .map_err(|_serialization| out.write_error("control_bytes", "format control bytes"))?;
    Ok(out.into_bytes())
}

fn metadata_equal(
    left: &Node<'_>,
    right: &Node<'_>,
    bound: &EquivalencePolicy<'_>,
    cancel: &dyn regen_core::Cancellation,
) -> Result<bool> {
    let policy = EquivalencePolicy {
        id: bound.id,
        object_order: EquivalencePolicyObjectOrder::Insignificant,
        number: EquivalencePolicyNumber::ExactValue,
        negative_zero: EquivalencePolicyNegativeZero::Distinct,
        nan: EquivalencePolicyNan::Unsupported,
        unicode: EquivalencePolicyUnicode,
        absence: EquivalencePolicyAbsence,
        record_order: EquivalencePolicyRecordOrder,
        multiplicity: EquivalencePolicyMultiplicity,
        trivia: EquivalencePolicyTrivia::Ignored,
        datetime: EquivalencePolicyDatetime::TypedComponents,
        allowed_losses: &[],
    };
    crate::json_support::nodes(left, right, &policy, cancel)
}

/// Compose a descriptor using actual caller-observed package and dependency identities.
/// Register the resulting FormatProvider through the host's ordinary registry,
/// which checks this digest against its byte-observed package identity.
pub fn with_descriptor<T>(
    profile: Profile,
    package_sha256: &str,
    config_schema: &Binding<'_>,
    result_schema: &Binding<'_>,
    dependencies: &[&Dependency<'_>],
    notices: &[&ByteBinding<'_>],
    use_descriptor: impl FnOnce(&AdapterDescriptor<'_>) -> T,
) -> Result<T> {
    with_descriptor_limits(
        profile,
        package_sha256,
        config_schema,
        result_schema,
        dependencies,
        notices,
        &Limits::bounded(),
        use_descriptor,
    )
}
/// [`with_descriptor`] for a provider that declares other limits than the bounded ones: the limits of a named
/// capacity the caller selected. A plan is evaluated under the lesser of its own limits and the provider's.
#[expect(
    clippy::too_many_arguments,
    reason = "J-INTERFACE: independent source, target and execution controls on the existing conversion interface"
)]
pub fn with_descriptor_limits<T>(
    profile: Profile,
    package_sha256: &str,
    config_schema: &Binding<'_>,
    result_schema: &Binding<'_>,
    dependencies: &[&Dependency<'_>],
    notices: &[&ByteBinding<'_>],
    limits: &Limits,
    use_descriptor: impl FnOnce(&AdapterDescriptor<'_>) -> T,
) -> Result<T> {
    limits.validate()?;
    if !regen_core::valid_digest(package_sha256) {
        return Err(Error::invalid(
            "package_identity",
            "observed package digest required",
        ));
    }
    if !profile.available() {
        return Err(unsupported(
            "format_feature",
            "descriptor format is not installed",
            0,
        ));
    }
    let name = format!(
        "regen-formats-{}",
        match profile {
            Profile::YamlFrontmatter => "yaml-frontmatter",
            Profile::TomlFrontmatter => "toml-frontmatter",
            _ => profile.id(),
        }
    );
    let profiles_digest = profile.contract_digest();
    let profile_binding = Binding {
        id: &Id(profile.id()),
        version: &Version("1.0.0"),
        sha256: &Digest(profiles_digest),
    };
    let media = MediaProfile {
        media_type: media_type(profile),
        profile: &profile_binding,
    };
    let report_media = MediaProfile {
        media_type: "application/json",
        profile: result_schema,
    };
    let input = [&media];
    // The profiles a serialization into this one also reads: the checked conversions that write it.
    let mut sources: Vec<Profile> = Vec::new();
    for &(_, source, target) in crate::data_conversions() {
        if target == profile
            && source.available()
            && !(source.id() == profile.id() && media_type(source) == media_type(profile))
            && !sources
                .iter()
                .any(|s| s.id() == source.id() && media_type(*s) == media_type(source))
        {
            sources.push(source);
        }
    }
    for (_, source, target) in crate::REQUIREMENTS_CONVERSIONS {
        if *target == profile
            && *source != profile
            && source.available()
            && profile.available()
            && !sources.contains(source)
            && (crate::has_document_view(*source) || crate::has_document_view(profile))
        {
            sources.push(*source);
        }
    }
    let source_ids: Vec<Id<'_>> = sources.iter().map(|source| Id(source.id())).collect();
    let source_hashes: Vec<_> = sources
        .iter()
        .map(|p| Digest(p.contract_digest()))
        .collect();
    let source_bindings: Vec<Binding<'_>> = source_ids
        .iter()
        .zip(&source_hashes)
        .map(|(id, sha256)| Binding {
            id,
            version: profile_binding.version,
            sha256,
        })
        .collect();
    let source_media: Vec<MediaProfile<'_>> = sources
        .iter()
        .zip(&source_bindings)
        .map(|(source, binding)| MediaProfile {
            media_type: media_type(*source),
            profile: binding,
        })
        .collect();
    let mut serialization_inputs: Vec<&MediaProfile<'_>> = vec![&media];
    serialization_inputs.extend(source_media.iter());
    let output = [&media, &report_media];
    let reports = [&report_media];
    let common_digest = regen_core::sha256(regen_core::COMMON_SCHEMA_BYTES);
    let common_binding = Binding {
        id: &Id("urn:regen:contract:common:1"),
        version: &Version("1.0.0"),
        sha256: &Digest(&common_digest),
    };
    let common_media = MediaProfile {
        media_type: "application/json",
        profile: &common_binding,
    };
    let mut comparison_inputs = serialization_inputs.clone();
    comparison_inputs.extend([&report_media, &common_media]);
    let operation = |op, outputs| OperationDescriptor {
        operation: op,
        inputs: &input,
        outputs,
        config_schema,
        result_schema,
        determinism: OperationDescriptorDeterminism::PureDeterministic,
        inverse_relations: &[],
        limits,
        required_capabilities: &[],
        streaming: &Bool(false),
    };
    let parse = operation(&Operation::Parse, &reports[..]);
    let index = operation(&Operation::Index, &reports[..]);
    let compare = OperationDescriptor {
        inputs: &comparison_inputs[..],
        ..operation(&Operation::Compare, &reports[..])
    };
    let serialize = OperationDescriptor {
        inputs: &serialization_inputs[..],
        ..operation(&Operation::Serialize, &output[..])
    };
    let html_binding = Binding {
        id: &Id("html-pinned-tree-construction"),
        version: profile_binding.version,
        sha256: profile_binding.sha256,
    };
    let html = MediaProfile {
        media_type: "text/html",
        profile: &html_binding,
    };
    let render_output = [&html, &report_media];
    let render = operation(&Operation::Render, &render_output[..]);
    let operations = [&parse, &serialize, &index, &compare, &render];
    let count = if matches!(
        profile,
        Profile::CommonMark | Profile::YamlFrontmatter | Profile::TomlFrontmatter
    ) {
        5
    } else {
        4
    };
    let descriptor = AdapterDescriptor {
        format: AdapterDescriptorFormat,
        id: &Id(&name),
        version: &Version(env!("CARGO_PKG_VERSION")),
        package_sha256: &Digest(package_sha256),
        contract_major: AdapterDescriptorContractMajor::new(
            regen_core::CommonContract::for_limits(limits),
        ),
        minor_min: AdapterDescriptorMinorMin,
        minor_max: AdapterDescriptorMinorMax,
        operations: &operations[..count],
        license_expression: "Apache-2.0",
        notices,
        dependencies,
        targets: &[&Id("compiled-pure")],
    };
    Ok(use_descriptor(&descriptor))
}

/// The media type of an artifact of a profile.
pub fn media_type(profile: Profile) -> &'static str {
    match profile {
        Profile::CritxInventory
        | Profile::CritxPacket
        | Profile::CritxBinder
        | Profile::CritxPlan
        | Profile::CritxAddBundle
        | Profile::CritxRecord
        | Profile::CertPolicy
        | Profile::CertTestDiscovery
        | Profile::CertAssuranceCase
        | Profile::CertExamination
        | Profile::Json
        | Profile::NeedsJson
        | Profile::SysmlJson
        | Profile::Pod
        | Profile::Nixos => "application/json",
        Profile::Jsonl => "application/x-ndjson",
        Profile::Csv => "text/csv",
        Profile::Tsv => "text/tab-separated-values",
        Profile::SqlPg | Profile::SqlSqlite => "application/sql",
        Profile::Yaml | Profile::Compose | Profile::K8s | Profile::Ansible | Profile::Salt => {
            "application/yaml"
        }
        Profile::Toml => "application/toml",
        Profile::AsciiDoc => "text/asciidoc",
        Profile::Html => "text/html",
        Profile::Xml => "application/xml",
        Profile::Xhtml => "application/xhtml+xml",
        // Deliberately not an XML type: a site that serves ReqIF as XML lets a browser run the XHTML inside it.
        Profile::Reqif => "application/x-reqif",
        Profile::Rst | Profile::RstNeeds => "text/x-rst",
        Profile::Sysml => "text/x-sysml",
        Profile::Quadlet | Profile::Terraform | Profile::Puppet | Profile::Chef => "text/plain",
        _ => "text/markdown",
    }
}
fn profile_from_id(
    id: &str,
    selected: Profile,
    bytes_hint: Option<&[u8]>,
    mode_hint: Option<&str>,
) -> Result<Profile> {
    let profile = match id {
        "xml10-ns10-utf8" => Profile::Xml,
        "xhtml10-entities-utf8" => Profile::Xhtml,
        "reqif12-xsd20110401-utf8" => Profile::Reqif,
        "rst-docutils023-blocks" => Profile::Rst,
        "rst-sphinx-needs92" => Profile::RstNeeds,
        "needs-json-format1" => Profile::NeedsJson,
        "sysml20-api-20250201-elements" => Profile::SysmlJson,
        "sysml20-textual-requirements" => Profile::Sysml,
        "json-rfc8259-unique-utf8" => Profile::Json,
        "yaml12-core-single-string-keys" => Profile::Yaml,
        "toml11" => Profile::Toml,
        "jsonl-utf8-any-value" => Profile::Jsonl,
        "csv-rfc4180-header-utf8" => Profile::Csv,
        "tsv-header-utf8" => Profile::Tsv,
        "sql-pg-plain-utf8" => Profile::SqlPg,
        "sql-sqlite-dump-utf8" => Profile::SqlSqlite,
        "commonmark0312" => Profile::CommonMark,
        "asciidoc-blocks-utf8" => Profile::AsciiDoc,
        "whatwg-html-body-fragment-utf8-noscript" => Profile::Html,
        "workload-compose-v2" => Profile::Compose,
        "workload-quadlet-v2" => Profile::Quadlet,
        "workload-k8s-v2" => Profile::K8s,
        "workload-pod-v2" => Profile::Pod,
        "workload-nixos-v2" => Profile::Nixos,
        "workload-ansible-v2" => Profile::Ansible,
        "workload-terraform-v2" => Profile::Terraform,
        "workload-puppet-v2" => Profile::Puppet,
        "workload-chef-v2" => Profile::Chef,
        "critx-inventory" => Profile::CritxInventory,
        "critx-packet" => Profile::CritxPacket,
        "critx-binder" => Profile::CritxBinder,
        "critx-plan" => Profile::CritxPlan,
        "critx-add-bundle" => Profile::CritxAddBundle,
        "critx-record" => Profile::CritxRecord,
        "critx-cert-policy" => Profile::CertPolicy,
        "critx-test-discovery" => Profile::CertTestDiscovery,
        "critx-assurance-case" => Profile::CertAssuranceCase,
        "critx-examination" => Profile::CertExamination,
        "workload-salt-v2" => Profile::Salt,
        "commonmark0312-frontmatter" => {
            if mode_hint.is_some_and(|m| m.starts_with("yaml-frontmatter-")) {
                Profile::YamlFrontmatter
            } else if mode_hint.is_some_and(|m| m.starts_with("toml-frontmatter-")) {
                Profile::TomlFrontmatter
            } else if bytes_hint
                .is_some_and(|b| b.starts_with(b"+++") || b.starts_with(b"\xef\xbb\xbf+++"))
            {
                Profile::TomlFrontmatter
            } else if bytes_hint
                .is_some_and(|b| b.starts_with(b"---") || b.starts_with(b"\xef\xbb\xbf---"))
            {
                Profile::YamlFrontmatter
            } else if matches!(
                selected,
                Profile::YamlFrontmatter | Profile::TomlFrontmatter
            ) {
                selected
            } else if mode_hint.is_none() {
                if Profile::YamlFrontmatter.available() {
                    Profile::YamlFrontmatter
                } else {
                    Profile::TomlFrontmatter
                }
            } else {
                return Err(unsupported(
                    "input_profile",
                    "input profile has no selected format decoder",
                    0,
                ));
            }
        }
        _ => {
            return Err(unsupported(
                "input_profile",
                "input profile has no selected format decoder",
                0,
            ));
        }
    };
    if !profile.available() {
        return Err(unsupported(
            "input_feature",
            "input decoder is not installed",
            0,
        ));
    }
    Ok(profile)
}
/// Run a checked conversion on a complete artifact without building an evaluation or evidence.
/// The caller binds the format's resources in `context`, then stages and installs the result.
/// For row conversions that cannot hold both artifacts, use `StreamingConversion` instead.
///
/// # Errors
///
/// Refuses unavailable formats or conversions, missing or invalid resources, invalid input,
/// capacity overruns and cancellation. The plain parser limits do not count source units.
#[expect(
    clippy::too_many_arguments,
    reason = "the conversion mode, profiles, input, resources, budget and newline policy are independent"
)]
pub fn convert_plain(
    mode: &str,
    source: Profile,
    target: Profile,
    bytes: &[u8],
    context: &crate::Context<'_>,
    limits: &Limits,
    cancel: &dyn regen_core::Cancellation,
    final_newline: bool,
) -> Result<Vec<u8>> {
    source.require()?;
    target.require()?;
    let limits = RunPath::Plain.limits(limits);
    let ceilings = Holding::Tree.ceilings(RunPath::Plain, &limits);
    if let Some(ceiling) = ceilings.input {
        ceiling.admit(bytes.len() as u64, "conversion input bytes")?;
    }
    Budget::new(&limits, cancel, bytes.len() as u64)?;
    let bound = crate::Context {
        excluded: None,
        handoff: None,
        ..*context
    };
    let output = conversion_bytes(
        mode,
        target,
        source,
        bytes,
        &bound,
        &limits,
        cancel,
        final_newline,
    )?;
    if let Some(ceiling) = ceilings.output {
        ceiling.admit(output.len() as u64, "serialized output bytes")?;
    }
    #[cfg(feature = "jsonl")]
    if target == Profile::Json
        && (source == Profile::Jsonl || limits.depth < 2)
        && crate::StreamingConversion::select(mode, source, target).is_some()
    {
        let mut depth = JsonOutputDepth::new((), limits.depth);
        depth.observe(&output);
        depth.check()?;
    }
    check_cancel(cancel)?;
    Ok(output)
}

#[expect(
    clippy::too_many_arguments,
    reason = "J-INTERFACE: independent source, target and execution controls on the existing conversion interface"
)]
pub(crate) fn conversion_bytes(
    mode: &str,
    target: Profile,
    source: Profile,
    bytes: &[u8],
    bound: &crate::Context<'_>,
    limits: &Limits,
    cancel: &dyn regen_core::Cancellation,
    final_newline: bool,
) -> Result<Vec<u8>> {
    if mode == "same-profile" && source == target {
        return crate::serialize_in(target, bytes, bound, limits, cancel, final_newline);
    }
    #[cfg(feature = "foundation")]
    if crate::FOUNDATION_CONVERSIONS.contains(&(mode, source, target)) {
        return crate::foundation::convert(
            source,
            target,
            bytes,
            bound,
            limits,
            cancel,
            final_newline,
        );
    }
    #[cfg(feature = "foundation")]
    if crate::CERT_CONVERSIONS.contains(&(mode, source, target)) {
        return crate::cert::convert(source, target, bytes, bound, limits, cancel, final_newline);
    }
    #[cfg(all(feature = "toml", feature = "jsonl"))]
    if crate::TOML_RECORD_CONVERSIONS.contains(&(mode, source, target)) {
        return crate::toml_records::convert(source, target, bytes, limits, cancel, final_newline);
    }
    #[cfg(feature = "csv")]
    if crate::CSV_CONVERSIONS.contains(&(mode, source, target)) {
        return match source {
            Profile::Json => crate::csv::from_json_as(target, bytes, final_newline, limits, cancel),
            Profile::Jsonl => {
                crate::csv::from_jsonl_as(target, bytes, final_newline, limits, cancel)
            }
            _ => {
                let table = crate::csv::Document::parse_as(source, bytes, limits, cancel)?;
                if matches!(target, Profile::Csv | Profile::Tsv) {
                    crate::jsonl::collect(source, target, bytes, final_newline, limits, cancel)
                } else {
                    table.to_json(target == Profile::Jsonl, final_newline, limits, cancel)
                }
            }
        };
    }
    #[cfg(all(feature = "rst", feature = "markdown"))]
    if crate::rst_markup_pair(source, target)
        && crate::MARKUP_CONVERSIONS.contains(&(mode, source, target))
    {
        let output =
            crate::asciidoc::rst_markup::convert(source, target, bytes, bound, limits, cancel)?;
        return crate::finish_lines(output, final_newline, bytes.len(), limits, cancel);
    }
    #[cfg(feature = "markdown")]
    match (mode, source, target) {
        ("asciidoc-to-commonmark-checked", Profile::AsciiDoc, Profile::CommonMark) => {
            let output = crate::asciidoc::to_commonmark(bytes, limits, cancel)?;
            return crate::finish_lines(output, final_newline, bytes.len(), limits, cancel);
        }
        ("commonmark-to-asciidoc-checked", Profile::CommonMark, Profile::AsciiDoc) => {
            let output = crate::asciidoc::from_commonmark(bytes, limits, cancel)?;
            return crate::finish_lines(output, final_newline, bytes.len(), limits, cancel);
        }
        _ => {}
    }
    #[cfg(feature = "markdown")]
    if crate::FRONTMATTER_CONVERSIONS.contains(&(mode, source, target)) {
        let output = crate::frontmatter::convert(mode, source, target, bytes, limits, cancel)?;
        return crate::finish_lines(output, final_newline, bytes.len(), limits, cancel);
    }
    #[cfg(feature = "html-convert")]
    if crate::MARKUP_CONVERSIONS.contains(&(mode, source, target)) {
        let pair = (source, target);
        return crate::html_conversion::convert(pair, bytes, bound, limits, cancel, final_newline);
    }
    #[cfg(all(feature = "rst", feature = "csv"))]
    match (mode, source, target) {
        ("rst-needs-to-csv-checked", Profile::RstNeeds, Profile::Csv) => {
            let output = crate::rst_csv::to_csv(bytes, bound, limits, cancel)?;
            return crate::finish_lines(output, final_newline, bytes.len(), limits, cancel);
        }
        ("csv-to-rst-needs-checked", Profile::Csv, Profile::RstNeeds) => {
            let output = crate::rst_csv::from_csv(bytes, bound, limits, cancel)?;
            return crate::finish_lines(output, final_newline, bytes.len(), limits, cancel);
        }
        _ => {}
    }
    #[cfg(feature = "workload")]
    if crate::WORKLOAD_CONVERSIONS.contains(&(mode, source, target)) {
        let output = crate::workload_spec::profile::convert(
            mode, source, target, bytes, bound, limits, cancel,
        )?;
        return crate::finish_lines(output, final_newline, bytes.len(), limits, cancel);
    }
    #[cfg(any(feature = "toml", feature = "yaml", feature = "jsonl"))]
    let json = || Document::parse_with_cancel(bytes, limits, cancel);
    let output: Vec<u8> = match (mode, source, target) {
        #[cfg(feature = "sql")]
        triple if crate::sql::PAIRS.contains(&triple) => {
            bound
                .sql
                .convert((source, target), mode, bytes, limits, cancel)
        }
        #[cfg(feature = "xml")]
        ("xml-to-json-checked", Profile::Xml, Profile::Json) => {
            crate::xml::tree::to_json_in(bytes, limits, cancel, bound)
        }
        #[cfg(feature = "xml")]
        ("json-to-xml-checked", Profile::Json, Profile::Xml) => {
            crate::xml::tree::from_json_in(bytes, limits, cancel, bound)
        }
        #[cfg(feature = "xhtml")]
        (mode, src, dst)
            if crate::XML_CONVERSIONS.contains(&(mode, src, dst))
                && let (Some(from), Some(to)) = (src.grammar(), dst.grammar()) =>
        {
            crate::xml::profile::serialize_in(bytes, from, to, limits, cancel, bound)
        }
        #[cfg(feature = "toml")]
        ("json-to-toml-checked", Profile::Json, Profile::Toml) => {
            crate::toml::from_json_checked(&json()?, limits, cancel)
        }
        #[cfg(feature = "yaml")]
        ("yaml-to-json-checked", Profile::Yaml, Profile::Json) => {
            crate::yaml::Document::parse_with_cancel(bytes, limits, cancel)?
                .to_json_checked(limits, cancel)
        }
        #[cfg(feature = "toml")]
        ("toml-to-json-checked", Profile::Toml, Profile::Json) => {
            crate::toml::Document::parse_with_cancel(bytes, limits, cancel)?
                .to_json_checked(limits, cancel)
        }
        #[cfg(feature = "yaml")]
        ("json-to-yaml-checked", Profile::Json, Profile::Yaml) => {
            crate::yaml::from_json_checked(&json()?, limits, cancel)
        }
        #[cfg(all(feature = "toml", feature = "yaml"))]
        ("yaml-to-toml-checked", Profile::Yaml, Profile::Toml) => {
            crate::yaml::Document::parse_with_cancel(bytes, limits, cancel)?
                .to_toml_checked(limits, cancel)
        }
        #[cfg(all(feature = "toml", feature = "yaml"))]
        ("toml-to-yaml-checked", Profile::Toml, Profile::Yaml) => {
            crate::toml::Document::parse_with_cancel(bytes, limits, cancel)?
                .to_yaml_checked(limits, cancel)
        }
        #[cfg(feature = "jsonl")]
        ("json-to-jsonl-checked", Profile::Json, Profile::Jsonl) => {
            crate::jsonl::from_json_checked(&json()?, limits, cancel)
        }
        #[cfg(feature = "jsonl")]
        ("jsonl-to-json-checked", Profile::Jsonl, Profile::Json) => {
            crate::jsonl::Document::parse_with_cancel(bytes, limits, cancel)?
                .to_json_checked(limits, cancel)
        }
        // A conversion of the requirements formats, where the mode is declared between these two profiles.
        #[cfg(feature = "requirements")]
        (mode, source, target)
            if crate::REQUIREMENTS_CONVERSIONS.contains(&(mode, source, target)) =>
        {
            crate::requirements::conversion(mode, source, target, bytes, bound, limits, cancel)
        }
        _ => Err(unsupported(
            "conversion_profile",
            "exact input/target profiles do not implement the selected checked conversion",
            0,
        )),
    }?;
    let newline = final_newline && !(target == Profile::Jsonl && output.is_empty());
    crate::finish_lines(output, newline, bytes.len(), limits, cancel)
}
fn render_policy(context: &InvocationContext<'_>, node: &Node<'_>) -> Result<()> {
    node.closed(&["id", "version", "sha256"])?;
    let digest = regen_core::sha256(crate::COMMONMARK_HTML_POLICY_BYTES);
    if node.field("id")?.string()? != "urn:regen:formats:commonmark-html-policy:1"
        || node.field("version")?.string()? != "1.0.0"
        || node.field("sha256")?.string()? != digest
    {
        return Err(unsupported(
            "markdown_html_policy",
            "select the pinned raw-HTML/link-preserving CommonMark policy or an explicit separate sanitization operation",
            node.span.start,
        ));
    }
    let resource = context
        .invocation
        .resources
        .resources
        .iter()
        .find(|resource| resource.artifact.sha256.0 == digest)
        .ok_or_else(|| {
            Error::missing("CommonMark rendering policy bytes must be supplied offline")
        })?;
    if read(
        context,
        resource.artifact,
        context.invocation.limits.control_bytes,
    )? != crate::COMMONMARK_HTML_POLICY_BYTES
    {
        return Err(Error::invalid(
            "render_policy_bytes",
            "CommonMark render policy bytes differ",
        ));
    }
    Ok(())
}

/// Use with FormatProvider::new_saphyr_comparator and register independently.
#[cfg(feature = "yaml")]
pub fn with_saphyr_descriptor<T>(
    package_sha256: &str,
    config_schema: &Binding<'_>,
    result_schema: &Binding<'_>,
    dependencies: &[&Dependency<'_>],
    notices: &[&ByteBinding<'_>],
    f: impl FnOnce(&AdapterDescriptor<'_>) -> T,
) -> Result<T> {
    with_descriptor(
        Profile::Yaml,
        package_sha256,
        config_schema,
        result_schema,
        dependencies,
        notices,
        |base| {
            let compare = base
                .operations
                .iter()
                .copied()
                .find(|operation| *operation.operation == Operation::Compare)
                .expect("format descriptor has compare");
            f(&AdapterDescriptor {
                format: AdapterDescriptorFormat,
                id: &Id("regen-formats-yaml-saphyr"),
                version: base.version,
                package_sha256: base.package_sha256,
                contract_major: AdapterDescriptorContractMajor,
                minor_min: AdapterDescriptorMinorMin,
                minor_max: AdapterDescriptorMinorMax,
                operations: &[compare],
                license_expression: base.license_expression,
                notices: base.notices,
                dependencies: base.dependencies,
                targets: base.targets,
            })
        },
    )
}

#[cfg(feature = "yaml")]
fn yaml_diagnostic_region(
    context: &InvocationContext<'_>,
    source: &ArtifactRef<'_>,
    profile: Profile,
) -> Option<std::ops::Range<u64>> {
    if source.profile.id.0 == Profile::Yaml.id() {
        return Some(0..source.bytes);
    }
    #[cfg(feature = "markdown")]
    if profile == Profile::YamlFrontmatter && source.profile.id.0 == profile.id() {
        let mut scanner =
            crate::markdown::framing::Scanner::new(crate::markdown::Frontmatter::Yaml)?;
        let mut at = 0u64;
        let mut buffer = [0; 4096];
        while at < source.bytes && !scanner.finished() {
            if context.cancellation.is_cancelled() {
                return None;
            }
            let expected = usize::try_from((source.bytes - at).min(buffer.len() as u64)).ok()?;
            let read = context
                .reader
                .read_at(source, at, &mut buffer[..expected])
                .ok()?;
            if read == 0 || read > expected {
                return None;
            }
            scanner.feed(&buffer[..read]);
            at += read as u64;
        }
        let delimiters = scanner.finish().ok()??;
        return Some(delimiters.metadata.start as u64..delimiters.metadata.end as u64);
    }
    let _ = (context, profile);
    None
}

fn diagnostic_span<'a>(
    context: &InvocationContext<'a>,
    source: Option<&'a ArtifactRef<'a>>,
    profile: Profile,
    error: &Error,
) -> Option<Span<'a>> {
    if error.phase != DiagnosticPhase::Input {
        return None;
    }
    let source = source?;
    let start = error.offset.filter(|offset| *offset <= source.bytes)?;
    if start == source.bytes {
        return Some(Span {
            artifact_id: source.id,
            sha256: source.sha256,
            start,
            end: start,
        });
    }
    let mut bytes = [0; 4];
    let read = context
        .reader
        .read_at(
            source,
            start,
            &mut bytes[..usize::try_from((source.bytes - start).min(4)).ok()?],
        )
        .ok()?;
    #[cfg(feature = "yaml")]
    if let Some(region) = yaml_diagnostic_region(context, source, profile)
        .filter(|region| region.start <= start && start <= region.end)
    {
        let mut prefix = [0; 4];
        let expected = usize::try_from((region.end - region.start).min(4)).ok()?;
        let prefix_read = context
            .reader
            .read_at(source, region.start, &mut prefix[..expected])
            .ok()?;
        let scalar_bytes = read.min(usize::try_from(region.end - start).ok()?);
        let width = if start == region.end {
            Some(0)
        } else if prefix_read == expected {
            crate::yaml::diagnostic_width(&prefix[..prefix_read], bytes.get(..scalar_bytes)?)
        } else {
            None
        };
        return Some(Span {
            artifact_id: source.id,
            sha256: source.sha256,
            start,
            end: width.map_or(region.end, |width| start + width as u64),
        });
    }
    let _ = profile;
    let width = match bytes.first().copied()? {
        0..=0x7f => 1,
        0xc2..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf4 => 4,
        _ => 0,
    };
    // A malformed UTF-8 interval retains its complete original suffix. No
    // fabricated scalar boundary, input identity, or default line is invented.
    let end = if width > 0 && read >= width && std::str::from_utf8(&bytes[..width]).is_ok() {
        start + width as u64
    } else {
        source.bytes
    };
    Some(Span {
        artifact_id: source.id,
        sha256: source.sha256,
        start,
        end,
    })
}

fn output_root<'a>(
    artifact: &'a str,
    digest: &'a str,
    identity: &str,
    length: u64,
) -> ReboundUnit<'a> {
    referenced();
    ReboundUnit {
        id: unit_id(
            identity,
            Universe::TypedValues,
            2,
            Some((0, length)),
            std::iter::empty(),
        ),
        universe: &Universe::TypedValues,
        universe_version: &Version(UNIVERSE_VERSION),
        span: Some(ReboundSpan {
            artifact_id: artifact,
            sha256: digest,
            start: 0,
            end: length,
        }),
        occurrence: &Count(2),
        path: &[],
    }
}

fn check_profile(binding: &Binding<'_>, expected: &str, digest: &str) -> Result<()> {
    if binding.id.0 != expected || binding.version.0 != "1.0.0" || binding.sha256.0 != digest {
        return Err(Error::invalid(
            "format_profile",
            "operation/artifact profile differs from the exact supported frozen bytes",
        )
        .in_phase(DiagnosticPhase::Admission));
    }
    Ok(())
}
