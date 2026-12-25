<!-- SPDX-License-Identifier: Apache-2.0 -->
# Integrate ReGen into third-party tooling

Engineering platforms, editors, and compliance pipelines spend outsized maintenance effort writing brittle one-off importers and exporters while users stay locked behind proprietary vendor file formats. ReGen gives third-party tools a single offline transformation layer across 40 compiled format profiles — with byte-offset refusals, measured loss disclosures, byte-reversible surgical edits, deterministic CritX CERT policy derivation, and zero network dependencies.

Rather than maintaining separate pairwise converters between every customer or supplier format, your application keeps one open internal representation and delegates boundary import, export, round-trip verification, and trace generation to ReGen. For low-level host and package invariants, see [Agents: architecture and integration](agents/architecture.md).

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "third-party-integration",
  "title": "Third-party integration and format relief",
  "description": "Select an integration seam to see what your application owns and what ReGen guarantees; open Canonical application model to trace proprietary format migration.",
  "root": "seams",
  "views": [
    {
      "id": "seams",
      "title": "Three integration seams for third-party applications",
      "description": "Your application owns authentication, storage, and user confirmation; ReGen transforms supplied bytes deterministically and returns structured records.",
      "layout": {
        "kind": "architecture",
        "direction": "right",
        "groups": [
          {"id": "host", "label": "Third-party host"},
          {"id": "seam", "label": "Integration seam"},
          {"id": "out", "label": "Open outputs and proofs"}
        ]
      },
      "size": "fit",
      "nodes": [
        {
          "id": "app",
          "label": "Application host",
          "technical": "UI, auth, workspace custody",
          "group": "host",
          "data": {"kind": "component", "role": "boundary"},
          "description": "Owns user permissions, root authorization, network transport, and domain state transitions."
        },
        {
          "id": "rust",
          "label": "Embedded Rust crates",
          "technical": "regen-core, regen-formats, regen-build",
          "group": "seam",
          "focal": true,
          "data": {"kind": "component", "role": "backend"},
          "description": "In-process parsing, checked conversion, surgical byte-span edits, and staged directory installation under explicit Limits."
        },
        {
          "id": "cli",
          "label": "Pinned CLI worker",
          "technical": "regen convert, measure, trace, edit",
          "group": "seam",
          "data": {"kind": "component", "role": "backend"},
          "description": "Language-neutral subprocess seam for Python, TypeScript, JVM, Go, or .NET hosts using JSON capability discovery and stable exit codes."
        },
        {
          "id": "mcp",
          "label": "Local MCP service",
          "technical": "regen mcp --root DIR",
          "group": "seam",
          "data": {"kind": "component", "role": "optional"},
          "description": "Bounded stdio JSON-RPC tools for IDE extensions, review bots, and desktop engineering assistants."
        },
        {
          "id": "canonical",
          "label": "Canonical application model",
          "technical": "40 profiles + custom adapters",
          "group": "out",
          "child": "proprietary",
          "data": {"kind": "component", "role": "store"},
          "description": "Open, Git-diffable files across structured data, markup, requirements, SQL dumps, ten deployment stacks, Foundation records, and CritX CERT artifacts. Open to see proprietary format relief."
        },
        {
          "id": "receipts",
          "label": "Metrics, traces and undo",
          "technical": "regen.transformation-metrics/2",
          "group": "out",
          "data": {"kind": "component", "role": "input"},
          "description": "Per-element byte spans, explicit refusal codes, round-trip verdicts, and salted PII-redactable surgical edit vaults."
        }
      ],
      "edges": [
        {"id": "app-rust", "from": "app", "to": "rust", "label": "IN-PROCESS"},
        {"id": "app-cli", "from": "app", "to": "cli", "label": "SUBPROCESS"},
        {"id": "app-mcp", "from": "app", "to": "mcp", "label": "JSON-RPC"},
        {"id": "rust-can", "from": "rust", "to": "canonical"},
        {"id": "cli-can", "from": "cli", "to": "canonical"},
        {"id": "mcp-can", "from": "mcp", "to": "canonical"},
        {"id": "rust-rec", "from": "rust", "to": "receipts"},
        {"id": "cli-rec", "from": "cli", "to": "receipts"}
      ]
    },
    {
      "id": "proprietary",
      "title": "Escape proprietary format lock-in safely",
      "description": "Wrap a proprietary export once, measure what crosses the boundary, work in open files, and keep exporting partner deliverables on demand.",
      "layout": {
        "kind": "architecture",
        "direction": "right",
        "groups": [
          {"id": "legacy", "label": "Locked source"},
          {"id": "gate", "label": "Measured bridge"},
          {"id": "open", "label": "Open lifecycle"}
        ]
      },
      "size": "fit",
      "nodes": [
        {
          "id": "vendor",
          "label": "Proprietary archive",
          "technical": "vendor XML, DB export, custom DSL",
          "group": "legacy",
          "data": {"kind": "component", "role": "input"},
          "description": "Opaque vendor export or legacy project file that resists line-based review and locks data behind seat licenses."
        },
        {
          "id": "bridge",
          "label": "Edge reader or adapter",
          "technical": "candidate script or OperationProvider",
          "group": "gate",
          "data": {"kind": "component", "role": "boundary"},
          "description": "Translates the proprietary file into one open ReGen hub profile such as json, xml, csv, or reqif."
        },
        {
          "id": "measure",
          "label": "Frozen-set measurement",
          "technical": "regen measure --candidate / --cases",
          "group": "gate",
          "focal": true,
          "data": {"kind": "component", "role": "backend"},
          "description": "Checks every carried, excluded, and refused element against a declared format model and rule table before cutover."
        },
        {
          "id": "repo",
          "label": "Open canonical repository",
          "technical": "Git-tracked specs, configs, docs",
          "group": "open",
          "data": {"kind": "component", "role": "store"},
          "description": "Readable, reviewable files in JSON, TOML, CommonMark, Sphinx-Needs, SysML v2, or Compose."
        },
        {
          "id": "targets",
          "label": "Partner and stack exports",
          "technical": "regen convert --via, regen edit",
          "group": "open",
          "data": {"kind": "component", "role": "optional"},
          "description": "Two-way exchange back to supplier ReqIF, reports, or ten deployment targets, plus surgical in-place edits when partners require original formatting."
        }
      ],
      "edges": [
        {"id": "v-b", "from": "vendor", "to": "bridge", "label": "EXTRACT"},
        {"id": "b-m", "from": "bridge", "to": "measure", "label": "AUDIT LOSS"},
        {"id": "m-r", "from": "measure", "to": "repo", "label": "ADMIT"},
        {"id": "r-t", "from": "repo", "to": "targets", "label": "BOTH WAYS"}
      ]
    }
  ]
}
```

## Choose an integration seam

Match the integration surface to your host language, latency budget, and packaging model. Every seam executes the same deterministic readers, writers, refusal codes, and measurement rules.

| Seam | Best fit | Entry point | What your tool receives |
| --- | --- | --- | --- |
| Embedded Rust libraries | Native Rust desktop apps, backend services, and custom build pipelines | [`regen-core`](../crates/regen-core/README.md), [`regen-formats`](../crates/regen-formats/README.md), [`regen-build`](../crates/regen-build/README.md), [`regen-render`](../crates/regen-render/README.md) | Zero-copy source spans, exact decimal tokens, typed refusal diagnostics, and staged `HostRoot` installations (`Rust 1.98.1+`) |
| Pinned CLI subprocess | Python, TypeScript, Go, JVM, C++, or .NET tools and CI plugins | `regen capabilities`, `regen convert`, `regen edit`, `regen measure`, `regen trace` | Dedicated output directories, optional `regen-summary.json` or `regen-evidence.zip`, and stable exit codes (`0`, `2`, `3`, `4`) |
| Local MCP server | IDE plugins, code-review assistants, and interactive workbenches | `regen mcp --root DIR` ([MCP contract](agents/mcp.md)) | Bounded stdio JSON-RPC responses matching the CLI schemas without shell quoting |
| Custom format adapter | Domain tools bridging a proprietary or internal format into ReGen's hub routes | `OperationProvider` or `regen.local-executable/2` ([Adapters](adapters.md)) | Full participation in ReGen rule tables, candidate measurements, and multi-hop `--via` chains |

Discover the formats, direct conversions, and multi-hop chains available in a bundled `regen` binary at startup rather than hardcoding format matrices in your UI:

```sh
regen capabilities --select formats --select conversions --select chains
```

Your import and export menus can populate supported targets directly from that JSON record and grey out routes whose required [feature flags](features.md) were omitted from a minimal build.

<details>
<summary>Embed source-bound parsing and staged installation in Rust</summary>

Select only the format features your application needs with `default-features = false` ([Crates: purpose, design and use](crates.md)). Parse inputs under explicit `Limits` so untrusted files cannot exhaust host memory, keep exact decimal digits without rounding through 64-bit floats, and install outputs into a dedicated directory under an authorized `HostRoot`:

```rust
use regen_build::host::HostRoot;
use regen_core::contracts::Limits;
use regen_formats::json::Document;
use std::path::Path;

