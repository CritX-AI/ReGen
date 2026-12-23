// SPDX-License-Identifier: Apache-2.0
//! Static comparison only. Inputs select neither a reader nor a destination.
use super::{
    Args, Disposition, Error, HostRoot, Limits, Result, installation, project_cli,
    report_installation, sha256,
};
use project_cli::File;
use regen_formats::{
    rollout::{self, Observations, Proposal, Status},
    stack,
    workload::{self, Workload},
};
use serde_json::{Value, json};
use std::fs;

fn capture(root: &HostRoot, key: &str) -> Result<Vec<u8>> {
    root.capture(key, workload::MAX_INPUT_BYTES as u64)
}

fn difference(expected: &Workload, actual: &Workload) -> Vec<String> {
    let mut changes = Vec::new();
    if expected.workload_id != actual.workload_id {
        changes.push("workload_id".into());
    }
    if expected.image != actual.image {
        changes.push("image".into());
    }
    for i in 0..expected.args.len().max(actual.args.len()) {
        if expected.args.get(i) != actual.args.get(i) {
            changes.push(format!("args/{i}"));
        }
    }
    for key in expected
        .env
        .keys()
        .chain(actual.env.keys().filter(|k| !expected.env.contains_key(*k)))
    {
        if expected.env.get(key) != actual.env.get(key) {
            changes.push(format!("env/{key}"));
        }
    }
    changes
}

// The stack profile has one object of each kind. An arrow names the actual
// provider and consumer, not an ordering constraint on object creation.
fn diagram(report: &Value) -> Result<Value> {
    let invalid = || Error::invalid("workload_graph", "incomplete stack review graph");
    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    for id in report["objects"].as_array().ok_or_else(invalid)? {
        let kind = id[3].as_str().ok_or_else(invalid)?;
        let name = id[4].as_str().ok_or_else(invalid)?;
        let group = match kind {
            "ConfigMap" | "Secret" => "inputs",
            "Deployment" => "controller",
            "Service" => "traffic",
            _ => return Err(invalid()),
        };
        nodes.push(json!({"id":kind, "label":kind, "technical":name, "group":group,
            "description":format!("Snapshot {}, revision {}. Availability unobserved.",id[1],id[5])}));
    }
    for edge in report["edges"].as_array().ok_or_else(invalid)? {
        edges.push(json!({"id":format!("binding-{}",edge["serial"]),
            "from":edge["provider"][3],"to":edge["consumer"][3],
            "label":if edge["condition"] == "traffic-readiness" {"Readiness"} else {"Key required"},
            "description":format!("{}: unobserved", edge["condition"].as_str().ok_or_else(invalid)?)}));
    }
    let description = "Arrows identify required inputs and traffic eligibility. No live observations or deployment authority.";
    Ok(
        json!({"format":"regen.diagram/1", "id":"stack-review", "root":"bindings",
        "title":"Blocked stack transfer", "description":description,
        "views":[{"id":"bindings","title":"Unobserved obligations", "description":description,
            "size":"fit", "layout":{"kind":"architecture","direction":"right","groups":[
                {"id":"inputs","label":"Required keys","description":"Handles only. No secret values."},
                {"id":"controller","label":"Workload","description":"Replica and rollout obligations remain open."},
                {"id":"traffic","label":"Traffic","description":"The service requires readiness observations."}
            ]},
            "nodes":nodes, "edges":edges, "notes":[] }]}),
    )
}

