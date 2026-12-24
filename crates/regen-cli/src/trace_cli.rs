// SPDX-License-Identifier: Apache-2.0
//! `regen trace`: the element trace (`regen.element-trace/1`) on standard
//! output, of one transformation or of a chain of conversions. It is the
//! operation `regen_trace` of `regen mcp` returns, called here with files
//! under the command's root in place of supplied bytes: the same function,
//! the same record, the same refusal. The trace is the product, on standard
//! output at every level; at `--evidence summary` or `complete` the companion
//! is installed under `--output DIR` (the current directory by default) before
//! the trace is printed. `regen measure --trace` installs the trace of one
//! transformation beside its metrics.
use super::*;
use serde_json::{Map, Value, json};

pub(super) const STEPS_FORMAT: &str = "regen.trace-steps/1";
/// The options of one transformation, each with the member of the operation that takes its file.
const FILES: [(&str, &str); 9] = [
    ("--input", "source"),
    ("--candidate", "candidate"),
    ("--input-elements", "source_elements"),
    ("--candidate-elements", "candidate_elements"),
    ("--rules", "rules"),
    ("--rule-trace", "rule_trace"),
    ("--source-model", "source_model"),
    ("--target-model", "target_model"),
    ("--inverse-candidate", "inverse_candidate"),
];
/// The resources a requirements format reads beside its artifact; they apply to one transformation and to every step of a chain.
const RESOURCES: [(&str, &str); 3] = [
    ("--needs-config", "needs_config"),
    ("--mapping", "mapping"),
    ("--loss", "loss"),
];

/// One step of a chain: its two formats, its input (required on the first step; a later step reads what the
/// step before it wrote) and, to measure a supplied output instead of running the conversion, its candidate.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    from: String,
    to: String,
    #[serde(default)]
    input: Option<String>,
    #[serde(default)]
    candidate: Option<String>,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Steps {
    format: String,
    steps: Vec<Step>,
}

