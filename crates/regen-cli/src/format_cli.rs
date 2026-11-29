// SPDX-License-Identifier: Apache-2.0
//! Ordinary controls over the existing format providers, evaluator and installer.
use super::*;
use regen_core::{ArtifactStorage, BindingStorage, BorrowedReader, BoundedBytes};
use regen_formats::{
    Profile,
    provider::{FormatProvider, with_descriptor_limits},
};
use serde_json::{Value, json};
use std::borrow::Cow;

// Each optional format has one CLI name, Cargo feature and profile, even in a build that lacks its reader.
macro_rules! optional_formats {
    ($(($name:literal, $feature:literal, $profile:ident)),+ $(,)?) => {
        pub(super) const FORMATS: &[(&str, Profile)] = &[
            ("json", Profile::Json),
            ("yaml", Profile::Yaml),
            ("toml", Profile::Toml),
            ("jsonl", Profile::Jsonl),
            ("commonmark", Profile::CommonMark),
            ("yaml-frontmatter", Profile::YamlFrontmatter),
            ("toml-frontmatter", Profile::TomlFrontmatter),
            $(#[cfg(feature = $feature)] ($name, Profile::$profile),)+
        ];
        pub(super) const FEATURE_FORMATS: &[(&str, &str)] = &[$(($name, $feature)),+];
        pub(super) fn large_format(name: &str) -> bool {
            let profile = match name { $($name => Profile::$profile,)+ _ => return false };
            regen_formats::REQUIREMENTS_CONVERSIONS.iter().any(|(_, from, to)| *from == profile || *to == profile)
        }
    }
}
optional_formats!(
    ("csv", "csv", Csv),
    ("html", "html-convert", Html),
    ("xml", "xml", Xml),
    ("xhtml", "xhtml", Xhtml),
    ("reqif", "reqif", Reqif),
    ("rst", "rst", Rst),
    ("rst-needs", "rst", RstNeeds),
    ("needs-json", "rst", NeedsJson),
    ("sysml", "sysml", Sysml),
    ("sysml-json", "sysml-json", SysmlJson),
);
/// The name the commands give a profile's format.
pub(super) fn format_name(profile: Profile) -> Option<&'static str> {
    FORMATS
        .iter()
        .find(|(_, listed)| *listed == profile)
        .map(|(name, _)| *name)
}
/// Every conversion the commands run, as mode, source format and target format: the same profile of each
/// listed format, then each checked conversion between two listed formats. `convert` selects one by its two
/// formats, or by `--conversion` where they are equal.
pub(super) fn conversions() -> Vec<(&'static str, &'static str, &'static str)> {
    let mut all: Vec<_> = FORMATS
        .iter()
        .filter(|(_, profile)| *profile != Profile::Html)
        .map(|(name, _)| ("same-profile", *name, *name))
        .collect();
    all.extend(
        regen_formats::data_conversions().filter_map(|(mode, source, target)| {
            Some((*mode, format_name(*source)?, format_name(*target)?))
        }),
    );
    // The conversions of the requirements formats exist in a build with one of their features, the two record conversions included.
    if cfg!(any(feature = "reqif", feature = "rst", feature = "sysml")) {
        all.extend(regen_formats::REQUIREMENTS_CONVERSIONS.iter().filter_map(
            |(mode, source, target)| Some((*mode, format_name(*source)?, format_name(*target)?)),
        ));
    }
    all
}
/// The line of the help that names the formats, as the list has them.
pub(super) fn help_formats() -> String {
    format!(
        "FORMAT: {};",
        FORMATS
            .iter()
            .map(|(name, _)| *name)
            .collect::<Vec<_>>()
            .join(", ")
    )
}
/// The help with its format line read from the list.
pub(super) fn help(text: &str) -> String {
    text.replacen(HELP_FORMATS, &help_formats(), 1)
}
/// The format line as the help text spells it for a build without a requirements format.
pub(super) const HELP_FORMATS: &str =
    "FORMAT: json, yaml, toml, jsonl, commonmark, yaml-frontmatter, toml-frontmatter;";
