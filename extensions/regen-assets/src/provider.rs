// SPDX-License-Identifier: Apache-2.0
use crate::{
    inventory::{Config, Dependency},
    *,
};
use regen_core::{
    ArtifactStorage, BindingStorage, InvocationContext, OperationProvider, OutputSink,
};
mod io;
use io::*;
mod verify;
use verify::{equal, verify};
mod obligations;
use obligations::{obligations, resource_obligations};
mod config;
mod empty;

/// Portable resource selector for one exact adapter's closed asset policy.
/// Adapter IDs are identifiers, not filenames: hashing admits every valid ID
/// without introducing path separators, device names, case folding or colons.
pub fn policy_logical_id(adapter_id: &str) -> Result<String> {
    if !regen_core::valid_id(adapter_id) {
        return Err(Error::invalid("asset_policy", "invalid adapter ID"));
    }
    Ok(format!(
        "asset-policy-{}.json",
        regen_core::sha256(adapter_id.as_bytes())
    ))
}

/// Borrowed invocation policy and report destinations shared by every emission.
struct Emission<'a, 'i> {
    context: &'a InvocationContext<'i>,
    config: &'a Config,
    declarations: &'a [Declaration],
    selected: Option<&'a [Universe]>,
}

/// Captured source bytes and their completed or partial native observations.
/// Slice lengths may differ on failure; absence never implies successful parsing.
struct SourcePopulation<'a> {
    inputs: &'a [Vec<u8>],
    resources: &'a [Vec<u8>],
    results: &'a [NativeResult],
    resource_results: &'a [Option<NativeResult>],
    closure: Option<&'a NativeResult>,
}

struct Evaluation<'a> {
    source: &'a [u8],
    path: &'a str,
    mode: &'a str,
    transform: bool,
    minify: bool,
    resources: &'a [NativeResource<'a>],
}

