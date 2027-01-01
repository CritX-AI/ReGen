<!-- SPDX-License-Identifier: Apache-2.0 -->
# CLI contract

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Getting started: installing ReGen](../start.md).

Before scripting a command, check its [feature](#feature-selection) and reserve a [dedicated output directory](#roots-paths-and-output-replacement). Keep stdout and stderr separate. For an installing command, use the [exit code](#exit-codes) and final installation observation to decide whether you can use the files.

## Command index

Use `regen --help` for the short command list, `regen --help-expert` for features and recovery, and `regen --version` for the installed version.

- `init`, `run`, `preview`: [project](#project-commands), a starter site or report; feature gate: default
- `select`, `extract-text`: [pointer](#pointer-commands), one value or one string's exact bytes; minimal
- `project`, `rename`, `collect`, `order`, `index`, `resolve`: [direct structured operations](#direct-operations); minimal
- `normalize`, `convert`: [serializer rewrite; checked conversion](#normalize-and-convert); `json` minimal, else each format's feature
- `edit` applies, verifies, reverses and [redacts surgical edits](#surgical-edits).
- `roundtrip`: [check a declared inverse](#roundtrip); both profiles must be installed.
- `workload`: [deployment review](#workload-review) or [startup planning and observation checks](#startup-plan-review); in the default build (`workload` feature).
- `rules`, `model`, `measure`, `trace`: [rule tables, format models, transformation metrics and element traces](#measure-rules-and-model); the formats' features; `measure --explore` needs `diagram`
- `capabilities`: [what this build offers](#capabilities-and-mcp), one `regen.capabilities/2` record; minimal
- `evidence list`, `evidence read`, `evidence unpack`: [read a run record](#run-record-commands); `evidence-zip`, in the default build
- `mcp`: [the operations of `capabilities` as MCP tools](#capabilities-and-mcp) on stdin and stdout; `mcp`, in the default build
- `render`, `site`: [one JSON object through one HTML template; multi-page, multi-language site](#render-and-site); `site`
- `watch`: [rebuild one document](#watch) on file change; `watch`, with `--http` `watch-http`
- `graph`: [render a supplied graph](#graph); `graph`
- `diagram`: [render supplied diagram presentation data](#diagram); `diagram`
- `gsn`: [draw a set of linked assurance cases](#gsn); `diagram`
- `formalizations` generates [proof records and a guide fragment](#formalizations) with `diagram`.
- `inspect`, `docs-dev`, `documentation`: [serve or produce generated guides](#documentation-commands); [`documentation.md`](documentation.md)
- `build`, `transform`, `recover`, others: [expert](#expert-commands), explicit controls, `--root DIR` required; `executable-*` need `executable`

### What ordinary commands prepare

Ordinary commands (`init` to `gsn`) need no CritX service, model provider, database, account, authored BuildPlan, request file or declaration file. Each completes only its own verified receipt, so repeats need no receipt cleanup (*observed* also for `init`, `run`, `roundtrip`, `diagram`). Expert commands retain their [receipts](installation.md#receipts-and-automatic-completion).

`render`, `site` and `graph` each prepare one `BuildPlan` with the resource closure, native parse validators, format-validity-only policy and complete output declarations. The plan binds the observed executable `PackageIdentity` and exact compiled descriptors. These commands use the ordinary registry, staging sink and `HostRoot::install`; the renderer never writes directly. Fallible inspection reads and report serialization precede installation. `graph` uses `build::wire::with_plan`, `GraphProvider`, all three unchanged graph schemas, three source/output parser registrations and five output declarations.

For pointer commands, `render` and `site`, the generated output maximum is `min(Limits.output_bytes, Limits.stream_bytes, Limits.memory_bytes / 8)` = 33,554,432 bytes with current bounded limits. This raises no limit. Native limits still apply to every command: parser, source/configuration storage, template, origin, graph, resource, provenance/report, sink and installer.

## Feature selection

Run `regen capabilities` to inspect the installed build. Check `features` before using a [prebuilt executable or container](../start.md#install-a-prebuilt-executable).

`cargo install --locked regen-cli` installs the default `regen` command with the dependency versions tested for this release (including `workload`). Add `--no-default-features` for a minimal build, `--features executable` for local adapter commands, or `--no-default-features --features workload` for a minimal workload-review build. The checkout builds below write `target/debug/regen`.

```sh
cargo +1.100.1 build --locked --offline -p regen-cli --bin regen
./target/debug/regen init --kind site --output my-site
./target/debug/regen run --root my-site
./target/debug/regen preview --root my-site
```

```sh
cargo +1.100.1 build --locked --offline -p regen-cli --no-default-features --bin regen
./target/debug/regen --help
./target/debug/regen --version
```

```sh
cargo +1.100.1 build --locked --offline -p regen-cli --no-default-features \
  --features jsonl,yaml,toml,markdown,frontmatter --bin regen
```

- Default: all format profiles (`yaml`, `toml`, `jsonl`, `csv`, `markdown`, `html-convert`, `frontmatter`, `xml`, `xhtml`, `sql`, `reqif`, `rst`, `sysml`, `sysml-json`), `workload`, site rendering, Sass compilation, loopback preview, documentation, `graph`, `diagram`, `diagram-png`, `highlight`, `fonts`, `imports`, `evidence-zip`, and `mcp`. Only `executable` sits outside the default build.
- Minimal (`regen-cli --no-default-features`), library defaults: JSON only, with no `regen-render` or HTML/site dependency.
- In smaller builds, `csv` adds both CSV and TSV. The `tsv` feature enables `csv`. The `markdown` feature adds `commonmark`; `frontmatter` selects the parsers for `yaml-frontmatter` and `toml-frontmatter`; the third block above builds JSON, YAML, TOML, JSON Lines, and Markdown without sites or diagrams. [Profiles](formats.md#profiles).
- `watch-http` adds `watch` and the bounded loopback HTTP server.
- `graph = ["dep:regen-render", "regen-render/graph"]`: graph renderer and its HTML parser, not site/Tera composition.
- No capability, dependency or provider is acquired or discovered at run time and no private checkout is read: rebuild to change available commands. Network transports need explicit selection.
- `mcp = []`: `regen mcp` is in the default build and adds no dependency.
- `evidence-zip = ["regen-core/evidence-zip"]`: the library code for complete run records (the ZIP writer, the reader and link-safe extraction) and the [run record commands](#run-record-commands), in the default build; the minimal build leaves it out. Without the feature, `regen evidence list`, `read` and `unpack` are refused with `evidence_zip_unavailable` (exit 3), naming the feature to rebuild with, and so is the library: `regen_core::evidence::Recording::parse("complete")` returns the same code. The summary level needs no archive code.
- Every feature with what it selects, and the named builds with their package counts: [Feature sets and builds](features.md).

### Identify a missing feature

These refusals return exit 3 before source capture or installation:

| Code | Requested operation and missing feature |
| --- | --- |
| `site_unavailable` | Site operations without `site` |
| `executable_unavailable` | Local adapter commands without `executable` |
| `workload_unavailable` | `workload` or `regen_workload` without `workload` |
| `diagram_unavailable` | `diagram`, `gsn` or `formalizations` without `diagram` |
| `diagram_png_unavailable` | PNG without `diagram-png` |
| `graph_unavailable` | `graph` without `graph`; the message includes rebuild guidance |
| `format_feature` | `--format`, `--from`, `--via` or `--to` names a format not compiled in; refused before the host root opens |
| `mcp_unavailable` | `mcp` without `mcp` |
| `explore_unavailable` | `measure --explore` without `diagram` (stated in sources) |
| `evidence_zip_unavailable` | `evidence list`, `read` or `unpack` without `evidence-zip` |

- Source build: the checkout pins Rust 1.100.1 (edition 2024). Run from the repository root with a native linker and locked cached Cargo dependencies; `--offline` installs nothing missing.
- Compiler cache: workspace `dev`, `test`, `release` profiles disable incremental compilation so wrappers such as sccache reuse eligible compilations; wrapper and cache location are host Cargo settings, not repository paths; Cargo links binaries normally.
- The default binary includes every format profile, `workload`, `site`, `scss`, `preview`, `watch` with `--http`, `roundtrip`, `graph`, `diagram`, `diagram-png`, `documentation`, `imports`, `evidence-zip`, and `mcp`; add `--features executable` for local adapters.

## Workload review

`workload` ships in the default 2.2 build; builds compiled with `--no-default-features` without `--features workload` return `workload_unavailable` before reading input (CLI exit 3, `next.action=needs_feature`, `next.feature=workload`). Both `--public-data` and `--ack-projection-only` are required before reading input. Use a private, exclusively controlled `--root` and relative paths. Do not select a live configuration, secret or synchronization folder. [Worked example](../reference.md#workload).

`regen workload --from SOURCE --to TARGET --input FILE --public-data --ack-projection-only [--allow-loss] [--trace FILE] [--diagram NEW_DIR [--diagram-depth summary|steps|structure|full]]` accepts two distinct names from `compose`, `k8s`, `pod`, `nixos`, `quadlet`, `ansible`, `terraform`, `puppet`, `chef`, and `salt`.

- Canonical launch profile (`critx.public-workload/1`): when both formats are in `pod`, `nixos`, and `quadlet` and the input matches the four-field canonical launch grammar, ReGen emits `critx.public-workload/1` and preserves exact reverse-byte equivalence (up to 16,384 ASCII bytes, sorted unique JSON keys, one lowercase workload ID, full DNS registry and repository with `@sha256:` and 64 lowercase hex digits, 1–16 literal words or long flags, and up to 16 sorted unique `PUBLIC_` bindings).
- Extended multi-service deployment profile (`critx.workload-spec/2`): all routes involving `compose`, `k8s`, `ansible`, `terraform`, `puppet`, `chef`, or `salt`, as well as rich or multi-service `pod`, `nixos`, or `quadlet` inputs, admit up to 262,144 bytes (and multi-document YAML streams up to 256 documents) and emit `critx.workload-review/2`.
- Every `critx.workload-review/2` receipt includes a four-tier field disposition ledger (`preserved`, `reconstructed`, `context_only`, `blocked`), secret-screen and readback checks, and port and mount conflict lists. Mutable image tags fail closed with `sha256_pin_required`; embedded credentials fail closed with `inline_secret_forbidden` or `sensitive_name` without echoing values; imperative CM/IaC host hooks and unrendered templates fail closed before emitting any bytes. When `dispositions.blocked` is non-empty, ReGen sets `"decision": "blocked"`, `"candidate": null`, and exits `4` unless `--allow-loss` is supplied (`"decision": "partial-review-with-loss"`).
- Kubernetes Deployments enforce `restartPolicy: Always`. If a service uses `no` (the Compose default), `on-failure`, or `unless-stopped`, the receipt lists its source policy under `dispositions.reconstructed` and sets `checks.readback_equal` to `false`. This change alone leaves the candidate available for review.
- Omit output options to inspect the proposed receipt. `--trace FILE` writes a `regen.element-trace/1` record with exact UTF-8 byte spans across source and candidate (passing `--trace DIR/element-trace.json` alongside `--output DIR` bundles the trace inside `DIR` for `--verify DIR`). `--diagram NEW_DIR` (with optional `--diagram-depth`, default `full`) installs a multi-depth HTML book and records its path, depth, and view count under `diagram` in stdout JSON (refuses with `diagram_unavailable` without feature `diagram`). `--candidate FILE` compares a supplied target by field and byte (`canonical_bytes` marks byte-only canonical differences). `--output NEW_DIR` exports the target candidate file (plus unevaluated `candidate.nix` for `nixos`) and `receipt.json`; `--verify DIR` recalculates and checks the exact file set and bytes. `--candidate`, `--output`, and `--verify` are mutually exclusive; a mismatch returns 4, and after an uncertain installation (8) inspect the directory and recovery record before further use.
- For a detached stack, replace `--from`, `--to` and the launch input with `--input STACK --launch POD`. `critx.stack-review/1` admits a closed inventory of up to 32,768 bytes with one Deployment, Service, ConfigMap and Secret (handles only). `launchRef.fixture` labels the separately supplied Pod. Use one ASCII filename of 1–128 bytes without slashes, backslashes, control characters or `..`. The label cannot be `.` and never selects a file. Deployment `name` and `launch` must both equal the Pod’s `metadata.name`. An invalid scope, identity, revision, binding, selector or policy is refused. A valid inventory returns `critx.stack-verdict/1` and exit 4. Each `nixos` or `quadlet` route retains all eight obligations (`configBinding`, `credentials`, `launchPolicy`, `placement`, `readiness`, `replicas`, `rollout` and `service`) even if the request names only the image. No candidate can be exported. Save `.diagram` with `jq '.diagram' report.json > graph.json` and use `regen diagram --input graph.json --output view` to inspect directed dependencies.

For MCP, set `public_data` and `ack_projection_only` to true. Use `from`, `to`, `input`, optional `candidate`, optional `allow_loss`, and optional `include_trace` (embeds `element_trace` as `regen.element-trace/1`) for projection; `stack` and `launch` for inventory review; `rollout` (with optional `from` and `observations`) for manifest rollout review; or `plan` and optional `observations` for typed startup-plan review. Supply each document as exact text or, with a server root, its `_path` alternative (`input_path`, `candidate_path`, `stack_path`, `launch_path`, `plan_path`, `rollout_path`, `observations_path`). Export and directory verification are CLI-only. Exit 4 returns the full review with `isError: true`.

A public-data declaration is the caller's classification. A projection does not establish image integrity, secret safety, effective settings, admission, availability or authority.

### Startup plan review

`regen workload --plan FILE [--observations FILE] [--diagram NEW_DIR [--diagram-depth DEPTH]] --public-data --ack-projection-only --json` reads a typed, detached plan and optional evidence. Alternatively, `regen workload --rollout MANIFEST [--from FORMAT] [--observations FILE] [--diagram NEW_DIR [--diagram-depth DEPTH]] --public-data --ack-projection-only --json` extracts the dependency graph directly from any of the ten deployment formats and appends `key_dictionary`, `condition_dictionary`, `port_conflicts`, `mount_conflicts`, and per-service `rollout_availability`. Both forms require `--json` (omitting it gives `usage`, exit 2) and enforce a 262,144-byte input ceiling (`rollout_plan_bytes`, exit 2). No output directory, launch reader, or candidate selector applies; optional `--diagram NEW_DIR` installs a fresh multi-depth startup-wave HTML book. Select `--root DIR` to resolve paths below a different trusted root.

- Supply `generation`, `catalog`, `selected`, and `edges`. Keys are `[backend, realm, kind, name]` where `backend` is `kubernetes`, `nixos`, or `quadlet`; use unsigned 64-bit integers for identifiers, serials, generations, waves, and conditions.
- Select 1–256 distinct jobs in a catalog of at most 1,024 distinct keys. Each of at most 1,024 edges has unique `serial`, `provider`, `consumer`, `mode`, and `condition` ([five dependency modes](../orchestration.md#read-the-dependencies)); every consumer must be selected, and a strict cycle or invalid plan returns 2.
- For `--plan`, supply an array of at most 1,024 rows with `generation`, `edge`, `boundary` and Boolean `passed`. For `--rollout`, bind the observations to `manifest_sha256`, `key_dictionary` and `generation` in the [observation envelope](../orchestration.md#check-the-observations). Require `observation_binding_verified` to be true before relying on the manifest binding. The file limit is 262,144 bytes. Unknown or repeated fields are invalid.
- Read `critx.rollout-review/1` on stdout: without observations, status is `proposal` (exit 0); an exact positive observation bag gives `supported` in any order (exit 0); unavailable, malformed, missing, repeated, stale, negative, or extra observations give `unsupported` (exit 4).
- `slots` lists jobs in selection order, `strict_dependencies` lists precedence between selected jobs, `membership`, `advisories`, and `external_providers` preserve remaining relationships, and `obligations` records expected generation, edge, and boundary. The native `diagram` renders up to nine selected jobs and twelve strict edges (`diagram_omitted` reports `graph_limits` beyond that bound).

### Workload diagnostics

| Exit | Codes and corrective action |
| --- | --- |
| 2 | Check `workload_attestation` flags and `directed_route` format names. Repair spelling or shape on `noncanonical_bytes`, `duplicate_key`, `unknown_or_missing_field`, or `lf_required`. Remove credentials on `sensitive_name` or `inline_secret_forbidden`. Replace host execution hooks or dynamic templates with static declarative container declarations on `imperative_*_forbidden`, `external_data_source_forbidden`, `unrendered_template_forbidden`, or `salt_template_forbidden`. Check `logical_id`, `sha256_pin_required`, and `argument_literal` against the workload grammar. |
| 2 | For `closed_shape`, `invalid_json`, `duplicate_json_key`, `number_syntax` or `launch_link`, check the inventory and Pod identity. Check object and edge counts for `missing_root`, `identity_collision`, `unsupported_cardinality`, `duplicate_requested`, `duplicate_targets` or `serial_collision`. Check `wrong_provider_kind`, `incomplete_bindings`, `ambiguous_key` or `wrong_service_owner` against the declared objects. Resolve `scope_mismatch`, `cross_namespace`, `dangling_reference`, `stale_reference` or `missing_key` against the same snapshot. Check `selector_disagreement`, `service_port`, `probe_port` and `rollout_bound` against the Deployment. |
| 2 | For `rollout_plan_capture` or `rollout_plan_json`, check the file and closed JSON shape. Resolve `rollout_catalog_duplicate`, `rollout_selection_empty`, `rollout_selection_unknown`, `rollout_selection_duplicate` and `rollout_serial_duplicate` in the plan. Check `rollout_consumer_unselected`, `rollout_required_unselected`, `rollout_provider_unknown` and `rollout_strict_cycle` before collecting observations. |
| 4 | Inspect a blocked candidate, inventory mismatch or stack’s unresolved obligations. For an unsupported rollout, check `observation_capture`, `observation_bytes` or `observation_json` first. Reconcile `observation_missing`, `observation_duplicate`, `observation_extra`, `observation_generation`, `observation_edge`, `observation_boundary` and `observation_negative` with the independent records. |
| 5 | Reduce an oversized launch or inventory (`limit_exceeded`, `input_size` or `json_budget`). An oversized file inside a verification directory is an inventory mismatch (exit 4). |

## Roots, paths and output replacement

- Root: the current directory authorizes the default host root; `--root DIR` selects another existing root; expert commands require it (`usage: missing --root`).
- Use root-relative UTF-8 paths for inputs, controls, `--project`, `--source` and `--output`. Physical names may contain spaces or Unicode. The [formalizations command](#formalizations) also accepts an absolute `--spec` beneath the root and an absolute `--output`. The host rejects ambiguous components such as `..` with `host_path`.
- Fail closed: symlinks (`symlink`: a host path traverses one), unsafe paths, incomplete bindings, duplicate IDs or keys, portable-target collisions. Races, sandbox: [host limits](installation.md#host-authorization-and-durability-limits).
- Use portable ASCII paths for `--output` and `--destination` relative to the installation root. The `destination` diagnostic identifies an invalid output path such as `.` in a command or manifest. The output cannot be the root.
- `output_parent`: output parent does not exist; reported as installation observation `outcome: old`, `synchronized: false`, `cleanup_pending: true`.

### Keep sources outside the replacement tree

An installing command replaces the complete `--output` directory, never individual files. In particular, `measure` and `roundtrip` remove unrelated files such as `notes.txt` on success. A refusal of arguments, transformation, view or ownership happens before the first rename and changes nothing. If installation fails between renames, the journal remains and the next run reports `recovery_required`. Run `regen recover --root ROOT --output DIR --action observe --json`, then use the [recovery action](installation.md#recover-actions) for the generation you want.

`trace` prints the product and replaces only its own companion beside other files. If the new companion is installed but the old one cannot be removed, standard error names both; remove the old one.

- `input_output_overlap`: the output must be separate from every supplied file or directory. Paths are compared in both directions, ignoring ASCII case; Windows also resolves existing long names. On Unix, an existing output directory must not have the same device and inode as any existing ancestor of a source (including the source itself). The same rule applies in reverse: a source directory must not contain the output, even if the output's final components do not yet exist. Overlap is refused before anything is written or removed.
- Capture first: sources are frozen before pure operations; pure pointer and configuration preparation reads no filesystem, clock, random, environment or network state. No ancestor search, network discovery, filename-based format guess, template or asset directory scan, hidden default, time/random identity.
- Arguments: valid UTF-8; a flag repeats only where its synopsis shows `...` (`--select`, `--source`, registration pairs).
- Embedded: exact public schemas and profiles; supplied `--schema`, `--profiles` copies must match the packaged bytes; no schema or catalog network lookup.

## Output channels

- Successful installation: stdout names the installed path and any explicit non-dot root, for example `Installed o/result.json (under --root "rr")`.
- Success with `--json`: stdout carries one JSON document with `installation_initial` (install observation), `installation` (final completion observation), and command-specific fields; most installing commands also include `inventory`, whereas `diagram --json` and `gsn --json` omit it (`destinations` and `files` list their outputs instead). Read each command's output contract for its exact fields: for `convert` and `normalize` ([`regen.conversion-receipt/2`](../../crates/regen-cli/contracts/conversion-receipt.schema.json)), `inventory` and `installation` appear at every evidence level (including `none`), while `evaluation` (containing `evaluation.closure`, [observed fields](operations.md#evaluation-result)) and `evidence.companion` appear only at `summary` and `complete`; for other commands, see [`regen.measure/2`](metrics.md#inputs-and-output-channels), [`regen.roundtrip/2`](#read-the-roundtrip-record), [`regen.diagram-publication/1`](#diagram), [`regen.gsn-publication/1`](#gsn), or [evaluation results](operations.md#evaluation-result).
- Refusal before installation: stdout stays empty and stderr gives `regen: <code>: <message>`. Provider diagnostics name the request, node, stage and cause. With `--json`, read the failure document on stdout instead. If the command reports retained state, inspect it with `regen recover --root "ROOT" --output "DIR" --action observe --json` before choosing a recovery action.
- Exit 8 (*observed*): stdout, with stderr empty, `Installation needs attention: <code>: <message>. Outputs may be old or uncertain. …`; with `--json` the full result with `installation.error` set.
- Expert commands return JSON on success even without `--json`. Add `--json` for structured refusals.
- `rules`, `model`, `trace`, `capabilities`: stdout carries one JSON document with or without `--json`. A `rules` or `model` analysis can return `accepted: false` and exit 2. A trace can also install an evidence companion. `measure` prints counts and the installed records, or the requested view with `--detail` or `--select`. `mcp` reserves stdout for protocol messages.
- `watch` and `preview` with `--json`: stdout carries one JSON event per line, including `watch_failure`. A failed rebuild can leave the last good generation available.
- Warnings do not change a successful result. For example, `processing.processors` lists discarded compactions and their causes; ReGen uses the original bytes instead. Keep stderr separate for notices without a result field, including skipped preview compaction, trace companion status and cleanup problems.

A failure message escapes control characters and fits in 400 characters. Human output shows up to eight provider diagnostics per batch and eight discarded compactions per build, then reports how many more it omitted. Use the structured locations and codes rather than parsing the prose.

On a size refusal, follow the diagnostic's link to [Tuning size limits](workload-size.md). Check the reported quantity and allowance before changing a setting. For a fixed ceiling, reduce the input, split the work or request a smaller result. The link leaves the `next` action intact. MCP repeats the same record as text and structured content; read either copy.

If stdout fails, the result may be incomplete even if files were installed. Check the destination before repeating an operation. The CLI reports output failure with exit 7; a broken MCP transport ends the server with exit 2. Ordinary MCP input EOF lets admitted requests finish and exits 0.

### Read a structured refusal

The failure document contains `disposition`, `transformation` (`not_accepted`), `installation` (`not_attempted`), `diagnostics[]` (`code`, `severity`, `phase`, `message`, `related_ids`, `spans`, `units`), `byte_offset`, `host_validation`, and `provider_diagnostics[]` when a provider refused. A span identifies the artifact and byte range (`artifact_id`, `start`, `end`) and can include `sha256`. A stopped measurement also returns its `metrics` record.

For operations shared with the [MCP server](mcp.md#refusals-and-limits), `next` identifies the next action. Examples include `fix_input`, `supply_artifact` (with `artifact`), `select_less` (with the option and its command), `use_cli`, `needs_feature` (with `feature`), `retry_later` and `report`. Treat diagnostics as private: even a short message can quote a key, a name or a value from the input.

`map` distinguishes `fix_mapping`, `fix_report` and `raise_limit` (with `next.limit`). `mapping_line` is one-based; `byte_offset`, when present, is in the report.

## Exit codes

For commands that install files, the exit code and human status reflect the final installation observation. A completed transformation alone does not establish installation success. The list gives each exit code, its `--help-expert` label, meaning and `disposition` where applicable.

- 0, complete/new: completed, synchronized, clean installation or verification; `completed`
- 2, invalid/usage; `invalid_input` (*observed*)
- 3, unsupported: format, pair, value or absent feature; `unsupported` (*observed*)
- 4, dependency incomplete, unsatisfied case set or blocked review. Check undeclared template prerequisites, missing cases, failed measurements and unsatisfied `expect` predicates. For workload reviews inspect candidate or inventory differences, unresolved stack obligations or unsupported rollout observations.
- 5, limit exceeded; `limit_exceeded` (*observed* for `measure --trace` with a listing budget too small for the trace)
- 6, cancelled
- 7, host/provider failure: other host, protocol or report failure; `provider_error` (*observed*)
- 8, install old/uncertain: installation or recovery incomplete or uncertain; `attention_required` for `recover`; ordinary commands keep `disposition: completed` and set `installation.error` (*observed*)

## Refusal and diagnostic codes

Unless stated: refused before installation, nothing installed, prior output byte-identical. This page's codes are *observed* unless marked; each trigger is here or in the linked section.

| Exit | Source | Codes |
| --- | --- | --- |
| 2 | Arguments and values | `usage`, `type`, `constant` |
| 2 | [Paths](#roots-paths-and-output-replacement) | `input_output_overlap`, `destination`, `host_path`, `symlink` |
| 2 | [Pointer](#pointer-commands) | `pointer_missing`, `pointer_index`, `pointer_escape`, `pointer_type` |
| 2 | [Workload, stack and rollout](#workload-diagnostics) | `workload_attestation`, `directed_route`, `workload_inventory`, `launch_link`, `rollout_plan_bytes`, `rollout_plan_json`, `rollout_strict_cycle` and the profile diagnostics above |
| 2 | [Roundtrip](#roundtrip) | `roundtrip_relation`, `roundtrip_preformat`, `roundtrip_relation_failed` |
| 2 | [Project](#project-commands) | `project_exists`, `project_path`, `project_kind` |
| 2 | [Render](#render-and-site) | `render_resource`, `tera` |
| 2 | [Diagram](#diagram) | `diagram_render`, `diagram_exchange` |
| 2 | [GSN](#gsn) | `gsn_binding`, `gsn_structure` |
| 2 | [Watch](#watch) | `view_bind`, `watch_output` |
| 2 | [Inventory](#inventory-verification) | `source_type`, `inventory_digest`, `undeclared_source` |
| 2 | [Measure](#measure-rules-and-model) | `rule_table`, `rule_conflict`, `reference_origin`, `population_changed`, `measure_cases`, `measure_candidate`, `element_list`, `rule_trace`, `format_model`, `trace_steps`, `chain_broken`, `view_select` |
| 2 | [Run records](#run-record-commands) | `run_record`, `compact_record`, `changed_source`, `evidence_path`, `evidence_expand` |
| 3 | [Features](#feature-selection) | `format_feature`, `site_unavailable`, `executable_unavailable`, `workload_unavailable`, `graph_unavailable`, `diagram_unavailable`, `diagram_png_unavailable`, `mcp_unavailable`, `explore_unavailable`, `evidence_zip_unavailable` |
| 3 | [Chained conversion](#chained-conversion) | `chain_evidence`, `chain_packed` |
| 3 | [Diagram](#diagram) | `diagram_exchange_unsupported` |
| 3 | [Run records](#run-record-commands) | `unpack_unavailable` (stated in sources) |
| 3 | [Roundtrip](#roundtrip) | `roundtrip_profile`, `roundtrip_forward_only`, `chain_packed` |
| 3 | [Measure](#measure-rules-and-model) | `rule_table_undeclared`, `format_model_undeclared`, `inverse_undeclared`, `format_unreadable` |
| 4 | [Workload review](#workload-diagnostics) | `blocked`, `BLOCKED` or `unsupported` review with details |
| 4 | [Render](#render-and-site), [GSN](#gsn), [inventory](#inventory-verification) | `dependency_incomplete` |
| 5 | [Measure](#measure-rules-and-model), [run records](#run-record-commands) | `limit_exceeded` |
| 7 | Missing root, input, manifest, site resource, recovery journal or run record file | `host_io` |
| 7 | [Run records](#run-record-commands) | `run_record_io` |
| 8 | [Paths](#roots-paths-and-output-replacement) | `output_parent` |
| 2, 3 or 4 | Inner provider diagnostic | `provider_operation`, wrapper line `compiled provider did not complete` |
| No exit | [Project](#project-commands) | `project_settings_changed` |

### Distinguish invalid arguments from a changed source

- `usage`: missing, unknown, duplicate or conflicting flag; missing or out-of-range value. Messages include `missing --pointer`, `missing value for --bogus`, `unknown explicit format`, `the command selects the operation; do not supply --kind`, `--source is not valid for this command`, `choose exactly one of --pointer and --selection`, `--ticks must be 1..86400`, `--interval-ms must be 25..60000`, `disposable refresh requires an explicit --http or --export transport`, `--config cannot be mixed with --view`, `destination must be a portable path distinct from format reports`, `unknown recovery action`.
- `type`: provider diagnostic `expected string` (`extract-text` on a nonstring), `expected object` (`render` input is not an object).
- `constant`: a fixed format member differs from the declared profile.

Exit 2 with `changed_source` means the file changed or was replaced while ReGen opened or read it, or the read ended early or continued past the observed length. This can also be the `regen` executable itself: ReGen reads it to identify which program produced the record. Wait for the save or build to finish, then run again.

`run`, `convert`, `measure`, `site`, `render`, `diagram` and `documentation` do not wait or retry a changed file. The check is not configurable. A save after capture does not update bytes already read. In `measure --cases`, an unread case input counts as missing rather than supplying bytes for that case.

A running `preview` or `watch` keeps the last good page, if any, when capture fails or a save makes the build obsolete. The next poll checks again. `docs-dev` needs a successful first build to start; after that it keeps the last good guide and rebuilds on changed inputs or after an obsolete build.

### Look up format, installation and adapter codes

- [Supported conversions](formats.md#supported-conversions), exit 3: `conversion_profile`, `json_toml_null`, `json_toml_root`, `json_toml_integer`, `json_toml_float`, `toml_json_datetime`, `toml_json_nonfinite`, `yaml_json_nonfinite`, `yaml_toml_root`, `yaml_toml_null`, `yaml_toml_integer`, `yaml_toml_float`, `toml_yaml_datetime`, `toml_yaml_nonfinite`, `json_jsonl_root`
- [Per-format behaviour](formats.md#per-format-behaviour), exit 2 at stage `original_format_validity`: `duplicate_key`, `json_syntax`
- [Installation states](installation.md#installation-states), [recover actions](installation.md#recover-actions): `recovery_required` (exit 8), `recovery_conflict` (exit 2); exit 8 handling and journals
- [Adapter CLI commands](adapters.md#cli-commands): `executable_unavailable` (exit 3)
- [Documentation producer](documentation.md): `docs_output`, `docs_selection`, `service_initial_build`

## Request identity

Supply a valid ID with `--request ID` or use the command's default. No default depends on the time, a random value, a host path or the output directory. The list gives the default ID and the bytes it hashes where known:

- `select`, `extract-text`: `simple-<sha256>`; versioned tag `regen.simple-request/1`, operation name, original captured input, configuration and declaration SHA-256 values, newline-separated
- Direct operations: `simple-<sha256>`; `regen.simple-request/2`: length-framed operation, input count, each ordered source ID, then exact source, configuration and declaration digests
- `normalize`, `convert` (direct): the plain path defaults to `format-<output_sha256>`. The recorded path hashes `regen.format-cli-request/1\n<plan_sha256>` and prefixes the digest with `format-`.
- `render`: `render-<sha256>`; `regen.render-cli-request/1\n<completed_plan_sha256>`
- `site`: `site-<sha256>`; `regen.site-cli-request/1\n<completed_plan_sha256>`
- `graph`: `graph-<sha256>`; `regen.graph-cli-request/1\n<plan_sha256>` (domain-separated)
- `edit` applies, verifies, reverses and [redacts surgical edits](#surgical-edits).
- `roundtrip`: `roundtrip-<sha256>` (*observed;* same ID for the same input in two output directories); preimage not stated
- `measure`: `measure-<sha256>` (*observed*); `regen.measure/2\n<conversion>\n<input_sha256>\n<metrics_record_sha256>`; with `--cases`, `regen.measure-cases/2\n<conversion>\n<population_sha256>\n<metrics_set_sha256>`. `<conversion>` is the conversion mode, the id of a table supplied with `--rules`, or `supplied-pair`
- `diagram`: `diagram-<sha256>` (*observed*); preimage not stated
- `init`: `regen-project-init` (*observed*), fixed

A request ID does not identify an input. Two JSON spellings can normalize to identical bytes and share a plain conversion’s default ID. To correlate a run with exact inputs, retain the input digests. A completed plan binds the operation, source and control bytes, logical names, schemas, limits and implementation identity.

## Result boundaries

What each record establishes: [evidence and authority](evidence.md#what-each-record-establishes). Specific to this page:

- `convenience` (`--json` of pointer and direct commands): actual generated configuration and declaration values, request ID, extra source selections, which controls were generated. Not a reduced report: the ordinary closure still binds those exact control bytes.
- `selection` (same commands; `selected_occurrences`, `excluded_occurrences`): [operation reference](operations.md#operation-reference).
- Trusted-in-process runtime observation: executable package identity and exact compiled descriptors as observed; `runtime_custody: not_independently_qualified`. Package-file identity is not runtime custody.

## Project commands

```text
regen init --kind site|report --output DIR [--root DIR] [--json]
regen run [--root DIR] [--project FILE] [--json]
regen preview [--root DIR] [--project FILE] [--http IP:PORT] [--ticks N] [--json]
```

```sh
regen init --kind site --output my-site
regen run --root my-site
regen preview --root my-site
```

```sh
regen init --kind report --output my-report
regen run --root my-report
regen preview --root my-report
```

- `init`: `project_exists`: destination exists; never merged or replaced. `project_path`: output parent does not exist. *Observed:* prints the next command, `regen run --root "<absolute path>"`; `--json` prints `regen.project-init/1` with `kind`, `output`, `inventory`, `capture_limitations`, `installation`, `installation_initial`, `message`.
- `run`: reads the manifest on every invocation and installs the result under `output`. A site or document prints a preview hint, echoing an explicit `--project FILE`; a guide installs its pages and `agents/all.txt` without starting a server.
- `preview`: freezes manifest bytes at launch, watches declared sources, installs each good generation under `OUTPUT/current/`, serves it on loopback. Enter stops; installed output is retained (*observed*). A guide is refused with `project_kind`; build it with `run`.
- A site preview and its editor sessions do not compact pages or assets. When `minify` selects any compactor, the preview reports this once.
- `preview --http IP:PORT`: numeric loopback IP (`view_bind`); default: a loopback port is chosen and the actual URL printed; *observed:* port `0` binds a free port. `--ticks N`: 1 to 86400. `--json`: the [Watch](#watch) events; `watch_stopped` adds `project` and `message`.

### Locate starter and generated files

Both starters use system fonts and text headers.

- `init --kind site`: `components.html`, `guide.json`, `home.json`, `language.json`, `LICENSE`, `NOTICE`, `page.html`, `reader.js`, `regen.project.json`, `shared.json`, `site.css`, `site.json`
- `init --kind report`: `components.html`, `licenses.html`, `reader.js`, `regen.project.json`, `report.css.html`, `report.html`, `report.json`
- `run`, site, under `public/`: `index.html`, `editing/index.html`, `assets/*` and `sitemap.xml`. `--evidence complete` writes its index, page reports, `site-processing.json` and (for offline URLs) `offline-packet.json` inside `.regen/runs/public/regen-evidence.zip`.
- `run`, report, under `public/`: `index.html`, `regen-render.json`
- `run`, guide, under `output`: `index.html`, `<slug>/index.html` for each selected chapter, `agents/all.txt`, the shell stylesheet and only the component assets the pages select
- `preview` (site or document): the same layout under `public/current/`, without site compaction; files outside `current/` untouched.

### Bind project inputs and preview settings

ReGen reads only `ROOT/regen.project.json` unless you pass a root-relative `--project FILE`. `init` writes `regen.project/2`. Both project versions require these members:

- `format`: `regen.project/2` or `regen.project/1`
- `kind`: `site`, `document` (the report starter), or `guide`; else `project_kind`
- `config`: site configuration or guide selection; `null` for a document
- `input`, `template`: for a document, its data and entry template; for a guide, `input` is `null` and `template` names the plain-text edition template; both are `null` for a site
- `resources`: logical names mapped to root-relative files. Name each template include as the template uses it. A guide exposes its named JSON originals as `shared.NAME`.
- `output`: dedicated root-relative destination (starters: `public`)

To save a site evidence selection, use `format: "regen.project/2"` and add `evidence: "none"`, `"summary"` or `"complete"`. The command-line option takes precedence over `REGEN_EVIDENCE`, then the project field, then `none`.

During one `preview` launch:

- Rebuilt: content, templates, styles; the selected site configuration (a valid new page entry refreshes the watched source closure and routes).
- Frozen: root, manifest, output, kind, input/config/template paths, resource mappings. `project_settings_changed`: manifest bytes changed; new generation refused, last good stays served, process keeps running; restore the exact original bytes or restart.
- Invalid content, missing include: new generation refused; last good stays readable. Uncertain installation custody: [failure cases](installation.md#failure-cases).

Starter products, sharing rules: [generated site and report products](evidence.md#generated-site-and-report-products).

## Pointer commands

```text
regen select --input FILE --pointer /path --output DIR
    [--root DIR] [--destination FILE] [--request ID] [--declaration FILE] [--json]
regen extract-text --input FILE --pointer /path --output DIR
    [--root DIR] [--destination FILE] [--request ID] [--declaration FILE] [--json]
```

```sh
./target/debug/regen select --input examples/baseline/input.json \
  --pointer /records/0/number --output regen-selected
./target/debug/regen extract-text --input examples/baseline/input.json \
  --pointer /title --output regen-extracted
./target/debug/regen select --input examples/baseline/input.json \
  --pointer /records/0/enabled --output regen-observed --json
```

```sh
./target/debug/regen select --input examples/baseline/input.json \
  --pointer /records/0/number --output regen-example-json

./target/debug/regen extract-text --input examples/baseline/input.json \
  --pointer /title --output regen-example-text

# Full existing evaluation trace, source/resource closure and inventory:
./target/debug/regen select --input examples/baseline/input.json \
  --pointer /records/0/enabled --output regen-example-provenance --json
```

```sh
cargo +1.100.1 build --locked --offline -p regen-cli --no-default-features --bin regen
./target/debug/regen select --input examples/baseline/input.json \
  --pointer /records/0/number --output target/review-number --json
./target/debug/regen project --input examples/baseline/input.json \
  --config examples/baseline/project.json --output target/review-packet --json
```

### Resolve a pointer and name the result

- `select`: `result.json` holds a one-element array, exactly `[9007199254740993]` for `/records/0/number`.
- `extract-text`: `result.txt` holds the exact decoded string bytes, CRLF included. A nonstring is rejected, never coerced (*observed:* `type: expected string`). Requires exactly one of `--pointer` and `--selection`.
- Both call `baseline::transform_json` / `baseline::extract_text`: [API entry points](operations.md#api-entry-points). Exact value handling: [exact source values](operations.md#exact-source-values).
- Syntax: RFC 6901 string, not a URI fragment. `--pointer ''` selects the root; `--pointer /` an empty-named object member.
- `~0`, `~1` decode to `~` and `/` exactly once. `pointer_escape`: any other or incomplete tilde escape.
- Object segment: read against the captured typed input, so `01` is a key.
- `pointer_index`: array segment is not `0` or nonzero decimal digits without leading zeros; no sign, `-`, whitespace, fraction or exponent.
- `pointer_missing`: absent object member or array index. `pointer_type`: traversal through a scalar.
- `--destination FILE` (also direct operations): renames the primary output. Default `result.json`, `result.txt`.
- `--declaration FILE` (also direct operations): expert declaration. Default: implementation-owned `result` / `primary` / `primary_required` declaration bound to the current `PROFILES_SHA256`, version `1.0.0` and the JSON or opaque-artifact text profile.

## Direct operations

```text
regen OPERATION --input FILE --config CONFIG.json --output DIR
    [--root DIR] [--destination FILE] [--request ID] [--declaration FILE] [--json]
    [--source ID=FILE ...] (collect and resolve only)
```

```sh
regen project --input examples/baseline/input.json \
  --config examples/baseline/project.json --output projected
```

```sh
./target/debug/regen project --input examples/baseline/input.json \
  --config examples/baseline/project.json --output regen-example-project
```

The example installs `{"number":9007199254740993,"enabled":false}` as `result.json`.

- `OPERATION`: `project`, `rename`, `collect`, `order`, `index`, `resolve`; the command selects it, `--kind` is rejected. Configuration: `regen.OPERATION-config/1`, the closed common-schema form of the [operation reference](operations.md#operation-reference).
- `--source ID=FILE`: `collect` and `resolve` only; repeatable. `ID` is an explicit artifact identity, not a path; it may not duplicate `input`, another source or a helper control ID.
- Capture: each source before execution, under aggregate byte, view and count bounds. Overlap checks include the configuration and every extra source.
- `collect` order: primary `input` first, then extra IDs in lexical order, all with role `input` (select it in `input_roles`). Flag order does not change invocation order.
- `resolve`: binds every named document as a data resource, with no duplicate invocation-input alias; name its ID in each reference's `artifact_id`. Reads only explicitly bound JSON documents, never paths found in their content.
- `--json`: `collect` lists extra inputs in `closure.additional_inputs`; `resolve` lists sources in its resource set.

## Normalize and convert

```text
regen normalize --format FORMAT --input FILE --output DIR
    [--evidence none|summary|complete] [--capacity NAME]
    [--needs-config FILE] [--mapping FILE] [--loss FILE]
    [--root DIR] [--destination FILE] [--request ID] [--json]
regen convert --from FORMAT --to FORMAT --input FILE --output DIR
    [--conversion MODE | --via auto|FORMAT[,FORMAT...]] [--evidence none|summary|complete] [--capacity NAME]
    [--needs-config FILE] [--mapping FILE] [--loss FILE]
    [--root DIR] [--destination FILE] [--request ID] [--json]
```

```sh
regen normalize --format json --input examples/transformations/inputs/normalize.json \
  --output normalized
regen convert --from yaml --to json --input examples/transformations/inputs/aliases.yaml \
  --output converted --json
```

```sh
./target/debug/regen normalize --format json \
  --input examples/transformations/inputs/normalize.json --output normalized
./target/debug/regen convert --from yaml --to json \
  --input examples/transformations/inputs/aliases.yaml --output converted
```

```sh
cargo +1.100.1 build --locked --offline -p regen-cli --no-default-features \
  --features toml --bin regen
./target/debug/regen convert --from json --to toml \
  --input examples/transformations/inputs/toml-compatible.json \
  --output target/relation-toml --json
./target/debug/regen convert --from toml --to json \
  --input target/relation-toml/result.toml \
  --output target/relation-json --json
```

### Select a direct conversion

Always specify `FORMAT`; file names and extensions never select a format or front matter. Run `regen capabilities` to list the formats compiled into your build; all format profiles in [Format profiles and providers](formats.md) are enabled in the 2.2 default build.

- `convert` accepts every direct pair listed under `conversions` in `regen capabilities`, plus same-profile conversion (*observed:* equal `--from` and `--to` completes). Any other direct pair returns `conversion_profile`; use `--conversion MODE` when the two formats alone do not select a single conversion.
- For `xml` and `xhtml` (default files `result.xml` and `result.xhtml`), `select` and `extract-text` still use JSON Pointers on JSON rather than XPath on XML; convert XML to its JSON tree first to use those operations.
- Exchange `html` body fragments and `xhtml` documents directly, or convert `commonmark` to `xml` with `--via html,xhtml` and back with `--via xhtml,html` (the XML must already hold a representable XHTML document).

### Convert SQL dumps and budget scratch space

`sql-pg` and `sql-sqlite` (enabled in the default build via `sql`) read plain-text dumps. Dump to JSON defaults to `sql-to-json-typed`, the typed form `regen.db.typed-dump/1`. Use `--conversion sql-to-json-rows` for table arrays and `--to toml` (`sql-to-toml-mapping`) for their mapping. Convert those rows back with `--conversion json-rows-to-sql --mapping tables.toml`; no other dump conversion takes `--mapping`. The reader counts omitted inline `DEFAULT` and `CHECK` clauses (`default_clause`, `check_clause`). Use `--strict` to refuse omissions.

For `--from sql-pg --to sql-sqlite`, the default `sql-pg-to-sqlite` declares integers as `INTEGER`, so single-column integer primary keys alias `rowid`. Use `--conversion sql-pg-to-sqlite-explicit-keys` for `INT` columns that require explicit primary keys. The reverse conversion, `sql-sqlite-to-pg`, maps both declarations to `int8`.

The command streams rows and sorts them in a new directory `regen-sort-PID-SUFFIX` under the system's temporary directory (`TMPDIR`; `TMP` or `TEMP` on Windows). The directory is owner-only on Unix and follows the temporary directory's access rules on Windows. The sort uses at most 2 GiB. ReGen removes the directory on success or refusal, including a failure to make it private. A cleanup failure names the path. A directory left by a killed run does not affect the next run.

The sort writes nothing beside `--output`. Installation later uses the stage `.regen-stage-NAME` and recovery journal `.regen-recovery-NAME.json` beside the output. Those are the files `regen recover` inspects.

The following limits still apply:

- `--capacity` bounds the input and output files (16 MiB bounded, 64 MiB large), one cell, one row's typed encoding (excluding the sort key's table prefix), one row's decoded content, the schema and the mapping. The decoded content count is not a memory bound.
- A table has at most 768 keys. JSONB nesting is limited to 64 and each PostgreSQL identifier to 63 bytes on read or write.
- The host's TOML reader checks a generated mapping as a whole: at most 699,040 bytes bounded, 2,796,192 large. `--mapping` reads up to 8 MiB.
- The host checks whole JSON inputs and outputs, both plain rows and the typed form. The maximum is 1,000,000 JSON values per file at any capacity, about 333,000 one-column plain rows or 166,000 typed rows.

A refusal names the dimension, its maximum and what must change, never a records option.

### Choose the evidence level and destination

The first setting in `--evidence`, `REGEN_EVIDENCE`, `none` wins. ReGen ignores lower-priority settings when a higher one is set. An explicit value outside the three levels, including the empty string, gives `usage`.

- `none` (default) installs the result alone and builds no per-unit record.
- `summary` adds `regen-summary.json`: counts of source units by outcome, input and output digests and producer information, without parser bindings or per-unit rows.
- `complete` adds `regen-evidence.zip`: inventory, dispositions and provenance (compact rows for a pair that supports them), with the parser's implementation, descriptor and runtime closure. Use `regen evidence read` to read its parts. See [The run record](run-record.md).

With `--json`, `convert` and `normalize` print [`regen.conversion-receipt/2`](../../crates/regen-cli/contracts/conversion-receipt.schema.json) only after successful installation: `inventory`, `installation_initial`, `installation`, `evidence.level`, and `evidence.origin` appear at every evidence level (including `none`), whereas `evaluation` (containing `evaluation.closure`) and `evidence.companion` (`path`, `bytes`, `sha256`) appear only at `summary` and `complete`.

- `--records` and `--mode` were removed from these two commands in 2.1. Every spelling and value is refused with `removed_option` (`invalid_input`, exit 2) and `next` `{"action":"replace_option","option":…,"replacement":…,"command":…}`, naming the level that replaces it: `--mode quick` by `--evidence none`, any other `--mode` and every `--records` by `--evidence complete`.
- `--capacity bounded` allows 16 MiB per record and 256 MiB of accounted memory; `large` allows 64 MiB and 1 GiB. A command that names a requirements format starts `large`, any other `bounded`.
- `--needs-config`, `--mapping`, `--loss`: the files a requirements conversion reads beside its input.
- Installs the result (`--destination` default `result.json`, `result.jsonl`, `result.yaml`, `result.toml`, `result.md`, `result.reqif`, `result.rst`, `needs.json` or `result.sysml`) and, by level, `regen-summary.json` or `regen-evidence.zip`. The two companion names and the five format record names (`format-inventory.json`, `format-dispositions.json`, `format-provenance.json`, `format-source-units.json`, `format-output-units.json`) are reserved at every level, in any letter case: a `--destination` that is one of them, or whose first directory is one, is refused with `usage` (`destination must be a portable path distinct from format reports and evidence companions, also in its first directory`). The companion is installed at the top of the output directory, so a deeper directory of such a name, as in `nested/regen-evidence.zip/result.json`, is an ordinary path.
- A refusal creates no output directory (*observed*).
- *Observed* TOML bytes for `toml-compatible.json`: `"number" = 9007199254740993`, `"enabled" = false`, `"name" = "Delta"` on three lines.
- Accepted and rejected input, refusal codes, declared losses, writer bytes, report contents, chain rules: [supported conversions](formats.md#supported-conversions), [per-format behaviour](formats.md#per-format-behaviour).

Maintained `formats` group expectations need Python 3.9+ and a caller-selected binary:

```sh
cargo +1.100.1 build --locked --offline -p regen-cli --no-default-features \
  --features yaml,toml,jsonl --bin regen
REGEN="$(pwd)/target/debug/regen"
scratch="$(mktemp -d)"
python3 examples/transformations/run.py --binary "$REGEN" \
  --work-dir "$scratch" --group formats
```

The [runner](../../examples/transformations/README.md) uses a fresh scratch child, retained command logs, immutable expectations and exact rejection checks. Its JSON comparison preserves member order, duplicate members, decoded Unicode and number lexemes; it establishes no independent format semantics.

### Chained conversion

- Select `--via auto` or the exact comma-separated intermediate format names in `regen capabilities --select chains`. `chains[]` lists `from`, `to` and `via[]` in order. All readers and intermediate profiles must be available. Each step uses its registered default mode. No path search follows a data refusal. Omit `--via` for direct pairs.
- `--via` excludes `--conversion`. Empty, repeated or whitespace-containing names, repeated endpoints and more than 14 intermediates are invalid. An unlisted route returns `conversion_profile` (exit 3). A missing feature names `next.feature`. A direct request with an available chain suggests a command in `next`.
- Use `--evidence none`, including when overriding `REGEN_EVIDENCE`. The other levels return `chain_evidence` (exit 3); [trace the steps](#measure-rules-and-model) to follow element occurrences. Packed `.reqifz` files return `chain_packed` (exit 3). Unpack the document first or choose a direct operation that handles attachments.
- `--json` returns `chain.steps` with one-based `step`, `from`, `to` and `mode`. `chain.layers` identifies the input and each product by profile, length and SHA-256. `chain.resources` binds the supplied resources. On an adapter refusal, inspect `where.step` and `provider_diagnostics`. A parser offset belongs to that step’s input, not necessarily the original file.
- The intermediate bytes must fit the receiving reader. The stream budget includes resources, source and products. All products share the output budget. A chain through SQL uses an in-memory sort. Only the final product enters the installer.

## Surgical edits

Choose a source format and a new output directory. Apply resolves all spans against the same UTF-8 input, checks the resulting document, then stages the product with its trace and derivation.

```text
regen edit [apply] --format FORMAT --input FILE --output NEW_DIR [--destination NAME]
  [--patch PATCH.json] [--set POINTER=JSON] [--insert POINTER=JSON] [--remove POINTER]
  [--redact POINTER] [--pii POINTER] [--canonical] [--allow-withheld]
  [--openings PRIVATE_FILE] [--hide-original-digest] [--salt-seed HEX64] [--predecessor-trace TRACE]
regen edit verify --trace TRACE [--original FILE] [--edited FILE] [--openings PRIVATE_FILE]
regen edit reverse --trace TRACE --input EDITED --output NEW_DIR [--destination NAME] [--openings PRIVATE_FILE]
regen edit redact-trace --trace TRACE --output NEW_DIR --openings PRIVATE_FILE
  [--pointer POINTER ... | --all-hunks] [--previous-openings PRIVATE_FILE] [--hide-original-digest]
```

All modes accept `--root DIR` and `--json`. Use `--reverse` as an alias for the reverse subcommand. The default destination uses the input basename. Repeat pointer flags for disjoint changes to JSON, Foundation, TOML and YAML. Use RFC 6901 escaping and `/-` to append to an array.

A `regen.edit-patch/1` object holds an `operations` array. Use `op` with `pointer` and, for `set`, `replace` or `insert`, a JSON `value`. For other UTF-8 profiles, choose `replace_span` with zero-based half-open `start`, `end`, `expect_sha256` and `replacement`, or `anchored_replace` with a unique `expect_text`, optional adjacent `prefix` and `suffix`, and `replacement`. The reader must accept the postimage. The batch limit is 1,024 changes, 4 MiB per artifact and 128 MiB of input length times operation count.

Mark a change with `pii: true` or `--pii` to seal its trace. Only `redact` also substitutes a marker in the product. JSON uses `critx-wire.withheld` by default. Choose `marker: "string"` to keep a string, or use `--allow-withheld` for Foundation regions.

Enabling `--allow-withheld` checks the rest of the record with the original values in place. Canonicalization can change the entire JSON document, so its trace can contain one full-document replacement. If sorting would reverse two marker positions, `canonical_marker_order` refuses the batch. Normalize first or omit `--canonical`.

Keep the new private `regen.edit-openings/1` file outside the public directory. It contains both hunk preimages and the `critx-wire.openings/1` object bound to the exact `disclosure.json` bytes. Each commitment hashes a 32-byte salt followed by the raw SHA-256 digest. Use deterministic seeds only in tests. With `--hide-original-digest`, the derivation cites the disclosure, which commits to the original.

Verify checks geometry and available bindings. Supply both files to compare unchanged spans and the private vault to check withheld bytes and dry-run reversal. A reported `withheld_hunks` count identifies unopened changes. A mismatch exits 1 and malformed input exits 2. Authenticate the trace independently before relying on its claims.

## Roundtrip

```text
regen roundtrip --from FORMAT --via FORMAT --input FILE --output DIR
    [--conversion MODE] [--relation RELATION|bytes] [--preformat native] [--evidence none|summary|complete]
    [--capacity NAME] [--needs-config FILE] [--mapping FILE]
    [--loss FILE] [--root DIR] [--json]
```

`roundtrip` reconstructs from the actual forward output and checks the selected relation before installing the two outputs and `regen-roundtrip.json` (`regen.roundtrip/2`) together. The evidence level changes the companion, not these three files. `--records` and `--mode` are refused with the level that replaces them. Sources: `--help` and observation.

- Select a pair with a checked conversion in each direction. Outside the requirements profiles, the forward adapter must declare its inverse. Check `conversions[].inverse` in `regen capabilities`. CSV and TSV each support the other delimiter, JSON and JSON Lines. CSV also supports either SQL dump. JSON supports YAML, TOML, JSON Lines and XML. YAML and TOML support each other. TOML via JSON requires the explicit relation described below. For markup, select CommonMark via HTML, HTML via XHTML, XML via JSON or XHTML, or XHTML via XML. An unsupported route gives `roundtrip_profile` (exit 3). A packed `.reqifz` input gives `chain_packed` (exit 3). Use direct conversion for attachments or supply an unpacked `.reqif` file. The `--evidence`, `--capacity` and resource options work as in `convert`.
- `--conversion MODE` selects a particular forward conversion. The round trip uses its declared inverse. If none is declared, it uses the reverse conversion only when the unnamed round trip for that format pair uses the same forward conversion. If there is no applicable inverse, `roundtrip_forward_only` returns a `next.command` for `regen convert` with `--json`.
- `--relation`: source values or `bytes`. The default is `document-values` for CommonMark and HTML. For data, XML, XHTML and requirements profiles, append `-values` to the source name, for example `json-values`, `xml-values` or `rst-needs-values`. A relation other than the source relation or `bytes` gives `roundtrip_relation`. `json-values`: member order significant, numbers compared as exact lexemes; JSON formatting and string escape spelling ignored (*observed:* `{"a":"\u007f"}` passes). `bytes`: reconstruction byte-identical to the compared input.
- `--preformat`: `native` or `none` (*observed*); else `roundtrip_preformat`; omitted means no preformat stage. `native` first writes the input through its source writer (`formatted.EXT`), keeps and identifies the original bytes, and compares the reconstruction with the formatted input. A byte comparison still requires identical reconstructed bytes. For HTML, native preformatting checks that the normalized fragment preserves its tree.

### Check a TOML projection into JSON

Use `--from toml --via json --relation toml-values` in a build with the TOML reader. The check runs `toml-to-json-checked` and then `json-to-toml-checked` on the actual forward artifact. You can name the forward conversion explicitly. Consume `forward.json` directly; it is byte-identical to the checked direct conversion of the compared input. This route does not change `conversions[].inverse` or enable `measure --inverse` for TOML to JSON.

The relation compares ordered members and array items, decoded strings, booleans, integer versus float kinds, and exact numeric lexemes. For example, `1e+2`, `-0.0` and `9007199254740993` can survive; `+1e+2`, `-0` and `9_007_199_254_740_993` fail when their spellings change. Dates, times and nonfinite floats have no encoding in the checked projection. Comments, layout and source bytes are outside this relation.

Read `receiver_hazards` in both `--json` and the installed comparison. `binary64_inexact` counts forward numbers that would change in a binary64 receiver. `first_inexact_byte` is the first such offset in `forward.json` (zero-based, otherwise null). `negative_zeros` counts signed negative zeros. `unchecked_numbers` counts tokens beyond the 1,200-byte check. A passing relation can have receiver hazards.

Before using a projected value in a threshold decision, check the receiver.

1. Fix the expression, comparison operator, units, threshold and exact numeric spellings before conversion.
2. Parse the source and `forward.json` independently with exact integers and decimal arithmetic. In Python, use `tomllib.loads(text, parse_float=Decimal)` and `json.loads(text, parse_float=Decimal)`. The default float readers can round before comparison.
3. Recompute the originating values and the decision independently. Check the receiver's parsed operands and verdict against those results. If `receiver_hazards.binary64_inexact > 0` or `receiver_hazards.unchecked_numbers > 0`, block the decision until you verify exact parsing in the actual receiver. See [numeric decision evidence](assurance.md#numeric-decision-evidence).

| Outcome | Exit and diagnostic | Comparison |
| --- | --- | --- |
| TOML reader unavailable | 3, `format_feature` | Not run |
| Explicit `--relation toml-values` absent | 3, `roundtrip_profile` (`roundtrip_forward_only` if the conversion is named) | Not run |
| Native TOML grammar or encoding refusal | 2, `toml_syntax`, `toml_inline_pair_layout` or `utf8`; 3, `toml_json_datetime` or `toml_json_nonfinite` | `relation.verdict: "not_run"` |
| Reconstruction differs | 2, `roundtrip_relation_failed` | `relation.verdict: "fail"` |

Failures install nothing and retain prior output. In `--json`, `location.path` is a JSON Pointer using decoded TOML keys and zero-based array indices; it can be `null` if the location is not available or the path exceeds 512 bytes. For malformed grammar it can identify the enclosing location known to the parser. `location.reason` names the first difference (for example `number_spelling`) or the native refusal code. `byte_offset`, when supplied, refers to the TOML presented to the failing stage. Diagnostics do not include scalar values.

### Interpret the comparison

The following JSON cases were *observed*:

- Compact input: `Roundtrip json-values: pass. Installed trip/forward.toml, reconstructed.json and regen-roundtrip.json. Evidence none from the default: no record kept.`
- Pretty-printed input: passes `json-values`, also with `--preformat native`; fails `bytes` (`roundtrip_relation_failed: actual JSON -> TOML -> JSON reconstruction does not satisfy bytes; prior output retained`, nothing installed); passes `bytes` with `--preformat native`, `formatted.json` equal to `reconstructed.json` byte for byte.
- `{"c":-0}` fails `json-values` (`roundtrip_relation_failed`).
- `{"name":null}`: `json_toml_null`, exit 3; an earlier installed output stays unchanged.

Installs `forward.EXT` (via format), `reconstructed.EXT` (source format) and `regen-roundtrip.json` at every level; with `--preformat native` also `formatted.EXT`. No stage directory is installed. `--evidence complete` adds `regen-evidence.zip`, which keeps each stage under `forward/`, `inverse/` and `preformat/` (its five format records and its native receipt at `native-observation.json`); `regen evidence read out/regen-evidence.zip forward/native-observation.json` prints a stage's report. `--evidence summary` adds `regen-summary.json`, which counts the conversion that read the input: `preformat` where selected, else `forward`.

### Read the roundtrip record

Members of `regen.roundtrip/2` (`regen-roundtrip.json`), the same bytes at every level:

- `format`: `regen.roundtrip/2`
- `transformation`: `source_format`, `via_format`, `forward` and `inverse` (the conversion modes), `preformat` (`native` or `none`)
- `input`: `path`, `sha256`, `bytes` of the original input, also when preformatted
- `relation`: `selected`, `verdict`, `object_order: "significant"`, `number: "exact_lexeme"`, `scope: "actual selected forward and inverse implementation outputs; not independent domain qualification"`
- `forward_output`, `reconstructed_output`: `id`, `profile`, `media_type`, `bytes`, `sha256`
- `checks`: `forward_format_validity`, `reconstruction_format_validity`, `selected_reconstruction_relation`; `forward_domain_validation: not_run`, `independent_implementation_equivalence: not_run`
- `qualification`: `not_claimed`
- `preformat` (with `--preformat native`): `mode`, `profile`, `original_bytes`, `formatted_output` (`id`, `profile`, `media_type`, `bytes`, `sha256`), `compared_input: "formatted_output"`, `typed_values{kept,total}`, `other_units_excluded`, `stable_when_formatted_again`, `original_relations{FORMAT-values,bytes}`

Read `request_id` from the command result. Use `--evidence complete` to retain the stage reports for the forward conversion, inverse and any preformatting.

`--json` prints the comparison plus `request_id`, `comparison_sha256`, `inventory`, `installation`, `installation_initial`, `evidence`, `run` and `message`. Other dimensions need an [assurance experiment](assurance.md).

## Measure, rules and model

`regen measure --help` lists the options for checking a customer converter, including both element lists. `rules`, `model`, `trace` and `capabilities` also accept `--help` or `-h` alone. See the [worked example](../adapters.md#measure-a-candidate).

```text
regen rules [--from FORMAT --to FORMAT]
    [--check TABLE.json [--source-model FILE] [--target-model FILE] [--root DIR]]
regen model --format FORMAT
regen model --check MODEL.json [--elements LIST.json --input FILE] [--root DIR]
regen measure --from FORMAT --to FORMAT --input FILE --output DIR
    [--candidate FILE] [--inverse] [--reference FILE
    [--reference-origin authored|engine:NAME|suite:NAME]] [--trace
    [--max-elements N]] [--explore] [--time N] [--evidence none|summary|complete]
    [--conversion MODE] [--capacity NAME] [--needs-config FILE] [--mapping FILE]
    [--loss FILE] [--destination FILE] [--root DIR] [--json]
regen measure --from NAME --to NAME --input FILE --candidate FILE --output DIR
    [--input-elements LIST.json] [--candidate-elements LIST.json]
    [--rules TABLE.json [--rule-trace TRACE.json]] [--source-model FILE]
    [--target-model FILE] [--inverse-candidate FILE] [--reference FILE ...] [--trace]
regen measure --from FORMAT --to FORMAT --cases CASES.json --output DIR
    [--expect-population SHA256] [--reference-origin ORIGIN] [--inverse]
    [--rules TABLE.json] [--source-model FILE] [--target-model FILE]
    [--conversion MODE] [--capacity NAME] [--needs-config FILE] [--mapping FILE]
    [--loss FILE] [--explore] [--time N] [--root DIR] [--json]
regen trace --from FORMAT --to FORMAT --input FILE [--candidate FILE] [--inverse]
    [the pair options of measure] [--conversion MODE] [--evidence LEVEL [--output DIR]]
    [--needs-config FILE] [--mapping FILE] [--loss FILE]
    [--max-elements N] [--capacity NAME] [--root DIR] [--json]
regen trace --steps STEPS.json [--evidence LEVEL [--output DIR]] [--needs-config FILE]
    [--mapping FILE] [--loss FILE] [--max-elements N] [--capacity NAME] [--root DIR] [--json]
rules, model, measure, trace and capabilities: [--detail summary|full] [--select PART]...
```

```sh
regen measure --from json --to toml --input examples/transformations/inputs/toml-compatible.json \
  --output measured --inverse
```

*Observed:* `Convert: 3 of 3 values, 3 of 3 names, 1 of 1 containers carried; 6 of 6 same value, 8 of 8 same class, 8 of 8 same place, 1 of 1 in order, 6 of 6 same spelling; 71 units not carried; restored: bytes; 9 of 16 rules exercised. Installed measured/regen-metrics.json.`

### Check a model, rule table or candidate

- `rules`: prints the rule tables this build holds with their table metrics (`regen.rule-tables/1`). `--check` analyzes a supplied `regen.adapter-rules/2` table against format models. If rules conflict, the command prints the analysis and exits 2.
- `model`: prints a `regen.format-model/2` and the conversions that read or write the profile; `--check` reads a supplied model and holds a supplied element list to it (`regen.format-model-check/1`).
- `measure` with `--candidate` measures any pair without running anything: a checked conversion, two formats this build reads, or a format it cannot read, named by `[a-z0-9][a-z0-9-]{0,31}` and measured from a supplied element list (`regen.element-list/1`). `--rules` and `--rule-trace` supply the candidate's own rule table and its account of the rule each element followed (`regen.rule-trace/2`); `--inverse-candidate` its own reconstruction. Numbers over a supplied list are stated as declared.
- `measure`: runs the compiled conversion, or measures a supplied `--candidate`, and installs `regen-metrics.json` (`regen.transformation-metrics/2`) at every level; `--cases` measures a frozen set into `regen-metrics-set.json` (`regen.transformation-metrics-set/2`) and `members/ID.metrics.json`; `--trace` adds `regen-trace.json` (`regen.element-trace/2`); `--explore` adds `explore.html`. `--evidence`, `--capacity` and the resource files act as on [`convert`](#normalize-and-convert): `summary` adds `regen-summary.json`, `complete` adds `regen-evidence.zip` with every conversion the run completed in its own stage, its converted file included. The converted file is not installed. `--records` and `--mode` are refused with the level that replaces them. `--conversion MODE` names the conversion where the two formats do not select one.
- `measure`, `roundtrip` and `trace` read compact records at every size and level: their products are the same bytes at `none`, `summary` and `complete`.
- A refused input behaves as `convert`: exit 3, nothing installed, prior output unchanged; with `--json` the failure document carries the refusal's metrics record. Inside `--cases`, a refused case is a counted outcome; when every case meets its `expect` predicate and none is missing or failed to measure, the command exits 0. When a case is missing, a measurement fails, or an `expect` predicate does not hold, the command still installs the set and member records and exits 4.

### Trace elements and select a view

`trace` accepts one transformation with the options of `measure`, or a chain of 1 to 15 conversions in a `regen.trace-steps/1` file (`{"format":"regen.trace-steps/1","steps":[{"from","to","input","candidate"}]}`). Supply `input` on the first step. Later steps read the previous output. A stated input that differs from it gives `chain_broken`; a document outside that shape gives `trace_steps`.

The trace (`regen.element-trace/2`) goes to standard output at every level, including in a pipe. At `--evidence summary` or `complete`, ReGen first installs the companion under `--output DIR` (the current directory by default). It replaces only a trace companion there. If another file has that name, the command refuses and prints nothing. Supply `--diagram NEW_DIR` (with optional `--diagram-depth summary|steps|structure|full`, default `full`) on single-hop or `--steps` chain traces to install a standalone multi-depth HTML transformation diagram book into a fresh directory while keeping standard output unchanged. `measure --trace` installs the trace of one transformation beside its metrics.

- `--detail summary` prints the record without its long parts (`regen.view/1`): every number with its denominator, basis, scope and checker, every caveat, the digest of the full record under `cite`, what was left out under `omitted`, and the parts to ask for under `more`. `--select PART` (repeatable, at most 16) prints named parts: `metric:ID`, `metric:PREFIX.`, `address:PREFIX`, `kind:KIND`, `ended`, `table:ID`, `member:ID` or a member name; a selector the record does not answer is `view_select`, exit 2. With either, `measure` prints the view of the record it installed. Default: `full`, the record.
- Every option, installed file, refusal, the metric catalogue and the record contracts: [transformation metrics](metrics.md). The measurement and trace schemas may still change between releases.

## Capabilities and MCP

```text
regen capabilities [--detail summary|full] [--select PART]...
regen mcp [--root DIR]
```

`capabilities` reads only the executable and prints `regen.capabilities/2` (summary under 3,328 bytes). It identifies the version, `package_sha256` (digest of the executable that printed it), compiled features, protocol revisions, server limits and views. In 2.1, `evidence` replaces the `modes` member of `regen.capabilities/1`.

Use `--select` to request specific parts:

- `operations`: each class, command, tool and record. See [Commands, MCP tools and skills](interfaces.md#operations).
- `formats`, `conversions`, `chains`, `resources`: readable formats and their features, conversions with inverse and rule table, intermediate formats and requirements resources.
- `evidence`: levels for `convert` and `normalize`, including the default, option, tool member, environment variable and companion names. Each operation also lists levels per transport.
- `records`: record files and `per_unit_source_bytes` for `measure`, `roundtrip` and `trace`.
- `schemas`, `limits`: schemas by `$id` and digest, and server limits.

`mcp` serves the operations of `capabilities` that name a tool as twelve Model Context Protocol tools on stdin and stdout. Calls return the records and refusals of the corresponding commands. An absolute `--root DIR` lets calls name files under that directory; the server writes no caller files. See [MCP server and adapter loop](mcp.md) for registration, protocol, tools and limits.

## Render and site

```text
regen render --input DATA.json --template DOCUMENT.html --output DIR
    [--source NAME=FILE ...] [--root DIR] [--capacity bounded|large] [--request ID] [--json]
regen site --config SITE.json --output DIR
    [--source NAME=FILE ...] [--root DIR] [--request ID] [--evidence none|summary|complete] [--json]
```

```sh
cargo +1.100.1 build --locked --offline -p regen-cli --no-default-features \
  --features site --bin regen
./target/debug/regen render --input examples/document/data.json \
  --template examples/document/page.html --output target/document-example
./target/debug/regen site --config examples/site/site.json --output target/site-example
```

```sh
./target/debug/regen site --config examples/site/site.json \
  --output target/site-workflow --json
```

```sh
./target/debug/regen render --input examples/build-report/data.json \
  --template crates/regen-cli/starters/report/report.html \
  --source components.html=crates/regen-cli/starters/shared/components.html \
  --source report.css.html=crates/regen-cli/starters/shared/theme.css \
  --source licenses.html=crates/regen-cli/starters/shared/licenses.html \
  --source reader.js=crates/regen-cli/starters/shared/reader.js \
  --output target/build-report-workflow --json
```

### Choose the template context and bind sources

`render` uses the generic `RenderProvider` with `Profile::Tera`, `regen.render-config/1`, HTML-text escaping and a safe quoted-attribute policy. It uses the baseline JSON parser, generic HTML parser, embedded common and document schemas and profile catalog. It generates no site configuration, metadata, locales, canonical URL, sitemap or source defaults.

`site` uses `SiteProvider` with its parsers and the additional site and static-inventory schemas. `site::Config::decode` reads the selected bytes as `regen.site-config/1`, preserving languages, complete translation sets, localized routes, mount, deployed/offline links, root context, explicit static inventory and adapted-original declarations.

- Template context. `render`: the input object's keys directly: `{"name":"Ada"}` serves `{{ name }}`; no `title`, `description` or `page` wrapper; the template owns HTML title and language. `site`: page data under `page` with required string `title`, `description`: `{{ page.title }}`; `{{ page.data.message }}` reads authored nested `data.message`; locale and routing namespaces.
- Required logical sources. `render`: `document.json` (exact input context), `document.html` (exact entry template); `--source` cannot replace either, portable case aliases included. `site`: configuration plus referenced shared, locale and page data, templates, assets, original sources, static inventory.
- File resolution. `render`: `--input`, `--template` root-relative. `site`: relative to the configuration file's parent, under the root: with `--config examples/site/site.json`, `en/home.json` means `examples/site/en/home.json`.
- Products. `render`: primary `document` at `index.html`; native `observations` at `regen-render.json`. `site`: one file per page, the declared assets and `sitemap.xml`. All evidence levels check escaping, output context, local links and fragments in HTML and unique keys in JSON. Other pages use the plain-text Tera context. The sitemap carries each HTML page's canonical address and its language alternates, including itself, in declared language order.
- Site data (`pages[].data`, `languages[].data`, `shared`, `root_context`): JSON, TOML (`toml11`) or YAML (`yaml12-core-single-string-keys`), by `data_formats` (`{NAME: "json"|"toml"|"yaml"}`) else the extension (`.json`, `.toml`, `.yaml`, `.yml`) else JSON. Captured with that media type and profile; TOML and YAML are converted by the checked conversions `toml-to-json-checked`, `yaml-to-json-checked`; origins of their values have basis `native_converted` and spans in the original file. A declared format that differs from the supplied artifact, or a `data_formats` name that is no selected data, refuses with `site_config`. TOML and YAML need the `toml` and `yaml` features (both default).
- Trust: never granted by a filename, `.html` suffix, local file or source override; no `safe` escape bypass for unreviewed HTML. `render`: environment and `trusted_safe_inputs` empty. `site`: configuration artifact ID `site-configuration`; its `trusted_safe_inputs` selects exact artifact IDs over the configuration, every selected value artifact and the complete template closure.

### Read the installed inventory and processing counts

- Output: `render --json` includes native template observations. For a site, `--json` returns `inventory` with each delivered `path`, `media_type`, `bytes`, `sha256` and asset `resource` (null for other products). For the site index, select `--evidence complete` and read `regen-site.json` from the private companion.
- Site `--json` also has `processing: {processors, guards}`. Each active `processors` key (`html`, `css` or `js`) reports `processed` (compactor invocations), `bytes_before`, `bytes_after`, `unchanged` and `discarded` (each a list of `{path, reason}`), `faults` (discarded count), `derived_created` and `derived_reused`. `guards` lists `{path, offset}` for whitespace decisions. This is build output, not `regen.run-summary/1`; the latter still binds the delivered files. See [the complete processing member](run-record.md#site-processing) for byte edits.
- For the `images` key, `processed` counts originals sent to the helper. `variants` counts installed variants; `derived_created` and `derived_reused` split that total. The plain-text summary includes the same counts and byte totals. A content-only edit can reuse variants without sending any originals to the helper. ReGen resolves each original relative to the configuration file; override one with `--source NAME=FILE`.

### Resolve overrides, dependencies and asset names

- Source JSON: never wrapped, normalized or reserialized through a generic value. Admitted: unique-key UTF-8 JSON objects, exactly representable Tera values (precise large integers included). Rejected, never coerced or filled: unsupported shapes, duplicate keys, lossy numeric conversion, missing referenced variables (`tera`: template rendering failed).
- Template numbers: JSON integer tokens and template integer literals must fit `[-9223372036854775808, 18446744073709551615]`. For two integer operands, check the result of each `+`, `-`, `*`, `/` and `%` before evaluating the next operation; integral results and all six integer comparisons are exact. Fractional quotients and operations with floating-point operands use binary64. Remainder truncates the quotient toward zero. Out-of-range integer results and zero divisors for `/` or `%` refuse with exit 2 (`invalid_input`), without replacing an installed result.
- A missing variable in a bare, negated or nested `if` condition stops rendering with exit 3 (`unsupported`). Test optional values with `{% if hold is defined and hold %}`. Direct interpolation of a missing value, such as `{{ hold }}`, returns exit 2 (`invalid_input`).
- Site `--source NAME=FILE`: overrides one logical resource's default file. `FILE` is root-relative, not config-relative: `--source en/home.json=alternate/home.json` replaces only that source.
- Template closure: includes, imports, parents are never scanned, downloaded or loaded from an ambient directory, and no alternate Tera parser guesses a target. Declare each with an extra `--source` under the exact logical name the template uses: `--source partials/nav.html=templates/nav.html`. `dependency_incomplete` (*observed*): one lies outside the declared closure; admission names the missing logical target or candidate group with `--source` guidance.
- Logical names: portable exact-path rules. `render_resource`: `--source` names `document.json`, `document.html` or anything under `regen-cli-controls/` (reserved for generated controls). Resource artifact IDs: `source-<sha256(logical_name_utf8)>`.
- Originals: exact opaque bytes under the opaque-copy profile; adapted origin mappings stay author-declared. Static inventory: declared external custody, not an observed copy or installed external tree.
- Assets: copied byte for byte unless [site compaction](../site.md#compact-a-site-build) is selected for CSS or JavaScript and passes its output check. Content addresses use the delivered asset bytes. Opaque media inferred from the declared destination: CSS, SVG, PNG, JPEG, WebP, GIF, AVIF, icons, JavaScript, fonts, JSON/XML/text, PDF, WASM; else `application/octet-stream`. No logical resource under conflicting resource kinds or media. No implicit image or font processing, data conversion or source-format adapter.
- Site example output: `index.html`, `bearbeiten/index.html`, `en/index.html`, `en/edit/index.html`, the declared stylesheet, font files and notices under `assets/`, and `sitemap.xml`. No JavaScript or network dependency.
- System fonts need no resource. Author duties, acceptance checks: [evidence](evidence.md#acceptance-examples). Context detail: [`regen-render` package page](../../crates/regen-render/README.md).

### Budget HTML validation and observation

`render --capacity` selects a [named capacity](#documentation-commands), default `bounded`, recorded as `convenience.capacity`. Both the renderer's own limits and the HTML checks bound the rendered page. The format validators of `render`, `site`, `graph` and `diagram` and the template insertion check account for page structure as well as length.

- The validity parse reserves 30 bytes per input byte before the native tokenizer starts (copied input, tokenizer strings, coalesced text and pending table text). Each native callback charges the tree node, attribute slot or vector it creates.
- The observed parse (`html::parse`) reserves 21 bytes per input byte and charges each ledger record (token, attribute, tokenizer step, diagnostic) and each node with its snapshot. The `render` observations and source units carry that ledger.

Both parses charge `memory_bytes` and refuse at the first excess (`limit_exceeded`), naming the capacity that would admit an upfront refusal. `limits.units` (1,000,000 in every named capacity) counts the observed parse's records and nodes and the validity parse's nodes. Appended text, vector growth and attribute slots cost bytes only.

*Measured* with a counting allocator (requested bytes, both buffers of a reallocation): on ReGen's graph pages and deployed guide pages, the validity parse held 3 to 22 bytes per input byte and charged 35 to 78. The observed parse held 5.5 to 82 and charged 54 to 148. The densest shape, a page of nothing but `<p>`, held 445 and charged 593 (observed) or 126 and 200 (validity). The former single factor reserved 512.

## Watch

```text
regen watch --input DATA.json --template DOCUMENT.html --output DIR
    [--source NAME=FILE ...] [--root DIR] [--http IP:PORT] [--export NEW_DIR]
    [--refresh read-only|disposable] [--interval-ms N] [--ticks N] [--json]
```

```sh
cargo +1.100.1 build --locked --offline -p regen-cli --no-default-features --features watch
./target/debug/regen watch --input examples/document/data.json \
  --template examples/document/page.html --output target/document-watch
```

```sh
cargo +1.100.1 build --locked --offline -p regen-cli --no-default-features \
  --features watch --bin regen
./target/debug/regen watch --input examples/build-report/data.json \
  --template crates/regen-cli/starters/report/report.html \
  --source components.html=crates/regen-cli/starters/shared/components.html \
  --source report.css.html=crates/regen-cli/starters/shared/theme.css \
  --source licenses.html=crates/regen-cli/starters/shared/licenses.html \
  --source reader.js=crates/regen-cli/starters/shared/reader.js \
  --output target/build-report-watch
```

Use `watch` for one document with a fixed set of sources. It combines the `render` renderer, `regen-dev::watch::Watch` and an inventory-only view. You supply no BuildPlan, launch identity or source declaration file. For site configuration, dynamic source and route changes, use `preview`.

- `--input`, `--template`, `--source NAME=FILE`: the only watched files, under the `render` logical-name rules. Several logical resources may share one captured physical file without copying its bytes. No recursive scan, shell hook or prerequisite discovery; generated files trigger no build.
- `--output DIR`: created or reused as installation directory; `index.html` and `regen-render.json` install under `current/`, replaceable by a later session; files outside `current/` stay untouched.
- `--export NEW_DIR` (default off): bounded output-only directory publisher for an independently configured static server: serve the export, not the source or installation root. Keeps complete generation/status relationships; stops on uncertain publication; no history archive. *Observed* layout: `g/<build_id>/descriptor.json`, `g/<build_id>/index.html`, `g/<build_id>/regen-render.json`, `__regen/status.json`.
- `--http IP:PORT` (default: no listener, local files only): needs `watch-http`. `--http 127.0.0.1:3000` starts the bounded loopback server and prints the installed generation URL. `view_bind`: not a numeric loopback IP (public addresses rejected). A refused bind selects no other port and leaves no started session. Source contract: port zero rejected; *observed:* `127.0.0.1:0` accepted, free port bound.
- `--refresh` (default `read-only`): `disposable` requires `--http` or `--export` and an authored `<script src="/__regen/client.js"></script>` in the template; no HTML rewritten after acceptance, no script injected.
- `--interval-ms N` (default 50): 25 to 60000. Between builds each tick reads only source metadata (length and modification time, plus status-change time and file identity on Unix or creation time on Windows); a change, a pending rebuild or the check every 2 seconds reads and hashes the bytes, and a file changed within 20 ms of a read is always checked by its bytes. `--ticks N` (default unbounded): finite poll bound, 1 to 86400.
- `watch_output`: output parent does not exist, or `--export` directory already exists. Output and export parents: real directories, not symlinks. Sources, output and export stay separate, portable case aliases included.

### Handle failed builds and serve the last good generation

- Failed render: the watcher keeps the last good installation, marks it stale and waits for a source change. If the HTTP server still serves that generation, the status line gives its URL. An obsolete build cannot replace it.
- In text mode, a failed build writes up to eight provider diagnostics per batch to stderr as `regen: build failed: provider <request> <node> <stage>: <severity> <code>: <message>`. The first span, when present, adds `; at bytes <start>..<end> of <artifact>`. After any omission count, the watcher prints `regen: build failed: <code>: <message>`.
- Installation or publication uncertainty, or a retained journal, stops the watcher: inspect `DIR/current` per [failure cases](installation.md#failure-cases).
- Identity: executable package observed once per invocation; each render uses the ordinary plan-bound deterministic request. Host launch and attempt identities are view metadata outside document and report bytes: unchanged inputs give identical bytes; an input reverted to the same source closure restores the same payload bytes under a new attempt identity.
- HTTP server: serves only admitted inventory resources and status; checks the exact Host/Origin/path boundary; GET and HEAD only. No filesystem fallback, browser build dispatch or dashboard authority.
- Site assets and exact files: a site preview stages and installs them through the same copy path as `regen run`. Their sources are watched by metadata and never read into memory; each installed copy is served from the preview's installation, in chunks, only while it is the file that was admitted (`Accept-Ranges: bytes`; one `Range: bytes=` range gives `206` with `Content-Range`, an unsatisfiable one `416`). Copied bytes count against no held-generation bound. After each installation with copies, standard error carries `regen: preview installed.` and the same inputs, installed files and copies counts as `regen run` prints.
- URLs: generation URL `/g/BUILD/index.html`. *Observed:* human line `Preview http://127.0.0.1:<port>/ (generation watch-<...>-<n>)`; JSON `url` carries `/g/<build_id>/index.html`, `preview_url` the root.
- Refresh client: keeps a stale last-good page on failed builds or unverifiable updates; producer restarts need manual navigation. Not for an editor, dashboard or stateful application.
- Stop: Enter cancels gracefully and shuts the listener down; installed files are retained (*observed*). Closed stdin does not stop a noninteractive watcher.

### Match events to the installed generation

Events have these *observed* members:

- `watch_started`: `output`, `export`, `http`, `refresh`, `launch_id`, `capture_limitations`
- `watch_status`: `url`, `preview_url`, `status`
- `watch_failure`: the structured failure document
- `watch_stopped`: `status`, `last_build`, `output`, `ticks`, `qualification: not_claimed`

`status` is `regen.disposable-view-status/1`: `launch_id`, `build_epoch`, `attempt_sequence`, `event_sequence`, `latest_attempt` (`installed`, `failed`, `cancelled`), `diagnostic` (`installed`, `build_failed`, `cancelled`), `last_installed` (`build_id`, `descriptor_sha256`, `inventory_sha256`, `entry`, `source_sha256`), `disposable`, `source_sha256`. Native status and last build are retained separately. Embedding: [`regen-dev` package page](../../crates/regen-dev/README.md).

## Graph

```text
regen graph --input FILE --output DIR [--root DIR] [--config FILE]
    [--select ID]... [--from ID --to ID --max-hops N] [--capacity bounded|large]
    [--request ID] [--json]
```

```sh
# Example producer, not an independently verified conversion. Directory must be NEW.
cargo +1.100.1 run --locked --offline -p regen-render --no-default-features \
  --features graph --example graph_consumer -- regen-graph-producer-example
cargo +1.100.1 build --locked --offline -p regen-cli --no-default-features \
  --features graph --bin regen

# Use the existing producer output byte-for-byte.
./target/debug/regen graph --input regen-graph-producer-example/graph/graph-data.json \
  --output regen-graph-view
./target/debug/regen graph --input regen-graph-producer-example/graph/graph-data.json \
  --output regen-graph-view --select A --select B --json
./target/debug/regen graph --input regen-graph-producer-example/graph/graph-data.json \
  --output regen-graph-view --select C --from A --to C --max-hops 4 --json
```

```sh
./target/debug/regen graph --input regen-graph-producer-example/graph/graph-data.json \
  --output target/graph-workflow --select A --select B --json
```

`graph` renders a read-only browser view with the existing graph provider. It adds no graph engine, evaluator or conversion engine. The view uses no JavaScript, network, assets or live layout service. It neither fetches external artifacts nor executes operations or checks.

- `--select ID` (default: all occurrences, `selected: []`): repeatable; `graph` only. The generated `selected` vector keeps argument order and repeated IDs (unsorted, not deduplicated); both enter configuration and request identity even when the displayed projection is unchanged. Every occurrence counts toward the selection bound.
- `--from ID --to ID --max-hops N` (default: no path, `path: null`): all three together. `N` is a strict unsigned decimal: `0` is valid; signs, whitespace, leading zeros, fractions, exponents and values beyond the node bound reject. No path, endpoint or cap is guessed.
- `--config FILE` (default: generated `regen.graph-config/1` with `Bounds::selected` of the selected limits, the same in both capacities): exact configuration bytes, the full selected-bounds interface. Cannot mix with `--select` or a path flag.
- `--capacity bounded|large` (default `bounded`): the [named capacity](#documentation-commands) of the whole run, stated as `convenience.capacity`. The graph provider declares the selected limits, so its render and its format validators run under them.

### Check whether the graph will fit

For each product, `graph::product_maximum` takes the smallest of `output_bytes`, `report_bytes` and one eighth of the [product budget](#choose-rendering-capacity-and-retained-records). This allows 4 MiB under `bounded` and 64 MiB under `large`. The input graph has the same bound because `graph-data.json` is its exact copy. ReGen measures every product before producing any of them.

A drawing fails if any page, overview, data copy or report exceeds the product bound, or if all products together exceed the product budget. Pages must also fit the [HTML admission](#render-and-site) validity parse and `units`. The node estimate counts one element per start tag because the page spells out every element, plus a text run before each tag and after the last.

A refusal (`limit_exceeded`, *graph drawing admission*) gives each product's size, the selected bounds and the capacity that would admit it. No installation is attempted. The graph tests draw the 576-occurrence packet lineage under `bounded` and check that its page exceeds 2,000,000 bytes.

- Bounds do not imply drawability: within `Bounds` (4,096 occurrences, 16,384 edges, 1 MiB of text), each prerequisite of an edge draws a path whose title repeats the edge and transformation identities. A graph of 4,000 occurrences and 80 edges with 3,900 prerequisites each (939,312 text bytes, 2,413,080 JSON bytes) measures an `index.html` of 144,662,875 bytes and a `regen-graph.json` of 110,771,360 and is refused under every capacity (*observed*). Draw a selection (`--select`).
- Admission: graph and configuration pass native duplicate-key-checking JSON admission before typed graph admission; the source graph is never reserialized through a generic JSON value.
- Occurrences: equal-content artifact occurrences stay distinct by occurrence ID; planned and observed lanes stay distinct.
- Rejected before host effects, prior output kept: invalid IDs, unknown occurrences, excessive selections, cycles, incompatible selection or configuration, unknown or incompatible flags, duplicate options other than `--select`.

### Inspect the full and filtered graph

- Installs `index.html` (full view, node links, exact occurrence/edge ledger), `filtered.html`, `graph.svg`, `graph-data.json` (exact raw source copy, not reconstructed JSON), `regen-graph.json` (binds source and configuration, full and filtered projections, optional path obligations, actual generated payload receipts).
- Filtering: keeps prerequisite boundary occurrences and hidden incoming counts; deletes no source members. A structural path's declared obligation closure is independent of display filtering and never establishes execution or admissibility.
- `--json` adds the unchanged graph report and the actual observed controls.

## Diagram

```text
regen diagram --input FILE --output DIR [--from regen|mermaid|plantuml|trace|workload|rollout|repo-graph|requirements|metrics|measurement]
    [--depth summary|steps|structure|full]
    [--to html|tikz|cetz|svg|png|regen|mermaid|plantuml] [--root DIR] [--config CONFIG.json]
    [--projection topology]
    [--view ID] [--capacity bounded|large] [--request ID] [--json]
```

- `--view ID`: the opening view for HTML, the only exported view with `--to tikz`, `--to cetz`, `--to svg`, `--to png`, `--to mermaid` or `--to plantuml`. Omit `--view` with `--to regen`. `--config CONFIG.json`: cannot mix with `--view`. Default: `regen.diagram-config/1`, theme `critx-ai-2026`, appearance `system`.
- Use `--depth summary|steps|structure|full` (default `full`) with [generated diagrams](diagrams.md#generated-transformation-and-deployment-diagrams). Select `--from requirements|metrics|measurement|rollout` for requirement links, outcome quantities, timing tracks or startup dependencies. The other generators read `trace`, `workload` and `repo-graph`. Other sources refuse `--depth` with `usage` (exit 2).
- Exit 2: `diagram_render` for a native validation or layout error, `diagram_exchange` for malformed exchange input or an ambiguous view selection, `diagram_source_*` / `diagram_workload_format` / `diagram_rollout_format` / `diagram_repo_graph_*` for malformed generated-diagram inputs. Exit 3: `diagram_exchange_unsupported` for a construct outside the selected profile, `diagram_unavailable` for a build without `diagram`, `diagram_png_unavailable` for PNG export without `diagram-png`.
- The default `regen.diagram/1` input supports [24 layouts](diagrams.md#layout-kinds). Select [Mermaid or PlantUML](diagrams.md#portable-source-notation) explicitly for text exchange. Both read and write `sequence` and `database_schema` (Mermaid `erDiagram` or PlantUML entities). Mermaid also reads `sankey-beta` or `sankey` and writes `sankey-beta`.
- HTML (default): installs `index.html`, `diagram-data.json` (original native source, imported model, or generated book) and `regen-diagram.json` (`regen.diagram-results/1`, `evidence_status: "presentation-not-evidence"`). `--json` returns `regen.diagram-publication/1` with `convenience.entry`, `destinations`, the `diagram` geometry and the installation outcome.
- Source outputs: `--to regen` writes the complete diagram. `--to mermaid` or `--to plantuml` writes one view; select it with `--view` for a diagram with several views. Omit `--config`. Text inputs, generated sources, and source outputs include `diagram-exchange.json`, bound by `exchange` in the command report.
- `--projection topology`: native or generated source to Mermaid or PlantUML only. The output is a graph, not the original typed view. `diagram-exchange.json` lists the source layout, pairs of original and emitted node IDs under `aliases`, and omissions under `omitted_from_text`. Ranges retain the original identifiers.
- `--to svg` and `--to png`: one `view-N-ID/figure.svg` or `view-N-ID/figure.png` per exported view. Select one with `--view` or `config.view`. PNG requires `diagram-png`; if missing, `diagram_png_unavailable` (exit 3) names the feature.
- TikZ and CeTZ: `view-N-ID/{figure,preview}.tex` or `.typ` per view. `--view` or `config.view` filters the output without renumbering. `--json` lists the installed paths and the first preview entry. No HTML or evaluation receipt.
- `--capacity bounded|large` (default `bounded`): the [named capacity](#documentation-commands) of the run, stated as `convenience.capacity` for HTML.
- Model, layouts, admission limits, receipt members: [diagram contract](diagrams.md#budgets).

## GSN

```text
regen gsn --input SET --source KEY=FILE [--source KEY=FILE ...] --output DIR
    [--root DIR] [--capacity bounded|large] [--request ID] [--json]
```

Supply a [case set](diagrams.md#linked-case-input) and exactly one original for each logical key. As with `diagram`, paths to files and the output directory are relative to `--root` (default `.`). The command reads no cited evidence. It requires `diagram` and has no MCP write tool.

`--json` returns `regen.gsn-publication/1` with `convenience.entry`, `files`, the transformation and installation outcomes, `evidence: "not_checked"` and `completeness: "not_assessed"`. Even with open claims, ReGen installs the diagram and [trace](diagrams.md#case-trace).

A missing source binding returns `dependency_incomplete` (4). A length or digest mismatch returns `gsn_binding` (2); supply the original the set names. Correct invalid records or references at `gsn_structure` (2). Native JSON, host path, `diagram_render` and capacity refusals still apply. The previous installation survives an input refusal.

## Formalizations

```text
regen formalizations --root DIR --spec FILE --output DIR [--format json]
```

The `diagram` feature supplies this command. Give `--spec` as a path relative to the root or an absolute path beneath it. Input file names in the specification are root-relative. Use regular files without symlinks and a separate output directory. A relative `--output` resolves under `--root`. To read a source tree without writing to it, give an absolute output path outside that tree under an existing parent directory.

Success replaces the output directory with `formalizations.md`, `formalizations-data.json` (`regen.formalizations/1`) and `composition.diagram.json` (`regen.diagram/1`). The default status is text. On success, `--format json` returns the specification ID, summary, output directory, file names and initial and final installation observations.

Use unique keys and only the fields defined by `regen.formalization-spec/1`. A minimal specification can declare an invariant before any results are available.

```json
{
  "format": "regen.formalization-spec/1",
  "id": "limits",
  "title": "Admission limits",
  "units": [{
    "id": "FM-01",
    "title": "Upper bound",
    "layer": "Admission",
    "summary": "The accepted count cannot exceed the configured limit.",
    "invariants_math": ["n \\le N"]
  }]
}
```

List `units` in strictly ascending ID order. Each needs `id`, `title`, `layer` and `summary`. Optional lists default to empty. Write `invariants_math` without dollar delimiters. Each `composes_with` entry supplies `to` (a declared ID), `label` and `rationale`. Optional top-level `description` introduces the fragment. `source_links` maps source paths to guide links relative to the including page.

| Unit field | Optional top-level input | Matching rule |
| --- | --- | --- |
| `lean_modules` | `lean_tsv` | Match named theorems by path suffix in `source:line` and name in `declaration`. Retain `result` and `axioms`. Skip anonymous `example` rows. |
| `rust_sources` | `kani_tsv` | Each source names a `path`. `kani_prefixes` matches the start of `harness`. `kani_harnesses` matches an exact harness or job. Group workspace selections and sum satisfied covers. |
| `rust_sources[].agreement_tests` | Rust source | Select test function names or `"*"` for every `#[test]` in the file. |
| `agreement_kinds` | `agreement_tsv` | Match `kind` and retain `cases` and `enumerated_domain`. Any nonzero `disagreements` stops generation. |
| `requirements` | `requirements_md` | Resolve explicit IDs and Rust `Implements:` and `Verifies:` tags against headings and requirement rows. |
| Lean and Rust paths | `assurance_case_json` | Match solution evidence, context citations and parent goals in `critx.assurance-case/1` or `/2`. |

ReGen reads a Lean theorem's proposition up to the top-level `:=`, `where` or first equation clause. It keeps nested patterns and set builders in the proposition.

`include_in_file_kani` defaults to true on each Rust source. Without selectors the unit receives every `#[kani::proof]` function in that file. To split a shared file across units, give each unit its own selectors. `kani_harnesses` accepts a function name, a qualified suffix or a full path. `kani_prefixes` matches the start of a function name or module path. A match on either list suffices. A selected TSV row also retains its source declaration when available. Set `include_in_file_kani` to false to keep only harnesses with selected rows. A source cover invocation and a satisfied cover are separate observations.

`require_complete_coverage` defaults to true. The units together must claim every theorem, harness and agreement row and every proof in each file with in-file selection enabled. Set it to false for a partial selection. Each explicit `kani_harnesses` name must still match a TSV harness or job or an enabled source declaration.

Invalid input or incomplete required coverage returns exit 2. Exceeding the file capture budget returns 5 and host I/O failures return 7. If installation returns 8, preserve the output and any recovery journal. Inspect the state with the reported `regen recover` command (`next.command` in JSON). For an external destination the recovery root is its parent directory.

The reader admits 4,096 file reads, 8 MiB per file, 64 MiB total, JSON depth 64 and 262,144 tokens per source. A TSV admits 64 columns, 65,536 data rows and 65,536 bytes per row. Split large inputs at 16,777,216 row comparisons or 64 MiB of joined records. The output limits are 64 MiB of JSON data, 32 MiB of Markdown and one [diagram book](diagrams.md#budgets) of up to 1 MiB.

## Documentation commands

```text
regen inspect --root DIR --inventory FILE --layout byte-inventory|artifact-inventory|regen-guide
    --session ID [--entry FILE] [--http IP:PORT]
regen docs-dev --source-root DIR --output NEW_DIR --session ID [--http IP:PORT]
    [--inputs-root DIR] [--resource-root DIR] [--source-routing FILE] [--glossary PATH --glossary-page ID]
    [--capacity bounded|large] [--evidence none|complete]
regen documentation [--capacity bounded|large] [--evidence none|complete] [--font-base-url https://HOST/PATH/]
    [--memo-cache DIR] [--glossary PATH --glossary-page ID] SOURCE_ROOT PREPARED_INPUT_ROOT NEW_ASSEMBLY_STAGE
    [RENDERER_RESOURCE_ROOT [SOURCE_ROUTING_JSON]]
regen documentation --record-showcase SOURCE_ROOT
```

`--glossary PATH --glossary-page ID` (together) names a `regen.glossary/1` file below the source root and the page it fills; `docs-dev` reads the same from the `glossary` member of `docs/guide-pages.json`, and refuses it named both ways. Annotation, references, the page, the record and the limits: [Glossaries and term help](glossary.md).

`--font-base-url` makes the guide load its Terminess subset from `<base><sha256>/` instead of shipping it below `guide/assets/fonts/<sha256>/`; the base is an absolute https directory URL.

### Choose rendering capacity and retained records

`site`, `run` and `preview` accept `--capacity`. See [component libraries and rendering limits](component-libraries.md) for `--library`, `--libraries-root` and `--limit`. On `run` and `site`, choose records with `--evidence`. A report project accepts `--capacity` and `--limit`, but no evidence selection.

`documentation` and `docs-dev` take `--evidence none` (default) or `complete`, then `REGEN_EVIDENCE`; both commands refuse `summary`. `site`, `run`, `documentation` and `docs-dev` refuse `--mode` with `removed_option` (exit 2): use `--evidence none` in place of `--mode quick`, or `--evidence complete` in place of `--mode dev` or `--mode full`.

`preview` keeps no records and takes no `--evidence`. Its `--mode` refusal is `removed_option` (exit 2): `remove --mode from preview; preview does not produce a record`.

| Capacity | Id | Reports | Memory | Products | Provenance | Default for |
| --- | --- | --- | --- | --- | --- | --- |
| `bounded` | `regen.site-capacity.bounded/2` | 16 MiB | 1 GiB | 32 MiB | 64 MiB | `site`, `run` or `preview` of a site, `graph`, `diagram`, `gsn`, `render` |
| `large` (hard maximum) | `regen.site-capacity.large/2` | 256 MiB | 16 GiB | 512 MiB | 1 GiB | `run` of a guide, `documentation`, `docs-dev`, `editor-session` |

| `--evidence` | `documentation` installs | `docs-dev` serves and keeps |
| --- | --- | --- |
| `none` (default) | The guide's pages, assets, downloads and sitemap, and the landing page | The pages; no records and no editor catalog |
| `complete` | The same pages, plus `guide/regen-site.json`, `guide/regen-site-pages/`, the offline packet, `adapter.json`, `native-inputs/` and the landing's inputs | The same pages; the records stay in the private generation directory beside `editor-session.json`, never served |

- Recorded with `complete`: `generation {capacity, limits, mode, omitted}` in `regen-site.json` and `adapter.json`.
- `--memo-cache DIR` (`documentation` only): explicit guide memo, keyed on the evidence selection too; stdout carries one outcome record: [incremental evaluation](operations.md#incremental-evaluation).
- If the selected capacity cannot accommodate the records or catalog, `docs-dev --evidence complete` prints `regen: warning: source inspection is not available for this generation:` with the observed and allowed quantities and any capacity that fits. It serves the pages and withdraws the earlier catalog. To build only pages, restart with `--evidence none`.
- `check_links` refuses a tree that carries `regen-tailored-build.txt`.
- Report formats: `regen.site-report/2`, `regen.site-page-report/3`, profile `2.0.0`. A single language index identifies each element’s own-language counterpart.

```sh
python3 scripts/documentation.py --case-sensitive-output --output target/regen-documentation
```

*Observed:* `inspect` with a missing flag is `usage`. Service behaviour, layouts, producer prerequisites, ceilings: [documentation producer](documentation.md).

## Run record commands

```text
regen evidence list FILE [--json]
regen evidence read FILE PATH [--expand]
regen evidence unpack FILE --output NEW_DIR
```

These commands require `evidence-zip`, included in the default build. Supply the `regen-evidence.zip` produced by `--evidence complete` as FILE ([run record contract](run-record.md)). Reading a record does not create another record.

Each command computes SHA-256 while copying FILE once to a private temporary file. ReGen's reader opens that copy. Allow space in the temporary directory for the copy (at most the 2 GiB archive limit) in addition to what the reader spools there. On Linux the copy is unnamed. Elsewhere the command removes its name immediately and reports the path if removal fails.

- A file already over the limit returns its length and `limit_exceeded` (exit 5) before copying starts. If it grows past the limit during copying, the command returns `changed_source` (exit 2) and writes nothing past the limit.
- An unreadable FILE gives `host_io` (exit 7). If the reader refuses to open the copy, the command preserves the reader's reason and code: `run_record` or `compact_record` (exit 2), `limit_exceeded` (exit 5) or `run_record_io` (exit 7).

### List members, read bytes or unpack the archive

- `list`: standard output, for a person: the record file's length and SHA-256, the operation and the producer as `manifest.json` states them, then the manifest's rows in manifest order with stage, role, path, bytes and SHA-256, one line each, written as they are listed. A column is padded to a fixed width, and a longer value is written whole. `manifest.json` has no row and is not among them. With `--json`, one JSON document of ReGen's own format `regen.evidence-list/1` (registered nowhere): `format`; `archive` with `bytes` and `sha256` of the file as it was copied and opened; `operation`; `producer` with `version` and `sha256`; `members`, the rows, each with `stage`, `role`, `path`, `bytes` and `sha256`.
- `read`: standard output holds exactly the bytes of the member at PATH and nothing else. PATH is the path of a row as `list` prints it, or `manifest.json`. Another path is refused with `evidence_path` (exit 2), and the message names `regen evidence list`. With `--expand`, a member of role `source-unit-table` or `output-unit-table` is written as `UnitRef[]`, one of role `dispositions` as its dispositions and one of role `provenance` as its provenance edges, as [limits and expansion](run-record.md#limits-and-expansion) defines them; the expansion is finished within its bounds before the first byte is written. `--expand` on any other member is refused with `evidence_expand` (exit 2), naming its path and role.
- `unpack`: the reader's extraction, as the [contract's table](run-record.md#names-and-levels) states it: a staging directory beside NEW_DIR, published under that name by rename. An existing entry or a link at NEW_DIR is refused (`run_record`, exit 2), and nothing is replaced. Standard output: the destination, the number of members written (`manifest.json` included) and their bytes, the record file's length and SHA-256. On Windows it is refused with `unpack_unavailable` (exit 3): read the members one by one, or extract the ZIP with any archive tool, which does not check the members against the manifest. If the destination was published and the result cannot be written, the refusal (`stdout`, exit 7) names the destination, which exists.
- Refusals: standard error `regen: <code>: <message>`, standard output empty. `list --json` writes the failure document to standard output instead. A failed write never appends a failure document to a partial listing or member.

### What a successful list, read and unpack mean

A successful `list`, `read` or `unpack` establishes three properties of the record as opened:

1. The archive is exactly the contract's ZIP profile within its limits. Reading and listing are bounded by those limits; unpacking is bounded as the contract states, writes only inside its staging directory and publishes it under the destination's name by rename.
2. Every member except `manifest.json`, which has no row of its own, has the length and SHA-256 of its manifest row, and no member is missing or extra.
3. The two control documents, `manifest.json` and `run.json`, keep the rules listed under [What opening a record establishes](run-record.md#what-opening-a-record-establishes); the guarantee covers these and no others: canonical closed JSON in the stated order; the stage grammar; exactly one run member; the operation, one of the contract's and the same in both; the operation's option names and each value's canonical spelling, with `command` and `kind` of `regen.site` and `regen.serve` one of their listed values; the manifest's inputs and outputs equal to their run bindings; and for each check its selection, its checker among the bindings and its observation pointer resolving to the stated outcome.

The bytes `read` writes without `--expand` are the member's bytes as they were opened; for a member with a row, the second point says they have that row's length and SHA-256.

Opening a record does not establish transformation correctness, authorship or whether the archive changed before the command opened it.

- The reader applies other rules, including layout rules, without extending these guarantees. Use an evidence examiner to assess the content against a policy.
- `list` prints the producer named in the manifest. The format carries no authenticated provenance.
- `list` and `unpack` print the length and SHA-256 of the file as copied and opened. Retain the digest where the record's holder cannot change it to detect later changes to the bytes.

No output of these commands calls a record, a stage or a member verified, checked or complete.

## Expert commands

Use expert commands to supply the controls and destinations explicitly. They return structured JSON and retain the installation receipt when they install a generation.

```text
regen build --root DIR --plan FILE --source ID=FILE ...
    --package FILE --descriptor FILE --runtime-closure FILE
    --request ID --output DIR [--payload-spool NEW_RELATIVE_DIRECTORY]
    [--memo-cache RELATIVE_DIRECTORY] [--json]
regen transform --root DIR --input FILE --config FILE --kind KIND
    --declaration FILE --request ID --output DIR --destination FILE
    [--schema FILE --profiles FILE] [--json]
regen extract-text --root DIR --input FILE --selection FILE
    --declaration FILE --request ID --output DIR --destination FILE
    [--schema FILE --profiles FILE] [--json]
regen verify-inventory --root DIR --inventory FILE --source ID=FILE ...
    [--capacity bounded|large] [--json]
regen recover --root DIR --output DIR
    [--action observe|finish-new|restore-old|cleanup] [--capacity bounded|large] [--json]
regen identity --root DIR --package FILE --descriptor FILE --runtime-closure FILE
regen executable-build [build arguments] --registration FILE
    --adapter-descriptor FILE --adapter ID
regen catalog --root DIR --catalog FILE [--json]
regen compiled-descriptor --root DIR --package FILE [--json]
regen site-descriptor --root DIR --package FILE [--asset-media JSON_FILE]
    [--capacity bounded|large] [--json]
regen site-build [build arguments] [--capacity bounded|large]
regen source-index --format FORMAT < source [--json]
regen editor-session --root DIR --report-root DIR --report FILE [--config SITE.json] [--source NAME=FILE ...] [--capacity bounded|large] [--json]
regen executable-identity --root DIR --registration FILE --adapter-descriptor FILE [--json]
regen executable-assure --root DIR --plan FILE --request ID
    --registration ADAPTER=FILE --adapter-descriptor ADAPTER=FILE
    [repeat registration/descriptor pairs] --source ID=FILE ...
    [--payload-spool NEW_RELATIVE_DIRECTORY] [--json]
```

```sh
./target/debug/regen --help
./target/debug/regen transform --root . --kind select \
  --input examples/baseline/input.json --config examples/baseline/select.json \
  --declaration examples/baseline/output-json.json --request example-json \
  --output regen-example-json --destination result.json --json
./target/debug/regen extract-text --root . \
  --input examples/baseline/input.json --selection examples/baseline/text-path.json \
  --declaration examples/baseline/output-text.json --request example-text \
  --output regen-example-text --destination title.txt --json
cmp examples/baseline/expected.json regen-example-json/result.json
cmp examples/baseline/expected.txt regen-example-text/title.txt
```

```sh
./target/debug/regen transform --root . --kind select \
  --input examples/baseline/input.json --config examples/baseline/select.json \
  --declaration examples/baseline/output-json.json --request expert-json \
  --output regen-example-expert-json --destination result.json --json

./target/debug/regen extract-text --root . \
  --input examples/baseline/input.json --selection examples/baseline/text-path.json \
  --declaration examples/baseline/output-text.json --request expert-text \
  --output regen-example-expert-text --destination title.txt --json
```

### Bind build inputs, descriptors and storage

- `transform`: `KIND` is `select`, `project`, `rename`, `collect`, `order`, `index` or `resolve`. `extract-text --selection`: selection file instead of a pointer.
- `build`: `--source ARTIFACT_ID=RELATIVE_PATH` bindings under the root. The descriptor file must be the exact `descriptor_json` bytes of the compiled JSON descriptor for that package. `--source` may omit declared exact embedded schema/profile resources, not data, configuration or declarations. [Build plans](operations.md#build-plans-and-dag-rules).
- `identity`: hashes the supplied identity inputs to help prepare a plan; qualifies nothing.
- `--schema`, `--profiles`: only `HostRoot::open_build_inputs` permits the embedded build-input convenience; held `open_artifacts` and `verify-inventory` require every actual physical source binding, even when output metadata matches embedded schema/profile bytes.
- `--payload-spool NEW_RELATIVE_DIRECTORY` (`build`, `site-build`, `executable-build`, `executable-assure`): [payload custody](installation.md#payload-custody).
- `--memo-cache RELATIVE_DIRECTORY` (`build`, `site-build`, `executable-build`): explicit memo cache below the root, disjoint from `--output`; [incremental evaluation](operations.md#incremental-evaluation).
- `recover`: without `--action` behaves as `observe` (*observed*); [recover actions](installation.md#recover-actions).
- `recover`, `verify-inventory`, and `site-build` default to `bounded/2`; use `--capacity large` to admit larger journals, inventories, or plan files. Recovery and inventory verification also work without the `site` feature.
- `verify-inventory` opens one explicitly bound file at a time and checks its length and SHA-256 against the inventory.
- `site-build` uses the ordinary build plan, source custody, and staged installation. `--capacity` sets the plan-loading budget; evaluation uses the limits in the plan. To obtain the descriptor for a named v2 capacity, pass `--capacity bounded` or `--capacity large` to `site-descriptor`; without the option, `site-descriptor` keeps its legacy operation limits.
- `catalog`: inert listing; no discovery, install, shell or retry.
- `executable-*`: optional `executable` feature, explicit local registration: [adapters](adapters.md#cli-commands), [`executable-assure`](assurance.md#supplied-provider-cli).
- `source-index`: reads bounded raw stdin without root authorization, adapters or files. *Observed* output: `regen.source-index/1` with `source_format`, `sha256`, `bytes`, `nodes[]` (`address`, `kind`, `start`, `end`, `occurrence`).

### Private editor catalog

For `site` or a site project built by `run`, select the installed output directory and the mounted index name. The default CLI includes the required `site` and `evidence-zip` features. For example:

```sh
regen site --root project --config sources/site.json --output public --evidence complete
regen editor-session --root project --report-root public --report regen-site.json \
  --config sources/site.json --json > project/editor-session.json
```

- `--config` selects the authored site configuration under `--root`. Repeat the build's `--source NAME=FILE` overrides, including template prerequisites. For `run`, pass the manifest's `config` and repeat its `resources` this way. Logical names resolve relative to the configuration; override files resolve relative to `--root`. The command does not discover project resources or authorize component libraries.
- `--report-root` names the installed tree under `--root`. Include any mount in `--report`, not in `--report-root`. The command checks the complete ZIP, installed products and copies, and the selected original artifacts against the run bindings and native index. A loose index cannot replace the ZIP in this mode. A different configuration, a missing binding or stale bytes prevent a catalog. Rebuild with `--evidence complete`; `editor-session` itself takes no `--evidence`.
- Without `--config`, `--source ARTIFACT_ID=FILE` binds individual originals explicitly. This mode also accepts a native index already present under the independently selected report root.
- On success, stdout contains `regen.editor-session/2`. The private report copy under `.regen/runs/OUTPUT/inspection/` and the catalog are not web assets. The catalog proposes source roots and binds the index by SHA-256. It grants no file access. Configuration mode registers the configuration, data, templates and declared originals, not copies or transformed assets. One editor source may contain at most 8 MiB. `--capacity` defaults to `large`; report and aggregate source limits still apply.

Serve the entire installed tree, excluding its private siblings. [Attach the editor and pair the Inspector](../edit-from-browser.md#attach-and-pair) with the exact loopback origin.

### Pair a live Markdown preview

Run `regen docs-dev --source-root . --output ../guide-preview --session guide-1 --evidence complete` from the ReGen checkout with a new output directory. In a trusted local VSCodium workspace, `regen.attach` selects the ready line's `editor_session`, separately authorized report directory and sources, and the exact `http://127.0.0.1:PORT` origin.

With the Linux launcher, **Always Pair This Folder** authorizes subsequent `--open` launches for this trusted single-folder workspace. `regen.forgetAutomaticPairing` revokes that choice. Manual attachments always ask.

Use `regen.openPaired` to open a paired preview or `regen.copyLink` to copy a one-use link for another browser. The link expires after 90 seconds. `regen.copyPairing` provides the manual code for the inspector popup. `regen.detach` ends the attachment. Keep the link, code and `editor-session.json` private.

The [development service](documentation.md#development-service) shows the current landing page or guide in a frame on that origin. Resolve only the installed generation. The landing page uses its own private `/2` catalog, checked against the live session and its registered `landing.html` template. Static sessions use `regen.editor-session/2`. Live guides use `regen.editor-session/3` to bind selected DOM paths to original Markdown byte ranges. A template selection still follows the template’s own span.

The private `markdown` list in `/3` identifies each page by `destination` and `source_artifact`. A `ranges` entry contains a dot-separated DOM child path, local tag name, normalized JSON pointer, start byte and exclusive end byte. Child positions count text nodes. The offsets refer to the saved UTF-8 Markdown, before any newline conversion. If a valid report identifies only the document, the editor opens it without selecting a range. A stale or inconsistent binding is a refusal.

## Inventory verification

Accepted `OutputInventory` (`regen.outputs/1`): every accepted output's ID, role, media type, profile, exact length, SHA-256 and kind, plus `disclosure_state: "unknown"`, `disclosures: []`, `source_carrying_codec: false`, `inverse_mode: primary_output_only` (*observed*). These values show neither that source or residual payload is absent nor that an inverse is unavailable: a generic compiled provider may emit source-carrying bytes whose disclosure semantics this host has not established. Installation results and destinations are separate records.

Retain the result's nested `inventory` object as a root-authorized JSON file (`INVENTORY.json`: caller-retained, not a shipped fixture or hidden generated registry), then supply every actual output binding:

```sh
./target/debug/regen verify-inventory --root . --inventory INVENTORY.json \
  --source result=regen-example-json/result.json --json
```

- Rejects missing, truncated, altered, duplicate or unexpected output bindings (*observed*). `dependency_incomplete`: a listed output has no binding. `source_type`: a binding is not an exact-length regular file. `inventory_digest`: a binding's SHA-256 differs from the inventory. `undeclared_source`: a binding names an artifact the inventory does not list.
- Method: reads and hashes the actual bytes; a manifest's asserted digest alone is not trusted. Establishes exact lengths and digests, not who produced the files.
- Success (*observed*): `disposition: completed`, `verification{request_id, artifacts[], total_bytes}`, `assurance: not_claimed`.

## Authored regression coverage

**Check it.** `cargo test --locked --offline -p regen-cli --features graph --tests` runs the integration targets below; `cargo test --locked --offline -p regen-cli --bin regen -- testing::mcp testing::skills` runs the full in-process MCP, parity, and skill matrices under `crates/regen-cli/tests/in_process/`.

- `render`, `site` ([`site.rs`](../../crates/regen-cli/tests/site.rs)): direct context, lookup spans, HTML and link semantics, exact values, template closure and prerequisites, multilingual routes, opaque assets and media conflicts, inventory receipts, payload determinism, path-independent requests, overrides, retained journals, overlaps, invalid data, ungranted safe/environment use, deployed, root-context, static-inventory and lineage semantics, human output, absent feature.
- `graph` ([`graph.rs`](../../crates/regen-cli/tests/graph.rs)): raw copies, receipts, equal-content occurrences, hidden prerequisites, failed/unknown findings, repeat installs, retained journals, rejections preserving prior output.
- `rules`, `model`, `measure` ([`measure.rs`](../../crates/regen-cli/tests/measure.rs)), compact records ([`compact_records.rs`](../../crates/regen-cli/tests/compact_records.rs)), `capabilities` ([`capabilities.rs`](../../crates/regen-cli/tests/capabilities.rs)), `--detail` and `--select` ([`views.rs`](../../crates/regen-cli/tests/views.rs)), `trace --steps` ([`trace_chain.rs`](../../crates/regen-cli/tests/trace_chain.rs)) and `mcp` ([`in_process/mcp.rs`](../../crates/regen-cli/tests/in_process/mcp.rs), [`in_process/mcp_parity.rs`](../../crates/regen-cli/tests/in_process/mcp_parity.rs); stdio boundary checks in [`mcp.rs`](../../crates/regen-cli/tests/mcp.rs), [`mcp_parity.rs`](../../crates/regen-cli/tests/mcp_parity.rs)): [transformation metrics](metrics.md#authored-regression-coverage), [MCP server](mcp.md#authored-regression-coverage). The commands the skills and [Commands, MCP tools and skills](interfaces.md) name: [`in_process/skills.rs`](../../crates/regen-cli/tests/in_process/skills.rs) (and [`skills.rs`](../../crates/regen-cli/tests/skills.rs) for the binary format table).

## Container mounts and users

The image runs as user 65532 and works in `/work`. Mount your project there with `:Z` for a private SELinux label. Use your host user and group IDs with rootful Docker, or `--userns=keep-id` with Podman. With rootless Docker, use `--user 0:0`: container root maps to your host user. The mapped user needs write access to the output directory. Use a local install for preview; the image serves no preview.