/// The named syntax losses in the selected table; otherwise the shared normalization policy.
fn loss_summary(mode: &str, source: Profile, target: Profile) -> Cow<'static, str> {
    let mut summary = String::new();
    if let Some(table) = regen_formats::rules::adapter(mode, source, target) {
        for rule in table.rules {
            if rule.universe == "syntax"
                && rule.effect == regen_formats::rules::Effect::Excluded
                && let Some(kind) = rule.source.and_then(|path| path.last())
            {
                summary.push_str(if summary.is_empty() {
                    "Syntax normalized: "
                } else {
                    ", "
                });
                summary.push_str(kind);
            }
        }
    }
    if summary.is_empty() {
        Cow::Borrowed("syntax-and-trivia-normalized; aliases-expanded; references-inlined")
    } else {
        Cow::Owned(summary)
    }
}
/// The limits a format command runs under: a named capacity, as the site and documentation commands select
/// one. `--capacity bounded` is 16 MiB a report and 256 MiB of accounted memory; `--capacity large` is 64 MiB
/// and 1 GiB, the ceiling of every selection. Without the option a command that names a requirements format
/// runs large, since such files are mostly markup, and every other command runs bounded as it always has.
pub(super) fn capacity_limits(args: &Args) -> Result<Limits> {
    use regen_core::capacity::SiteCapacity;
    let requirements = ["--from", "--to", "--format", "--via"].iter().any(|flag| {
        args.values
            .get(*flag)
            .is_some_and(|name| large_format(name))
    });
    let default = if requirements {
        SiteCapacity::LargeV1
    } else {
        SiteCapacity::BoundedV1
    };
    Ok(args
        .values
        .get("--capacity")
        .map_or(Ok(default), |name| SiteCapacity::from_name(name))?
        .limits())
}
/// The capacity to state in a report: the selected one, or the large default of a requirements format. A
/// bounded run that selected nothing states none, as before.
fn stated_capacity(args: &Args, limits: &Limits) -> Option<&'static str> {
    let capacity = regen_core::capacity::SiteCapacity::of(limits)?;
    (args.values.contains_key("--capacity")
        || capacity != regen_core::capacity::SiteCapacity::BoundedV1)
        .then(|| capacity.id())
}
pub(super) fn profile(name: &str) -> Result<Profile> {
    let Some((_, profile)) = FORMATS.iter().find(|(listed, _)| *listed == name) else {
        return Err(
            match FEATURE_FORMATS.iter().find(|(format, _)| *format == name) {
                Some((_, feature)) => Error::new(
                    Disposition::Unsupported,
                    "format_feature",
                    if name == "html" {
                        format!("{name} needs the {feature} feature")
                    } else {
                        format!("{name} is not enabled in this build")
                    },
                ),
                None => Error::invalid("usage", "unknown explicit format"),
            },
        );
    };
    if !profile.available() {
        return Err(Error::new(
            Disposition::Unsupported,
            "format_feature",
            format!("{name} is not enabled in this build"),
        ));
    }
    Ok(*profile)
}
pub(super) fn media(profile: Profile) -> &'static str {
    regen_formats::provider::media_type(profile)
}
/// The options that bind the resources a requirements format reads beside its artifact, in the order of
/// [`regen_formats::RESOURCE_ROLES`]: the Sphinx-Needs configuration, the mapping and the loss selection.
pub(super) const RESOURCE_OPTIONS: [&str; 3] = ["--needs-config", "--mapping", "--loss"];
/// The bytes of the resources a command binds, each read once through the command's own capture.
pub(super) struct BoundResources([Option<Vec<u8>>; 3]);
impl BoundResources {
    pub(super) fn capture(
        args: &Args,
        limits: &Limits,
        capture: impl Fn(&str, u64) -> Result<Vec<u8>>,
    ) -> Result<Self> {
        let read = |option: &str| {
            args.values
                .get(option)
                .map(|path| capture(path, limits.control_bytes.min(limits.memory_bytes / 8)))
                .transpose()
        };
        Ok(Self([
            read(RESOURCE_OPTIONS[0])?,
            read(RESOURCE_OPTIONS[1])?,
            read(RESOURCE_OPTIONS[2])?,
        ]))
    }
    pub(super) fn context(&self, pair: [Option<Profile>; 2]) -> regen_formats::Context<'_> {
        #[cfg(not(feature = "html-convert"))]
        let _ = pair;
        regen_formats::Context {
            #[cfg(feature = "html-convert")]
            html: pair
                .contains(&Some(Profile::Html))
                .then_some(&regen_render::html::conversion::READER),
            needs_configuration: self.0[0].as_deref(),
            mapping: self.0[1].as_deref(),
            loss: self.0[2].as_deref(),
            ..Default::default()
        }
    }
}
pub(super) fn destination(profile: Profile) -> &'static str {
    match profile {
        Profile::Json => "result.json",
        Profile::Jsonl => "result.jsonl",
        Profile::Csv => "result.csv",
        Profile::Yaml => "result.yaml",
        Profile::Toml => "result.toml",
        Profile::Xml => "result.xml",
        Profile::Xhtml => "result.xhtml",
        Profile::Reqif => "result.reqif",
        Profile::Html => "result.html",
        Profile::Rst | Profile::RstNeeds => "result.rst",
        Profile::NeedsJson => "needs.json",
        Profile::SysmlJson => "result.sysml.json",
        Profile::Sysml => "result.sysml",
        _ => "result.md",
    }
}
fn binding(id: &str, bytes: &[u8]) -> Result<BindingStorage> {
    BindingStorage::new(id, "1.0.0", sha256(bytes))
}
fn data_profile(profile: Profile) -> Result<BindingStorage> {
    BindingStorage::new(profile.id(), "1.0.0", profile.contract_digest())
}
fn encode(value: &Value, limits: &Limits) -> Result<Vec<u8>> {
    let mut bytes = BoundedBytes::new(limits.control_bytes.min(limits.memory_bytes / 8));
    serde_json::to_writer(&mut bytes, value)
        .map_err(|_| Error::limit("format CLI control bytes"))?;
    Ok(bytes.into_bytes())
}
struct Captured<'a> {
    artifact: ArtifactStorage,
    bytes: Cow<'a, [u8]>,
}
#[derive(Default)]
struct Controls<'a>(Vec<Captured<'a>>);
impl<'a> Controls<'a> {
    fn add(
        &mut self,
        id: &str,
        role: &str,
        media: &str,
        profile: BindingStorage,
        bytes: impl Into<Cow<'a, [u8]>>,
    ) -> Result<Value> {
        let bytes = bytes.into();
        let artifact = ArtifactStorage::capture(id, role, media, profile, &bytes)?;
        let value = serde_json::to_value(&artifact)
            .map_err(|e| Error::invalid("format_controls", e.to_string()))?;
        self.0.push(Captured { artifact, bytes });
        Ok(value)
    }
    fn reader(&self) -> Result<BorrowedReader<'_>> {
        let mut reader = BorrowedReader::default();
        for item in &self.0 {
            reader.insert(&item.artifact, &item.bytes)?;
        }
        Ok(reader)
    }
}
/// The result schema a run's provider declares: the per-unit results, or those and the compact carriers.
fn result_schema(compact: bool) -> Result<BindingStorage> {
    if compact {
        binding(
            regen_formats::records::COMPACT_RESULT_SCHEMA_ID,
            regen_formats::records::COMPACT_RESULT_SCHEMA_BYTES,
        )
    } else {
        binding(
            "urn:regen:formats:results:1",
            regen_formats::RESULT_SCHEMA_BYTES,
        )
    }
}
/// The schemas a compact run binds beside the six of every run.
const COMPACT_SCHEMAS: [(&str, &[u8]); 4] = [
    (
        regen_formats::records::COMPACT_RESULT_SCHEMA_ID,
        regen_formats::records::COMPACT_RESULT_SCHEMA_BYTES,
    ),
    (
        "urn:regen:compact-source-units:2",
        regen_core::COMPACT_SOURCE_UNITS_SCHEMA_BYTES,
    ),
    (
        "urn:regen:compact-dispositions:2",
        regen_core::COMPACT_DISPOSITIONS_SCHEMA_BYTES,
    ),
    (
        "urn:regen:compact-provenance:1",
        regen_core::COMPACT_PROVENANCE_SCHEMA_BYTES,
    ),
];
fn resource(id: &str, artifact: Value, kind: &str) -> Value {
    json!({"logical_id":id,"artifact":artifact,"kind":kind,"base":null})
}
fn implementation(identity: &ExecutionIdentity<'_>) -> Value {
    json!({"adapter_id":identity.adapter_id,"version":identity.version,
        "package_sha256":identity.package.sha256(),"descriptor_sha256":sha256(identity.descriptor),
        "runtime_closure":{"sha256":sha256(identity.runtime_closure),"bytes":identity.runtime_closure.len()}})
}
fn operation(
    implementation: &Value,
    name: &str,
    profile: &BindingStorage,
    config: &Value,
    schema: &BindingStorage,
) -> Value {
    json!({"implementation":implementation,"operation":name,"profile":profile,"config":{"artifact":config,"schema":schema}})
}
struct Selection<'a> {
    source: Profile,
    target: Profile,
    mode: &'static str,
    destination: &'a str,
    /// The resources of a requirements format; each one present becomes a resource of the plan under its role.
    bound: regen_formats::Context<'a>,
    /// Whether the run writes its per-unit records (dispositions and provenance). `--mode quick` omits them: the
    /// output and its inventory are written, and the run costs memory in proportion to the artifact alone.
    records: bool,
    /// Whether the records are written in the compact form: each unit once in the unit table of its artifact,
    /// and the dispositions and the provenance as rows that refer to it.
    compact: bool,
}
/// `--records auto` (the default) writes the per-unit form for a source of at most
/// [`regen_formats::records::PER_UNIT_SOURCE_BYTES`] and the compact form above it; `--records compact` writes
/// the compact form at any size. The two forms state the same; nothing selects the per-unit form above that
/// size. A profile without a typed-value address model keeps its per-unit records at any size under `auto`,
/// and the provider refuses the compact form for it (`compact_records`). The capacity never selects the form:
/// a per-unit record that does not fit is refused, and the refusal names `--records compact`.
fn compact_records(args: &Args, source: Profile, target: Profile, bytes: &[u8]) -> Result<bool> {
    match args.values.get("--records").map(String::as_str) {
        None | Some("auto") => Ok(regen_formats::records::compact_by_default(
            source,
            target,
            bytes.len(),
        )),
        Some("compact") => Ok(true),
        Some(_) => Err(Error::invalid(
            "usage",
            "--records requires auto or compact",
        )),
    }
}
/// What a run refused for a limit states beside the refusal. Where the artifact itself holds more units than
/// one artifact admits (the provider said so while reading it), that is the fact: no capacity and no mode reads
/// it, and the document is converted in parts. Where the records did not fit: the compact form keeps every record
/// at a fraction of the per-unit one, and quick mode writes none.
fn limit_hint(diagnostics: &build::ProviderDiagnostics, limits: &Limits, compact: bool) -> String {
    const POPULATION: [&str; 3] = [
        "requirements typed-value population",
        "source unit population",
        "JSON value count",
    ];
    let said = diagnostics
        .report_json(limits.report_bytes.min(limits.memory_bytes / 8))
        .map(|report| String::from_utf8_lossy(&report).into_owned())
        .unwrap_or_default();
    if POPULATION.iter().any(|message| said.contains(message)) {
        format!(
            "; the file holds more than {} units (its typed values, and the groups of its leaves and syntax), the most one artifact admits at any capacity; --mode quick reads the file under the same limit; the next step is to convert the document in parts",
            limits.units
        )
    } else if compact {
        "; the records of a run are bounded by its capacity: under --capacity large 64 MiB a record, and a quarter of the accounted memory for each artifact while its units are addressed; --mode quick reads each artifact under the whole capacity and writes the output and its inventory without records".to_owned()
    } else {
        "; the records of a run are bounded by its capacity: --records compact states each unit once and keeps every record, and --mode quick writes the output and its inventory without records".to_owned()
    }
}
/// The names a run installs its records under, beside its result: reserved for them.
pub(super) const RECORD_FILES: [&str; 5] = [
    "format-inventory.json",
    "format-dispositions.json",
    "format-provenance.json",
    "format-source-units.json",
    "format-output-units.json",
];
/// `--mode full` (the default) writes the per-unit records; `--mode quick` omits them and says so in the report.
fn records(args: &Args) -> Result<bool> {
    match args.values.get("--mode").map(String::as_str) {
        None | Some("full") => Ok(true),
        Some("quick") => Ok(false),
        Some(_) => Err(Error::invalid("usage", "--mode requires full or quick")),
    }
}

