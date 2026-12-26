// SPDX-License-Identifier: Apache-2.0
//! Ordinary controls over the existing format providers, evaluator and installer.
use super::*;
use regen_core::{ArtifactStorage, BindingStorage, BorrowedReader, BoundedBytes, evidence};
use regen_formats::{
    Profile,
    provider::{FormatProvider, with_descriptor_limits},
    route::{Model, Plain, Route},
    source::RunPath,
};
use serde_json::{Value, json};
use std::borrow::Cow;
use std::sync::atomic::AtomicBool;
#[cfg(any(test, feature = "evidence-zip"))]
use std::sync::atomic::{AtomicU64, Ordering};
pub(super) mod chain;
#[cfg(feature = "reqif")]
mod exchange;
#[cfg(feature = "imports")]
#[path = "interrupt.rs"]
pub(super) mod interrupt;
#[cfg(feature = "reqif")]
pub(super) mod packed;
pub(super) mod plain;
pub(crate) mod preflight;

/// The installation receipt printed by `convert` and `normalize` with `--json`.
pub(super) const CONVERSION_RECEIPT_FORMAT: &str = "regen.conversion-receipt/2";

/// A chain never handles an exchange archive, even without the ReqIF feature.
pub(super) fn packed_path(path: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("reqifz"))
}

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
        fn large_format(name: &str) -> bool {
            let profile = match canonical_format_name(name) { $($name => Profile::$profile,)+ _ => return false };
            regen_formats::REQUIREMENTS_CONVERSIONS.iter().any(|(_, from, to)| *from == profile || *to == profile)
        }
    }
}
optional_formats!(
    ("csv", "csv", Csv),
    ("asciidoc", "markdown", AsciiDoc),
    ("rst", "rst", Rst),
    ("html", "html-convert", Html),
    ("xml", "xml", Xml),
    ("sql-pg", "sql", SqlPg),
    ("sql-sqlite", "sql", SqlSqlite),
    ("xhtml", "xhtml", Xhtml),
    ("reqif", "reqif", Reqif),
    ("rst-needs", "rst", RstNeeds),
    ("needs-json", "rst", NeedsJson),
    ("sysml", "sysml", Sysml),
    ("sysml-json", "sysml-json", SysmlJson),
    ("compose", "workload", Compose),
    ("quadlet", "workload", Quadlet),
    ("k8s", "workload", K8s),
    ("pod", "workload", Pod),
    ("nixos", "workload", Nixos),
    ("ansible", "workload", Ansible),
    ("terraform", "workload", Terraform),
    ("puppet", "workload", Puppet),
    ("chef", "workload", Chef),
    ("salt", "workload", Salt),
    ("inventory", "foundation", CritxInventory),
    ("packet", "foundation", CritxPacket),
    ("binder", "foundation", CritxBinder),
    ("plan", "foundation", CritxPlan),
    ("add-bundle", "foundation", CritxAddBundle),
    ("record", "foundation", CritxRecord),
    ("policy", "foundation", CertPolicy),
    ("test-discovery", "foundation", CertTestDiscovery),
    ("assurance-case", "foundation", CertAssuranceCase),
    ("examination", "foundation", CertExamination),
);
/// The name the commands give a profile's format.
pub(super) fn format_name(profile: Profile) -> Option<&'static str> {
    FORMATS
        .iter()
        .find(|(_, listed)| *listed == profile)
        .map(|(name, _)| *name)
}
/// The help lists core names even in a minimal build. Keep their profiles beside
/// their names so discovery never has to resolve the strings back to profiles.
fn listed() -> impl Iterator<Item = (Route, &'static str, &'static str)> {
    let normalizations = FORMATS
        .iter()
        .filter_map(|&(name, profile)| Some((Route::normalization(profile)?, name, name)));
    normalizations.chain(Route::checked().filter_map(|route| {
        let (mode, source, target) = route.key();
        // Imports alone link the view library but don't advertise the requirements suite.
        if route.model() == Model::RequirementsView
            && (!cfg!(any(feature = "reqif", feature = "rst", feature = "sysml"))
                || (mode == "reqif-to-needs-config" && !cfg!(feature = "rst")))
        {
            return None;
        }
        Some((route, format_name(source)?, format_name(target)?))
    }))
}

pub(super) fn conversions() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    listed().map(|(route, from, to)| (route.key().0, from, to))
}

pub(super) fn available_conversions()
-> impl Iterator<Item = (Route, Plain, &'static str, &'static str)> {
    listed().filter_map(|(route, from, to)| Some((route, route.plain()?, from, to)))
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
// Framing an HTML fragment with a newline would add a text node.
fn final_newline(source: Profile, target: Profile) -> bool {
    (source, target) != (Profile::Xhtml, Profile::Html)
}
/// The named syntax losses in the selected table; otherwise the shared normalization policy.
fn loss_summary(mode: &str, source: Profile, target: Profile) -> Cow<'static, str> {
    if matches!(
        (source, target),
        (Profile::Html, Profile::Xhtml) | (Profile::Xhtml, Profile::Html)
    ) {
        return Cow::Borrowed(
            "Compared: body element names and nesting, sibling order, decoded text including whitespace, and attributes by name and value. Document framing, an empty head and spelling are not preserved. No sanitization or resource fetching.",
        );
    }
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
/// Names stated by either frontend, including each explicit intermediate.
pub(super) fn stated_formats(
    [from, to, format, via]: [Option<&str>; 4],
) -> impl Iterator<Item = &str> {
    [from, to, format].into_iter().flatten().chain(
        via.into_iter()
            .flat_map(|v| v.split(',').take(chain::MAX_HOPS)),
    )
}

pub(super) fn command_formats(args: &Args) -> impl Iterator<Item = &str> {
    stated_formats(
        ["--from", "--to", "--format", "--via"]
            .map(|flag| args.values.get(flag).map(String::as_str)),
    )
}

/// The limits a format command runs under: a named capacity, as the site and documentation commands select
/// one. `--capacity bounded` is 16 MiB a report and 256 MiB of accounted memory; `--capacity large` is 64 MiB
/// and 1 GiB, the ceiling of every selection. Without the option a command that names a requirements format
/// runs large, since such files are mostly markup, and every other command runs bounded as it always has.
pub(super) fn capacity_limits(args: &Args) -> Result<Limits> {
    capacity(
        args.values.get("--capacity").map(String::as_str),
        command_formats(args),
    )
}

pub(super) fn capacity<'a>(
    selected: Option<&str>,
    mut formats: impl Iterator<Item = &'a str>,
) -> Result<Limits> {
    use regen_core::capacity::SiteCapacity;
    let capacity = match selected {
        Some("bounded") => SiteCapacity::BoundedV1,
        Some("large") => SiteCapacity::LargeV1,
        None if formats.any(large_format) => SiteCapacity::LargeV1,
        None => SiteCapacity::BoundedV1,
        Some(_) => {
            return Err(Error::invalid(
                "site_capacity",
                "unknown capacity; select bounded or large",
            ));
        }
    };
    Ok(capacity.format_limits())
}
/// The capacity to state in a report: the selected one, or the large default of a requirements format. A
/// bounded run that selected nothing states none, as before.
fn stated_capacity(args: &Args, limits: &Limits) -> Option<&'static str> {
    let capacity = regen_core::capacity::SiteCapacity::of_format_limits(limits)
        .or_else(|| regen_core::capacity::SiteCapacity::of(limits))?;
    (args.values.contains_key("--capacity")
        || capacity != regen_core::capacity::SiteCapacity::BoundedV1)
        .then(|| capacity.id())
}
/// Backward-compatible legacy `critx-*` format aliases map to their canonical CLI format names.
pub(super) fn canonical_format_name(name: &str) -> &str {
    match name {
        "critx-inventory" => "inventory",
        "critx-packet" => "packet",
        "critx-binder" => "binder",
        "critx-plan" => "plan",
        "cert-policy" | "critx-cert-policy" => "policy",
        "critx-add-bundle" => "add-bundle",
        "critx-record" => "record",
        _ => name,
    }
}
pub(super) fn profile(name: &str) -> Result<Profile> {
    let canonical = canonical_format_name(name);
    let Some((_, profile)) = FORMATS.iter().find(|(listed, _)| *listed == canonical) else {
        return Err(
            match FEATURE_FORMATS
                .iter()
                .find(|(format, _)| *format == canonical)
            {
                Some((_, feature)) => Error::new(
                    Disposition::Unsupported,
                    "format_feature",
                    if *feature == "sql" {
                        format!("{name} is available with feature sql")
                    } else if canonical == "html" {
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
/// The role of a dump conversion's table mapping, which `--mapping` supplies.
const SQL_TABLES: &str = "sql-tables";
/// The bytes of the resources a command binds, each read once through the command's own capture.
pub(super) struct BoundResources([Option<Vec<u8>>; 3], #[cfg(feature = "sql")] bool);
impl BoundResources {
    pub(super) fn supplied_chain(files: [Option<Vec<u8>>; 3], strict: bool) -> Self {
        #[cfg(not(feature = "sql"))]
        let _ = strict;
        Self(
            files,
            #[cfg(feature = "sql")]
            strict,
        )
    }
    pub(super) fn capture(
        args: &Args,
        limits: &Limits,
        capture: impl Fn(&str, u64) -> Result<Vec<u8>>,
    ) -> Result<Self> {
        let control = limits.control_bytes.min(limits.memory_bytes / 8);
        // A dump's table mapping may be as large as the schema it describes.
        #[cfg(feature = "sql")]
        let mapping = if ["--from", "--to", "--format"].iter().any(|flag| {
            args.values
                .get(*flag)
                .is_some_and(|name| matches!(name.as_str(), "sql-pg" | "sql-sqlite"))
        }) {
            regen_formats::sql::MAPPING_BYTES
        } else {
            control
        };
        #[cfg(not(feature = "sql"))]
        let mapping = control;
        let read = |option: &str| {
            let maximum = if option == "--mapping" {
                mapping
            } else {
                control
            };
            args.values
                .get(option)
                .map(|path| capture(path, maximum))
                .transpose()
        };
        Ok(Self(
            [
                read(RESOURCE_OPTIONS[0])?,
                read(RESOURCE_OPTIONS[1])?,
                read(RESOURCE_OPTIONS[2])?,
            ],
            #[cfg(feature = "sql")]
            args.values.contains_key("--strict"),
        ))
    }
    /// The supplied bytes of `--needs-config`, `--mapping` and `--loss`, in that order.
    pub(super) fn supplied(&self) -> [Option<&[u8]>; 3] {
        let [needs, mapping, loss] = &self.0;
        [needs.as_deref(), mapping.as_deref(), loss.as_deref()]
    }
    pub(super) fn context(
        &self,
        profiles: impl IntoIterator<Item = Option<Profile>> + Clone,
    ) -> regen_formats::Context<'_> {
        #[cfg(not(any(feature = "html-convert", feature = "sql")))]
        let _ = profiles;
        let mapping = self.0[1].as_deref();
        // `--mapping` of a dump conversion is its table mapping, not a requirements mapping.
        #[cfg(feature = "sql")]
        let (mapping, tables) = if !profiles
            .clone()
            .into_iter()
            .flatten()
            .any(regen_formats::is_requirements)
            && profiles
                .clone()
                .into_iter()
                .flatten()
                .any(regen_formats::sql::is_dump)
        {
            (None, mapping)
        } else {
            (mapping, None)
        };
        let mut peers = profiles.clone().into_iter().flatten();
        let rst_markup = peers
            .next()
            .zip(peers.next())
            .is_some_and(|(a, b)| regen_formats::rst_markup_pair(a, b));
        let needs_cert_default = self.0[0].is_none()
            && profiles
                .clone()
                .into_iter()
                .any(|p| p == Some(Profile::CertPolicy))
            && profiles
                .clone()
                .into_iter()
                .any(|p| matches!(p, Some(Profile::RstNeeds | Profile::NeedsJson)));
        let needs_default = self.0[0].is_none()
            && !needs_cert_default
            && profiles
                .clone()
                .into_iter()
                .any(|p| p == Some(Profile::RstNeeds))
            && profiles.clone().into_iter().any(|p| {
                matches!(
                    p,
                    Some(
                        Profile::Csv
                            | Profile::Jsonl
                            | Profile::CritxPlan
                            | Profile::CertAssuranceCase
                            | Profile::CertExamination
                    )
                )
            });
        regen_formats::Context {
            rst_markup,
            #[cfg(feature = "sql")]
            sql: regen_formats::sql::Context {
                codec: None,
                options: regen_formats::sql::Options {
                    tables,
                    strict: self.1,
                },
            },
            #[cfg(feature = "html-convert")]
            html: profiles
                .into_iter()
                .any(|p| matches!(p, Some(Profile::Html | Profile::AsciiDoc)))
                .then_some(&regen_render::html::conversion::READER),
            needs_configuration: self.0[0]
                .as_deref()
                .or_else(|| needs_cert_default.then_some(regen_formats::DEFAULT_CERT_NEEDS_CONFIG))
                .or_else(|| needs_default.then_some(regen_formats::DEFAULT_NEEDS_CONFIG)),
            mapping,
            loss: self.0[2].as_deref(),
            ..Default::default()
        }
    }
}
pub(super) fn destination(profile: Profile) -> &'static str {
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
        | Profile::Json => "result.json",
        Profile::Jsonl => "result.jsonl",
        Profile::Csv => "result.csv",
        Profile::SqlPg | Profile::SqlSqlite => "result.sql",
        Profile::Yaml => "result.yaml",
        Profile::Toml => "result.toml",
        Profile::AsciiDoc => "result.adoc",
        Profile::Xml => "result.xml",
        Profile::Xhtml => "result.xhtml",
        Profile::Reqif => "result.reqif",
        Profile::Html => "result.html",
        Profile::Rst | Profile::RstNeeds => "result.rst",
        Profile::NeedsJson => "needs.json",
        Profile::SysmlJson => "result.sysml.json",
        Profile::Sysml => "result.sysml",
        Profile::Compose => "result.compose.yaml",
        Profile::Quadlet => "result.container",
        Profile::K8s => "result.k8s.yaml",
        Profile::Pod => "result.pod.json",
        Profile::Nixos => "result.nixos.json",
        Profile::Ansible => "result.ansible.yaml",
        Profile::Terraform => "result.tf",
        Profile::Puppet => "result.pp",
        Profile::Chef => "result.rb",
        Profile::Salt => "result.sls",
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
    serde_json::to_writer(&mut bytes, value).map_err(|_serialization| {
        bytes.write_error(
            if limits.control_bytes <= limits.memory_bytes / 8 {
                "control_bytes"
            } else {
                "memory_bytes"
            },
            "format CLI control bytes",
        )
    })?;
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
#[derive(Clone, Copy)]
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
    /// Whether the plan declares the output inventory. A conversion at `--evidence none` declares its result
    /// alone.
    inventory: bool,
    /// Whether `--evidence` governs the run (`convert` and `normalize`): its records feed a companion and are
    /// never installed themselves, and a compact record of a profile without a typed-value address model
    /// states its rows by occurrence.
    evidence: bool,
    /// Counts each source unit's outcome for a summary, where the run declares no record.
    tally: Option<&'a regen_formats::records::Tally>,
    /// The path the providers take: plain for `convert` and `normalize` at `--evidence none`, which read, convert
    /// and write and build no evidence model; the evidence path for every other run.
    path: RunPath,
}
pub(super) const QUICK_HINT: &str =
    "; regen convert, which keeps no record unless asked, writes the output alone";
/// The remedy a conversion under `--evidence` names where its record stopped it.
pub(super) const EVIDENCE_HINT: &str = "; --evidence none writes the result without a record";
/// The remedy where a record or summary of `convert` or `normalize` was refused for its unit population.
pub(super) const POPULATION_RECORD_HINT: &str =
    "Try --evidence none, which counts no units, or convert the document in parts. ";
/// How the remedy for memory a record or summary needed begins: the level that keeps none comes first.
pub(super) const RECORD_MEMORY_HINT: &str = "Try --evidence none";
/// A count with thousands separators, as the guide writes it.
fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut text = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}
/// State the observed charge, binding budget and remedy on every conversion path.
fn refusal_message(limits: &Limits, error: &Error) -> Option<String> {
    let refusal = regen_formats::source::Refusal::of(error)?;
    let message = refusal.what;
    // Chains restore the total and name of the binding ceiling before reporting.
    // Only a writer's own smaller memory allowance remains below `output_bytes`.
    let refusal = if refusal.limit == "output_bytes" && refusal.allowed < limits.output_bytes {
        regen_formats::source::Refusal {
            limit: "memory_bytes",
            ..refusal
        }
    } else {
        refusal
    };
    let number = |value: u64| grouped(value);
    let word = refusal.quantity;
    let observed = if refusal.exact {
        format!("{} {word} needed", number(refusal.observed))
    } else if refusal.observed <= refusal.allowed.saturating_add(1) {
        format!("more than {} {word} needed", number(refusal.allowed))
    } else {
        format!("at least {} {word} needed", number(refusal.observed))
    };
    let largest = regen_core::capacity::SiteCapacity::LargeV1.format_limits();
    let remedy = match refusal.limit {
        "memory_bytes" | "scalar_bytes" => {
            // The same share of the largest capacity's budget as the refused allowance is of this one's.
            let larger = u64::try_from(
                u128::from(refusal.allowed) * u128::from(largest.memory_bytes)
                    / u128::from(limits.memory_bytes.max(1)),
            )
            .unwrap_or(u64::MAX);
            if refusal.allowed >= larger {
                "At the largest memory capacity; convert the document in parts. ".to_owned()
            } else if refusal.observed > larger {
                "No capacity admits this allocation; convert the document in parts. ".to_owned()
            } else if refusal.exact && message == "format parser memory/input admission" {
                "The refused parser admission fits --capacity large; other stages may still refuse. Convert the document in parts. ".to_owned()
            } else {
                // The whole demand is not known: no capacity is named that might refuse as well.
                format!(
                    "Convert the document in parts; --capacity large allows {} bytes. ",
                    number(larger)
                )
            }
        }
        "depth" | "alias_depth" => {
            "No capacity changes nesting limits; reduce the nesting or convert the document in parts. "
                .to_owned()
        }
        "expansion_nodes" => {
            "No capacity changes the expansion limit; expand fewer aliases or entities. ".to_owned()
        }
        "fields_per_record" | "attributes_per_element" | "name_bytes" | "field_bytes" => {
            "No capacity changes it; shorten or split what exceeds it. ".to_owned()
        }
        "records" => "No capacity changes it; convert the table in parts. ".to_owned(),
        "max_elements" => "Increase --max-elements or split the input. ".to_owned(),
        "trace_bytes" => "Lower --max-elements or split the input. ".to_owned(),
        // A chain can leave a writer less than a full byte budget. Switching
        // capacities only raises report, memory and source-unit ceilings.
        "report_bytes" if largest.report_bytes > refusal.allowed
            && largest.report_bytes >= refusal.observed => {
            format!("Try --capacity large ({} {word}) or split the input. ", number(largest.report_bytes))
        }
        _ => "No capacity admits more; convert the document in parts. ".to_owned(),
    };
    Some(format!(
        "Limit {} ({message}): {observed}, {} {word} allowed. {remedy}",
        refusal.limit,
        number(refusal.allowed)
    ))
}
fn population_advice(error: &mut Error, limits: &Limits, observed: u64, exact: bool) {
    let mut advice = format!(
        "Source units: observed {}{observed}, allowed {}; {}.",
        if exact { "" } else { "at least " },
        limits.units,
        regen_core::capacity::admitting_format_population(limits, observed, exact)
    );
    // The operation wrapper carries only a generic status. Keep its detailed
    // provider record separately, and reserve the message for the actual limit.
    if error.code == "provider_operation" {
        error.message = advice;
    } else {
        advice.push(' ');
        error.message.insert_str(0, &advice);
    }
}

pub(super) fn capacity_hint(error: &mut Error, limits: &Limits, optional_record: bool) {
    if error.disposition != Disposition::LimitExceeded {
        return;
    }
    let Some(charge) = error.refusal.as_deref().copied() else {
        return;
    };
    if charge.budget == "units" {
        population_advice(error, limits, charge.observed, charge.exact);
        if optional_record {
            error.message.insert_str(0, POPULATION_RECORD_HINT);
        }
    } else if let Some(message) = refusal_message(limits, error) {
        error.message = message.trim_end().to_owned();
        if optional_record && charge.for_record {
            error
                .message
                .insert_str(0, "Try --evidence none if you need only the result. This skips record accounting; other limits still apply. ");
        }
    }
}

pub(super) fn trace_size_error(length: usize, limits: &Limits) -> Error {
    let mut error = regen_formats::source::Refusal {
        limit: "trace_bytes",
        what: "element trace",
        observed: length as u64,
        allowed: 4 << 20,
        quantity: regen_core::Quantity::Bytes,
        exact: true,
    }
    .record();
    capacity_hint(&mut error, limits, false);
    error
}

fn limit_hint(
    failure: &mut build::EvaluationFailure,
    command: &str,
    limits: &Limits,
    selection: &Selection<'_>,
) {
    let error = &mut failure.error;
    let optional = matches!(command, "convert" | "normalize") && selection.evidence;
    capacity_hint(error, limits, optional);
    if error.count_depth_limit == Some(regen_core::CountDepthLimit::DispositionsOrProvenance) {
        error
            .message
            .push_str("; the record exceeds the value count or nesting limit");
        error
            .message
            .push_str(if optional { EVIDENCE_HINT } else { QUICK_HINT });
    } else if error
        .refusal
        .as_ref()
        .is_some_and(|r| r.budget == "report_bytes")
    {
        if selection.compact {
            error.message.push_str(&format!(
                " The compact record exceeds the {}-byte record limit",
                limits.report_bytes
            ));
        } else if !regen_formats::records::addressed(selection.source)
            || !regen_formats::records::addressed(selection.target)
        {
            error.message.push_str(" This pair has no compact records");
        }
        error
            .message
            .push_str(if optional { EVIDENCE_HINT } else { QUICK_HINT });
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

fn prepare<'a>(
    controls: &mut Controls<'a>,
    input: Cow<'a, [u8]>,
    selection: &Selection<'_>,
    implementations: [&Value; 2],
    limits: &Limits,
) -> Result<(Vec<u8>, Value)> {
    #[cfg(test)]
    PLANS.set(PLANS.get() + 1);
    // Format capacities can require the larger population contract. Documentation's
    // per-unit stages keep their existing controls, independent of site capacity.
    let contract = if regen_core::capacity::SiteCapacity::of_format_limits(limits).is_some() {
        regen_core::CommonContract::for_limits(limits)
    } else {
        regen_core::CommonContract::V1
    };
    let common = contract.binding()?;
    let config_schema = binding(
        "urn:regen:formats:config:1",
        regen_formats::CONFIG_SCHEMA_BYTES,
    )?;
    let result_schema = result_schema(selection.compact)?;
    let (conversion_id, conversion_bytes) =
        regen_formats::conversion_contract(selection.source, selection.target);
    let conversion_schema = binding(conversion_id, conversion_bytes)?;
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
        (conversion_id, conversion_bytes),
        ("urn:regen:formats:loss:1", regen_formats::LOSS_SCHEMA_BYTES),
    ]
    .into_iter()
    // A compact run also binds the result schema that admits the carriers, and the three carrier contracts it refers to.
    .chain(COMPACT_SCHEMAS.into_iter().filter(|_| selection.compact))
    // The compact /2 carriers reference common:2 even when the plan itself fits common:1.
    .chain(
        (selection.compact || contract == regen_core::CommonContract::V2).then(|| {
            (
                regen_core::CommonContract::V2.id(),
                regen_core::COMMON_SCHEMA_V2_BYTES,
            )
        }),
    )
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
            if id == regen_core::CommonContract::V2.id() {
                regen_core::CommonContract::V2.binding()?
            } else if id == regen_core::CommonContract::V1.id() {
                regen_core::CommonContract::V1.binding()?
            } else {
                binding(id, bytes)?
            },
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
    #[cfg(feature = "sql")]
    for (role, data, profile) in [
        (
            "sql-tables",
            selection.bound.sql.options.tables,
            Profile::Toml,
        ),
        (
            "sql-strict",
            selection
                .bound
                .sql
                .options
                .strict
                .then_some(b"true".as_slice()),
            Profile::Json,
        ),
    ] {
        if let Some(data) = data {
            let artifact = controls.add(
                role,
                role,
                media(profile),
                data_profile(profile)?,
                data.to_vec(),
            )?;
            resources.push(resource(role, artifact, "data"));
        }
    }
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
        "loss_policy":{"artifact":loss,"schema":loss_schema},"final_newline":final_newline(selection.source, selection.target)});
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
    if !regen_formats::rst_markup_pair(selection.source, selection.target)
        && (regen_formats::has_document_view(selection.source)
            || regen_formats::has_document_view(selection.target))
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
        if !selection.records && matches!(id, "dispositions" | "provenance")
            || !selection.inventory && id == "output-inventory"
        {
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
    if let Some((error, next)) = removed_selection(args) {
        if !args.json {
            return Err(error);
        }
        let mut document = error_value(&error);
        set(&mut document, "next", next);
        return Ok((document, error_code(&error)));
    }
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
                "--evidence",
                #[cfg(feature = "sql")]
                "--strict",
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
                "--via",
                "--needs-config",
                "--mapping",
                "--loss",
                "--capacity",
                "--evidence",
                #[cfg(feature = "sql")]
                "--strict",
            ]
        },
        false,
    )?;
    let via = args.values.get("--via").map(String::as_str);
    let direct_level = via.is_none().then(|| evidence_level(args)).transpose()?;
    let source = profile(args.get(if normalize { "--format" } else { "--from" })?)?;
    let target = if normalize {
        source
    } else {
        profile(args.get("--to")?)?
    };
    let plan = chain::select(
        source,
        target,
        args.values.get("--conversion").map(String::as_str),
        via,
    )?;
    let level = match direct_level {
        Some(level) => level,
        None => chain::level(via, evidence_level(args))?,
    };
    preflight::temporary(&level, command_formats(args))?;
    #[cfg(feature = "sql")]
    if let chain::Plan::Direct(route) = &plan {
        sql::options(args, source, target, route.key().0)?;
    }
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
    let root = HostRoot::authorize(args.root_path())?;
    let default = destination(target);
    #[cfg(feature = "reqif")]
    let mut container = if via.is_none() {
        packed::open(&root, args, source, target, limits)?
    } else {
        None
    };
    #[cfg(feature = "reqif")]
    let exchange_default = container.as_ref().map(|exchange| {
        if normalize {
            "result.reqifz".into()
        } else {
            exchange.default_destination(default)
        }
    });
    #[cfg(feature = "reqif")]
    let default = exchange_default.as_deref().unwrap_or(default);
    let destination = args
        .values
        .get("--destination")
        .map_or(default, String::as_str);
    // The names a run at `summary` or `complete` declares beside the result (its records, inside the
    // evaluation, and the companion) are refused at every level, as the destination and as its leading
    // component, so that a destination is acceptable at every level or at none.
    let leading = destination.split('/').next().unwrap_or(destination);
    if !regen_core::portable_path(destination)
        || RECORD_FILES
            .iter()
            .chain(&COMPANION_FILES)
            .any(|reserved| leading.eq_ignore_ascii_case(reserved))
    {
        return Err(Error::invalid(
            "usage",
            "destination must be a portable path distinct from format reports and evidence companions, also in its first directory",
        ));
    }
    let route = match plan {
        chain::Plan::Direct(route) => route,
        chain::Plan::Via(chain) => {
            return chain::install(&chain, &root, args, destination, &level, limits);
        }
    };
    let (mode, ..) = route.key();
    let path = run_path(&level);
    let kept = path == RunPath::Evidence;
    let mut installed = vec![json!({"artifact_id":"result","relative_path":destination})];
    let resources =
        || BoundResources::capture(args, limits, |path, maximum| root.capture(path, maximum));
    let product = plain::Product { route, destination };
    #[cfg(feature = "reqif")]
    if let Some(exchange) = container.as_mut() {
        return packed::run(
            exchange,
            &root,
            args,
            &product,
            &resources()?,
            &level,
            limits,
        );
    }
    let (report, companion, initial) = if !kept {
        match product.install(&root, args, &resources()?, limits)? {
            Ok((report, initial)) => (report, None, initial),
            Err(error) => return plain::failure(error, limits, args),
        }
    } else {
        let input = root.capture(
            input_path,
            limits.stream_bytes.min(limits.input_resource_bytes),
        )?;
        #[cfg(feature = "sql")]
        sql::admit_input(source, target, input.len(), limits)?;
        let bound = resources()?;
        let renderer = Renderer::new(limits)?;
        let at = At {
            renderer: &renderer,
            args,
            level: &level,
            source,
            target,
            mode,
            destination,
            bound: bound.context([Some(source), Some(target)]),
        };
        let Converted {
            evaluation,
            report,
            companion,
            request,
        } = match at.convert_on(path, &input, limits) {
            Ok(converted) => converted,
            Err(failure) => {
                return provider_failure_result(
                    failure.error,
                    &failure.provider_diagnostics,
                    limits.report_bytes.min(limits.memory_bytes / 8),
                    args.json,
                );
            }
        };
        let product = evaluation
            .generation
            .get("result")
            .ok_or_else(|| Error::missing("converted result"))?;
        let staged = match &companion {
            None => None,
            Some(kept) => {
                let bytes = product.read_bytes(limits.output_bytes, &NeverCancel)?;
                installed.push(json!({"artifact_id":"evidence","relative_path":kept.name}));
                Some(project_cli::stage(
                    &[project_cli::File {
                        path: destination.into(),
                        media: product.metadata.media_type(),
                        bytes: &bytes,
                    }],
                    &request,
                    limits,
                )?)
            }
        };
        let (generation, destinations) = staged.as_ref().map_or(
            (&evaluation.generation, &evaluation.destinations),
            |(g, d)| (g, d),
        );
        let initial = installation(kept_cli::install(
            &root,
            generation,
            destinations,
            output,
            limits,
            companion.as_ref(),
        ));
        (report, companion, initial)
    };
    finish(
        Delivery {
            report,
            companion,
            destinations: installed,
            initial,
        },
        &root,
        args,
        destination,
        &level,
        limits,
    )
}

