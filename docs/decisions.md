<!-- SPDX-License-Identifier: Apache-2.0 -->
# Design decisions and trade-offs

TOML has no null value. Try converting a JSON field set to `null` to see where ReGen stops:

```sh
echo '{"name":null}' > null.json
regen convert --from json --to toml --input null.json --output out
```

```text
regen: conversion: json_toml_null: JSON null has no native TOML value (byte 8)
regen: provider_operation: compiled provider did not complete
```

The refusal names the offending byte. An existing `out/` stays untouched.

## What ReGen reads

| Decision | Gives you | Costs you | Where |
| --- | --- | --- | --- |
| Name the inputs | No parent search or network discovery | Declare pages, includes and copies | [`host.rs`](../crates/regen-build/src/host.rs); [paths and roots](agents/cli.md#roots-paths-and-output-replacement) |
| Select formats explicitly | A `.txt` file can hold JSON | Supply `--from` and `--to` | [`format_cli.rs`](../crates/regen-cli/src/format_cli.rs); [`regen-formats`](../crates/regen-formats/README.md) |
| Keep exact values | `9007199254740993` retains every digit; missing, `null`, `false` and zero stay distinct | Each format needs its own reader | [`json.rs`](../crates/regen-formats/src/json.rs); [exact source values](agents/operations.md#exact-source-values) |
| Embed schemas | Offline checks | Supplied copies must match packaged bytes | [`regen-core` source](../crates/regen-core/src/lib.rs); [contracts](../crates/regen-core/README.md) |

## What ReGen does with it

| Decision | Gives you | Costs you | Where |
| --- | --- | --- | --- |
| Refuse a value with no counterpart in the target format | The diagnostic identifies the value instead of silently substituting another | Change the source or target | [`toml.rs`](../crates/regen-formats/src/toml.rs), [`yaml.rs`](../crates/regen-formats/src/yaml.rs); [refusals](agents/evidence.md#refusal-instead-of-substitution) |
| Reject unknown diagram fields | Typos stop the render | No private extension fields | [`diagram/model.rs`](../crates/regen-render/src/diagram/model.rs); [diagram contract](agents/diagrams.md#scope) |
| Bound each operation | An overrun stops the job rather than truncating output | Large inputs may need to be split | [`regen-core`](../crates/regen-core/src/lib.rs); [limits](agents/operations.md#limits) |
| Use one provider registry for explicit plans | Common checks for built-in and custom providers | Declare inputs, outputs and identity | [`regen-build`](../crates/regen-build/src/lib.rs); [operations](agents/operations.md#registry-and-execution-identity) |
| Stage before installation | A transformation refusal preserves the old result | Installation can fail separately | [Evaluation and installation](agents/installation.md#evaluation-versus-installation) |

### Bound the work per view

The [graph planner](agents/diagrams.md#graph-planner) tries different node orders and compares edges for crossings. Doubling the number of edges more than triples the number of pairs to consider: 12 edges form 66 pairs; 24 form 276. ReGen bounds that work before layout. The [diagram limits](agents/diagrams.md#budgets) are admission rules, not measured performance thresholds.

An overview allows 9 nodes and 12 edges. Some layouts impose tighter limits. Move detail into child views rather than shrinking labels or dropping relationships. A diagram allows 32 views and a child depth of 6. An assurance view allows 12 elements and 16 relations. If every view is an assurance case, a single diagram can link 128 views to a depth of 32. The output and memory limits still apply.

## What ReGen writes

| Decision | Gives you | Costs you | Where |
| --- | --- | --- | --- |
| Replace a dedicated output directory | New products do not mix with old files | Unrelated files disappear; an interruption may require `regen recover` | [`host.rs`](../crates/regen-build/src/host.rs); [installation states](agents/installation.md#installation-states) |
| Keep [run records](agents/run-record.md) on request | A plain conversion delivers only the product | Select `complete` to retain tracked units and provenance | [`provider.rs`](../crates/regen-formats/src/provider.rs); [report files](agents/formats.md#installed-report-files) |
| Count over named totals | Compare like units | No single ranking of converters | [`measure.rs`](../crates/regen-formats/src/measure.rs); [reading a metric](agents/metrics.md#reading-a-metric) |
| Identify shared parsers | `correlated_parser` exposes shared implementation | Independence requires a separate [experiment](agents/assurance.md) | [`measure/step.rs`](../crates/regen-formats/src/measure/step.rs); [`regen-formats`](../crates/regen-formats/README.md) |
| Embed fonts in standalone diagrams and explorers | Open one file offline | Larger pages can exceed HTML limits | [`measure_cli.rs`](../crates/regen-cli/src/measure_cli.rs); [budgets](agents/diagrams.md#budgets) |
| Separate observation from acceptance | A round-trip report states `qualification: not_claimed`; a diagram receipt states `presentation-not-evidence` | A reviewer decides whether the result meets the application’s requirements | [`format_cli.rs`](../crates/regen-cli/src/format_cli.rs), [`diagram.rs`](../crates/regen-render/src/diagram.rs); [evidence and authority](agents/evidence.md#separate-records) |

## Preview and extension

| Decision | Gives you | Costs you | Where |
| --- | --- | --- | --- |
| Serve the last good build | A failed save keeps the page visible | The page can lag behind the source | [`watch.rs`](../crates/regen-dev/src/watch.rs); [`regen-dev`](../crates/regen-dev/README.md) |
| Keep preview read-only on loopback | Pages cannot trigger writes or commands | [Edit from the browser](edit-from-browser.md) needs a paired editor | [`regen-dev` source](../crates/regen-dev/src/lib.rs); [preview](../crates/regen-dev/README.md) |
| Register executable adapters by path | Explicit control over what runs | Registration is manual; MCP file access needs a fixed root | [`executable.rs`](../crates/regen-build/src/executable.rs), [`mcp_cli.rs`](../crates/regen-cli/src/mcp_cli.rs) |
| Describe conversions in rule tables | Editing a table cannot change the converter | Tests must compare the table and code | [`rules.rs`](../crates/regen-formats/src/rules.rs) |

## How the workspace is built

At the workspace root, `cargo build` selects `regen-cli` and builds its dependencies. You get `regen` without compiling unrelated workspace members. Build the separate [image provider](../providers/site-images/README.md) with `cargo build -p regen-site-images`, or use `cargo build --workspace` to select every member.

The checkout pins Rust 1.100.1. The minimum compiler version depends on the package: Rust 1.100.0 for `regen-cli`, `regen-assets` and `regen-site-images`, and 1.98.1 for the other eight product libraries.

### Dependencies and defaults

| Decision | Gives you | Costs you | Where |
| --- | --- | --- | --- |
| Select library features in the CLI | On Linux x86_64 a minimal build links 32 packages, the default 180, counting `regen-cli` and its normal dependencies | Extra features require another build | [Feature sets](agents/features.md) |
| Keep `regen-dev/editor` in every CLI | Even the minimal `regen editor-session` can bind explicit sources to a report without an HTTP server | The minimal build still depends on `regen-dev`; `--config` needs `site` and `evidence-zip` | [Private editor catalog](agents/cli.md#private-editor-catalog) |
| Share contracts in `regen-core` | One definition of artifacts, limits and diagnostics | Changes affect every consumer | [`regen-core`](../crates/regen-core/README.md); [layers](agents/architecture.md#packages-and-owning-layers) |
| Keep extensions optional | Minimal builds omit `regen-assets` and `regen-db` | SQL dump conversion requires `sql` | [Crates](crates.md) |
| Pin toolchain and dependencies | `--locked` keeps resolved versions fixed | Upgrades require explicit changes | [Exact pins](../SECURITY.md#exact-pins) |
| Maintain parser forks | Tera and html5ever report what they read; the YAML scanner preserves line breaks | Maintain patches and provenance | [`template.rs`](../crates/regen-render/src/template.rs), [`html.rs`](../crates/regen-render/src/html.rs); [formats](agents/formats.md#feature-and-dependency-selection) |
| Share pure models | Native code and the browser run the same logic | A fixed WebAssembly interface | [`regen-state`](../crates/regen-state/README.md) |

Of the [workspace libraries](crates.md), only `regen-state` enables a feature by default. Building it directly for `wasm32` exports the built-in model interface without an extra flag. Use `--no-default-features` if you supply your own exports. On native targets, [`builtin-model-wasm`](agents/features.md#regen-state) adds no exports.

Workspace packages disable defaults on their ReGen dependencies so each consumer selects its own interface. For example, the CLI’s `site` feature selects `browser-host` to package the JavaScript host, not the WebAssembly model.

### Build time and executable size

The workspace disables incremental compilation in `dev`, `test` and `release`. Compiler caches such as sccache can reuse eligible compilations. A cache miss requires rebuilding the changed crate.

The `release` profile uses one code generation unit per crate and thin link-time optimization. The compiler can optimize across a whole crate and inline calls across crates, at the cost of less parallelism within each crate and more work at link time. Stripping symbols reduces executable size but leaves fewer function names in stack traces.