fn compare_directory(root: &HostRoot, path: &str, files: &[File<'_>]) -> Result<bool> {
    let directory = root.comparison_path(path)?;
    let io = |_| Error::invalid("workload_inventory", "supply a readable review directory");
    let mut count = 0;
    for entry in fs::read_dir(directory).map_err(io)? {
        let entry = entry.map_err(io)?;
        if !entry.file_type().map_err(io)?.is_file() || count >= files.len() {
            return Ok(false);
        }
        let name = entry.file_name();
        let Some(expected) = files.iter().find(|f| name == f.path.as_str()) else {
            return Ok(false);
        };
        let bytes = root.capture(&format!("{path}/{}", expected.path), 64 * 1024)?;
        if bytes != expected.bytes {
            return Ok(false);
        }
        count += 1;
    }
    Ok(count == files.len())
}

fn review_rollout(args: &Args) -> Result<(Value, u8)> {
    args.allowed(
        &[
            "--root",
            "--plan",
            "--observations",
            "--public-data",
            "--ack-projection-only",
        ],
        false,
    )?;
    if !args.json {
        return Err(Error::invalid("usage", "use --json for the rollout review"));
    }
    let path = args.get("--plan")?;
    let root = HostRoot::authorize(args.root_path())?;
    let proposal = Proposal::parse(
        &root
            .capture(path, rollout::MAX_INPUT_BYTES as u64)
            .map_err(|error| {
                if error.disposition == Disposition::LimitExceeded {
                    Error::invalid(
                        "rollout_plan_bytes",
                        format!(
                            "the rollout plan exceeds {} bytes",
                            rollout::MAX_INPUT_BYTES
                        ),
                    )
                } else {
                    Error::invalid(
                        "rollout_plan_capture",
                        "supply a readable plan file inside the root",
                    )
                }
            })?,
    )?;
    let supplied = args
        .values
        .get("--observations")
        .map(|path| root.capture(path, rollout::MAX_INPUT_BYTES as u64));
    let evidence = match &supplied {
        Some(Ok(bytes)) => Observations::Bytes(bytes),
        Some(Err(error)) if error.disposition == Disposition::LimitExceeded => {
            Observations::Oversized
        }
        Some(Err(_)) => Observations::Unavailable,
        None => Observations::NotSupplied,
    };
    let review = proposal.review(evidence);
    Ok((
        review.report,
        if review.status == Status::Unsupported {
            4
        } else {
            0
        },
    ))
}

pub(super) fn run(args: &Args, limits: &Limits) -> Result<(Value, u8)> {
    let public = args.values.contains_key("--public-data");
    let projection_only = args.values.contains_key("--ack-projection-only");
    if !public || !projection_only {
        return Err(Error::invalid(
            "workload_attestation",
            "classify all inputs as public before supplying --public-data and --ack-projection-only",
        ));
    }
    if args.values.contains_key("--plan") || args.values.contains_key("--observations") {
        return review_rollout(args);
    }
    if let Some(launch) = args.values.get("--launch") {
        args.allowed(
            &[
                "--root",
                "--launch",
                "--input",
                "--public-data",
                "--ack-projection-only",
            ],
            false,
        )?;
        let root = HostRoot::authorize(args.root_path())?;
        let mut report = stack::review(
            &root.capture(args.get("--input")?, 32 * 1024)?,
            &capture(&root, launch)?,
        )?;
        report["diagram"] = diagram(&report)?;
        return Ok((report, 4));
    }
    args.allowed(
        &[
            "--root",
            "--from",
            "--to",
            "--input",
            "--public-data",
            "--ack-projection-only",
            "--candidate",
            "--output",
            "--verify",
        ],
        false,
    )?;
    if ["--candidate", "--output", "--verify"]
        .iter()
        .filter(|key| args.values.contains_key(**key))
        .count()
        > 1
    {
        return Err(Error::invalid(
            "usage",
            "choose one of --candidate, --output and --verify",
        ));
    }
    let (from, to) = (args.get("--from")?, args.get("--to")?);
    let root = HostRoot::authorize(args.root_path())?;
    let input = capture(&root, args.get("--input")?)?;
    let result = workload::project(from, to, &input, public, projection_only)?;
    let mut report = result.receipt;
    if let Some(supplied) = args.values.get("--candidate") {
        let bytes = capture(&root, supplied)?;
        let changed = difference(
            &workload::parse(from, &input)?,
            &workload::parse(to, &bytes)?,
        );
        let matched = changed.is_empty() && bytes == result.candidate;
        report["comparison"] = json!({"equal":matched, "differences":changed,
            "observed":{"sha256":sha256(&bytes),"bytes":bytes.len()}});
        if !matched {
            report["decision"] = json!("blocked");
        }
        return Ok((report, if matched { 0 } else { 4 }));
    }
    let verify = args.values.get("--verify");
    let Some(dir) = verify.or_else(|| args.values.get("--output")) else {
        return Ok((report, 0));
    };
    let receipt = workload::canonical(&report)?;
    let mut files = vec![
        File {
            path: result.candidate_name.into(),
            media: if to == "quadlet" {
                "text/plain"
            } else {
                "application/json"
            },
            bytes: &result.candidate,
        },
        File {
            path: "receipt.json".into(),
            media: "application/json",
            bytes: &receipt,
        },
    ];
    if let Some(text) = &result.supplement {
        files.push(File {
            path: "candidate.nix".into(),
            media: "text/plain",
            bytes: text,
        });
    }
    if verify.is_some() {
        let matches = compare_directory(&root, dir, &files)?;
        report["inventory_matches"] = json!(matches);
        if !matches {
            report["decision"] = json!("blocked");
        }
        return Ok((report, if matches { 0 } else { 4 }));
    }
    args.protect_inputs(dir, Some(args.root_path()))?;
    project_cli::output_path(args.root_path(), dir, true)?;
    let (generation, destinations) = project_cli::stage(&files, "workload-review", limits)?;
    let first = installation(root.install(&generation, &destinations, dir, limits));
    let code = report_installation(&mut report, &root, dir, first, limits, true);
    if code != 0 {
        report["decision"] = json!("blocked");
    }
    Ok((report, code))
}