struct Delivery {
    report: Value,
    companion: Option<Kept>,
    destinations: Vec<Value>,
    initial: build::host::InstallObservation,
}

fn finish(
    delivery: Delivery,
    root: &HostRoot,
    args: &Args,
    destination: &str,
    level: &evidence::Level,
    limits: &Limits,
) -> Result<(Value, u8)> {
    let Delivery {
        mut report,
        companion,
        destinations: installed,
        initial,
    } = delivery;
    let input_path = args.get("--input")?;
    let root_path = args.values.get("--root").map_or(".", String::as_str);
    let output = args.get("--output")?;
    let kept = level.recording.is_some();
    let convenience = report
        .as_object_mut()
        .ok_or_else(|| Error::missing("conversion report"))?
        .entry("convenience")
        .or_insert_with(|| json!({}));
    set(convenience, "input", json!(input_path));
    set(convenience, "root", json!(root_path));
    set(convenience, "output", json!(output));
    let code = report_installation(&mut report, root, output, initial, limits, true);
    // The level, the companion and the destinations are named only from an installation that
    // succeeded: a refused or uncertain one names none of them.
    if code == 0 {
        let mut stated = json!({"level":level.name,"origin":level.origin.as_str()});
        let mut kept_text = String::new();
        if let Some(kept) = &companion {
            // The installer verified these bytes before reporting success.
            let path = format!("{output}/{}", kept.name);
            set(
                &mut stated,
                "companion",
                json!({"path":path,"bytes":kept.length,"sha256":kept.digest}),
            );
            kept_text = format!(
                " and {path} ({} bytes, SHA-256 {})",
                kept.length, kept.digest
            );
        }
        set(&mut report, "evidence", stated);
        set(&mut report, "destinations", json!(installed));
        let origin = match level.origin {
            evidence::Origin::Explicit => "--evidence",
            evidence::Origin::Environment => evidence::ENVIRONMENT,
            evidence::Origin::Project => "the project",
            evidence::Origin::Default => "the default",
        };
        let under = if root_path == "." {
            String::new()
        } else {
            format!(" (under --root {root_path:?})")
        };
        let via = report
            .pointer("/chain/via")
            .and_then(Value::as_array)
            .map_or_else(String::new, |formats| {
                format!(
                    " via {}",
                    formats
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(",")
                )
            });
        let message = format!(
            "Installed {output}/{destination}{kept_text}{under}{via}. Evidence {} from {origin}{}.",
            level.name,
            if kept { "" } else { ": no record kept" }
        );
        set(&mut report, "message", json!(message));
        // Keep the native evaluation intact until the companion has been built.
        // Its plan, nodes and checks are optional details of the CLI receipt.
        let mut receipt = json!({"format": CONVERSION_RECEIPT_FORMAT});
        for key in [
            "disposition",
            "transformation",
            "inventory",
            "convenience",
            "installation_initial",
            "installation",
            "evidence",
            "destinations",
            "message",
            "chain",
            "exchange",
        ] {
            if let Some(value) = report.as_object_mut().and_then(|fields| fields.remove(key)) {
                set(&mut receipt, key, value);
            }
        }
        if kept {
            set(&mut receipt, "evaluation", report);
        }
        return Ok((receipt, code));
    }
    Ok((failed_installation(&report, root_path, output), code))
}
/// The members a conversion's result keeps when nothing was installed: what the installation observed and
/// what to do. Nothing of the candidate (its output, destination, plan, inventory or digests) is named.
pub(super) const FAILED_INSTALLATION_MEMBERS: [&str; 6] = [
    "disposition",
    "transformation",
    "installation",
    "installation_initial",
    "diagnostics",
    "next",
];
/// The failure document of a conversion whose installation did not complete: the installation's observations,
/// its refusal as a diagnostic, and the recovery command for the output directory the caller named.
pub(super) fn failed_installation(report: &Value, root: &str, output: &str) -> Value {
    let error = report
        .pointer("/installation/error")
        .and_then(Value::as_str)
        .unwrap_or("the installation did not complete");
    let code = error
        .split_once(':')
        .map_or("installation", |(code, _)| code.trim());
    let mut document = serde_json::Map::new();
    for name in FAILED_INSTALLATION_MEMBERS {
        if let Some(value) = report.get(name) {
            document.insert(name.to_owned(), value.clone());
        }
    }
    document.insert(
        "diagnostics".into(),
        json!([{"code":code,"severity":"error","message":error,"phase":"installation"}]),
    );
    document.insert(
        "next".into(),
        json!({"action":"needs_operator",
            "command":format!("regen recover --root {root:?} --output {output:?} --action observe --json")}),
    );
    Value::Object(document)
}
/// The command a conversion runs as, on either transport: `normalize` for one format without a named
/// conversion, `convert` for two formats or a named conversion. The command line's `normalize` takes no named
/// conversion, so a tool call and the command it is equivalent to run the same operation.
pub(super) fn conversion_command(from: &str, to: &str, named: bool) -> &'static str {
    if from == to && !named {
        "normalize"
    } else {
        "convert"
    }
}
/// Set one member of a result document.
fn set(document: &mut Value, name: &str, value: Value) {
    if let Some(members) = document.as_object_mut() {
        members.insert(name.to_owned(), value);
    }
}
/// One conversion at its effective level, as the command and the tool run it: the selection that both turn
/// into the same evaluation and the same companion.
pub(super) struct At<'a> {
    pub(super) renderer: &'a Renderer,
    pub(super) args: &'a Args,
    pub(super) level: &'a evidence::Level,
    pub(super) source: Profile,
    pub(super) target: Profile,
    pub(super) mode: &'static str,
    pub(super) destination: &'a str,
    pub(super) bound: regen_formats::Context<'a>,
}
/// What one conversion at a level produced: the evaluation (its result among its outputs), its native report,
/// the companion of `summary` or `complete`, and the request the plan was evaluated under.
pub(super) struct Converted {
    pub(super) evaluation: build::Evaluation,
    pub(super) report: Value,
    pub(super) companion: Option<Kept>,
    pub(super) request: String,
}
fn run_path(level: &evidence::Level) -> RunPath {
    if level.recording.is_some() {
        RunPath::Evidence
    } else {
        RunPath::Plain
    }
}
impl At<'_> {
    /// Evaluate the conversion, and at `summary` or `complete` build its companion before anything is installed
    /// or returned: `complete` reads the compact records of the run; `summary` counts each source unit's outcome
    /// where it is decided and declares no record; `none` declares the result alone.
    pub(super) fn convert(
        &self,
        input: &[u8],
        limits: &Limits,
    ) -> std::result::Result<Converted, build::EvaluationFailure> {
        self.convert_on(run_path(self.level), input, limits)
    }
    fn convert_on(
        &self,
        path: RunPath,
        input: &[u8],
        limits: &Limits,
    ) -> std::result::Result<Converted, build::EvaluationFailure> {
        let kept = path == RunPath::Evidence;
        let summary = matches!(self.level.recording, Some(evidence::Recording::Summary(_)));
        let tally = regen_formats::records::Tally::default();
        let selection = Selection {
            source: self.source,
            target: self.target,
            mode: self.mode,
            destination: self.destination,
            bound: self.bound,
            // A summary declares what `none` declares, the result alone: the receipt names the result's binding.
            records: kept && !summary,
            compact: kept && !summary,
            inventory: kept && !summary,
            evidence: true,
            tally: summary.then_some(&tally),
            // At `none` nothing but the result is declared: the providers read, convert and write.
            path,
        };
        let (evaluation, mut report) =
            evaluate(self.renderer, self.args, input, selection, limits, None)?;
        // A summary counts raw HTML pieces where it decides them, as a record's dispositions would.
        if summary && self.mode == "commonmark-to-html-checked" {
            let (carried, unknown) = tally.raw_pieces();
            if let Some(convenience) = report.get_mut("convenience").and_then(Value::as_object_mut)
            {
                convenience.insert(
                    "raw_pieces".into(),
                    json!({"carried":carried,"unknown":unknown}),
                );
            }
        }
        let request = report
            .pointer("/convenience/request_id")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::missing("native request ID"))?
            .to_owned();
        let companion = evidence::record_if_requested(self.level.recording, |recording, inputs| {
            // A complete record is one more collector; a summary builds none.
            #[cfg(test)]
            if !summary {
                AUDIT.with(|count| count.set((count.get().0 + 1, count.get().1)));
            }
            let run = Conversion {
                operation: if self.args.command == "normalize" {
                    "regen.normalize"
                } else {
                    "regen.convert"
                },
                origin: self.level.origin,
                mode: self.mode,
                source: self.source,
                target: self.target,
                destination: self.destination,
                request: &request,
                resources: RESOURCE_OPTIONS.map(|option| self.args.values.contains_key(option)),
            };
            match recording {
                evidence::Recording::Summary(summary) => summarized(
                    summary,
                    inputs,
                    &run,
                    &report,
                    &tally,
                    self.renderer.package.sha256(),
                ),
                complete => keep(
                    complete,
                    inputs,
                    &run,
                    &evaluation,
                    &report,
                    self.renderer,
                    limits,
                ),
            }
        })
        .transpose()?;
        Ok(Converted {
            evaluation,
            report,
            companion,
            request,
        })
    }
}
/// The companions a conversion installs beside its result: `summary` and `complete`, respectively.
pub(super) const COMPANION_FILES: [&str; 2] = ["regen-summary.json", "regen-evidence.zip"];
/// The effective level of a conversion: `--evidence`, else `REGEN_EVIDENCE`, else `none`. A command that
/// selects a project passes its `evidence` as the third selection.
pub(super) fn evidence_level(args: &Args) -> Result<evidence::Level> {
    evidence::Level::resolve(
        args.values.get("--evidence").map(String::as_str),
        std::env::var_os(evidence::ENVIRONMENT).as_deref(),
        None,
    )
}
/// The 2.0 selections a conversion no longer takes, each refused with the choice that replaces it: the error
/// and the `next` of its failure document.
fn removed_selection(args: &Args) -> Option<(Error, Value)> {
    let command = if args.command == "normalize" {
        "normalize"
    } else {
        "convert"
    };
    let (option, value) = ["--mode", "--records"]
        .into_iter()
        .find_map(|option| Some((option, args.values.get(option)?.as_str())))?;
    let (replacement, why) = match (option, value) {
        ("--mode", "quick") => (
            "--evidence none",
            "a conversion writes only its result by default; choose --evidence summary to keep an output digest",
        ),
        ("--mode", _) => (
            "--evidence complete",
            "a conversion writes only its result by default; --evidence complete keeps the records --mode full wrote, in regen-evidence.zip",
        ),
        _ => (
            "--evidence complete",
            "--evidence complete keeps every record row, in regen-evidence.zip; there is no separate storage choice",
        ),
    };
    Some((
        Error::invalid(
            "removed_option",
            format!("{option} was removed in 2.1: {why}. Use {replacement}."),
        ),
        json!({"action":"replace_option","option":option,"replacement":replacement,
            "command":format!("regen {command} {replacement}")}),
    ))
}
// The installation point at which a test interrupts a conversion before its new output replaces the old.
#[cfg(test)]
thread_local! {
    pub(super) static INTERRUPT: std::cell::Cell<Option<build::host::InstallPoint>> = const { std::cell::Cell::new(None) };
}
pub(super) struct Interruption;
impl build::host::InstallHooks for Interruption {
    fn at(&self, point: build::host::InstallPoint) -> io::Result<()> {
        #[cfg(test)]
        if INTERRUPT.get() == Some(point) {
            return Err(io::Error::other("interrupted (test)"));
        }
        let _ = point;
        Ok(())
    }
}