fn prepare<'a>(
    controls: &mut Controls<'a>,
    input: Cow<'a, [u8]>,
    selection: &Selection<'_>,
    implementations: [&Value; 2],
    limits: &Limits,
) -> Result<(Vec<u8>, Value)> {
    let common = binding(
        "urn:regen:contract:common:1",
        regen_core::COMMON_SCHEMA_BYTES,
    )?;
    let config_schema = binding(
        "urn:regen:formats:config:1",
        regen_formats::CONFIG_SCHEMA_BYTES,
    )?;
    let result_schema = result_schema(selection.compact)?;
    let conversion_schema = binding(
        "urn:regen:formats:conversion:1",
        regen_formats::CONVERSION_SCHEMA_BYTES,
    )?;
    let loss_schema = binding("urn:regen:formats:loss:1", regen_formats::LOSS_SCHEMA_BYTES)?;
    let source_profile = data_profile(selection.source)?;
    let target_profile = data_profile(selection.target)?;
    let source = controls.add(
        "input",
        "source",
        media(selection.source),
        source_profile.clone(),
        input,
    )?;
    let mut resources = Vec::new();
    for (index, (id, bytes)) in [
        (
            "urn:regen:contract:common:1",
            regen_core::COMMON_SCHEMA_BYTES,
        ),
        ("regen.profiles/1", regen_core::PROFILES_BYTES),
        (
            "urn:regen:formats:config:1",
            regen_formats::CONFIG_SCHEMA_BYTES,
        ),
        (
            "urn:regen:formats:results:1",
            regen_formats::RESULT_SCHEMA_BYTES,
        ),
        (
            "urn:regen:formats:conversion:1",
            regen_formats::CONVERSION_SCHEMA_BYTES,
        ),
        ("urn:regen:formats:loss:1", regen_formats::LOSS_SCHEMA_BYTES),
    ]
    .into_iter()
    // A compact run also binds the result schema that admits the carriers, and the three carrier contracts it refers to.
    .chain(COMPACT_SCHEMAS.into_iter().filter(|_| selection.compact))
    .chain(
        std::iter::once(selection.source)
            .chain((selection.target != selection.source).then_some(selection.target))
            .filter(|profile| profile.contract_digest() != Profile::Json.contract_digest())
            .map(|profile| (profile.id(), profile.contract())),
    )
    .enumerate()
    {
        let name = format!("schema-{index}");
        let artifact = controls.add(
            &name,
            "schema",
            "application/json",
            binding(id, bytes)?,
            bytes,
        )?;
        resources.push(resource(&name, artifact, "schema"));
    }
    let conversion = controls.add(
        "conversion",
        "conversion-policy",
        "application/json",
        conversion_schema.clone(),
        encode(
            &json!({"format":"regen.format-conversion/1","mode":selection.mode}),
            limits,
        )?,
    )?;
    resources.push(resource("conversion", conversion.clone(), "data"));
    let loss = controls.add("normalization-loss", "loss-policy", "application/json", loss_schema.clone(),
        encode(&json!({"format":"regen.format-loss/1","normalization":"syntax-and-trivia","aliases":"expand","references":"inline"}), limits)?)?;
    resources.push(resource("normalization-loss", loss.clone(), "data"));
    // A requirements format reads these by the artifact's role; the plan's resource closure binds their bytes.
    for (role, bytes, media, profile) in [
        (
            regen_formats::RESOURCE_ROLES[0],
            selection.bound.needs_configuration,
            "application/toml",
            Profile::Toml,
        ),
        (
            regen_formats::RESOURCE_ROLES[1],
            selection.bound.mapping,
            "application/json",
            Profile::Json,
        ),
        (
            regen_formats::RESOURCE_ROLES[2],
            selection.bound.loss,
            "application/json",
            Profile::Json,
        ),
    ] {
        if let Some(bytes) = bytes {
            let artifact =
                controls.add(role, role, media, data_profile(profile)?, bytes.to_vec())?;
            resources.push(resource(role, artifact, "data"));
        }
    }
    let configuration = json!({"format":"regen.serialize-config/1","profile":target_profile,"unsupported":"reject",
        "conversion_policy":{"artifact":conversion,"schema":conversion_schema},
        "loss_policy":{"artifact":loss,"schema":loss_schema},"final_newline":true});
    let config = controls.add(
        "serialize-config",
        "configuration",
        "application/json",
        config_schema.clone(),
        encode(&configuration, limits)?,
    )?;
    let mut parsers = Vec::new();
    for (index, profile) in [selection.source, selection.target].into_iter().enumerate() {
        if index == 1 && selection.source == selection.target {
            break;
        }
        let selected_profile = data_profile(profile)?;
        let frontmatter = match profile {
            Profile::YamlFrontmatter => "yaml-frontmatter",
            Profile::TomlFrontmatter => "toml-frontmatter",
            _ => "none",
        };
        let name = format!("parse-{index}");
        let config = controls.add(&name, "configuration", "application/json", config_schema.clone(),
            encode(&json!({"format":"regen.parse-config/1","profile":selected_profile,"mode":"strict","frontmatter":frontmatter,
                "unicode":"scalar_exact","lossless_source":"not_requested"}), limits)?)?;
        resources.push(resource(&name, config.clone(), "data"));
        let parser = operation(
            implementations[index],
            "parse",
            &selected_profile,
            &config,
            &config_schema,
        );
        let name = format!("validator-{index}");
        let validator = controls.add(
            &name,
            "format-validator",
            "application/json",
            common.clone(),
            encode(&parser, limits)?,
        )?;
        resources.push(resource(&name, validator, "data"));
        parsers.push(parser);
    }
    // A conversion with a requirements format may exclude a typed value under one of its named policies.
    let mut allowed = vec!["normalization-loss"];
    if regen_formats::is_requirements(selection.source)
        || regen_formats::is_requirements(selection.target)
    {
        allowed.extend(regen_formats::REQUIREMENTS_POLICIES);
    }
    let policy = json!({"dimensions":["format_validity"],
        "equivalence":{"id":{"id":"format-cli-typed-policy","version":"1.0.0","sha256":sha256(regen_formats::LOSS_SCHEMA_BYTES)},
            "object_order":"significant","number":"exact_value","negative_zero":"distinct","nan":"unsupported",
            "unicode":"scalar_exact","absence":"distinct_from_null","record_order":"significant","multiplicity":"preserved",
            "trivia":"ignored","datetime":"typed_components","allowed_losses":allowed},
        "inverse_mode":"primary_output_only","inverse":null,"comparator":null,"extractor":parsers[0],
        "expected_relation":null,"isolation":"trusted_in_process","payload_disclosure_required":false});
    let policy = controls.add(
        "evaluation-policy",
        "evaluation-policy",
        "application/json",
        common.clone(),
        encode(&policy, limits)?,
    )?;
    resources.push(resource("policy.json", policy, "data"));
    let mut expected = Vec::new();
    let mut destinations = Vec::new();
    for (id, role, report, output_profile, output_media, path) in [
        (
            "result",
            "primary",
            false,
            target_profile.clone(),
            media(selection.target),
            selection.destination,
        ),
        (
            "output-inventory",
            "output-inventory",
            true,
            result_schema.clone(),
            "application/json",
            "format-inventory.json",
        ),
        (
            "dispositions",
            "dispositions",
            true,
            result_schema.clone(),
            "application/json",
            "format-dispositions.json",
        ),
        (
            "provenance",
            "provenance",
            true,
            result_schema.clone(),
            "application/json",
            "format-provenance.json",
        ),
        (
            "source-units",
            regen_formats::records::SOURCE_UNITS_ROLE,
            true,
            result_schema.clone(),
            "application/json",
            "format-source-units.json",
        ),
        (
            "output-units",
            regen_formats::records::OUTPUT_UNITS_ROLE,
            true,
            result_schema,
            "application/json",
            "format-output-units.json",
        ),
    ] {
        if !selection.records && matches!(id, "dispositions" | "provenance") {
            continue;
        }
        if !(selection.records && selection.compact)
            && matches!(id, "source-units" | "output-units")
        {
            continue;
        }
        let kind = if report { "report" } else { "primary_required" };
        let declaration = json!({"id":id,"role":role,"media_type":output_media,"profile":output_profile,"kind":kind,
            "maximum_bytes":if report { limits.report_bytes } else { limits.output_bytes }});
        let name = format!("declaration-{id}");
        let artifact = controls.add(
            &name,
            "output-declaration",
            "application/json",
            common.clone(),
            encode(&declaration, limits)?,
        )?;
        resources.push(resource(&name, artifact, "data"));
        expected.push(json!({"role":role,"kind":kind,"minimum":1,"maximum":1,"media_profiles":[{"media_type":output_media,"profile":output_profile}]}));
        destinations.push(json!({"artifact_id":id,"relative_path":path}));
    }
    let mut plan = json!({"format":"regen.build-plan/1","inputs":[source],"nodes":[{
        "id":"serialize","kind":"adapter","operation":operation(implementations[1], "serialize", &target_profile, &config, &config_schema),
        "inputs":[{"role":"source","artifact_id":"input"}],
        "resources":{"format":"regen.resources/1","resolution":"portable-relative-exact/1","resources":resources,"closure_sha256":"0".repeat(64)},
        "outputs":expected,"depends_on":[]}],"destinations":destinations,"limits":limits});
    let provisional = encode(&plan, limits)?;
    let document = Document::parse(&provisional, limits)?;
    build::wire::with_plan(&document, |typed| {
        plan["nodes"][0]["resources"]["closure_sha256"] =
            json!(build::resource_closure_sha256(typed.nodes[0].resources)?);
        Ok(())
    })?;
    Ok((encode(&plan, limits)?, configuration))
}

