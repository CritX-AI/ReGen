<!-- SPDX-License-Identifier: Apache-2.0 -->
# Integrate ReGen into third-party tooling

Third-party tools embed ReGen as an offline boundary layer across 40 compiled format profiles, separating deterministic format conversion from verification of the result. Your application selects the source and target profiles, expected values, acceptable losses, and installation directory, and can [measure a custom adapter](adapters.md) for private formats before registering any code. See [Agents: architecture and integration](agents/architecture.md) for the host and package contracts.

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
          "technical": "Built-in profiles and custom adapters",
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
          "description": "Compares the supplied files and declared elements. An independent reference can reveal omissions in the adapter’s own account."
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
          "description": "Use a checked writer for the receiving profile. Select a separate inverse when the original must be recoverable."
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

Choose the interface that fits your host. Feature selection, limits and execution rights differ by interface.

| Seam | Best fit | Entry point | What your tool receives |
| --- | --- | --- | --- |
| Embedded Rust libraries | Native Rust desktop apps, backend services, and custom build pipelines | [`regen-core`](../crates/regen-core/README.md), [`regen-formats`](../crates/regen-formats/README.md), [`regen-build`](../crates/regen-build/README.md), [`regen-render`](../crates/regen-render/README.md) | Zero-copy source spans, exact decimal tokens, typed refusal diagnostics, and staged `HostRoot` installations (`Rust 1.98.1+`) |
| Pinned CLI subprocess | Python, TypeScript, Go, JVM, C++, or .NET tools and CI plugins | `regen capabilities`, `regen convert`, `regen edit`, `regen measure`, `regen trace` | Dedicated output directories, optional records and [operation-specific exit codes](agents/cli.md#exit-codes) |
| Local MCP server | IDE plugins, code-review assistants, and interactive workbenches | `regen mcp --root DIR` ([MCP contract](agents/mcp.md)) | Bounded stdio JSON-RPC responses matching the CLI schemas without shell quoting |
| Customer adapter | An internal format outside the installed build | [Supplied candidate, compiled provider or registered executable](adapters.md) | Measure supplied artifacts, or run the explicitly bound operation in your own plan. Registration does not extend built-in `--via` routes. |

Discover the formats, direct conversions, and multi-hop chains available in a bundled `regen` binary at startup rather than hardcoding format matrices in your UI:

```sh
regen capabilities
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

1. **Import.** Choose the exact [format profile](formats.md) and mode. On refusal, read the host disposition first. In JSON, check `provider_diagnostics` for the provider’s reason and spans; a host wrapper can have a null `byte_offset` even when the provider located the problem. Never present an absent span as byte zero.
2. **Export.** Read the product with the receiving tool and compare the required observations against a separately specified result. Use `--evidence summary` for counts and digests or [trace individual values](trace.md). A successful inverse can repeat a shared mistake.
3. **Edit.** Use [targeted edits](convert.md#edit-and-restore-a-file) when comments or spelling matter. Supply a fresh output directory. Keep private openings outside the files you share.

From the source root, try an existing deployment and a redaction:

```sh
regen convert --from compose --to terraform --input examples/deployment/source.compose.yaml --output tf-export
regen edit --format toml --input examples/documentation/showcase/gate-policy.toml \
  --output redacted-policy --redact /operator_contact --openings private-openings.json --hide-original-digest
regen edit reverse --input redacted-policy/gate-policy.toml --trace redacted-policy/edit-trace.json \
  --openings private-openings.json --output restored
```

## Relieve proprietary format lock-in

Start with two files that must produce different results. A list of rows can represent a table, but it cannot distinguish an empty text column from an empty integer column without the schema. Choose a common representation only for consumers whose distinctions it preserves.

For a converter you already run, supply its output with `regen measure --candidate`. For each side ReGen cannot parse, supply a `regen.element-list/1` and identify its author. A measurement over that list cannot establish its completeness. Use `--cases` to keep a fixed set of up to 256 inputs, including refusals. Pin the expected outputs and the population digest before comparing versions.

For a new integration, try the [compiled reader](adapters.md#run-a-compiled-binary-reader). Keep the original file and check the first conversion independently. Only the resulting supported profile can enter a built-in `--via` chain, and only along an advertised route. Check the reverse direction separately before deciding whether to retire the original tool.

## Adopt ReGen step by step

Add checks as you increase the scope:

1. **Start with one file.** Run `regen convert`, `regen normalize` or `regen edit` in a scratch directory. Inspect the result and confirm that the original stayed unchanged.
2. **Check a fixed set in CI.** Use `regen measure` with explicit expectations and, where a reverse operation exists, `regen roundtrip`. Keep reports alongside their outputs. A measurement without an expectation is not a gate.
3. **Hand off the results.** Stage the selected inputs and checks in Workflow. Have the receiving team use CERT offline against the sealed inventory and its own policy.

## Preserve host and licensing boundaries

ReGen's libraries and CLI are licensed under [Apache-2.0](license.md), allowing commercial and open-source products to embed the crates or bundle a pinned `regen` executable alongside its third-party notices.

Keep custody and decision authority cleanly separated in your integration ([Assumptions of use](assumptions.md#ID-RG-AoU-3)):

- Give every installing ReGen call a dedicated output directory outside your user's source tree so staged replacement never touches authored files.
- Pin a single ReGen version per application release and verify `regen capabilities` or crate feature selections in CI so format behavior never drifts silently on user machines.
- Treat ReGen metrics, round-trip verdicts, and trace files as factual evidence for your application and its users; authentication, workspace permissions, network transfers, and deployment activation remain under your host's control.
