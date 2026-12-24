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
    workload::{self, ProjectOutcome, Workload},
    workload_spec::{self, ProjectOptions, SpecFormat},
};
use serde_json::{Value, json};
use std::fs;

fn capture_legacy(root: &HostRoot, key: &str) -> Result<Vec<u8>> {
    root.capture(key, workload::MAX_INPUT_BYTES as u64)
}

fn capture_spec(root: &HostRoot, key: &str) -> Result<Vec<u8>> {
    root.capture(key, workload_spec::MAX_SPEC_INPUT_BYTES as u64)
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

fn compare_directory(
    root: &HostRoot,
    base: &std::path::Path,
    path: &str,
    files: &[File<'_>],
) -> Result<bool> {
    let path = path.trim_end_matches('/');
    let path = path.strip_prefix("./").unwrap_or(path);
    let path = path.strip_suffix("/.").unwrap_or(path);
    let (directory, prefix) = if path == "." {
        (base.to_path_buf(), String::new())
    } else {
        (root.comparison_path(path)?, format!("{path}/"))
    };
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
        let bytes = match root.capture(
            &format!("{prefix}{}", expected.path),
            expected.bytes.len() as u64,
        ) {
            Err(error) if error.disposition == Disposition::LimitExceeded => return Ok(false),
            captured => captured?,
        };
        if bytes != expected.bytes {
            return Ok(false);
        }
        count += 1;
    }
    Ok(count == files.len())
}

fn diagram_request<'a>(
    args: &'a Args,
    other_dirs: &[Option<&str>],
) -> Result<Option<(&'a str, &'static str)>> {
    let dir = args.values.get("--diagram").map(String::as_str);
    let depth_raw = args.values.get("--diagram-depth").map(String::as_str);
    if depth_raw.is_some() && dir.is_none() {
        return Err(Error::invalid(
            "usage",
            "use --diagram-depth only with --diagram NEW_DIR",
        ));
    }
    let Some(dir) = dir else {
        return Ok(None);
    };
    let depth = match depth_raw {
        Some(name) => super::diagram_cli::validate_depth(name)?,
        None => "full",
    };
    args.protect_inputs(dir, Some(args.root_path()))?;
    let normalized = dir.trim_end_matches('/');
    for other in other_dirs.iter().flatten() {
        let other = other.trim_end_matches('/');
        if normalized == other
            || normalized.starts_with(&format!("{other}/"))
            || other.starts_with(&format!("{normalized}/"))
        {
            return Err(Error::invalid(
                "usage",
                "--diagram must name a fresh directory distinct from --output and --verify",
            ));
        }
    }
    project_cli::output_path(args.root_path(), dir, true)?;
    #[cfg(not(feature = "diagram"))]
    {
        let _ = depth;
        Err(Error::new(
            Disposition::Unsupported,
            "diagram_unavailable",
            "diagram requires an explicitly diagram-enabled regen binary; rebuild regen-cli with --features diagram",
        ))
    }
    #[cfg(feature = "diagram")]
    Ok(Some((dir, depth)))
}

#[cfg(feature = "diagram")]
fn attach_workload_diagram(
    root: &HostRoot,
    dir: &str,
    depth_str: &str,
    report: &mut Value,
    trace_bytes: Option<&[u8]>,
    limits: &Limits,
) -> Result<u8> {
    use regen_render::diagram::transformation::{self, TransformationDepth};
    let depth = TransformationDepth::named(depth_str).unwrap_or(TransformationDepth::Full);
    let receipt_bytes = serde_json::to_vec(report)
        .map_err(|err| Error::invalid("diagram_receipt_encode", err.to_string()))?;
    let generated = transformation::from_workload(
        &receipt_bytes,
        trace_bytes,
        depth,
        limits,
        &super::NeverCancel,
    )?;
    let (summary, code) =
        super::diagram_cli::install_generated_book(root, dir, &generated.book, depth_str, limits)?;
    if let Some(obj) = report.as_object_mut() {
        obj.insert("diagram".to_owned(), summary);
    }
    Ok(code)
}