pub(super) fn run(args: &Args, limits: &Limits) -> Result<(Value, u8)> {
    let normalize = args.command == "normalize";
    args.allowed(
        if normalize {
            &[
                "--root",
                "--input",
                "--output",
                "--format",
                "--destination",
                "--request",
                "--needs-config",
                "--mapping",
                "--loss",
                "--capacity",
                "--mode",
                "--records",
            ]
        } else {
            &[
                "--root",
                "--input",
                "--output",
                "--from",
                "--to",
                "--destination",
                "--request",
                "--conversion",
                "--needs-config",
                "--mapping",
                "--loss",
                "--capacity",
                "--mode",
                "--records",
            ]
        },
        false,
    )?;
    let source = profile(args.get(if normalize { "--format" } else { "--from" })?)?;
    let target = if normalize {
        source
    } else {
        profile(args.get("--to")?)?
    };
    let mode = match args.values.get("--conversion") {
        // A conversion whose source and target format are equal is selected by its mode.
        Some(named) => named_conversion(named, source, target)?,
        None => conversion_mode(source, target)?,
    };
    let input_path = args.get("--input")?;
    let output = args.get("--output")?;
    args.protect_inputs(output, Some(args.root_path()))?;
    if args
        .values
        .get("--request")
        .is_some_and(|id| !regen_core::valid_id(id))
    {
        return Err(Error::invalid("usage", "invalid request ID"));
    }
    let destination = args
        .values
        .get("--destination")
        .map_or(destination(target), String::as_str);
    if !regen_core::portable_path(destination)
        || RECORD_FILES
            .iter()
            .any(|reserved| destination.eq_ignore_ascii_case(reserved))
    {
        return Err(Error::invalid(
            "usage",
            "destination must be a portable path distinct from format reports",
        ));
    }
    let root_path = args.values.get("--root").map_or(".", String::as_str);
    let root = HostRoot::authorize(Path::new(root_path))?;
    let input = root.capture(
        input_path,
        limits.stream_bytes.min(limits.input_resource_bytes),
    )?;
    let bound = BoundResources::capture(args, limits, |path, maximum| root.capture(path, maximum))?;
    let records = records(args)?;
    let compact = compact_records(args, source, target, &input)?;
    let renderer = Renderer::new(limits)?;
    let (evaluation, mut report) = match evaluate(
        &renderer,
        args,
        Cow::Owned(input),
        Selection {
            source,
            target,
            mode,
            destination,
            bound: bound.context([Some(source), Some(target)]),
            records,
            compact,
        },
        limits,
    ) {
        Ok(result) => result,
        Err(mut failure) => {
            if records && failure.error.disposition == Disposition::LimitExceeded {
                let hint = limit_hint(&failure.provider_diagnostics, limits, compact);
                failure.error.message.push_str(&hint);
            } else if source == Profile::Reqif
                && failure.error.disposition == Disposition::InvalidInput
                && Path::new(input_path)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("reqifz"))
            {
                failure
                    .error
                    .message
                    .push_str("; unpack the .reqifz archive and convert the .reqif file");
            }
            return provider_failure_result(
                failure.error,
                &failure.provider_diagnostics,
                limits.report_bytes.min(limits.memory_bytes / 8),
                args.json,
            );
        }
    };
    report["convenience"]["input"] = json!(input_path);
    report["convenience"]["root"] = json!(root_path);
    report["convenience"]["output"] = json!(output);
    let initial = installation(root.install(
        &evaluation.generation,
        &evaluation.destinations,
        output,
        limits,
    ));
    let code = report_installation(&mut report, &root, output, initial, limits, true);
    Ok((report, code))
}

