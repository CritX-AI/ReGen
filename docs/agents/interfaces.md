<!-- SPDX-License-Identifier: Apache-2.0 -->
# Commands, MCP tools and skills

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Getting started: installing ReGen](../start.md).

Use the [operation table](#operations) to find the command and tool for a task. To compare their records, give both interfaces the same bytes, artifact names, parameters and view.

[`crates/regen-cli/tests/in_process/skills.rs`](../../crates/regen-cli/tests/in_process/skills.rs) (`cargo test --locked --offline -p regen-cli --bin regen -- testing::skills`) runs every example in [Examples, both ways](#examples-both-ways) through the command and through the server, and holds the table of operations to the capability record; [`crates/regen-cli/tests/skills.rs`](../../crates/regen-cli/tests/skills.rs) checks the published format feature table against the built binary.

## One operation, three ways in

A command calls a function of `regen` from a shell. Where an MCP tool exists, `regen mcp` exposes that same function to an agent host. A skill tells the agent which operations to call, in what order and how to interpret the result.

For the same request and record format, the record a command prints or installs matches the tool's `structuredContent` byte for byte. After installation, `regen convert --json` and `regen normalize --json` print a [receipt](../../crates/regen-cli/contracts/conversion-receipt.schema.json) (`regen.conversion-receipt/2`): `inventory` and `installation` are present at all evidence levels (including `none`), whereas `evaluation` (containing `evaluation.closure`) and `evidence.companion` appear only at `summary` and `complete`. The full `regen_convert` response (`regen.conversion/2`) includes the converted bytes inline; compare output digests across these formats, and check command-specific schemas in [Operations](#operations) and the [CLI contract](cli.md#output-channels) for other operations.

The tool repeats `structuredContent` in `content[0].text`. A refusal matches the failure document the command prints with `--json`. [`crates/regen-cli/tests/in_process/mcp_parity.rs`](../../crates/regen-cli/tests/in_process/mcp_parity.rs) (`cargo test --locked --offline -p regen-cli --bin regen -- testing::mcp`) compares each view with supplied bytes and with a root; [`crates/regen-cli/tests/mcp_parity.rs`](../../crates/regen-cli/tests/mcp_parity.rs) compares the stdio transports on malformed input.

### Choose

| You have | Use | Gives back |
| --- | --- | --- |
| A shell and files | The command, by the path the workspace selects | The record on standard output or installed under `--output`, and an exit code |
| An agent host without a shell, or bytes in hand | The tool | The record, the summary by default, and `isError` |
| A task to carry out | A [skill](#skills) | Which operation, in what order, how to read the record, what to report |

Use the tool when the server has a root or the bytes are small enough to supply exactly: at most 8 KiB of text a model retypes. A file that will be bound as evidence is written by a command, never retyped by a model.

## Operations

`regen capabilities` and `regen_capabilities` return the same `regen.capabilities/2` record. It identifies the version, executable digest (`package_sha256`), compiled features, readable formats, checked conversions with their inverses and rule tables, limits, protocol revisions and operations. Help text, server instructions and tool names come from the same tables.

The table follows the order of `regen capabilities`. Check `available: false` and `requires` for features missing from your build, such as `regen.executable` in the default build. The class tells you what to expect: `examine` returns a record, `produce` also returns new bytes, `write` installs files for a person, and `human` needs a key or authorization at a terminal and is never a tool.

| Operation | Class | Command | Tool | Records |
| --- | --- | --- | --- | --- |
| `regen.capabilities` | examine | `regen capabilities` | `regen_capabilities` | `regen.capabilities/2` |
| `regen.convert` | produce | `regen convert` | `regen_convert` | `regen.conversion-receipt/2`, `regen.conversion/2` |
| `regen.normalize` | produce | `regen normalize` | `regen_convert` | `regen.conversion-receipt/2`, `regen.conversion/2` |
| `regen.rules` | examine | `regen rules` | `regen_rules` | `regen.rule-tables/1` |
| `regen.model` | examine | `regen model` | `regen_model` | `regen.format-model-check/1` |
| `regen.measure` | examine | `regen measure` | `regen_measure` | `regen.transformation-metrics/2`, `regen.mcp-measure/1` |
| `regen.measure-set` | examine | `regen measure --cases` | `regen_measure_set` | `regen.transformation-metrics-set/2`, `regen.mcp-measure-set/1` |
| `regen.trace` | examine | `regen trace` | `regen_trace` | `regen.element-trace/2` |
| `regen.requirement-set` | produce | `regen requirement-set` | `regen_requirement_set` | `regen.requirement-import/1`, `regen.requirement-set/1` |
| `regen.map` | produce | `regen map` | `regen_map` | `regen.mapped-report/1`, `critx.coverage-report/1` |
| `regen.measure-time` | examine | `regen measure --time` | None | `regen.transformation-metrics/2`, `regen.timing/1` |
| `regen.explore` | write | `regen measure --explore` | None | None |
| `regen.edit` | produce | `regen edit` | `regen_edit` | `regen.edit-result/1`, `regen.edit-verification/1` |
| `regen.roundtrip` | write | `regen roundtrip` | None | `regen.roundtrip/2` |
| `regen.workload` | examine | `regen workload` | `regen_workload` | `critx.public-workload/1`, `critx.workload-review/2`, `critx.stack-verdict/1` |
| `regen.rollout` | examine | `regen workload --plan` | `regen_workload` | `critx.rollout-review/1` |
| `regen.select` | write | `regen select\|extract-text` | None | None |
| `regen.operate` | write | `regen project\|rename\|collect\|order\|index\|resolve` | None | None |
| `regen.source-index` | examine | `regen source-index` | `regen_source_index` | `regen.source-index/1` |
| `regen.render` | write | `regen render` | None | None |
| `regen.site` | write | `regen init\|run\|site` | None | None |
| `regen.serve` | write | `regen preview\|watch\|inspect\|docs-dev` | None | None |
| `regen.documentation` | write | `regen documentation` | None | None |
| `regen.diagram` | write | `regen diagram` | None | `regen.diagram-publication/1`, `regen.diagram-exchange/1`, `regen.diagram/1` |
| `regen.formalizations` | write | `regen formalizations` | None | `regen.formalizations/1`, `regen.diagram/1` |
| `regen.gsn` | write | `regen gsn` | None | `regen.gsn-publication/1`, `regen.gsn-trace/1`, `regen.diagram/1` |
| `regen.graph` | write | `regen graph` | None | None |
| `regen.verify-inventory` | examine | `regen verify-inventory` | None | None |
| `regen.recover` | write | `regen recover` | None | None |
| `regen.identity` | examine | `regen identity\|compiled-descriptor\|site-descriptor\|catalog` | None | None |
| `regen.build` | write | `regen build\|transform\|site-build` | None | None |
| `regen.executable` | human | `regen executable-build\|executable-identity\|executable-assure` | None | None |
| `regen.editor-session` | write | `regen editor-session` | None | None |
| `regen.evidence-list` | examine | `regen evidence list` | None | `regen.evidence-list/1` |
| `regen.evidence-read` | examine | `regen evidence read` | None | None |
| `regen.evidence-unpack` | write | `regen evidence unpack` | None | None |

If the table differs from the capability record of the build under test, the test fails and prints the table from that record.

For a direct conversion, match `mode`, `from` and `to` in `conversions[]`. For [indirect routes](cli.md#chained-conversion), match `from` and `to` in `chains[]` and pass the ordered intermediate formats as the `via` string. See [working models](../architecture.md#choosing-an-intermediate-representation) for `representation.model` and `representation.plain`. For a [diagram](diagrams.md#portable-source-notation), use `sources` and `targets` on the enabled `regen.diagram` operation. Diagrams are not data conversion pairs.

## Records and digests

- **Artifacts by digest.** A record names each artifact by id, length and lowercase hexadecimal SHA-256 (`digest_spelling: hex`). A stated `sha256` on a supplied artifact must match its bytes.
- **Names.** The command names files by their root-relative path, and so does a server started with `--root`. With supplied bytes the server names each artifact by its role: `input`, `candidate`, `reference`, `cases/ID/input`. A measurement and a trace name their source `input` on both sides; a record that names a file by its path (`regen rules --check`, `regen model --check`, a reference) matches the command's for a file of the role's name.

### Match the view and result budget

The command prints `full` unless you pass `--detail summary` or `--select PART`. Tools with views return `summary` unless you pass `detail` or `select`. `regen_model`, `regen_map`, `regen_requirement_set` and `regen_source_index` return their records whole and accept neither `detail` nor `select`.

- `full` returns the record.
- `summary` (`regen.view/1`) keeps every number with its denominator, basis, scope and checker, and every caveat. `omitted` counts the long parts left out. `cite` identifies the full record by operation, record format, digest and length, inputs by digest and build. `more` names the parts you can request.
- `select` returns named parts: `metric:ID`, `metric:PREFIX.`, `address:PREFIX`, `kind:KIND`, `ended`, `table:ID`, `member:ID`, or a member name.

The view and any encoded companion share `max_result_bytes` (normally 32,768 bytes; 8 MiB by default with `regen-evidence.zip`, also the maximum). A larger result returns `result_limit`, the size it would have had and what to request next.

## Refusals

| The command | The tool | Means |
| --- | --- | --- |
| Exit 0 | `isError: false` | A record |
| Exit 2 to 8 | `isError: true` | A refusal, a failed rule or model check (exit 2, `accepted: false`), or a failed case expectation (exit 4). A failed expectation still returns the measurement set. |
| Arguments the command never sees | `invalid_arguments` or `argument_limit`, with `where` (a pointer and the keyword) | The arguments do not fit the tool's input schema |

Read `disposition`, `transformation: not_accepted` and `installation: not_attempted` first. Each entry in `diagnostics[]` gives `code`, `severity`, `phase`, `message` and `spans[]` with `artifact_id`, `sha256`, `start` and `end`. Check `provider_diagnostics[]` if an adapter refused and `metrics` if a measurement stopped. Automate against codes and spans. Messages escape control characters and fit in 400 characters, but may quote sensitive input.

Follow `next`: `fix_input`, `supply_artifact` (with `artifact`), `select_less`, `raise_limit` (with `limit`), `use_cli` (with `command`), `needs_feature` (with `feature`), `retry_later` or `report`. For `map` / `regen_map`, distinguish `fix_mapping` from `fix_report`; `raise_limit` names a selectable budget in `next.limit`.

For a result over `max_result_bytes`, expect `select_less` for selectable views. A companion, a full `regen_measure_set` or a whole record from `regen_model`, `regen_map`, `regen_requirement_set`, `regen_source_index` or `regen_workload` may require `raise_limit` or `use_cli`. Distinguish tool refusals from JSON-RPC errors such as malformed messages or unknown tools. See [CLI contract](cli.md#refusal-and-diagnostic-codes) and [MCP server](mcp.md#refusals-and-limits).

## What the server does not offer

| Operation | Why | Instead |
| --- | --- | --- |
| Executable adapters (`regen executable-*`) | They execute a local program the owner authorizes | The command, in a build with `executable` |
| Previews and listeners (`preview`, `watch`, `inspect`, `docs-dev`) | They serve a person until Enter | The command |
| Source navigation (`editor-session`) | The catalog contains private paths and belongs to a local workspace | [Edit from the browser](../edit-from-browser.md) |
| Installing commands (`render`, `site`, `run`, `roundtrip`, `measure --explore`, `recover`, `build`) | The server installs nothing | The command; `regen_convert` and `regen_measure` return the bytes those commands install |
| Timing (`measure --time`) | A timing depends on the machine | The command |

## Skills

Five portable skills ship in `skills/`. Each names every operation it uses with its command and its tool, and [`crates/regen-cli/tests/in_process/skills.rs`](../../crates/regen-cli/tests/in_process/skills.rs) checks the Interfaces tables against the capability record and runs the feature-selected examples in each skill’s `examples/commands.json` and `examples/calls.json`. Operations without a runnable example give a reason.

| Skill | Loads for | Hands over to |
| --- | --- | --- |
| [`regen-convert`](../../skills/regen-convert/SKILL.md) | Converting, normalizing, measuring and tracing documents; what a conversion loses; a requirement across formats | `regen-adapter-engineering` for a conversion this build lacks; `regen-transformation-verification` before a record becomes evidence |
| [`regen-diagrams`](../../skills/regen-diagrams/SKILL.md) | Drawing native diagrams, exchanging Mermaid and PlantUML, and tracing GSN cases | `regen-documentation` to embed the drawing in a guide |
| [`regen-documentation`](../../skills/regen-documentation/SKILL.md) | Building sites, reports and Markdown guides or opening sources through the browser and editor extensions | `regen-convert` for page data; `regen-diagrams` for diagram sources |
| [`regen-adapter-engineering`](../../skills/regen-adapter-engineering/SKILL.md) | Implementing or reviewing a provider or adapter, and its measured loop | `regen-transformation-verification` |
| [`regen-transformation-verification`](../../skills/regen-transformation-verification/SKILL.md) | Verifying a transformation, coverage, loss, round trip or consumer against independent expectations | The reviewer who will use the verified record |

### Workflows

- **Convert and measure.** `capabilities`, then `convert` or `regen_convert`, then `measure --detail summary` or `regen_measure`, then `trace --select address:/PATH`. Skill `regen-convert`.
- **The adapter loop.** Declare a model and rule table, freeze the cases, run the candidate outside ReGen, then use `measure --cases` and trace one case. A registered root lets you supply paths instead of resending the bytes. See [MCP server and adapter loop](mcp.md#the-development-loop).
- **A guide, site or report.** Use `init` for site and report starters, `run` for projects and `docs-dev` for live guides. For source navigation, pair a complete build with the [extensions](../edit-from-browser.md). Skill `regen-documentation`.
- **A diagram or assurance case.** Use `diagram` for rendering and source exchange or `gsn` for linked case originals. Both write local files. Skill `regen-diagrams`.
- **A requirement across formats.** Using the default build (which includes `reqif` and `rst`), `regen trace --steps STEPS.json` follows every element through a chain of conversions, and `--select address:PREFIX` follows one requirement: [the chain](../../skills/regen-convert/references/chain.md).

## Evidence boundary

Cite the operation, record format and digest, each input by ID and digest, and the build (`version`, `package_sha256`) from the summary's `cite`. The tool reports the digest of the file the command installs. To use that file as evidence, bind its digest and length in a manifest for another tool to examine.

A metric counts over a named denominator with a basis, scope, and checker; see [what a metric establishes](metrics.md#what-a-metric-establishes) and [Evidence and authority](evidence.md) for interpretation boundaries.

## Register the server

```json
{
  "mcpServers": {
    "regen": {
      "command": "/absolute/path/to/regen",
      "args": ["mcp", "--root", "/absolute/path/to/project"]
    }
  }
}
```

- `--root` is optional and absolute. With it a tool reads `{"file": PATH}` under that directory as the commands read it; no request can name or change the root. Without it the server reads the bytes of each request and its own executable, for the package digest.
- The server writes no file of the caller's, starts no process and opens no connection; while `regen_convert`, `regen_measure`, `regen_measure_set` or `regen_trace` keeps a complete record it builds it in a temporary file, unnamed on Linux, elsewhere in a private directory removed after the call, which an interrupted server can leave behind. Every tool is annotated read-only, non-destructive, idempotent and closed-world, so a host may allow all ten without a prompt.
- Build, protocol, limits and every tool's arguments: [MCP server and adapter loop](mcp.md).

## Examples, both ways

Run each command from a directory containing copies of the named files. Start the server with that directory as its root. Each example gives the command, the equivalent `tools/call` parameters and selected members of both results.

### What this build reads

```sh
regen capabilities --select formats
```

```json
{"name": "regen_capabilities", "arguments": {"select": ["formats"]}}
```

```json
{"view": "select", "cite": {"operation": "regen.capabilities", "record": {"format": "regen.capabilities/2"}}}
```

### Convert JSON to TOML

```sh
regen convert --from json --to toml \
  --input examples/transformations/inputs/toml-compatible.json --output converted
```

```json
{"name": "regen_convert", "arguments": {"from": "json", "to": "toml", "source": {"file": "examples/transformations/inputs/toml-compatible.json"}}}
```

```json
{"record": {"conversion": "json-to-toml-checked", "output": {"id": "result.toml", "content": "\"number\" = 9007199254740993\n\"enabled\" = false\n\"name\" = \"Delta\"\n"}}}
```

The command installs `converted/result.toml` alone and keeps no record; the tool returns the same output inline, with `evidence` at level `none`.

### Keep the record of a conversion

```sh
regen convert --from json --to toml --evidence complete --json \
  --input examples/transformations/inputs/toml-compatible.json --output recorded
```

```json
{"name": "regen_convert", "arguments": {"from": "json", "to": "toml", "evidence": "complete", "source": {"file": "examples/transformations/inputs/toml-compatible.json"}}}
```

```json
{"record": {"output": {"id": "result.toml"}, "evidence": {"level": "complete", "origin": "explicit", "companion": {"id": "regen-evidence.zip", "media_type": "application/zip"}}}}
```

The command installs `recorded/result.toml` and `recorded/regen-evidence.zip`, the inventory, dispositions and provenance of the run with the parser bindings, and its `--json` result names the companion's path, length and SHA-256. The tool returns the same output and, as a second content item, the same archive as a base64 resource. `regen evidence read recorded/regen-evidence.zip format-dispositions.json --expand` prints its dispositions, one row for each part of the input. `--evidence summary` keeps `regen-summary.json` instead: the counts and digests, without per-unit rows.

### Measure the conversion

```sh
regen measure --from json --to toml --inverse --detail summary \
  --input examples/transformations/inputs/toml-compatible.json --output measured
```

```json
{"name": "regen_measure", "arguments": {"from": "json", "to": "toml", "inverse": true, "source": {"file": "examples/transformations/inputs/toml-compatible.json"}}}
```

```json
{"view": "summary", "cite": {"operation": "regen.measure"}, "record": {"disposition": "completed", "conversion": "json-to-toml-checked", "measured": {"oracle": "none"}}}
```


### Keep the record of a measurement

```sh
regen measure --from json --to toml --inverse --evidence complete --detail summary \
  --input examples/transformations/inputs/toml-compatible.json --output measured-record
```

```json
{"name": "regen_measure", "arguments": {"from": "json", "to": "toml", "inverse": true, "evidence": "complete", "source": {"file": "examples/transformations/inputs/toml-compatible.json"}}}
```

```json
{"view": "summary", "cite": {"operation": "regen.measure", "record": {"format": "regen.transformation-metrics/2"}}, "record": {"disposition": "completed", "conversion": "json-to-toml-checked"}}
```

The metrics are the same bytes at every level. At `complete` the command also installs `measured-record/regen-evidence.zip` and the tool returns the same archive as a second content item. Each conversion has its own stage in the archive.

`regen evidence read measured-record/regen-evidence.zip forward/result.toml` writes the converted file. Use `inverse/result.json` for the reconstruction and `forward/format-dispositions.json --expand` for the dispositions behind the counts. To install the converted file separately, use `regen convert`.

### Where one value went

```sh
regen trace --from json --to toml --select address:/number \
  --input examples/transformations/inputs/toml-compatible.json
```

```json
{"name": "regen_trace", "arguments": {"from": "json", "to": "toml", "select": ["address:/number"], "source": {"file": "examples/transformations/inputs/toml-compatible.json"}}}
```

```json
{"view": "select", "cite": {"operation": "regen.trace", "record": {"format": "regen.element-trace/2"}}}
```

### A chain of three conversions

```sh
regen trace --steps skills/regen-convert/examples/steps.json --detail summary
```

```json
{"name": "regen_trace", "arguments": {"steps": [{"from": "json", "to": "json", "source": {"file": "examples/transformations/inputs/toml-compatible.json"}}, {"from": "json", "to": "toml"}, {"from": "toml", "to": "json"}]}}
```

```json
{"view": "summary", "record": {"title": "json-rfc8259-unique-utf8 to json-rfc8259-unique-utf8 in 3 steps"}}
```

### A value the target cannot hold

```sh
regen measure --from json --to toml --json \
  --input examples/transformations/inputs/null.json --output refused
```

```json
{"name": "regen_measure", "arguments": {"from": "json", "to": "toml", "source": {"file": "examples/transformations/inputs/null.json"}}}
```

```json
{"disposition": "unsupported", "installation": "not_attempted", "metrics": {"disposition": "unsupported"}, "next": {"action": "fix_input"}}
```

The command exits 3 and installs nothing; the tool answers with `isError: true`. The adapter's own code, `json_toml_null`, and the span of the `null` are under `provider_diagnostics`.
