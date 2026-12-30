// SPDX-License-Identifier: Apache-2.0
//! `regen capabilities`: one record of what this build offers
//! (`regen.capabilities/2`), printed by the command and returned by the
//! `regen_capabilities` tool of `regen mcp` as the same bytes. It answers what
//! an agent otherwise learns by provoking a refusal: whether a format is
//! compiled in, which conversions are checked and what their inverse is, how
//! large an artifact may be, which operation has a command, a tool or both, and
//! which build produced a record. The help text, the server's instructions and
//! its tool list take their names from the tables here.
#![cfg_attr(not(feature = "mcp"), allow(dead_code))]
use super::*;
use serde_json::{Value, json};

pub(super) const FORMAT: &str = "regen.capabilities/2";
/// The protocol revisions `regen mcp` answers, newest first. The first is served statelessly; the others after `initialize`.
pub(super) const PROTOCOLS: [&str; 3] = ["2026-07-28", "2025-11-25", "2025-06-18"];
/// The most bytes one supplied artifact may hold, decoded.
pub(super) const MAX_ARTIFACT: usize = 4 << 20;
/// The most artifacts one call may supply.
pub(super) const MAX_ARTIFACTS: usize = 256;
/// The most bytes one request line and one result record may hold.
pub(super) const MAX_MESSAGE: usize = 8 << 20;
/// The result bound of a call that states none.
pub(super) const DEFAULT_RESULT: usize = 32 << 10;
/// The most bytes a produced output may hold to be returned inline.
pub(super) const MAX_INLINE: usize = 64 << 10;
/// Calls that may wait while one runs.
pub(super) const WAITING: usize = 4;
/// The evidence levels of the operations that take one, the default first: what a run keeps beside its product.
/// `tests/capabilities.rs` holds the names to what the commands accept.
fn levels() -> &'static [&'static str] {
    const LEVELS: [&str; 3] = ["none", "summary", "complete"];
    // `complete` writes a ZIP, which a build without `evidence-zip` refuses.
    &LEVELS[..if cfg!(feature = "evidence-zip") { 3 } else { 2 }]
}

/// The feature that compiles in each format the commands always name; `format_cli::FEATURE_FORMATS` has it for
/// the formats a feature adds. The names themselves are `format_cli::FORMATS`, the one list the parsing, the
/// help and this record read.
const CORE_FEATURES: [(&str, &str); 6] = [
    ("yaml", "yaml"),
    ("toml", "toml"),
    ("jsonl", "jsonl"),
    ("commonmark", "markdown"),
    ("yaml-frontmatter", "frontmatter"),
    ("toml-frontmatter", "frontmatter"),
];
/// The features of `regen-cli`, in the order the record lists those compiled in.
const FEATURES: &[(&str, bool)] = &[
    ("imports", cfg!(feature = "imports")),
    ("site", cfg!(feature = "site")),
    ("scss", cfg!(feature = "scss")),
    ("watch", cfg!(feature = "watch")),
    ("watch-http", cfg!(feature = "watch-http")),
    ("documentation", cfg!(feature = "documentation")),
    ("yaml", cfg!(feature = "yaml")),
    ("toml", cfg!(feature = "toml")),
    ("jsonl", cfg!(feature = "jsonl")),
    ("csv", cfg!(feature = "csv")),
    ("tsv", cfg!(feature = "csv")),
    ("markdown", cfg!(feature = "markdown")),
    ("html-convert", cfg!(feature = "html-convert")),
    ("frontmatter", cfg!(feature = "frontmatter")),
    ("reqif", cfg!(feature = "reqif")),
    ("rst", cfg!(feature = "rst")),
    ("sysml", cfg!(feature = "sysml")),
    ("sysml-json", cfg!(feature = "sysml-json")),
    ("graph", cfg!(feature = "graph")),
    ("diagram", cfg!(feature = "diagram")),
    ("diagram-png", cfg!(feature = "diagram-png")),
    ("executable", cfg!(feature = "executable")),
    ("foundation", cfg!(feature = "foundation")),
    ("workload", cfg!(feature = "workload")),
    ("mcp", cfg!(feature = "mcp")),
    ("xml", cfg!(feature = "xml")),
    ("sql", cfg!(feature = "sql")),
    ("xhtml", cfg!(feature = "xhtml")),
    ("highlight", cfg!(feature = "highlight")),
    ("fonts", cfg!(feature = "fonts")),
    ("evidence-zip", cfg!(feature = "evidence-zip")),
];

