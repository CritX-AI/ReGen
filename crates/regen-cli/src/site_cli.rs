// SPDX-License-Identifier: Apache-2.0
//! First-use controls over the existing site provider and ordinary build/install path.
use super::*;

pub(super) fn run(args: &Args, limits: &Limits) -> Result<(serde_json::Value, u8)> {
    let level = resolve(args, None)?;
    run_resolved(args, limits, level, None)
}

pub(super) fn resolve(args: &Args, project: Option<&str>) -> Result<regen_core::evidence::Level> {
    refuse_mode(args)?;
    regen_core::evidence::Level::resolve(
        args.values.get("--evidence").map(String::as_str),
        std::env::var_os(regen_core::evidence::ENVIRONMENT).as_deref(),
        project,
    )
}

pub(super) fn refuse_mode(args: &Args) -> Result<()> {
    if let Some(name) = args.values.get("--mode") {
        if args.command == "preview" {
            return Err(Error::invalid(
                "removed_option",
                "remove --mode from preview; preview does not produce a record",
            ));
        }
        let replacement = if name == "quick" {
            "--evidence none"
        } else {
            "--evidence complete"
        };
        return Err(Error::invalid(
            "removed_option",
            format!("--mode {name} was removed; use {replacement}"),
        ));
    }
    Ok(())
}

pub(super) fn run_resolved(
    args: &Args,
    limits: &Limits,
    level: regen_core::evidence::Level,
    project: Option<&project_cli::ProjectBinding>,
) -> Result<(serde_json::Value, u8)> {
    args.allowed(
        &[
            "--root",
            "--config",
            "--output",
            "--request",
            "--capacity",
            "--evidence",
            "--verify",
        ],
        true,
    )?;
    let output = args.get("--output")?;
    args.get("--config")?;
    if args
        .values
        .get("--request")
        .is_some_and(|id| !regen_core::valid_id(id))
    {
        return Err(Error::invalid("usage", "--request requires a valid ID"));
    }
    args.protect_inputs(output, Some(args.root_path()))?;
    #[cfg(not(feature = "site"))]
    {
        let _ = (limits, level, project);
        Err(Error::new(
            Disposition::Unsupported,
            "site_unavailable",
            "site requires an explicitly site-enabled binary; rebuild regen-cli with --features site",
        ))
    }
    #[cfg(feature = "site")]
    enabled::delivery::run(args, limits, level, project)
}

/// `--capacity bounded|large`; absent selects the command's own default:
/// bounded for site commands, large for documentation source catalogs.
pub(crate) fn capacity_limits(
    args: &Args,
    default: regen_core::capacity::SiteCapacity,
) -> Result<Limits> {
    Ok(args
        .values
        .get("--capacity")
        .map_or(Ok(default), |name| {
            regen_core::capacity::SiteCapacity::from_name(name)
        })?
        .limits())
}

#[cfg(feature = "site")]
pub(crate) mod enabled {
    use super::*;
    use regen_core::{
        ArtifactStorage, BindingStorage, BorrowedReader, BoundedBytes, CommonContract,
        site_accounting,
    };
    use regen_render::{
        provider,
        site::{self, Config, Resource, ResourceKind, provider::SiteProvider},
    };
    use serde_json::{Value, json};
    use std::borrow::Cow;