/// One conversion as its record states it: the operation and what the invocation selected.
pub(super) struct Conversion<'a> {
    pub(super) operation: &'static str,
    pub(super) origin: evidence::Origin,
    pub(super) mode: &'static str,
    pub(super) source: Profile,
    pub(super) target: Profile,
    pub(super) destination: &'a str,
    pub(super) request: &'a str,
    /// Which of [`RESOURCE_OPTIONS`] the invocation supplied.
    pub(super) resources: [bool; 3],
}
/// A companion ready to be staged beside the result.
pub(super) struct Kept {
    pub(super) name: &'static str,
    pub(super) media: &'static str,
    pub(super) length: u64,
    pub(super) digest: String,
    pub(super) payload: kept_cli::Payload,
}
/// The payloads of a conversion's record in path order: member path, role and the plan output it is.
const RECORD_MEMBERS: [(&str, &str, &str); 5] = [
    ("format-dispositions.json", "dispositions", "dispositions"),
    (
        "format-inventory.json",
        "output-inventory",
        "output-inventory",
    ),
    (
        "format-output-units.json",
        regen_formats::records::OUTPUT_UNITS_ROLE,
        "output-units",
    ),
    ("format-provenance.json", "provenance", "provenance"),
    (
        "format-source-units.json",
        regen_formats::records::SOURCE_UNITS_ROLE,
        "source-units",
    ),
];
/// The value a format receipt states for a node whose actual inputs and outputs its registered parsers read.
const VALIDATED: &str = "actual_inputs_and_outputs_checked_by_registered_parser";
/// Keep the selected companion of one finished evaluation: its summary, or its complete record written by
/// the library's bounded writer. Nothing is installed here.
/// A conversion's summary: its counts from the outcomes the provider counted where it decided each source unit,
/// its bindings and digests from the native receipt. No record is built or read.
fn summarized(
    summary: evidence::Summary,
    inputs: &evidence::Inputs,
    run: &Conversion<'_>,
    receipt: &Value,
    tally: &regen_formats::records::Tally,
    package_sha256: &str,
) -> Result<Kept> {
    let (bound, manifest_inputs, manifest_outputs) = manifest(receipt)?;
    let ordered = |list: &[(String, String)]| -> Result<Vec<evidence::Binding>> {
        list.iter()
            .map(|(role, key)| bound.binding(inputs, role, key))
            .collect()
    };
    let (record_inputs, record_outputs) = (ordered(&manifest_inputs)?, ordered(&manifest_outputs)?);
    let producer = evidence::Producer {
        sha256: package_sha256.into(),
        version: env!("CARGO_PKG_VERSION").into(),
    };
    let record = evidence::Record::new(
        inputs,
        &producer,
        run.operation,
        &record_inputs,
        &record_outputs,
    );
    let mut counts = evidence::Counts::unmeasured(inputs);
    [
        counts.source_bytes,
        counts.lexical_trivia,
        counts.syntax,
        counts.typed_values,
        counts.domain_obligations,
        counts.program_branches,
    ] = tally.outcomes().map(|cell| {
        cell.map(
            |[mapped, consumed, passthrough, excluded, failed, unknown]| evidence::Outcomes {
                mapped,
                consumed,
                passthrough,
                excluded,
                failed,
                unknown,
            },
        )
    });
    Ok(Kept::summary(evidence::Summary::with_lexical_grouping(
        &summary.encode(record, &counts)?,
        tally.lexical_grouping(),
    )?))
}
fn keep(
    recording: evidence::Recording,
    inputs: &evidence::Inputs,
    run: &Conversion<'_>,
    evaluation: &build::Evaluation,
    receipt: &Value,
    renderer: &Renderer,
    limits: &Limits,
) -> Result<Kept> {
    let read = |id: &str| -> Result<Vec<u8>> {
        Ok(evaluation
            .generation
            .get(id)
            .ok_or_else(|| Error::missing(format!("native {id}")))?
            .read_bytes(limits.report_bytes, &NeverCancel)?
            .into_owned())
    };
    let records = RECORD_MEMBERS
        .iter()
        .map(|(_, _, id)| read(id))
        .collect::<Result<Vec<_>>>()?;
    let capacity = regen_core::capacity::SiteCapacity::of_format_limits(limits)
        .ok_or_else(|| {
            Error::invalid(
                "evidence_capacity",
                "a run record names its capacity; select --capacity bounded or large",
            )
        })?
        .name();
    let parts = collect(
        inputs,
        run,
        receipt,
        records,
        renderer.package.sha256(),
        capacity,
    )?;
    match recording {
        evidence::Recording::Summary(summary) => Ok(Kept::summary(
            summary.encode(parts.record(inputs), &parts.counts(inputs, limits)?)?,
        )),
        evidence::Recording::Complete(writer) => Kept::archive(
            writer,
            parts.record(inputs),
            &parts.run,
            &parts.members(),
            |member| {
                parts
                    .bodies
                    .iter()
                    .find(|(path, ..)| *path == member.path)
                    .map(|(.., body)| io::Cursor::new(body.as_slice()))
                    .ok_or_else(|| Error::missing("declared record member"))
            },
        ),
    }
}
/// A private directory for one record, removed with everything in it when dropped.
#[cfg(feature = "evidence-zip")]
pub(super) struct Scratch(pub(super) std::path::PathBuf);
#[cfg(feature = "evidence-zip")]
impl Scratch {
    pub(super) fn new() -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        loop {
            let path = std::env::temp_dir().join(format!(
                ".regen-evidence-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match builder.create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
                Err(e) => {
                    return Err(Error::new(
                        Disposition::ProtocolError,
                        "run_record_io",
                        format!("run record: {e}; check the temporary directory"),
                    ));
                }
            }
        }
    }
}
#[cfg(feature = "evidence-zip")]
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
/// A conversion's record before the writer packages it, built from the run's native receipt and the records
/// its plan wrote: the population is the plan's, not a directory's.
pub(super) struct Parts {
    pub(super) producer: evidence::Producer,
    pub(super) operation: &'static str,
    pub(super) inputs: Vec<evidence::Binding>,
    pub(super) outputs: Vec<evidence::Binding>,
    pub(super) run: evidence::Run,
    /// Each payload but `run.json`, in path order: path, role and exact bytes.
    pub(super) bodies: Vec<(&'static str, &'static str, Vec<u8>)>,
}
impl Parts {
    pub(super) fn record<'a>(&'a self, inputs: &evidence::Inputs) -> evidence::Record<'a> {
        evidence::Record::new(
            inputs,
            &self.producer,
            self.operation,
            &self.inputs,
            &self.outputs,
        )
    }
    /// The declared members: every payload, then `run.json`.
    pub(super) fn members(&self) -> Vec<evidence::Member<'_>> {
        self.bodies
            .iter()
            .map(|(path, role, body)| evidence::Member {
                path,
                role,
                stage: "main",
                bytes: Some(body.len() as u64),
            })
            .chain(std::iter::once(evidence::Member {
                path: "run.json",
                role: "run",
                stage: "main",
                bytes: None,
            }))
            .collect()
    }
    /// Write the complete record through the library's bounded writer, which refuses a record that breaks
    /// one of its rules before the destination exists.
    #[cfg(all(test, feature = "evidence-zip"))]
    pub(super) fn write(
        &self,
        writer: evidence::Complete,
        inputs: &evidence::Inputs,
        dest: &Path,
    ) -> Result<()> {
        writer.write(
            dest,
            self.record(inputs),
            &self.run,
            &self.members(),
            |member| {
                self.bodies
                    .iter()
                    .find(|(path, ..)| *path == member.path)
                    .map(|(.., body)| io::Cursor::new(body.as_slice()))
                    .ok_or_else(|| Error::missing("declared record member"))
            },
        )
    }
    /// The summary's counts: each universe with a disposition row, by outcome, counting the source units a row
    /// stands for ([`represented`]); the others not measured.
    pub(super) fn counts(
        &self,
        inputs: &evidence::Inputs,
        limits: &Limits,
    ) -> Result<evidence::Counts> {
        use regen_core::contracts::Universe;
        let body = |path: &str| {
            self.bodies
                .iter()
                .find(|(listed, ..)| *listed == path)
                .map(|(.., body)| body.as_slice())
                .ok_or_else(|| Error::missing("record member"))
        };
        let tables = regen_formats::records::Tables::parse(
            body("format-source-units.json")?,
            body("format-output-units.json")?,
            limits,
        )?;
        let mut found: [Option<evidence::Outcomes>; 6] = [None; 6];
        regen_formats::records::dispositions(
            body("format-dispositions.json")?,
            Some(&tables),
            limits,
            |row| {
                let universe = match row.unit.universe {
                    Universe::SourceBytes => 0,
                    Universe::LexicalTrivia => 1,
                    Universe::Syntax => 2,
                    Universe::TypedValues => 3,
                    Universe::DomainObligations => 4,
                    Universe::ProgramBranches => 5,
                };
                let Some(outcomes) = found.get_mut(universe) else {
                    return Ok(());
                };
                let outcomes = outcomes.get_or_insert_default();
                let count = match row.disposition.as_str() {
                    "mapped" => &mut outcomes.mapped,
                    "consumed" => &mut outcomes.consumed,
                    "passthrough" => &mut outcomes.passthrough,
                    "excluded" => &mut outcomes.excluded,
                    "failed" => &mut outcomes.failed,
                    _ => &mut outcomes.unknown,
                };
                let path: Vec<&str> = row.unit.path.iter().map(String::as_str).collect();
                *count = count
                    .checked_add(regen_formats::records::represented(
                        row.unit.universe,
                        &path,
                    ))
                    .ok_or_else(|| Error::limit("summary count"))?;
                Ok(())
            },
        )?;
        let mut counts = evidence::Counts::unmeasured(inputs);
        [
            counts.source_bytes,
            counts.lexical_trivia,
            counts.syntax,
            counts.typed_values,
            counts.domain_obligations,
            counts.program_branches,
        ] = found;
        Ok(counts)
    }
}
/// A run's manifest from its native receipt: the bindings of the plan's inputs, the inventory and the resource
/// closure, the inputs (the plan's and the supplied resources) and the outputs (the inventory's `primary` entry,
/// what the run installs for the user), each list ordered by `(role, key)` without repetition.
type Manifest = (Bound, Vec<(String, String)>, Vec<(String, String)>);
fn manifest(receipt: &Value) -> Result<Manifest> {
    let items = |at: &str| {
        receipt
            .pointer(at)
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .ok_or_else(|| Error::missing(format!("native receipt {at}")))
    };
    let mut bound = Bound(BTreeMap::new());
    let mut inputs = Vec::new();
    for artifact in items("/plan/inputs")? {
        inputs.push(bound.artifact(artifact)?);
    }
    // The outputs are what the run installs for the user: the result. The records the inventory also
    // names stay run bindings and are retained as members.
    let mut outputs = Vec::new();
    for entry in items("/inventory/entries")? {
        let identity = bound.artifact(entry.get("artifact").unwrap_or(&Value::Null))?;
        if identity.0 == "primary" {
            outputs.push(identity);
        }
    }
    for artifact in items("/closure")? {
        let identity = bound.artifact(artifact)?;
        // A resource the invocation supplied (a requirements mapping, loss selection or configuration, or a
        // dump's table mapping) is an input of the run.
        if regen_formats::RESOURCE_ROLES.contains(&identity.0.as_str()) || identity.0 == SQL_TABLES
        {
            inputs.push(identity);
        }
    }
    for list in [&mut inputs, &mut outputs] {
        list.sort();
        list.dedup();
    }
    Ok((bound, inputs, outputs))
}
/// The run's bindings by `(role, key)`, each identity once.
struct Bound(BTreeMap<(String, String), (Option<u64>, String)>);
impl Bound {
    fn add(&mut self, role: &str, key: &str, bytes: Option<u64>, sha256: &str) -> Result<()> {
        use std::collections::btree_map::Entry;
        match self.0.entry((role.into(), key.into())) {
            Entry::Vacant(entry) => {
                entry.insert((bytes, sha256.into()));
                Ok(())
            }
            Entry::Occupied(entry) if entry.get().0 == bytes && entry.get().1 == sha256 => Ok(()),
            Entry::Occupied(_) => Err(Error::invalid(
                "run_record",
                format!("the native receipt binds {role} {key} to two identities"),
            )),
        }
    }
    /// A native artifact `{role, id, bytes, sha256}`: its binding.
    fn artifact(&mut self, value: &Value) -> Result<(String, String)> {
        let text = |name: &str| {
            value
                .get(name)
                .and_then(Value::as_str)
                .ok_or_else(|| Error::missing(format!("native artifact {name}")))
        };
        let (role, key) = (text("role")?, text("id")?);
        let bytes = value
            .get("bytes")
            .and_then(Value::as_u64)
            .ok_or_else(|| Error::missing("native artifact length"))?;
        self.add(role, key, Some(bytes), text("sha256")?)?;
        Ok((role.into(), key.into()))
    }
    /// Every artifact, versioned identity and implementation the receipt names.
    fn visit(&mut self, value: &Value, sizes: &BTreeMap<String, u64>) -> Result<()> {
        match value {
            Value::Array(items) => {
                for item in items {
                    self.visit(item, sizes)?;
                }
            }
            Value::Object(object) => {
                let has = |names: &[&str]| names.iter().all(|name| object.contains_key(*name));
                if has(&["role", "id", "bytes", "sha256"]) {
                    self.artifact(value)?;
                }
                let text = |name: &str| object.get(name).and_then(Value::as_str);
                if has(&["id", "version", "sha256"]) {
                    let (Some(id), Some(version), Some(digest)) =
                        (text("id"), text("version"), text("sha256"))
                    else {
                        return Err(Error::missing("native identity field"));
                    };
                    self.add(
                        "identity",
                        &format!("{id}@{version}"),
                        sizes.get(digest).copied(),
                        digest,
                    )?;
                }
                if has(&["adapter_id"]) {
                    let (Some(adapter), Some(version), Some(package), Some(descriptor)) = (
                        text("adapter_id"),
                        text("version"),
                        text("package_sha256"),
                        text("descriptor_sha256"),
                    ) else {
                        return Err(Error::missing("native implementation field"));
                    };
                    let key = format!("{adapter}@{version}");
                    self.add("implementation", &key, None, package)?;
                    self.add("descriptor", &key, None, descriptor)?;
                    if let Some(closure) = object.get("runtime_closure") {
                        let (Some(bytes), Some(digest)) = (
                            closure.get("bytes").and_then(Value::as_u64),
                            closure.get("sha256").and_then(Value::as_str),
                        ) else {
                            return Err(Error::missing("native runtime closure field"));
                        };
                        self.add("runtime-closure", &key, Some(bytes), digest)?;
                    }
                }
                for child in object.values() {
                    self.visit(child, sizes)?;
                }
            }
            _ => (),
        }
        Ok(())
    }
    fn binding(
        &self,
        inputs: &evidence::Inputs,
        role: &str,
        key: &str,
    ) -> Result<evidence::Binding> {
        let (bytes, sha256) = self
            .0
            .get(&(role.to_owned(), key.to_owned()))
            .ok_or_else(|| Error::missing("bound native artifact"))?;
        Ok(evidence::Binding::new(
            inputs,
            role.into(),
            key.into(),
            *bytes,
            sha256.clone(),
        ))
    }
}
/// Build a conversion's record from its native receipt (the native observation the record retains) and the
/// five records in [`RECORD_MEMBERS`] order. The bindings are every identity the receipt names, its
/// node's invocation and resource closure; the manifest inputs are the plan's inputs and the supplied
/// resources, the outputs the installed result (the inventory's `primary` entry); the checks are its node's
/// format validators.
pub(super) fn collect(
    inputs: &evidence::Inputs,
    run: &Conversion<'_>,
    receipt: &Value,
    records: Vec<Vec<u8>>,
    package_sha256: &str,
    capacity: &str,
) -> Result<Parts> {
    let items = |at: &str| {
        receipt
            .pointer(at)
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .ok_or_else(|| Error::missing(format!("native receipt {at}")))
    };
    let (mut bound, mut manifest_inputs, mut manifest_outputs) = manifest(receipt)?;
    let sizes = bound
        .0
        .values()
        .filter_map(|(bytes, digest)| Some((digest.clone(), (*bytes)?)))
        .collect();
    bound.visit(receipt, &sizes)?;
    let nodes = items("/nodes")?;
    let [node] = nodes else {
        return Err(Error::invalid(
            "run_record",
            "a conversion's receipt has one node",
        ));
    };
    let node_id = node["node_id"]
        .as_str()
        .ok_or_else(|| Error::missing("native node ID"))?;
    let provenance = records
        .get(3)
        .ok_or_else(|| Error::missing("provenance record"))?;
    let header: Vec<&serde_json::value::RawValue> = serde_json::from_slice(provenance)
        .map_err(|e| Error::invalid("run_record", format!("provenance record: {e}")))?;
    let invocation: String = header
        .get(2)
        .map(|raw| serde_json::from_str(raw.get()))
        .transpose()
        .map_err(|e| Error::invalid("run_record", format!("provenance invocation: {e}")))?
        .ok_or_else(|| Error::missing("compact provenance invocation"))?;
    drop(header);
    bound.add("invocation", node_id, None, &invocation)?;
    for plan_node in items("/plan/nodes")? {
        let (Some(id), Some(closure)) = (
            plan_node["id"].as_str(),
            plan_node
                .pointer("/resources/closure_sha256")
                .and_then(Value::as_str),
        ) else {
            return Err(Error::missing("native plan node resources"));
        };
        bound.add("resource-set", id, None, closure)?;
    }
    if node["format_validity"].as_str() != Some(VALIDATED) {
        return Err(Error::invalid(
            "run_record",
            "the native receipt states no format validation of the actual input and output",
        ));
    }
    let mut validators = node["format_validators"]
        .as_array()
        .ok_or_else(|| Error::missing("native format validators"))?
        .iter()
        .map(|v| Some((v["id"].as_str()?.to_owned(), v["role"].as_str()?.to_owned())))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| Error::missing("native format validator identity"))?;
    validators.sort();
    let checks = validators
        .iter()
        .map(|(id, role)| evidence::Check {
            checker: [role.clone(), id.clone()],
            id: id.clone(),
            observation: Some(evidence::Observation {
                path: "native-observation.json".into(),
                pointer: "/nodes/0/format_validity".into(),
            }),
            outcome: "passed".into(),
            stage: "main".into(),
        })
        .collect();
    let canonical = |pair: [&str; 2]| {
        serde_json::to_string(&pair).map_err(|e| Error::invalid("run_record", e.to_string()))
    };
    let mut options = vec![["source".to_owned(), canonical(["source", "input"])?]];
    for ((supplied, name), role) in run
        .resources
        .iter()
        .zip(["needs_config", "mapping", "loss"])
        .zip(regen_formats::RESOURCE_ROLES)
    {
        if *supplied {
            // `--mapping` of a dump conversion binds the table mapping instead of a requirements mapping.
            let role = if name == "mapping"
                && !bound.0.contains_key(&(role.to_owned(), role.to_owned()))
                && bound
                    .0
                    .contains_key(&(SQL_TABLES.to_owned(), SQL_TABLES.to_owned()))
            {
                SQL_TABLES
            } else {
                role
            };
            options.push([name.to_owned(), canonical([role, role])?]);
        }
    }
    options.sort();
    let selection = evidence::Selection {
        capacity: capacity.into(),
        checks: validators
            .iter()
            .map(|(id, _)| ["main".to_owned(), id.clone()])
            .collect(),
        evidence: "complete".into(),
        origin: run.origin.as_str().into(),
        parameters: evidence::Parameters {
            conversion: Some(run.mode.into()),
            destination: Some(run.destination.into()),
            options: Some(options),
            request_id: Some(run.request.into()),
            source_format: Some(run.source.id().into()),
            target_format: Some(run.target.id().into()),
        },
        site_capacity: None,
    };
    let ordered = |list: &mut Vec<(String, String)>| -> Result<Vec<evidence::Binding>> {
        list.iter()
            .map(|(role, key)| bound.binding(inputs, role, key))
            .collect()
    };
    let (manifest_inputs, manifest_outputs) = (
        ordered(&mut manifest_inputs)?,
        ordered(&mut manifest_outputs)?,
    );
    let bindings = bound
        .0
        .iter()
        .map(|((role, key), _)| bound.binding(inputs, role, key))
        .collect::<Result<Vec<_>>>()?;
    let observation =
        serde_json::to_vec(receipt).map_err(|e| Error::invalid("run_record", e.to_string()))?;
    let mut bodies: Vec<_> = RECORD_MEMBERS
        .iter()
        .zip(records)
        .map(|((path, role, _), body)| (*path, *role, body))
        .collect();
    bodies.push(("native-observation.json", "native-observation", observation));
    Ok(Parts {
        producer: evidence::Producer {
            sha256: package_sha256.into(),
            version: env!("CARGO_PKG_VERSION").into(),
        },
        operation: run.operation,
        inputs: manifest_inputs,
        outputs: manifest_outputs,
        run: evidence::Run::new(inputs, run.operation.into(), selection, bindings, checks),
        bodies,
    })
}

