// SPDX-License-Identifier: Apache-2.0
//! The tools of `regen mcp`: one for each operation `regen capabilities` lists
//! with a tool. A call's arguments are held to the tool's authored input
//! contract; the operation then runs in `served`, the module the command line
//! calls too, and returns the record its command gives, or the refusal. What
//! this module adds is what the channel needs: the tool definitions, the view
//! a caller asked for (the summary where it asked for none), and the bound on
//! the size of a result.
//!
//! A tool takes no URL, command, executable-adapter registration or output
//! location, and no file of the caller's is written: a complete conversion record is built in an unnamed
//! temporary file (Linux) or a private temporary directory, gone after the reply. An artifact is bytes of the request; in a
//! server its operator started with a root it may instead name a file under
//! that root, which is read as the commands read it.
use super::schema::{self, Violation};
use super::*;
use crate::capabilities::{DEFAULT_RESULT, MAX_ARTIFACT, MAX_INLINE, MAX_MESSAGE, OPERATIONS};
use crate::format_cli::MeasureProducer;
use crate::served::{self, Call, Refused};
use crate::views::{self, Detail, View};
use regen_core::Cancellation;
use serde_json::{Value, json};
use std::cell::OnceCell;

/// The most bytes `tools/list` may hold in either start mode, and one tool description and the instructions in characters.
/// Includes the six optional rooted workload inputs.
#[cfg(test)]
pub(super) const BUDGET: (usize, usize, usize) = (20 << 10, 700, 1500);
/// The tools in the order `tools/list` gives them, each with its authored closed input contract and the operation whose record it returns.
const CONTRACTS: [(&str, &str, &[u8]); 12] = [
    (
        "regen_capabilities",
        "regen.capabilities",
        include_bytes!("../../contracts/mcp/regen-capabilities.schema.json"),
    ),
    (
        "regen_convert",
        "regen.convert",
        include_bytes!("../../contracts/mcp/regen-convert.schema.json"),
    ),
    (
        "regen_rules",
        "regen.rules",
        include_bytes!("../../contracts/mcp/regen-rules.schema.json"),
    ),
    (
        "regen_model",
        "regen.model",
        include_bytes!("../../contracts/mcp/regen-model.schema.json"),
    ),
    (
        "regen_measure",
        "regen.measure",
        include_bytes!("../../contracts/mcp/regen-measure.schema.json"),
    ),
    (
        "regen_measure_set",
        "regen.measure-set",
        include_bytes!("../../contracts/mcp/regen-measure-set.schema.json"),
    ),
    (
        "regen_trace",
        "regen.trace",
        include_bytes!("../../contracts/mcp/regen-trace.schema.json"),
    ),
    (
        "regen_requirement_set",
        "regen.requirement-set",
        include_bytes!("../../contracts/mcp/regen-requirement-set.schema.json"),
    ),
    (
        "regen_map",
        "regen.map",
        include_bytes!("../../contracts/mcp/regen-map.schema.json"),
    ),
    (
        "regen_source_index",
        "regen.source-index",
        include_bytes!("../../contracts/mcp/regen-source-index.schema.json"),
    ),
    (
        "regen_workload",
        "regen.workload",
        include_bytes!("../../contracts/mcp/regen-workload.schema.json"),
    ),
    (
        "regen_edit",
        "regen.edit",
        include_bytes!("../../contracts/mcp/regen-edit.schema.json"),
    ),
];
/// The contracts as authored, and as a server started with a root holds calls to them: an artifact may then name a file.
fn contracts(rooted: bool) -> &'static [Value] {
    static LOADED: std::sync::OnceLock<[Vec<Value>; 2]> = std::sync::OnceLock::new();
    let loaded = LOADED.get_or_init(|| {
        let mut authored: Vec<Value> = CONTRACTS
            .iter()
            .map(|(.., bytes)| {
                serde_json::from_slice(bytes)
                    .ok()
                    .filter(schema::loads)
                    .expect("an authored tool contract is a closed schema of the supported subset")
            })
            .collect();
        // The members of the SQL dump conversions exist only in a build that has them.
        #[cfg(feature = "sql")]
        if let Some(contract) = position("regen_convert").and_then(|i| authored.get_mut(i)) {
            if let Some(properties) = contract
                .pointer_mut("/properties")
                .and_then(Value::as_object_mut)
            {
                properties.insert("strict".to_owned(), json!({"type":"boolean"}));
            }
            if let Some(select) = contract
                .pointer_mut("/properties/select/items/enum")
                .and_then(Value::as_array_mut)
            {
                select.insert(1, json!("sql"));
            }
        }
        if let Some(Value::String(description)) = position("regen_convert")
            .and_then(|index| authored.get_mut(index))
            .and_then(|contract| contract.get_mut("description"))
        {
            description.push_str("\nFormats outside the default build: ");
            let mut separator = "";
            for &(format, _) in format_cli::FEATURE_FORMATS {
                if !cfg!(feature = "sql") && matches!(format, "sql-pg" | "sql-sqlite") {
                    continue;
                }
                description.push_str(separator);
                description.push_str(format);
                separator = ", ";
            }
        }
        let mut rooted = authored.clone();
        for contract in &mut rooted {
            if let Some(artifact) = contract
                .pointer_mut("/$defs/artifact/properties")
                .and_then(Value::as_object_mut)
            {
                artifact.insert(
                    "file".to_owned(),
                    json!({"type":"string","minLength":1,"maxLength":1024}),
                );
            }
        }
        if let Some(properties) = position("regen_workload")
            .and_then(|i| rooted.get_mut(i))
            .and_then(|schema| schema.get_mut("properties"))
            .and_then(Value::as_object_mut)
        {
            for name in [
                "input",
                "candidate",
                "stack",
                "launch",
                "plan",
                "rollout",
                "observations",
            ] {
                properties.insert(
                    format!("{name}_path"),
                    json!({"type":"string","minLength":1,"maxLength":1024}),
                );
            }
        }
        [authored, rooted]
    });
    &loaded[usize::from(rooted)]
}
pub(super) fn position(name: &str) -> Option<usize> {
    CONTRACTS.iter().position(|(known, ..)| *known == name)
}
/// The tools of `tools/list`. A tool carries its contract's title and description itself; the served input
/// schema is the contract without those, its `$id` and its dialect. The output schema states the envelope every
/// result has, not the record: the formats the tool returns, and `next` of a refusal. Every tool only reads
/// and reaches nothing outside the call.
pub(super) fn list(rooted: bool) -> Value {
    Value::Array(CONTRACTS.iter().zip(contracts(rooted)).map(|((name, ..), contract)| {
        let input: serde_json::Map<String, Value> = contract.as_object().into_iter().flatten().filter(|(key, _)| !["$schema", "$id", "title", "description"].contains(&key.as_str())).map(|(key, member)| (key.clone(), member.clone())).collect();
        let mut formats = capabilities::records_of(name);
        if input["properties"].get("detail").is_some() { formats.insert(0, views::FORMAT); }
        json!({"name":name,"title":contract["title"],"description":contract["description"],"inputSchema":input,
            "outputSchema":{"type":"object","properties":{"format":{"enum":formats},"next":{"type":"object"}}},
            "annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}})
    }).collect())
}
/// What a server says of itself once, so no tool description repeats it: when to use it, one line a tool,
/// the artifact rule, the views, and what a result does not establish.
pub(super) fn instructions(rooted: bool) -> String {
    said(rooted, &capabilities::read_names())
}
/// The instructions naming `formats` as read. They fit the budget with every format name a build can read.
pub(super) fn said(rooted: bool, formats: &[&str]) -> String {
    let opening = "ReGen converts and measures loss.";
    format!(
        "{opening} \
regen_capabilities, pairs (call first); regen_convert, convert or normalize; regen_rules, rules; regen_measure, metrics; regen_measure_set, cases; regen_trace, paths. Whole records: regen_model, format models; regen_map, tool reports; regen_requirement_set, specs; regen_source_index, spans; regen_workload, workload reviews; regen_edit, in-memory edits. \
Artifact: {{\"content\": text}} or {{\"content_base64\": RFC 4648}}, <={artifact_mib} MiB{}; optional sha256 (lowercase hex) must match. Formats read: {}. \
Views default to summary with digest. Use detail full or select. max_result_bytes defaults to {DEFAULT_RESULT}. \
regen_convert returns <={inline_kib} KiB inline; more: `regen convert`. evidence summary/complete adds regen-summary.json or regen-evidence.zip as a resource. \
A refusal (isError) gives the command's failure and next action. No caller file is written{}. \
No composite score. Metrics are development signals: not qualification, Domain Acceptance or permission to publish.",
        if rooted {
            ", or {\"file\": path under fixed root}"
        } else {
            ""
        },
        formats.join(", "),
        if rooted {
            "; only those files and the executable (package digest) are read"
        } else {
            "; only the executable is read, for the package digest"
        },
        artifact_mib = MAX_ARTIFACT >> 20,
        inline_kib = MAX_INLINE >> 10,
    )
}

/// Hold the arguments to the tool's contract, run its operation, form the view and bound the result.
/// The result's bytes, whether it is an error (a refusal, or a record whose command exits 2 or above), and the
/// companion a conversion returns beside its result.
pub(super) fn call(
    tool: usize,
    arguments: &Value,
    root: Option<&HostRoot>,
    producer: &OnceCell<MeasureProducer>,
    cancel: &dyn Cancellation,
) -> (Vec<u8>, bool, Option<Value>) {
    let (name, operation, _) = CONTRACTS[tool];
    let outcome = (|| -> std::result::Result<_, Refused> {
        #[cfg(not(feature = "workload"))]
        if name == "regen_workload" {
            return Err(Refused::new(
                "workload_unavailable",
                Disposition::Unsupported,
                "build regen-cli with --features workload for offline workload review",
            ));
        }
        // A build without the SQL dump formats refuses their members as any absent feature.
        #[cfg(not(feature = "sql"))]
        if name == "regen_convert"
            && (arguments.get("strict").is_some()
                || arguments["select"]
                    .as_array()
                    .is_some_and(|s| s.iter().any(|v| v == "sql")))
        {
            return Err(Refused::new(
                "sql_unavailable",
                Disposition::Unsupported,
                "strict and the sql selection belong to the SQL dump conversions, available with feature sql",
            ));
        }
        schema::conforms(&contracts(root.is_some())[tool], arguments).map_err(|fault| {
            match fault.kind {
                Violation::Limit { observed, allowed } => Refused::new(
                    "argument_limit",
                    Disposition::LimitExceeded,
                    format!("{} exceeds {}: observed {observed}, allowed {allowed}. Reduce this argument.", fault.pointer, fault.keyword),
                ),
                Violation::Shape => Refused::new(
                    "invalid_arguments",
                    Disposition::InvalidInput,
                    "the arguments do not fit the tool's input schema",
                ),
            }
            .at(&fault.pointer, fault.keyword)
        })?;
        let mut limits = served::capacity(arguments)?;
        if name == "regen_map" {
            limits.input_resource_bytes = limits.input_resource_bytes.min(4 << 20);
        }
        let mut call = Call::new(root, producer, &limits, cancel);
        let (record, code) = match name {
            "regen_capabilities" => served::capabilities(&call),
            "regen_convert" => served::convert(arguments, &mut call),
            "regen_edit" => served::edit(arguments),
            "regen_rules" => served::rules(arguments, &mut call),
            "regen_model" => served::model(arguments, &mut call),
            "regen_measure" => served::measured(arguments, &mut call),
            "regen_measure_set" => served::cases(arguments, &mut call),
            "regen_trace" => served::traced(arguments, &mut call),
            "regen_source_index" => served::source_index(arguments, &mut call),
            #[cfg(feature = "workload")]
            "regen_workload" => served::workload(arguments, root),
            _ => served::imported(name, arguments, &mut call),
        }?;
        // The summary unless the caller asked for more; a tool without views returns its record.
        let select: Vec<String> = arguments
            .get("select")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|selector| selector.as_str().map(str::to_owned))
            .collect();
        let absent = if contracts(false)[tool]["properties"].get("detail").is_some() {
            Detail::Summary
        } else {
            Detail::Full
        };
        let view = View::parse(
            arguments.get("detail").and_then(Value::as_str),
            &select,
            absent,
        )?;
        let viewed = views::of(&record, &view, operation, &limits)?;
        let attachment = call.attachment.take();
        // A complete record raises the default bound to the largest result; a smaller explicit bound wins.
        let complete = attachment
            .as_ref()
            .is_some_and(|kept| kept.name == "regen-evidence.zip");
        let maximum = arguments
            .get("max_result_bytes")
            .and_then(Value::as_u64)
            .map_or(
                if complete {
                    MAX_MESSAGE
                } else {
                    DEFAULT_RESULT
                },
                |maximum| maximum as usize,
            )
            .min(MAX_MESSAGE);
        // The view and the encoded companion, before the protocol repeats anything.
        let required = viewed.len() as u64
            + attachment
                .as_ref()
                .map_or(0, served::Attachment::encoded_len);
        if attachment.is_some() && required > maximum as u64 {
            let refused = Refused::new(
                "result_limit",
                Disposition::LimitExceeded,
                format!(
                    "max_result_bytes: observed {required} bytes, ceiling {maximum} bytes; raise the result limit or use the CLI"
                ),
            );
            return Err(refused.next(if required <= MAX_MESSAGE as u64 {
                json!({"action":"raise_limit","limit":"max_result_bytes","result_bytes":required,"max_result_bytes":maximum})
            } else {
                json!({"action":"use_cli","command":format!("regen {} --evidence complete", match name {
                    "regen_measure" => "measure",
                    "regen_measure_set" => "measure --cases",
                    "regen_trace" => "trace",
                    _ => format_cli::conversion_command(
                        arguments.get("from").and_then(Value::as_str).unwrap_or_default(),
                        arguments.get("to").and_then(Value::as_str).unwrap_or_default(),
                        arguments.get("conversion").is_some(),
                    ),
                }),"result_bytes":required})
            }));
        }
        if viewed.len() > maximum {
            // The size it would have had, and what fits instead.
            let mut refused = Refused::new(
                "result_limit",
                Disposition::LimitExceeded,
                "the result exceeds max_result_bytes",
            );
            // A set is returned whole, every member's record with it, or refused with its size and the command
            // that delivers it; a view of it is asked for by name.
            if name == "regen_measure_set" && view.whole() {
                if let Some(next) = refused.document.get_mut("next") {
                    *next = if viewed.len() <= MAX_MESSAGE {
                        json!({"action":"raise_limit","limit":"max_result_bytes","result_bytes":viewed.len(),"max_result_bytes":maximum,"command":"regen measure --cases"})
                    } else {
                        json!({"action":"use_cli","command":"regen measure --cases","result_bytes":viewed.len()})
                    };
                }
                return Err(refused);
            }
            if matches!(absent, Detail::Full) {
                if let Some(next) = refused.document.get_mut("next") {
                    *next = if viewed.len() <= MAX_MESSAGE {
                        json!({"action":"raise_limit","limit":"max_result_bytes","result_bytes":viewed.len(),"max_result_bytes":maximum})
                    } else {
                        json!({"action":"use_cli","result_bytes":viewed.len(),"max_result_bytes":maximum})
                    };
                }
                return Err(refused);
            }
            let summary = views::of(
                &record,
                &View {
                    detail: Detail::Summary,
                    select: Vec::new(),
                },
                operation,
                &limits,
            )
            .is_ok_and(|summary| summary.len() <= maximum && summary.len() < viewed.len());
            refused.document["next"] = json!({"action":"select_less","result_bytes":viewed.len(),"max_result_bytes":maximum,"fits":if summary { &["summary", "select"][..] } else { &["select"][..] }});
            return Err(refused);
        }
        let item = attachment
            .as_ref()
            .map(served::Attachment::item)
            .transpose()?;
        Ok((viewed, code, item))
    })();
    match outcome {
        Ok((record, code, item)) => (record, code >= 2, item),
        Err(mut refused) => {
            // What the command line can do that this channel cannot is named by its command.
            if refused.document["next"]["action"] == "use_cli"
                && refused.document["next"].get("command").is_none()
            {
                refused.document["next"]["command"] = json!(
                    OPERATIONS
                        .iter()
                        .find(|known| known.id == operation)
                        .map(|known| known.cli)
                );
            }
            (refused.bytes(), true, None)
        }
    }
}