/// One operation: what it is called, how far it reaches, and how each frontend reaches it.
pub(super) struct Operation {
    pub(super) id: &'static str,
    /// `examine` reads and returns a record; `produce` also returns new bytes; `write` installs for a person;
    /// `human` needs a key, an admission or a decision and is never a tool.
    pub(super) class: &'static str,
    /// The same bytes, parameters and build give the same record bytes.
    pub(super) deterministic: bool,
    pub(super) cli: &'static str,
    pub(super) mcp: Option<&'static str>,
    pub(super) records: &'static [&'static str],
    pub(super) feature: Option<&'static str>,
}
const fn operation(
    id: &'static str,
    class: &'static str,
    cli: &'static str,
    mcp: Option<&'static str>,
    records: &'static [&'static str],
    feature: Option<&'static str>,
) -> Operation {
    Operation {
        id,
        class,
        deterministic: true,
        cli,
        mcp,
        records,
        feature,
    }
}
/// Every operation of the command line. The tools of `regen mcp` are the rows that name one, in this order.
pub(super) const OPERATIONS: [Operation; 36] = [
    operation(
        "regen.capabilities",
        "examine",
        "regen capabilities",
        Some("regen_capabilities"),
        &[FORMAT],
        None,
    ),
    operation(
        "regen.convert",
        "produce",
        "regen convert",
        Some("regen_convert"),
        &[
            format_cli::CONVERSION_RECEIPT_FORMAT,
            served::CONVERSION_FORMAT,
        ],
        None,
    ),
    operation(
        "regen.normalize",
        "produce",
        "regen normalize",
        Some("regen_convert"),
        &[
            format_cli::CONVERSION_RECEIPT_FORMAT,
            served::CONVERSION_FORMAT,
        ],
        None,
    ),
    operation(
        "regen.rules",
        "examine",
        "regen rules",
        Some("regen_rules"),
        &["regen.rule-tables/1"],
        None,
    ),
    operation(
        "regen.model",
        "examine",
        "regen model",
        Some("regen_model"),
        &["regen.format-model-check/1"],
        None,
    ),
    operation(
        "regen.measure",
        "examine",
        "regen measure",
        Some("regen_measure"),
        &["regen.transformation-metrics/2", "regen.mcp-measure/1"],
        None,
    ),
    operation(
        "regen.measure-set",
        "examine",
        "regen measure --cases",
        Some("regen_measure_set"),
        &[
            "regen.transformation-metrics-set/2",
            "regen.mcp-measure-set/1",
        ],
        None,
    ),
    operation(
        "regen.trace",
        "examine",
        "regen trace",
        Some("regen_trace"),
        &["regen.element-trace/2"],
        None,
    ),
    operation(
        "regen.requirement-set",
        "produce",
        "regen requirement-set",
        Some("regen_requirement_set"),
        &[
            "regen.requirement-import/1",
            regen_core::requirement_set::FORMAT,
        ],
        Some("imports"),
    ),
    operation(
        "regen.map",
        "produce",
        "regen map",
        Some("regen_map"),
        &["regen.mapped-report/1", "critx.coverage-report/1"],
        Some("imports"),
    ),
    Operation {
        deterministic: false,
        ..operation(
            "regen.measure-time",
            "examine",
            "regen measure --time",
            None,
            &["regen.transformation-metrics/2", "regen.timing/1"],
            None,
        )
    },
    operation(
        "regen.explore",
        "write",
        "regen measure --explore",
        None,
        &[],
        Some("diagram"),
    ),
    Operation {
        deterministic: false,
        ..operation(
            "regen.edit",
            "produce",
            "regen edit",
            Some("regen_edit"),
            &["regen.edit-result/1", "regen.edit-verification/1"],
            None,
        )
    },
    operation(
        "regen.roundtrip",
        "write",
        "regen roundtrip",
        None,
        &["regen.roundtrip/2"],
        None,
    ),
    operation(
        "regen.workload",
        "examine",
        "regen workload",
        Some("regen_workload"),
        &[
            "critx.public-workload/1",
            "critx.workload-review/2",
            "critx.stack-verdict/1",
        ],
        Some("workload"),
    ),
    operation(
        "regen.rollout",
        "examine",
        "regen workload --plan",
        Some("regen_workload"),
        &["critx.rollout-review/1"],
        Some("workload"),
    ),
    operation(
        "regen.select",
        "write",
        "regen select|extract-text",
        None,
        &[],
        None,
    ),
    operation(
        "regen.operate",
        "write",
        "regen project|rename|collect|order|index|resolve",
        None,
        &[],
        None,
    ),
    operation(
        "regen.source-index",
        "examine",
        "regen source-index",
        Some("regen_source_index"),
        &["regen.source-index/1"],
        None,
    ),
    operation(
        "regen.render",
        "write",
        "regen render",
        None,
        &[],
        Some("site"),
    ),
    operation(
        "regen.site",
        "write",
        "regen init|run|site",
        None,
        &[],
        Some("site"),
    ),
    Operation {
        deterministic: false,
        ..operation(
            "regen.serve",
            "write",
            "regen preview|watch|inspect|docs-dev",
            None,
            &[],
            Some("watch-http"),
        )
    },
    operation(
        "regen.documentation",
        "write",
        "regen documentation",
        None,
        &[],
        Some("documentation"),
    ),
    operation(
        "regen.diagram",
        "write",
        "regen diagram",
        None,
        &[
            "regen.diagram-publication/1",
            "regen.diagram-exchange/1",
            "regen.diagram/1",
        ],
        Some("diagram"),
    ),
    operation(
        "regen.formalizations",
        "write",
        "regen formalizations",
        None,
        &["regen.formalizations/1", "regen.diagram/1"],
        Some("diagram"),
    ),
    operation(
        "regen.gsn",
        "write",
        "regen gsn",
        None,
        &[
            "regen.gsn-publication/1",
            "regen.gsn-trace/1",
            "regen.diagram/1",
        ],
        Some("diagram"),
    ),
    operation(
        "regen.graph",
        "write",
        "regen graph",
        None,
        &[],
        Some("graph"),
    ),
    operation(
        "regen.verify-inventory",
        "examine",
        "regen verify-inventory",
        None,
        &[],
        None,
    ),
    operation("regen.recover", "write", "regen recover", None, &[], None),
    operation(
        "regen.identity",
        "examine",
        "regen identity|compiled-descriptor|site-descriptor|catalog",
        None,
        &[],
        None,
    ),
    operation(
        "regen.build",
        "write",
        "regen build|transform|site-build",
        None,
        &[],
        None,
    ),
    Operation {
        deterministic: false,
        ..operation(
            "regen.executable",
            "human",
            "regen executable-build|executable-identity|executable-assure",
            None,
            &[],
            Some("executable"),
        )
    },
    operation(
        "regen.editor-session",
        "write",
        "regen editor-session",
        None,
        &[],
        None,
    ),
    operation(
        "regen.evidence-list",
        "examine",
        "regen evidence list",
        None,
        &[evidence_cli::LIST_FORMAT],
        Some("evidence-zip"),
    ),
    operation(
        "regen.evidence-read",
        "examine",
        "regen evidence read",
        None,
        &[],
        Some("evidence-zip"),
    ),
    operation(
        "regen.evidence-unpack",
        "write",
        "regen evidence unpack",
        None,
        &[],
        Some("evidence-zip"),
    ),
];