#[cfg(feature = "diagram")]
fn attach_rollout_diagram(
    root: &HostRoot,
    dir: &str,
    depth_str: &str,
    report: &mut Value,
    limits: &Limits,
) -> Result<u8> {
    use regen_render::diagram::transformation::{self, TransformationDepth};
    let depth = TransformationDepth::named(depth_str).unwrap_or(TransformationDepth::Full);
    let report_bytes = serde_json::to_vec(report)
        .map_err(|err| Error::invalid("diagram_rollout_encode", err.to_string()))?;
    let generated =
        transformation::from_rollout(&report_bytes, depth, limits, &super::NeverCancel)?;
    let (summary, code) =
        super::diagram_cli::install_generated_book(root, dir, &generated.book, depth_str, limits)?;
    if let Some(obj) = report.as_object_mut() {
        obj.insert("diagram".to_owned(), summary);
    }
    Ok(code)
}

#[cfg(not(feature = "diagram"))]
fn attach_workload_diagram(
    _root: &HostRoot,
    _dir: &str,
    _depth_str: &str,
    _report: &mut Value,
    _trace_bytes: Option<&[u8]>,
    _limits: &Limits,
) -> Result<u8> {
    Err(Error::new(
        Disposition::Unsupported,
        "diagram_unavailable",
        "diagram requires an explicitly diagram-enabled regen binary; rebuild regen-cli with --features diagram",
    ))
}

#[cfg(not(feature = "diagram"))]
fn attach_rollout_diagram(
    _root: &HostRoot,
    _dir: &str,
    _depth_str: &str,
    _report: &mut Value,
    _limits: &Limits,
) -> Result<u8> {
    Err(Error::new(
        Disposition::Unsupported,
        "diagram_unavailable",
        "diagram requires an explicitly diagram-enabled regen binary; rebuild regen-cli with --features diagram",
    ))
}

fn review_rollout(args: &Args, limits: &Limits) -> Result<(Value, u8)> {
    args.allowed(
        &[
            "--root",
            "--plan",
            "--observations",
            "--public-data",
            "--ack-projection-only",
            "--diagram",
            "--diagram-depth",
        ],
        false,
    )?;
    if !args.json {
        return Err(Error::invalid("usage", "use --json for the rollout review"));
    }
    let path = args.get("--plan")?;
    let diagram_req = diagram_request(args, &[])?;
    let root = HostRoot::authorize(args.root_path())?;
    let (mut report, mut code) =
        rollout_review(root.capture(path, rollout::MAX_INPUT_BYTES as u64), || {
            args.values
                .get("--observations")
                .map(|path| root.capture(path, rollout::MAX_INPUT_BYTES as u64))
        })?;
    if let Some((dir, depth)) = diagram_req {
        let d_code = attach_rollout_diagram(&root, dir, depth, &mut report, limits)?;
        if code == 0 && d_code != 0 {
            code = d_code;
        }
    }
    Ok((report, code))
}

fn review_manifest_rollout(args: &Args, limits: &Limits) -> Result<(Value, u8)> {
    args.allowed(
        &[
            "--root",
            "--rollout",
            "--from",
            "--observations",
            "--public-data",
            "--ack-projection-only",
            "--diagram",
            "--diagram-depth",
        ],
        false,
    )?;
    if !args.json {
        return Err(Error::invalid("usage", "use --json for the rollout review"));
    }
    let path = args.get("--rollout")?;
    let format = args.values.get("--from").map_or("compose", String::as_str);
    let diagram_req = diagram_request(args, &[])?;
    let root = HostRoot::authorize(args.root_path())?;
    let (mut report, mut code) = manifest_rollout_review(
        format,
        root.capture(path, workload_spec::MAX_SPEC_INPUT_BYTES as u64),
        || {
            args.values
                .get("--observations")
                .map(|path| root.capture(path, rollout::MAX_INPUT_BYTES as u64))
        },
    )?;
    if let Some((dir, depth)) = diagram_req {
        let d_code = attach_rollout_diagram(&root, dir, depth, &mut report, limits)?;
        if code == 0 && d_code != 0 {
            code = d_code;
        }
    }
    Ok((report, code))
}

