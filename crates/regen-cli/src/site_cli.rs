// SPDX-License-Identifier: Apache-2.0
//! First-use controls over the existing site provider and ordinary build/install path.
use super::*;

pub(super) fn run(args: &Args, limits: &Limits) -> Result<(serde_json::Value, u8)> {
    args.allowed(
        &[
            "--root",
            "--config",
            "--output",
            "--request",
            "--capacity",
            "--mode",
        ],
        true,
    )?;
    generation_mode(args)?;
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
        let _ = limits;
        Err(Error::new(
            Disposition::Unsupported,
            "site_unavailable",
            "site requires an explicitly site-enabled binary; rebuild regen-cli with --features site",
        ))
    }
    #[cfg(feature = "site")]
    enabled::run(args, limits)
}

/// `--mode full|dev|quick`; absent selects the complete default build.
pub(crate) fn generation_mode(args: &Args) -> Result<regen_core::capacity::GenerationMode> {
    args.values
        .get("--mode")
        .map_or(Ok(Default::default()), |name| {
            regen_core::capacity::GenerationMode::from_name(name)
        })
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
pub(crate) const TAILORED_NOTICE: &str =
    "not a complete build; do not verify, assemble or publish it (default: --mode full)";

#[cfg(feature = "site")]
pub(crate) mod enabled {
    use super::*;
    use regen_core::{ArtifactStorage, BindingStorage, BorrowedReader, BoundedBytes};
    use regen_render::{
        provider,
        site::{self, Config, Resource, ResourceKind, provider::SiteProvider},
    };
    use serde_json::{Value, json};
    use std::borrow::Cow;

    pub(crate) const INTERNAL: &str = "regen-cli-controls/";
    pub(crate) fn encode(value: &Value, limits: &Limits) -> Result<Vec<u8>> {
        let mut bytes = BoundedBytes::new(limits.control_bytes.min(limits.memory_bytes / 8));
        serde_json::to_writer(&mut bytes, value)
            .map_err(|_| Error::limit("site CLI control bytes"))?;
        Ok(bytes.into_bytes())
    }
    pub(crate) fn admit_report(value: &Value, limits: &Limits) -> Result<()> {
        struct Counter {
            bytes: u64,
            maximum: u64,
        }
        impl io::Write for Counter {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                self.bytes = self
                    .bytes
                    .checked_add(bytes.len() as u64)
                    .filter(|n| *n <= self.maximum)
                    .ok_or_else(|| io::Error::other("site CLI report bytes"))?;
                Ok(bytes.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let mut counter = Counter {
            bytes: 0,
            maximum: limits.report_bytes.min(limits.memory_bytes / 8),
        };
        serde_json::to_writer(&mut counter, value)
            .map_err(|_| Error::limit("site CLI report bytes"))
    }
    pub(crate) fn binding(id: &str, bytes: &[u8]) -> Result<BindingStorage> {
        BindingStorage::new(id, "1.0.0", sha256(bytes))
    }
    pub(crate) fn profile(id: &str) -> Result<BindingStorage> {
        binding(id, regen_core::PROFILES_BYTES)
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
            limits
                .input_resource_bytes
                .min(limits.memory_bytes / 8)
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
            let bytes = bytes.into();
            // Charge retained bytes plus owned identity/name/vector metadata before capture.
            let charge = (bytes.len() as u64)
                .checked_add(2048 + name.len() as u64)
                .ok_or_else(|| Error::limit("site CLI capture storage"))?;
            if charge > self.maximum(limits)?
                || bytes.len() as u64 > limits.stream_bytes
                || self.blobs.len() as u64 >= limits.resources.min(limits.artifacts)
            {
                return Err(Error::limit("site CLI captured closure"));
            }
            let artifact = ArtifactStorage::capture(
                metadata.id,
                metadata.role,
                metadata.media,
                metadata.profile,
                &bytes,
            )?;
            let value = serde_json::to_value(&artifact)
                .map_err(|e| Error::invalid("site_controls", e.to_string()))?;
            self.total += charge;
            self.blobs.push(Captured {
                name: name.into(),
                kind,
                artifact,
                bytes,
            });
            Ok(value)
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
            if selected.len() as u64 >= limits.resources {
                return Err(Error::limit("site CLI selected resources"));
            }
            selected.insert(name.into(), usage);
        }
        Ok(())
    }
    fn asset_media(destination: &str) -> &'static str {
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
    fn prepare(
        controls: &mut Controls,
        config: &Config,
        config_bytes: Vec<u8>,
        implementation: &Value,
        limits: &Limits,
        mode: site::GenerationMode,
    ) -> Result<Vec<u8>> {
        let outputs = site::plan_outputs_with(
            config,
            &controls.resource_views(),
            &site::Generation {
                limits: *limits,
                mode,
            },
        )?;
        let common = binding(
            "urn:regen:contract:common:1",
            regen_core::COMMON_SCHEMA_BYTES,
        )?;
        let config_profile = binding(site::CONFIG_ID, site::CONFIG_SCHEMA)?;
        let parser_profile = binding("urn:regen:render:config:1", provider::CONFIG_SCHEMA)?;
        let mut resources = Vec::new();
        for blob in &controls.blobs {
            let artifact = serde_json::to_value(&blob.artifact)
                .map_err(|e| Error::invalid("site_controls", e.to_string()))?;
            resources.push(resource(
                &blob.name,
                artifact,
                if blob.kind == ResourceKind::Template {
                    "template"
                } else {
                    "data"
                },
            ));
        }
        for (index, (id, bytes)) in [
            (
                "urn:regen:contract:common:1",
                regen_core::COMMON_SCHEMA_BYTES,
            ),
            ("regen.profiles/1", regen_core::PROFILES_BYTES),
            (site::CONFIG_ID, site::CONFIG_SCHEMA),
            (site::RESULT_ID, site::RESULT_SCHEMA),
            (
                "urn:regen:site:static-inventory:1",
                site::STATIC_INVENTORY_SCHEMA,
            ),
            ("urn:regen:render:config:1", provider::CONFIG_SCHEMA),
            ("urn:regen:render:results:1", provider::RESULT_SCHEMA),
        ]
        .into_iter()
        .enumerate()
        {
            let name = format!("schema-{index}");
            let artifact = controls.control(&name, "schema", binding(id, bytes)?, bytes, limits)?;
            resources.push(resource(
                &format!("{INTERNAL}{name}.json"),
                artifact,
                "schema",
            ));
        }
        let config_artifact = controls.add(
            "site-configuration.json",
            ResourceKind::Data,
            CaptureMetadata {
                id: "site-configuration",
                role: "configuration",
                media: "application/json",
                profile: config_profile.clone(),
            },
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
            let name = format!("parse-{index}");
            let bytes = encode(
                &json!({"format":"regen.parse-config/1","profile":profile,"mode":"strict",
                "frontmatter":"none","unicode":"scalar_exact","lossless_source":"not_requested"}),
                limits,
            )?;
            let artifact = controls.control(
                &name,
                "configuration",
                parser_profile.clone(),
                bytes,
                limits,
            )?;
            resources.push(resource(
                &format!("{INTERNAL}{name}.json"),
                artifact.clone(),
                "data",
            ));
            let parser = operation(
                implementation,
                "parse",
                &profile,
                &artifact,
                &parser_profile,
            );
            let name = format!("validator-{index}");
            let artifact = controls.control(
                &name,
                "format-validator",
                common.clone(),
                encode(&parser, limits)?,
                limits,
            )?;
            resources.push(resource(
                &format!("{INTERNAL}{name}.json"),
                artifact,
                "data",
            ));
            parsers.push(parser);
        }
        let policy = json!({"dimensions":["format_validity"],
            "equivalence":{"id":{"id":"site-exact-payload","version":"1.0.0","sha256":sha256(regen_core::PROFILES_BYTES)},
                "object_order":"significant","number":"exact_spelling","negative_zero":"distinct","nan":"unsupported",
                "unicode":"scalar_exact","absence":"distinct_from_null","record_order":"significant","multiplicity":"preserved",
                "trivia":"significant","datetime":"typed_components","allowed_losses":[]},
            "inverse_mode":"primary_output_only","inverse":null,"comparator":null,"extractor":parsers[0],
            "expected_relation":null,"isolation":"trusted_in_process","payload_disclosure_required":false});
        let artifact = controls.control(
            "policy",
            "evaluation-policy",
            common.clone(),
            encode(&policy, limits)?,
            limits,
        )?;
        resources.push(resource(
            &format!("{INTERNAL}policy.json"),
            artifact,
            "data",
        ));
        // A tailored mode is an explicit closure-bound control; a full build has none.
        if let Some(bytes) = site::provider::generation_control(mode) {
            let artifact = controls.add(
                &format!("{INTERNAL}generation.json"),
                ResourceKind::Data,
                CaptureMetadata {
                    id: "cli-generation",
                    role: site::provider::GENERATION_ROLE,
                    media: "application/json",
                    profile: profile("json-rfc8259-unique-utf8")?,
                },
                bytes,
                limits,
            )?;
            resources.push(resource(
                &format!("{INTERNAL}generation.json"),
                artifact,
                "data",
            ));
        }
        let mut expected = Vec::new();
        let mut destinations = Vec::new();
        for output in outputs {
            let kind = if output.report {
                "report"
            } else {
                "primary_required"
            };
            let maximum = limits
                .output_bytes
                .min(limits.stream_bytes)
                .min(limits.memory_bytes / 8);
            let declaration = json!({"id":output.id,"role":output.id,"media_type":output.media_type,
                "profile":output.profile,"kind":kind,"maximum_bytes":maximum});
            let name = format!("declaration-{}", expected.len());
            let artifact = controls.control(
                &name,
                "output-declaration",
                common.clone(),
                encode(&declaration, limits)?,
                limits,
            )?;
            resources.push(resource(
                &format!("{INTERNAL}{name}.json"),
                artifact,
                "data",
            ));
            expected.push(json!({"role":output.id,"kind":kind,"minimum":1,"maximum":1,
                "media_profiles":[{"media_type":output.media_type,"profile":output.profile}]}));
            destinations.push(json!({"artifact_id":output.id,"relative_path":output.destination}));
        }
        let mut plan = json!({"format":"regen.build-plan/1","inputs":[],"nodes":[{"id":"site","kind":"adapter",
            "operation":operation(implementation,"render",&site::profile()?,&config_artifact,&config_profile),"inputs":[],
            "resources":{"format":"regen.resources/1","resolution":"portable-relative-exact/1","resources":resources,"closure_sha256":"0".repeat(64)},
            "outputs":expected,"depends_on":[]}],"destinations":destinations,"limits":limits});
        let provisional = encode(&plan, limits)?;
        if provisional.len() as u64 > controls.maximum(limits)? {
            return Err(Error::limit("site CLI plan capture"));
        }
        let document = Document::parse(&provisional, limits)?;
        build::wire::with_plan(&document, |typed| {
            plan["nodes"][0]["resources"]["closure_sha256"] =
                json!(build::resource_closure_sha256(typed.nodes[0].resources)?);
            Ok(())
        })?;
        encode(&plan, limits)
    }
    pub(super) fn run(args: &Args, limits: &Limits) -> Result<(Value, u8)> {
        let root = HostRoot::authorize(Path::new(
            args.values.get("--root").map_or(".", String::as_str),
        ))?;
        let renderer = Renderer::new(limits)?;
        match evaluate(
            &renderer,
            args,
            limits,
            &NeverCancel,
            |path, maximum| {
                #[cfg(any(unix, windows))]
                simple::protect_sources(
                    Some(args.root_path()),
                    args.get("--output")?,
                    std::iter::once(path),
                )?;
                root.capture(path, maximum).map(Cow::Owned)
            },
            |evaluation, mut report| {
                let output = args.get("--output")?;
                let mode = super::generation_mode(args)?;
                if mode.tailored() {
                    report["tailored_build"] = json!({"mode":mode,"omitted":mode.omitted(),"notice":super::TAILORED_NOTICE});
                }
                let initial = installation(root.install(
                    &evaluation.generation,
                    &evaluation.destinations,
                    output,
                    limits,
                ));
                let code = report_installation(&mut report, &root, output, initial, limits, true);
                Ok((report, code))
            },
        ) {
            Ok(result) => Ok(result),
            Err(failure) => provider_failure_result(
                failure.error,
                &failure.provider_diagnostics,
                limits.report_bytes.min(limits.memory_bytes / 8),
                args.json,
            ),
        }
    }

    pub(crate) struct Renderer {
        package: build::PackageIdentity,
        baseline_descriptor: Vec<u8>,
        runtime: Vec<u8>,
    }
    impl Renderer {
        pub(crate) fn new(limits: &Limits) -> Result<Self> {
            let package = build::host::observe_running_package(limits.stream_bytes)?;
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
        source_paths: Vec<Value>,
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
        for original in &config.adapted_origins {
            select(&mut selected, &original.source, Use::Original, limits)?;
        }
        for name in args.sources.keys() {
            if !selected.contains_key(name) {
                select(&mut selected, name, Use::Template, limits)?;
            }
        }
        Ok(selected)
    }
    fn source_path(args: &Args, name: &str) -> Result<String> {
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
    pub(crate) fn paths(args: &Args, host: &HostRoot, limits: &Limits) -> Result<Vec<String>> {
        let config_path = args.get("--config")?;
        let bytes = host.capture(config_path, limits.control_bytes)?;
        let config = Config::decode(&bytes, limits, &NeverCancel)?;
        let mut paths = std::collections::BTreeSet::from([config_path.to_owned()]);
        for name in selection(&config, args, limits)?.keys() {
            paths.insert(source_path(args, name)?);
        }
        simple::protect_sources(
            Some(args.root_path()),
            args.get("--output")?,
            paths.iter().map(String::as_str),
        )?;
        Ok(paths.into_iter().collect())
    }
    fn capture<'a>(
        args: &Args,
        limits: &Limits,
        cancellation: &dyn regen_core::Cancellation,
        mut read: impl FnMut(&str, u64) -> Result<Cow<'a, [u8]>>,
    ) -> Result<Inputs<'a>> {
        let config_bytes = read(args.get("--config")?, limits.control_bytes)?;
        let config = Config::decode(&config_bytes, limits, cancellation)?;
        let selected = selection(&config, args, limits)?;
        let mut controls = Controls::default();
        // Account for config while capturing resources; its exact bytes are
        // installed as a control below.
        let mut source_paths = Vec::new();
        for (name, usage) in &selected {
            let path = source_path(args, name)?;
            simple::protect_sources(None, args.get("--output")?, std::iter::once(path.as_str()))?;
            let maximum = controls
                .maximum(limits)?
                .saturating_sub(config_bytes.len() as u64)
                .min(limits.stream_bytes);
            let bytes = read(&path, maximum).map_err(|error| Error::new(error.disposition, error.code,
                format!("site resource {name:?} at {path:?}: {}; supply --source {name}=FILE (FILE is root-relative)", error.message)))?;
            source_paths
                .push(json!({"name":name,"file":path,"explicit":args.sources.contains_key(name)}));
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
            controls.add(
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
            source_paths,
        })
    }
    pub(crate) fn admit_project(
        args: &Args,
        host: &HostRoot,
        limits: &Limits,
    ) -> Result<Vec<String>> {
        let inputs = capture(args, limits, &NeverCancel, |path, maximum| {
            host.capture(path, maximum).map(Cow::Owned)
        })?;
        site::plan_outputs_with(
            &inputs.config,
            &inputs.controls.resource_views(),
            &site::Generation {
                limits: *limits,
                mode: super::generation_mode(args)?,
            },
        )?;
        let mut paths = vec![args.get("--config")?.to_owned()];
        for source in inputs.source_paths {
            paths.push(
                source["file"]
                    .as_str()
                    .ok_or_else(|| Error::invalid("site_sources", "source file absent"))?
                    .to_owned(),
            );
        }
        Ok(paths)
    }
    pub(crate) fn evaluate<'a, T>(
        renderer: &Renderer,
        args: &Args,
        limits: &Limits,
        cancellation: &dyn regen_core::Cancellation,
        read: impl FnMut(&str, u64) -> Result<Cow<'a, [u8]>>,
        finish: impl FnOnce(build::Evaluation, Value) -> Result<T>,
    ) -> std::result::Result<T, build::EvaluationFailure> {
        let mut diagnostics = build::ProviderDiagnostics::default();
        let result = (|| -> Result<T> {
            let root_path = args.values.get("--root").map_or(".", String::as_str);
            let Inputs {
                config_bytes,
                config,
                selected,
                mut controls,
                source_paths,
            } = capture(args, limits, cancellation, read)?;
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
            let mode = super::generation_mode(args)?;
            // Pages written as opaque text (neither HTML nor JSON) are declared beside the assets.
            let page_media = site::page_output_media(&config)?;
            let asset_media: Vec<_> = selected
                .values()
                .filter_map(|usage| {
                    if let Use::Asset(media) = usage {
                        Some(*media)
                    } else {
                        None
                    }
                })
                // The reader-visible notice of a tailored build is a plain-text product.
                .chain(mode.tailored().then_some("text/plain"))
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
                    let plan_bytes = prepare(
                        &mut controls,
                        &config,
                        config_bytes.into_owned(),
                        &implementation,
                        limits,
                        mode,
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
                    let provider = SiteProvider::new(descriptor)?;
                    let document = Document::parse(&plan_bytes, limits)?;
                    build::wire::with_plan(&document, |plan| {
                        build::json::with_registry(
                            plan,
                            &baseline_identity,
                            &reader,
                            &[build::json::CompiledRegistration {
                                node: None,
                                provider: &provider,
                                identity: &identity,
                            }],
                            |registry, _, _| {
                                let evaluation = match build::evaluate(
                                    plan,
                                    request,
                                    &reader,
                                    registry,
                                    cancellation,
                                ) {
                                    Ok(evaluation) => evaluation,
                                    Err(mut error) => {
                                        if error.disposition == Disposition::DependencyIncomplete {
                                            error.message.push_str("; declare template prerequisites with --source NAME=FILE (logical template name and root-relative file); no include/import files are discovered automatically");
                                        }
                                        diagnostics = registry.take_provider_diagnostics();
                                        return Err(error);
                                    }
                                };
                                // Read/serialize all fallible inspection material before host effects.
                                let mut report = parse_json(&evaluation.report_json()?)?;
                                let site_path = if config.mount.is_empty() {
                                    "regen-site.json".into()
                                } else {
                                    format!("{}/regen-site.json", config.mount)
                                };
                                let site_report = evaluation
                                    .generation
                                    .get(&site::artifact_id(&site_path))
                                    .ok_or_else(|| Error::missing("accepted site report"))?
                                    .read_bytes(limits.report_bytes, &NeverCancel)?;
                                report["site"] = parse_json(&site_report)?;
                                report["destinations"] = json!(
                            evaluation
                                .destinations
                                .iter()
                                .map(|(id, path)| json!({"artifact_id":id,"relative_path":path}))
                                .collect::<Vec<_>>()
                        );
                                report["capture_limitations"] =
                                    json!(build::host::CAPTURE_LIMITATION);
                                report["convenience"] = json!({"command":args.command,"request_id":request,"configuration":config,
                        "config_file":args.values.get("--config"),"sources":source_paths,"root":root_path,"output":args.get("--output")?,
                        "entry":if config.mount.is_empty(){String::from("index.html")}else{format!("{}/index.html",config.mount)},
                        "generated":{"configuration":false,"resources":[],"request":!args.values.contains_key("--request")},
                        "generated_defaults_status":"implementation_owned_not_authored_source_or_independent_proof",
                        "qualification":"not_claimed"});
                                admit_report(&report, limits)?;
                                finish(evaluation, report)
                            },
                        )
                    })
                },
            )?
        })();
        result.map_err(|error| build::EvaluationFailure {
            error,
            provider_diagnostics: diagnostics,
        })
    }
}
