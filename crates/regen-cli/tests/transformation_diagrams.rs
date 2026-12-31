// SPDX-License-Identifier: Apache-2.0
//! End-to-end CLI tests for multi-depth transformation and artifact-structure
//! diagram generation (`regen diagram --from trace|workload|rollout --depth ...`,
//! `regen workload ... --diagram`, and `regen trace ... --diagram`).

#![cfg(all(
    feature = "diagram",
    feature = "workload",
    feature = "toml",
    feature = "reqif",
    feature = "rst",
    feature = "sysml"
))]
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "J-TEST: end-to-end CLI integration tests assert exact diagram structures and JSON fields"
)]

use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

const REPO_ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "regen-transform-diag-{tag}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn root_str(&self) -> &str {
        self.0.to_str().expect("utf8 path")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn regen(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_regen"))
        .args(args)
        .output()
        .expect("run regen binary")
}

fn assert_ok(out: &Output, label: &str) {
    assert_eq!(
        out.status.code(),
        Some(0),
        "{label} failed (code {:?}):\nstdout: {}\nstderr: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

fn read_json(path: &Path) -> Value {
    let bytes = fs::read(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("parse {}: {e}", path.display()))
}

fn assert_book_budgets(book: &Value) {
    assert_eq!(book["format"], "regen.diagram/1");
    let views = book["views"].as_array().expect("views array");
    assert!(
        !views.is_empty() && views.len() <= 32,
        "views={}",
        views.len()
    );
    for view in views {
        let nodes = view["nodes"].as_array().expect("nodes");
        let edges = view["edges"].as_array().expect("edges");
        assert!(
            !nodes.is_empty() && nodes.len() <= 9,
            "view {} nodes={}",
            view["id"],
            nodes.len()
        );
        assert!(
            edges.len() <= 12,
            "view {} edges={}",
            view["id"],
            edges.len()
        );
        let focal_count = nodes
            .iter()
            .filter(|n| n.get("focal").and_then(Value::as_bool) == Some(true))
            .count();
        assert!(focal_count <= 2, "view {} focal={focal_count}", view["id"]);
        for node in nodes {
            let label = node["label"].as_str().expect("node label");
            assert!(
                !label.is_empty() && label.chars().count() <= 80,
                "bad node label len: {label}"
            );
            assert!(
                !label.contains('\u{00B7}'),
                "middle dot in node label: {label}"
            );
        }
        for edge in edges {
            let label = edge["label"].as_str().expect("edge label");
            assert!(
                (!label.is_empty()
                    || matches!(
                        view["layout"]["kind"].as_str(),
                        Some("schedule_network" | "sankey" | "tree")
                    ))
                    && label.chars().count() <= 14,
                "bad edge label len: {label}"
            );
        }
    }
}

#[test]
fn deployment_compose_to_terraform_all_four_depths_and_all_targets() {
    let tmp = TempDir::new("compose-tf");
    let root = tmp.path();
    let compose = fs::read(Path::new(REPO_ROOT).join("examples/deployment/source.compose.yaml"))
        .expect("read compose example");
    fs::write(root.join("compose.yaml"), &compose).expect("write compose");

    // Generate workload receipt + byte-span trace
    let wl = regen(&[
        "workload",
        "--root",
        tmp.root_str(),
        "--from",
        "compose",
        "--to",
        "terraform",
        "--input",
        "compose.yaml",
        "--trace",
        "trace.json",
        "--output",
        "tf-out",
        "--public-data",
        "--ack-projection-only",
        "--json",
    ]);
    assert_ok(&wl, "workload compose -> terraform");
    assert!(root.join("trace.json").is_file());
    assert!(root.join("tf-out/receipt.json").is_file());

    // Render trace at all 4 depths and verify monotonic view expansion
    let mut counts = Vec::new();
    for depth in ["summary", "steps", "structure", "full"] {
        let out_dir = format!("diag-trace-{depth}");
        let res = regen(&[
            "diagram",
            "--root",
            tmp.root_str(),
            "--from",
            "trace",
            "--depth",
            depth,
            "--input",
            "trace.json",
            "--to",
            "regen",
            "--output",
            &out_dir,
            "--json",
        ]);
        assert_ok(&res, &format!("diagram trace {depth}"));
        let book = read_json(&root.join(&out_dir).join("diagram-data.json"));
        assert_book_budgets(&book);
        let exch = read_json(&root.join(&out_dir).join("diagram-exchange.json"));
        assert_eq!(exch["format"], "regen.diagram-exchange/1");
        assert_eq!(exch["source"]["notation"], "trace");
        assert_eq!(exch["source"]["profile"], "regen.element-trace/1");
        assert_eq!(exch["source"]["media_type"], "application/json");
        let views = book["views"].as_array().unwrap();
        counts.push((depth, views.len(), book));
    }

    assert_eq!(counts[0].1, 1, "summary must have exactly 1 view");
    assert!(counts[1].1 > 1, "steps must add per-step views");
    assert!(counts[2].1 > 1, "structure must add per-artifact views");
    assert!(
        counts[3].1 >= counts[1].1 && counts[3].1 >= counts[2].1,
        "full must combine steps, structure, and mapping views: {:?}",
        counts.iter().map(|(d, c, _)| (*d, *c)).collect::<Vec<_>>()
    );

    // Full depth must contain step-, artifact-, and map- views with byte-span references
    let full_views = counts[3].2["views"].as_array().unwrap();
    let ids: Vec<&str> = full_views
        .iter()
        .map(|v| v["id"].as_str().unwrap())
        .collect();
    assert!(ids.iter().any(|id| id.starts_with("step-")), "ids={ids:?}");
    assert!(
        ids.iter().any(|id| id.starts_with("artifact-")),
        "ids={ids:?}"
    );
    assert!(ids.iter().any(|id| id.starts_with("map-")), "ids={ids:?}");
    let full_text = counts[3].2.to_string();
    assert!(
        full_text.contains("bytes ") || full_text.contains(".."),
        "expected UTF-8 byte spans in full-depth diagram"
    );

    // Render standalone workload receipt (--from workload) across all 4 depths
    for depth in ["summary", "steps", "structure", "full"] {
        let out_dir = format!("diag-wl-{depth}");
        let res = regen(&[
            "diagram",
            "--root",
            tmp.root_str(),
            "--from",
            "workload",
            "--depth",
            depth,
            "--input",
            "tf-out/receipt.json",
            "--to",
            "regen",
            "--output",
            &out_dir,
            "--json",
        ]);
        assert_ok(&res, &format!("diagram workload {depth}"));
        let book = read_json(&root.join(&out_dir).join("diagram-data.json"));
        assert_book_budgets(&book);
        let exch = read_json(&root.join(&out_dir).join("diagram-exchange.json"));
        assert_eq!(exch["source"]["profile"], "critx.workload-review/2");
    }

    // Verify all presentation & exchange targets on --from trace
    for (to, expected_file, extra) in [
        ("html", "index.html", None),
        ("svg", "view-1-overview/figure.svg", None),
        ("tikz", "view-1-overview/figure.tex", None),
        ("cetz", "view-1-overview/figure.typ", None),
        ("mermaid", "diagram.mmd", Some("--projection")),
        ("plantuml", "diagram.puml", Some("--projection")),
    ] {
        let out_dir = format!("target-{to}");
        let mut argv = vec![
            "diagram",
            "--root",
            tmp.root_str(),
            "--from",
            "trace",
            "--depth",
            "summary",
            "--input",
            "trace.json",
            "--to",
            to,
            "--output",
            &out_dir,
            "--json",
        ];
        if extra.is_some() {
            argv.push("--projection");
            argv.push("topology");
        }
        let res = regen(&argv);
        assert_ok(&res, &format!("diagram trace --to {to}"));
        assert!(
            root.join(&out_dir).join(expected_file).is_file(),
            "missing {expected_file} for --to {to}"
        );
        assert!(
            root.join(&out_dir).join("diagram-exchange.json").is_file(),
            "missing diagram-exchange.json for --to {to}"
        );
        if to == "svg" {
            let svg = fs::read_to_string(root.join(&out_dir).join(expected_file)).unwrap();
            assert!(svg.contains("<svg"), "expected svg markup");
        }
        if to == "mermaid" {
            let exch = read_json(&root.join(&out_dir).join("diagram-exchange.json"));
            assert_eq!(exch["projection"], "topology");
        }
    }
}

#[test]
fn puppet_to_k8s_one_step_workload_diagram_and_rollout_diagram() {
    let tmp = TempDir::new("puppet-k8s");
    let root = tmp.path();
    let puppet = fs::read(Path::new(REPO_ROOT).join("examples/deployment/source.pp"))
        .expect("read puppet example");
    fs::write(root.join("site.pp"), &puppet).expect("write site.pp");

    // One-step directed workload projection + --diagram NEW_DIR
    let res = regen(&[
        "workload",
        "--root",
        tmp.root_str(),
        "--from",
        "puppet",
        "--to",
        "k8s",
        "--input",
        "site.pp",
        "--diagram",
        "puppet-k8s-diagram",
        "--diagram-depth",
        "full",
        "--public-data",
        "--ack-projection-only",
        "--json",
    ]);
    assert_ok(&res, "workload puppet -> k8s --diagram");
    let report: Value = serde_json::from_slice(&res.stdout).expect("parse workload json");
    assert_eq!(report["format"], "critx.workload-review/2");
    assert_eq!(report["diagram"]["path"], "puppet-k8s-diagram");
    assert_eq!(report["diagram"]["depth"], "full");
    assert!(report["diagram"]["views"].as_u64().unwrap() >= 4);
    assert!(root.join("puppet-k8s-diagram/index.html").is_file());
    assert!(root.join("puppet-k8s-diagram/diagram-data.json").is_file());
    assert!(root.join("puppet-k8s-diagram/regen-diagram.json").is_file());
    let book = read_json(&root.join("puppet-k8s-diagram/diagram-data.json"));
    assert_book_budgets(&book);

    // Multi-service Compose rollout review + one-step --diagram + standalone --from rollout
    let stack = r#"services:
  db:
    image: registry.internal:5000/org/postgres@sha256:1111111111111111111111111111111111111111111111111111111111111111
    ports:
      - "127.0.0.1:5432:5432/tcp"
    healthcheck:
      test: ["CMD", "pg_isready"]
      interval: 10s
      timeout: 3s
      retries: 3
  api:
    image: registry.internal:5000/org/ledger@sha256:2222222222222222222222222222222222222222222222222222222222222222
    ports:
      - "8443:8443/tcp"
    depends_on:
      db:
        condition: service_healthy
"#;
    fs::write(root.join("stack.compose.yaml"), stack).expect("write stack");

    let rollout = regen(&[
        "workload",
        "--root",
        tmp.root_str(),
        "--rollout",
        "stack.compose.yaml",
        "--from",
        "compose",
        "--diagram",
        "rollout-diagram",
        "--diagram-depth",
        "full",
        "--public-data",
        "--ack-projection-only",
        "--json",
    ]);
    assert_ok(&rollout, "workload --rollout --diagram");
    let r_json: Value = serde_json::from_slice(&rollout.stdout).expect("parse rollout json");
    assert_eq!(r_json["format"], "critx.rollout-review/1");
    assert_eq!(r_json["diagram"]["path"], "rollout-diagram");
    assert_eq!(r_json["diagram"]["depth"], "full");
    assert!(root.join("rollout-diagram/index.html").is_file());
    let r_book = read_json(&root.join("rollout-diagram/diagram-data.json"));
    assert_book_budgets(&r_book);

    // Save raw rollout review and test regen diagram --from rollout across all 4 depths
    let raw_rollout = regen(&[
        "workload",
        "--root",
        tmp.root_str(),
        "--rollout",
        "stack.compose.yaml",
        "--from",
        "compose",
        "--public-data",
        "--ack-projection-only",
        "--json",
    ]);
    assert_ok(&raw_rollout, "raw rollout");
    fs::write(root.join("rollout.json"), &raw_rollout.stdout).expect("write rollout.json");
    for depth in ["summary", "steps", "structure", "full"] {
        let out_dir = format!("diag-rollout-{depth}");
        let res = regen(&[
            "diagram",
            "--root",
            tmp.root_str(),
            "--from",
            "rollout",
            "--depth",
            depth,
            "--input",
            "rollout.json",
            "--to",
            "html",
            "--output",
            &out_dir,
            "--json",
        ]);
        assert_ok(&res, &format!("diagram rollout {depth}"));
        assert!(root.join(&out_dir).join("index.html").is_file());
        let exch = read_json(&root.join(&out_dir).join("diagram-exchange.json"));
        assert_eq!(exch["source"]["profile"], "critx.rollout-review/1");
        let book = read_json(&root.join(&out_dir).join("diagram-data.json"));
        assert_book_budgets(&book);
        assert_eq!(
            book["views"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v["layout"]["kind"] == "schedule_network"),
            matches!(depth, "steps" | "full")
        );
    }
}

#[test]
fn document_single_hop_and_multi_hop_trace_diagrams() {
    let tmp = TempDir::new("doc-traces");
    let root = tmp.path();
    let repo = Path::new(REPO_ROOT);

    // 1) Single-hop json -> toml via regen trace --diagram (stdout MUST remain pure trace JSON!)
    let input_json = fs::read(repo.join("examples/transformations/inputs/toml-compatible.json"))
        .expect("read toml-compatible.json");
    fs::write(root.join("doc.json"), &input_json).expect("write doc.json");

    let tr = regen(&[
        "trace",
        "--root",
        tmp.root_str(),
        "--from",
        "json",
        "--to",
        "toml",
        "--input",
        "doc.json",
        "--diagram",
        "json-toml-diag",
        "--diagram-depth",
        "full",
    ]);
    assert_ok(&tr, "trace json -> toml --diagram");
    let trace_doc: Value = serde_json::from_slice(&tr.stdout).expect("stdout must be pure JSON");
    assert_eq!(trace_doc["format"], "regen.element-trace/2");
    assert!(root.join("json-toml-diag/index.html").is_file());
    let jt_book = read_json(&root.join("json-toml-diag/diagram-data.json"));
    assert_book_budgets(&jt_book);

    // 2) Single-hop reqif -> sysml via regen trace -> regen diagram --from trace
    fs::write(
        root.join("lock.reqif"),
        fs::read(repo.join("examples/transformations/inputs/requirements/lock.reqif")).unwrap(),
    )
    .unwrap();
    fs::write(
        root.join("mapping.json"),
        fs::read(repo.join("examples/transformations/inputs/requirements/mapping.json")).unwrap(),
    )
    .unwrap();
    fs::write(
        root.join("loss.json"),
        br#"{"format":"regen.requirements-loss/2","residue":"exclude","text":"reduce","computed":"refuse"}"#,
    )
    .unwrap();
    let req_tr = regen(&[
        "trace",
        "--root",
        tmp.root_str(),
        "--from",
        "reqif",
        "--to",
        "sysml",
        "--input",
        "lock.reqif",
        "--mapping",
        "mapping.json",
        "--loss",
        "loss.json",
    ]);
    assert_ok(&req_tr, "trace reqif -> sysml");
    fs::write(root.join("reqif-sysml-trace.json"), &req_tr.stdout).unwrap();
    for depth in ["summary", "steps", "structure", "full"] {
        let out_dir = format!("reqif-diag-{depth}");
        let res = regen(&[
            "diagram",
            "--root",
            tmp.root_str(),
            "--from",
            "trace",
            "--depth",
            depth,
            "--input",
            "reqif-sysml-trace.json",
            "--to",
            "regen",
            "--output",
            &out_dir,
        ]);
        assert_ok(&res, &format!("diagram reqif->sysml {depth}"));
        let book = read_json(&root.join(&out_dir).join("diagram-data.json"));
        assert_book_budgets(&book);
        let exch = read_json(&root.join(&out_dir).join("diagram-exchange.json"));
        assert_eq!(exch["source"]["profile"], "regen.element-trace/2");
    }

    // 3) Multi-hop chain: rst-needs -> reqif -> sysml via regen trace --steps --diagram
    fs::write(
        root.join("lock.rst"),
        fs::read(repo.join("examples/transformations/inputs/requirements/lock.rst")).unwrap(),
    )
    .unwrap();
    fs::write(
        root.join("ubproject.toml"),
        fs::read(repo.join("examples/transformations/inputs/requirements/ubproject.toml")).unwrap(),
    )
    .unwrap();
    let steps_doc = json!({
        "format": "regen.trace-steps/1",
        "steps": [
            {"from": "rst-needs", "to": "reqif", "input": "lock.rst"},
            {"from": "reqif", "to": "sysml"}
        ]
    });
    fs::write(
        root.join("chain.json"),
        serde_json::to_vec_pretty(&steps_doc).unwrap(),
    )
    .unwrap();

    let chain_tr = regen(&[
        "trace",
        "--root",
        tmp.root_str(),
        "--steps",
        "chain.json",
        "--needs-config",
        "ubproject.toml",
        "--mapping",
        "mapping.json",
        "--loss",
        "loss.json",
        "--diagram",
        "chain-diag",
        "--diagram-depth",
        "full",
    ]);
    assert_ok(
        &chain_tr,
        "trace --steps rst-needs -> reqif -> sysml --diagram",
    );
    let chain_json: Value =
        serde_json::from_slice(&chain_tr.stdout).expect("pure chain trace JSON");
    assert_eq!(chain_json["format"], "regen.element-trace/2");
    assert_eq!(chain_json["steps"].as_array().unwrap().len(), 2);
    assert!(root.join("chain-diag/index.html").is_file());
    let chain_book = read_json(&root.join("chain-diag/diagram-data.json"));
    assert_book_budgets(&chain_book);
    // Overview must show all 3 layers (source, intermediate, target) and both steps
    let ov_nodes = chain_book["views"][0]["nodes"].as_array().unwrap();
    assert!(
        ov_nodes.len() >= 5,
        "expected 3 artifacts + 2 steps, got {}",
        ov_nodes.len()
    );
}

#[test]
fn fail_closed_refusals_and_capabilities_contract() {
    let tmp = TempDir::new("refusals");
    let root = tmp.path();
    fs::write(root.join("bad.json"), b"{\"format\":\"unknown/1\"}").unwrap();
    fs::write(root.join("flow.mmd"), b"flowchart LR\n  A --> B\n").unwrap();
    fs::create_dir_all(root.join("existing-dir")).unwrap();
    let compose = fs::read(Path::new(REPO_ROOT).join("examples/deployment/source.compose.yaml"))
        .expect("read compose");
    fs::write(root.join("compose.yaml"), &compose).unwrap();

    // 1) --depth rejected on --from mermaid
    let bad_from = regen(&[
        "diagram",
        "--root",
        tmp.root_str(),
        "--from",
        "mermaid",
        "--depth",
        "summary",
        "--input",
        "flow.mmd",
        "--output",
        "out-bad-from",
        "--json",
    ]);
    assert_eq!(bad_from.status.code(), Some(2));
    assert!(!root.join("out-bad-from").exists());

    // 2) Unknown --depth value rejected
    let bad_depth = regen(&[
        "diagram",
        "--root",
        tmp.root_str(),
        "--from",
        "trace",
        "--depth",
        "cosmic",
        "--input",
        "bad.json",
        "--output",
        "out-bad-depth",
        "--json",
    ]);
    assert_eq!(bad_depth.status.code(), Some(2));

    // 3) Malformed / wrong-format JSON refused cleanly across all generators
    for from in [
        "trace",
        "workload",
        "rollout",
        "repo-graph",
        "requirements",
        "metrics",
        "measurement",
    ] {
        let out_dir = format!("out-malformed-{from}");
        let res = regen(&[
            "diagram",
            "--root",
            tmp.root_str(),
            "--from",
            from,
            "--input",
            "bad.json",
            "--output",
            &out_dir,
            "--json",
        ]);
        assert_eq!(res.status.code(), Some(2), "from={from} should refuse");
        assert!(!root.join(&out_dir).exists());
    }

    // 4) --diagram-depth without --diagram refused on workload and trace
    let wl_orphan = regen(&[
        "workload",
        "--root",
        tmp.root_str(),
        "--from",
        "compose",
        "--to",
        "k8s",
        "--input",
        "compose.yaml",
        "--diagram-depth",
        "steps",
        "--public-data",
        "--ack-projection-only",
        "--json",
    ]);
    assert_eq!(wl_orphan.status.code(), Some(2));

    let tr_orphan = regen(&[
        "trace",
        "--root",
        tmp.root_str(),
        "--from",
        "json",
        "--to",
        "toml",
        "--input",
        "bad.json",
        "--diagram-depth",
        "steps",
    ]);
    assert_eq!(tr_orphan.status.code(), Some(2));

    // 5) Existing directory refused for --diagram NEW_DIR
    let wl_exists = regen(&[
        "workload",
        "--root",
        tmp.root_str(),
        "--from",
        "compose",
        "--to",
        "k8s",
        "--input",
        "compose.yaml",
        "--diagram",
        "existing-dir",
        "--public-data",
        "--ack-projection-only",
        "--json",
    ]);
    assert_eq!(wl_exists.status.code(), Some(2));

    // 6) Capabilities advertises new sources and depths
    let caps = regen(&["capabilities"]);
    assert_ok(&caps, "capabilities");
    let caps_json: Value = serde_json::from_slice(&caps.stdout).unwrap();
    let diag_op = caps_json["operations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|op| op["id"] == "regen.diagram")
        .expect("regen.diagram operation");
    let sources: Vec<&str> = diag_op["sources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    for expected in [
        "regen",
        "mermaid",
        "plantuml",
        "trace",
        "workload",
        "rollout",
        "repo-graph",
        "requirements",
        "metrics",
        "measurement",
    ] {
        assert!(sources.contains(&expected), "missing source {expected}");
    }
    assert_eq!(
        diag_op["exchange_projections"],
        json!([
            "portable-graph",
            "flowchart",
            "flat-state-machine",
            "uml-class",
            "sequence",
            "er-diagram",
            "sankey"
        ])
    );
    let depths: Vec<&str> = diag_op["depths"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(depths, vec!["summary", "steps", "structure", "full"]);
}

#[test]
fn repo_graph_multi_depth_diagrams_project_critx_and_regen_graphs() {
    let tmp = TempDir::new("repo-graph-diagrams");
    let root = tmp.path();

    let critx_repo_graph = serde_json::json!({
        "format": "critx.repo-graph/1",
        "title": "ReGen Deterministic Engine",
        "subsystems": [
            {"id": "core", "label": "Core Contracts", "description": "Bounded contracts, SHA-256 and graphs."},
            {"id": "formats", "label": "Format Adapters", "description": "30 deterministic two-way format profiles."},
            {"id": "cli", "label": "CLI and MCP", "description": "Command-line and MCP execution surfaces."}
        ],
        "packages": [
            {
                "id": "regen-core",
                "label": "regen-core",
                "subsystem": "core",
                "kind": "core-lib",
                "path": "crates/regen-core",
                "modules": ["contracts", "graph", "evidence"],
                "tests": ["graph_validation"],
                "requirements": ["REQ-CORE-01"],
                "gsn": ["G2"]
            },
            {
                "id": "regen-formats",
                "label": "regen-formats",
                "subsystem": "formats",
                "kind": "lib",
                "path": "crates/regen-formats",
                "modules": ["route", "asciidoc", "frontmatter", "workload_spec"],
                "contracts": ["conversion.schema.json"],
                "symbols": ["Profile", "Route", "Chain"],
                "tests": ["all_deployment_profiles_normalize_and_convert_bidirectionally"],
                "requirements": ["REQ-FMT-30"],
                "gsn": ["G3", "G26"]
            },
            {
                "id": "regen-cli",
                "label": "regen-cli",
                "subsystem": "cli",
                "kind": "cli-bin",
                "path": "crates/regen-cli",
                "modules": ["format_cli", "diagram_cli", "capabilities"],
                "tests": ["the_record_is_what_the_build_does"],
                "gsn": ["G24", "G26"]
            }
        ],
        "workflows": [
            {"id": "fmt-test", "label": "Format Verification", "command": "cargo test -p regen-formats"},
            {"id": "guide-check", "label": "Guide Closure", "command": "scripts/check_guide_pages.py"}
        ],
        "edges": [
            {"from": "regen-cli", "to": "regen-formats", "relation": "depends", "description": "CLI dispatches format routes and chains."},
            {"from": "regen-formats", "to": "regen-core", "relation": "depends", "description": "Adapters enforce core budgets and contracts."}
        ],
        "annotations": [
            {"target": "regen-formats", "boundary": "offline-pure", "author": "human-architect", "note": "Zero live cluster or network side-effects."}
        ]
    });
    fs::write(
        root.join("repo-graph.json"),
        serde_json::to_vec_pretty(&critx_repo_graph).unwrap(),
    )
    .unwrap();

    let mut view_counts = Vec::new();
    for depth in ["summary", "steps", "structure", "full"] {
        let out_dir = format!("repo-diag-{depth}");
        let res = regen(&[
            "diagram",
            "--root",
            tmp.root_str(),
            "--from",
            "repo-graph",
            "--depth",
            depth,
            "--input",
            "repo-graph.json",
            "--output",
            &out_dir,
            "--json",
        ]);
        assert_ok(&res, &format!("repo-graph html {depth}"));
        assert!(root.join(format!("{out_dir}/index.html")).is_file());
        let exch = read_json(&root.join(format!("{out_dir}/diagram-exchange.json")));
        assert_eq!(exch["source"]["profile"], "critx.repo-graph/1");
        let book = read_json(&root.join(format!("{out_dir}/diagram-data.json")));
        let views = book["views"].as_array().unwrap();
        for v in views {
            assert!(v["nodes"].as_array().unwrap().len() <= 9);
            assert!(v["edges"].as_array().unwrap().len() <= 12);
        }
        view_counts.push(views.len());
    }
    assert_eq!(view_counts[0], 1, "summary has single root view");
    assert!(view_counts[1] >= 2, "steps adds workflow view");
    assert!(
        view_counts[2] >= 3,
        "structure adds per-package module views"
    );
    assert!(
        view_counts[3] > view_counts[2],
        "full adds symbol/test/GSN binding views"
    );

    // Also verify SVG and Mermaid topology export from repo-graph, plus regen.graph/1 input.
    let svg_res = regen(&[
        "diagram",
        "--root",
        tmp.root_str(),
        "--from",
        "repo-graph",
        "--depth",
        "summary",
        "--to",
        "svg",
        "--input",
        "repo-graph.json",
        "--output",
        "repo-svg",
        "--json",
    ]);
    assert_ok(&svg_res, "repo-graph svg");
    assert!(root.join("repo-svg/view-1-overview/figure.svg").is_file());

    let digest = "0000000000000000000000000000000000000000000000000000000000000000";
    let unknown = serde_json::json!({
        "availability": "unknown",
        "binding": null,
        "detail": "Static repository overview"
    });
    let regen_graph = serde_json::json!({
        "format": "regen.graph/1",
        "id": "regen-repo",
        "title": "ReGen Crate Graph",
        "layer": "capability",
        "nodes": [
            {
                "id": "core",
                "label": "regen-core",
                "availability": "available",
                "subject": {"kind": "capability", "profile": {"id": "regen-core", "version": "2.2.0", "sha256": digest}}
            },
            {
                "id": "formats",
                "label": "regen-formats",
                "availability": "available",
                "subject": {"kind": "capability", "profile": {"id": "regen-formats", "version": "2.2.0", "sha256": digest}}
            }
        ],
        "edges": [
            {
                "id": "e1",
                "relation": "derivation",
                "from": "formats",
                "from_port": "in",
                "to": "core",
                "to_port": "out",
                "prerequisites": [],
                "transformation": {
                    "id": "dep-formats-core",
                    "operation": {"id": "depends", "version": "1.0.0", "sha256": digest},
                    "profile": {"id": "crate-dep", "version": "1.0.0", "sha256": digest},
                    "resources": [],
                    "declared_losses": [],
                    "inverse": unknown,
                    "comparator": unknown,
                    "qualification": unknown
                },
                "evidence": []
            }
        ]
    });
    fs::write(
        root.join("regen-graph.json"),
        serde_json::to_vec_pretty(&regen_graph).unwrap(),
    )
    .unwrap();
    let rg_res = regen(&[
        "diagram",
        "--root",
        tmp.root_str(),
        "--from",
        "repo-graph",
        "--depth",
        "full",
        "--input",
        "regen-graph.json",
        "--output",
        "regen-graph-diag",
        "--json",
    ]);
    assert_ok(&rg_res, "regen.graph/1 -> repo-graph full");
    let rg_exch = read_json(&root.join("regen-graph-diag/diagram-exchange.json"));
    assert_eq!(rg_exch["source"]["profile"], "regen.graph/1");
    let rg_book = read_json(&root.join("regen-graph-diag/diagram-data.json"));
    assert_book_budgets(&rg_book);
}

fn canonical_graph() -> Value {
    let mut nodes = vec![
        json!({"kind":"contract","id":"contract:lib/api.json","label":"API","package":"lib","path":"lib/api.json"}),
        json!({"kind":"gsn_goal","id":"gsn-goal:G1","label":"G1","summary":"Correct totals"}),
        json!({"kind":"gsn_solution","id":"gsn-solution:Sn1","label":"Sn1","path":"lib/test.rs"}),
    ];
    let mut edges = Vec::new();
    for i in 0..1024 {
        let path = format!("lib/src/m{i:04}.rs");
        nodes.push(json!({"kind":"module","id":format!("mod:{path}"),"label":format!("Module {i}"),
            "path":path,"package":"lib","symbols":[{"name":format!("sum_{i}"),"kind":"fn","line":2}]}));
        if i > 0 {
            edges.push(
                json!({"from":format!("mod:{path}"),"to":"mod:lib/src/m0000.rs","kind":"imports"}),
            );
        }
    }
    nodes.extend([
        json!({"kind":"module","id":"mod:ui/main.rs","path":"ui/main.rs","label":"Main","package":"ui"}),
        json!({"kind":"package","id":"pkg:lib","label":"Arithmetic","path":"lib/Cargo.toml","package":"lib"}),
        json!({"kind":"package","id":"pkg:ui","label":"Console","path":"ui/Cargo.toml","package":"ui"}),
        json!({"kind":"requirement","id":"req:R1","label":"R1","summary":"Add every term"}),
        json!({"kind":"subsystem","id":"subsystem:engine","label":"Engine"}),
        json!({"kind":"subsystem","id":"subsystem:front","label":"Interface"}),
        json!({"kind":"test","id":"test:lib/test.rs#totals","label":"totals","package":"lib"}),
    ]);
    edges.extend([
        json!({"from":"mod:lib/src/m0000.rs","to":"req:R1","kind":"implements_requirement"}),
        json!({"from":"test:lib/test.rs#totals","to":"req:R1","kind":"verifies_requirement"}),
        json!({"from":"gsn-solution:Sn1","to":"gsn-goal:G1","kind":"evidences_goal"}),
        json!({"from":"pkg:lib","to":"mod:lib/src/m0000.rs","kind":"contains"}),
        json!({"from":"pkg:ui","to":"pkg:lib","kind":"depends_on"}),
        json!({"from":"pkg:ui","to":"req:R1","kind":"forged_link"}),
    ]);
    for (i, edge) in edges.iter_mut().enumerate() {
        edge["id"] = json!(format!("e{i}"));
    }
    json!({"format":"critx.repo-graph/1","workspace_name":"Ledger workspace","nodes":nodes,"edges":edges,
        "subsystems":[{"id":"engine","title":"Engine","members":["pkg:lib"]},
                      {"id":"front","title":"Interface","members":["ui/"]}],
        "annotations":[{"target_id":"pkg:lib","author":"human","status":"stale","summary":"Audit sums","invariants":["No overflow"]}]})
}

fn assert_repo_book(book: &Value) {
    use std::collections::{BTreeMap, BTreeSet};
    assert_book_budgets(book);
    let views = book["views"].as_array().unwrap();
    let by_id: BTreeMap<_, _> = views
        .iter()
        .map(|v| (v["id"].as_str().unwrap(), v))
        .collect();
    let mut todo = vec![book["root"].as_str().unwrap()];
    let mut visited = BTreeSet::new();
    while let Some(id) = todo.pop() {
        if !visited.insert(id) {
            continue;
        }
        let v = by_id.get(id).expect("child must resolve");
        assert!(v["layout"]["groups"].as_array().unwrap().len() <= 3);
        for n in v["nodes"].as_array().unwrap() {
            if let Some(child) = n["child"].as_str() {
                todo.push(child);
            }
            if !id.starts_with("bind-") {
                assert!(
                    !matches!(n["label"].as_str(), Some("G1" | "Sn1")),
                    "{id}: {n}"
                );
                assert!(
                    !n["technical"].as_str().unwrap().starts_with("gsn"),
                    "{id}: {n}"
                );
            }
        }
    }
    assert_eq!(visited.len(), views.len(), "orphan or duplicate views");
}

fn repo_diagram(tmp: &TempDir, depth: &str, capacity: &str) -> Output {
    regen(&[
        "diagram",
        "--root",
        tmp.root_str(),
        "--from",
        "repo-graph",
        "--depth",
        depth,
        "--input",
        "input.json",
        "--to",
        "regen",
        "--output",
        "book",
        "--capacity",
        capacity,
        "--json",
    ])
}

#[test]
fn canonical_repository_classifies_every_kind_before_selecting_reachable_views() {
    let tmp = TempDir::new("canonical-graph");
    let graph = canonical_graph();
    let render = |graph: &Value, depth: &str| {
        fs::write(
            tmp.path().join("input.json"),
            serde_json::to_vec(graph).unwrap(),
        )
        .unwrap();
        assert_ok(&repo_diagram(&tmp, depth, "bounded"), depth);
        read_json(&tmp.path().join("book/diagram-data.json"))
    };
    for depth in ["summary", "steps", "structure", "full"] {
        let book = render(&graph, depth);
        assert_repo_book(&book);
        assert_eq!(book["title"], "Ledger workspace");
        let views = book["views"].as_array().unwrap();
        let overview = &views[0];
        let packages: Vec<_> = overview["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|n| n["id"].as_str().unwrap().starts_with("pkg-"))
            .collect();
        assert_eq!(packages.len(), 2);
        for (package, label, group) in [
            (packages[0], "Arithmetic", "Engine"),
            (packages[1], "Console", "Interface"),
        ] {
            assert_eq!(package["label"], label);
            assert!(
                overview["layout"]["groups"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|g| g["id"] == package["group"] && g["label"] == group)
            );
        }
        let desc = packages[0]["description"].as_str().unwrap();
        for note in ["Audit sums", "stale", "No overflow"] {
            assert!(desc.contains(note), "{desc}");
        }
        assert!(
            overview["edges"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["from"] == packages[1]["id"]
                    && e["to"] == packages[0]["id"]
                    && e["label"] == "depends_on")
        );
        assert_eq!(
            views.iter().any(|v| v["id"] == "steps-workflow"),
            matches!(depth, "steps" | "full")
        );
        assert_eq!(views.len() == 1, depth == "summary");
        if matches!(depth, "structure" | "full") {
            let structure = views
                .iter()
                .find(|v| v["id"] == packages[0]["child"])
                .unwrap();
            assert!(structure["id"].as_str().unwrap().starts_with("struct-"));
            let nodes = structure["nodes"].as_array().unwrap();
            for label in ["API", "Module 0"] {
                assert!(nodes.iter().any(|n| n["label"] == label));
            }
            if depth == "full" {
                let bindings = views.iter().find(|v| v["id"] == nodes[0]["child"]).unwrap();
                assert!(bindings["id"].as_str().unwrap().starts_with("bind-"));
                for label in ["sum_0", "totals"] {
                    assert!(
                        bindings["nodes"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|n| n["label"] == label)
                    );
                }
                let notes = views
                    .iter()
                    .map(|view| view["notes"].to_string())
                    .collect::<String>();
                for reference in [
                    "mod:lib/src/m0000.rs implements_requirement req:R1",
                    "test:lib/test.rs#totals verifies_requirement req:R1",
                    "pkg:ui declared_link req:R1",
                ] {
                    assert!(notes.contains(reference), "{reference}");
                }
                for label in ["G1", "Sn1", "R1"] {
                    assert!(views.iter().any(|v| {
                        v["id"].as_str().unwrap().starts_with("bind-")
                            && v["nodes"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .any(|n| n["label"] == label)
                    }));
                }
            }
        }
        let mut reversed = graph.clone();
        for key in ["nodes", "edges"] {
            reversed[key].as_array_mut().unwrap().reverse();
        }
        assert_eq!(render(&reversed, depth), book);
    }
    let mut large = graph;
    for i in 0..40 {
        large["nodes"].as_array_mut().unwrap().extend([
            json!({"id":format!("pkg:extra{i}"),"kind":"package","package":format!("extra{i}")}),
            json!({"id":format!("mod:extra{i}"),"kind":"module","package":format!("extra{i}"),"symbols":["work"]})
        ]);
    }
    // Fill every overview slot with earlier dependency pairs unless the
    // selector reserves owners of the only test and requirement first.
    for i in 1..40 {
        large["edges"].as_array_mut().unwrap().push(json!({
            "from":format!("pkg:extra{i}"),"to":format!("pkg:extra{}",i-1),"kind":"depends_on"
        }));
    }
    for node in large["nodes"].as_array_mut().unwrap() {
        if node["kind"] == "requirement" {
            node["package"] = json!("extra39");
        }
    }
    let book = render(&large, "full");
    assert_repo_book(&book);
    for label in ["R1", "totals", "Sn1", "G1"] {
        assert!(
            book["views"].as_array().unwrap().iter().any(|v| v["id"]
                .as_str()
                .unwrap()
                .starts_with("bind-")
                && v["nodes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|n| n["label"] == label)),
            "missing {label}"
        );
    }
    assert!(
        book["views"][0]["edges"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["label"] == "depends_on")
    );
}

#[test]
fn repository_refuses_empty_or_malformed_inputs_at_every_depth() {
    let tmp = TempDir::new("repo-invalid");
    for bytes in [
        "",
        "{",
        "{}",
        r#"{"format":"critx.repo-graph/1","nodes":[],"edges":[]}"#,
        r#"{"format":"critx.repo-graph/1","nodes":[{}]}"#,
        r#"{"format":"critx.repo-graph/1","nodes":"wrong"}"#,
        r#"{"format":"critx.repo-graph/1","nodes":[{"id":"pkg:a","kind":"package"}],"edges":[{}]}"#,
    ] {
        fs::write(tmp.path().join("input.json"), bytes).unwrap();
        for depth in ["summary", "steps", "structure", "full"] {
            let result = repo_diagram(&tmp, depth, "bounded");
            assert_eq!(result.status.code(), Some(2), "{depth}: {bytes}");
            assert!(!tmp.path().join("book").exists());
        }
    }
}

#[test]
fn generated_source_capacity_is_inclusive_and_large_admits_more() {
    let tmp = TempDir::new("diagram-capacity");
    let mut bytes =
        br#"{"format":"critx.repo-graph/1","nodes":[{"id":"pkg:p","kind":"package"}]}"#.to_vec();
    let cap = 4 << 20;
    for size in [cap - 1, cap, cap + 1] {
        bytes.resize(size, b' ');
        fs::write(tmp.path().join("input.json"), &bytes).unwrap();
        let result = repo_diagram(&tmp, "summary", "bounded");
        if size <= cap {
            assert_ok(&result, "bounded");
            continue;
        }
        assert_eq!(result.status.code(), Some(5));
        let failure: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(
            failure["limit"],
            json!({"budget":"diagram_input_bytes","observed":size,"ceiling":cap})
        );
        assert!(
            failure["next"]["message"]
                .as_str()
                .unwrap()
                .contains("--capacity large")
        );
        assert_ok(&repo_diagram(&tmp, "summary", "large"), "large");
    }
}

#[test]
fn bound_diagram_sources_produce_native_books_and_exchange_reports() {
    let tmp = TempDir::new("source-books");
    let fixtures = Path::new(REPO_ROOT);
    let declaration = include_str!("../../regen-formats/tests/fixtures/foundation.jsonl")
        .lines()
        .find(|line| line.contains("\"critx.instrumentation-equivalence/1\""))
        .unwrap();
    for (from, profile, kind, source) in [
        (
            "requirements",
            "regen.requirement-set/1",
            "requirement_traceability",
            fs::read(fixtures.join("examples/specification/entries-set.json")).unwrap(),
        ),
        (
            "metrics",
            "regen.transformation-metrics/2",
            "sankey",
            fs::read(
                fixtures.join("examples/transformations/showcases/csv/forward/regen-metrics.json"),
            )
            .unwrap(),
        ),
        (
            "measurement",
            "critx.instrumentation-equivalence/1",
            "timing_diagram",
            declaration.as_bytes().to_vec(),
        ),
    ] {
        fs::write(tmp.path().join("input.json"), source).unwrap();
        let result = regen(&[
            "diagram",
            "--root",
            tmp.root_str(),
            "--from",
            from,
            "--to",
            "regen",
            "--depth",
            "full",
            "--input",
            "input.json",
            "--output",
            from,
            "--json",
        ]);
        assert_ok(&result, from);
        let book = read_json(&tmp.path().join(from).join("diagram-data.json"));
        assert_book_budgets(&book);
        assert_eq!(book["views"][0]["layout"]["kind"], kind);
        let report = read_json(&tmp.path().join(from).join("diagram-exchange.json"));
        assert_eq!(report["source"]["profile"], profile);
        assert_eq!(report["projection"], "book");
    }
}

#[test]
fn text_projections_report_spans_and_never_implicitly_flatten_sankey() {
    let tmp = TempDir::new("typed-exchange");
    for (name, target, text) in [
        (
            "sequence",
            "plantuml",
            "sequenceDiagram\nactor A as André\nA->>B: start\n",
        ),
        (
            "er-diagram",
            "plantuml",
            "erDiagram\nA { int id PK }\nB { int a_id FK }\nA ||--o{ B : owns\n",
        ),
        ("sankey", "mermaid", "sankey-beta\nSource,Queue,3.0\n"),
    ] {
        fs::write(tmp.path().join("input.mmd"), text).unwrap();
        let run = |to: &str, extra: &[&str]| {
            let mut args = vec![
                "diagram",
                "--root",
                tmp.root_str(),
                "--from",
                "mermaid",
                "--input",
                "input.mmd",
                "--output",
                name,
                "--to",
                to,
                "--json",
            ];
            args.extend_from_slice(extra);
            regen(&args)
        };
        assert_ok(&run(target, &[]), name);
        let report = tmp.path().join(name).join("diagram-exchange.json");
        let trace = read_json(&report);
        assert_eq!(trace["projection"], name);
        for side in ["source", "target"] {
            assert_eq!(trace[side]["origins"].as_array().unwrap().len(), 3);
        }
        if name == "sankey" {
            let result = run("plantuml", &[]);
            assert_eq!(result.status.code(), Some(3));
            assert_eq!(read_json(&report), trace);
            assert_ok(
                &run("plantuml", &["--projection", "topology"]),
                "explicit Sankey topology",
            );
            assert_eq!(read_json(&report)["projection"], "topology");
        }
    }
}

#[test]
fn repository_graph_v2_accepts_both_bubble_spellings_and_preserves_a_checked_book() {
    let dir = TempDir::new("repository-v2");
    let graph: Value = serde_json::from_slice(include_bytes!(
        "../../regen-formats/tests/fixtures/repo-graph.json"
    ))
    .unwrap();
    let overlay: Value = serde_json::from_slice(include_bytes!(
        "../../regen-formats/tests/fixtures/repo-graph-overlay.json"
    ))
    .unwrap();
    let mut joined = json!({"repo_graph":graph,"repo_graph_overlay":overlay});
    let source = dir.path().join("joined.json");
    fs::write(&source, serde_json::to_vec(&joined).unwrap()).unwrap();
    let render = |layout| {
        regen(&[
            "diagram",
            "--root",
            dir.root_str(),
            "--from",
            "repo-graph",
            "--layout",
            layout,
            "--input",
            "joined.json",
            "--depth",
            "full",
            "--output",
            "book",
            "--json",
        ])
    };
    let book = dir.path().join("book/diagram-data.json");
    let exchange = dir.path().join("book/diagram-exchange.json");
    for layout in ["architecture", "bubble", "bubble_graph"] {
        assert_ok(&render(layout), layout);
        assert_eq!(
            read_json(&exchange)["source"]["profile"],
            "critx.repo-graph/2"
        );
        let data = read_json(&book);
        assert_eq!(
            data["views"][0]["layout"]["kind"],
            if layout == "architecture" {
                "architecture"
            } else {
                "bubble_graph"
            }
        );
        assert!(data["views"].as_array().unwrap().iter().any(|view| {
            view["edges"]
                .as_array()
                .is_some_and(|edges| edges.iter().any(|edge| edge["label"] == "ReadsInput"))
        }));
    }
    let before = fs::read(&book).unwrap();
    joined["repo_graph_overlay"]["authority_boundary"]["release_authorized"] = json!(true);
    fs::write(&source, serde_json::to_vec(&joined).unwrap()).unwrap();
    assert!(!render("bubble").status.success());
    assert_eq!(fs::read(book).unwrap(), before);
}