struct Renderer {
    package: build::PackageIdentity,
    baseline_descriptor: Vec<u8>,
    runtime: Vec<u8>,
}
impl Renderer {
    fn new(limits: &Limits) -> Result<Self> {
        let package = build::host::observe_running_package(limits.stream_bytes)?;
        let baseline_descriptor = build::json::with_descriptor(&package, |descriptor| {
            build::descriptor_json(descriptor, limits.control_bytes)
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
fn evaluate(
    renderer: &Renderer,
    args: &Args,
    input: Cow<'_, [u8]>,
    selection: Selection<'_>,
    limits: &Limits,
) -> std::result::Result<(build::Evaluation, Value), build::EvaluationFailure> {
    let mut diagnostics = build::ProviderDiagnostics::default();
    let result = (|| -> Result<_> {
        let Selection {
            source,
            target,
            mode,
            destination,
            bound,
            records,
            compact,
        } = selection;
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
        let config_schema = binding(
            "urn:regen:formats:config:1",
            regen_formats::CONFIG_SCHEMA_BYTES,
        )?;
        let result_schema = result_schema(compact)?;
        config_schema.with_view(|config_schema| result_schema.with_view(|result_schema| {
        // The providers declare the limits of the selected capacity; under the bounded one their descriptors are what they always were.
        with_descriptor_limits(source, package.sha256(), config_schema, result_schema, &[], &[], limits, |source_descriptor| {
            with_descriptor_limits(target, package.sha256(), config_schema, result_schema, &[], &[], limits, |target_descriptor| {
                let source_bytes = build::descriptor_json(source_descriptor, limits.control_bytes)?;
                let target_bytes: Cow<'_, [u8]> = if source == target {
                    Cow::Borrowed(&source_bytes)
                } else {
                    Cow::Owned(build::descriptor_json(target_descriptor, limits.control_bytes)?)
                };
                let source_identity = ExecutionIdentity { adapter_id:source_descriptor.id.0,version:source_descriptor.version.0,package,descriptor:&source_bytes,runtime_closure:runtime };
                let target_identity = ExecutionIdentity { adapter_id:target_descriptor.id.0,version:target_descriptor.version.0,package,descriptor:&target_bytes,runtime_closure:runtime };
                let source_provider = FormatProvider::new(source_descriptor, source)?;
                let target_provider = FormatProvider::new(target_descriptor, target)?;
                #[cfg(feature = "html-convert")]
                let (source_provider, target_provider) = if [source, target].contains(&Profile::Html) {
                    let (mut input, mut output) = (source_provider, target_provider);
                    input.html = Some(&regen_render::html::conversion::READER);
                    output.html = input.html;
                    (input, output)
                } else {
                    (source_provider, target_provider)
                };
                let selection = Selection { source, target, mode, destination, bound, records, compact };
                let mut controls = Controls::default();
                let (plan_bytes, configuration) = prepare(&mut controls, input, &selection, [&implementation(&source_identity), &implementation(&target_identity)], limits)?;
                let generated_request;
                let request = if let Some(request) = args.values.get("--request") { request.as_str() } else {
                    generated_request = format!("format-{}", sha256(format!("regen.format-cli-request/1\n{}", sha256(&plan_bytes)).as_bytes()));
                    &generated_request
                };
                let reader = controls.reader()?;
                let document = Document::parse(&plan_bytes, limits)?;
                let registrations = [
                    build::json::CompiledRegistration { node:None,provider:&source_provider,identity:&source_identity },
                    build::json::CompiledRegistration { node:None,provider:&target_provider,identity:&target_identity },
                ];
                build::wire::with_plan(&document, |plan| build::json::with_registry(plan, &baseline_identity, &reader, &registrations[..if source == target { 1 } else { 2 }], |registry, _, _| {
                    // The captured input, the output and the records are held under the capacity of this run: a
                    // registry's own store admits a quarter of the bounded memory whatever the run selected.
                    if limits.memory_bytes > Limits::bounded().memory_bytes {
                        registry.set_payload_store(build::PayloadStore::memory_shared(limits, regen_core::ByteLedger::new(limits.spool_bytes)));
                    }
                    let evaluation = match build::evaluate(plan, request, &reader, registry, &NeverCancel) {
                        Ok(evaluation) => evaluation,
                        Err(error) => {
                            diagnostics = registry.take_provider_diagnostics();
                            return Err(error);
                        },
                    };
                    let mut report = parse_json(&evaluation.report_json()?)?;
                    report["destinations"] = json!(evaluation.destinations.iter().map(|(id, path)| json!({"artifact_id":id,"relative_path":path})).collect::<Vec<_>>());
                    report["capture_limitations"] = json!(build::host::CAPTURE_LIMITATION);
                    report["convenience"] = json!({"request_id":request,"configuration":configuration,
                        "destination":destination,"source_format":source.id(),"target_format":target.id(),"conversion":mode,
                        "losses":loss_summary(mode, source, target),
                        "assurance_scope":"format_validity; no independent semantic-equivalence qualification"});
                    if mode == "commonmark-to-html-checked" {
                        let convenience = report.get_mut("convenience").ok_or_else(|| Error::missing("conversion summary"))?;
                        convenience["losses"] = json!("Markdown spelling is not preserved. Raw HTML and link destinations pass through without sanitization.");
                        convenience["assurance_scope"] = json!("Format validity only. If the Markdown is not yours, the result is not safe to open as a page.");
                        if records {
                            let read = |id: &str| evaluation.generation.get(id).ok_or_else(|| Error::missing(format!("native {id}")))?.read_bytes(limits.report_bytes, &NeverCancel);
                            let bytes = read("dispositions")?;
                            let units = if compact { Some((read("source-units")?, read("output-units")?)) } else { None };
                            let tables = units.as_ref().map(|(source, target)| regen_formats::records::Tables::parse(source, target, limits)).transpose()?;
                            let (mut carried, mut unknown) = (0_u64, 0_u64);
                            regen_formats::records::dispositions(&bytes, tables.as_ref(), limits, |row| {
                                if row.unit.universe == regen_core::contracts::Universe::TypedValues && row.unit.path.last().is_some_and(|kind| matches!(kind.as_str(), "html" | "inline-html")) {
                                    match row.disposition.as_str() { "mapped" | "passthrough" => carried += 1, "unknown" => unknown += 1, _ => {} }
                                }
                                Ok(())
                            })?;
                            convenience["raw_pieces"] = json!({"carried":carried,"unknown":unknown});
                        }
                    }
                    if let Some(capacity) = stated_capacity(args, limits) { report["convenience"]["capacity"] = json!(capacity); }
                    if !records { report["convenience"]["records"] = json!("omitted: --mode quick writes the output and its inventory without per-unit dispositions and provenance"); }
                    else if compact { report["convenience"]["records"] = json!("compact"); }
                    #[cfg(feature = "documentation")]
                    if args.command == "documentation-showcase" {
                        report["documentation_inputs"] = json!({
                            "plan_utf8":std::str::from_utf8(&plan_bytes).map_err(|_| Error::invalid("docs_format", "non-UTF-8 plan"))?,
                            "controls":controls.0.iter().map(|item| {
                                Ok(json!({"artifact":item.artifact,
                                    "content_utf8":std::str::from_utf8(&item.bytes).map_err(|_| Error::invalid("docs_format", "non-UTF-8 control"))?}))
                            }).collect::<Result<Vec<_>>>()?
                        });
                    }
                    Ok((evaluation, report))
                }))
            })?
        })?
    }))
    })();
    result.map_err(|error| build::EvaluationFailure {
        error,
        provider_diagnostics: diagnostics,
    })
}

fn roundtrip_modes(source: Profile, via: Profile) -> Option<(&'static str, &'static str)> {
    let forward = regen_formats::conversion_mode(source, via)?;
    let inverse = regen_formats::conversion_mode(via, source)?;
    (regen_formats::is_requirements(source)
        || regen_formats::is_requirements(via)
        || regen_formats::rules::adapter(forward, source, via)?
            .round_trip?
            .inverse
            == inverse)
        .then_some((forward, inverse))
}

pub(super) fn roundtrip(args: &Args, limits: &Limits) -> Result<(Value, u8)> {
    args.allowed(
        &[
            "--root",
            "--from",
            "--via",
            "--input",
            "--output",
            "--relation",
            "--preformat",
            "--needs-config",
            "--mapping",
            "--loss",
            "--capacity",
            "--mode",
            "--records",
        ],
        false,
    )?;
    args.protect_inputs(args.get("--output")?, Some(args.root_path()))?;
    let (source, via) = (profile(args.get("--from")?)?, profile(args.get("--via")?)?);
    let (forward_mode, inverse_mode) = roundtrip_modes(source, via).ok_or_else(|| {
        let pairs = conversions()
            .into_iter()
            .filter_map(|(_, from, through)| {
                roundtrip_modes(profile(from).ok()?, profile(through).ok()?)?;
                Some(format!("{from} via {through}"))
            })
            .collect::<Vec<_>>()
            .join(", ");
        Error::new(
            Disposition::Unsupported,
            "roundtrip_profile",
            format!("choose a declared round trip: {pairs}"),
        )
    })?;
    let values = regen_formats::measure::laws::value_relation(source);
    let relation = args.values.get("--relation").map_or(values, String::as_str);
    if relation != values && relation != "bytes" {
        return Err(Error::invalid(
            "roundtrip_relation",
            format!("--relation requires {values} or bytes"),
        ));
    }
    let extension = |profile: Profile| destination(profile).rsplit('.').next().unwrap_or("txt");
    let (formatted_name, forward_name, reconstructed_name) = (
        format!("formatted.{}", extension(source)),
        format!("forward.{}", extension(via)),
        format!("reconstructed.{}", extension(source)),
    );
    let preformat = match args.values.get("--preformat").map(String::as_str) {
        None | Some("none") => false,
        Some("native") => true,
        Some(_) => {
            return Err(Error::invalid(
                "roundtrip_preformat",
                "--preformat requires native or none",
            ));
        }
    };
    let input_path = args.get("--input")?;
    let output = args.get("--output")?;
    build::host::validate_destinations(&[("output".into(), output.into())])?;
    let root = HostRoot::authorize(Path::new(
        args.values.get("--root").map_or(".", String::as_str),
    ))?;
    let original = root.capture(
        input_path,
        limits
            .stream_bytes
            .min(limits.input_resource_bytes)
            .min(limits.memory_bytes / 16),
    )?;
    let original_digest = sha256(&original);
    let resources =
        BoundResources::capture(args, limits, |path, maximum| root.capture(path, maximum))?;
    let bound = resources.context([Some(source), Some(via)]);
    let records = records(args)?;
    let renderer = Renderer::new(limits)?;
    // Opt-in pre-formatting writes the input through its own format's native
    // writer as an ordinary same-profile stage with its own native reports.
    // The original bytes stay captured and identified; the round trip then
    // starts from, and is compared with, the formatted bytes.
    let formatting = if preformat {
        match evaluate(
            &renderer,
            args,
            Cow::Borrowed(&original),
            Selection {
                source,
                target: source,
                mode: "same-profile",
                destination: &formatted_name,
                bound: resources.context([Some(source); 2]),
                records: true,
                compact: compact_records(args, source, source, &original)?,
            },
            limits,
        ) {
            Ok(result) => Some(result),
            Err(failure) => {
                return provider_failure_result(
                    failure.error,
                    &failure.provider_diagnostics,
                    limits.report_bytes.min(limits.memory_bytes / 8),
                    args.json,
                );
            }
        }
    } else {
        None
    };
    let formatted_output = match &formatting {
        Some((evaluation, _)) => Some(
            evaluation
                .generation
                .get("result")
                .ok_or_else(|| Error::missing("actual formatted input"))?,
        ),
        None => None,
    };
    let formatted = match formatted_output {
        Some(output) => Some(output.read_bytes(
            limits.output_bytes.min(limits.memory_bytes / 16),
            &NeverCancel,
        )?),
        None => None,
    };
    let compared: &[u8] = formatted.as_deref().unwrap_or(&original);
    // Evaluation owns each real stage's captured input and native output custody.
    let (forward, forward_report) = match evaluate(
        &renderer,
        args,
        Cow::Borrowed(compared),
        Selection {
            source,
            target: via,
            mode: forward_mode,
            destination: &forward_name,
            bound,
            records,
            compact: compact_records(args, source, via, compared)?,
        },
        limits,
    ) {
        Ok(result) => result,
        Err(failure) => {
            return provider_failure_result(
                failure.error,
                &failure.provider_diagnostics,
                limits.report_bytes.min(limits.memory_bytes / 8),
                args.json,
            );
        }
    };
    let forward_output = forward
        .generation
        .get("result")
        .ok_or_else(|| Error::missing("actual forward TOML"))?;
    let toml = forward_output.read_bytes(
        limits.output_bytes.min(limits.memory_bytes / 16),
        &NeverCancel,
    )?;
    let (inverse, inverse_report) = match evaluate(
        &renderer,
        args,
        Cow::Borrowed(&toml),
        Selection {
            source: via,
            target: source,
            mode: inverse_mode,
            destination: &reconstructed_name,
            bound,
            records,
            compact: compact_records(args, via, source, &toml)?,
        },
        limits,
    ) {
        Ok(result) => result,
        Err(failure) => {
            return provider_failure_result(
                failure.error,
                &failure.provider_diagnostics,
                limits.report_bytes.min(limits.memory_bytes / 8),
                args.json,
            );
        }
    };
    let reconstructed = inverse
        .generation
        .get("result")
        .ok_or_else(|| Error::missing("actual reconstructed JSON"))?;
    let json_bytes = reconstructed.read_bytes(
        limits.output_bytes.min(limits.memory_bytes / 16),
        &NeverCancel,
    )?;
    let equal = relation_holds(source, &bound, compared, &json_bytes, relation, limits)?;
    if !equal {
        return Err(Error::invalid(
            "roundtrip_relation_failed",
            format!(
                "actual {} -> {} -> {} reconstruction does not satisfy {relation}; prior output retained",
                source.id(),
                via.id(),
                source.id()
            ),
        ));
    }
    let request = format!(
        "roundtrip-{}",
        sha256(
            format!(
                "regen.roundtrip/1\n{original_digest}\n{}\n{}\n{relation}{}",
                forward_output.metadata.digest(),
                reconstructed.metadata.digest(),
                formatted_output.map_or_else(String::new, |output| format!(
                    "\npreformat\n{}",
                    output.metadata.digest()
                ))
            )
            .as_bytes()
        )
    );
    let mut report = json!({
        "format":"regen.roundtrip/1","request_id":request,
        "input":{"path":input_path,"sha256":original_digest,"bytes":original.len()},
        "relation":{"selected":relation,"verdict":"pass","object_order":"significant","number":"exact_lexeme","scope":"actual selected forward and inverse implementation outputs; not independent domain qualification"},
        "forward_output":forward_output.metadata,"reconstructed_output":reconstructed.metadata,
        "forward":forward_report,"inverse":inverse_report,
        "checks":{"forward_format_validity":"pass","reconstruction_format_validity":"pass","selected_reconstruction_relation":"pass",
            "forward_domain_validation":"not_run","independent_implementation_equivalence":"not_run"},
        "capture_limitations":build::host::CAPTURE_LIMITATION,"qualification":"not_claimed"
    });
    let mut stages = vec![("forward", &forward), ("inverse", &inverse)];
    if let (Some((evaluation, stage_report)), Some(output), Some(formatted)) =
        (&formatting, formatted_output, &formatted)
    {
        let dispositions = evaluation
            .generation
            .get("dispositions")
            .ok_or_else(|| Error::missing("native formatting dispositions"))?
            .read_bytes(
                limits.report_bytes.min(limits.memory_bytes / 16),
                &NeverCancel,
            )?;
        // A compact record is read with the two unit tables the stage wrote beside it.
        let table = |id: &str| {
            evaluation
                .generation
                .get(id)
                .map(|table| {
                    table.read_bytes(
                        limits.report_bytes.min(limits.memory_bytes / 16),
                        &NeverCancel,
                    )
                })
                .transpose()
        };
        let (source_units, output_units) = (table("source-units")?, table("output-units")?);
        let (kept, total, excluded) = value_coverage_of(
            &dispositions,
            source_units.as_deref().zip(output_units.as_deref()),
            limits,
        )?
        .ok_or_else(|| Error::missing("native formatting typed-value dispositions"))?;
        // Each statement below is computed here from the actual stage bytes.
        let stable =
            regen_formats::serialize_in(source, formatted, &bound, limits, &NeverCancel, true)?[..]
                == formatted[..];
        let original_values =
            relation_holds(source, &bound, &original, &json_bytes, values, limits)?;
        let original_bytes =
            relation_holds(source, &bound, &original, &json_bytes, "bytes", limits)?;
        report["preformat"] = json!({
            "mode":"native","profile":source.id(),"original_bytes":"retained at the input path and identified by input.sha256",
            "formatted_output":output.metadata,"compared_input":"formatted_output",
            "typed_values":{"kept":kept,"total":total},"other_units_excluded":excluded,
            "stable_when_formatted_again":stable,
            "original_relations":{values:original_values,"bytes":original_bytes},
            "stage":stage_report
        });
        stages.insert(0, ("preformat", evaluation));
    }
    let mut owned = Vec::new();
    for (prefix, evaluation) in stages {
        for (id, destination) in &evaluation.destinations {
            let artifact = evaluation
                .generation
                .get(id)
                .ok_or_else(|| Error::missing("selected native stage output"))?;
            let path = if id == "result" {
                destination.clone()
            } else {
                format!("{prefix}/{destination}")
            };
            owned.push((
                path,
                artifact.metadata.media_type().to_owned(),
                artifact.read_bytes(
                    limits.output_bytes.min(limits.memory_bytes / 16),
                    &NeverCancel,
                )?,
            ));
        }
    }
    let mut report_bytes = BoundedBytes::new(limits.report_bytes.min(limits.memory_bytes / 16));
    serde_json::to_writer(&mut report_bytes, &report)
        .map_err(|_| Error::limit("roundtrip report"))?;
    owned.push((
        "regen-roundtrip.json".into(),
        "application/json".into(),
        Cow::Owned(report_bytes.into_bytes()),
    ));
    let files = owned
        .iter()
        .map(|(path, media, bytes)| crate::project_cli::File {
            path: path.clone(),
            media,
            bytes,
        })
        .collect::<Vec<_>>();
    let (generation, destinations) = crate::project_cli::stage(&files, &request, limits)?;
    report["inventory"] = parse_json(&generation.inventory_json()?)?;
    let initial = installation(root.install(&generation, &destinations, output, limits));
    let code = report_installation(&mut report, &root, output, initial, limits, true);
    if code == 0 {
        report["message"] = json!(format!(
            "Roundtrip {relation}: pass. Installed {output}/{}{forward_name}, {reconstructed_name} and regen-roundtrip.json.",
            if preformat {
                format!("{formatted_name}, ")
            } else {
                String::new()
            }
        ));
    }
    Ok((report, code))
}

/// The documentation owner supplies captured bytes; no filesystem/output argument
/// or authored command enters this fixed native conversion path.
#[cfg(feature = "documentation")]
pub(super) struct DocumentationProducer(Renderer);
#[cfg(feature = "documentation")]
impl DocumentationProducer {
    pub(super) fn new(limits: &Limits) -> Result<Self> {
        Ok(Self(Renderer::new(limits)?))
    }
    pub(super) fn transform(
        &self,
        input: &[u8],
        source: Profile,
        target: Profile,
        limits: &Limits,
    ) -> Result<(build::Evaluation, Value)> {
        let mode = match (source, target) {
            // Pre-formatting: the input written by its own format's native writer.
            _ if source == target => "same-profile",
            (Profile::Json, Profile::Toml) => "json-to-toml-checked",
            (Profile::Toml, Profile::Json) => "toml-to-json-checked",
            (Profile::Yaml, Profile::Json) => "yaml-to-json-checked",
            _ => {
                return Err(Error::invalid(
                    "docs_format",
                    "unregistered documentation conversion",
                ));
            }
        };
        let args = Args::parse(vec!["documentation-showcase".into()])?;
        evaluate(
            &self.0,
            &args,
            Cow::Borrowed(input),
            Selection {
                source,
                target,
                mode,
                destination: destination(target),
                bound: regen_formats::Context::default(),
                records: true,
                compact: false,
            },
            limits,
        )
        .map_err(|failure| failure.error)
    }
}

/// The conversion `--conversion MODE` names between two profiles, as `convert` and `measure` select it: a mode
/// this build declares from the one to the other, or `conversion_profile`.
pub(super) fn named_conversion(
    named: &str,
    source: Profile,
    target: Profile,
) -> Result<&'static str> {
    regen_formats::data_conversions()
        .chain(regen_formats::REQUIREMENTS_CONVERSIONS)
        .find(|(mode, from, to)| *mode == named && *from == source && *to == target)
        .map(|(mode, ..)| *mode)
        .ok_or_else(|| {
            Error::new(
                Disposition::Unsupported,
                "conversion_profile",
                format!(
                    "{named} is not a conversion this build declares from {} to {}",
                    source.id(),
                    target.id()
                ),
            )
        })
}
/// The checked conversion mode between two profiles, as `convert` selects it.
pub(super) fn conversion_mode(source: Profile, target: Profile) -> Result<&'static str> {
    if source == target && source != Profile::Html {
        return Ok("same-profile");
    }
    regen_formats::conversion_mode(source, target).ok_or_else(|| Error::new(Disposition::Unsupported, "conversion_profile",
        if regen_formats::is_requirements(source) || regen_formats::is_requirements(target) { "this build declares no conversion between these two formats" }
        else { "no checked conversion for this pair; see regen capabilities for available conversions" }))
}
/// What one executed conversion retained: the primary output and its three native records.
pub(super) struct Stage {
    pub(super) result: Vec<u8>,
    pub(super) inventory: Vec<u8>,
    pub(super) dispositions: Vec<u8>,
    pub(super) provenance: Vec<u8>,
    /// The unit tables of a stage whose records are compact: the source's, then the output's.
    pub(super) units: Option<(Vec<u8>, Vec<u8>)>,
}
/// Measurement runs the same fixed native conversion path on captured bytes and
/// reads the records that path wrote; it adds no conversion of its own.
pub(super) struct MeasureProducer(Renderer);
impl MeasureProducer {
    pub(super) fn new(limits: &Limits) -> Result<Self> {
        Ok(Self(Renderer::new(limits)?))
    }
    #[cfg(test)]
    pub(super) fn transform(
        &self,
        args: &Args,
        input: &[u8],
        source: Profile,
        target: Profile,
        limits: &Limits,
    ) -> std::result::Result<Stage, build::EvaluationFailure> {
        self.transform_in(
            args,
            input,
            source,
            target,
            &regen_formats::Context::default(),
            limits,
        )
    }
    /// [`MeasureProducer::transform`] under the resources a requirements format reads.
    pub(super) fn transform_in(
        &self,
        args: &Args,
        input: &[u8],
        source: Profile,
        target: Profile,
        bound: &regen_formats::Context<'_>,
        limits: &Limits,
    ) -> std::result::Result<Stage, build::EvaluationFailure> {
        self.transform_as(args, input, source, target, None, bound, limits)
    }
    /// [`MeasureProducer::transform_in`] with the conversion named where the two formats alone do not select it
    /// (`--conversion MODE`); `None` is the one conversion this build declares between them.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn transform_as(
        &self,
        args: &Args,
        input: &[u8],
        source: Profile,
        target: Profile,
        mode: Option<&'static str>,
        bound: &regen_formats::Context<'_>,
        limits: &Limits,
    ) -> std::result::Result<Stage, build::EvaluationFailure> {
        let failed = |error| build::EvaluationFailure {
            error,
            provider_diagnostics: build::ProviderDiagnostics::default(),
        };
        let mode = match mode {
            Some(mode) => mode,
            None => conversion_mode(source, target).map_err(failed)?,
        };
        let compact = compact_records(args, source, target, input).map_err(failed)?;
        let (evaluation, _) = evaluate(
            &self.0,
            args,
            Cow::Borrowed(input),
            Selection {
                source,
                target,
                mode,
                destination: destination(target),
                bound: *bound,
                records: true,
                compact,
            },
            limits,
        )?;
        let read = |id: &str, maximum: u64| -> Result<Vec<u8>> {
            Ok(evaluation
                .generation
                .get(id)
                .ok_or_else(|| Error::missing("native conversion output"))?
                .read_bytes(maximum, &NeverCancel)?
                .into_owned())
        };
        let (primary, report) = (
            limits.output_bytes.min(limits.memory_bytes / 16),
            limits.report_bytes.min(limits.memory_bytes / 16),
        );
        (|| -> Result<Stage> {
            Ok(Stage {
                result: read("result", primary)?,
                inventory: read("output-inventory", report)?,
                dispositions: read("dispositions", report)?,
                provenance: read("provenance", report)?,
                units: if compact {
                    Some((read("source-units", report)?, read("output-units", report)?))
                } else {
                    None
                },
            })
        })()
        .map_err(failed)
    }
}