pub struct AssetProvider<'a> {
    descriptor: &'a AdapterDescriptor<'a>,
    language: Language,
    engine: Option<&'a dyn Engine>,
}
impl<'a> AssetProvider<'a> {
    pub fn new(
        descriptor: &'a AdapterDescriptor<'a>,
        language: Language,
        engine: Option<&'a dyn Engine>,
    ) -> Result<Self> {
        if language != Language::Copy && engine.is_none() {
            return Err(Error::missing(
                "explicit pinned native parser engine required; no fallback",
            ));
        }
        Ok(Self {
            descriptor,
            language,
            engine,
        })
    }
    fn evaluate(
        &self,
        context: &InvocationContext<'_>,
        engine: &mut dyn EngineSession,
        evaluation: Evaluation<'_>,
    ) -> Result<NativeResult> {
        let Evaluation {
            source,
            path,
            mode,
            transform,
            minify,
            resources,
        } = evaluation;
        let source = std::str::from_utf8(source)
            .map_err(|e| Error::invalid("utf8", "malformed asset UTF-8").at(e.valid_up_to()))?;
        let result = engine.evaluate(&NativeRequest {
            format: "regen.asset-native/1",
            language: self.language,
            mode,
            path,
            source,
            transform,
            minify,
            maximum_units: context.invocation.limits.units,
            resources,
        })?;
        Ok(result)
    }
    fn execute(&self, context: &InvocationContext<'_>, sink: &mut dyn OutputSink) -> Result<()> {
        let invocation = context.invocation;
        let limits = invocation.limits;
        limits.validate()?;
        cancelled(context.cancellation)?;
        if invocation.operation.profile.id.0 != self.language.profile()
            || invocation.operation.profile.version.0 != "1.0.0"
            || invocation.operation.profile.sha256.0
                != regen_core::sha256(regen_core::PROFILES_BYTES)
            || invocation.operation.implementation.adapter_id.0 != self.descriptor.id.0
        {
            return Err(Error::invalid(
                "asset_profile",
                "exact selected profile/implementation differs",
            ));
        }
        let (config, selected) = config::load(context, self.language)?;
        for resource in invocation.resources.resources {
            if resource.artifact.role.0 == "license-notice" {
                verify(context, resource.artifact)?;
            }
        }
        config.admit(invocation, self.language)?;
        let operation = self
            .descriptor
            .operations
            .iter()
            .find(|o| *o.operation == *invocation.operation.operation)
            .ok_or_else(|| Error::missing("selected operation descriptor"))?;
        let result_bytes = include_bytes!("../contracts/result.schema.json");
        if operation.result_schema.id.0 != "regen.assets-result/1"
            || operation.result_schema.version.0 != "1.0.0"
            || operation.result_schema.sha256.0 != regen_core::sha256(result_bytes)
        {
            return Err(Error::invalid(
                "asset_result_schema",
                "descriptor must bind the exact closed asset result schema",
            ));
        }
        let result_schema = invocation
            .resources
            .resources
            .iter()
            .find(|r| {
                r.kind == ResourceKind::Schema
                    && r.artifact.sha256.0 == operation.result_schema.sha256.0
            })
            .ok_or_else(|| Error::missing("offline asset result schema"))?;
        if read(context, result_schema.artifact, limits.control_bytes)? != result_bytes {
            return Err(Error::invalid(
                "asset_result_schema",
                "supplied result schema differs",
            ));
        }
        let validation_only = *invocation.operation.operation == Operation::Parse
            && invocation.expected_outputs.iter().all(|o| o.maximum == 0);
        let mut declarations = declarations(context)?;
        if validation_only {
            declarations.retain(|d| {
                d.kind == OutputDeclarationKind::Report
                    && matches!(
                        d.role.as_str(),
                        "source-units" | "parser-observations" | "disclosures"
                    )
            });
            if self.language != Language::Copy {
                for role in ["source-units", "parser-observations", "disclosures"] {
                    find(&declarations, role)?;
                }
            }
        }
        let transform = *invocation.operation.operation == Operation::Transform;
        if !matches!(
            *invocation.operation.operation,
            Operation::Parse | Operation::Index | Operation::Transform | Operation::Compare
        ) {
            return Err(Error::new(
                Disposition::Unsupported,
                "asset_operation",
                "asset operation is not declared",
            ));
        }
        if !validation_only {
            io::admit_declarations(
                context,
                &config,
                &declarations,
                self.language != Language::Copy,
            )?;
        }
        let loss = if transform && self.language != Language::Copy {
            let id = config
                .loss_policy
                .as_deref()
                .ok_or_else(|| Error::missing("explicit source representation loss policy"))?;
            let resource = invocation
                .resources
                .resources
                .iter()
                .find(|r| r.artifact.id.0 == id && r.artifact.role.0 == "loss-policy")
                .ok_or_else(|| {
                    Error::missing("bound source representation loss policy resource")
                })?;
            let bytes = read(context, resource.artifact, limits.control_bytes)?;
            if bytes != include_bytes!("../contracts/source-loss.json") {
                return Err(Error::invalid(
                    "asset_loss_policy",
                    "loss policy differs from selected exact bytes",
                ));
            }
            Some(BindingStorage::new(
                resource.artifact.id.0,
                resource.artifact.profile.version.0,
                resource.artifact.sha256.0,
            )?)
        } else {
            if config.loss_policy.is_some() {
                return Err(Error::invalid(
                    "asset_loss_policy",
                    "unrequested loss policy",
                ));
            }
            None
        };
        if self.language == Language::Copy {
            if validation_only {
                for input in invocation.inputs {
                    verify(context, input)?;
                }
                return Ok(());
            }
            return self.copy(context, sink, &config, &declarations, selected.as_deref());
        }
        let engine = self
            .engine
            .ok_or_else(|| Error::missing("selected native parser unavailable"))?;
        if engine.closure_sha256() != invocation.operation.implementation.runtime_closure.sha256.0 {
            return Err(Error::invalid(
                "asset_execution_identity",
                "selected actual native closure differs from operation binding",
            ));
        }
        let mut aggregate = 0u64;
        for artifact in invocation.inputs.iter().copied().chain(
            invocation
                .resources
                .resources
                .iter()
                .filter(|r| matches!(r.kind, ResourceKind::Import | ResourceKind::Partial))
                .map(|r| r.artifact),
        ) {
            aggregate = aggregate
                .checked_add(artifact.bytes)
                .ok_or_else(|| Error::limit("native input aggregate"))?;
        }
        if aggregate > limits.memory_bytes / 128 {
            return Err(Error::limit(
                "native parser conservative source memory admission",
            ));
        }
        capture_admission(
            invocation.inputs.len(),
            config.resources.len(),
            aggregate,
            limits.memory_bytes / 16,
        )?;
        let emission = Emission {
            context,
            config: &config,
            declarations: &declarations,
            selected: selected.as_deref(),
        };
        let empty_sources = SourcePopulation {
            inputs: &[],
            resources: &[],
            results: &[],
            resource_results: &[],
            closure: None,
        };
        let mut session = match engine.start(limits, context.cancellation) {
            Ok(session) => session,
            Err(error) => {
                return self.reject(&emission, sink, error, &empty_sources, None);
            }
        };
        let mut resource_bytes = captured_vec(config.resources.len())?;
        let resource_read = (|| -> Result<()> {
            for plan in &config.resources {
                let artifact = invocation
                    .resources
                    .resources
                    .iter()
                    .find(|r| r.logical_id.0 == plan.logical_id)
                    .ok_or_else(|| Error::missing("source resource"))?
                    .artifact;
                resource_bytes.push(read(context, artifact, limits.stream_bytes)?);
            }
            Ok(())
        })();
        if let Err(error) = resource_read {
            return self.reject(
                &emission,
                sink,
                error,
                &empty_sources,
                Some(session.as_ref()),
            );
        }
        let mut resources = captured_vec(resource_bytes.len())?;
        let resource_admission = (|| -> Result<()> {
            for (plan, bytes) in config.resources.iter().zip(&resource_bytes) {
                if plan.syntax == "opaque"
                    || (matches!(self.language, Language::Scss | Language::Sass)
                        && plan.syntax == "javascript")
                    || config.files.iter().any(|f| f.path == plan.logical_id)
                {
                    continue;
                }
                resources.push(NativeResource {
                    path: &plan.logical_id,
                    source: std::str::from_utf8(bytes).map_err(|e| {
                        Error::invalid("utf8", "malformed source resource UTF-8")
                            .at(e.valid_up_to())
                    })?,
                    syntax: &plan.syntax,
                    mode: &plan.mode,
                    aliases: &plan.aliases,
                });
            }
            Ok(())
        })();
        if let Err(error) = resource_admission {
            return self.reject(
                &emission,
                sink,
                error,
                &empty_sources,
                Some(session.as_ref()),
            );
        }
        let mut inputs = captured_vec(invocation.inputs.len())?;
        let mut results = captured_vec(invocation.inputs.len())?;
        let mut resource_results = captured_vec(config.resources.len())?;
        let mut sass_closure = None;
        let parsing = (|| -> Result<()> {
            for (file, input) in config.files.iter().zip(invocation.inputs) {
                inputs.push(read(context, input, limits.stream_bytes)?);
                let canonical_compare = *invocation.operation.operation == Operation::Compare
                    && config.comparison == "normalized_structure";
                let result = self.evaluate(
                    context,
                    session.as_mut(),
                    Evaluation {
                        source: inputs.last().unwrap(),
                        path: &file.path,
                        mode: &file.mode,
                        transform: transform || canonical_compare,
                        minify: if canonical_compare {
                            false
                        } else {
                            file.minify
                        },
                        resources: &resources,
                    },
                )?;
                let disposition = result.disposition;
                results.push(result);
                if let Some(error) = session.failure() {
                    return Err(copy_error(error));
                }
                if disposition != Disposition::Completed {
                    return Err(Error::new(
                        disposition,
                        "asset_native",
                        "native grammar rejected; exact diagnostics retained in parser observations",
                    ));
                }
            }
            if matches!(self.language, Language::Scss | Language::Sass) && results.is_empty() {
                let result = self.evaluate(
                    context,
                    session.as_mut(),
                    Evaluation {
                        source: b"",
                        path: "",
                        mode: "stylesheet",
                        transform: false,
                        minify: false,
                        resources: &resources,
                    },
                )?;
                let disposition = result.disposition;
                sass_closure = Some(result);
                if let Some(error) = session.failure() {
                    return Err(copy_error(error));
                }
                if disposition != Disposition::Completed {
                    return Err(Error::new(
                        disposition,
                        "asset_resource_parse",
                        "native resource grammar rejected; exact diagnostics retained in parser observations",
                    ));
                }
            }
            for (plan, bytes) in config.resources.iter().zip(&resource_bytes) {
                if plan.syntax == "opaque"
                    || (matches!(self.language, Language::Scss | Language::Sass)
                        && matches!(plan.syntax.as_str(), "css" | "scss" | "sass"))
                {
                    resource_results.push(None);
                    continue;
                }
                let language = language(&plan.syntax)?;
                let source = std::str::from_utf8(bytes).map_err(|e| {
                    Error::invalid("utf8", "malformed source resource").at(e.valid_up_to())
                })?;
                let parsed = session.evaluate(&NativeRequest {
                    format: "regen.asset-native/1",
                    language,
                    mode: &plan.mode,
                    path: &plan.logical_id,
                    source,
                    transform: false,
                    minify: false,
                    maximum_units: limits.units,
                    resources: &[],
                })?;
                let disposition = parsed.disposition;
                resource_results.push(Some(parsed));
                if let Some(error) = session.failure() {
                    return Err(copy_error(error));
                }
                if disposition != Disposition::Completed {
                    return Err(Error::new(
                        disposition,
                        "asset_resource_parse",
                        "native resource grammar rejected; exact diagnostics retained in parser observations",
                    ));
                }
            }
            if validation_only {
                return Ok(());
            }
            let all_imports = results
                .iter()
                .chain(sass_closure.iter())
                .flat_map(|r| r.imports.iter());
            let declared_requests: std::collections::BTreeSet<_> = config
                .files
                .iter()
                .flat_map(|f| &f.dependencies)
                .chain(config.resources.iter().flat_map(|r| &r.dependencies))
                .map(|d| d.request.as_str())
                .collect();
            let mut generated = std::collections::BTreeSet::new();
            for request in all_imports
                .clone()
                .filter(|i| i.artifact.as_deref() == Some("@output") && !intrinsic_css_url(i))
            {
                if request.request_encoding != "text" {
                    return Err(Error::missing(
                        "generated external request has no admitted portable identity; native request retained losslessly",
                    ));
                }
                if !declared_requests.contains(request.request.as_str()) {
                    return Err(Error::missing(
                        "generated request outside exact declared closure",
                    ));
                }
                generated.insert(request.request.as_str());
            }
            for (file, result) in config.files.iter().zip(&results) {
                validate_imports(
                    result
                        .imports
                        .iter()
                        .filter(|i| i.artifact.as_deref() == Some(file.path.as_str())),
                    &file.dependencies,
                    &generated,
                )?;
            }
            for (plan, parsed) in config.resources.iter().zip(&resource_results) {
                if let Some(parsed) = parsed {
                    let local = parsed
                        .imports
                        .iter()
                        .filter(|i| {
                            i.artifact.as_deref() == Some("@output") && !intrinsic_css_url(i)
                        })
                        .map(|i| i.request.as_str())
                        .collect();
                    validate_imports(&parsed.imports, &plan.dependencies, &local)?;
                } else {
                    validate_imports(
                        all_imports
                            .clone()
                            .filter(|i| i.artifact.as_deref() == Some(plan.logical_id.as_str())),
                        &plan.dependencies,
                        &generated,
                    )?;
                }
            }
            Ok(())
        })();
        let sources = SourcePopulation {
            inputs: &inputs,
            resources: &resource_bytes,
            results: &results,
            resource_results: &resource_results,
            closure: sass_closure.as_ref(),
        };
        if let Err(error) = parsing {
            return self.reject(&emission, sink, error, &sources, Some(session.as_ref()));
        }
        let closure = results.first().or(sass_closure.as_ref());
        // Original inventories are emitted before any primary output. Each
        // source/resource retains its own source-byte and lexical denominator.
        let mut units = Stream::begin(
            find(&declarations, "source-units")?,
            sink,
            limits.report_bytes,
            context.cancellation,
        )?;
        units.write(b"[")?;
        let mut first = true;
        for (index, ((input, bytes), result)) in invocation
            .inputs
            .iter()
            .zip(&inputs)
            .zip(&results)
            .enumerate()
        {
            let events: Vec<_> = result
                .events
                .iter()
                .filter(|e| event_for(e, &config.files[index].path, self.language))
                .collect();
            emit_units(
                bytes,
                input.id.0,
                self.language,
                &events,
                limits,
                context.cancellation,
                |unit| {
                    if selected
                        .as_ref()
                        .is_some_and(|s| !s.contains(unit.universe))
                    {
                        return Ok(());
                    }
                    if !first {
                        units.write(b",")?;
                    }
                    first = false;
                    units.json(unit)
                },
            )?;
            obligations(input, &config.files[index], self.language, |unit| {
                if selected
                    .as_ref()
                    .is_some_and(|s| !s.contains(unit.universe))
                {
                    return Ok(());
                }
                if !first {
                    units.write(b",")?;
                }
                first = false;
                units.json(unit)
            })?;
        }
        for ((plan, bytes), parsed) in config
            .resources
            .iter()
            .zip(&resource_bytes)
            .zip(&resource_results)
        {
            if *invocation.operation.operation == Operation::Index {
                continue;
            }
            let artifact = invocation
                .resources
                .resources
                .iter()
                .find(|r| r.logical_id.0 == plan.logical_id)
                .ok_or_else(|| Error::missing("source resource inventory"))?
                .artifact;
            let language = language(&plan.syntax)?;
            let events: Vec<_> = if let Some(result) = parsed {
                result.events.iter().collect()
            } else {
                closure.map_or_else(Vec::new, |r| {
                    r.events
                        .iter()
                        .filter(|e| event_for(e, &plan.logical_id, self.language))
                        .collect()
                })
            };
            emit_units(
                bytes,
                artifact.id.0,
                language,
                &events,
                limits,
                context.cancellation,
                |unit| {
                    if !first {
                        units.write(b",")?;
                    }
                    first = false;
                    units.json(unit)
                },
            )?;
            resource_obligations(artifact, plan, |unit| {
                if !first {
                    units.write(b",")?;
                }
                first = false;
                units.json(unit)
            })?;
        }
        units.write(b"]")?;
        units.finish()?;
        empty::emit(
            context,
            sink,
            &declarations,
            selected.as_deref(),
            results.iter().zip(&config.files).any(|(result, file)| {
                result.events.iter().any(|event| {
                    event.universe == Universe::ProgramBranches
                        && event_for(event, &file.path, self.language)
                })
            }),
        )?;
        let execution = session.evidence(limits.report_bytes, context.cancellation)?;
        let parser_report = observation_report(
            context,
            sink,
            &declarations,
            Disposition::Completed,
            None,
            results
                .iter()
                .chain(resource_results.iter().flatten())
                .chain(sass_closure.iter()),
            Some(&execution),
        )?;
        if validation_only {
            disclosures(
                context,
                sink,
                &config,
                &declarations,
                &[],
                Some((&parser_report, true)),
            )?;
            return Ok(());
        }
        if *invocation.operation.operation == Operation::Compare {
            let disclosures = disclosures(
                context,
                sink,
                &config,
                &declarations,
                &[],
                Some((&parser_report, true)),
            )?;
            self.compare(context, sink, &config, &declarations, &inputs, &results)?;
            return inventory_report(context, sink, &config, &declarations, &[], &disclosures);
        }
        let mut actual_outputs = Vec::new();
        if transform {
            for (((file, input), bytes), result) in config
                .files
                .iter()
                .zip(invocation.inputs)
                .zip(&inputs)
                .zip(&results)
            {
                let declaration = by_id(
                    &declarations,
                    file.output_id
                        .as_deref()
                        .ok_or_else(|| Error::missing("output ID"))?,
                )?;
                if !matches!(
                    declaration.kind,
                    OutputDeclarationKind::PrimaryRequired | OutputDeclarationKind::PrimaryOptional
                ) {
                    return Err(Error::invalid(
                        "asset_output",
                        "primary output has report/support kind",
                    ));
                }
                let decoded = result.decoded_output()?;
                let output = decoded.as_bytes();
                let mut stream =
                    Stream::begin(declaration, sink, limits.output_bytes, context.cancellation)?;
                stream.write(output)?;
                stream.finish()?;
                actual_outputs.push(declaration.view(|d| {
                    ArtifactStorage::capture(
                        d.id.0,
                        d.role.0,
                        d.media_type,
                        BindingStorage::new(
                            d.profile.id.0,
                            d.profile.version.0,
                            d.profile.sha256.0,
                        )?,
                        output,
                    )
                })?);
                if let Some(id) = &file.source_support_id {
                    let support = by_id(&declarations, id)?;
                    if support.kind != OutputDeclarationKind::InverseSupport {
                        return Err(Error::invalid(
                            "asset_support",
                            "raw source support must be declared inverse_support",
                        ));
                    }
                    let mut stream =
                        Stream::begin(support, sink, limits.output_bytes, context.cancellation)?;
                    stream.write(bytes)?;
                    stream.finish()?;
                }
                let _ = input;
            }
            self.output_units(&emission, sink, &actual_outputs, &sources)?;
            self.dispositions(&emission, sink, &sources, loss.as_ref())?;
            provenance(
                context,
                sink,
                &config,
                &declarations,
                &actual_outputs,
                self.language,
                Some(&sources),
            )?;
        }
        let disclosures = disclosures(
            context,
            sink,
            &config,
            &declarations,
            &actual_outputs,
            Some((&parser_report, true)),
        )?;
        inventory_report(
            context,
            sink,
            &config,
            &declarations,
            &actual_outputs,
            &disclosures,
        )
    }
    fn copy(
        &self,
        context: &InvocationContext<'_>,
        sink: &mut dyn OutputSink,
        config: &Config,
        declarations: &[Declaration],
        selected: Option<&[Universe]>,
    ) -> Result<()> {
        for resource in context
            .invocation
            .resources
            .resources
            .iter()
            .filter(|r| matches!(r.kind, ResourceKind::Import | ResourceKind::Partial))
        {
            verify(context, resource.artifact)?;
        }
        if *context.invocation.operation.operation == Operation::Compare {
            if context.invocation.inputs.len() != 2
                || config.comparison != "source_exact"
                || context.invocation.evaluation.expected_relation.is_some()
            {
                return Err(Error::new(
                    Disposition::Unsupported,
                    "opaque_comparator",
                    "select exact opaque structural relation; internal binary semantics are not claimed",
                ));
            }
            let equivalent = equal(
                context,
                context.invocation.inputs[0],
                context.invocation.inputs[1],
            )?;
            let mut report = Stream::begin(
                find(declarations, "comparison")?,
                sink,
                context.invocation.limits.report_bytes,
                context.cancellation,
            )?;
            report.json(&DimensionResult{dimension:&Dimension::StructuralPreservation,verdict:if equivalent{&Verdict::Pass}else{&Verdict::Fail},reason:&Text("Complete direct opaque byte relation only; host independently owns HostByteRoundTrip."),evidence:&[],comparison_artifacts:context.invocation.inputs,expected_relation:None})?;
            report.finish()?;
        }
        let transform = *context.invocation.operation.operation == Operation::Transform;
        let mut outputs = Vec::new();
        let mut disclosure_records = Vec::new();
        if transform {
            for (plan, input) in config.files.iter().zip(context.invocation.inputs) {
                let declaration = by_id(
                    declarations,
                    plan.output_id
                        .as_deref()
                        .ok_or_else(|| Error::missing("copy output"))?,
                )?;
                copy_stream(context, sink, input, declaration)?;
                outputs.push(declaration.view(|d| {
                    ArtifactStorage::from_view(&ArtifactRef {
                        id: d.id,
                        role: d.role,
                        media_type: d.media_type,
                        profile: d.profile,
                        bytes: input.bytes,
                        sha256: input.sha256,
                        display_name: None,
                    })
                })?);
                if let Some(id) = &plan.source_support_id {
                    let declaration = by_id(declarations, id)?;
                    if declaration.kind != OutputDeclarationKind::InverseSupport {
                        return Err(Error::invalid(
                            "copy_support",
                            "inverse support kind required",
                        ));
                    }
                    copy_stream(context, sink, input, declaration)?;
                }
            }
        }
        let mut units = Stream::begin(
            find(declarations, "source-units")?,
            sink,
            context.invocation.limits.report_bytes,
            context.cancellation,
        )?;
        units.write(b"[")?;
        let mut first = true;
        for (input, plan) in context.invocation.inputs.iter().zip(&config.files) {
            if selected.is_none_or(|s| s.contains(&Universe::SourceBytes)) {
                if !first {
                    units.write(b",")?;
                }
                first = false;
                opaque_root(input, |unit| units.json(unit))?;
            }
            obligations(input, plan, self.language, |unit| {
                if selected.is_some_and(|s| !s.contains(unit.universe)) {
                    return Ok(());
                }
                if !first {
                    units.write(b",")?;
                }
                first = false;
                units.json(unit)
            })?;
        }
        for plan in &config.resources {
            if selected.is_some() {
                continue;
            }
            let input = context
                .invocation
                .resources
                .resources
                .iter()
                .find(|r| r.logical_id.0 == plan.logical_id)
                .ok_or_else(|| Error::missing("opaque source resource"))?
                .artifact;
            if !first {
                units.write(b",")?;
            }
            first = false;
            opaque_root(input, |unit| units.json(unit))?;
            resource_obligations(input, plan, |unit| {
                units.write(b",")?;
                units.json(unit)
            })?;
        }
        units.write(b"]")?;
        units.finish()?;
        empty::emit(context, sink, declarations, selected, false)?;
        if transform {
            let mut report = Stream::begin(
                find(declarations, "dispositions")?,
                sink,
                context.invocation.limits.report_bytes,
                context.cancellation,
            )?;
            report.write(b"[")?;
            for (ordinal, (input, plan)) in context
                .invocation
                .inputs
                .iter()
                .zip(&config.files)
                .enumerate()
            {
                if ordinal != 0 {
                    report.write(b",")?;
                }
                outputs[ordinal].with_view(|output|opaque_root(output,|output_unit|opaque_root(input,|unit| report.json(&DispositionRecord{unit,disposition:DispositionRecordDisposition::Passthrough,outputs:&[output_unit],policy:None,reason:&Text("Exact opaque artifact copy; independently host-compare bound input/output bytes before acceptance.")}))))?;
                let policy = BindingStorage::new(
                    context.invocation.operation.config.artifact.id.0,
                    context.invocation.operation.config.schema.version.0,
                    context.invocation.operation.config.artifact.sha256.0,
                )?;
                obligations(input, plan, self.language, |unit| {
                    report.write(b",")?;
                    policy.with_view(|policy|report.json(&DispositionRecord{unit,disposition:DispositionRecordDisposition::Consumed,outputs:&[],policy:Some(policy),reason:&Text("Exact input/output portable path, copy choice, owner, notice and declared closure obligation checked.")}))
                })?;
            }
            let policy = BindingStorage::new(
                context.invocation.operation.config.artifact.id.0,
                context.invocation.operation.config.schema.version.0,
                context.invocation.operation.config.artifact.sha256.0,
            )?;
            let mut need_comma = !config.files.is_empty();
            for plan in &config.resources {
                let input = context
                    .invocation
                    .resources
                    .resources
                    .iter()
                    .find(|r| r.logical_id.0 == plan.logical_id)
                    .ok_or_else(|| Error::missing("opaque resource dispositions"))?
                    .artifact;
                let mut consumed = |unit: &UnitRef<'_>| {
                    if need_comma {
                        report.write(b",")?;
                    }
                    need_comma = true;
                    policy.with_view(|policy|report.json(&DispositionRecord{unit,disposition:DispositionRecordDisposition::Consumed,outputs:&[],policy:Some(policy),reason:&Text("Exact opaque supplied resource and declared inventory obligation checked; no internal grammar or runtime semantics inferred.")}))
                };
                opaque_root(input, &mut consumed)?;
                resource_obligations(input, plan, &mut consumed)?;
            }
            report.write(b"]")?;
            report.finish()?;
            let mut output_units = Stream::begin(
                find(declarations, "output-units")?,
                sink,
                context.invocation.limits.report_bytes,
                context.cancellation,
            )?;
            output_units.write(b"[")?;
            let mut first = true;
            for (plan, input) in config.files.iter().zip(context.invocation.inputs) {
                for id in [plan.output_id.as_deref(), plan.source_support_id.as_deref()]
                    .into_iter()
                    .flatten()
                {
                    if !first {
                        output_units.write(b",")?;
                    }
                    first = false;
                    by_id(declarations, id)?.view(|d| {
                        opaque_root(
                            &ArtifactRef {
                                id: d.id,
                                role: d.role,
                                media_type: d.media_type,
                                profile: d.profile,
                                bytes: input.bytes,
                                sha256: input.sha256,
                                display_name: None,
                            },
                            |unit| output_units.json(unit),
                        )
                    })?;
                }
            }
            output_units.write(b"]")?;
            output_units.finish()?;
            provenance(
                context,
                sink,
                config,
                declarations,
                &outputs,
                Language::Copy,
                None,
            )?;
            let mut disclosure = Stream::begin(
                find(declarations, "disclosures")?,
                sink,
                context.invocation.limits.report_bytes,
                context.cancellation,
            )?;
            disclosure.write(b"[")?;
            let mut first = true;
            for (plan, input) in config.files.iter().zip(context.invocation.inputs) {
                for id in [plan.output_id.as_deref(), plan.source_support_id.as_deref()]
                    .into_iter()
                    .flatten()
                {
                    let declaration = by_id(declarations, id)?;
                    if !first {
                        disclosure.write(b",")?;
                    }
                    first = false;
                    source_disclosure(input, declaration, input.sha256.0, |record| {
                        disclosure_records.push(json_value(record)?);
                        disclosure.json(record)
                    })?;
                }
            }
            disclosure.write(b"]")?;
            disclosure.finish()?;
        }
        inventory_report(
            context,
            sink,
            config,
            declarations,
            &outputs,
            &disclosure_records,
        )
    }
    fn reject(
        &self,
        emission: &Emission<'_, '_>,
        sink: &mut dyn OutputSink,
        error: Error,
        sources: &SourcePopulation<'_>,
        session: Option<&dyn EngineSession>,
    ) -> Result<()> {
        let &Emission {
            context,
            config,
            declarations,
            selected,
        } = emission;
        let &SourcePopulation {
            results,
            resource_results,
            closure,
            ..
        } = sources;
        let grace = EvidenceGrace {
            started: std::time::Instant::now(),
            maximum: std::time::Duration::from_millis(
                context
                    .invocation
                    .limits
                    .cancel_grace_ms
                    .min(context.invocation.limits.kill_grace_ms),
            ),
        };
        let evidence_context = InvocationContext {
            invocation: context.invocation,
            reader: context.reader,
            cancellation: &grace,
        };
        let delivered = (|| {
            let execution = session
                .map(|s| s.evidence(context.invocation.limits.report_bytes, &grace))
                .transpose()?;
            let held = session.map_or(&[][..], EngineSession::retained_results);
            let report = observation_report(
                &evidence_context,
                sink,
                declarations,
                error.disposition,
                Some(&error),
                results
                    .iter()
                    .chain(resource_results.iter().flatten())
                    .chain(closure)
                    .chain(held),
                execution.as_deref(),
            )?;
            if matches!(
                error.disposition,
                Disposition::Cancelled | Disposition::Timeout
            ) {
                return held_failure_inventory(
                    &evidence_context,
                    sink,
                    config,
                    declarations,
                    &error,
                    selected,
                    &report,
                );
            }
            self.rejected(emission, sink, &error, sources, &report)
        })();
        match delivered {
            Ok(()) => Err(error),
            Err(delivery) => {
                let mut original = error;
                original.message = format!(
                    "{}; evidence delivery {:?} {}: {}",
                    original.message, delivery.disposition, delivery.code, delivery.message
                );
                Err(original)
            }
        }
    }
    fn rejected(
        &self,
        emission: &Emission<'_, '_>,
        sink: &mut dyn OutputSink,
        error: &Error,
        sources: &SourcePopulation<'_>,
        report: &ArtifactStorage,
    ) -> Result<()> {
        let &Emission {
            context,
            config,
            declarations,
            selected,
        } = emission;
        let &SourcePopulation {
            results,
            resource_results,
            closure,
            ..
        } = sources;
        // All completed and partial source ledgers survive later failures. No
        // primary output is emitted here and no failed region becomes a pass.
        let mut units = Stream::begin(
            find(declarations, "source-units")?,
            sink,
            context.invocation.limits.report_bytes,
            context.cancellation,
        )?;
        units.write(b"[")?;
        let mut first = true;
        let input_sources = context
            .invocation
            .inputs
            .iter()
            .zip(&config.files)
            .map(|(a, p)| Ok::<_, Error>((*a, p.path.as_str(), self.language)));
        let resource_sources = context
            .invocation
            .resources
            .resources
            .iter()
            .filter(|r| {
                matches!(r.kind, ResourceKind::Import | ResourceKind::Partial)
                    && !context
                        .invocation
                        .inputs
                        .iter()
                        .any(|a| a.id.0 == r.artifact.id.0)
            })
            .map(|r| {
                let plan = config
                    .resources
                    .iter()
                    .find(|p| p.logical_id == r.logical_id.0)
                    .ok_or_else(|| Error::missing("declared rejected resource policy"))?;
                Ok((
                    r.artifact,
                    plan.logical_id.as_str(),
                    language(&plan.syntax)?,
                ))
            });
        for source in input_sources.chain(resource_sources) {
            let (artifact, path, language) = source?;
            if selected.is_some()
                && !context
                    .invocation
                    .inputs
                    .iter()
                    .any(|a| a.id.0 == artifact.id.0)
            {
                continue;
            }
            let mut emit = |unit: &UnitRef<'_>| {
                if selected.is_some_and(|s| !s.contains(unit.universe)) {
                    return Ok(());
                }
                if !first {
                    units.write(b",")?;
                }
                first = false;
                units.json(unit)
            };
            let observed = if let Some(index) = context
                .invocation
                .inputs
                .iter()
                .position(|a| a.id.0 == artifact.id.0)
            {
                results.get(index)
            } else if let Some(index) = config.resources.iter().position(|p| p.logical_id == path) {
                resource_results
                    .get(index)
                    .and_then(Option::as_ref)
                    .or_else(|| closure.or_else(|| results.first()))
            } else {
                None
            };
            let events: Vec<_> = observed
                .into_iter()
                .flat_map(|r| r.events.iter())
                .filter(|e| event_for(e, path, language))
                .collect();
            match read(context, artifact, context.invocation.limits.stream_bytes) {
                Ok(bytes) if language == Language::Copy || std::str::from_utf8(&bytes).is_ok() => {
                    emit_units(
                        &bytes,
                        artifact.id.0,
                        language,
                        &events,
                        context.invocation.limits,
                        context.cancellation,
                        &mut emit,
                    )?
                }
                _ => opaque_root(artifact, &mut emit)?,
            }
            if language != Language::Copy
                && observed.is_none_or(|r| r.disposition != Disposition::Completed)
            {
                unknown_source(artifact, error.code, &mut emit)?;
            }
        }
        units.write(b"]")?;
        units.finish()?;
        disclosures(
            context,
            sink,
            config,
            declarations,
            &[],
            Some((report, false)),
        )
        .map(|_| ())
    }
    fn output_units(
        &self,
        emission: &Emission<'_, '_>,
        sink: &mut dyn OutputSink,
        outputs: &[ArtifactStorage],
        sources: &SourcePopulation<'_>,
    ) -> Result<()> {
        let &Emission {
            context,
            config,
            declarations,
            ..
        } = emission;
        let &SourcePopulation {
            inputs, results, ..
        } = sources;
        let mut report = Stream::begin(
            find(declarations, "output-units")?,
            sink,
            context.invocation.limits.report_bytes,
            context.cancellation,
        )?;
        report.write(b"[")?;
        let mut first = true;
        for (((plan, output), bytes), result) in
            config.files.iter().zip(outputs).zip(inputs).zip(results)
        {
            let events: Vec<_> = result
                .events
                .iter()
                .filter(|e| e.artifact.as_deref() == Some("@output"))
                .collect();
            let language = if matches!(self.language, Language::Scss | Language::Sass) {
                Language::Css
            } else {
                self.language
            };
            let decoded = result.decoded_output()?;
            output.with_view(|output| {
                emit_units(
                    decoded.as_bytes(),
                    output.id.0,
                    language,
                    &events,
                    context.invocation.limits,
                    context.cancellation,
                    |unit| {
                        if !first {
                            report.write(b",")?;
                        }
                        first = false;
                        report.json(unit)
                    },
                )
            })?;
            if let Some(id) = &plan.source_support_id {
                let events: Vec<_> = result
                    .events
                    .iter()
                    .filter(|e| event_for(e, &plan.path, self.language))
                    .collect();
                emit_units(
                    bytes,
                    id,
                    self.language,
                    &events,
                    context.invocation.limits,
                    context.cancellation,
                    |unit| {
                        if !first {
                            report.write(b",")?;
                        }
                        first = false;
                        report.json(unit)
                    },
                )?;
            }
        }
        report.write(b"]")?;
        report.finish()
    }
    fn dispositions(
        &self,
        emission: &Emission<'_, '_>,
        sink: &mut dyn OutputSink,
        sources: &SourcePopulation<'_>,
        policy: Option<&BindingStorage>,
    ) -> Result<()> {
        let &Emission {
            context,
            config,
            declarations,
            ..
        } = emission;
        let &SourcePopulation {
            inputs,
            resources: resource_bytes,
            results,
            resource_results,
            closure,
        } = sources;
        let closure = results.first().or(closure);
        let policy = policy.ok_or_else(|| Error::missing("source loss policy"))?;
        let mut report = Stream::begin(
            find(declarations, "dispositions")?,
            sink,
            context.invocation.limits.report_bytes,
            context.cancellation,
        )?;
        report.write(b"[")?;
        let mut first = true;
        for (index, ((input, bytes), result)) in context
            .invocation
            .inputs
            .iter()
            .zip(inputs)
            .zip(results)
            .enumerate()
        {
            let events: Vec<_> = result
                .events
                .iter()
                .filter(|e| event_for(e, &config.files[index].path, self.language))
                .collect();
            emit_units(
                bytes,
                input.id.0,
                self.language,
                &events,
                context.invocation.limits,
                context.cancellation,
                |unit| {
                    if !first {
                        report.write(b",")?;
                    }
                    first = false;
                    policy.with_view(|policy|report.json(&DispositionRecord{unit,disposition:DispositionRecordDisposition::Excluded,outputs:&[],policy:Some(policy),reason:&Text("Source representation intentionally normalized/compiled under explicit loss policy; no semantic, source syntax, trivia, or runtime branch preservation inferred.")}))
                },
            )?;
            let policy = BindingStorage::new(
                context.invocation.operation.config.artifact.id.0,
                context.invocation.operation.config.schema.version.0,
                context.invocation.operation.config.artifact.sha256.0,
            )?;
            obligations(input, &config.files[index], self.language, |unit| {
                if !first {
                    report.write(b",")?;
                }
                first = false;
                policy.with_view(|policy|report.json(&DispositionRecord{unit,disposition:DispositionRecordDisposition::Consumed,outputs:&[],policy:Some(policy),reason:&Text("Exact path, selected grammar/transform owner, dependency and notice obligations checked; no runtime semantics inferred.")}))
            })?;
        }
        let closure_policy = BindingStorage::new(
            context.invocation.operation.config.artifact.id.0,
            context.invocation.operation.config.schema.version.0,
            context.invocation.operation.config.artifact.sha256.0,
        )?;
        for ((plan, bytes), parsed) in config
            .resources
            .iter()
            .zip(resource_bytes)
            .zip(resource_results)
        {
            let artifact = context
                .invocation
                .resources
                .resources
                .iter()
                .find(|r| r.logical_id.0 == plan.logical_id)
                .ok_or_else(|| Error::missing("resource dispositions"))?
                .artifact;
            let events: Vec<_> = if let Some(result) = parsed {
                result.events.iter().collect()
            } else {
                closure.map_or_else(Vec::new, |r| {
                    r.events
                        .iter()
                        .filter(|e| event_for(e, &plan.logical_id, self.language))
                        .collect()
                })
            };
            emit_units(
                bytes,
                artifact.id.0,
                language(&plan.syntax)?,
                &events,
                context.invocation.limits,
                context.cancellation,
                |unit| {
                    if !first {
                        report.write(b",")?;
                    }
                    first = false;
                    closure_policy.with_view(|policy|report.json(&DispositionRecord{unit,disposition:DispositionRecordDisposition::Consumed,outputs:&[],policy:Some(policy),reason:&Text("Declared resource source validated for exact import closure; runtime semantics and standalone module transformation are not asserted by this stage.")}))
                },
            )?;
            resource_obligations(artifact, plan, |unit| {
                if !first {
                    report.write(b",")?;
                }
                first = false;
                closure_policy.with_view(|policy|report.json(&DispositionRecord{unit,disposition:DispositionRecordDisposition::Consumed,outputs:&[],policy:Some(policy),reason:&Text("Exact declared resource logical path, grammar, alias and dependency metadata checked.")}))
            })?;
        }
        report.write(b"]")?;
        report.finish()
    }
    fn compare(
        &self,
        context: &InvocationContext<'_>,
        sink: &mut dyn OutputSink,
        config: &Config,
        declarations: &[Declaration],
        inputs: &[Vec<u8>],
        results: &[NativeResult],
    ) -> Result<()> {
        if inputs.len() != 2
            || context.invocation.evaluation.expected_relation.is_some()
            || config.comparison == "not_requested"
        {
            return Err(Error::new(
                Disposition::Unsupported,
                "asset_comparison",
                "select exact source or correlated normalized structure; arbitrary domain/runtime oracle is separate",
            ));
        }
        let equivalent = config.files[0].mode == config.files[1].mode
            && match config.comparison.as_str() {
                "source_exact" => inputs[0] == inputs[1],
                "normalized_structure" => results[0].output == results[1].output,
                _ => {
                    return Err(Error::invalid(
                        "asset_comparison",
                        "unknown comparison policy",
                    ));
                }
            };
        let mut report = Stream::begin(
            find(declarations, "comparison")?,
            sink,
            context.invocation.limits.report_bytes,
            context.cancellation,
        )?;
        // This is a structural observation, NEVER a semantic-round-trip pass.
        let record = DimensionResult {
            dimension: &Dimension::StructuralPreservation,
            verdict: if equivalent {
                &Verdict::Pass
            } else {
                &Verdict::Fail
            },
            reason: &Text(
                "Pinned source/normalized structural relation only; shared esbuild/Sass canonicalization is correlated. Runtime/visual semantics and host byte verdict are independent.",
            ),
            evidence: &[],
            comparison_artifacts: context.invocation.inputs,
            expected_relation: None,
        };
        report.json(&record)?;
        report.finish()?;
        Ok(())
    }
}
impl OperationProvider for AssetProvider<'_> {
    fn descriptor(&self) -> &AdapterDescriptor<'_> {
        self.descriptor
    }
    fn invoke(&self, context: &InvocationContext<'_>, sink: &mut dyn OutputSink) -> Disposition {
        match self.execute(context, sink) {
            Ok(()) => Disposition::Completed,
            Err(error) => {
                let diagnostic = Diagnostic {
                    code: &Id(error.code),
                    severity: DiagnosticSeverity::Error,
                    message: &Text(&error.message),
                    phase: error.phase,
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
struct EvidenceGrace {
    started: std::time::Instant,
    maximum: std::time::Duration,
}
impl Cancellation for EvidenceGrace {
    fn is_cancelled(&self) -> bool {
        self.started.elapsed() >= self.maximum
    }
}
fn held_failure_inventory(
    context: &InvocationContext<'_>,
    sink: &mut dyn OutputSink,
    config: &Config,
    declarations: &[Declaration],
    error: &Error,
    selected: Option<&[Universe]>,
    report: &ArtifactStorage,
) -> Result<()> {
    // Metadata-only unknown census. No source read, parser call or data output
    // is permitted after the original execution cancellation/deadline.
    let mut stream = Stream::begin(
        find(declarations, "source-units")?,
        sink,
        context.invocation.limits.report_bytes,
        context.cancellation,
    )?;
    stream.write(b"[")?;
    let mut first = true;
    let mut seen = std::collections::BTreeSet::new();
    for artifact in context.invocation.inputs.iter().copied().chain(
        context
            .invocation
            .resources
            .resources
            .iter()
            .filter(|r| matches!(r.kind, ResourceKind::Import | ResourceKind::Partial))
            .map(|r| r.artifact),
    ) {
        if !seen.insert(artifact.id.0) {
            continue;
        }
        let mut emit = |unit: &UnitRef<'_>| {
            if selected.is_some_and(|s| !s.contains(unit.universe)) {
                return Ok(());
            }
            if !first {
                stream.write(b",")?;
            }
            first = false;
            stream.json(unit)
        };
        opaque_root(artifact, &mut emit)?;
        unknown_source(artifact, error.code, &mut emit)?;
    }
    stream.write(b"]")?;
    stream.finish()?;
    disclosures(
        context,
        sink,
        config,
        declarations,
        &[],
        Some((report, false)),
    )
    .map(|_| ())
}
fn language(name: &str) -> Result<Language> {
    match name {
        "css" => Ok(Language::Css),
        "javascript" => Ok(Language::Javascript),
        "scss" => Ok(Language::Scss),
        "sass" => Ok(Language::Sass),
        "opaque" => Ok(Language::Copy),
        _ => Err(Error::invalid(
            "resource_syntax",
            "explicit resource grammar required",
        )),
    }
}
fn event_for(event: &Event, path: &str, language: Language) -> bool {
    let _ = language;
    event.artifact.as_deref() == Some(path)
}
fn validate_imports<'a>(
    imports: impl IntoIterator<Item = &'a Import>,
    expected: &[Dependency],
    generated: &std::collections::BTreeSet<&str>,
) -> Result<()> {
    let declared: std::collections::BTreeMap<_, _> = expected
        .iter()
        .map(|d| (d.request.as_str(), d.target.as_str()))
        .collect();
    let targets: std::collections::BTreeSet<_> =
        expected.iter().map(|d| d.target.as_str()).collect();
    let mut covered = std::collections::BTreeSet::new();
    for request in imports {
        if intrinsic_css_url(request) {
            continue;
        }
        if request.request_encoding != "text" {
            return Err(Error::missing(
                "encoded external import cannot name an admitted portable resource; native request retained losslessly",
            ));
        }
        let target = declared.get(request.request.as_str());
        if request.kind == "sass-runtime-import" {
            if !request
                .target
                .as_deref()
                .is_some_and(|t| targets.contains(t))
            {
                return Err(Error::missing(
                    "evaluated Sass import target is outside authorized source inventory",
                ));
            }
            if target.is_some_and(|t| request.target.as_deref() == Some(*t)) {
                covered.insert(request.request.as_str());
            }
        } else {
            if !target.is_some_and(|t| request.target.as_deref().is_none_or(|actual| actual == *t))
            {
                return Err(Error::missing(
                    "parsed import is outside authorized source inventory",
                ));
            }
            covered.insert(request.request.as_str());
        }
    }
    if expected
        .iter()
        .any(|d| !covered.contains(d.request.as_str()) && !generated.contains(d.request.as_str()))
    {
        return Err(Error::missing(
            "declared dependency has no parsed/evaluated source or generated-output request",
        ));
    }
    Ok(())
}
fn emit_units(
    bytes: &[u8],
    artifact: &str,
    language: Language,
    events: &[&Event],
    limits: &Limits,
    cancel: &dyn Cancellation,
    emit: impl FnMut(&UnitRef<'_>) -> Result<()>,
) -> Result<()> {
    inventory::source_units(
        bytes,
        artifact,
        language,
        events.iter().copied(),
        limits,
        cancel,
        emit,
    )
}
fn by_id<'a>(declarations: &'a [Declaration], id: &str) -> Result<&'a Declaration> {
    declarations
        .iter()
        .find(|d| d.id == id)
        .ok_or_else(|| Error::missing("predeclared asset output ID"))
}
fn opaque_root(
    input: &ArtifactRef<'_>,
    emit: impl FnOnce(&UnitRef<'_>) -> Result<()>,
) -> Result<()> {
    let digest = regen_core::sha256(
        format!("regen.opaque-unit/1\0{}\0{}", input.id.0, input.sha256.0).as_bytes(),
    );
    let id = format!("u-{digest}");
    let span = Span {
        artifact_id: input.id,
        sha256: input.sha256,
        start: 0,
        end: input.bytes,
    };
    emit(&UnitRef {
        id: &Id(&id),
        universe: &Universe::SourceBytes,
        universe_version: &Version("1.0.0"),
        span: Some(&span),
        occurrence: &Count(0),
        path: &[&Text("asset-root")],
    })
}
fn copy_stream(
    context: &InvocationContext<'_>,
    sink: &mut dyn OutputSink,
    input: &ArtifactRef<'_>,
    declaration: &Declaration,
) -> Result<()> {
    regen_core::validate_artifact(input)?;
    if input.bytes > context.invocation.limits.stream_bytes {
        return Err(Error::limit("opaque copy input"));
    }
    if !matches!(
        declaration.kind,
        OutputDeclarationKind::PrimaryRequired
            | OutputDeclarationKind::PrimaryOptional
            | OutputDeclarationKind::InverseSupport
    ) {
        return Err(Error::invalid(
            "copy_kind",
            "copy output must be primary/support",
        ));
    }
    let mut stream = Stream::begin(
        declaration,
        sink,
        context.invocation.limits.output_bytes,
        context.cancellation,
    )?;
    let mut offset = 0;
    let mut buffer = [0u8; 65536];
    let mut hash = regen_core::StreamHasher::new();
    while offset < input.bytes {
        cancelled(context.cancellation)?;
        let maximum = (input.bytes - offset).min(buffer.len() as u64) as usize;
        let n = context
            .reader
            .read_at(input, offset, &mut buffer[..maximum])
            .map_err(|_| Error::missing("opaque bytes changed/unavailable"))?;
        if n == 0 || n > maximum {
            return Err(Error::invalid("copy_reader", "opaque source ended early"));
        }
        hash.update(&buffer[..n]);
        stream.write(&buffer[..n])?;
        offset += n as u64;
    }
    if hash.finish() != input.sha256.0 {
        return Err(Error::invalid(
            "copy_digest",
            "opaque source digest changed",
        ));
    }
    stream.finish()
}
fn source_disclosure<T>(
    input: &ArtifactRef<'_>,
    output: &Declaration,
    digest: &str,
    emit: impl FnOnce(&Disclosure<'_>) -> Result<T>,
) -> Result<T> {
    let source = Span {
        artifact_id: input.id,
        sha256: input.sha256,
        start: 0,
        end: input.bytes,
    };
    let destination = Span {
        artifact_id: &Id(&output.id),
        sha256: &Digest(digest),
        start: 0,
        end: input.bytes,
    };
    let encoding_digest = regen_core::sha256(b"regen.raw-source/1");
    emit(&Disclosure {
        kind: DisclosureKind::RawSourceCopy,
        source: &source,
        destination: &Selector {
            span: &destination,
            json_pointer: None,
        },
        encoding: &Binding {
            id: &Id("regen.raw-source/1"),
            version: &Version("1.0.0"),
            sha256: &Digest(&encoding_digest),
        },
        purpose: &Text(
            "Explicit raw source representation; source-carrying codec, not evidence that transformed primary alone reconstructs source.",
        ),
        extent: DisclosureExtent::Full,
        required_for_inverse: &Bool(true),
    })
}
fn disclosures(
    context: &InvocationContext<'_>,
    sink: &mut dyn OutputSink,
    config: &Config,
    declarations: &[Declaration],
    outputs: &[ArtifactStorage],
    observations: Option<(&ArtifactStorage, bool)>,
) -> Result<Vec<serde_json::Value>> {
    let implementation = context.invocation.operation.implementation;
    let encoding = Binding {
        id: implementation.adapter_id,
        version: implementation.version,
        sha256: implementation.package_sha256,
    };
    let mut stream = Stream::begin(
        find(declarations, "disclosures")?,
        sink,
        context.invocation.limits.report_bytes,
        context.cancellation,
    )?;
    stream.write(b"[")?;
    let mut first = true;
    let mut records = Vec::new();
    let mut emit = |record: &Disclosure<'_>| -> Result<()> {
        if !first {
            stream.write(b",")?;
        }
        first = false;
        records.push(json_value(record)?);
        stream.json(record)
    };
    for ((file, input), output) in config
        .files
        .iter()
        .zip(context.invocation.inputs)
        .zip(outputs)
    {
        output.with_view(|output|{
            let mut primary=|source:&ArtifactRef<'_>|{
                let source=Span{artifact_id:source.id,sha256:source.sha256,start:0,end:source.bytes};
                let destination=Span{artifact_id:output.id,sha256:output.sha256,start:0,end:output.bytes};
                emit(&Disclosure{kind:DisclosureKind::LexicalOrResidualReconstructionData,source:&source,destination:&Selector{span:&destination,json_pointer:None},encoding:&encoding,purpose:&Text("Conservative unknown source-representation extent within these bound artifacts: normalization may retain original literals/comments. No byte mapping, absence-of-source, output-alone inverse, or usable reconstruction codec is asserted."),extent:DisclosureExtent::Unknown,required_for_inverse:&Bool(false)})
            };
            primary(input)?;
            if context.invocation.operation.profile.id.0=="css-pinned-asset-transform"{
                for plan in config.resources.iter().filter(|p|matches!(p.syntax.as_str(),"scss"|"sass"|"css")){
                    let resource=context.invocation.resources.resources.iter().find(|r|r.logical_id.0==plan.logical_id).ok_or_else(||Error::missing("source disclosure resource"))?;
                    primary(resource.artifact)?;
                }
            }
            Ok(())
        })?;
        if let Some(id) = &file.source_support_id {
            source_disclosure(input, by_id(declarations, id)?, input.sha256.0, &mut emit)?;
        }
    }
    if let Some((observations, known)) = observations {
        observations.with_view(|output|{
            for input in context.invocation.inputs.iter().copied().chain(context.invocation.resources.resources.iter().filter(|r|matches!(r.kind,ResourceKind::Import|ResourceKind::Partial)).filter(|r|config.resources.iter().any(|p|p.logical_id==r.logical_id.0&&p.syntax!="opaque")).map(|r|r.artifact)){
                let source=Span{artifact_id:input.id,sha256:input.sha256,start:0,end:input.bytes};
                let destination=Span{artifact_id:output.id,sha256:output.sha256,start:0,end:output.bytes};
                emit(&Disclosure{kind:DisclosureKind::EncodedSource,source:&source,destination:&Selector{span:&destination,json_pointer:None},encoding:&encoding,purpose:&Text("Pinned parser observation/diagnostic report can carry source/AST representation. Whole-artifact bounds are context, not an invented original-byte mapping. Failed-operation extent is unknown; reports are not authorized inverse input or source-independent oracles."),extent:if known{DisclosureExtent::Partial}else{DisclosureExtent::Unknown},required_for_inverse:&Bool(false)})?;
            }Ok(())
        })?;
    }
    stream.write(b"]")?;
    stream.finish()?;
    Ok(records)
}
fn provenance(
    context: &InvocationContext<'_>,
    sink: &mut dyn OutputSink,
    config: &Config,
    declarations: &[Declaration],
    outputs: &[ArtifactStorage],
    language: Language,
    sources: Option<&SourcePopulation<'_>>,
) -> Result<()> {
    let mut stream = Stream::begin(
        find(declarations, "provenance")?,
        sink,
        context.invocation.limits.report_bytes,
        context.cancellation,
    )?;
    let digest = invocation_digest(context)?;
    stream.write(b"{\"format\":\"regen.provenance/1\",\"invocation_sha256\":")?;
    stream.json(&digest)?;
    stream.write(b",\"edges\":[")?;
    let mut first = true;
    for (index, ((plan, input), output)) in config
        .files
        .iter()
        .zip(context.invocation.inputs)
        .zip(outputs)
        .enumerate()
    {
        for id in [plan.output_id.as_deref(), plan.source_support_id.as_deref()]
            .into_iter()
            .flatten()
        {
            let support = Some(id) == plan.source_support_id.as_deref();
            let metadata = if support {
                Some(by_id(declarations, id)?.view(|d| {
                    ArtifactStorage::from_view(&ArtifactRef {
                        id: d.id,
                        role: d.role,
                        media_type: d.media_type,
                        profile: d.profile,
                        bytes: input.bytes,
                        sha256: input.sha256,
                        display_name: None,
                    })
                })?)
            } else {
                None
            };
            metadata.as_ref().unwrap_or(output).with_view(|output| -> Result<()> {
                let mut emit = |unit: &UnitRef<'_>| -> Result<()> {
                    let full = Span { artifact_id: output.id, sha256: output.sha256, start: 0, end: output.bytes };
                    let destination = KnownLocation {
                        kind: KnownLocationKind,
                        selector: &Selector { span: unit.span.unwrap_or(&full), json_pointer: None },
                        unit: Some(unit),
                    };
                    if !first { stream.write(b",")?; }
                    first = false;
                    stream.write(b"{\"output\":")?;
                    stream.json(&Location::V0(&destination))?;
                    stream.write(b",\"sources\":[")?;
                    let exact = support || language == Language::Copy;
                    if exact {
                        let source_span = Span { artifact_id: input.id, sha256: input.sha256, start: 0, end: input.bytes };
                        let origin = KnownLocation { kind: KnownLocationKind,
                            selector: &Selector { span: &source_span, json_pointer: None }, unit: None };
                        stream.json(&Location::V0(&origin))?;
                    } else {
                        for (index, source) in std::iter::once(*input).chain(
                            context.invocation.resources.resources.iter()
                                .filter(|r| matches!(r.kind, ResourceKind::Import | ResourceKind::Partial))
                                .map(|r| r.artifact),
                        ).enumerate() {
                            if index != 0 { stream.write(b",")?; }
                            stream.json(&Location::V1(&UnknownLocation {
                                kind: UnknownLocationKind, artifact_id: source.id,
                                reason: &Text("Declared source context; actual contribution and precise source-to-output correspondence remain unknown."),
                            }))?;
                        }
                    }
                    stream.write(b"],\"relation\":")?;
                    stream.json(&if exact { ProvenanceEdgeRelation::Copy } else { ProvenanceEdgeRelation::Derived })?;
                    stream.write(b",\"operation\":")?;
                    stream.json(context.invocation.operation)?;
                    stream.write(b",\"reason\":")?;
                    stream.json(&Text("Actual output unit ownership; byte-copy sources are explicit, derived source correspondence remains unknown. No checked semantic mapping."))?;
                    stream.write(b"}")?;
                    Ok(())
                };
                if language == Language::Copy {
                    return opaque_root(output, &mut emit);
                }
                let sources = sources.ok_or_else(|| Error::missing("actual native output population"))?;
                let result = sources.results.get(index)
                    .ok_or_else(|| Error::missing("actual native output observations"))?;
                let events: Vec<_> = result.events.iter().filter(|event| {
                    if support { event_for(event, &plan.path, language) }
                    else { event.artifact.as_deref() == Some("@output") }
                }).collect();
                let output_language = if !support && matches!(language, Language::Scss | Language::Sass) {
                    Language::Css
                } else { language };
                let decoded = if support { None } else { Some(result.decoded_output()?) };
                let bytes = if support {
                    sources.inputs.get(index).ok_or_else(|| Error::missing("captured original support source"))?.as_slice()
                }
                    else { decoded.as_ref().expect("output decoded").as_bytes() };
                emit_units(bytes, output.id.0, output_language, &events,
                    context.invocation.limits, context.cancellation, &mut emit)
            })?;
        }
    }
    stream.write(b"]}")?;
    stream.finish()
}
fn inventory_report(
    context: &InvocationContext<'_>,
    sink: &mut dyn OutputSink,
    config: &Config,
    declarations: &[Declaration],
    outputs: &[ArtifactStorage],
    disclosures: &[serde_json::Value],
) -> Result<()> {
    #[derive(Serialize)]
    struct Entry<'a> {
        input: &'a ArtifactRef<'a>,
        path: &'a str,
        output_id: Option<&'a str>,
        output_path: Option<&'a str>,
        mode: &'a str,
        minify: bool,
        stage_owner: &'a str,
        notices: &'a [String],
        dependencies: &'a [Dependency],
    }
    let mut stream = Stream::begin(
        find(declarations, "asset-inventory")?,
        sink,
        context.invocation.limits.report_bytes,
        context.cancellation,
    )?;
    stream.write(b"{\"format\":\"regen.asset-inventory/1\",\"inputs\":[")?;
    for (index, (plan, input)) in config
        .files
        .iter()
        .zip(context.invocation.inputs)
        .enumerate()
    {
        if index != 0 {
            stream.write(b",")?;
        }
        stream.json(&Entry {
            input,
            path: &plan.path,
            output_id: plan.output_id.as_deref(),
            output_path: plan.output_path.as_deref(),
            mode: &plan.mode,
            minify: plan.minify,
            stage_owner: &plan.stage_owner,
            notices: &plan.notices,
            dependencies: &plan.dependencies,
        })?;
    }
    stream.write(b"],\"outputs\":[")?;
    for (index, output) in outputs.iter().enumerate() {
        if index != 0 {
            stream.write(b",")?;
        }
        output.with_view(|output| stream.json(output))?;
    }
    stream.write(b"],\"inverse_support\":[")?;
    let mut first = true;
    for (plan, input) in config.files.iter().zip(context.invocation.inputs) {
        if let Some(id) = &plan.source_support_id {
            if !first {
                stream.write(b",")?;
            }
            first = false;
            by_id(declarations, id)?.view(|d| {
                stream.json(&ArtifactRef {
                    id: d.id,
                    role: d.role,
                    media_type: d.media_type,
                    profile: d.profile,
                    bytes: input.bytes,
                    sha256: input.sha256,
                    display_name: None,
                })
            })?;
        }
    }
    stream.write(b"],\"resources\":")?;
    stream.json(context.invocation.resources)?;
    stream.write(b"}")?;
    stream.finish()?;
    let mut stream = Stream::begin(
        find(declarations, "output-inventory")?,
        sink,
        context.invocation.limits.report_bytes,
        context.cancellation,
    )?;
    stream.write(b"{\"format\":\"regen.outputs/1\",\"request_id\":")?;
    stream.json(context.invocation.request_id)?;
    stream.write(b",\"entries\":[")?;
    let mut first = true;
    for ((plan, input), output) in config
        .files
        .iter()
        .zip(context.invocation.inputs)
        .zip(outputs)
    {
        if !first {
            stream.write(b",")?;
        }
        first = false;
        let declaration = by_id(
            declarations,
            plan.output_id
                .as_deref()
                .ok_or_else(|| Error::missing("primary inventory identity"))?,
        )?;
        output.with_view(|artifact| {
            stream.json(&OutputEntry {
                artifact,
                kind: if declaration.kind == OutputDeclarationKind::PrimaryRequired {
                    OutputEntryKind::PrimaryRequired
                } else {
                    OutputEntryKind::PrimaryOptional
                },
            })
        })?;
        if let Some(id) = &plan.source_support_id {
            stream.write(b",")?;
            by_id(declarations, id)?.view(|d| {
                stream.json(&OutputEntry {
                    artifact: &ArtifactRef {
                        id: d.id,
                        role: d.role,
                        media_type: d.media_type,
                        profile: d.profile,
                        bytes: input.bytes,
                        sha256: input.sha256,
                        display_name: None,
                    },
                    kind: OutputEntryKind::InverseSupport,
                })
            })?;
        }
    }
    stream.write(b"],\"inverse_mode\":")?;
    stream.json(context.invocation.evaluation.inverse_mode)?;
    stream.write(b",\"disclosure_state\":\"complete\",\"disclosures\":")?;
    stream.json(&disclosures)?;
    stream.write(b",\"source_carrying_codec\":")?;
    stream.json(&disclosures.iter().any(|d| d["extent"] == "full"))?;
    stream.write(b"}")?;
    stream.finish()
}
fn unknown_source(
    input: &ArtifactRef<'_>,
    reason: &str,
    emit: impl FnOnce(&UnitRef<'_>) -> Result<()>,
) -> Result<()> {
    let mut hash = regen_core::StreamHasher::new();
    hash.update(b"regen.asset-unknown/1");
    hash.update(input.id.0.as_bytes());
    hash.update(input.sha256.0.as_bytes());
    let id = format!("u-{}", hash.finish());
    let path = [Text("unknown-original-grammar"), Text(reason)];
    let refs = [&path[0], &path[1]];
    let span = Span {
        artifact_id: input.id,
        sha256: input.sha256,
        start: 0,
        end: input.bytes,
    };
    emit(&UnitRef {
        id: &Id(&id),
        universe: &Universe::Syntax,
        universe_version: &Version("1.0.0"),
        span: Some(&span),
        occurrence: &Count(0),
        path: &refs,
    })
}
fn intrinsic_css_url(import: &Import) -> bool {
    import.language == Some(Language::Css)
        && import.decoded_request().is_ok_and(|request| {
            request.starts_with('#')
                || request.is_empty()
                || request
                    .get(..5)
                    .is_some_and(|s| s.eq_ignore_ascii_case("data:"))
        })
}
fn json_value(value: &impl Serialize) -> Result<serde_json::Value> {
    serde_json::to_value(value).map_err(|e| Error::invalid("asset_report", e.to_string()))
}
fn invocation_digest(context: &InvocationContext<'_>) -> Result<String> {
    struct Writer<'a> {
        hash: regen_core::StreamHasher,
        cancel: &'a dyn Cancellation,
    }
    impl std::io::Write for Writer<'_> {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if self.cancel.is_cancelled() {
                return Err(std::io::Error::other("invocation evidence grace expired"));
            }
            self.hash.update(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut writer = Writer {
        hash: regen_core::StreamHasher::new(),
        cancel: context.cancellation,
    };
    serde_json::to_writer(&mut writer, context.invocation).map_err(|e| {
        if context.cancellation.is_cancelled() {
            Error::new(
                Disposition::Cancelled,
                "evidence_grace",
                "invocation evidence identity grace expired",
            )
        } else {
            Error::invalid("invocation_binding", e.to_string())
        }
    })?;
    Ok(writer.hash.finish())
}
fn observation_report<'a>(
    context: &InvocationContext<'_>,
    sink: &mut dyn OutputSink,
    declarations: &[Declaration],
    disposition: Disposition,
    error: Option<&Error>,
    results: impl IntoIterator<Item = &'a NativeResult>,
    execution: Option<&[u8]>,
) -> Result<ArtifactStorage> {
    let digest = invocation_digest(context)?;
    let mut report = Stream::begin(
        find(declarations, "parser-observations")?,
        sink,
        context.invocation.limits.report_bytes,
        context.cancellation,
    )?
    .capture();
    report.write(b"{\"format\":\"regen.asset-observations/1\",\"invocation_sha256\":")?;
    report.json(&digest)?;
    report.write(b",\"disposition\":")?;
    report.json(&disposition)?;
    report.write(b",\"failure\":")?;
    report.json(&error.map(
        |e| serde_json::json!({"code":e.code,"message":e.message,"disposition":e.disposition}),
    ))?;
    report.write(b",\"results\":[")?;
    let mut first = true;
    for result in results {
        if !first {
            report.write(b",")?;
        }
        first = false;
        report.json(result)?;
    }
    report.write(b"],\"execution\":")?;
    if let Some(execution) = execution {
        report.write(execution)?;
    } else {
        report.write(b"null")?;
    }
    report.write(b"}")?;
    report.finish_artifact(find(declarations, "parser-observations")?)
}