fn inspect_workspace_input(root: &Path, relative_input: &str) -> regen_core::Result<usize> {
    let limits = Limits::bounded();
    let host = HostRoot::authorize(root)?;
    let raw = host.capture(relative_input, limits.memory_bytes / 8)?;
    let doc = Document::parse(&raw, &limits)?;
    Ok(doc.as_bytes().len())
}
```

See [`crates/regen-build/examples/offline.rs`](../crates/regen-build/examples/offline.rs) for a complete explicit-root consumer that evaluates a provider and inspects `InstallObservation`.

</details>

## Build an import and export pipeline

A third-party tool rarely wants to invent its own parsers for ReqIF, SysML v2, Sphinx-Needs, Docutils RST, AsciiDoc, SQL dumps, and ten deployment stacks. Treating ReGen as your boundary engine collapses `N × M` format maintenance into three predictable operations.

1. **Import external files into your canonical model with actionable refusals.** Run `regen convert` (or a declared `--via` chain) from the user's selected [format profile](formats.md) into the profile your application stores natively, such as `json`, `toml`, `rst-needs`, or `compose`. When an incoming file contains an unrepresentable construct — such as a `null` targeting TOML (`json_toml_null`), an unpinned `:latest` container image in strict workload review, or an integer outside a target's range — ReGen exits without writing partial files and reports the refusal code and source byte offset so your UI can highlight the exact line.
2. **Export to partner ecosystems with optional proof records.** Project your internal state out to customer or regulator formats on demand, adding `--evidence summary` for digest receipts or running `regen trace` ([Trace a result to its source](trace.md)) when downstream reviewers need byte-span lineage from an exported ReqIF requirement or Kubernetes manifest back to your source record.
3. **Patch customer files surgically when full reformatting is unacceptable.** When a tool must update fields inside a user-authored TOML, YAML, JSON, or CritX Foundation file without disturbing comments, key order, or surrounding whitespace, invoke `regen edit apply` ([Edit and restore a file](convert.md#edit-and-restore-a-file)). ReGen splices only the targeted UTF-8 spans, stores sensitive preimages in a local `0600` vault, emits a salted `regen.surgical-edit/1` audit trace that survives PII redaction (`regen edit redact-trace`), and restores the original file byte for byte via `regen edit reverse`.

```sh
# 1. Import a supplier ReqIF package into a JSON requirements view with summary digests
regen convert --from reqif --to json --input supplier.reqif --output imported --evidence summary