/// `regen trace --from A --to B --input FILE [the pair options of measure] [--inverse]`, or
/// `regen trace --steps STEPS.json`; both with `[--max-elements N] [--capacity NAME] [--root DIR]
/// [--evidence LEVEL] [--output DIR]`.
pub(super) fn run(
    args: &Args,
) -> Result<(
    served::Outcome,
    kept_cli::Pending,
    Option<(String, &'static str)>,
)> {
    if let Some((error, next)) = kept_cli::removed(
        "trace",
        |name| args.values.get(&format!("--{name}")).cloned(),
        false,
    ) {
        return Ok((
            Err(served::Refused::from(error).next(next)),
            kept_cli::Pending::nothing(),
            None,
        ));
    }
    let mut allowed = vec![
        "--root",
        "--steps",
        "--from",
        "--to",
        "--inverse",
        "--max-elements",
        "--capacity",
        "--evidence",
        "--output",
        "--conversion",
        "--diagram",
        "--diagram-depth",
    ];
    allowed.extend(FILES.iter().chain(&RESOURCES).map(|(flag, _)| *flag));
    args.allowed(&allowed, false)?;
    let diagram_req = {
        let dir = args.values.get("--diagram").map(String::as_str);
        let depth_raw = args.values.get("--diagram-depth").map(String::as_str);
        if depth_raw.is_some() && dir.is_none() {
            return Err(Error::invalid(
                "usage",
                "use --diagram-depth only with --diagram NEW_DIR",
            ));
        }
        if let Some(dir) = dir {
            let depth = match depth_raw {
                Some(name) => diagram_cli::validate_depth(name)?,
                None => "full",
            };
            args.protect_inputs(dir, Some(args.root_path()))?;
            if let Some(out) = args.values.get("--output") {
                let o = out.trim_end_matches('/');
                let d = dir.trim_end_matches('/');
                if d == o || d.starts_with(&format!("{o}/")) || o.starts_with(&format!("{d}/")) {
                    return Err(Error::invalid(
                        "usage",
                        "--diagram must name a fresh directory distinct from --output",
                    ));
                }
            }
            project_cli::output_path(args.root_path(), dir, true)?;
            #[cfg(not(feature = "diagram"))]
            {
                let _ = depth;
                return Err(Error::new(
                    Disposition::Unsupported,
                    "diagram_unavailable",
                    "diagram requires an explicitly diagram-enabled regen binary; rebuild regen-cli with --features diagram",
                ));
            }
            #[cfg(feature = "diagram")]
            Some((dir.to_owned(), depth))
        } else {
            None
        }
    };
    let root = HostRoot::authorize(Path::new(
        args.values.get("--root").map_or(".", String::as_str),
    ))?;
    let level = served::level(args.values.get("--evidence").map(String::as_str))?;
    let directory = args
        .root_path()
        .join(args.values.get("--output").map_or(".", String::as_str));
    format_cli::preflight::trace(&directory, &level)?;
    let mut arguments = Map::new();
    let file = |flag: &str| args.values.get(flag).map(|path| json!({"file":path}));
    if let Some(path) = args.values.get("--steps") {
        if ["--from", "--to", "--inverse", "--conversion"]
            .iter()
            .chain(FILES.iter().map(|(flag, _)| flag))
            .any(|flag| args.values.contains_key(*flag))
        {
            return Err(Error::invalid(
                "usage",
                "--steps names the formats and files of every step itself",
            ));
        }
        let limits = Limits::bounded();
        let bad = || {
            Error::invalid(
                "trace_steps",
                format!(
                    "a chain is a closed {STEPS_FORMAT} document of 1 to 15 steps, each with from, to and optional input and candidate"
                ),
            )
        };
        let chain: Steps = serde_json::from_slice(
            &root.capture(path, limits.control_bytes.min(limits.input_resource_bytes))?,
        )
        .map_err(|_| bad())?;
        if chain.format != STEPS_FORMAT
            || chain.steps.is_empty()
            || chain.steps.len() > format_cli::chain::MAX_HOPS
        {
            return Err(bad());
        }
        let steps: Vec<Value> = chain
            .steps
            .iter()
            .map(|step| {
                let mut entry = json!({"from":step.from,"to":step.to});
                for (member, path) in [("source", &step.input), ("candidate", &step.candidate)] {
                    if let Some(path) = path {
                        entry[member] = json!({"file":path});
                    }
                }
                entry
            })
            .collect();
        arguments.insert("steps".to_owned(), Value::Array(steps));
    } else {
        for (flag, member) in [
            ("--from", "from"),
            ("--to", "to"),
            ("--conversion", "conversion"),
        ] {
            if let Some(name) = args.values.get(flag) {
                arguments.insert(member.to_owned(), json!(name));
            }
        }
        for (flag, member) in FILES {
            if let Some(artifact) = file(flag) {
                arguments.insert(member.to_owned(), artifact);
            }
        }
        if args.values.contains_key("--inverse") {
            arguments.insert("inverse".to_owned(), json!(true));
        }
    }
    for (flag, member) in RESOURCES {
        if let Some(artifact) = file(flag) {
            arguments.insert(member.to_owned(), artifact);
        }
    }
    for (flag, member) in [("--capacity", "capacity"), ("--evidence", "evidence")] {
        if let Some(name) = args.values.get(flag) {
            arguments.insert(member.to_owned(), json!(name));
        }
    }
    if let Some(stated) = args.values.get("--max-elements") {
        let maximum = stated
            .parse::<u64>()
            .ok()
            .filter(|maximum| {
                (16..=regen_formats::measure::trace::MAX_LISTED_ELEMENTS as u64).contains(maximum)
            })
            .ok_or_else(|| {
                Error::invalid(
                    "usage",
                    format!(
                        "--max-elements requires a whole number from 16 to {}",
                        regen_formats::measure::trace::MAX_LISTED_ELEMENTS
                    ),
                )
            })?;
        arguments.insert("max_elements".to_owned(), json!(maximum));
    }
    let arguments = Value::Object(arguments);
    let (limits, producer) = (served::capacity(&arguments)?, std::cell::OnceCell::new());
    let mut call = served::Call::new(Some(&root), &producer, &limits, &NeverCancel);
    let traced = served::traced(&arguments, &mut call);
    // The companion is installed by the caller once the product it prints is formed: a refused view or any
    // other refusal changes nothing under --output.
    let pending = kept_cli::Pending {
        directory,
        companion: call.attachment.take(),
        level,
    };
    Ok((traced, pending, diagram_req))
}

#[cfg(feature = "diagram")]
pub(super) fn install_diagram(
    root_path: &Path,
    dir: &str,
    depth_str: &str,
    record: &[u8],
    limits: &Limits,
) -> Result<()> {
    use regen_render::diagram::transformation::{self, TransformationDepth};
    let root = HostRoot::authorize(root_path)?;
    let depth = TransformationDepth::named(depth_str).unwrap_or(TransformationDepth::Full);
    let generated = transformation::from_trace(record, depth, limits, &NeverCancel)?;
    let (_, code) =
        diagram_cli::install_generated_book(&root, dir, &generated.book, depth_str, limits)?;
    if code != 0 {
        return Err(Error::new(
            Disposition::ProviderError,
            "diagram_install",
            "could not install the trace diagram directory",
        ));
    }
    Ok(())
}