fn manifest_rollout_review(
    format: &str,
    manifest: Result<Vec<u8>>,
    observations: impl FnOnce() -> Option<Result<Vec<u8>>>,
) -> Result<(Value, u8)> {
    let bytes = manifest.map_err(|error| {
        if error.disposition == Disposition::LimitExceeded {
            Error::invalid(
                "rollout_manifest_bytes",
                format!(
                    "the rollout manifest exceeds {} bytes",
                    workload_spec::MAX_SPEC_INPUT_BYTES
                ),
            )
        } else {
            Error::invalid(
                "rollout_manifest_capture",
                "supply a readable manifest file inside the root",
            )
        }
    })?;
    let supplied = observations();
    let evidence = match &supplied {
        Some(Ok(bytes)) => Observations::Bytes(bytes),
        Some(Err(error)) if error.disposition == Disposition::LimitExceeded => {
            Observations::Oversized
        }
        Some(Err(_)) => Observations::Unavailable,
        None => Observations::NotSupplied,
    };
    let review = rollout::review_manifest(format, &bytes, evidence)?;
    Ok((
        review.report,
        if review.status == Status::Unsupported {
            4
        } else {
            0
        },
    ))
}

fn rollout_review(
    plan: Result<Vec<u8>>,
    observations: impl FnOnce() -> Option<Result<Vec<u8>>>,
) -> Result<(Value, u8)> {
    let proposal = Proposal::parse(&plan.map_err(|error| {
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
    })?)?;
    let supplied = observations();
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

fn attest(public: bool, projection_only: bool) -> Result<()> {
    if !public || !projection_only {
        return Err(Error::invalid(
            "workload_attestation",
            "classify all inputs as public before supplying --public-data and --ack-projection-only",
        ));
    }
    Ok(())
}

fn stack_review(input: &[u8], launch: &[u8]) -> Result<(Value, u8)> {
    let mut report = stack::review(input, launch)?;
    report["diagram"] = diagram(&report)?;
    Ok((report, 4))
}

fn compare_candidate_legacy(
    from: &str,
    to: &str,
    input: &[u8],
    result: workload::Projection,
    bytes: &[u8],
) -> Result<(Value, u8)> {
    let mut report = result.receipt;
    let mut changed = difference(
        &workload::parse(from, input)?,
        &workload::parse_candidate(to, bytes)?,
    );
    if changed.is_empty() && bytes != result.candidate {
        changed.push("canonical_bytes".into());
    }
    let matched = changed.is_empty();
    report["comparison"] = json!({"equal":matched, "differences":changed,
        "observed":{"sha256":sha256(bytes),"bytes":bytes.len()}});
    if !matched {
        report["decision"] = json!("blocked");
    }
    Ok((report, if matched { 0 } else { 4 }))
}

fn compare_candidate_spec(
    to: SpecFormat,
    result: workload_spec::SpecProjection,
    bytes: &[u8],
) -> Result<(Value, u8)> {
    let mut report = result.receipt;
    let Some(expected_bytes) = &result.candidate else {
        return Ok((report, 4));
    };
    let expected = workload_spec::parse_spec(to, expected_bytes)?;
    let observed = workload_spec::parse_spec(to, bytes)?;
    let mut changed = Vec::new();
    if expected.services.len() != observed.services.len() {
        changed.push("services.count".to_owned());
    }
    for (exp, act) in expected.services.iter().zip(observed.services.iter()) {
        if exp.id != act.id {
            changed.push(format!("services/{}/id", exp.id));
        }
        if exp.image != act.image {
            changed.push(format!("services/{}/image", exp.id));
        }
        if exp.args != act.args {
            changed.push(format!("services/{}/args", exp.id));
        }
        if exp.env != act.env {
            changed.push(format!("services/{}/env", exp.id));
        }
        if exp.ports != act.ports {
            changed.push(format!("services/{}/ports", exp.id));
        }
        if exp.mounts != act.mounts {
            changed.push(format!("services/{}/mounts", exp.id));
        }
    }
    if changed.is_empty() && bytes != expected_bytes.as_slice() {
        changed.push("canonical_bytes".to_owned());
    }
    let matched = changed.is_empty();
    report["comparison"] = json!({
        "equal": matched,
        "differences": changed,
        "observed": {"sha256": sha256(bytes), "bytes": bytes.len()}
    });
    if !matched {
        report["decision"] = json!("blocked");
    }
    Ok((report, if matched { 0 } else { 4 }))
}

fn write_trace_under_root(args: &Args, trace_path: &str, trace_bytes: &[u8]) -> Result<Value> {
    args.protect_inputs(trace_path, Some(args.root_path()))?;
    regen_build::host::validate_destinations(&[("trace".into(), trace_path.into())])?;
    let mut full = args.root_path().to_path_buf();
    let parts: Vec<&str> = trace_path.split('/').collect();
    for (idx, part) in parts.iter().enumerate() {
        full.push(part);
        let is_last = idx + 1 == parts.len();
        match fs::symlink_metadata(&full) {
            Ok(meta) if !is_last && meta.file_type().is_dir() => {}
            Ok(meta) if is_last && meta.file_type().is_file() => {}
            Ok(_) => {
                return Err(Error::invalid(
                    "trace_path",
                    "trace destination must stay within real directories and never traverse links",
                ));
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound && is_last => {}
            Err(err) => {
                return Err(Error::invalid(
                    "trace_path",
                    format!("trace parent directory must already exist: {err}"),
                ));
            }
        }
    }
    let parent = full
        .parent()
        .ok_or_else(|| Error::invalid("trace_path", "invalid trace destination"))?;
    let file_name = full
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .ok_or_else(|| Error::invalid("trace_path", "invalid trace file name"))?;
    let tmp = parent.join(format!(".{file_name}.regen-tmp-{}", std::process::id()));
    let io_err = |err: std::io::Error| Error::invalid("trace_write", err.to_string());
    fs::write(&tmp, trace_bytes).map_err(io_err)?;
    if let Err(err) = fs::rename(&tmp, &full) {
        let _ = fs::remove_file(&tmp);
        return Err(io_err(err));
    }
    Ok(json!({
        "format": "regen.element-trace/1",
        "path": trace_path,
        "bytes": trace_bytes.len(),
        "sha256": sha256(trace_bytes),
    }))
}

fn build_trace_bytes(
    from: &str,
    to: &str,
    input: &[u8],
    candidate: &[u8],
    receipt: &Value,
) -> Result<(Vec<u8>, Value)> {
    let from_spec = SpecFormat::named(from).ok_or_else(|| {
        Error::invalid(
            "directed_route",
            "Select two distinct profiles from compose, k8s, pod, nixos, quadlet, ansible, terraform, puppet, chef and salt",
        )
    })?;
    let to_spec = SpecFormat::named(to).ok_or_else(|| {
        Error::invalid(
            "directed_route",
            "Select two distinct profiles from compose, k8s, pod, nixos, quadlet, ansible, terraform, puppet, chef and salt",
        )
    })?;
    let trace =
        workload_spec::trace_spec_projection(from_spec, to_spec, input, candidate, receipt)?;
    let trace_value = serde_json::to_value(&trace)
        .map_err(|err| Error::invalid("trace_serialize", err.to_string()))?;
    let trace_bytes = trace.to_bytes()?;
    Ok((trace_bytes, trace_value))
}

pub(super) fn run(args: &Args, limits: &Limits) -> Result<(Value, u8)> {
    let public = args.values.contains_key("--public-data");
    let projection_only = args.values.contains_key("--ack-projection-only");
    attest(public, projection_only)?;
    if args.values.contains_key("--rollout") {
        return review_manifest_rollout(args, limits);
    }
    if args.values.contains_key("--plan") || args.values.contains_key("--observations") {
        return review_rollout(args, limits);
    }
    if let Some(launch) = args.values.get("--launch") {
        args.allowed(
            &[
                "--root",
                "--launch",
                "--input",
                "--public-data",
                "--ack-projection-only",
                "--diagram",
                "--diagram-depth",
            ],
            false,
        )?;
        let diagram_req = diagram_request(args, &[])?;
        let root = HostRoot::authorize(args.root_path())?;
        let (mut report, code) = stack_review(
            &root.capture(args.get("--input")?, stack::MAX_INPUT as u64)?,
            &capture_legacy(&root, launch)?,
        )?;
        if let Some((dir, depth)) = diagram_req {
            let _ = attach_workload_diagram(&root, dir, depth, &mut report, None, limits)?;
        }
        return Ok((report, code));
    }
    args.allowed(
        &[
            "--root",
            "--from",
            "--to",
            "--input",
            "--public-data",
            "--ack-projection-only",
            "--allow-loss",
            "--trace",
            "--diagram",
            "--diagram-depth",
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
    let diagram_req = diagram_request(
        args,
        &[
            args.values.get("--output").map(String::as_str),
            args.values.get("--verify").map(String::as_str),
        ],
    )?;
    let (from, to) = (args.get("--from")?, args.get("--to")?);
    let allow_loss = args.values.contains_key("--allow-loss");
    let root = HostRoot::authorize(args.root_path())?;
    let input = capture_spec(&root, args.get("--input")?)?;
    let outcome = workload::project_any(
        from,
        to,
        &input,
        ProjectOptions {
            public_data: public,
            projection_only,
            allow_loss,
        },
    )?;

    let trace_arg = args.values.get("--trace").map(String::as_str);

    match outcome {
        ProjectOutcome::Legacy(result) => {
            if let Some(supplied) = args.values.get("--candidate") {
                let (mut report, mut code) = compare_candidate_legacy(
                    from,
                    to,
                    &input,
                    result,
                    &capture_legacy(&root, supplied)?,
                )?;
                if let Some((dir, depth)) = diagram_req {
                    let d_code =
                        attach_workload_diagram(&root, dir, depth, &mut report, None, limits)?;
                    if code == 0 && d_code != 0 {
                        code = d_code;
                    }
                }
                return Ok((report, code));
            }
            let mut report = result.receipt;
            let trace_bytes = if trace_arg.is_some() || diagram_req.is_some() {
                Some(build_trace_bytes(from, to, &input, &result.candidate, &report)?.0)
            } else {
                None
            };
            let verify = args.values.get("--verify");
            let Some(dir) = verify.or_else(|| args.values.get("--output")) else {
                if let (Some(tp), Some(tb)) = (trace_arg, &trace_bytes) {
                    let meta = write_trace_under_root(args, tp, tb)?;
                    if let Some(obj) = report.as_object_mut() {
                        obj.insert("trace".to_owned(), meta);
                    }
                }
                let mut code = 0;
                if let Some((d_dir, d_depth)) = diagram_req {
                    code = attach_workload_diagram(
                        &root,
                        d_dir,
                        d_depth,
                        &mut report,
                        trace_bytes.as_deref(),
                        limits,
                    )?;
                }
                return Ok((report, code));
            };
            let bundled_trace = trace_arg.is_some_and(|tp| {
                tp == format!("{}/element-trace.json", dir.trim_end_matches('/'))
            });
            if bundled_trace
                && let Some(tb) = &trace_bytes
                && let Some(obj) = report.as_object_mut()
            {
                obj.insert(
                    "trace".to_owned(),
                    json!({
                        "format": "regen.element-trace/1",
                        "path": "element-trace.json",
                        "bytes": tb.len(),
                        "sha256": sha256(tb),
                    }),
                );
            }
            let receipt = if bundled_trace {
                workload::canonical_bounded(&report, workload_spec::MAX_SPEC_INPUT_BYTES)?
            } else {
                workload::canonical(&report)?
            };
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
            if bundled_trace && let Some(tb) = &trace_bytes {
                files.push(File {
                    path: "element-trace.json".into(),
                    media: "application/json",
                    bytes: tb,
                });
            }
            if verify.is_some() {
                let matches = compare_directory(&root, args.root_path(), dir, &files)?;
                if let Some(obj) = report.as_object_mut() {
                    obj.insert("inventory_matches".to_owned(), json!(matches));
                    if !matches {
                        obj.insert("decision".to_owned(), json!("blocked"));
                    }
                }
                let mut code = if matches { 0 } else { 4 };
                if let Some((d_dir, d_depth)) = diagram_req {
                    let d_code = attach_workload_diagram(
                        &root,
                        d_dir,
                        d_depth,
                        &mut report,
                        trace_bytes.as_deref(),
                        limits,
                    )?;
                    if code == 0 && d_code != 0 {
                        code = d_code;
                    }
                }
                return Ok((report, code));
            }
            args.protect_inputs(dir, Some(args.root_path()))?;
            project_cli::output_path(args.root_path(), dir, true)?;
            let (generation, destinations) = project_cli::stage(&files, "workload-review", limits)?;
            let first = installation(root.install(&generation, &destinations, dir, limits));
            let mut code = report_installation(&mut report, &root, dir, first, limits, true);
            if code != 0
                && let Some(obj) = report.as_object_mut()
            {
                obj.insert("decision".to_owned(), json!("blocked"));
            } else {
                if !bundled_trace && let (Some(tp), Some(tb)) = (trace_arg, &trace_bytes) {
                    let meta = write_trace_under_root(args, tp, tb)?;
                    if let Some(obj) = report.as_object_mut() {
                        obj.insert("trace".to_owned(), meta);
                    }
                }
                if let Some((d_dir, d_depth)) = diagram_req {
                    let d_code = attach_workload_diagram(
                        &root,
                        d_dir,
                        d_depth,
                        &mut report,
                        trace_bytes.as_deref(),
                        limits,
                    )?;
                    if d_code != 0 {
                        code = d_code;
                    }
                }
            }
            Ok((report, code))
        }
        ProjectOutcome::Extended(result) => {
            if result.blocked {
                let mut report = result.receipt;
                if let Some((d_dir, d_depth)) = diagram_req {
                    let _ =
                        attach_workload_diagram(&root, d_dir, d_depth, &mut report, None, limits)?;
                }
                return Ok((report, 4));
            }
            let to_spec = SpecFormat::named(to).ok_or_else(|| {
                Error::invalid(
                    "directed_route",
                    "Select two distinct profiles from compose, k8s, pod, nixos, quadlet, ansible, terraform, puppet, chef and salt",
                )
            })?;
            if let Some(supplied) = args.values.get("--candidate") {
                let (mut report, mut code) =
                    compare_candidate_spec(to_spec, result, &capture_spec(&root, supplied)?)?;
                if let Some((d_dir, d_depth)) = diagram_req {
                    let d_code =
                        attach_workload_diagram(&root, d_dir, d_depth, &mut report, None, limits)?;
                    if code == 0 && d_code != 0 {
                        code = d_code;
                    }
                }
                return Ok((report, code));
            }
            let mut report = result.receipt;
            let Some(candidate) = &result.candidate else {
                return Ok((report, 4));
            };
            let trace_bytes = if trace_arg.is_some() || diagram_req.is_some() {
                Some(build_trace_bytes(from, to, &input, candidate, &report)?.0)
            } else {
                None
            };
            let verify = args.values.get("--verify");
            let Some(dir) = verify.or_else(|| args.values.get("--output")) else {
                if let (Some(tp), Some(tb)) = (trace_arg, &trace_bytes) {
                    let meta = write_trace_under_root(args, tp, tb)?;
                    if let Some(obj) = report.as_object_mut() {
                        obj.insert("trace".to_owned(), meta);
                    }
                }
                let mut code = 0;
                if let Some((d_dir, d_depth)) = diagram_req {
                    code = attach_workload_diagram(
                        &root,
                        d_dir,
                        d_depth,
                        &mut report,
                        trace_bytes.as_deref(),
                        limits,
                    )?;
                }
                return Ok((report, code));
            };
            let bundled_trace = trace_arg.is_some_and(|tp| {
                tp == format!("{}/element-trace.json", dir.trim_end_matches('/'))
            });
            if bundled_trace
                && let Some(tb) = &trace_bytes
                && let Some(obj) = report.as_object_mut()
            {
                obj.insert(
                    "trace".to_owned(),
                    json!({
                        "format": "regen.element-trace/1",
                        "path": "element-trace.json",
                        "bytes": tb.len(),
                        "sha256": sha256(tb),
                    }),
                );
            }
            let receipt =
                workload::canonical_bounded(&report, workload_spec::MAX_SPEC_INPUT_BYTES)?;
            let mut files = vec![
                File {
                    path: result.candidate_name.into(),
                    media: to_spec.media_type(),
                    bytes: candidate,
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
            if bundled_trace && let Some(tb) = &trace_bytes {
                files.push(File {
                    path: "element-trace.json".into(),
                    media: "application/json",
                    bytes: tb,
                });
            }
            if verify.is_some() {
                let matches = compare_directory(&root, args.root_path(), dir, &files)?;
                if let Some(obj) = report.as_object_mut() {
                    obj.insert("inventory_matches".to_owned(), json!(matches));
                    if !matches {
                        obj.insert("decision".to_owned(), json!("blocked"));
                    }
                }
                let mut code = if matches { 0 } else { 4 };
                if let Some((d_dir, d_depth)) = diagram_req {
                    let d_code = attach_workload_diagram(
                        &root,
                        d_dir,
                        d_depth,
                        &mut report,
                        trace_bytes.as_deref(),
                        limits,
                    )?;
                    if code == 0 && d_code != 0 {
                        code = d_code;
                    }
                }
                return Ok((report, code));
            }
            args.protect_inputs(dir, Some(args.root_path()))?;
            project_cli::output_path(args.root_path(), dir, true)?;
            let (generation, destinations) = project_cli::stage(&files, "workload-review", limits)?;
            let first = installation(root.install(&generation, &destinations, dir, limits));
            let mut code = report_installation(&mut report, &root, dir, first, limits, true);
            if code != 0
                && let Some(obj) = report.as_object_mut()
            {
                obj.insert("decision".to_owned(), json!("blocked"));
            } else {
                if !bundled_trace && let (Some(tp), Some(tb)) = (trace_arg, &trace_bytes) {
                    let meta = write_trace_under_root(args, tp, tb)?;
                    if let Some(obj) = report.as_object_mut() {
                        obj.insert("trace".to_owned(), meta);
                    }
                }
                if let Some((d_dir, d_depth)) = diagram_req {
                    let d_code = attach_workload_diagram(
                        &root,
                        d_dir,
                        d_depth,
                        &mut report,
                        trace_bytes.as_deref(),
                        limits,
                    )?;
                    if d_code != 0 {
                        code = d_code;
                    }
                }
            }
            Ok((report, code))
        }
    }
}

/// Only the MCP server's fixed root can resolve a path. Check the complete
/// selection before opening even the first input.
#[cfg(feature = "mcp")]
pub(super) fn mcp(args: &Value, root: Option<&HostRoot>) -> Result<(Value, u8)> {
    attest(
        args["public_data"] == true,
        args["ack_projection_only"] == true,
    )?;
    let invalid = || {
        Error::invalid(
            "invalid_arguments",
            "choose one workload review and supply each input once as text or a rooted path",
        )
    };
    let source = |key: &str| {
        let path = format!("{key}_path");
        match (args[key].as_str(), args[&path].as_str()) {
            (Some(_), Some(_)) => Err(invalid()),
            (None, None) => Ok(None),
            (inline, file) => Ok(Some(move |limit: usize| {
                if let Some(text) = inline {
                    if text.len() > limit {
                        return Err(Error::limit("workload input exceeds its byte limit"));
                    }
                    Ok(text.as_bytes().to_vec())
                } else {
                    root.ok_or_else(invalid)?
                        .capture(file.ok_or_else(invalid)?, limit as u64)
                }
            })),
        }
    };
    let allow_loss = args["allow_loss"] == true;
    let include_trace = args["include_trace"] == true;
    let projection = (
        args["from"].as_str(),
        args["to"].as_str(),
        source("input")?,
        source("candidate")?,
    );
    let stack = (source("stack")?, source("launch")?);
    let rollout_plan = (source("plan")?, source("observations")?);
    let rollout_manifest = source("rollout")?;
    match (projection, stack, rollout_plan, rollout_manifest) {
        ((Some(from), Some(to), Some(input), candidate), (None, None), (None, None), None) => {
            let input = input(workload_spec::MAX_SPEC_INPUT_BYTES)?;
            let outcome = workload::project_any(
                from,
                to,
                &input,
                ProjectOptions {
                    public_data: true,
                    projection_only: true,
                    allow_loss,
                },
            )?;
            match outcome {
                ProjectOutcome::Legacy(result) => {
                    if let Some(candidate) = candidate {
                        compare_candidate_legacy(
                            from,
                            to,
                            &input,
                            result,
                            &candidate(workload::MAX_INPUT_BYTES)?,
                        )
                    } else {
                        let mut report = result.receipt;
                        if include_trace {
                            let (_, trace_val) =
                                build_trace_bytes(from, to, &input, &result.candidate, &report)?;
                            if let Some(obj) = report.as_object_mut() {
                                obj.insert("element_trace".to_owned(), trace_val);
                            }
                        }
                        Ok((report, 0))
                    }
                }
                ProjectOutcome::Extended(result) => {
                    if result.blocked {
                        Ok((result.receipt, 4))
                    } else if let Some(candidate) = candidate {
                        let to_spec = SpecFormat::named(to).ok_or_else(invalid)?;
                        compare_candidate_spec(
                            to_spec,
                            result,
                            &candidate(workload_spec::MAX_SPEC_INPUT_BYTES)?,
                        )
                    } else {
                        let mut report = result.receipt;
                        if include_trace && let Some(cand) = &result.candidate {
                            let (_, trace_val) =
                                build_trace_bytes(from, to, &input, cand, &report)?;
                            if let Some(obj) = report.as_object_mut() {
                                obj.insert("element_trace".to_owned(), trace_val);
                            }
                        }
                        Ok((report, 0))
                    }
                }
            }
        }
        ((None, None, None, None), (Some(input), Some(launch)), (None, None), None) => {
            stack_review(
                &input(stack::MAX_INPUT)?,
                &launch(workload::MAX_INPUT_BYTES)?,
            )
        }
        ((None, None, None, None), (None, None), (Some(plan), observations), None) => {
            rollout_review(plan(rollout::MAX_INPUT_BYTES), || {
                observations.map(|read| read(rollout::MAX_INPUT_BYTES))
            })
        }
        ((from, None, None, None), (None, None), (None, observations), Some(manifest)) => {
            let fmt = from.unwrap_or("compose");
            manifest_rollout_review(fmt, manifest(workload_spec::MAX_SPEC_INPUT_BYTES), || {
                observations.map(|read| read(rollout::MAX_INPUT_BYTES))
            })
        }
        _ => Err(invalid()),
    }
}