# 2. Export an application's Compose workload model to Terraform HCL and verify the round trip
regen convert --from compose --to terraform --input stack.compose.yaml --output tf-export
regen roundtrip --from compose --via terraform --input stack.compose.yaml --output tf-check

# 3. Update a field in place without reformatting comments, keeping byte-exact undo
regen edit apply --format toml --input customer.toml --patch update.json \
  --output patched --vault private-openings
```

## Relieve proprietary format lock-in

Proprietary file formats burden engineering organizations long after a tool stops earning its keep: binary or vendor-specific XML archives block clean Git diffs, require paid seats just to inspect historical specifications, and turn migrations into risky all-or-nothing cutovers where dropped attributes go unnoticed for months.

ReGen lowers the cost and risk of leaving — or coexisting with — a proprietary format by separating extraction from verification:

- **Target one hub profile instead of writing dozens of exporters.** Write a thin extractor (a script, local executable adapter, or compiled `OperationProvider`) from the proprietary export into a single ReGen profile that matches its domain: `reqif` or `json` for requirements, `xml` or `html` for structured documents, `csv` or `jsonl` for tabular records, or `compose` / `json` (`critx.workload-spec/2`) for infrastructure definitions. ReGen immediately connects that single bridge to the rest of the [38-profile support matrix](convert.md#supported-conversions) through direct routes and `--via` chains.
- **Prove what crosses the boundary before retiring the legacy tool.** Declare the proprietary format's element kinds in `regen.format-model/2` and your intended disposition for every kind (`carried`, `excluded`, or `refused`) in `regen.adapter-rules/2` ([Adapters: add a format](adapters.md)). Run `regen measure --candidate` on a single export and `regen measure --cases` across up to 256 representative project archives; ReGen counts every carried value, flags unmapped vendor metadata, and keeps failed or refused files in the denominator ([Metrics: what ReGen counts](metrics.md)).
- **Demote proprietary formats from system of record to edge export.** Once measurement confirms that every domain-relevant field and trace link survives into open, Git-tracked files, teams author and review changes in plain text while using ReGen's bidirectional routes ([Convert and check requirements](requirements.md), [Transform and rebuild deployments](deployment.md)) to generate legacy or partner deliverables whenever a contract still requires them.

## Adopt ReGen step by step

Teams rarely overhaul build pipelines and assurance gates in a single afternoon. ReGen scales incrementally so each adoption stage pays for itself before you add the next:

1. **Day 1 — Standalone conversions and surgical file edits.** Run `regen convert`, `regen normalize`, and `regen edit` locally on existing configuration files, tables, markup, or legacy deployment manifests without restructuring your repository. Byte-offset refusals catch unrepresentable values immediately, and `regen edit` patches or redacts sensitive fields in place while preserving surrounding comments and formatting.
2. **Stage 2 — CI round-trip gates and deterministic policy derivation.** Add `regen roundtrip`, `regen measure`, and `--to cert-policy` to continuous integration so pull requests fail closed on silent field loss, unpinned `:latest` container images (`cert_policy_unpinned_image`), or unmapped requirements (`cert_policy_empty`). Retain `regen-summary.json` or `critx.inventory/1` records alongside build outputs.
3. **Stage 3 — Multi-repository Assurance-Driven Design with Workflow and CERT.** Connect ReGen outputs into `critx-workflow` for staged infrastructure provisioning, requirement-to-plan coverage, and GSN `/2` assurance-case maintenance (`assurance-case` -> `cert-policy`), then run `critx-cert assess` offline against sealed inventories and import `critx.examination/1` results back into ReGen tables or Sphinx-Needs verification records.

## Preserve host and licensing boundaries

ReGen's libraries and CLI are licensed under [Apache-2.0](license.md), allowing commercial and open-source products to embed the crates or bundle a pinned `regen` executable alongside its third-party notices.

Keep custody and decision authority cleanly separated in your integration ([Assumptions of use](assumptions.md#ID-RG-AoU-3)):

- Give every installing ReGen call a dedicated output directory outside your user's source tree so staged replacement never touches authored files.
- Pin a single ReGen version per application release and verify `regen capabilities` or crate feature selections in CI so format behavior never drifts silently on user machines.
- Treat ReGen metrics, round-trip verdicts, and trace files as factual evidence for your application and its users; authentication, workspace permissions, network transfers, and deployment activation remain under your host's control.