// Source payload and its exact typed container slots are admitted before any
// capture-vector allocation. Native heap payload has its own cumulative pool.
fn capture_admission(
    inputs: usize,
    resources: usize,
    source_bytes: u64,
    maximum: u64,
) -> Result<()> {
    use std::mem::size_of;
    let input_slot = size_of::<Vec<u8>>() + size_of::<NativeResult>();
    let resource_slot =
        size_of::<Vec<u8>>() + size_of::<NativeResource<'_>>() + size_of::<Option<NativeResult>>();
    inputs
        .checked_mul(input_slot)
        .and_then(|n| {
            resources
                .checked_mul(resource_slot)
                .and_then(|r| n.checked_add(r))
        })
        .and_then(|n| (n as u64).checked_add(source_bytes))
        .filter(|n| *n <= maximum)
        .ok_or_else(|| Error::limit("native source/result capture storage"))?;
    Ok(())
}
fn captured_vec<T>(count: usize) -> Result<Vec<T>> {
    let mut result = Vec::new();
    result
        .try_reserve_exact(count)
        .map_err(|_| Error::limit("native capture allocation"))?;
    Ok(result)
}

#[cfg(test)]
mod retention_tests {
    use super::*;
    #[test]
    fn source_result_slots_are_admitted_before_capture() {
        let bytes = (std::mem::size_of::<Vec<u8>>() + std::mem::size_of::<NativeResult>()) as u64;
        assert!(capture_admission(1, 0, 3, bytes + 3).is_ok());
        assert_eq!(
            capture_admission(1, 0, 3, bytes + 2)
                .unwrap_err()
                .disposition,
            Disposition::LimitExceeded
        );
        assert_eq!(
            capture_admission(usize::MAX, usize::MAX, u64::MAX, u64::MAX)
                .unwrap_err()
                .code,
            "limit_exceeded"
        );
    }
}
