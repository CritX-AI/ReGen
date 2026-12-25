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

The refusal names the offending byte, and an existing `out/` directory stays untouched. Every architectural choice below — from explicit format selection and intermediate representations to multi-hop `--via` chain transformations and staged outputs — follows that fail-closed boundary.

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

The [graph planner](agents/diagrams.md#graph-planner) tries different node orders and compares edges for crossings. Doubling the number of edges more than triples the number of pairs to consider: 12 edges form 66 pairs; 24 form 276. ReGen bounds that work before layout, treating the [diagram limits](agents/diagrams.md#budgets) as admission rules rather than measured performance thresholds.

An overview allows 9 nodes and 12 edges, and specialized layouts impose tighter bounds; move detail into child views rather than shrinking labels or dropping relationships. A diagram allows 32 views and a child depth of 6, while an assurance view allows 12 elements and 16 relations. If every view is an assurance case, one diagram can link 128 views to a depth of 32 within the output and memory budgets.

## Intermediate representations

A CSV export can list a child requirement before its parent. Copying the parent ID into a plain JSON array only needs the current row; checking that the parent exists requires every ID in the table. Both conversions start with CSV and end with JSON, yet they choose different intermediate representations (IRs) so memory use scales only with what the operation must verify.

### Compare two conversions of the same table

Save a two-row table as `readings.csv`:

```csv
Key,Body,Parent
TEMP.1,Read the sensor.,TEMP.2
TEMP.2,Keep sampling.,
```

Save the column roles as `mapping.json`, where `existing` requires a declared row for every named parent:

```json
{
  "format": "regen.records-mapping/2",
  "sets": [{
    "records": "", "type": "req", "id": "Key", "text": "Body",
    "links": {
      "Parent": {"type": "parent", "direction": "outgoing", "endpoints": "existing"}
    }
  }]
}
```

Run both conversions into dedicated output directories:

```sh
regen convert --from csv --to json --input readings.csv --output rows --evidence none
regen convert --from csv --to json --input readings.csv --output model --evidence none \
  --conversion csv-table-to-requirements --mapping mapping.json
```

In `rows/result.json`, the first object holds `"Parent":"TEMP.2"`. In `model/result.json`, the verified relationship sits at `/links/parent/TEMP.1/TEMP.2`. If you delete the second row and re-run both commands, the plain array still copies the string, whereas the [table mapper](../crates/regen-formats/src/requirements/convert/records/table.rs) refuses the dangling endpoint with `records_identifier` and leaves the earlier `model/` directory intact.

### Read the route before sizing the job

Inspect `regen capabilities --select conversions --select chains` and match `mode`, `from`, and `to` together. [`Route::select`](../crates/regen-formats/src/route.rs) names the working model, while `Route::plain` reports how a direct file conversion runs under `--evidence none`:

| Mode | `representation.model` | `representation.plain` |
| --- | --- | --- |
| `csv-to-json-checked` | `records` | `record-stream` |
| `csv-table-to-requirements` | `requirements-view` | `buffered` |

The [CSV stream reader](../crates/regen-formats/src/csv/stream.rs) reuses buffers for the header, current record, and input chunk, keeping peak memory proportional to record width rather than row count; a malformed final row still prevents installation of the staged output. By contrast, `requirements-view` buffers all rows and link indices in memory so forward references resolve cleanly, and `sql-sort` spills sorted runs to disk when [SQL dumps](formats.md#allow-scratch-space-for-sorting) exceed the in-memory sort budget.

### Keep a direct path when it suffices

When a pair needs no shared domain graph, ReGen converts directly without lossy detours. For JSON to TOML, [`json::Document`](../crates/regen-formats/src/json.rs) borrows exact number tokens from the input and [`toml::from_json_checked`](../crates/regen-formats/src/toml.rs) writes verified 64-bit signed integer digits directly — avoiding binary64 rounding on `9007199254740993` — while refusing `null` at the exact value offset.

Shared models appear only where multiple syntaxes denote the same domain structure: ReqIF, Sphinx-Needs, and SysML readers share [`requirements::view::View`](../crates/regen-formats/src/requirements/view.rs) with `Spanned<T>` byte ranges, deployment profiles share `critx.workload-spec/2`, and [diagram exchange](diagrams.md#exchange-diagrams) uses [`Book`](../crates/regen-render/src/diagram/model.rs) so parallel labeled transitions between two states never collapse into one edge.

### Connect adapters through an encoded format

A [conversion chain](convert.md#convert-through-an-intermediate-format) connects existing verified readers and writers by passing actual canonical encoded bytes from one step to the next rather than inventing an unchecked pairwise shortcut. Passing JSON Lines `--via json` to YAML transmits a JSON array of records; passing SysML `--via json` to YAML transmits a JSON requirements view whose package and link structure the SysML writer can reconstruct on the return trip.

[`Chain::convert`](../crates/regen-formats/src/route/chain.rs) holds the current buffer only while constructing the next step's bytes, then drops the prior buffer while retaining its byte length and SHA-256 digest. Every intermediate product counts against the run's output byte ceiling even though ReGen installs only the final file, and any refusal at any hop halts the chain immediately without retrying another route. Pass `--via auto` to pick an advertised route from `chains[]`, and use [`regen trace --steps`](convert.md#trace-a-chain) or [`regen measure`](metrics.md) when you need per-hop provenance and rule counts.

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

At the workspace root, `cargo build` selects `regen-cli` and builds its dependencies so you obtain `regen` without compiling unrelated members. Build the standalone [image provider](../providers/site-images/README.md) with `cargo build -p regen-site-images`, or pass `cargo build --workspace` to compile every crate. The checkout pins Rust 1.100.1; `regen-cli` and `regen-site-images` require Rust 1.100.0, while the eight product libraries build on Rust 1.98.1 or newer.

### Dependencies and defaults

| Decision | Gives you | Costs you | Where |
| --- | --- | --- | --- |
| Select library features in the CLI | On Linux x86_64 the minimal build includes 32 packages and the default build includes 221, counting `regen-cli` and its normal dependencies | Extra features require another build | [Feature sets](agents/features.md) |
| Keep `regen-dev/editor` in every CLI | Even the minimal `regen editor-session` can bind explicit sources to a report without an HTTP server | The minimal build still depends on `regen-dev`; `--config` needs `site` and `evidence-zip` | [Private editor catalog](agents/cli.md#private-editor-catalog) |
| Share contracts in `regen-core` | One definition of artifacts, limits and diagnostics | Changes affect every consumer | [`regen-core`](../crates/regen-core/README.md); [layers](agents/architecture.md#packages-and-owning-layers) |
| Keep extensions optional | Minimal builds omit `regen-db` | SQL dump conversion requires `sql` | [Crates](crates.md) |
| Pin toolchain and dependencies | `--locked` keeps resolved versions fixed | Upgrades require explicit changes | [Exact pins](../SECURITY.md#exact-pins) |
| Maintain parser forks | Tera and html5ever report what they read; the YAML scanner preserves line breaks | Maintain patches and provenance | [`template.rs`](../crates/regen-render/src/template.rs), [`html.rs`](../crates/regen-render/src/html.rs); [formats](agents/formats.md#feature-and-dependency-selection) |
| Share pure models | Native code and the browser run the same logic | A fixed WebAssembly interface | [`regen-state`](../crates/regen-state/README.md) |

Of the [workspace libraries](crates.md), only `regen-state` enables a default feature so direct `wasm32` builds export the built-in model interface automatically; pass `--no-default-features` if you supply custom exports. Workspace packages disable defaults on internal ReGen dependencies so each consumer selects only its required surface.

### Build time and executable size

The workspace disables incremental compilation in `dev`, `test`, and `release`; compiler caches such as sccache reuse eligible crate builds while a cache miss recompiles the changed crate cleanly. The `release` profile uses one code generation unit per crate and thin link-time optimization to inline across crate boundaries, trading link-time work and stripped symbol tables for a smaller single-file binary.