/// Count what one native dispositions record states: typed-value units kept in
/// the output (mapped, or passed through byte for byte), all typed-value units,
/// and other units the declared normalization excludes.
pub(super) fn value_coverage(bytes: &[u8]) -> Option<(u64, u64, u64)> {
    value_coverage_of(
        bytes,
        None,
        &regen_core::capacity::SiteCapacity::LargeV1.limits(),
    )
    .ok()?
}
/// [`value_coverage`] of a record in either form, read one row at a time; a compact record with its unit tables
/// (the source's, then the output's).
pub(super) fn value_coverage_of(
    bytes: &[u8],
    tables: Option<(&[u8], &[u8])>,
    limits: &Limits,
) -> Result<Option<(u64, u64, u64)>> {
    let tables = tables
        .map(|(source, output)| regen_formats::records::Tables::parse(source, output, limits))
        .transpose()?;
    let (mut kept, mut total, mut excluded) = (0, 0, 0);
    regen_formats::records::dispositions(bytes, tables.as_ref(), limits, |record| {
        if record.unit.universe == regen_core::contracts::Universe::TypedValues {
            total += 1;
            if matches!(record.disposition.as_str(), "mapped" | "passthrough") {
                kept += 1;
            }
        } else if record.disposition == "excluded" {
            excluded += 1;
        }
        Ok(())
    })?;
    Ok((total > 0).then_some((kept, total, excluded)))
}