    pub(crate) const INTERNAL: &str = "regen-cli-controls/";
    pub(crate) fn encode(value: &Value, limits: &Limits) -> Result<Vec<u8>> {
        encode_within(value, limits.control_bytes.min(limits.memory_bytes / 8))
    }
    fn encode_within(value: &impl serde::Serialize, maximum: u64) -> Result<Vec<u8>> {
        let mut bytes = BoundedBytes::new(maximum);
        serde_json::to_writer(&mut bytes, value).map_err(|e| {
            Error::limit(format!(
                "site control or plan exceeds {maximum} bytes: {e}; shorten or split the site"
            ))
        })?;
        Ok(bytes.into_bytes())
    }
    pub(crate) fn admit_report(value: &Value, limits: &Limits) -> Result<()> {
        struct Counter {
            bytes: u64,
            maximum: u64,
        }
        impl io::Write for Counter {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                self.bytes = self.bytes.saturating_add(bytes.len() as u64);
                if self.bytes > self.maximum {
                    return Err(io::Error::other("site CLI report bytes"));
                }
                Ok(bytes.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let mut counter = Counter {
            bytes: 0,
            maximum: limits
                .report_bytes
                .min(regen_core::capacity::product_bytes(limits)),
        };
        serde_json::to_writer(&mut counter, value).map_err(|error| {
            Error::limit(format!(
                "report_bytes: observed {} bytes; allowed {} bytes ({error}); reduce the report size",
                counter.bytes, counter.maximum,
            ))
        })
    }
    pub(crate) fn binding(id: &str, bytes: &[u8]) -> Result<BindingStorage> {
        BindingStorage::new(id, "1.0.0", sha256(bytes))
    }
    pub(crate) fn profile(id: &str) -> Result<BindingStorage> {
        BindingStorage::new(id, "1.0.0", build::PROFILES_SHA256)
    }
    pub(crate) struct Captured<'a> {
        pub(crate) name: String,
        pub(crate) kind: ResourceKind,
        pub(crate) artifact: ArtifactStorage,
        bytes: Cow<'a, [u8]>,
    }
    pub(crate) struct CaptureMetadata<'a> {
        pub(crate) id: &'a str,
        pub(crate) role: &'a str,
        pub(crate) media: &'a str,
        pub(crate) profile: BindingStorage,
    }
    #[derive(Default)]
    pub(crate) struct Controls<'a> {
        pub(crate) blobs: Vec<Captured<'a>>,
        total: u64,
    }
    impl<'a> Controls<'a> {
        pub(crate) fn maximum(&self, limits: &Limits) -> Result<u64> {
            site_accounting::captured_source_bytes(limits)
                .checked_sub(self.total)
                .ok_or_else(|| Error::limit("site CLI captured closure"))
        }
        pub(crate) fn add(
            &mut self,
            name: &str,
            kind: ResourceKind,
            metadata: CaptureMetadata<'_>,
            bytes: impl Into<Cow<'a, [u8]>>,
            limits: &Limits,
        ) -> Result<Value> {
            let artifact = self.store(name, kind, metadata, bytes, limits)?;
            serde_json::to_value(artifact)
                .map_err(|e| Error::invalid("site_controls", e.to_string()))
        }
        fn store(
            &mut self,
            name: &str,
            kind: ResourceKind,
            metadata: CaptureMetadata<'_>,
            bytes: impl Into<Cow<'a, [u8]>>,
            limits: &Limits,
        ) -> Result<&ArtifactStorage> {
            let bytes = bytes.into();
            // Count source metadata alongside its bytes, not an assumed page count.
            let strings = name.len()
                + metadata.id.len()
                + metadata.role.len()
                + metadata.media.len()
                + metadata.profile.id().len()
                + metadata.profile.version().len()
                + metadata.profile.digest().len()
                + 64;
            let charge =
                (bytes.len() as u64).saturating_add(site_accounting::payload_handle_charge(
                    (size_of::<Captured<'_>>() + 2 * size_of::<usize>()) as u64,
                    strings as u64,
                ));
            let observed = self.total.saturating_add(charge);
            let maximum = site_accounting::captured_source_bytes(limits);
            if observed > maximum || bytes.len() as u64 > limits.stream_bytes {
                return Err(Error::limit(format!(
                    "site CLI captured sources: {name} has {} bytes (stream_bytes allows {}); capture would retain {observed} bytes, allowed {maximum}; reduce source bytes or split the site; {}",
                    bytes.len(),
                    limits.stream_bytes,
                    regen_core::capacity::admitting(limits, |l| observed
                        <= site_accounting::captured_source_bytes(l)
                        && bytes.len() as u64 <= l.stream_bytes),
                )));
            }
            site_accounting::admit_count(
                "captured site sources and controls",
                self.blobs.len() as u64 + 1,
                limits,
                |l| l.resources.min(l.artifacts),
            )?;
            let artifact = ArtifactStorage::capture(
                metadata.id,
                metadata.role,
                metadata.media,
                metadata.profile,
                &bytes,
            )?;
            self.total = observed;
            let captured = self.blobs.push_mut(Captured {
                name: name.into(),
                kind,
                artifact,
                bytes,
            });
            Ok(&captured.artifact)
        }
        fn resource_views(&self) -> Vec<Resource<'_>> {
            self.blobs
                .iter()
                .map(|b| Resource {
                    name: &b.name,
                    kind: b.kind,
                    artifact: &b.artifact,
                    bytes: &b.bytes,
                })
                .collect()
        }
        pub(crate) fn reader(&self) -> Result<BorrowedReader<'_>> {
            let mut reader = BorrowedReader::default();
            for blob in &self.blobs {
                reader.insert(&blob.artifact, &blob.bytes)?;
            }
            Ok(reader)
        }
        pub(crate) fn control(
            &mut self,
            name: &str,
            role: &str,
            profile: BindingStorage,
            bytes: impl Into<Cow<'a, [u8]>>,
            limits: &Limits,
        ) -> Result<Value> {
            self.add(
                &format!("{INTERNAL}{name}.json"),
                ResourceKind::Data,
                CaptureMetadata {
                    id: &format!("cli-{name}"),
                    role,
                    media: "application/json",
                    profile,
                },
                bytes,
                limits,
            )
        }
    }
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Use {
        Data,
        Template,
        Asset(&'static str),
        Original,
        Inventory,
    }
    fn select(
        selected: &mut BTreeMap<String, Use>,
        name: &str,
        usage: Use,
        limits: &Limits,
    ) -> Result<()> {
        if !regen_core::portable_path(name) || name.to_ascii_lowercase().starts_with(INTERNAL) {
            return Err(Error::invalid(
                "site_resource",
                format!("unsafe or reserved logical resource name {name:?}"),
            ));
        }
        if let Some(previous) = selected.get(name) {
            if *previous != usage {
                return Err(Error::invalid(
                    "site_resource_conflict",
                    format!("conflicting kinds/media for site resource {name}"),
                ));
            }
        } else {
            site_accounting::admit_count(
                "selected site resources",
                selected.len() as u64 + 1,
                limits,
                |l| l.resources,
            )?;
            selected.insert(name.into(), usage);
        }
        Ok(())
    }
    pub(crate) fn asset_media(destination: &str) -> &'static str {
        if let Some(media) = site::extension_media_type(destination) {
            return media;
        }
        match destination
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "webp" => "image/webp",
            "gif" => "image/gif",
            "avif" => "image/avif",
            "ico" => "image/x-icon",
            "woff" => "font/woff",
            "woff2" => "font/woff2",
            "ttf" => "font/ttf",
            "otf" => "font/otf",
            "pdf" => "application/pdf",
            "wasm" => "application/wasm",
            "zip" => "application/zip",
            "mp4" => "video/mp4",
            "webm" => "video/webm",
            _ => "application/octet-stream",
        }
    }
    pub(crate) fn resource(name: &str, artifact: Value, kind: &str) -> Value {
        json!({"logical_id":name,"artifact":artifact,"kind":kind,"base":null})
    }
    pub(crate) fn operation(
        implementation: &Value,
        name: &str,
        profile: &BindingStorage,
        config: &Value,
        schema: &BindingStorage,
    ) -> Value {
        json!({"implementation":implementation,"operation":name,"profile":profile,"config":{"artifact":config,"schema":schema}})
    }
    /// Two common contracts, five auxiliary schemas and profiles; configuration,
    /// three parser configurations with validators, evidence and policy selections,
    /// and one output-declaration table.
    const FIXED_CONTROLS: u64 = 8 + 1 + 3 + 3 + 1 + 1 + 1;
    pub(crate) fn admit_closure(sources: usize, limits: &Limits) -> Result<()> {
        let sources = sources as u64;
        site_accounting::admit_count(
            "captured site sources",
            sources,
            limits,
            site_accounting::source_count,
        )?;
        let allowed = |l: &Limits| l.resources.min(l.artifacts);
        let required = sources + FIXED_CONTROLS;
        if required > allowed(limits) {
            return Err(site_accounting::limit_error(
                &format!(
                    "captured site resources ({sources} sources and {FIXED_CONTROLS} controls)"
                ),
                required,
                allowed(limits),
                limits,
                |l| required <= allowed(l),
            ));
        }
        Ok(())
    }

    #[test]
    fn source_budget_excludes_copies_and_names_the_working_capacity() -> Result<()> {
        let limits = regen_core::capacity::SiteCapacity::BoundedV2.limits();
        admit_closure(65_536, &limits)?;
        let Err(error) = admit_closure(65_537, &limits) else {
            return Err(Error::invalid(
                "test",
                "one captured source over capacity was admitted",
            ));
        };
        for part in [
            "captured site sources",
            "observed 65537",
            "allowed 65536",
            "--capacity large",
        ] {
            assert!(error.message.contains(part), "{error}");
        }
        Ok(())
    }
    fn configuration(profile: BindingStorage) -> CaptureMetadata<'static> {
        CaptureMetadata {
            id: "site-configuration",
            role: "configuration",
            media: "application/json",
            profile,
        }
    }
    fn prepare<'a>(
        controls: &mut Controls<'a>,
        config: &Config,
        config_bytes: Cow<'a, [u8]>,
        implementation: &Value,
        generation: &site::Generation,
        (evidence, preview): (regen_core::evidence::Level, bool),
        copies: Option<&site::Copies<'_>>,
    ) -> Result<Vec<u8>> {
        use regen_core::contracts::ResourceKind as Kind;
        let limits = &generation.limits;
        let outputs =
            site::plan_outputs_copied(config, &controls.resource_views(), generation, copies)?;
        admit_closure(controls.blobs.len(), limits)?;
        let common = CommonContract::V2.binding()?;
        let config_profile = binding(site::CONFIG_ID, site::CONFIG_SCHEMA)?;
        let parser_profile = binding("urn:regen:render:config:1", provider::CONFIG_SCHEMA)?;
        // The node's resources in plan order: logical name, captured blob, kind.
        let mut entries: Vec<(String, usize, Kind)> = controls
            .blobs
            .iter()
            .enumerate()
            .map(|(index, blob)| {
                (
                    blob.name.clone(),
                    index,
                    if blob.kind == ResourceKind::Template {
                        Kind::Template
                    } else {
                        Kind::Data
                    },
                )
            })
            .collect();
        let control = |controls: &mut Controls<'_>,
                       entries: &mut Vec<(String, usize, Kind)>,
                       name: &str,
                       role: &str,
                       profile: BindingStorage,
                       bytes: Vec<u8>,
                       kind: Kind|
         -> Result<Value> {
            let artifact = controls.control(name, role, profile, bytes, limits)?;
            entries.push((
                format!("{INTERNAL}{name}.json"),
                controls.blobs.len() - 1,
                kind,
            ));
            Ok(artifact)
        };
        for (index, (id, version, bytes)) in [
            (
                CommonContract::V2.id(),
                CommonContract::V2.version(),
                CommonContract::V2.bytes(),
            ),
            (
                CommonContract::V1.id(),
                CommonContract::V1.version(),
                CommonContract::V1.bytes(),
            ),
            ("regen.profiles/1", "1.0.0", regen_core::PROFILES_BYTES),
            (site::CONFIG_ID, "1.0.0", site::CONFIG_SCHEMA),
            (site::RESULT_ID, "1.0.0", site::RESULT_SCHEMA),
            (
                "urn:regen:site:static-inventory:1",
                "1.0.0",
                site::STATIC_INVENTORY_SCHEMA,
            ),
            (
                "urn:regen:render:config:1",
                "1.0.0",
                provider::CONFIG_SCHEMA,
            ),
            (
                "urn:regen:render:results:1",
                "1.0.0",
                provider::RESULT_SCHEMA,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            control(
                controls,
                &mut entries,
                &format!("schema-{index}"),
                "schema",
                BindingStorage::new(id, version, sha256(bytes))?,
                bytes.to_vec(),
                Kind::Schema,
            )?;
        }
        let config_artifact = controls.add(
            "site-configuration.json",
            ResourceKind::Data,
            configuration(config_profile.clone()),
            config_bytes,
            limits,
        )?;
        let mut parsers = Vec::new();
        for (index, profile) in [
            profile("json-rfc8259-unique-utf8")?,
            profile("html-pinned-tree-construction")?,
            profile("asset-inventory-and-opaque-copy")?,
        ]
        .into_iter()
        .enumerate()
        {
            let bytes = encode(
                &json!({"format":"regen.parse-config/1","profile":profile,"mode":"strict",
                "frontmatter":"none","unicode":"scalar_exact","lossless_source":"not_requested"}),
                limits,
            )?;
            let artifact = control(
                controls,
                &mut entries,
                &format!("parse-{index}"),
                "configuration",
                parser_profile.clone(),
                bytes,
                Kind::Data,
            )?;
            let parser = operation(
                implementation,
                "parse",
                &profile,
                &artifact,
                &parser_profile,
            );
            control(
                controls,
                &mut entries,
                &format!("validator-{index}"),
                "format-validator",
                common.clone(),
                encode(&parser, limits)?,
                Kind::Data,
            )?;
            parsers.push(parser);
        }
        control(
            controls,
            &mut entries,
            "evidence",
            if preview {
                "site-preview"
            } else {
                "site-evidence"
            },
            profile("json-rfc8259-unique-utf8")?,
            encode(&json!(evidence.name), limits)?,
            Kind::Data,
        )?;
        let policy = json!({"dimensions":["format_validity"],
            "equivalence":{"id":{"id":"site-exact-payload","version":"1.0.0","sha256":build::PROFILES_SHA256},
                "object_order":"significant","number":"exact_spelling","negative_zero":"distinct","nan":"unsupported",
                "unicode":"scalar_exact","absence":"distinct_from_null","record_order":"significant","multiplicity":"preserved",
                "trivia":"significant","datetime":"typed_components","allowed_losses":[]},
            "inverse_mode":"primary_output_only","inverse":null,"comparator":null,"extractor":parsers[0],
            "expected_relation":null,"isolation":"trusted_in_process","payload_disclosure_required":false});
        control(
            controls,
            &mut entries,
            "policy",
            "evaluation-policy",
            common.clone(),
            encode(&policy, limits)?,
            Kind::Data,
        )?;
        let mut expected = Vec::new();
        let mut destinations = Vec::new();
        let maximum = limits
            .output_bytes
            .min(limits.stream_bytes)
            .min(regen_core::capacity::product_bytes(limits));
        // Every output is declared in one table, one declaration per line.
        let mut table = Vec::new();
        for output in &outputs {
            let kind = if output.report {
                "report"
            } else {
                "primary_required"
            };
            let declaration = json!({"id":output.id,"role":output.id,"media_type":output.media_type,
                "profile":output.profile,"kind":kind,"maximum_bytes":maximum});
            serde_json::to_writer(&mut table, &declaration)
                .map_err(|e| Error::invalid("site_controls", e.to_string()))?;
            table.push(b'\n');
            expected.push(json!({"role":output.id,"kind":kind,"minimum":1,"maximum":1,
                "media_profiles":[{"media_type":output.media_type,"profile":output.profile}]}));
            destinations.push(json!({"artifact_id":output.id,"relative_path":output.destination}));
        }
        if table.len() as u64 > build::declaration_table_bytes(limits) {
            return Err(Error::limit(format!(
                "site output declaration table for {} outputs: observed {} bytes, allowed {} bytes; reduce declarations or split the site",
                outputs.len(),
                table.len(),
                build::declaration_table_bytes(limits),
            )));
        }
        let name = format!("{INTERNAL}declarations.jsonl");
        controls.store(
            &name,
            ResourceKind::Data,
            CaptureMetadata {
                id: "cli-declarations",
                role: build::OUTPUT_DECLARATION_TABLE_ROLE,
                media: build::OUTPUT_DECLARATION_TABLE_MEDIA,
                profile: common.clone(),
            },
            table,
            limits,
        )?;
        entries.push((name, controls.blobs.len() - 1, Kind::Data));
        // The closure digest of the typed resources, as the host recomputes it.
        let blob = |index: usize| {
            controls
                .blobs
                .get(index)
                .ok_or_else(|| Error::missing("site plan resource"))
        };
        let artifacts = entries
            .iter()
            .map(|(_, index, _)| blob(*index).map(|b| &b.artifact))
            .collect::<Result<Vec<_>>>()?;
        let closure = regen_core::with_artifact_views(&artifacts, |views| {
            use regen_core::contracts::{
                Digest, Path as LogicalPath, Resource as PlanResource, ResourceSet,
                ResourceSetFormat, ResourceSetResolution,
            };
            let paths: Vec<_> = entries
                .iter()
                .map(|(name, _, _)| LogicalPath(name))
                .collect();
            let records: Vec<_> = views
                .iter()
                .zip(&paths)
                .zip(&entries)
                .map(|((artifact, logical_id), (_, _, kind))| PlanResource {
                    logical_id,
                    artifact,
                    kind: *kind,
                    base: None,
                })
                .collect();
            let refs: Vec<_> = records.iter().collect();
            let unset = "0".repeat(64);
            build::resource_closure_sha256(&ResourceSet {
                format: ResourceSetFormat,
                resolution: ResourceSetResolution,
                resources: &refs,
                closure_sha256: &Digest(&unset),
            })
        })?;
        let mut resources = Vec::with_capacity(entries.len());
        for (name, index, kind) in &entries {
            let artifact = serde_json::to_value(&blob(*index)?.artifact)
                .map_err(|e| Error::invalid("site_controls", e.to_string()))?;
            resources.push(resource(
                name,
                artifact,
                match kind {
                    Kind::Template => "template",
                    Kind::Schema => "schema",
                    _ => "data",
                },
            ));
        }
        let plan = json!({"format":"regen.build-plan/1","inputs":[],"nodes":[{"id":"site","kind":"adapter",
            "operation":operation(implementation,"render",&site::profile()?,&config_artifact,&config_profile),"inputs":[],
            "resources":{"format":"regen.resources/1","resolution":"portable-relative-exact/1","resources":resources,"closure_sha256":closure},
            "outputs":expected,"depends_on":[]}],"destinations":destinations,"limits":limits});
        encode_within(&plan, site_accounting::plan_bytes(limits))
    }
    #[cfg(test)]
    mod conformance;
    #[cfg(test)]
    mod installation_tests;

    #[cfg(test)]
    struct ObservedSiteProvider<'a, 'p> {
        provider: &'p SiteProvider<'a>,
        capture_error: std::cell::Cell<Option<Error>>,
    }

    #[cfg(test)]
    impl regen_core::OperationProvider for ObservedSiteProvider<'_, '_> {
        fn descriptor(&self) -> &regen_core::contracts::AdapterDescriptor<'_> {
            regen_core::OperationProvider::descriptor(self.provider)
        }

        fn invoke(
            &self,
            context: &regen_core::InvocationContext<'_>,
            sink: &mut dyn regen_core::OutputSink,
        ) -> Disposition {
            if *context.invocation.operation.operation == regen_core::contracts::Operation::Render
                && let Err(error) = conformance::invocation(context.invocation)
            {
                let disposition = error.disposition;
                self.capture_error.set(Some(error));
                return disposition;
            }
            if *context.invocation.operation.operation == regen_core::contracts::Operation::Render
                && conformance::probing_sink_open_streams()
            {
                let mut probing = conformance::ProbingSink::new(sink);
                let disposition =
                    regen_core::OperationProvider::invoke(self.provider, context, &mut probing);
                probing.record();
                return disposition;
            }
            regen_core::OperationProvider::invoke(self.provider, context, sink)
        }
    }
    pub(crate) mod copying;
    pub(crate) mod delivery;

    pub(crate) struct Renderer {
        package: build::PackageIdentity,
        baseline_descriptor: Vec<u8>,
        runtime: Vec<u8>,
    }
    impl Renderer {
        pub(crate) fn package_sha256(&self) -> &str {
            self.package.sha256()
        }
        pub(crate) fn new(limits: &Limits) -> Result<Self> {
            let package = build::host::observe_running_package(limits.stream_bytes)
                .map_err(|e| project_cli::hint(e, "stream_bytes"))?;
            let baseline_descriptor = build::json::with_descriptor(&package, |d| {
                build::descriptor_json(d, limits.control_bytes)
            })?;
            let runtime = encode(
                &json!({"compiled_package_sha256":package.sha256(),"runtime_custody":"not_independently_qualified","isolation":"trusted_in_process"}),
                limits,
            )?;
            Ok(Self {
                package,
                baseline_descriptor,
                runtime,
            })
        }
    }
    struct Inputs<'a> {
        config_bytes: Cow<'a, [u8]>,
        config: Config,
        selected: BTreeMap<String, Use>,
        controls: Controls<'a>,
    }
    fn selection(config: &Config, args: &Args, limits: &Limits) -> Result<BTreeMap<String, Use>> {
        let mut selected = BTreeMap::new();
        select(&mut selected, &config.shared, Use::Data, limits)?;
        for language in &config.languages {
            select(&mut selected, &language.data, Use::Data, limits)?;
        }
        for page in &config.pages {
            select(&mut selected, &page.data, Use::Data, limits)?;
            select(&mut selected, &page.template, Use::Template, limits)?;
        }
        if let Some(name) = &config.root_context {
            select(&mut selected, name, Use::Data, limits)?;
        }
        if let Some(name) = &config.static_inventory {
            select(&mut selected, name, Use::Inventory, limits)?;
        }
        for asset in &config.assets {
            select(
                &mut selected,
                &asset.resource,
                Use::Asset(asset_media(&asset.destination)),
                limits,
            )?;
        }
        for file in &config.files {
            select(
                &mut selected,
                &file.resource,
                Use::Asset(asset_media(&file.destination)),
                limits,
            )?;
        }
        for original in &config.adapted_origins {
            select(&mut selected, &original.source, Use::Original, limits)?;
        }
        // Originals go through the copy host, not the template payload store.
        // Preserve another declared use if this resource is also installed.
        for name in config.images.iter().flat_map(|recipe| &recipe.originals) {
            if !selected.contains_key(name) {
                select(&mut selected, name, Use::Asset(asset_media(name)), limits)?;
            }
        }
        for name in args.sources.keys() {
            if !selected.contains_key(name) {
                select(&mut selected, name, Use::Template, limits)?;
            }
        }
        Ok(selected)
    }
    pub(crate) fn source_path(args: &Args, name: &str) -> Result<String> {
        let parent = args
            .get("--config")?
            .rsplit_once('/')
            .map_or("", |(p, _)| p);
        Ok(args.sources.get(name).cloned().unwrap_or_else(|| {
            if parent.is_empty() {
                name.to_owned()
            } else {
                format!("{parent}/{name}")
            }
        }))
    }
    /// Classify logical uses before resolving physical aliases: one file may be
    /// both a parsed input and a download.
    #[cfg(feature = "watch")]
    pub(crate) fn watch_sources(
        args: &Args,
        host: &HostRoot,
        limits: &Limits,
    ) -> Result<(Vec<String>, Vec<String>, components::Bindings)> {
        use std::collections::BTreeSet;

        let config_path = args.get("--config")?;
        let bytes = host.capture(config_path, site_accounting::configuration_bytes(limits))?;
        let mut config = Config::decode(&bytes, limits, &NeverCancel)?;
        let components = components::Plan::site(args, host, &mut config, limits, true)?;
        let mut parsed = BTreeSet::from([config_path.to_owned()]);
        let mut copied = BTreeSet::new();
        for (name, usage) in selection(&config, args, limits)? {
            if components.templates.contains_key(&name)
                || (components.assets.contains_key(&name) && name.starts_with("libraries/"))
            {
                continue;
            }
            let paths = if matches!(usage, Use::Asset(_)) {
                &mut copied
            } else {
                &mut parsed
            };
            paths.insert(source_path(args, &name)?);
        }
        simple::protect_sources(
            Some(args.root_path()),
            args.get("--output")?,
            parsed.iter().chain(&copied).map(String::as_str),
        )?;
        Ok((
            parsed.into_iter().collect(),
            copied.into_iter().collect(),
            components.bindings,
        ))
    }
    pub(crate) fn preview_paths(
        args: &Args,
        host: &HostRoot,
        limits: &Limits,
    ) -> Result<Vec<String>> {
        // Assets and exact files are copied by the build, so their bytes are not
        // read here; their places are planned with stand-in bindings.
        let bytes = host.capture(
            args.get("--config")?,
            site_accounting::configuration_bytes(limits),
        )?;
        let mut config = Config::decode(&bytes, limits, &NeverCancel)?;
        let components = components::Plan::site(args, host, &mut config, limits, false)?;
        let inputs = capture_copied(
            args,
            args.get("--output")?,
            limits,
            &NeverCancel,
            |path, max| host.capture(path, max).map(Cow::Owned),
            true,
            &components,
        )?;
        let config = &inputs.config;
        let mounted = |destination: &str| {
            if config.mount.is_empty() {
                destination.to_owned()
            } else {
                format!("{}/{destination}", config.mount)
            }
        };
        let stand_in = |resource: &str, destination: &str| site::CopiedFile {
            resource: resource.into(),
            destination: mounted(destination),
            media_type: asset_media(destination).into(),
            length: 0,
            sha256: sha256(b""),
        };
        let markup = |_: &site::CopiedFile, _: u64| -> Result<Vec<u8>> { Ok(Vec::new()) };
        let digest = (config.asset_addresses == site::AssetAddresses::Content).then(|| {
            let empty = sha256(b"");
            let entries = config
                .assets
                .iter()
                .map(|asset| (asset.destination.as_str(), 0, empty.as_str()))
                .collect::<Vec<_>>();
            site::asset_group_digest(&entries)
        });
        let copies = site::Copies {
            assets: config
                .assets
                .iter()
                .map(|a| {
                    stand_in(
                        &a.resource,
                        &site::addressed(&a.destination, digest.as_deref()),
                    )
                })
                .collect(),
            files: config
                .files
                .iter()
                .map(|f| stand_in(&f.resource, &f.destination))
                .collect(),
            asset_root: mounted(&site::addressed("assets/", digest.as_deref())),
            images: BTreeMap::new(),
            markup: &markup,
            whitespace_guard: None,
        };
        site::plan_outputs_copied(
            config,
            &inputs.controls.resource_views(),
            &site::Generation::site(limits, false).with_hosted_sitemap(),
            Some(&copies),
        )?;
        let mut paths = vec![args.get("--config")?.to_owned()];
        for name in inputs.selected.keys() {
            if components.templates.contains_key(name) || components.assets.contains_key(name) {
                continue;
            }
            paths.push(source_path(args, name)?);
        }
        Ok(paths)
    }
    /// Read a site's configuration and parsed sources; with `copied`, assets and
    /// exact files are not read: the host copies them through its byte path.
    fn capture_copied<'a>(
        args: &Args,
        output: &str,
        limits: &Limits,
        cancellation: &dyn regen_core::Cancellation,
        mut read: impl FnMut(&str, u64) -> Result<Cow<'a, [u8]>>,
        copied: bool,
        components: &'a components::Plan,
    ) -> Result<Inputs<'a>> {
        let mut read = |path: &str, maximum| {
            if delivery::private_path(path) {
                return Err(Error::invalid(
                    "site_resource",
                    "private .regen state is not a site resource",
                ));
            }
            read(path, maximum)
        };
        let config_bytes = if let Some(bytes) = &components.config {
            Cow::Borrowed(bytes.as_slice())
        } else {
            read(
                args.get("--config")?,
                site_accounting::configuration_bytes(limits),
            )?
        };
        let config = Config::decode(&config_bytes, limits, cancellation)?;
        let mut selected = selection(&config, args, limits)?;
        for name in components.templates.keys() {
            select(&mut selected, name, Use::Template, limits)?;
        }
        // A copied asset or exact file is not a captured input; pages are
        // declared in one table, copies nowhere.
        let captured = selected
            .values()
            .filter(|usage| !copied || !matches!(usage, Use::Asset(_)))
            .count();
        admit_closure(captured, limits)?;
        let mut controls = Controls::default();
        // Account for config while capturing resources; its exact bytes are
        // installed as a control below.
        for (name, usage) in &selected {
            if copied && matches!(usage, Use::Asset(_)) {
                continue;
            }
            let path = source_path(args, name)?;
            simple::protect_sources(None, output, std::iter::once(path.as_str()))?;
            let maximum = controls
                .maximum(limits)?
                .saturating_sub(config_bytes.len() as u64)
                .min(limits.stream_bytes);
            let bytes = if let Some(template) = components.templates.get(name) {
                if template.len() as u64 > maximum {
                    return Err(Error::limit("component template input_resource_bytes"));
                }
                Cow::Borrowed(template.as_slice())
            } else {
                read(&path, maximum).map_err(|error| Error::new(error.disposition, error.code,
                format!("site resource {name:?} at {path:?}: {}; supply --source {name}=FILE (FILE is root-relative)", error.message)))?
            };
            let (kind, role, media, profile) = match usage {
                // JSON, TOML or YAML: `data_formats`, else the logical name's extension.
                Use::Data => {
                    let format = site::data_format(&config, name)?;
                    (
                        ResourceKind::Data,
                        "site-data",
                        format.media_type(),
                        profile(format.profile_id())?,
                    )
                }
                Use::Template => (
                    ResourceKind::Template,
                    "template",
                    "text/x-tera",
                    profile("tera-pinned-renderer")?,
                ),
                Use::Asset(media) => (
                    ResourceKind::Asset,
                    "site-asset",
                    *media,
                    profile("asset-inventory-and-opaque-copy")?,
                ),
                Use::Original => (
                    ResourceKind::Original,
                    "site-original",
                    "application/octet-stream",
                    profile("asset-inventory-and-opaque-copy")?,
                ),
                Use::Inventory => (
                    ResourceKind::StaticInventory,
                    "site-static-inventory",
                    "application/json",
                    profile("json-rfc8259-unique-utf8")?,
                ),
            };
            let id = format!("source-{}", sha256(name.as_bytes()));
            controls.store(
                name,
                kind,
                CaptureMetadata {
                    id: &id,
                    role,
                    media,
                    profile,
                },
                bytes,
                limits,
            )?;
        }
        Ok(Inputs {
            config_bytes,
            config,
            selected,
            controls,
        })
    }

    pub(crate) struct SiteControl<'a> {
        pub(crate) components: &'a components::Plan,
        pub(crate) capacity: Option<regen_core::capacity::SiteCapacity>,
        pub(crate) sitemap: &'a dyn Fn(site::Product) -> Result<()>,
    }
    /// Evaluate a site, with the assets and exact files the host has staged
    /// (`copies`): they are neither captured nor declared as outputs. With
    /// `page_store`, accepted products are staged on disk as they are accepted.
    #[expect(
        clippy::too_many_arguments,
        reason = "evaluate's arguments and the staged copies"
    )]
    pub(crate) fn evaluate_copied<'a, T>(
        renderer: &Renderer,
        args: &Args,
        limits: &Limits,
        cancellation: &dyn regen_core::Cancellation,
        evidence: regen_core::evidence::Level,
        copies: Option<&site::Copies<'_>>,
        page_store: Option<build::PayloadStore>,
        control: SiteControl<'a>,
        preview: bool,
        read: impl FnMut(&str, u64) -> Result<Cow<'a, [u8]>>,
        finish: impl FnOnce(
            build::Evaluation,
            &Config,
            &[Captured<'_>],
            &ArtifactStorage,
            &str,
            site::processing::Processing,
        ) -> Result<T>,
    ) -> std::result::Result<T, build::EvaluationFailure> {
        let mut diagnostics = build::ProviderDiagnostics::default();
        let result = (|| -> Result<T> {
            let Inputs {
                config_bytes,
                config,
                selected,
                mut controls,
            } = capture_copied(
                args,
                args.get("--output")?,
                limits,
                cancellation,
                read,
                copies.is_some(),
                control.components,
            )?;
            let source_count = controls.blobs.len();
            let Renderer {
                package,
                baseline_descriptor,
                runtime,
            } = renderer;
            let baseline_identity = ExecutionIdentity {
                adapter_id: "regen-build",
                version: env!("CARGO_PKG_VERSION"),
                package,
                descriptor: baseline_descriptor,
                runtime_closure: runtime,
            };
            // Pages written as opaque text (neither HTML nor JSON) are declared beside the assets.
            let page_media = site::page_output_media(&config)?;
            let asset_media: Vec<_> = selected
                .values()
                .filter_map(|usage| {
                    if let Use::Asset(media) = usage
                        && copies.is_none()
                    {
                        Some(*media)
                    } else {
                        None
                    }
                })
                .chain(page_media.iter().map(String::as_str))
                .collect();
            site::provider::with_descriptor_for(
                limits,
                package.sha256(),
                &asset_media,
                |descriptor| {
                    let descriptor_bytes =
                        build::descriptor_json(descriptor, limits.control_bytes)?;
                    let identity = ExecutionIdentity {
                        adapter_id: "regen-site",
                        version: env!("CARGO_PKG_VERSION"),
                        package,
                        descriptor: &descriptor_bytes,
                        runtime_closure: runtime,
                    };
                    let implementation = json!({"adapter_id":identity.adapter_id,"version":identity.version,
                "package_sha256":package.sha256(),"descriptor_sha256":sha256(&descriptor_bytes),
                "runtime_closure":{"sha256":sha256(runtime),"bytes":runtime.len()}});
                    let generation = site::Generation::site(limits, evidence.name == "complete")
                        .with_hosted_sitemap();
                    let plan_bytes = prepare(
                        &mut controls,
                        &config,
                        config_bytes,
                        &implementation,
                        &generation,
                        (evidence, preview),
                        copies,
                    )?;
                    let generated_request = format!(
                        "site-{}",
                        sha256(
                            format!("regen.site-cli-request/1\n{}", sha256(&plan_bytes)).as_bytes()
                        )
                    );
                    let request = args
                        .values
                        .get("--request")
                        .map_or(generated_request.as_str(), String::as_str);
                    let reader = controls.reader()?;
                    let provider = SiteProvider::new(descriptor)?
                        .with_hosted_sitemap(control.sitemap, control.capacity);
                    let select = |path: &str, artifact: &ArtifactStorage| {
                        page_store
                            .as_ref()
                            .map_or(Ok(()), |store| store.select_generated(path, artifact))
                    };
                    let provider = if page_store
                        .as_ref()
                        .is_some_and(build::PayloadStore::is_staging)
                    {
                        provider.with_disk_products(&select)
                    } else {
                        provider
                    };
                    let provider = match copies {
                        Some(copies) => provider.with_copies(copies),
                        None => provider,
                    };
                    #[cfg(test)]
                    let registered = ObservedSiteProvider {
                        provider: &provider,
                        capture_error: std::cell::Cell::new(None),
                    };
                    #[cfg(not(test))]
                    let registered = &provider;
                    #[cfg(test)]
                    let registered = &registered;
                    let document = Document::parse_with_cancel(&plan_bytes, limits, cancellation)?;
                    build::wire::with_plan(&document, |plan| {
                        #[cfg(test)]
                        conformance::plan(&plan_bytes, plan)?;
                        build::json::with_registry_store(
                            plan,
                            &baseline_identity,
                            &reader,
                            &[build::json::CompiledRegistration {
                                node: None,
                                provider: registered,
                                identity: &identity,
                            }],
                            page_store.clone(),
                            |registry, _, _| {
                                let evaluation = match build::evaluate_with_receipt(
                                    plan,
                                    request,
                                    &reader,
                                    registry,
                                    cancellation,
                                    evidence.name == "complete",
                                ) {
                                    Ok(evaluation) => evaluation,
                                    Err(mut error) => {
                                        #[cfg(test)]
                                        if let Some(error) = registered.capture_error.take() {
                                            return Err(error);
                                        }
                                        if let Some(cause) = provider.take_undelivered_diagnostic()
                                        {
                                            error.message = format!("{}: {cause}", error.message);
                                        }
                                        if error.disposition == Disposition::DependencyIncomplete {
                                            error.message.push_str("; declare template prerequisites with --source NAME=FILE on site, or add a logical-name-to-file entry in the project's resources on run; no include/import files are discovered automatically");
                                        }
                                        diagnostics = registry.take_provider_diagnostics();
                                        return Err(error);
                                    }
                                };
                                #[cfg(test)]
                                conformance::inventory(&evaluation.generation)?;
                                let configuration = controls
                                    .blobs
                                    .iter()
                                    .find(|b| b.artifact.id() == "site-configuration")
                                    .ok_or_else(|| Error::missing("site configuration"))?;
                                let sources = controls
                                    .blobs
                                    .get(..source_count)
                                    .ok_or_else(|| Error::missing("site sources"))?;
                                finish(
                                    evaluation,
                                    &config,
                                    sources,
                                    &configuration.artifact,
                                    request,
                                    provider.take_processing(),
                                )
                            },
                        )
                    })
                },
            )?
        })();
        result.map_err(|mut error| {
            advise_summary(evidence.name, &mut error, &diagnostics);
            build::EvaluationFailure {
                error,
                provider_diagnostics: diagnostics,
            }
        })
    }

    fn advise_summary(level: &str, error: &mut Error, diagnostics: &build::ProviderDiagnostics) {
        const SUMMARY: &str = "--evidence summary";
        let evidence_budget = |message: &str| {
            [
                "report_bytes",
                "provenance_bytes",
                "spool_bytes",
                "page report table entries",
                "complete site evidence",
            ]
            .iter()
            .any(|budget| message.contains(budget))
        };
        if level == "complete"
            && error.disposition == Disposition::LimitExceeded
            && !error.message.contains(SUMMARY)
            && (evidence_budget(&error.message)
                || diagnostics.with_records(|records| {
                    records.iter().any(|record| {
                        record
                            .diagnostics
                            .iter()
                            .any(|row| evidence_budget(row.get()))
                    })
                }))
        {
            error.message.push_str("; use ");
            error.message.push_str(SUMMARY);
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn complete_site_evidence_limits_suggest_summary_once() {
            let diagnostics = build::ProviderDiagnostics::default();
            for budget in ["product_bytes", "output_bytes", "stream_bytes"] {
                let mut error = Error::limit(format!("complete site evidence {budget}"));
                advise_summary("complete", &mut error, &diagnostics);
                assert_eq!(
                    error.message,
                    format!("complete site evidence {budget}; use --evidence summary"),
                );
            }
        }

        #[test]
        fn complete_archive_limit_keeps_existing_summary_advice() {
            let message = "complete/run needs at least 2048 bytes; spool_bytes limit 1024 bytes; use --evidence summary or split the run. Previous output unchanged.";
            let mut error = Error::limit(message);
            advise_summary(
                "complete",
                &mut error,
                &build::ProviderDiagnostics::default(),
            );
            assert_eq!(error.message, message);
        }
    }
}