/// The compile-time feature selection of this binary, in record order.
pub(crate) fn compiled_features() -> Vec<String> {
    FEATURES
        .iter()
        .filter(|(_, compiled)| *compiled)
        .map(|(name, _)| (*name).to_owned())
        .collect()
}
fn enabled(feature: &str) -> bool {
    FEATURES
        .iter()
        .any(|(name, compiled)| *name == feature && *compiled)
}
/// Every format name of the commands, whether or not this build reads it: those the commands list, then those a feature of another build adds.
pub(super) fn format_names() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = format_cli::FORMATS.iter().map(|(name, _)| *name).collect();
    for &(name, _) in format_cli::FEATURE_FORMATS {
        if !cfg!(feature = "sql") && matches!(name, "sql-pg" | "sql-sqlite") {
            continue;
        }
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}
/// The format names this build reads.
pub(super) fn read_names() -> Vec<&'static str> {
    format_names()
        .into_iter()
        .filter(|name| format_cli::profile(name).is_ok())
        .collect()
}
fn feature_of(format: &str) -> Option<&'static str> {
    let canonical = format_cli::canonical_format_name(format);
    CORE_FEATURES
        .iter()
        .chain(format_cli::FEATURE_FORMATS.iter())
        .find(|(name, _)| *name == canonical)
        .map(|(_, feature)| *feature)
}
/// The feature that compiles a named format in, where this build lacks it.
pub(super) fn missing_feature(format: &str) -> Option<&'static str> {
    feature_of(format).filter(|_| format_cli::profile(format).is_err())
}
/// The records a tool returns as full records, from the operations that name it.
pub(super) fn records_of(tool: &str) -> Vec<&'static str> {
    let mut records: Vec<&'static str> = Vec::new();
    for record in OPERATIONS
        .iter()
        .filter(|operation| operation.mcp == Some(tool))
        .flat_map(|operation| operation.records)
    {
        if !records.contains(record) {
            records.push(*record);
        }
    }
    records
}
/// The digest of the executable that runs, which every evaluation record binds as its package identity. Read once.
pub(super) fn package_sha256(limits: &Limits) -> Result<String> {
    static OBSERVED: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    if let Some(known) = OBSERVED.get() {
        return Ok(known.clone());
    }
    let package = build::host::observe_running_package(limits.stream_bytes)?;
    Ok(OBSERVED.get_or_init(|| package.sha256().to_owned()).clone())
}
/// The model and file path describe conversion without evidence, not the retention
/// policy of a provider, a measurement or an inline result.
fn conversions() -> Vec<Value> {
    format_cli::available_conversions().map(|(route, plain, from, to)| {
        let (mode, source, target) = route.key();
        let table = regen_formats::rules::adapter(mode, source, target);
        json!({"mode":mode,"from":from,"to":to,"inverse":table.and_then(|table| table.round_trip).map(|trip| trip.inverse),"rule_table":table.is_some(),
            "representation":{"model":route.model(),"plain":plain.name()}})
    }).collect()
}
/// The record. It holds nothing of the host but the digest of the executable.
pub(super) fn record(limits: &Limits) -> Result<Value> {
    let formats: Vec<Value> = format_names().into_iter().map(|name| match format_cli::profile(name) {
        Ok(profile) => json!({"name":name,"read":true,"profile":profile.id(),"model":regen_formats::model::declared(profile).is_some()}),
        Err(_) => json!({"name":name,"read":false,"requires":feature_of(name).map(|feature| format!("feature {feature}"))}),
    }).collect();
    let operations: Vec<Value> = OPERATIONS.iter().map(|operation| {
        let mut entry = json!({"id":operation.id,"class":operation.class,"deterministic":operation.deterministic,"cli":operation.cli,"mcp":operation.mcp.filter(|_| cfg!(feature = "mcp")),"records":operation.records});
        if let Some(feature) = operation.feature.filter(|feature| !enabled(feature)) { entry["available"] = json!(false); entry["requires"] = json!(format!("feature {feature}")); }
        // An operation with evidence levels lists what it can keep beside its product, on each transport it has.
        if matches!(operation.id, "regen.convert" | "regen.normalize" | "regen.measure" | "regen.measure-set"
            | "regen.measure-time" | "regen.explore" | "regen.trace" | "regen.roundtrip") {
            let served = entry.get("mcp").is_some_and(|tool| !tool.is_null());
            if let Some(fields) = entry.as_object_mut() {
                fields.insert("evidence".into(), json!({"cli":levels(),"mcp":if served { levels() } else { &[][..] }}));
            }
        }
        if operation.id == "regen.diagram"
            && cfg!(feature = "diagram")
            && let Some(fields) = entry.as_object_mut()
        {
            fields.insert("sources".into(), json!(diagram_cli::SOURCES));
            fields.insert("targets".into(), json!(diagram_cli::TARGETS));
            fields.insert("depths".into(), json!(diagram_cli::DEPTHS));
            fields.insert("projections".into(), json!(["topology"]));
            let exchange: Vec<_> = diagram_cli::EXCHANGE_PROJECTIONS.iter().map(|(_, name)| *name).collect();
            fields.insert("exchange_projections".into(), json!(exchange));
        }
        if operation.id == "regen.map" && let Some(fields) = entry.as_object_mut() {
            fields.insert("mappings".into(), json!({
                "clippy-jsonl": cfg!(feature="imports"),
                "sarif": cfg!(feature="imports"),
                "junit": cfg!(all(feature="imports", feature="xml"))
            }));
            fields.insert("formats".into(), json!({
                "lcov": cfg!(feature="imports"),
                "cobertura": cfg!(all(feature="imports", feature="xml")),
                "llvm-cov": cfg!(feature="imports"),
                "gcc-json": cfg!(feature="imports"),
                "ctest-xml": cfg!(all(feature="imports", feature="xml")),
                "cppcheck-xml": cfg!(all(feature="imports", feature="xml")),
                "clang-tidy": cfg!(feature="imports"),
                "cbmc-json": cfg!(feature="imports"),
                "kani-json": cfg!(feature="imports"),
                "telemetry-csv": cfg!(feature="imports"),
                "instrumentation-jsonl": cfg!(feature="imports"),
                "otr": cfg!(all(feature="imports", feature="xml")),
                "cyclonedx@1.6": cfg!(feature="imports")
            }));
        }
        if operation.id == "regen.workload"
            && cfg!(feature = "workload")
            && let Some(fields) = entry.as_object_mut()
        {
            fields.insert(
                "formats".into(),
                json!([
                    "compose",
                    "k8s",
                    "pod",
                    "nixos",
                    "quadlet",
                    "ansible",
                    "terraform",
                    "puppet",
                    "chef",
                    "salt"
                ]),
            );
        }
        entry
    }).collect();
    let mut formats_with_schemas: Vec<(&str, &[u8])> = vec![
        (
            regen_core::requirement_set::FORMAT,
            regen_core::requirement_set::SCHEMA,
        ),
        (
            regen_formats::measure::METRICS_FORMAT,
            regen_core::TRANSFORMATION_METRICS_SCHEMA_BYTES,
        ),
        (
            regen_formats::measure::TRACE_FORMAT,
            regen_core::ELEMENT_TRACE_SCHEMA_BYTES,
        ),
        (
            measure_cli::product::METRICS_PRODUCT,
            regen_core::TRANSFORMATION_METRICS_SCHEMA_BYTES,
        ),
        (
            measure_cli::product::METRICS_SET_PRODUCT,
            regen_core::TRANSFORMATION_METRICS_SCHEMA_BYTES,
        ),
        (
            measure_cli::product::TRACE_PRODUCT,
            regen_core::ELEMENT_TRACE_SCHEMA_BYTES,
        ),
        (
            regen_formats::model::FORMAT,
            regen_formats::model::SCHEMA_BYTES,
        ),
        (
            regen_formats::measure::CASES_FORMAT,
            regen_formats::measure::CASES_SCHEMA_BYTES,
        ),
        (
            regen_formats::measure::elements::RULE_TRACE_FORMAT,
            regen_formats::measure::elements::RULE_TRACE_SCHEMA_BYTES,
        ),
        (
            regen_formats::rules::FORMAT,
            regen_formats::rules::SCHEMA_BYTES,
        ),
    ];
    formats_with_schemas.push((
        format_cli::CONVERSION_RECEIPT_FORMAT,
        include_bytes!("../contracts/conversion-receipt.schema.json"),
    ));
    // The glossary `documentation --glossary` reads (regen_render::terms).
    #[cfg(feature = "documentation")]
    formats_with_schemas.push((regen_render::terms::FORMAT, regen_render::terms::SCHEMA));
    let schemas: Vec<Value> = formats_with_schemas
        .iter().map(|(format, bytes)| json!({"format":format,"id":serde_json::from_slice::<Value>(bytes).ok().and_then(|schema| schema["$id"].as_str().map(str::to_owned)),"sha256":sha256(bytes),"bytes":bytes.len()})).collect();
    // What a requirements format reads beside its artifact: the role, the option that binds it and the member that supplies it.
    let resources: Vec<Value> = regen_formats::RESOURCE_ROLES.iter().zip(format_cli::RESOURCE_OPTIONS).map(|(role, option)| json!({"role":role,"cli":option,"mcp":option.trim_start_matches("--").replace('-', "_")})).collect();
    // The table mapping of json-rows-to-sql is bound by the same option and member as a requirements mapping.
    #[cfg(feature = "sql")]
    let resources = {
        let mut resources = resources;
        resources.push(json!({"role":"sql-tables","cli":"--mapping","mcp":"mapping","conversion":regen_formats::sql::FROM_ROWS}));
        resources
    };
    Ok(
        json!({"format":FORMAT,"product":"regen","version":env!("CARGO_PKG_VERSION"),"package_sha256":package_sha256(limits)?,
        "features":FEATURES.iter().filter(|(_, compiled)| *compiled).map(|(name, _)| *name).collect::<Vec<_>>(),
        "protocol":{"mcp":if cfg!(feature = "mcp") { &PROTOCOLS[..] } else { &PROTOCOLS[..0] }},
        "limits":{"artifact_bytes":MAX_ARTIFACT,"request_bytes":MAX_MESSAGE,"result_bytes":MAX_MESSAGE,"default_result_bytes":DEFAULT_RESULT,"inline_bytes":MAX_INLINE,"artifacts":MAX_ARTIFACTS,"running":1,"waiting":WAITING,"capacities":["bounded","large"]},
        "digest_spelling":"hex","views":{"detail":["summary","full"],"summary_format":views::FORMAT},
        "operations":operations,"formats":formats,"conversions":conversions(),"chains":format_cli::chain::available().collect::<Vec<_>>(),"resources":resources,
        // What `convert` and `normalize` keep beside the result: the levels, the default, and where each transport takes them.
        "evidence":{"levels":levels(),"default":"none","cli":"--evidence","mcp":cfg!(feature = "mcp").then_some("evidence"),
            "environment":regen_core::evidence::ENVIRONMENT,"companions":format_cli::COMPANION_FILES},
        // The form of the per-unit records of `measure`, `roundtrip` and `trace`: per unit up to a source size, compact above it or where asked; and the names they are installed under.
        "records":{"selection":["auto","compact"],"per_unit_source_bytes":regen_formats::records::PER_UNIT_SOURCE_BYTES,"files":format_cli::RECORD_FILES},"schemas":schemas}),
    )
}
/// `regen capabilities [--detail summary|full] [--select PART]...`: the record on standard output; nothing is read but the executable, and nothing is written.
pub(super) fn run(args: &Args, limits: &Limits) -> Result<(Value, u8)> {
    args.allowed(&[], false)?;
    Ok((record(limits)?, 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn product_formats_match_the_embedded_schemas() -> Result<()> {
        use crate::measure_cli::product;
        let parse = |bytes: &[u8]| {
            serde_json::from_slice::<Value>(bytes)
                .map_err(|error| Error::invalid("schema", error.to_string()))
        };
        let receipt = parse(include_bytes!(
            "../contracts/conversion-receipt.schema.json"
        ))?;
        assert_eq!(
            receipt.get("$id"),
            Some(&json!("urn:regen:conversion-receipt:2"))
        );
        assert_eq!(
            receipt
                .pointer("/properties/format/const")
                .and_then(Value::as_str),
            Some(format_cli::CONVERSION_RECEIPT_FORMAT)
        );
        let metrics = parse(regen_core::TRANSFORMATION_METRICS_SCHEMA_BYTES)?;
        let trace = parse(regen_core::ELEMENT_TRACE_SCHEMA_BYTES)?;
        for (contract, format) in [
            (
                metrics.pointer("/$defs/transformation"),
                product::METRICS_PRODUCT,
            ),
            (metrics.pointer("/$defs/set"), product::METRICS_SET_PRODUCT),
            (Some(&trace), product::TRACE_PRODUCT),
        ] {
            assert!(
                contract
                    .and_then(|schema| schema.pointer("/properties/format/enum"))
                    .and_then(Value::as_array)
                    .is_some_and(|options| options.iter().any(|value| value == format)),
                "{format}"
            );
        }
        #[cfg(feature = "diagram")]
        {
            use regen_render::explorer;
            let scene = parse(explorer::SCHEMA)?;
            assert_eq!(
                scene.get("$id").and_then(Value::as_str),
                Some(explorer::SCHEMA_ID)
            );
            assert_eq!(
                scene
                    .pointer("/properties/format/const")
                    .and_then(Value::as_str),
                Some(explorer::FORMAT)
            );
        }
        Ok(())
    }

    #[test]
    fn formats_are_the_names_the_commands_read() {
        // Every listed name is one `format_cli::profile` knows, and a name outside the list is unknown to it.
        for name in format_names() {
            assert!(
                format_cli::profile(name).map_or_else(
                    |error| error.code == "format_feature" && feature_of(name).is_some(),
                    |_| true
                ),
                "{name}"
            );
        }
        assert!(
            format_names().len() >= 12
                && format_names()
                    .iter()
                    .filter(|name| **name == "json")
                    .count()
                    == 1
        );
        for name in ["no-such-format", "", "JSON"] {
            assert_eq!(
                format_cli::profile(name).err().map(|error| error.code),
                Some("usage"),
                "{name}"
            );
        }
        assert!(
            read_names().contains(&"json")
                && missing_feature("json").is_none()
                && missing_feature("no-such-format").is_none()
        );
    }
    #[test]
    fn every_operation_is_named_once_and_no_tool_reaches_a_human_one() {
        let mut ids: Vec<&str> = OPERATIONS.iter().map(|operation| operation.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), OPERATIONS.len());
        assert!(OPERATIONS.iter().all(|operation| {
            ["examine", "produce", "write", "human"].contains(&operation.class)
                && (operation.mcp.is_none() || matches!(operation.class, "examine" | "produce"))
        }));
        assert!(OPERATIONS.iter().all(|operation| {
            operation
                .feature
                .is_none_or(|feature| FEATURES.iter().any(|(name, _)| *name == feature))
        }));
        assert!(
            OPERATIONS
                .iter()
                .filter(|operation| operation.mcp.is_some())
                .all(|operation| operation.deterministic == (operation.id != "regen.edit"))
        );
    }
}