/// Whether a reconstruction holds the selected relation to its source: bytes, or the value relation of the source's profile.
fn relation_holds(
    profile: Profile,
    bound: &regen_formats::Context<'_>,
    original: &[u8],
    reconstructed: &[u8],
    relation: &str,
    limits: &Limits,
) -> Result<bool> {
    if relation == "bytes" || profile == Profile::Json {
        return reconstruction_equal(original, reconstructed, relation, limits);
    }
    if relation != regen_formats::measure::laws::value_relation(profile) {
        return Err(Error::invalid(
            "roundtrip_relation",
            "unknown reconstruction relation",
        ));
    }
    regen_formats::measure::laws::values_equal_in(
        profile,
        original,
        reconstructed,
        bound,
        limits,
        &NeverCancel,
    )
}
pub(super) fn reconstruction_equal(
    original: &[u8],
    reconstructed: &[u8],
    relation: &str,
    limits: &Limits,
) -> Result<bool> {
    match relation {
        "bytes" => Ok(original == reconstructed),
        // Exact numeric lexemes and object-member order remain significant.
        // Only syntax/trivia and string-escape spelling normalize.
        "json-values" => {
            Ok(
                regen_formats::serialize(Profile::Json, original, limits, &NeverCancel, false)?
                    == regen_formats::serialize(
                        Profile::Json,
                        reconstructed,
                        limits,
                        &NeverCancel,
                        false,
                    )?,
            )
        }
        _ => Err(Error::invalid(
            "roundtrip_relation",
            "unknown reconstruction relation",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn available_profile_bindings_identify_the_defining_document()
    -> std::result::Result<(), Box<dyn std::error::Error>> {
        for &(_, profile) in FORMATS.iter().filter(|(_, p)| p.available()) {
            let binding = data_profile(profile)?;
            let document: Value = serde_json::from_slice(profile.contract())?;
            assert_eq!(binding.digest(), sha256(profile.contract()));
            assert!(
                document.get("id").and_then(Value::as_str) == Some(binding.id())
                    || document
                        .get("profiles")
                        .and_then(Value::as_array)
                        .is_some_and(|profiles| {
                            profiles.iter().any(|row| {
                                row.get("id").and_then(Value::as_str) == Some(binding.id())
                            })
                        }),
                "{}",
                binding.id()
            );
        }
        Ok(())
    }
    #[test]
    fn formats_conversions_and_help_are_one_list() {
        // The seven formats of every build lead the list in the order the help always named them.
        assert_eq!(
            FORMATS[..7]
                .iter()
                .map(|(name, _)| *name)
                .collect::<Vec<_>>(),
            [
                "json",
                "yaml",
                "toml",
                "jsonl",
                "commonmark",
                "yaml-frontmatter",
                "toml-frontmatter"
            ]
        );
        assert!(
            crate::EXPERT_HELP.contains(HELP_FORMATS)
                && help(crate::EXPERT_HELP).contains(&help_formats())
        );
        if FORMATS.len() == 7 {
            assert_eq!(help(crate::EXPERT_HELP), crate::EXPERT_HELP);
        }
        for (name, listed) in FORMATS {
            assert_eq!(format_name(*listed), Some(*name));
            assert!(
                profile(name).is_ok_and(|found| found == *listed)
                    || profile(name).is_err_and(|error| error.code == "format_feature"),
                "{name}"
            );
        }
        // A format a feature adds is named in every build and listed only with its feature.
        for &(name, _) in FEATURE_FORMATS {
            assert!(
                FORMATS.iter().any(|(listed, _)| *listed == name)
                    || profile(name).is_err_and(|error| error.code == "format_feature"),
                "{name}"
            );
        }
        assert!(profile("no-such-format").is_err_and(|error| error.code == "usage"));
        let all = conversions();
        let normalized = FORMATS
            .iter()
            .filter(|(_, profile)| *profile != Profile::Html)
            .count();
        assert_eq!(
            all.iter()
                .take(normalized)
                .map(|(mode, from, to)| (*mode, from == to))
                .collect::<Vec<_>>(),
            vec![("same-profile", true); normalized]
        );
        assert_eq!(
            all.iter()
                .skip(normalized)
                .take(3)
                .copied()
                .collect::<Vec<_>>(),
            [
                ("json-to-toml-checked", "json", "toml"),
                ("yaml-to-json-checked", "yaml", "json"),
                ("toml-to-json-checked", "toml", "json")
            ]
        );
        for (mode, from, to) in all
            .iter()
            .skip(normalized + regen_formats::DATA_CONVERSIONS.len())
        {
            assert!(
                (regen_formats::REQUIREMENTS_MODES.contains(mode)
                    || regen_formats::data_conversions().any(|(id, ..)| id == mode))
                    && [from, to]
                        .iter()
                        .all(|name| FORMATS.iter().any(|(listed, _)| listed == *name)),
                "{mode}"
            );
        }
    }
    #[test]
    fn a_format_command_runs_bounded_unless_it_names_a_requirements_format_or_a_capacity() {
        let limits = |arguments: &[&str]| {
            capacity_limits(
                &Args::parse(arguments.iter().map(|part| (*part).to_owned()).collect()).unwrap(),
            )
        };
        let (bounded, large) = (
            Limits::bounded(),
            regen_core::capacity::SiteCapacity::LargeV1.limits(),
        );
        let same = |found: Limits, wanted: &Limits| {
            (found.report_bytes, found.memory_bytes, found.units)
                == (wanted.report_bytes, wanted.memory_bytes, wanted.units)
        };
        assert!(same(
            limits(&["convert", "--from", "json", "--to", "toml"]).unwrap(),
            &bounded
        ));
        assert!(
            same(limits(&["normalize", "--format", "reqif"]).unwrap(), &large)
                && same(
                    limits(&["convert", "--from", "json", "--to", "sysml"]).unwrap(),
                    &large
                )
        );
        assert!(
            same(
                limits(&["normalize", "--format", "reqif", "--capacity", "bounded"]).unwrap(),
                &bounded
            ) && same(
                limits(&["normalize", "--format", "json", "--capacity", "large"]).unwrap(),
                &large
            )
        );
        assert_eq!(
            limits(&["normalize", "--format", "json", "--capacity", "huge"])
                .unwrap_err()
                .code,
            "site_capacity"
        );
        assert_eq!(
            (large.report_bytes, large.memory_bytes),
            (64 * 1024 * 1024, 1024 * 1024 * 1024)
        );
    }
}