pub(super) struct Renderer {
    package: build::PackageIdentity,
    baseline_descriptor: Vec<u8>,
    runtime: Vec<u8>,
}
impl Renderer {
    /// The SHA-256 of the running executable, the producer every record names.
    pub(super) fn package_sha256(&self) -> &str {
        self.package.sha256()
    }
    fn new(limits: &Limits) -> Result<Self> {
        #[cfg(test)]
        PACKAGE_OBSERVATIONS.set(PACKAGE_OBSERVATIONS.get() + 1);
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
#[cfg(test)]
thread_local! {
    static PACKAGE_OBSERVATIONS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static PLANS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// Tests only: a measurement's conversion writes the per-unit records of 2.0 instead of the compact rows every
    /// level reads, so that the two forms of one evaluation can be compared.
    pub(super) static PER_UNIT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(super) static EVALUATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// The record collectors created and the record rows visited on this thread: the providers' record
    /// streams and models, and each companion collector this module starts.
    pub(super) static AUDIT: std::cell::Cell<(u64, u64)> = const { std::cell::Cell::new((0, 0)) };
}
fn evaluate(
    renderer: &Renderer,
    args: &Args,
    input: &[u8],
    selection: Selection<'_>,
    limits: &Limits,
    overflow: Option<&AtomicBool>,
) -> std::result::Result<(build::Evaluation, Value), build::EvaluationFailure> {
    #[cfg(test)]
    EVALUATIONS.set(EVALUATIONS.get() + 1);
    let mut diagnostics = build::ProviderDiagnostics::default();
    let records_started = AtomicBool::new(false);
    let charge = std::cell::OnceCell::new();
    #[cfg(test)]
    let audit = [AtomicU64::new(0), AtomicU64::new(0)];
    let result = (|| -> Result<_> {
        let Selection {
            source,
            target,
            mode,
            destination,
            bound,
            records,
            compact,
            inventory,
            evidence,
            tally,
            path,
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
                // What a plain check reads is handed to the conversion through this run's slot, dropped with it.
                let handoff = regen_formats::Handoff::default();
                let mut source_provider = FormatProvider::new(source_descriptor, source)?;
                let mut target_provider = FormatProvider::new(target_descriptor, target)?;
                for provider in [&mut source_provider, &mut target_provider] {
                    provider.records_started = Some(&records_started);
                    provider.per_unit_overflow = overflow;
                    provider.complete_rows = evidence;
                    provider.tally = tally;
                    provider.refusal = Some(&charge);
                    provider.path = path;
                    provider.handoff = Some(&handoff);
                    provider.rst_markup = regen_formats::rst_markup_pair(source, target);
                    #[cfg(test)]
                    {
                        provider.audit = Some(&audit);
                    }
                }
                #[cfg(feature = "html-convert")]
                let (source_provider, target_provider) = if [source, target].contains(&Profile::Html) {
                    let (mut input, mut output) = (source_provider, target_provider);
                    input.html = Some(&regen_render::html::conversion::READER);
                    output.html = input.html;
                    (input, output)
                } else {
                    (source_provider, target_provider)
                };
                // The command sorts a dump's rows on disk in a private directory of its own
                // under the system's temporary directory; a served conversion keeps them in
                // memory.
                #[cfg(feature = "sql")]
                let codec = sql::Codec {
                    sort_in: matches!(args.command.as_str(), "convert" | "normalize")
                        .then(std::env::temp_dir),
                    ..sql::Codec::default()
                };
                #[cfg(feature = "sql")]
                let (source_provider, target_provider) = {
                    let (mut input, mut output) = (source_provider, target_provider);
                    input.sql = Some(&codec);
                    output.sql = Some(&codec);
                    (input, output)
                };
                let selection = Selection { source, target, mode, destination, bound, records, compact, inventory, evidence, tally, path };
                let mut controls = Controls::default();
                let (plan_bytes, configuration) = prepare(&mut controls, Cow::Borrowed(input), &selection, [&implementation(&source_identity), &implementation(&target_identity)], limits)?;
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
                    #[cfg(feature = "sql")]
                    if let Some(summary) = codec.summary.take() {
                        let convenience=report.get_mut("convenience").and_then(Value::as_object_mut).ok_or_else(|| Error::missing("conversion summary"))?;
                        convenience.insert("losses".into(),json!("See sql.omitted, sql.excluded and sql.rules for this input."));
                        convenience.insert("sql".into(),summary);
                    }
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
                    if !evidence {
                        if !records { report["convenience"]["records"] = json!("omitted: --mode quick writes the output and its inventory without per-unit dispositions and provenance"); }
                        else if compact { report["convenience"]["records"] = json!("compact"); }
                    }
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
    #[cfg(test)]
    AUDIT.with(|count| {
        let (collectors, rows) = count.get();
        let [begun, written] = &audit;
        count.set((
            collectors + begun.load(Ordering::Relaxed),
            rows + written.load(Ordering::Relaxed),
        ));
    });
    result.map_err(|error| {
        let mut failure = build::EvaluationFailure {
            error,
            provider_diagnostics: diagnostics,
        };
        if failure.error.disposition == Disposition::LimitExceeded
            && failure.error.refusal.is_none()
        {
            failure.error.refusal = charge.into_inner().map(Box::new);
        }
        limit_hint(&mut failure, &args.command, limits, &selection);
        failure
    })
}

fn roundtrip_modes(source: Profile, via: Profile) -> Option<(&'static str, &'static str)> {
    if let (Some(forward), Some(inverse)) = (
        regen_formats::conversion_mode(source, via),
        regen_formats::conversion_mode(via, source),
    ) && (regen_formats::has_document_view(source)
        || regen_formats::has_document_view(via)
        || regen_formats::rules::adapter(forward, source, via)
            .and_then(|table| table.round_trip)
            .is_some_and(|trip| trip.inverse == inverse))
    {
        return Some((forward, inverse));
    }
    Route::checked().find_map(|route| {
        let (forward, s, v) = route.key();
        if (s, v) != (source, via) {
            return None;
        }
        let inverse = regen_formats::rules::adapter(forward, source, via)?
            .round_trip?
            .inverse;
        Route::select(Some(inverse), via, source)?;
        Some((forward, inverse))
    })
}

const TOML_JSON_RELATION: &str = "toml-values";

#[cfg(any(feature = "toml", feature = "frontmatter", feature = "rst"))]
fn toml_json_failure(
    args: &Args,
    mut error: Error,
    path: Option<&str>,
    reason: &str,
    verdict: &str,
) -> Result<(Value, u8)> {
    use std::fmt::Write as _;
    if let Some(path) = path {
        let _ = write!(error.message, " at TOML path {path:?}");
    }
    error.message.push_str("; prior output retained");
    if !args.json {
        return Err(error);
    }
    let mut document = error_value(&error);
    document["relation"] = json!({"selected":TOML_JSON_RELATION,"verdict":verdict});
    document["location"] = json!({"path":path,"reason":reason});
    Ok((document, error_code(&error)))
}

#[cfg(any(feature = "toml", feature = "frontmatter", feature = "rst"))]
fn toml_json_refusal(
    args: &Args,
    failure: &build::EvaluationFailure,
    input: &[u8],
    limits: &Limits,
) -> Option<Result<(Value, u8)>> {
    if !matches!(
        failure.error.disposition,
        Disposition::InvalidInput | Disposition::Unsupported
    ) {
        return None;
    }
    // A native source refusal identifies its input by span. Do not copy parser
    // text (which may describe user-supplied tokens) into this route's diagnostic.
    let (code, message, offset) = failure.provider_diagnostics.with_records(|records| {
        records
            .iter()
            .flat_map(|record| &record.diagnostics)
            .find_map(|raw| {
                let diagnostic: Value = serde_json::from_str(raw.get()).ok()?;
                let (code, message) = match diagnostic["code"].as_str()? {
                    "toml_json_datetime" => (
                        "toml_json_datetime",
                        "TOML date or time has no native JSON encoding",
                    ),
                    "toml_json_nonfinite" => (
                        "toml_json_nonfinite",
                        "TOML nonfinite float has no JSON encoding",
                    ),
                    "toml_syntax" => (
                        "toml_syntax",
                        "TOML input does not match the supported grammar",
                    ),
                    "toml_inline_pair_layout" => (
                        "toml_inline_pair_layout",
                        "TOML inline table key, equals sign and value must start on one line",
                    ),
                    "utf8" => ("utf8", "TOML input is not valid UTF-8"),
                    _ => return None,
                };
                let offset = diagnostic
                    .pointer("/spans/0/start")
                    .and_then(Value::as_u64)
                    .and_then(|offset| usize::try_from(offset).ok());
                Some((code, message, offset))
            })
    })?;
    let mut error = Error::new(failure.error.disposition, code, message);
    let path = if let Some(offset) = offset {
        error = error.at(offset);
        regen_formats::toml::diagnostic_pointer(input, offset, limits, &NeverCancel)
    } else {
        None
    };
    Some(toml_json_failure(
        args,
        error,
        path.as_deref(),
        code,
        "not_run",
    ))
}

/// The comparison a round trip delivers beside its forward and reconstructed outputs.
pub(super) const ROUNDTRIP_FORMAT: &str = "regen.roundtrip/2";
pub(super) fn roundtrip(args: &Args, limits: &Limits) -> Result<(Value, u8)> {
    if let Some(refused) = kept_cli::refuse_removed(args) {
        return refused;
    }
    args.allowed(
        &[
            "--root",
            "--from",
            "--via",
            "--conversion",
            "--input",
            "--output",
            "--relation",
            "--preformat",
            "--needs-config",
            "--mapping",
            "--loss",
            "--capacity",
            "--evidence",
        ],
        false,
    )?;
    if packed_path(args.get("--input")?) {
        return Err(Error::new(
            Disposition::Unsupported,
            "chain_packed",
            "roundtrip does not read .reqifz attachments. Use a direct ReqIF conversion or supply the unpacked document.",
        ));
    }
    let level = evidence_level(args)?;
    preflight::temporary(&level, command_formats(args))?;
    // A summary counts the outcomes of the conversion that read the input where they are decided, as a
    // conversion's summary does; only a complete record keeps the stages' records.
    let kept = matches!(level.recording, Some(evidence::Recording::Complete(_)));
    let summary = matches!(level.recording, Some(evidence::Recording::Summary(_)));
    let tally = regen_formats::records::Tally::default();
    args.protect_inputs(args.get("--output")?, Some(args.root_path()))?;
    let (from, through) = (args.get("--from")?, args.get("--via")?);
    let (source, via) = (profile(from)?, profile(through)?);
    let requested_relation = args.values.get("--relation").map(String::as_str);
    let toml_json_pair = (source, via) == (Profile::Toml, Profile::Json);
    let checked_toml_json = toml_json_pair && requested_relation == Some(TOML_JSON_RELATION);
    // `frontmatter` and `rst` also link the native TOML reader. Never admit
    // this check in a CLI build that does not link its comparison.
    #[cfg(not(any(feature = "toml", feature = "frontmatter", feature = "rst")))]
    if checked_toml_json {
        return Err(Error::new(
            Disposition::Unsupported,
            "format_feature",
            "the TOML via JSON comparison needs the toml feature",
        ));
    }
    // This is a check of one selected projection, not a declaration that the
    // forward adapter is invertible. Run the existing conversion providers.
    let selected_modes = || {
        if checked_toml_json {
            Some((
                regen_formats::conversion_mode(source, via)?,
                regen_formats::conversion_mode(via, source)?,
            ))
        } else {
            roundtrip_modes(source, via)
        }
    };
    let (forward_mode, inverse_mode) = if let Some(named) = args.values.get("--conversion") {
        let mode = named_conversion(named, source, via)?;
        let inverse = regen_formats::rules::adapter(mode, source, via)
            .and_then(|table| table.round_trip)
            .and_then(|trip| regen_formats::rules::adapter(trip.inverse, via, source))
            .map(|table| table.id)
            .or_else(|| {
                let (forward, inverse) = selected_modes()?;
                (forward == mode).then_some(inverse)
            });
        let Some(inverse) = inverse else {
            let error = Error::new(
                Disposition::Unsupported,
                "roundtrip_forward_only",
                format!(
                    "the conversion {mode} has no declared inverse; use regen convert for its forward output"
                ),
            );
            if !args.json {
                return Err(error);
            }
            let mut command =
                format!("regen convert --from {from} --to {through} --conversion {mode}");
            for (option, placeholder) in RESOURCE_OPTIONS
                .into_iter()
                .zip(["CONFIG", "MAPPING", "LOSS"])
            {
                if args.values.contains_key(option)
                    || option == "--mapping"
                        && (mode.ends_with("-table-to-requirements")
                            || mode == "requirements-to-json-records")
                {
                    use std::fmt::Write as _;
                    let _ = write!(command, " {option} {placeholder}");
                }
            }
            command.push_str(" --input FILE --output DIR");
            let mut document = error_value(&error);
            set(
                &mut document,
                "next",
                json!({"action":"use_cli","command":command}),
            );
            return Ok((document, error_code(&error)));
        };
        (mode, inverse)
    } else {
        selected_modes().ok_or_else(|| {
            let message = if toml_json_pair && !checked_toml_json {
                format!("select --relation {TOML_JSON_RELATION} to check TOML via JSON")
            } else {
                let pairs = available_conversions()
                    .filter_map(|(route, _, from, through)| {
                        let (mode, source, via) = route.key();
                        let (forward, _) = roundtrip_modes(source, via)?;
                        (mode == forward).then(|| format!("{from} via {through}"))
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("choose a declared round trip: {pairs}")
            };
            Error::new(Disposition::Unsupported, "roundtrip_profile", message)
        })?
    };
    let values = regen_formats::measure::laws::value_relation(source);
    let relation = requested_relation
        .filter(|s| *s != "values")
        .unwrap_or(values);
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
    let root_path = args.values.get("--root").map_or(".", String::as_str);
    let root = HostRoot::authorize(Path::new(root_path))?;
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
    #[cfg(feature = "sql")]
    let sql_codec = sql::Codec::default();
    let bound = resources.context([Some(source), Some(via)]);
    #[cfg(feature = "sql")]
    let bound = {
        let mut bound = bound;
        bound.sql.codec = Some(&sql_codec);
        bound
    };
    let renderer = Renderer::new(limits)?;
    // One evaluation per stage, in the compact form wherever rows are needed: the forward and inverse
    // conversions write records only where the run keeps them, and the comparison reads their outputs alone;
    // pre-formatting always writes its dispositions, which the comparison counts.
    let stage = |input: &[u8],
                 from: Profile,
                 to: Profile,
                 mode,
                 name: &str,
                 records: bool,
                 counted: bool| {
        evaluate(
            &renderer,
            args,
            input,
            Selection {
                source: from,
                target: to,
                mode,
                destination: name,
                bound: resources.context([Some(from), Some(to)]),
                records,
                compact: records,
                inventory: kept,
                evidence: true,
                tally: (summary && counted).then_some(&tally),
                path: RunPath::Evidence,
            },
            limits,
            None,
        )
    };
    let failed = |failure: build::EvaluationFailure, _toml_input: Option<&[u8]>| {
        #[cfg(any(feature = "toml", feature = "frontmatter", feature = "rst"))]
        if checked_toml_json
            && let Some(input) = _toml_input
            && let Some(result) = toml_json_refusal(args, &failure, input, limits)
        {
            return result;
        }
        provider_failure_result(
            failure.error,
            &failure.provider_diagnostics,
            limits.report_bytes.min(limits.memory_bytes / 8),
            args.json,
        )
    };
    let read = |evaluation: &build::Evaluation, id: &str, maximum: u64| -> Result<Vec<u8>> {
        Ok(evaluation
            .generation
            .get(id)
            .ok_or_else(|| Error::missing(format!("native {id}")))?
            .read_bytes(maximum, &NeverCancel)?
            .into_owned())
    };
    let (product, report) = (
        limits.output_bytes.min(limits.memory_bytes / 16),
        limits.report_bytes.min(limits.memory_bytes / 16),
    );
    // A stage as a record retains it: its output, records and receipt.
    let retained = |evaluation: &build::Evaluation, receipt: Value| -> Result<Stage> {
        let compact = evaluation.generation.get("dispositions").is_some();
        Ok(Stage {
            result: read(evaluation, "result", product)?,
            inventory: kept
                .then(|| read(evaluation, "output-inventory", report))
                .transpose()?,
            dispositions: if compact {
                read(evaluation, "dispositions", report)?
            } else {
                Vec::new()
            },
            provenance: if compact {
                read(evaluation, "provenance", report)?
            } else {
                Vec::new()
            },
            units: compact
                .then(|| {
                    Ok::<_, Error>((
                        read(evaluation, "source-units", report)?,
                        read(evaluation, "output-units", report)?,
                    ))
                })
                .transpose()?,
            receipt,
        })
    };
    // Opt-in pre-formatting writes the input through its own format's native writer as an ordinary
    // same-profile stage. The original bytes stay captured and identified; the round trip then starts from,
    // and is compared with, the formatted bytes.
    let formatting = if preformat {
        if Route::normalization(source).is_none() {
            return Err(Error::new(
                Disposition::Unsupported,
                "roundtrip_preformat",
                "HTML has no native preformatter; omit --preformat native",
            ));
        }
        match stage(
            &original,
            source,
            source,
            "same-profile",
            &formatted_name,
            true,
            true,
        ) {
            Ok((evaluation, receipt)) => Some(retained(&evaluation, receipt)?),
            Err(failure) => return failed(failure, Some(&original)),
        }
    } else {
        None
    };
    let compared: &[u8] = formatting
        .as_ref()
        .map_or(&original, |formatted| &formatted.result);
    let forward = match stage(
        compared,
        source,
        via,
        forward_mode,
        &forward_name,
        kept,
        !preformat,
    ) {
        Ok((evaluation, receipt)) => retained(&evaluation, receipt)?,
        Err(failure) => return failed(failure, Some(compared)),
    };
    let inverse = match stage(
        &forward.result,
        via,
        source,
        inverse_mode,
        &reconstructed_name,
        kept,
        false,
    ) {
        Ok((evaluation, receipt)) => retained(&evaluation, receipt)?,
        Err(failure) => return failed(failure, None),
    };
    #[cfg(any(feature = "toml", feature = "frontmatter", feature = "rst"))]
    if checked_toml_json
        && let Some(difference) = regen_formats::measure::laws::toml_value_difference(
            compared,
            &inverse.result,
            limits,
            &NeverCancel,
        )?
    {
        let message = if difference.reason == "number_spelling" {
            "TOML via JSON reconstruction changed the exact numeric spelling required by toml-values"
        } else {
            "TOML via JSON reconstruction changed the typed values or member order required by toml-values"
        };
        return toml_json_failure(
            args,
            Error::invalid("roundtrip_relation_failed", message).at(difference.offset),
            difference.path.as_deref(),
            difference.reason,
            "fail",
        );
    }
    if !checked_toml_json
        && !relation_holds(source, &bound, compared, &inverse.result, relation, limits)?
    {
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
    let artifact = |name: &str, profile: Profile, bytes: &[u8]| json!({"id":name,"profile":profile.id(),"media_type":media(profile),"bytes":bytes.len(),"sha256":sha256(bytes)});
    let mut comparison = json!({
        "format":ROUNDTRIP_FORMAT,
        "transformation":{"source_format":source.id(),"via_format":via.id(),"forward":forward_mode,"inverse":inverse_mode,
            "preformat":if preformat { "native" } else { "none" }},
        "input":{"path":input_path,"sha256":original_digest,"bytes":original.len()},
        "relation":{"selected":relation,"verdict":"pass","object_order":"significant","number":"exact_lexeme","scope":"actual selected forward and inverse implementation outputs; not independent domain qualification"},
        "forward_output":artifact(&forward_name, via, &forward.result),
        "reconstructed_output":artifact(&reconstructed_name, source, &inverse.result),
        "checks":{"forward_format_validity":"pass","reconstruction_format_validity":"pass","selected_reconstruction_relation":"pass",
            "forward_domain_validation":"not_run","independent_implementation_equivalence":"not_run"},
        "qualification":"not_claimed"
    });
    #[cfg(any(feature = "toml", feature = "frontmatter", feature = "rst"))]
    if checked_toml_json {
        let hazards = regen_formats::toml::receiver_hazards(&forward.result, limits, &NeverCancel)?;
        kept_cli::put(&mut comparison, "receiver_hazards", json!(hazards));
    }
    if let Some(formatted) = &formatting {
        let (kept_values, total, excluded) = value_coverage_of(
            &formatted.dispositions,
            formatted
                .units
                .as_ref()
                .map(|(source, output)| (&source[..], &output[..])),
            limits,
        )?
        .ok_or_else(|| Error::missing("native formatting typed-value dispositions"))?;
        // Each statement below is computed here from the actual stage bytes.
        let stable = regen_formats::serialize_in(
            source,
            &formatted.result,
            &bound,
            limits,
            &NeverCancel,
            true,
        )?[..]
            == formatted.result[..];
        let original_values =
            relation_holds(source, &bound, &original, &inverse.result, values, limits)?;
        let original_bytes =
            relation_holds(source, &bound, &original, &inverse.result, "bytes", limits)?;
        kept_cli::put(
            &mut comparison,
            "preformat",
            json!({
                "mode":"native","profile":source.id(),"original_bytes":"retained at the input path and identified by input.sha256",
                "formatted_output":artifact(&formatted_name, source, &formatted.result),"compared_input":"formatted_output",
                "typed_values":{"kept":kept_values,"total":total},"other_units_excluded":excluded,
                "stable_when_formatted_again":stable,
                "original_relations":{values:original_values,"bytes":original_bytes}
            }),
        );
    }
    let mut bytes = BoundedBytes::new(report);
    serde_json::to_writer(&mut bytes, &comparison)
        .map_err(|_serialization| bytes.write_error("report_bytes", "roundtrip report"))?;
    let bytes = bytes.into_bytes();
    let request = format!(
        "roundtrip-{}",
        sha256(format!("{ROUNDTRIP_FORMAT}\n{original_digest}\n{}", sha256(&bytes)).as_bytes())
    );
    let mut files: Vec<(String, &'static str, &[u8])> = Vec::new();
    if let Some(formatted) = &formatting {
        files.push((formatted_name.clone(), media(source), &formatted.result));
    }
    files.push((forward_name.clone(), media(via), &forward.result));
    files.push((reconstructed_name.clone(), media(source), &inverse.result));
    files.push(("regen-roundtrip.json".into(), "application/json", &bytes));
    // The record: the comparison in bare `main`, each stage under its phase.
    let mut recorded = kept_cli::Recorded {
        operation: "regen.roundtrip",
        parameters: evidence::Parameters {
            source_format: Some(source.id().into()),
            target_format: Some(via.id().into()),
            request_id: Some(request.clone()),
            ..Default::default()
        },
        tally: summary.then_some(&tally),
        ..Default::default()
    };
    recorded.input("source", "input", &original);
    recorded.file("source", "source", "input");
    recorded.options.push(("relation", json!(relation)));
    recorded.options.push((
        "preformat",
        json!(if preformat { "native" } else { "none" }),
    ));
    for ((name, role), supplied) in [
        ("needs_config", "configuration"),
        ("mapping", "configuration"),
        ("loss", "policy"),
    ]
    .into_iter()
    .zip(resources.supplied())
    {
        if let Some(supplied) = supplied {
            recorded.input(role, name, supplied);
            recorded.file(name, role, name);
        }
    }
    for (path, _, data) in &files {
        let role = if path == "regen-roundtrip.json" {
            "roundtrip"
        } else {
            "primary"
        };
        recorded.output(role, path, data);
    }
    recorded.retained.push(kept_cli::Retained {
        stage: "main".into(),
        path: "regen-roundtrip.json".into(),
        role: "roundtrip",
        key: "regen-roundtrip.json".into(),
        bytes: &bytes,
    });
    for (phase, stage) in [
        ("preformat", formatting.as_ref()),
        ("forward", Some(&forward)),
    ]
    .into_iter()
    .chain([("inverse", Some(&inverse))])
    {
        if let Some(stage) = stage.filter(|_| kept) {
            // The conversion that read the run's input: pre-formatting where selected, else the forward one.
            if recorded.counted.is_none() {
                recorded.counted = Some(recorded.stages.len());
            }
            recorded.stages.push(kept_cli::Converted {
                stage: phase.into(),
                run: stage,
                output: None,
            });
        }
    }
    let mut companion = kept_cli::companion(&level, &recorded, renderer.package_sha256(), limits)?;
    if let Some(Kept {
        payload: kept_cli::Payload::Summary(bytes),
        ..
    }) = &companion
    {
        companion = Some(Kept::summary(evidence::Summary::with_lexical_grouping(
            bytes,
            tally.lexical_grouping(),
        )?));
    }
    drop(recorded);
    let staged: Vec<project_cli::File<'_>> = files
        .iter()
        .map(|(path, media, bytes)| project_cli::File {
            path: path.clone(),
            media,
            bytes,
        })
        .collect();
    let (generation, destinations) = project_cli::stage(&staged, &request, limits)?;
    let mut result = comparison;
    kept_cli::put(&mut result, "request_id", json!(request));
    kept_cli::put(&mut result, "comparison_sha256", json!(sha256(&bytes)));
    kept_cli::put(
        &mut result,
        "inventory",
        parse_json(&generation.inventory_json()?)?,
    );
    kept_cli::put(
        &mut result,
        "capture_limitations",
        json!(build::host::CAPTURE_LIMITATION),
    );
    let initial = installation(kept_cli::install(
        &root,
        &generation,
        &destinations,
        output,
        limits,
        companion.as_ref(),
    ));
    let code = report_installation(&mut result, &root, output, initial, limits, true);
    if code != 0 {
        return Ok((failed_installation(&result, root_path, output), code));
    }
    let path = companion
        .as_ref()
        .map(|kept| format!("{output}/{}", kept.name));
    let named = path.as_deref().zip(companion.as_ref());
    kept_cli::put(&mut result, "evidence", kept_cli::stated(&level, named));
    kept_cli::put(&mut result, "run", kept_cli::run_metadata(&level));
    kept_cli::put(
        &mut result,
        "message",
        json!(format!(
            "Roundtrip {relation}: pass. Installed {output}/{}{forward_name}, {reconstructed_name} and regen-roundtrip.json.{}",
            if preformat {
                format!("{formatted_name}, ")
            } else {
                String::new()
            },
            kept_cli::sentence(&level, named)
        )),
    );
    Ok((result, code))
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
            input,
            Selection {
                source,
                target,
                mode,
                destination: destination(target),
                bound: regen_formats::Context::default(),
                records: true,
                compact: false,
                inventory: true,
                evidence: false,
                tally: None,
                path: RunPath::Evidence,
            },
            limits,
            None,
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
    Ok(selected_route(Some(named), source, target)?.key().0)
}
/// The checked conversion mode between two profiles, as `convert` selects it.
pub(super) fn conversion_mode(source: Profile, target: Profile) -> Result<&'static str> {
    Ok(selected_route(None, source, target)?.key().0)
}

pub(super) fn selected_route(
    named: Option<&str>,
    source: Profile,
    target: Profile,
) -> Result<Route> {
    Route::select(named, source, target).ok_or_else(|| {
        let Some(named) = named else {
            return Error::new(Disposition::Unsupported, "conversion_profile",
                if regen_formats::has_document_view(source) || regen_formats::has_document_view(target) { "this build declares no conversion between these two formats" }
                else { "no checked conversion for this pair; see regen capabilities for available conversions" });
        };
        // A dump conversion in a build without the dump formats names the feature.
        if !cfg!(feature = "sql") && regen_formats::sql_conversion_named(named) {
            return Error::new(
                Disposition::Unsupported,
                "sql_unavailable",
                format!("{named} is a SQL dump conversion, available with feature sql"),
            );
        }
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
/// What one executed conversion of a measuring operation produced: the primary output, its records and, where
/// the run keeps a record, its native receipt and output inventory.
pub(super) struct Stage {
    pub(super) result: Vec<u8>,
    /// The output inventory, declared only where the run keeps a record.
    pub(super) inventory: Option<Vec<u8>>,
    pub(super) dispositions: Vec<u8>,
    pub(super) provenance: Vec<u8>,
    /// The unit tables the compact records refer to: the source's, then the output's.
    pub(super) units: Option<(Vec<u8>, Vec<u8>)>,
    /// The native receipt of the evaluation, which a complete record retains as the stage's observation.
    pub(super) receipt: Value,
}
/// Measurement runs the same fixed native conversion path on captured bytes and
/// reads the records that path wrote; it adds no conversion of its own.
pub(super) struct MeasureProducer(Renderer);
impl MeasureProducer {
    /// The running package and descriptors a conversion is evaluated under.
    pub(super) fn renderer(&self) -> &Renderer {
        &self.0
    }
    pub(super) fn new(limits: &Limits) -> Result<Self> {
        Ok(Self(Renderer::new(limits)?))
    }
    #[cfg(all(test, feature = "site"))]
    pub(super) fn transform(
        &self,
        args: &Args,
        input: &[u8],
        source: Profile,
        target: Profile,
        limits: &Limits,
    ) -> std::result::Result<Stage, build::EvaluationFailure> {
        self.transform_as(
            args,
            input,
            source,
            target,
            None,
            &regen_formats::Context::default(),
            limits,
            true,
            None,
        )
    }
    /// Convert captured bytes with their bound resources and selected mode, as one evaluation in the compact
    /// form at every size and level: the rows a measurement needs are those of the record a complete run
    /// retains, so a product computed from them is the same whatever the run keeps. `kept` also declares the
    /// output inventory, which only a record retains. Without a named mode the pair selects its declared
    /// conversion.
    #[expect(
        clippy::too_many_arguments,
        reason = "J-INTERFACE: independent source, target and execution controls on the existing conversion interface"
    )]
    pub(super) fn transform_as(
        &self,
        args: &Args,
        input: &[u8],
        source: Profile,
        target: Profile,
        mode: Option<&'static str>,
        bound: &regen_formats::Context<'_>,
        limits: &Limits,
        kept: bool,
        named: Option<&str>,
    ) -> std::result::Result<Stage, build::EvaluationFailure> {
        let failed = |error| build::EvaluationFailure {
            error,
            provider_diagnostics: build::ProviderDiagnostics::default(),
        };
        let mode = match mode {
            Some(mode) => mode,
            None => conversion_mode(source, target).map_err(failed)?,
        };
        #[cfg(test)]
        let compact = !PER_UNIT.get();
        #[cfg(not(test))]
        let compact = true;
        let selection = Selection {
            source,
            target,
            mode,
            destination: named.unwrap_or(destination(target)),
            bound: *bound,
            records: true,
            compact,
            inventory: kept,
            tally: None,
            evidence: compact,
            path: RunPath::Evidence,
        };
        let (evaluation, receipt) = evaluate(&self.0, args, input, selection, limits, None)?;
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
                inventory: kept.then(|| read("output-inventory", report)).transpose()?,
                dispositions: read("dispositions", report)?,
                provenance: read("provenance", report)?,
                units: compact
                    .then(|| {
                        Ok::<_, Error>((
                            read("source-units", report)?,
                            read("output-units", report)?,
                        ))
                    })
                    .transpose()?,
                receipt,
            })
        })()
        .map_err(failed)
    }
}

/// Count what one native dispositions record states: typed-value units kept in
/// the output (mapped, or passed through byte for byte), all typed-value units,
/// and other units the declared normalization excludes.
#[cfg(feature = "documentation")]
pub(super) fn value_coverage(bytes: &[u8]) -> Option<(u64, u64, u64)> {
    value_coverage_of(
        bytes,
        None,
        &regen_core::capacity::SiteCapacity::LargeV1.format_limits(),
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
    /// A conversion's kept record refused for its count names the level that keeps none, not a larger byte
    /// budget.
    fn a_compact_record_refused_for_count_names_evidence_none_not_a_larger_byte_budget() {
        let selection = Selection {
            source: Profile::Json,
            target: Profile::Json,
            mode: "same-profile",
            destination: "result.json",
            bound: regen_formats::Context::default(),
            records: true,
            compact: true,
            inventory: true,
            evidence: true,
            tally: None,
            path: RunPath::Evidence,
        };
        let mut failure = build::EvaluationFailure::from(Error::new(
            Disposition::ProtocolError,
            "protocol_error",
            "metadata count/depth",
        ));
        failure.error.count_depth_limit =
            Some(regen_core::CountDepthLimit::DispositionsOrProvenance);
        limit_hint(&mut failure, "normalize", &Limits::bounded(), &selection);
        let mut document = error_value(&failure.error);
        served::advise(&mut document, &[]);
        served::quicker(&mut document, "normalize");
        assert_eq!(error_code(&failure.error), 7);
        assert_eq!(
            document.get("next"),
            Some(
                &json!({"action":"select_less","evidence":"none","command":"regen normalize --evidence none"})
            )
        );
        assert!(
            failure.error.message.contains("value count")
                && !failure.error.message.contains("byte")
        );
    }

    #[cfg(any(feature = "reqif", feature = "rst", feature = "sysml"))]
    #[test]
    fn table_address_refusal_uses_the_full_capacity() -> Result<()> {
        let limits = capacity(None, ["json", "json"].into_iter())?;
        // Each endpoint repeats the escaped column name. One row nearly fills
        // the bounded budget, so the second row exceeds the remaining bytes.
        let column = "L".repeat(1 << 16);
        let mapping = json!({
            "format": "regen.records-mapping/2",
            "sets": [{
                "records": "", "type": "req", "id": "Key",
                "links": {(&column): {"type": "test", "direction": "outgoing"}}
            }]
        });
        let ends: Vec<_> = (0..2045).map(|i| format!("END{i}")).collect();
        let rows = json!([{"Key": "A", (&column): ends}, {"Key": "B", (&column): ends}]);
        let Err(mut error) = regen_formats::requirements::convert::run_recorded(
            "json-table-to-requirements",
            Profile::Json,
            Profile::Json,
            rows.to_string().as_bytes(),
            &regen_formats::Context {
                mapping: Some(mapping.to_string().as_bytes()),
                ..Default::default()
            },
            &limits,
            &NeverCancel,
        ) else {
            return Err(Error::missing("table source address refusal"));
        };
        let refusal = regen_formats::source::Refusal::of(&error)
            .ok_or_else(|| Error::missing("table memory limit"))?;
        assert!(refusal.what.contains("repeated source pointer"));
        assert_eq!(refusal.allowed, limits.memory_bytes);
        let row_bytes = 4 * "Key".len() + 2 * column.len() * (ends.len() + 2);
        assert_eq!(refusal.observed, 2 * row_bytes as u64);
        capacity_hint(&mut error, &limits, false);
        assert!(error.message.contains("--capacity large"), "{error}");
        Ok(())
    }

    #[test]
    fn a_provider_population_failure_keeps_the_count_and_capacity() {
        let limits = regen_core::capacity::SiteCapacity::BoundedV1.format_limits();
        let mut error = Error::new(
            Disposition::LimitExceeded,
            "provider_operation",
            "compiled provider did not complete",
        );
        population_advice(&mut error, &limits, limits.units + 1, false);
        error.message.insert_str(0, POPULATION_RECORD_HINT);
        let message = error.diagnostic_message();
        assert!(message.contains("--capacity large") && message.contains("allowed 1000000"));
        assert!(!message.contains("more characters)") && message.contains("--evidence none"));
        assert!(message.contains("evidence-producing step. Reduce or split"));
    }

    #[test]
    /// A larger capacity is named only where the refused admission fits it; where only the parse a record or
    /// summary needed was refused, the level that keeps none comes first.
    fn a_parser_refusal_names_only_a_remedy_that_admits_it() {
        let limits = Limits::bounded();
        let remedy = |length, for_record| {
            let mut error = regen_formats::source::Refusal {
                limit: "memory_bytes",
                what: "format parser memory/input admission",
                observed: length * 256_u64 + 4096,
                allowed: limits.memory_bytes,
                quantity: regen_formats::source::Quantity::Bytes,
                exact: true,
            }
            .record();
            if for_record {
                error = error.for_record();
            }
            capacity_hint(&mut error, &limits, true);
            error.message
        };
        assert!(remedy(2_u64 << 20, false).contains("--capacity large"));
        assert!(!remedy(5_u64 << 20, false).contains("--capacity large"));
        let mut document = json!({"disposition":"limit_exceeded","diagnostics":[{"message":remedy(2_u64<<20,true)}]});
        served::quicker(&mut document, "normalize");
        assert_eq!(
            document.get("next"),
            Some(
                &json!({"action":"select_less","evidence":"none","command":"regen normalize --evidence none"})
            )
        );
    }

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
        assert!(EXPERT_HELP.contains(HELP_FORMATS) && help(EXPERT_HELP).contains(&help_formats()));
        if FORMATS.len() == 7 {
            assert_eq!(help(EXPERT_HELP), EXPERT_HELP);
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
        for (alias, canonical) in [
            ("critx-inventory", "inventory"),
            ("critx-packet", "packet"),
            ("critx-binder", "binder"),
            ("critx-plan", "plan"),
            ("cert-policy", "policy"),
            ("critx-cert-policy", "policy"),
            ("critx-add-bundle", "add-bundle"),
            ("critx-record", "record"),
        ] {
            assert_eq!(
                profile(alias).map_err(|error| error.code),
                profile(canonical).map_err(|error| error.code),
                "{alias}"
            );
        }
        let all: Vec<_> = conversions().collect();
        let normalized = FORMATS.len();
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
    fn chain_capacity_includes_each_intermediate_on_both_transports() -> Result<()> {
        // Capacity is selected before route validation. Isolate via from the endpoints.
        for (via, capacity, memory) in [
            ("rst-needs,json", None, 1024),
            ("json,rst-needs", None, 1024),
            ("json,jsonl", None, 256),
            ("rst-needs,json", Some("bounded"), 256),
            ("json,jsonl", Some("large"), 1024),
        ] {
            let mut words = vec!["convert", "--from", "yaml", "--via", via, "--to", "toml"];
            if let Some(name) = capacity {
                words.extend(["--capacity", name]);
            }
            let cli = capacity_limits(&Args::parse(
                words.into_iter().map(str::to_owned).collect(),
            )?)?;
            let mcp = served::capacity(&json!({
                "from":"yaml","via":via,"to":"toml","capacity":capacity
            }))?;
            assert_eq!(cli.memory_bytes, memory << 20);
            assert_eq!(cli, mcp);
        }
        Ok(())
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
            regen_core::capacity::SiteCapacity::LargeV1.format_limits(),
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

/// The evidence levels of `convert` and `normalize` from the inside: what `none` does not start, what the
/// record writer refuses, what an interruption before installation keeps, and how a complete record's rows
/// compare with the records 2.0 installed beside the result.
#[cfg(all(test, feature = "evidence-zip"))]
mod evidence_tests {
    use super::*;
    use regen_core::evidence::{Inputs, Recording, read::Archive, record_if_requested};
    use std::path::PathBuf;
    type Fallible<T> = std::result::Result<T, Box<dyn std::error::Error>>;
    static NEXT: AtomicU64 = AtomicU64::new(0);
    struct Directory(PathBuf);
    impl Directory {
        fn new() -> Fallible<Self> {
            let path = std::env::temp_dir().join(format!(
                "regen-format-evidence-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir(&path)?;
            Ok(Self(path))
        }
        /// The files directly in `out` by name; none where `out` does not exist.
        fn tree(&self, out: &str) -> Fallible<BTreeMap<String, Vec<u8>>> {
            let Ok(entries) = std::fs::read_dir(self.0.join(out)) else {
                return Ok(BTreeMap::new());
            };
            let mut files = BTreeMap::new();
            for entry in entries {
                let entry = entry?;
                files.insert(
                    entry.file_name().to_string_lossy().into_owned(),
                    std::fs::read(entry.path())?,
                );
            }
            Ok(files)
        }
        /// `regen COMMAND OPTIONS --root DIR --json` through [`run`].
        fn run(&self, options: &[&str]) -> Fallible<(Value, u8)> {
            let mut arguments: Vec<String> = options.iter().map(|o| (*o).to_owned()).collect();
            arguments.extend([
                "--root".into(),
                self.0.to_str().ok_or("path")?.into(),
                "--json".into(),
            ]);
            Ok(run(&Args::parse(arguments)?, &Limits::bounded())?)
        }
    }
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[cfg(feature = "imports")]
    #[test]
    fn mapping_and_plain_conversion_share_the_process_handler() -> Fallible<()> {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/report-mapping")
            .canonicalize()?;
        let mapping = Args::parse(
            [
                "map",
                "--root",
                fixtures.to_str().ok_or("non-UTF-8 fixtures path")?,
                "--mapping",
                "clippy-jsonl.toml",
                "--input",
                "clippy.jsonl",
            ]
            .map(str::to_owned)
            .into(),
        )?;
        let limits = Limits::bounded();
        let mapped: Value = serde_json::from_slice(&import_cli::run(&mapping, &limits)?)?;
        assert_eq!(
            mapped
                .pointer("/rows/0/fields/rule/value")
                .and_then(Value::as_str),
            Some("clippy::needless_bool")
        );

        let directory = Directory::new()?;
        std::fs::write(directory.0.join("input.json"), b"[1, 2]")?;
        let (report, code) = directory.run(&[
            "normalize",
            "--format",
            "json",
            "--input",
            "input.json",
            "--output",
            "out",
            "--evidence",
            "none",
        ])?;
        assert_eq!(code, 0, "{report}");
        assert_eq!(
            std::fs::read(directory.0.join("out/result.json"))?,
            b"[1,2]\n"
        );
        Ok(())
    }

    #[cfg(all(feature = "yaml", feature = "jsonl"))]
    #[test]
    fn chain_installation_failure_leaves_the_old_generation_unclaimed() -> Fallible<()> {
        let directory = Directory::new()?;
        std::fs::create_dir(directory.0.join("out"))?;
        std::fs::write(directory.0.join("out/old"), b"retained")?;
        std::fs::write(directory.0.join("in"), b"[1, 2]")?;
        let previous = directory.tree("out")?;
        INTERRUPT.set(Some(build::host::InstallPoint::AfterStageSync));
        let result = directory.run(&[
            "convert",
            "--from",
            "yaml",
            "--via",
            "auto",
            "--to",
            "jsonl",
            "--input",
            "in",
            "--output",
            "out",
            "--evidence",
            "none",
        ]);
        INTERRUPT.set(None);
        let (report, code) = result?;
        assert_eq!(code, 8, "{report}");
        assert_eq!(report.pointer("/installation/outcome"), Some(&json!("old")));
        assert!(report.get("chain").is_none() && report.get("inventory").is_none());
        assert_eq!(directory.tree("out")?, previous);
        Ok(())
    }

    /// An interruption at each installation point before the new tree replaces the old one keeps the
    /// previous generation whole: its result and its record, byte for byte.
    #[test]
    fn an_interruption_before_installation_keeps_the_previous_generation() -> Fallible<()> {
        use build::host::InstallPoint;
        for (point, level) in [
            (InstallPoint::AfterJournalCreate, "none"),
            (InstallPoint::BeforeStageFile, "summary"),
            (InstallPoint::AfterStageSync, "none"),
            (InstallPoint::AfterStageSync, "complete"),
        ] {
            let directory = Directory::new()?;
            std::fs::write(directory.0.join("input.json"), br#"{"a":[1,2,3]}"#)?;
            let options = [
                "normalize",
                "--format",
                "json",
                "--input",
                "input.json",
                "--output",
                "out",
            ];
            let (_, code) = directory.run(&[&options[..], &["--evidence", "complete"]].concat())?;
            assert_eq!(code, 0);
            let previous = directory.tree("out")?;
            std::fs::write(directory.0.join("input.json"), br#"{"a":[4]}"#)?;
            INTERRUPT.set(Some(point));
            let interrupted = directory.run(&[&options[..], &["--evidence", level]].concat());
            INTERRUPT.set(None);
            let (report, code) = interrupted?;
            assert_ne!(code, 0, "{point:?}: {report}");
            assert_eq!(
                report.pointer("/installation/outcome"),
                Some(&json!("old")),
                "{point:?}"
            );
            assert_eq!(directory.tree("out")?, previous, "{point:?} {level}");
        }
        Ok(())
    }

    /// An interruption between the installer's two renames, at each level: the previous generation is whole
    /// under the backup name beside a recovery journal and nothing stands at the output path; the next run of
    /// the command refuses and names the recovery; `restore-old` puts the previous generation, result and
    /// companion, whole back at the path (`finish-new` the new one), `cleanup` closes the journal, and the
    /// command then installs again.
    #[test]
    fn an_interruption_between_the_renames_is_recovered_whole() -> Fallible<()> {
        use build::host::{InstallPoint, RecoveryAction};
        for (level, action) in [
            ("none", RecoveryAction::RestoreOld),
            ("summary", RecoveryAction::RestoreOld),
            ("complete", RecoveryAction::RestoreOld),
            ("summary", RecoveryAction::FinishNew),
        ] {
            let directory = Directory::new()?;
            std::fs::write(directory.0.join("input.json"), br#"{"a":[1,2,3]}"#)?;
            let options = [
                "normalize",
                "--format",
                "json",
                "--input",
                "input.json",
                "--output",
                "out",
            ];
            let (_, code) = directory.run(&[&options[..], &["--evidence", "complete"]].concat())?;
            assert_eq!(code, 0);
            let previous = directory.tree("out")?;
            std::fs::write(directory.0.join("input.json"), br#"{"a":[4]}"#)?;
            INTERRUPT.set(Some(InstallPoint::AfterOldRename));
            let interrupted = directory.run(&[&options[..], &["--evidence", level]].concat());
            INTERRUPT.set(None);
            let (report, code) = interrupted?;
            assert_ne!(code, 0, "{level}: {report}");
            assert!(report.get("evidence").is_none(), "{level}: {report}");
            assert!(!directory.0.join("out").exists(), "{level}");
            assert_eq!(directory.tree(".regen-old-out")?, previous, "{level}");
            assert!(directory.0.join(".regen-recovery-out.json").exists());
            println!(
                "{level}, {action:?}: interrupted after the old rename, exit {code}; out absent; .regen-old-out holds {} files, the previous generation",
                previous.len()
            );
            // The next run does not touch the retained state; it names the recovery.
            let (report, code) = directory.run(&[&options[..], &["--evidence", level]].concat())?;
            assert_ne!(code, 0, "{level}: {report}");
            assert!(report.to_string().contains("recovery_required"), "{report}");
            println!(
                "{level}, {action:?}: the next run exits {code}, recovery_required; the retained state unchanged"
            );
            assert_eq!(directory.tree(".regen-old-out")?, previous, "{level}");
            let root = HostRoot::authorize(&directory.0)?;
            root.recover("out", action, &Limits::bounded())?;
            let recovered = directory.tree("out")?;
            if action == RecoveryAction::RestoreOld {
                assert_eq!(recovered, previous, "{level}");
            } else {
                assert_eq!(
                    recovered.len(),
                    if level == "none" { 1 } else { 2 },
                    "{level}"
                );
                assert_ne!(recovered, previous, "{level}");
            }
            root.recover("out", RecoveryAction::Cleanup, &Limits::bounded())?;
            assert!(!directory.0.join(".regen-recovery-out.json").exists());
            assert!(!directory.0.join(".regen-old-out").exists());
            let (report, code) = directory.run(&[&options[..], &["--evidence", level]].concat())?;
            assert_eq!(code, 0, "{level}: {report}");
            println!(
                "{level}, {action:?}: recover put {} whole files at out, cleanup closed the journal, the run after it exits {code}",
                recovered.len()
            );
        }
        Ok(())
    }

    /// The digests of what `b.json` would have installed: its normalized result and its record, from a run into
    /// another output directory.
    fn run_candidate_digests(directory: &Directory) -> Fallible<Vec<String>> {
        let (_, code) = directory.run(&[
            "normalize",
            "--format",
            "json",
            "--input",
            "b.json",
            "--output",
            "candidate",
            "--evidence",
            "complete",
        ])?;
        assert_eq!(code, 0);
        Ok(vec![
            sha256(&std::fs::read(directory.0.join("candidate/result.json"))?),
            sha256(&std::fs::read(
                directory.0.join("candidate/regen-evidence.zip"),
            )?),
        ])
    }
    /// A recovery journal in the way of the installation: the command fails, and its document holds the
    /// installation's observations, the refusal and what to do, and nothing of the candidate; the installed
    /// record is the earlier one.
    #[test]
    fn a_refused_installation_names_no_companion() -> Fallible<()> {
        let directory = Directory::new()?;
        std::fs::write(directory.0.join("a.json"), b"[1]")?;
        std::fs::write(directory.0.join("b.json"), b"[2]")?;
        let run = |input: &str| {
            directory.run(&[
                "normalize",
                "--format",
                "json",
                "--input",
                input,
                "--output",
                "out",
                "--evidence",
                "complete",
            ])
        };
        let (_, code) = run("a.json")?;
        assert_eq!(code, 0);
        let previous = directory.tree("out")?;
        std::fs::write(directory.0.join(".regen-recovery-out.json"), b"{}")?;
        let (report, code) = run("b.json")?;
        assert_eq!(code, 8, "{report}");
        // The whole document: only the allowed members, and nothing of the candidate in any of them.
        let members: Vec<&String> = report.as_object().ok_or("an object")?.keys().collect();
        assert!(
            members
                .iter()
                .all(|name| FAILED_INSTALLATION_MEMBERS.contains(&name.as_str())),
            "{report}"
        );
        let text = report.to_string();
        let candidate = run_candidate_digests(&directory)?;
        for named in ["result.json", "regen-evidence.zip", "destination"]
            .into_iter()
            .map(str::to_owned)
            .chain(candidate)
        {
            assert!(!text.contains(&named), "{named}: {report}");
        }
        assert_eq!(
            report.pointer("/next/action"),
            Some(&json!("needs_operator")),
            "{report}"
        );
        assert_eq!(directory.tree("out")?, previous);
        Ok(())
    }

    /// A companion's name, in any case, is refused as the destination itself and as its first directory at every
    /// level, as are the names of the five format records a run at `summary` or `complete` declares; a deeper
    /// directory of that name is accepted.
    #[test]
    fn a_reserved_name_is_refused_as_a_destination_at_every_level() -> Fallible<()> {
        let directory = Directory::new()?;
        std::fs::write(directory.0.join("in.json"), b"{}")?;
        for level in ["none", "summary", "complete"] {
            for destination in [
                "regen-evidence.zip",
                "REGEN-SUMMARY.JSON",
                "regen-evidence.zip/result.json",
                "Regen-Summary.json/x/result.json",
                "format-inventory.json/result.json",
                "FORMAT-PROVENANCE.JSON",
            ] {
                let refused = directory
                    .run(&[
                        "normalize",
                        "--format",
                        "json",
                        "--input",
                        "in.json",
                        "--output",
                        "out",
                        "--destination",
                        destination,
                        "--evidence",
                        level,
                    ])
                    .err()
                    .ok_or_else(|| format!("{level} {destination}: accepted"))?;
                assert!(
                    refused.to_string().contains("evidence companions"),
                    "{refused}"
                );
                assert!(!directory.0.join("out").exists());
            }
            // A companion is installed at the top of the output directory: a deeper directory of its name, or a
            // file of its name below another directory, is an ordinary path.
            for (at, destination) in [
                "nested/regen-evidence.zip",
                "nested/REGEN-EVIDENCE.ZIP/result.json",
            ]
            .into_iter()
            .enumerate()
            {
                let output = format!("{level}-{at}");
                let (report, code) = directory.run(&[
                    "normalize",
                    "--format",
                    "json",
                    "--input",
                    "in.json",
                    "--output",
                    &output,
                    "--destination",
                    destination,
                    "--evidence",
                    level,
                ])?;
                assert_eq!(code, 0, "{level} {destination}: {report}");
            }
        }
        Ok(())
    }

    /// The writer's rules for compact rows, where no receipt binds the rows first: the compact records of a real
    /// conversion, with its receipt, bindings and checks, packaged as the format stage of a measurement are
    /// written, and the same records with a disposition row that names a unit beyond its table, or a provenance
    /// edge of an operation outside its dictionary, are refused before the destination exists. So is a converted
    /// output whose bytes are not the ones its stage's binding names: no rule about a conversion's own outputs is
    /// met first in such a stage.
    #[cfg(feature = "toml")]
    #[test]
    fn the_writer_refuses_compact_rows_outside_their_tables() -> Fallible<()> {
        let mode = "json-to-toml-checked";
        let (source, target) = (Profile::Json, Profile::Toml);
        let run = evaluated(br#"{"pump":{"rate":42,"name":"p"}}"#, source, target, mode)?;
        let read = |id: &str| -> Fallible<Vec<u8>> {
            Ok(run
                .evaluation
                .generation
                .get(id)
                .ok_or(id.to_owned())?
                .read_bytes(u64::MAX, &NeverCancel)?
                .into_owned())
        };
        let directory = Directory::new()?;
        let corrupt = |text: Vec<u8>, from: &str, to: &str| -> Fallible<Vec<u8>> {
            let text = String::from_utf8(text)?;
            if !text.contains(from) {
                return Err(format!("no {from}").into());
            }
            Ok(text.replacen(from, to, 1).into_bytes())
        };
        // A case: its name, the member it changes with the text it replaces and the replacement, and the
        // refusals it may meet (the compact codec names the owner or the dictionary it misses).
        type Case<'a> = (&'a str, Option<(&'a str, &'a str, &'a str)>, &'a [&'a str]);
        let cases: [Case<'_>; 4] = [
            ("as written", None, &[]),
            (
                "disposition row beyond its table",
                Some(("dispositions", "[\"0/3/", "[\"0/3/9")),
                &["owner", "dictionary"],
            ),
            (
                "edge operation outside its dictionary",
                Some(("provenance", ",0,0]", ",7,0]")),
                &["owner", "dictionary"],
            ),
            (
                "a retained member that is not the one its binding names",
                Some(("result", "pump", "pumq")),
                &["retained converted-output result.toml differs from its stage's binding"],
            ),
        ];
        record_if_requested(
            Recording::parse("complete")?,
            |level, inputs| -> Fallible<()> {
                let Recording::Complete(writer) = level else {
                    return Err("not complete".into());
                };
                // The conversion's own record: its bindings, checks and receipt.
                let parts = run.parts(inputs, source, target, mode)?;
                let receipt = parts
                    .bodies
                    .iter()
                    .find(|(path, ..)| *path == "native-observation.json")
                    .map(|(.., body)| body.clone())
                    .ok_or("receipt")?;
                let bindings = &parts.run.bindings;
                let producer = evidence::Producer {
                    sha256: sha256(b"producer"),
                    version: env!("CARGO_PKG_VERSION").into(),
                };
                let record = evidence::Record::new(inputs, &producer, "regen.measure", &[], &[]);
                let template = serde_json::to_value(bindings)?;
                let (checks, selected) = (
                    serde_json::to_value(&parts.run.checks)?,
                    serde_json::to_value(&parts.run.selection.checks)?,
                );
                for (at, (name, change, refusals)) in cases.into_iter().enumerate() {
                    let mut bodies: Vec<(&str, &str, Vec<u8>)> = Vec::new();
                    for (path, role, id) in RECORD_MEMBERS {
                        let mut body = read(id)?;
                        if let Some((changed, from, to)) = change
                            && changed == id
                        {
                            body = corrupt(body, from, to)?;
                        }
                        bodies.push((path, role, body));
                    }
                    bodies.push(("regen-metrics.json", "metrics", b"{}".to_vec()));
                    let mut result = read("result")?;
                    if let Some(("result", from, to)) = change {
                        result = corrupt(result, from, to)?;
                    }
                    bodies.push(("result.toml", "converted-output", result));
                    bodies.push((
                        "native-observation.json",
                        "native-observation",
                        receipt.clone(),
                    ));
                    bodies.push(("run.json", "run", Vec::new()));
                    bodies.sort_by(|a, b| a.0.cmp(b.0));
                    // Every retained member is bound under its role, with the bytes it holds in this case.
                    let mut bindings: Vec<evidence::Binding> =
                        serde_json::from_value(template.clone())?;
                    for (path, role, body) in &bodies {
                        if !matches!(*role, "run" | "converted-output" | "native-observation") {
                            bindings.push(evidence::Binding::new(
                                inputs,
                                (*role).into(),
                                (*path).into(),
                                Some(body.len() as u64),
                                sha256(body),
                            ));
                        }
                    }
                    bindings.sort_by(|a, b| (&a.role, &a.key).cmp(&(&b.role, &b.key)));
                    let measured = evidence::Run::new(
                        inputs,
                        "regen.measure".into(),
                        evidence::Selection {
                            capacity: "bounded".into(),
                            checks: serde_json::from_value(selected.clone())?,
                            evidence: "complete".into(),
                            origin: "explicit".into(),
                            parameters: evidence::Parameters::default(),
                            site_capacity: None,
                        },
                        bindings,
                        serde_json::from_value(checks.clone())?,
                    );
                    let members: Vec<evidence::Member<'_>> = bodies
                        .iter()
                        .map(|(path, role, _)| evidence::Member {
                            path,
                            role,
                            stage: "main",
                            bytes: None,
                        })
                        .collect();
                    let dest = directory.0.join(format!("{at}.zip"));
                    let result = writer.write(&dest, record, &measured, &members, |member| {
                        bodies
                            .iter()
                            .find(|(path, ..)| *path == member.path)
                            .map(|(.., body)| io::Cursor::new(body.as_slice()))
                            .ok_or_else(|| Error::missing("member"))
                    });
                    if change.is_none() {
                        result.map_err(|e| format!("{name}: {e}"))?;
                        Archive::open(std::fs::File::open(&dest)?)?;
                    } else {
                        let refused = result.err().ok_or_else(|| format!("{name}: written"))?;
                        assert!(
                            refusals
                                .iter()
                                .any(|refusal| refused.message.contains(refusal)),
                            "{name}: {}",
                            refused.message
                        );
                        assert!(!dest.exists(), "{name}");
                    }
                }
                Ok(())
            },
        )
        .ok_or("no level")??;
        Ok(())
    }

    /// The writer applies the unpack limits to the records it writes: a member path component of 256 bytes, a
    /// path of 33 components, a path of 4,097 bytes and a listing whose paths make 262,145 directories are each
    /// refused before the destination exists, and the same layout one inside each limit is written.
    #[test]
    fn the_writer_refuses_member_paths_beyond_the_unpack_limits() -> Fallible<()> {
        let directory = Directory::new()?;
        let chain = |top: usize, components: usize| {
            std::iter::once(format!("t{top}"))
                .chain((1..components).map(|i| i.to_string()))
                .collect::<Vec<_>>()
                .join("/")
        };
        // A path of `bytes` bytes in components of at most 255 bytes, fewer than 32 of them.
        let long = |bytes: usize| {
            let parts: Vec<String> = (0..bytes.div_ceil(250))
                .map(|i| {
                    let left = bytes - i * 250;
                    "p".repeat(left.min(250))
                })
                .collect();
            let path = parts.join("/");
            path.get(..bytes).map(str::to_owned).unwrap_or(path)
        };
        let cases: [(&str, Vec<String>, bool); 8] = [
            ("path of 4,096 bytes", vec![long(4096)], true),
            ("path of 4,097 bytes", vec![long(4097)], false),
            (
                "component of 255 bytes",
                vec![format!("d/{}", "x".repeat(255))],
                true,
            ),
            (
                "component of 256 bytes",
                vec![format!("d/{}", "x".repeat(256))],
                false,
            ),
            ("32 components", vec![chain(0, 32)], true),
            ("33 components", vec![chain(0, 33)], false),
            (
                "262,144 directories",
                (0..8456)
                    .map(|t| chain(t, 32))
                    .chain(std::iter::once(chain(8456, 9)))
                    .collect(),
                true,
            ),
            (
                "262,145 directories",
                (0..8456)
                    .map(|t| chain(t, 32))
                    .chain([chain(8456, 9), chain(8457, 2)])
                    .collect(),
                false,
            ),
        ];
        record_if_requested(
            Recording::parse("complete")?,
            |level, inputs| -> Fallible<()> {
                let Recording::Complete(writer) = level else {
                    return Err("not complete".into());
                };
                let producer = evidence::Producer {
                    sha256: sha256(b"producer"),
                    version: env!("CARGO_PKG_VERSION").into(),
                };
                for (at, (name, mut paths, written)) in cases.into_iter().enumerate() {
                    paths.push("run.json".into());
                    paths.sort();
                    let members: Vec<evidence::Member<'_>> = paths
                        .iter()
                        .map(|path| evidence::Member {
                            path,
                            role: if path == "run.json" { "run" } else { "primary" },
                            stage: "main",
                            bytes: (path != "run.json").then_some(0),
                        })
                        .collect();
                    // Every retained member is bound: an empty product under its path.
                    let bindings = paths
                        .iter()
                        .filter(|path| *path != "run.json")
                        .map(|path| {
                            evidence::Binding::new(
                                inputs,
                                "primary".into(),
                                path.clone(),
                                Some(0),
                                sha256(b""),
                            )
                        })
                        .collect();
                    let run = evidence::Run::new(
                        inputs,
                        "regen.build".into(),
                        evidence::Selection {
                            capacity: "bounded".into(),
                            checks: vec![],
                            evidence: "complete".into(),
                            origin: "explicit".into(),
                            parameters: evidence::Parameters::default(),
                            site_capacity: None,
                        },
                        bindings,
                        vec![],
                    );
                    let record = evidence::Record::new(inputs, &producer, "regen.build", &[], &[]);
                    let dest = directory.0.join(format!("{at}.zip"));
                    let result = writer.write(&dest, record, &run, &members, |_| Ok(io::empty()));
                    if written {
                        result.map_err(|e| format!("{name}: {e}"))?;
                        assert!(dest.exists(), "{name}");
                    } else {
                        let refused = result.err().ok_or_else(|| format!("{name}: written"))?;
                        // A path over 4,096 bytes is not a portable member path; the other bounds are limits.
                        let code = if name.starts_with("path of") {
                            "run_record"
                        } else {
                            "limit_exceeded"
                        };
                        assert_eq!(refused.code, code, "{name}: {}", refused.message);
                        assert!(!dest.exists(), "{name}");
                    }
                }
                Ok(())
            },
        )
        .ok_or("no level")??;
        Ok(())
    }

    /// A removed 2.0 selection is refused before anything is read, and the command's failure document names
    /// its replacement in `next`.
    #[test]
    fn a_removed_selection_names_its_replacement_in_next() -> Fallible<()> {
        let directory = Directory::new()?;
        for (option, value, replacement) in [
            ("--mode", "full", "--evidence complete"),
            ("--mode", "quick", "--evidence none"),
            ("--records", "compact", "--evidence complete"),
        ] {
            let (document, code) = directory.run(&[
                "normalize",
                "--format",
                "json",
                "--input",
                "absent.json",
                "--output",
                "out",
                option,
                value,
            ])?;
            assert_eq!(code, 2);
            assert_eq!(
                document.get("next"),
                Some(
                    &json!({"action":"replace_option","option":option,"replacement":replacement,
                    "command":format!("regen normalize {replacement}")})
                )
            );
            assert!(
                document
                    .pointer("/diagnostics/0/message")
                    .and_then(Value::as_str)
                    .is_some_and(|m| m.contains(&format!("{option} was removed in 2.1"))
                        && m.contains(replacement))
            );
        }
        Ok(())
    }

    /// One evaluation of a small JSON-to-TOML conversion with the records a complete record retains.
    struct Evaluated {
        renderer: Renderer,
        evaluation: build::Evaluation,
        report: Value,
    }
    fn evaluated(
        input: &[u8],
        source: Profile,
        target: Profile,
        mode: &'static str,
    ) -> Fallible<Evaluated> {
        let limits = Limits::bounded();
        let renderer = Renderer::new(&limits)?;
        let selection = Selection {
            source,
            target,
            mode,
            destination: destination(target),
            bound: regen_formats::Context::default(),
            records: true,
            compact: true,
            inventory: true,
            evidence: true,
            tally: None,
            path: RunPath::Evidence,
        };
        let (evaluation, report) = evaluate(
            &renderer,
            &Args::parse(vec!["convert".into()])?,
            input,
            selection,
            &limits,
            None,
        )
        .map_err(|failure| failure.error)?;
        Ok(Evaluated {
            renderer,
            evaluation,
            report,
        })
    }
    impl Evaluated {
        fn parts(
            &self,
            inputs: &Inputs,
            source: Profile,
            target: Profile,
            mode: &'static str,
        ) -> Result<Parts> {
            let request = self
                .report
                .pointer("/convenience/request_id")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let conversion = Conversion {
                operation: "regen.convert",
                origin: evidence::Origin::Explicit,
                mode,
                source,
                target,
                destination: destination(target),
                request,
                resources: [false; 3],
            };
            let records = RECORD_MEMBERS
                .iter()
                .map(|(_, _, id)| {
                    Ok(self
                        .evaluation
                        .generation
                        .get(id)
                        .ok_or_else(|| Error::missing("record"))?
                        .read_bytes(u64::MAX, &NeverCancel)?
                        .into_owned())
                })
                .collect::<Result<Vec<_>>>()?;
            collect(
                inputs,
                &conversion,
                &self.report,
                records,
                self.renderer.package.sha256(),
                "bounded",
            )
        }
    }
    /// A change to a record's parts; `None` where the record lacks what it changes.
    type Mutation = Box<dyn Fn(&mut Parts, &Inputs) -> Option<()>>;
    fn binding<'a>(parts: &'a mut Parts, role: &str) -> Option<&'a mut evidence::Binding> {
        parts.run.bindings.iter_mut().find(|b| b.role == role)
    }
    /// The binding of `role` for the adapter that ran the receipt's node, the target's.
    fn adapter<'a>(parts: &'a mut Parts, role: &str) -> Option<&'a mut evidence::Binding> {
        parts
            .run
            .bindings
            .iter_mut()
            .find(|b| b.role == role && b.key.starts_with("regen-formats-toml"))
    }
    /// The binding of `role` for the source's parser, which only the receipt's policies and
    /// validators name.
    fn parser<'a>(parts: &'a mut Parts, role: &str) -> Option<&'a mut evidence::Binding> {
        parts
            .run
            .bindings
            .iter_mut()
            .find(|b| b.role == role && b.key.starts_with("regen-formats-json"))
    }
    fn body<'a>(parts: &'a mut Parts, path: &str) -> Option<&'a mut Vec<u8>> {
        parts
            .bodies
            .iter_mut()
            .find(|(p, ..)| *p == path)
            .map(|(.., body)| body)
    }
    fn check(parts: &mut Parts) -> Option<&mut evidence::Check> {
        parts.run.checks.first_mut()
    }
    /// Change the native receipt the record retains, as a document.
    fn receipt(parts: &mut Parts, change: impl FnOnce(&mut Value) -> Option<()>) -> Option<()> {
        let bytes = body(parts, "native-observation.json")?;
        let mut document: Value = serde_json::from_slice(bytes).ok()?;
        change(&mut document)?;
        *bytes = serde_json::to_vec(&document).ok()?;
        Some(())
    }
    /// Give every artifact of a document with the digest `old` the length and digest of its new bytes.
    fn restate(document: &mut Value, old: &str, length: u64, new: &str) {
        match document {
            Value::Object(members) => {
                if members.get("sha256").and_then(Value::as_str) == Some(old) {
                    members.insert("sha256".into(), json!(new));
                    members.insert("bytes".into(), json!(length));
                }
                for member in members.values_mut() {
                    restate(member, old, length, new);
                }
            }
            Value::Array(items) => {
                for item in items {
                    restate(item, old, length, new);
                }
            }
            _ => (),
        }
    }
    /// Replace one text in every compact member of the conversion's stage, so that they still agree.
    fn compact_text(parts: &mut Parts, from: &str, to: &str) -> Option<()> {
        for path in [
            "format-source-units.json",
            "format-dispositions.json",
            "format-provenance.json",
        ] {
            let text = String::from_utf8(body(parts, path)?.clone()).ok()?;
            if !text.contains(from) {
                return None;
            }
            *body(parts, path)? = text.replace(from, to).into_bytes();
        }
        Some(())
    }
    fn observation(parts: &mut Parts) -> Option<&mut evidence::Observation> {
        check(parts)?.observation.as_mut()
    }
    fn options(parts: &mut Parts) -> &mut Vec<[String; 2]> {
        parts
            .run
            .selection
            .parameters
            .options
            .get_or_insert_default()
    }
    /// Every rule the run record contract words for a conversion's writer, each violated once in a record
    /// built from a real conversion, and the writer's refusal: nothing exists at the destination afterwards.
    /// The unmodified record is written and opened by the library's reader.
    fn writer_rules() -> Vec<(&'static str, &'static str, Mutation)> {
        fn m(f: impl Fn(&mut Parts, &Inputs) -> Option<()> + 'static) -> Mutation {
            Box::new(f)
        }
        vec![
            // A selection consistent with the native invocation.
            (
                "conversion parameter equals the receipt's",
                "parameter mismatch",
                m(|p, _| {
                    p.run.selection.parameters.conversion = Some("toml-to-json-checked".into());
                    Some(())
                }),
            ),
            (
                "source format parameter equals the receipt's",
                "parameter mismatch",
                m(|p, _| {
                    p.run.selection.parameters.source_format = Some("toml11".into());
                    Some(())
                }),
            ),
            (
                "target format parameter equals the receipt's",
                "parameter mismatch",
                m(|p, _| {
                    p.run.selection.parameters.target_format =
                        Some("json-rfc8259-unique-utf8".into());
                    Some(())
                }),
            ),
            (
                "destination parameter equals the receipt's",
                "parameter mismatch",
                m(|p, _| {
                    p.run.selection.parameters.destination = Some("other.toml".into());
                    Some(())
                }),
            ),
            (
                "request parameter equals the receipt's",
                "parameter mismatch",
                m(|p, _| {
                    p.run.selection.parameters.request_id = Some("format-other".into());
                    Some(())
                }),
            ),
            (
                "each native plan input is a manifest input",
                "native input binding",
                m(|p, _| {
                    p.inputs.retain(|b| b.role != "source");
                    Some(())
                }),
            ),
            (
                "the native primary output is a manifest output",
                "the native primary output is not a manifest output",
                m(|p, _| {
                    p.outputs.retain(|b| b.role != "primary");
                    Some(())
                }),
            ),
            (
                "a direct conversion has exactly one primary output, whatever the inventory omits",
                "a direct conversion has exactly one primary manifest output",
                m(|p, _| {
                    // The result removed from the receipt's inventory and from the outputs, its binding and the
                    // five format members left.
                    receipt(p, |doc| {
                        doc.pointer_mut("/inventory/entries")?
                            .as_array_mut()?
                            .retain(|e| {
                                e.pointer("/artifact/role") != Some(&Value::from("primary"))
                            });
                        Some(())
                    })?;
                    p.outputs.retain(|b| b.role != "primary");
                    Some(())
                }),
            ),
            (
                "a direct conversion's receipt has exactly one node",
                "a direct conversion's receipt has exactly one node",
                m(|p, _| {
                    receipt(p, |doc| {
                        *doc.get_mut("nodes")? = Value::Array(Vec::new());
                        Some(())
                    })
                }),
            ),
            (
                "a bound inventory entry that is no output has a member",
                "the native inventory entry extra is neither a manifest output nor a retained member",
                m(|p, inputs| {
                    let digest = sha256(b"extra");
                    receipt(p, |doc| {
                        let entries = doc.pointer_mut("/inventory/entries")?.as_array_mut()?;
                        let mut entry = entries.first()?.clone();
                        let artifact = entry.get_mut("artifact")?.as_object_mut()?;
                        for (name, value) in [
                            ("role", json!("extra")),
                            ("id", json!("extra")),
                            ("bytes", json!(5)),
                            ("sha256", json!(digest)),
                        ] {
                            artifact.insert(name.into(), value);
                        }
                        entries.push(entry);
                        Some(())
                    })?;
                    p.run.bindings.push(evidence::Binding::new(
                        inputs,
                        "extra".into(),
                        "extra".into(),
                        Some(5),
                        sha256(b"extra"),
                    ));
                    p.run
                        .bindings
                        .sort_by(|a, b| (&a.role, &a.key).cmp(&(&b.role, &b.key)));
                    Some(())
                }),
            ),
            (
                "a compact table's owner is its stage's binding of that artifact",
                "unit table artifact differs from stage binding",
                m(|p, _| {
                    let digest = p
                        .run
                        .bindings
                        .iter()
                        .find(|b| b.role == "source")?
                        .sha256
                        .clone();
                    let paths = [
                        "format-source-units.json",
                        "format-dispositions.json",
                        "format-provenance.json",
                    ];
                    let before = paths
                        .iter()
                        .map(|path| body(p, path).map(|bytes| sha256(bytes)))
                        .collect::<Option<Vec<_>>>()?;
                    compact_text(p, &digest, &sha256(b"another source"))?;
                    // The changed members stay the ones their bindings and the receipt name; only the table's
                    // owner differs from the stage's binding of the source.
                    for (path, old) in paths.iter().zip(before) {
                        let bytes = body(p, path)?.clone();
                        let (length, new) = (u64::try_from(bytes.len()).ok()?, sha256(&bytes));
                        for binding in p.run.bindings.iter_mut().filter(|b| b.sha256 == old) {
                            binding.bytes = Some(length);
                            binding.sha256 = new.clone();
                        }
                        receipt(p, |doc| {
                            restate(doc, &old, length, &new);
                            Some(())
                        })?;
                    }
                    Some(())
                }),
            ),
            (
                "every manifest output is a native inventory entry",
                "native output binding",
                m(|p, inputs| {
                    let bound = |p: &Parts| -> Option<evidence::Binding> {
                        let b = p.run.bindings.iter().find(|b| b.role == "dispositions")?;
                        Some(evidence::Binding::new(
                            inputs,
                            "primary".into(),
                            "result-2".into(),
                            b.bytes,
                            b.sha256.clone(),
                        ))
                    };
                    let (output, binding) = (bound(p)?, bound(p)?);
                    p.outputs.push(output);
                    p.run.bindings.push(binding);
                    p.run
                        .bindings
                        .sort_by(|a, b| (&a.role, &a.key).cmp(&(&b.role, &b.key)));
                    Some(())
                }),
            ),
            (
                "an inventory entry that is no output is retained with its binding's identity",
                "neither a manifest output nor a retained member",
                m(|p, _| {
                    body(p, "format-dispositions.json")?.push(b' ');
                    Some(())
                }),
            ),
            (
                "the effective source option is recorded",
                "missing effective source option",
                m(|p, _| {
                    p.run.selection.parameters.options = None;
                    Some(())
                }),
            ),
            (
                "a file option records its binding's [role,key]",
                "file option requires a binding identity",
                m(|p, _| {
                    options(p).first_mut()?[1] = "\"input\"".into();
                    Some(())
                }),
            ),
            (
                "a file option names an input binding",
                "effective option does not identify its input",
                m(|p, _| {
                    options(p).first_mut()?[1] = "[\"primary\",\"result\"]".into();
                    Some(())
                }),
            ),
            // Bindings: every identity the native receipt names.
            (
                "every native artifact is bound",
                "unbound native identity",
                m(|p, _| {
                    p.run
                        .bindings
                        .retain(|b| !(b.role == "schema" && b.key == "schema-2"));
                    Some(())
                }),
            ),
            (
                "a native artifact's binding has its length and digest",
                "native closure mismatch",
                m(|p, _| {
                    binding(p, "schema")?.bytes = Some(1);
                    Some(())
                }),
            ),
            (
                "a versioned identity is bound by its digest",
                "native profile or policy identity",
                m(|p, _| {
                    binding(p, "identity")?.sha256 = sha256(b"other");
                    Some(())
                }),
            ),
            (
                "the node's resource closure is bound",
                "native resource closure mismatch",
                m(|p, _| {
                    binding(p, "resource-set")?.sha256 = sha256(b"other");
                    Some(())
                }),
            ),
            (
                "each implementation is bound by its package digest",
                "native implementation identity",
                m(|p, _| {
                    adapter(p, "implementation")?.sha256 = sha256(b"other");
                    Some(())
                }),
            ),
            (
                "each descriptor is bound by its digest",
                "native implementation identity",
                m(|p, _| {
                    adapter(p, "descriptor")?.sha256 = sha256(b"other");
                    Some(())
                }),
            ),
            (
                "the source parser's implementation is bound by its package digest",
                "native implementation identity",
                m(|p, _| {
                    parser(p, "implementation")?.sha256 = sha256(b"other");
                    Some(())
                }),
            ),
            (
                "the source parser's descriptor is bound by its digest",
                "native implementation identity",
                m(|p, _| {
                    parser(p, "descriptor")?.sha256 = sha256(b"other");
                    Some(())
                }),
            ),
            (
                "the source parser's runtime closure is bound by its length and digest",
                "native runtime closure mismatch",
                m(|p, _| {
                    parser(p, "runtime-closure")?.bytes = Some(1);
                    Some(())
                }),
            ),
            (
                "the node's invocation is bound to its stage",
                "unbound stage invocation",
                m(|p, _| {
                    binding(p, "invocation")?.sha256 = sha256(b"other");
                    Some(())
                }),
            ),
            (
                "the selected capacity is the node's",
                "native capacity mismatch",
                m(|p, _| {
                    p.run.selection.capacity = "large".into();
                    Some(())
                }),
            ),
            (
                "the producer is the running format adapter",
                "producer identity",
                m(|p, _| {
                    p.producer.sha256 = sha256(b"other");
                    Some(())
                }),
            ),
            (
                "the producer version is the running version",
                "producer identity",
                m(|p, _| {
                    p.producer.version = "2.0.99".into();
                    Some(())
                }),
            ),
            (
                "manifest inputs and outputs equal their run bindings",
                "manifest file identity differs from run binding",
                m(|p, _| {
                    p.outputs.first_mut()?.sha256 = sha256(b"other");
                    Some(())
                }),
            ),
            (
                "a manifest file binding has a length",
                "supply the native identity, length and SHA-256",
                m(|p, _| {
                    p.outputs.first_mut()?.bytes = None;
                    Some(())
                }),
            ),
            (
                "bindings are ordered by unique (role,key)",
                "order each binding list by unique (role,key)",
                m(|p, _| {
                    p.run.bindings.reverse();
                    Some(())
                }),
            ),
            (
                "an input and an output with one (role,key) agree",
                "conflicting input/output binding",
                m(|p, inputs| {
                    let primary = p.outputs.iter().find(|b| b.role == "primary")?;
                    let conflicting = evidence::Binding::new(
                        inputs,
                        primary.role.clone(),
                        primary.key.clone(),
                        Some(1),
                        primary.sha256.clone(),
                    );
                    p.inputs.push(conflicting);
                    p.inputs
                        .sort_by(|a, b| (&a.role, &a.key).cmp(&(&b.role, &b.key)));
                    Some(())
                }),
            ),
            // Selection and controls.
            (
                "the run is regen.run/1 at complete",
                "run tag or evidence level mismatch",
                m(|p, _| {
                    p.run.selection.evidence = "summary".into();
                    Some(())
                }),
            ),
            (
                "run and manifest name one operation",
                "run and manifest operation differ",
                m(|p, _| {
                    p.run.operation = "regen.normalize".into();
                    Some(())
                }),
            ),
            (
                "the origin is explicit, environment or project",
                "selection origin outside its values",
                m(|p, _| {
                    p.run.selection.origin = "default".into();
                    Some(())
                }),
            ),
            (
                "the capacity is bounded or large",
                "this record cites huge; read it with a ReGen release that knows it",
                m(|p, _| {
                    p.run.selection.capacity = "huge".into();
                    Some(())
                }),
            ),
            (
                "a conversion resolves all five slots",
                "supply the resolved, nonempty operation slots",
                m(|p, _| {
                    p.run.selection.parameters.request_id = None;
                    Some(())
                }),
            ),
            (
                "a slot is not empty",
                "supply the resolved, nonempty operation slots",
                m(|p, _| {
                    p.run.selection.parameters.conversion = Some(String::new());
                    Some(())
                }),
            ),
            (
                "the destination is a portable logical name",
                "destination must be a portable logical name",
                m(|p, _| {
                    p.run.selection.parameters.destination = Some("../result.toml".into());
                    Some(())
                }),
            ),
            (
                "option names belong to the operation",
                "unknown option name for this operation",
                m(|p, _| {
                    options(p).push(["template".into(), "[\"source\",\"input\"]".into()]);
                    Some(())
                }),
            ),
            (
                "options are ordered by unique name",
                "omit empty options and order the rest by unique name",
                m(|p, _| {
                    options(p).push(["loss".into(), "[\"source\",\"input\"]".into()]);
                    Some(())
                }),
            ),
            (
                "an option value is canonical JSON text",
                "noncanonical option value",
                m(|p, _| {
                    options(p).first_mut()?[1] = "[\"source\", \"input\"]".into();
                    Some(())
                }),
            ),
            // Checks.
            (
                "one ordered check for each selection",
                "supply one ordered check for every selection",
                m(|p, _| {
                    p.run.selection.checks.reverse();
                    Some(())
                }),
            ),
            (
                "a check is its selection",
                "check differs from its selection",
                m(|p, _| {
                    check(p)?.id = "validator-9".into();
                    Some(())
                }),
            ),
            (
                "a checker is bound",
                "unbound checker",
                m(|p, _| {
                    check(p)?.checker[1] = "validator-9".into();
                    Some(())
                }),
            ),
            (
                "an outcome is passed, failed, refused or not_run",
                "check outcome outside its values",
                m(|p, _| {
                    check(p)?.outcome = "ok".into();
                    Some(())
                }),
            ),
            (
                "an observation pointer is an RFC 6901 pointer",
                "check pointer is not an RFC 6901 JSON pointer",
                m(|p, _| {
                    observation(p)?.pointer = "nodes/0".into();
                    Some(())
                }),
            ),
            (
                "an observation is a native observation of the check's stage",
                "check observation is not a native observation in its stage",
                m(|p, _| {
                    observation(p)?.path = "format-inventory.json".into();
                    Some(())
                }),
            ),
            (
                "an executed check names its observation",
                "an executed check requires a native observation",
                m(|p, _| {
                    check(p)?.observation = None;
                    Some(())
                }),
            ),
            (
                "a pointer resolves in its observation",
                "bad pointer into native observation",
                m(|p, _| {
                    observation(p)?.pointer = "/nodes/7/format_validity".into();
                    Some(())
                }),
            ),
            (
                "a validator check points at a node that lists it, which passed",
                "native result",
                m(|p, _| {
                    check(p)?.outcome = "failed".into();
                    Some(())
                }),
            ),
            (
                "each format validator of the receipt is selected",
                "native selection missing a format validator",
                m(|p, _| {
                    p.run.selection.checks.pop();
                    p.run.checks.pop();
                    Some(())
                }),
            ),
            (
                "a validator check's checker is that validator",
                "native checker key",
                m(|p, _| {
                    check(p)?.checker[1] = "validator-1".into();
                    Some(())
                }),
            ),
            (
                "a followed observation has no repeated name",
                "repeated object name",
                m(|p, _| {
                    let b = body(p, "native-observation.json")?;
                    b.splice(1..1, br#""disposition":"x","#.iter().copied());
                    Some(())
                }),
            ),
            (
                "no document uses a reserved serde key",
                "reserved serde key",
                m(|p, _| {
                    let b = body(p, "native-observation.json")?;
                    b.splice(
                        1..1,
                        br#""$serde_json::private::Number":"1","#.iter().copied(),
                    );
                    Some(())
                }),
            ),
            (
                "a conversion retains its native format observation",
                "missing native format observation",
                m(|p, _| {
                    p.bodies
                        .retain(|(path, ..)| *path != "native-observation.json");
                    p.run.checks.clear();
                    p.run.selection.checks.clear();
                    Some(())
                }),
            ),
            // Layout.
            (
                "a conversion retains all five format roles",
                "completed conversion needs one inventory, both unit tables, dispositions and provenance",
                m(|p, _| {
                    p.bodies
                        .retain(|(path, ..)| *path != "format-provenance.json");
                    Some(())
                }),
            ),
            (
                "a conversion retains no other role",
                "extra role in a format conversion",
                m(|p, _| {
                    p.bodies
                        .insert(4, ("format-result.toml", "primary", b"a = 1\n".to_vec()));
                    Some(())
                }),
            ),
            (
                "a format role has its fixed path",
                "use the required native path for the member role",
                m(|p, _| {
                    p.bodies.get_mut(1)?.0 = "format-inventory2.json";
                    Some(())
                }),
            ),
            (
                "one native observation is native-observation.json",
                "use native-observation.json for a single observation",
                m(|p, _| {
                    let at = p.bodies.len() - 1;
                    p.bodies.get_mut(at)?.0 = "native-observations/0.json";
                    Some(())
                }),
            ),
            (
                "a member path is portable",
                "supply a portable regular-file member path",
                m(|p, _| {
                    p.bodies.get_mut(0)?.0 = "format dispositions.json";
                    Some(())
                }),
            ),
            (
                "members are in (stage,path) order",
                "supply members in unique (stage,path) order",
                m(|p, _| {
                    p.bodies.swap(0, 1);
                    Some(())
                }),
            ),
            // Payloads.
            (
                "an inventory entry's member has its bytes (the inventory member changed; rule 4 refuses it before the retained-member check)",
                "neither a manifest output nor a retained member",
                m(|p, _| {
                    body(p, "format-inventory.json")?.push(b' ');
                    Some(())
                }),
            ),
            (
                "an inventory entry's member has its bytes (a compact row changed; rule 4 refuses it before the compact checks)",
                "neither a manifest output nor a retained member",
                m(|p, _| {
                    let b = body(p, "format-dispositions.json")?;
                    let text = String::from_utf8(b.clone()).ok()?;
                    *b = text.replacen("[\"0/3/", "[\"0/3/9", 1).into_bytes();
                    Some(())
                }),
            ),
        ]
    }
    #[cfg(feature = "toml")]
    #[test]
    fn the_writer_refuses_each_rule_of_a_conversion_record() -> Fallible<()> {
        let mode = "json-to-toml-checked";
        let (source, target) = (Profile::Json, Profile::Toml);
        let run = evaluated(
            br#"{"pump":{"rate":42,"name":"p","on":true}}"#,
            source,
            target,
            mode,
        )?;
        let directory = Directory::new()?;
        let mut table = Vec::new();
        record_if_requested(
            Recording::parse("complete")?,
            |level, inputs| -> Fallible<()> {
                let Recording::Complete(writer) = level else {
                    return Err("not complete".into());
                };
                let dest = directory.0.join("baseline.zip");
                run.parts(inputs, source, target, mode)?
                    .write(writer, inputs, &dest)?;
                Archive::open(std::fs::File::open(&dest)?)?;
                for (at, (rule, expected, mutate)) in writer_rules().into_iter().enumerate() {
                    let mut parts = run.parts(inputs, source, target, mode)?;
                    mutate(&mut parts, inputs);
                    let dest = directory.0.join(format!("{at}.zip"));
                    let refused = parts
                        .write(writer, inputs, &dest)
                        .err()
                        .ok_or_else(|| format!("{rule}: written"))?;
                    assert!(
                        refused.message.contains(expected),
                        "{rule}: {}",
                        refused.message
                    );
                    assert!(!dest.exists(), "{rule}");
                    table.push(format!(
                        "{rule}\t{}\t{}",
                        refused.code,
                        refused.message.replace('\t', " ")
                    ));
                }
                Ok(())
            },
        )
        .ok_or("no level")??;
        assert_eq!(
            std::fs::read_dir(&directory.0)?.count(),
            1,
            "only the baseline"
        );
        if let Some(path) = std::env::var_os("REGEN_WRITER_RULES_TABLE") {
            std::fs::write(path, table.join("\n") + "\n")?;
        }
        Ok(())
    }

    /// One conversion of the fixtures: name, input, formats, and whether it reads the Sphinx-Needs
    /// configuration `ubproject.toml` beside it.
    struct Fixture {
        name: String,
        input: Vec<u8>,
        from: &'static str,
        to: &'static str,
        needs: bool,
    }
    fn inputs() -> String {
        format!(
            "{}/../../examples/transformations/inputs",
            env!("CARGO_MANIFEST_DIR")
        )
    }
    /// The comparison fixtures of the 2.0.1 patch (`ci/compare-conversions.py`), the 64-item Markdown list, and,
    /// where `corpus`, every tracked example input with each conversion of its format.
    fn fixtures(corpus: bool) -> Fallible<Vec<Fixture>> {
        let read = |name: &str| std::fs::read(format!("{}/{name}", inputs()));
        let fixture = |name: &str, input: Vec<u8>, from, to| Fixture {
            name: name.into(),
            input,
            from,
            to,
            needs: false,
        };
        let mut padded = b"{}".to_vec();
        padded.resize(131_073, b' ');
        let fields: Vec<String> = (0..1000)
            .map(|i| format!("\"field_{i:04}\": \"{}\"", "observed sample ".repeat(8)))
            .collect();
        let mut all = vec![
            fixture("normalize.json", read("normalize.json")?, "json", "json"),
            fixture("toml-compatible.json", read("toml-compatible.json")?, "json", "toml"),
            fixture("aliases.yaml", read("aliases.yaml")?, "yaml", "json"),
            fixture("test-records.csv", read("test-records.csv")?, "csv", "jsonl"),
            fixture("records.jsonl", read("records.jsonl")?, "jsonl", "json"),
            fixture("datetime.toml", read("datetime.toml")?, "toml", "toml"),
            fixture("article.md", read("article.md")?, "commonmark", "html"),
            fixture(
                "markdown-64-items",
                (0..64)
                    .map(|i| format!("- **p{i:03}** and `x`\n"))
                    .collect::<String>()
                    .into_bytes(),
                "commonmark",
                "html",
            ),
            fixture("note.xml", read("note.xml")?, "xml", "json"),
            fixture(
                "comment-before-root",
                b"<!-- before -->\n<root a=\"1\">x<!-- inside --></root>\n".to_vec(),
                "xml",
                "xml",
            ),
            fixture("lock.reqif", read("requirements/lock.reqif")?, "reqif", "reqif"),
            fixture("lock.sysml", read("requirements/lock.sysml")?, "sysml", "sysml"),
            Fixture {
                needs: true,
                ..fixture("lock.rst", read("requirements/lock.rst")?, "rst-needs", "rst-needs")
            },
            fixture(
                "lock.needs.json",
                read("requirements/lock.needs.json")?,
                "needs-json",
                "needs-json",
            ),
            fixture(
                "elements.json",
                read("requirements/sysml-json/elements.json")?,
                "sysml-json",
                "json",
            ),
            fixture(
                "yaml-header",
                b"---\ntitle: Test\n---\n# A\n\n[ref]: /x\n\n[a][ref]\n\n```js\nfalse\n```\n".to_vec(),
                "yaml-frontmatter",
                "yaml-frontmatter",
            ),
            fixture(
                "toml-header",
                b"+++\r\nname = \"A\"\r\n+++\r\n# Body\r\n".to_vec(),
                "toml-frontmatter",
                "toml-frontmatter",
            ),
            fixture(
                "entities",
                br#"<html xmlns="http://www.w3.org/1999/xhtml" title="&nbsp;">&Alpha;<![CDATA[&euro;]]><!--&euro;--><?p &euro;?>&amp;euro;</html>"#.to_vec(),
                "xhtml",
                "xhtml",
            ),
            fixture("padded-json", padded, "json", "json"),
            fixture(
                "dense-json",
                format!("{{{}}}", fields.join(", ")).into_bytes(),
                "json",
                "json",
            ),
        ];
        if corpus {
            let mut names: Vec<String> = std::fs::read_dir(inputs())?
                .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
                .collect::<io::Result<_>>()?;
            names.sort();
            for file in names {
                let pairs: &[(&'static str, &'static str)] = match file.rsplit('.').next() {
                    Some("json") => &[("json", "json"), ("json", "toml")],
                    Some("yaml") => &[("yaml", "yaml"), ("yaml", "json")],
                    Some("toml") => &[("toml", "toml"), ("toml", "json")],
                    Some("jsonl") => &[("jsonl", "jsonl")],
                    _ => &[],
                };
                for (from, to) in pairs {
                    all.push(fixture(
                        &format!("{from}->{to} {file}"),
                        read(&file)?,
                        from,
                        to,
                    ));
                }
            }
        }
        Ok(all)
    }
    impl Fixture {
        /// The fixture's profiles, where this build has both.
        fn profiles(&self) -> Option<(Profile, Profile)> {
            Some((profile(self.from).ok()?, profile(self.to).ok()?))
        }
        /// Write the input (and the configuration it reads) into `directory`, and run it at `level`.
        fn run(&self, directory: &Directory, level: &str, out: &str) -> Fallible<(Value, u8)> {
            std::fs::write(directory.0.join("input"), &self.input)?;
            let mut options = vec![
                "convert",
                "--from",
                self.from,
                "--to",
                self.to,
                "--input",
                "input",
                "--output",
                out,
                "--evidence",
                level,
            ];
            if self.needs {
                std::fs::write(
                    directory.0.join("ubproject.toml"),
                    std::fs::read(format!("{}/requirements/ubproject.toml", inputs()))?,
                )?;
                options.extend(["--needs-config", "ubproject.toml"]);
            }
            directory.run(&options)
        }
    }

    /// At `none` no record collector is created, no record row is written and no unit reference is built or
    /// hashed, for every fixture of every format family this build has (an XML comment before the root
    /// included, whose exclusion a record would state); the result is the only file. At `summary` no record
    /// collector is created and no record row is written either: the outcomes are counted where they are
    /// decided. A complete run writes rows, but compact references use the occurrence directly.
    /// Only a diagnostic or an unindexed profile may need a full unit identity.
    #[test]
    fn none_starts_no_collector_and_builds_no_unit_reference() -> Fallible<()> {
        let mut counted = Vec::new();
        for fixture in fixtures(false)? {
            if fixture.profiles().is_none() {
                continue;
            }
            let directory = Directory::new()?;
            for level in ["none", "summary", "complete"] {
                AUDIT.set((0, 0));
                let before = regen_core::unit_identity::unit_references();
                let (report, code) = fixture.run(&directory, level, level)?;
                assert_eq!(code, 0, "{} {level}: {report}", fixture.name);
                let (collectors, rows) = AUDIT.get();
                let references = regen_core::unit_identity::unit_references() - before;
                let tree = directory.tree(level)?;
                if level == "none" {
                    assert_eq!(
                        (collectors, rows, references),
                        (0, 0, 0),
                        "{}",
                        fixture.name
                    );
                    assert_eq!(tree.len(), 1, "{}", fixture.name);
                } else if level == "summary" {
                    assert_eq!((collectors, rows), (0, 0), "{} {level}", fixture.name);
                    assert_eq!(tree.len(), 2, "{} {level}", fixture.name);
                } else {
                    assert!(
                        collectors > 1 && rows > 0,
                        "{} {level}: {collectors} {rows} {references}",
                        fixture.name
                    );
                    assert_eq!(tree.len(), 2, "{} {level}", fixture.name);
                }
                if level == "complete" && fixture.from == "json" && fixture.to == "json" {
                    assert_eq!(references, 0, "compact JSON does not hash unit identities");
                }
                counted.push(format!(
                    "{} {level} {collectors} {rows} {references}",
                    fixture.name
                ));
            }
        }
        assert!(counted.len() >= 15, "{counted:?}");
        println!("{}", counted.join("\n"));
        Ok(())
    }

    /// One plain conversion of a format group: `convert` from the fixture's source to its target and `normalize`
    /// of its source at `--evidence none` begin no evidence collector (no inventory of units, no record or unit
    /// table stream, no typed-value model or address index), build no unit reference and write no record row;
    /// the result is the only file. The same conversion at `complete` begins collectors, so the counter counts.
    fn plain_begins_no_collector(fixtures: &[Fixture], group: &str) -> Fallible<usize> {
        let mut checked = 0;
        for fixture in fixtures {
            if fixture.profiles().is_none() {
                continue;
            }
            let directory = Directory::new()?;
            let normalize = |out: &str| -> Fallible<(Value, u8)> {
                let mut options = vec![
                    "normalize",
                    "--format",
                    fixture.from,
                    "--input",
                    "input",
                    "--output",
                    out,
                    "--evidence",
                    "none",
                ];
                if fixture.needs {
                    options.extend(["--needs-config", "ubproject.toml"]);
                }
                directory.run(&options)
            };
            for command in ["convert", "normalize"] {
                AUDIT.set((0, 0));
                PLANS.set(0);
                PACKAGE_OBSERVATIONS.set(0);
                let (collectors, references) = (
                    regen_formats::source::evidence_collectors(),
                    regen_core::unit_identity::unit_references(),
                );
                let out = format!("{command}-none");
                let (report, code) = if command == "convert" {
                    fixture.run(&directory, "none", &out)?
                } else {
                    normalize(&out)?
                };
                assert_eq!(code, 0, "{group} {} {command}: {report}", fixture.name);
                assert_eq!(
                    (PLANS.get(), PACKAGE_OBSERVATIONS.get()),
                    (0, 0),
                    "{group} {command}"
                );
                let begun = regen_formats::source::evidence_collectors() - collectors;
                assert_eq!(
                    (
                        begun,
                        regen_core::unit_identity::unit_references() - references,
                        AUDIT.get(),
                    ),
                    (0, 0, (0, 0)),
                    "{group} {} {command}",
                    fixture.name
                );
                assert_eq!(directory.tree(&out)?.len(), 1, "{} {command}", fixture.name);
                checked += 1;
            }
            let collectors = regen_formats::source::evidence_collectors();
            let (report, code) = fixture.run(&directory, "complete", "complete")?;
            assert_eq!(code, 0, "{group} {} complete: {report}", fixture.name);
            assert!(PLANS.get() > 0 && PACKAGE_OBSERVATIONS.get() > 0);
            assert!(
                regen_formats::source::evidence_collectors() > collectors,
                "{group} {}",
                fixture.name
            );
        }
        Ok(checked)
    }
    fn group(names: &[&str]) -> Fallible<Vec<Fixture>> {
        Ok(fixtures(false)?
            .into_iter()
            .filter(|fixture| names.contains(&fixture.from))
            .collect())
    }
    #[test]
    fn a_plain_conversion_of_a_data_format_begins_no_evidence_collector() -> Fallible<()> {
        let fixtures = group(&["json", "yaml", "toml", "jsonl", "csv"])?;
        assert!(plain_begins_no_collector(&fixtures, "data")? >= 2 * 6);
        Ok(())
    }
    #[test]
    fn a_plain_conversion_of_a_markup_format_begins_no_evidence_collector() -> Fallible<()> {
        let fixtures = group(&[
            "commonmark",
            "xml",
            "xhtml",
            "yaml-frontmatter",
            "toml-frontmatter",
        ])?;
        let pairs = 2 // YAML and TOML front matter
            + 2 * usize::from(cfg!(feature = "html-convert"))
            + 2 * usize::from(cfg!(feature = "xml"))
            + usize::from(cfg!(feature = "xhtml"));
        assert_eq!(plain_begins_no_collector(&fixtures, "markup")?, 2 * pairs);
        Ok(())
    }
    #[cfg(any(feature = "reqif", feature = "rst", feature = "sysml"))]
    #[test]
    fn a_plain_conversion_of_a_requirements_format_begins_no_evidence_collector() -> Fallible<()> {
        let fixtures = group(&["reqif", "sysml", "rst-needs", "needs-json", "sysml-json"])?;
        assert!(plain_begins_no_collector(&fixtures, "requirements")? >= 2);
        Ok(())
    }
    /// A dump has no typed-value model: its conversions record whole documents. At `none` it still begins none.
    #[cfg(feature = "sql")]
    #[test]
    fn a_plain_conversion_of_a_dump_begins_no_evidence_collector() -> Fallible<()> {
        let dump = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../extensions/regen-db/tests/dumps/pg-inserts.sql"
        ))?;
        let fixtures = [Fixture {
            name: "pg-inserts.sql".into(),
            input: dump,
            from: "sql-pg",
            to: "sql-sqlite",
            needs: false,
        }];
        assert_eq!(plain_begins_no_collector(&fixtures, "dumps")?, 2);
        Ok(())
    }

    /// Direct file conversions neither create nor consume a provider handoff.
    #[cfg(feature = "reqif")]
    #[test]
    fn a_plain_conversion_needs_no_checked_view_from_an_evaluator() -> Fallible<()> {
        let fixture = fixtures(false)?
            .into_iter()
            .find(|fixture| fixture.name == "lock.reqif")
            .ok_or("the lock.reqif fixture")?;
        let directory = Directory::new()?;
        for run in ["first", "second"] {
            let taken = regen_formats::requirements::handed_views();
            let (report, code) = fixture.run(&directory, "none", run)?;
            assert_eq!(code, 0, "{run}: {report}");
            assert_eq!(
                (
                    regen_formats::requirements::handed_views() - taken,
                    regen_formats::requirements::kept_views()
                ),
                (0, 0),
                "{run}"
            );
        }
        Ok(())
    }

    /// For every fixture, the summary states one output, the installed result with its own SHA-256, and its
    /// counters count source units: each counter equals the units the expanded dispositions of the complete
    /// record of the same input stand for with that outcome, and their sum is the source units the expanded
    /// source unit table stands for. The complete record lists the same one output.
    #[test]
    fn the_summary_counts_the_units_of_the_complete_record_and_names_the_result() -> Fallible<()> {
        use regen_core::contracts::Universe;
        let mut checked = 0;
        for fixture in fixtures(false)? {
            if fixture.profiles().is_none() {
                continue;
            }
            let directory = Directory::new()?;
            let (report, code) = fixture.run(&directory, "summary", "summary")?;
            assert_eq!(code, 0, "{}: {report}", fixture.name);
            let (report, code) = fixture.run(&directory, "complete", "complete")?;
            assert_eq!(code, 0, "{}: {report}", fixture.name);
            let result = directory
                .tree("complete")?
                .into_iter()
                .find(|(name, _)| name != "regen-evidence.zip")
                .ok_or("result")?;
            let summary: Value = serde_json::from_slice(
                directory
                    .tree("summary")?
                    .get("regen-summary.json")
                    .ok_or("summary")?,
            )?;
            assert_eq!(
                summary.pointer("/outputs/count"),
                Some(&json!(1)),
                "{}",
                fixture.name
            );
            assert_eq!(
                summary.pointer("/outputs/sha256"),
                Some(&json!(sha256(&result.1))),
                "{}",
                fixture.name
            );
            let mut archive = Archive::open(std::fs::File::open(
                directory.0.join("complete/regen-evidence.zip"),
            )?)?;
            let mut manifest = Vec::new();
            archive.read("manifest.json", &mut manifest)?;
            let manifest: Value = serde_json::from_slice(&manifest)?;
            let outputs = manifest
                .get("outputs")
                .and_then(Value::as_array)
                .ok_or("outputs")?;
            assert!(
                matches!(outputs.as_slice(), [only] if only.get("sha256") == Some(&json!(sha256(&result.1)))
                    && only.get("role") == Some(&json!("primary"))),
                "{}: {outputs:?}",
                fixture.name
            );
            let expanded = |archive: &mut Archive, path: &str| -> Fallible<Vec<Value>> {
                let mut bytes = Vec::new();
                archive.expand(path, &mut bytes)?;
                Ok(serde_json::from_slice(&bytes)?)
            };
            let units = |unit: &Value| -> Fallible<u64> {
                let universe: Universe =
                    serde_json::from_value(unit.get("universe").cloned().ok_or("universe")?)?;
                let path: Vec<String> =
                    serde_json::from_value(unit.get("path").cloned().unwrap_or(json!([])))?;
                let path: Vec<&str> = path.iter().map(String::as_str).collect();
                Ok(regen_formats::records::represented(universe, &path))
            };
            let names = [
                "source_bytes",
                "lexical_trivia",
                "syntax",
                "typed_values",
                "domain_obligations",
                "program_branches",
            ];
            let mut expected: BTreeMap<(String, String), u64> = BTreeMap::new();
            for row in expanded(&mut archive, "format-dispositions.json")? {
                let unit = row.get("unit").ok_or("unit")?;
                let universe = unit
                    .get("universe")
                    .and_then(Value::as_str)
                    .ok_or("universe")?;
                let outcome = row
                    .get("disposition")
                    .and_then(Value::as_str)
                    .ok_or("disposition")?;
                *expected
                    .entry((universe.into(), outcome.into()))
                    .or_default() += units(unit)?;
            }
            let mut sum = 0;
            for name in names {
                match summary.pointer(&format!("/counts/{name}")) {
                    Some(Value::String(marker)) => {
                        assert_eq!(marker, "not_measured");
                        assert!(!expected.keys().any(|(u, _)| u == name), "{}", fixture.name);
                    }
                    Some(counts) => {
                        for outcome in [
                            "mapped",
                            "consumed",
                            "passthrough",
                            "excluded",
                            "failed",
                            "unknown",
                        ] {
                            let stated =
                                counts.get(outcome).and_then(Value::as_u64).ok_or(outcome)?;
                            let found = expected
                                .get(&(name.to_owned(), outcome.to_owned()))
                                .copied()
                                .unwrap_or(0);
                            assert_eq!(stated, found, "{} {name} {outcome}", fixture.name);
                            sum += stated;
                        }
                    }
                    None => return Err(format!("{}: no counts for {name}", fixture.name).into()),
                }
            }
            let mut source_units = 0;
            for unit in expanded(&mut archive, "format-source-units.json")? {
                source_units += units(&unit)?;
            }
            assert_eq!(sum, source_units, "{}", fixture.name);
            checked += 1;
        }
        assert!(checked >= 4, "{checked} checked");
        Ok(())
    }

    /// For the comparison fixtures and the example corpus at `complete`: the record's rows, expanded, against the
    /// records the same build writes beside the result per unit (or compact, where the input is above the
    /// per-unit size) for the same input, from the same evaluation path: the two unit populations, the
    /// dispositions and the provenance, apart from the two digests that name the run's own invocation and the
    /// unit of unknown origin a complete record names. This compares the codec and the collector with the
    /// evaluation, not two releases; a comparison with the published 2.0.0 is outside the tree.
    #[test]
    fn complete_rows_expand_to_the_per_unit_records_of_the_same_evaluation() -> Fallible<()> {
        let limits = Limits::bounded();
        let (mut compared, mut unnamed, mut refused) = (Vec::new(), Vec::new(), Vec::new());
        for fixture in fixtures(true)? {
            let Some((source, target)) = fixture.profiles() else {
                continue;
            };
            let name = fixture.name.as_str();
            let input = &fixture.input;
            let mode = conversion_mode(source, target)?;
            let directory = Directory::new()?;
            let needs = if fixture.needs {
                Some(std::fs::read(format!(
                    "{}/requirements/ubproject.toml",
                    inputs()
                ))?)
            } else {
                None
            };
            // The per-unit path: the records beside the result, in the form chosen by size.
            let compact = regen_formats::records::compact_by_default(source, target, input.len());
            let renderer = Renderer::new(&limits)?;
            let selection = Selection {
                source,
                target,
                mode,
                destination: destination(target),
                bound: regen_formats::Context {
                    needs_configuration: needs.as_deref(),
                    ..regen_formats::Context::default()
                },
                records: true,
                compact,
                inventory: true,
                evidence: false,
                tally: None,
                path: RunPath::Evidence,
            };
            let old = evaluate(
                &renderer,
                &Args::parse(vec!["convert".into()])?,
                input,
                selection,
                &limits,
                None,
            );
            let (report, code) = fixture.run(&directory, "complete", "out")?;
            let Ok((old, _)) = old else {
                assert_ne!(code, 0, "{name}: {report}");
                assert!(!directory.0.join("out").exists(), "{name}");
                refused.push(name.to_owned());
                continue;
            };
            assert_eq!(code, 0, "{name}: {report}");
            let mut archive = Archive::open(std::fs::File::open(
                directory.0.join("out/regen-evidence.zip"),
            )?)?;
            let member = |archive: &mut Archive, path: &str, expand: bool| -> Fallible<Vec<u8>> {
                let mut bytes = Vec::new();
                if expand {
                    archive.expand(path, &mut bytes)?;
                } else {
                    archive.read(path, &mut bytes)?;
                }
                Ok(bytes)
            };
            let sidecar = |id: &str| -> Fallible<Vec<u8>> {
                Ok(old
                    .generation
                    .get(id)
                    .ok_or("sidecar")?
                    .read_bytes(u64::MAX, &NeverCancel)?
                    .into_owned())
            };
            if compact {
                for (path, _, id) in RECORD_MEMBERS {
                    assert!(
                        member(&mut archive, path, false)? == sidecar(id)?,
                        "{name}: {path}"
                    );
                }
                compared.push(name.to_owned());
                continue;
            }
            assert!(
                member(&mut archive, "format-dispositions.json", true)? == sidecar("dispositions")?,
                "{name}: dispositions"
            );
            let expanded =
                String::from_utf8(member(&mut archive, "format-provenance.json", true)?)?;
            let mut per_unit = String::from_utf8(sidecar("provenance")?)?;
            for digest in ["invocation_sha256", "descriptor_sha256"] {
                let at = |text: &str| -> Fallible<String> {
                    let start =
                        text.find(&format!("\"{digest}\":\"")).ok_or(digest)? + digest.len() + 4;
                    Ok(text.get(start..start + 64).ok_or(digest)?.to_owned())
                };
                per_unit = per_unit.replace(&at(&per_unit)?, &at(&expanded)?);
            }
            let (new, old): (Value, Value) = (
                serde_json::from_str(&expanded)?,
                serde_json::from_str(&per_unit)?,
            );
            let (new_edges, old_edges) = (
                new.get("edges").and_then(Value::as_array).ok_or("edges")?,
                old.get("edges").and_then(Value::as_array).ok_or("edges")?,
            );
            assert_eq!(new_edges.len(), old_edges.len(), "{name}: edges");
            // The source units: the expanded table is the units of the per-unit dispositions, in order.
            let rows: Vec<Value> = serde_json::from_slice(&sidecar("dispositions")?)?;
            let source_units: Vec<Value> =
                serde_json::from_slice(&member(&mut archive, "format-source-units.json", true)?)?;
            let units: Vec<&Value> = rows.iter().filter_map(|row| row.get("unit")).collect();
            assert_eq!(
                source_units.iter().collect::<Vec<_>>(),
                units,
                "{name}: source units"
            );
            // The edges: the same as the per-unit form's, where an edge of unknown origin names no unit in the
            // per-unit form and the unit in a complete record.
            let output_units: Vec<Value> =
                serde_json::from_slice(&member(&mut archive, "format-output-units.json", true)?)?;
            let mut named_units = Vec::new();
            let mut named = 0;
            for (new_edge, old_edge) in new_edges.iter().zip(old_edges) {
                let at = |edge: &Value, pointer: &str| edge.pointer(pointer).cloned();
                if at(old_edge, "/output/kind") == Some(json!("unknown")) {
                    assert!(
                        at(new_edge, "/output/kind") == Some(json!("known"))
                            && at(new_edge, "/output/unit").is_some_and(|unit| unit.is_object())
                            && at(new_edge, "/sources/0/kind") == Some(json!("unknown"))
                            && at(new_edge, "/sources/0/reason") == at(old_edge, "/output/reason"),
                        "{name}: {new_edge} for {old_edge}"
                    );
                    named += 1;
                } else {
                    assert_eq!(new_edge, old_edge, "{name}");
                }
                named_units.extend(at(new_edge, "/output/unit").filter(Value::is_object));
            }
            // The whole output-unit population: the expanded table, object for object, against the units the
            // result's own reading enumerates (grouped as the record groups them), independently of the edges.
            let result = sidecar("result")?;
            let grouped = regen_formats::has_document_view(source)
                || regen_formats::has_document_view(target)
                || input.len() > regen_formats::records::PER_UNIT_SOURCE_BYTES;
            let context = regen_formats::Context {
                needs_configuration: needs.as_deref(),
                #[cfg(feature = "html-convert")]
                html: Some(&regen_render::html::conversion::READER),
                ..regen_formats::Context::default()
            };
            let mut enumerated = Vec::new();
            let visit = |unit: &regen_core::contracts::UnitRef<'_>| {
                enumerated.push(
                    serde_json::to_value(unit)
                        .map_err(|e| Error::invalid("unit", e.to_string()))?,
                );
                Ok(())
            };
            if grouped {
                regen_formats::source_units_grouped(
                    target,
                    &result,
                    &context,
                    "result",
                    &limits,
                    &NeverCancel,
                    visit,
                )?;
            } else {
                regen_formats::source_units_in(
                    target,
                    &result,
                    &context,
                    "result",
                    &limits,
                    &NeverCancel,
                    visit,
                )?;
            }
            assert!(
                output_units == enumerated,
                "{name}: output units: {} in the table, {} enumerated from the result",
                output_units.len(),
                enumerated.len()
            );
            // Every unit an edge names is a unit of that population.
            assert!(
                named_units.iter().all(|unit| output_units.contains(unit)),
                "{name}: an edge names a unit outside the output's population"
            );
            let strip = |mut document: Value| {
                set(&mut document, "edges", Value::Null);
                document
            };
            assert_eq!(strip(new), strip(old), "{name}: provenance");
            if named > 0 {
                unnamed.push((name.to_owned(), named));
            }
            compared.push(name.to_owned());
        }
        assert!(compared.len() >= 19, "{compared:?}");
        println!(
            "compared {}: {compared:?}; refused in both: {refused:?}; units 2.0 left without an edge of their own: {unnamed:?}",
            compared.len()
        );
        Ok(())
    }
}
