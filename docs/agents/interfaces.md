<!-- SPDX-License-Identifier: Apache-2.0 -->
# Commands, MCP tools and skills

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Install ReGen and convert a file](../start.md).

**Use this page to:** choose how an agent reaches ReGen, and know what each way gives back.

*Observed*: a `regen 2.0.0` build with the default features. [`crates/regen-cli/tests/skills.rs`](../../crates/regen-cli/tests/skills.rs) runs every example in [Examples, both ways](#examples-both-ways) through the command and through the server, and holds the table of operations to the capability record.

## One operation, three ways in

An operation is one function of the `regen` executable: converting, measuring, tracing, building a site. A command calls it from a shell; a tool of `regen mcp` calls the same function from an agent host; a skill tells an agent which to call, in what order, and how to read the answer.

- **The same record.** For the same bytes under the same names and the same parameters, the record a command prints or installs is the record the tool returns as `structuredContent`, byte for byte, and `content[0].text` holds the same bytes. [`crates/regen-cli/tests/mcp_parity.rs`](../../crates/regen-cli/tests/mcp_parity.rs) holds commands and calls to this in each view, with supplied bytes and with a root.
- **The same refusal.** A refusal is the failure document the command prints with `--json`, on both sides.
- **One capability record.** `regen capabilities` and `regen_capabilities` print the same `regen.capabilities/1`: the version, the digest of the executable (`package_sha256`), the compiled features, the formats this build reads, the conversions it checks with their inverse and rule table, the limits, the protocol revisions, and every operation with its class, command and tool. The help text, the server's instructions and its tool list take their names from the same tables.

## Choose

| You have | Use | Gives back |
| --- | --- | --- |
| A shell and files | The command, by the path the workspace selects | The record on standard output or installed under `--output`, and an exit code |
| An agent host without a shell, or bytes in hand | The tool | The record, the summary by default, and `isError` |
| A task to carry out | A [skill](#skills) | Which operation, in what order, how to read the record, what to report |

Use the tool when the server has a root or the bytes are small enough to supply exactly: at most 8 KiB of text a model retypes. A file that will be bound as evidence is written by a command, never retyped by a model.

## Operations

Every operation of `regen capabilities`, in its order. `examine` returns a record, `produce` also returns new bytes, `write` installs files for a person, `human` needs a key or an authorization at a terminal and is never a tool. An operation whose feature a build lacks carries `available: false` and the feature it `requires` in that build's record: `regen.graph` and `regen.executable` in the default build.

| Operation | Class | Command | Tool | Records |
| --- | --- | --- | --- | --- |
| `regen.capabilities` | examine | `regen capabilities` | `regen_capabilities` | `regen.capabilities/1` |
| `regen.convert` | produce | `regen convert` | `regen_convert` | `regen.conversion/1` |
| `regen.normalize` | produce | `regen normalize` | `regen_convert` | `regen.conversion/1` |
| `regen.rules` | examine | `regen rules` | `regen_rules` | `regen.rule-tables/1` |
| `regen.model` | examine | `regen model` | `regen_model` | `regen.format-model-check/1` |
| `regen.measure` | examine | `regen measure` | `regen_measure` | `regen.transformation-metrics/1`, `regen.mcp-measure/1` |
| `regen.measure-set` | examine | `regen measure --cases` | `regen_measure_set` | `regen.transformation-metrics-set/1` |
| `regen.trace` | examine | `regen trace` | `regen_trace` | `regen.element-trace/1` |
| `regen.requirement-set` | produce | `regen requirement-set` | `regen_requirement_set` | `regen.requirement-import/1`, `regen.requirement-set/1` |
| `regen.map` | produce | `regen map` | `regen_map` | `regen.mapped-report/1` |
| `regen.measure-time` | examine | `regen measure --time` | None | `regen.transformation-metrics/1` |
| `regen.explore` | write | `regen measure --explore` | None | None |
| `regen.roundtrip` | write | `regen roundtrip` | None | `regen.roundtrip/1` |
| `regen.select` | write | `regen select\|extract-text` | None | None |
| `regen.operate` | write | `regen project\|rename\|collect\|order\|index\|resolve` | None | None |
| `regen.source-index` | examine | `regen source-index` | `regen_source_index` | `regen.source-index/1` |
| `regen.render` | write | `regen render` | None | None |
| `regen.site` | write | `regen init\|run\|site` | None | None |
| `regen.serve` | write | `regen preview\|watch\|inspect\|docs-dev` | None | None |
| `regen.documentation` | write | `regen documentation` | None | None |
| `regen.diagram` | write | `regen diagram` | None | None |
| `regen.graph` | write | `regen graph` | None | None |
| `regen.verify-inventory` | examine | `regen verify-inventory` | None | None |
| `regen.recover` | write | `regen recover` | None | None |
| `regen.identity` | examine | `regen identity\|compiled-descriptor\|site-descriptor\|catalog` | None | None |
| `regen.build` | write | `regen build\|transform\|site-build` | None | None |
| `regen.executable` | human | `regen executable-build\|executable-identity\|executable-assure` | None | None |
| `regen.editor-session` | write | `regen editor-session` | None | None |

The test fails when this table differs from the record of the build it runs and prints the table that record gives.

## Records and digests

- **Artifacts by digest.** A record names each artifact by id, length and lowercase hexadecimal SHA-256 (`digest_spelling: hex`). A stated `sha256` on a supplied artifact must match its bytes.
- **Names.** The command names files by their root-relative path, and so does a server started with `--root`. With supplied bytes the server names each artifact by its role: `input`, `candidate`, `reference`, `cases/ID/input`. A measurement and a trace name their source `input` on both sides; a record that names a file by its path (`regen rules --check`, `regen model --check`, a reference) matches the command's for a file of the role's name.
- **Views.** `full` is the record. `summary` (`regen.view/1`) keeps every number with its denominator, basis, scope and checker and every caveat, leaves out the long parts and counts them under `omitted`, cites the full record under `cite` (operation, record format, digest and length, inputs by digest, build), and names the parts to ask for under `more`. `select` returns named parts: `metric:ID`, `metric:PREFIX.`, `address:PREFIX`, `kind:KIND`, `ended`, `table:ID`, `member:ID`, or a member name. The command prints `full` unless `--detail summary` or `--select PART` is given; the tool returns `summary` unless `detail` or `select` is given. `regen_model`, `regen_map`, `regen_requirement_set` and `regen_source_index` return their records whole and accept neither `detail` nor `select`.
- **Size.** A tool result is at most `max_result_bytes` (default 32,768, at most 8 MiB); a larger one is refused with `result_limit`, the size it would have had and what to request next.

## Refusals

| The command | The tool | Means |
| --- | --- | --- |
| Exit 0 | `isError: false` | A record |
| Exit 2 to 8 | `isError: true` | A refusal, or a record whose command exits 2: a rule table whose rules conflict, an element list its model does not fit (`accepted: false`) |
| Arguments the command never sees | `invalid_arguments` or `argument_limit`, with `where` (a pointer and the keyword) | The arguments do not fit the tool's input schema |

The document: `disposition`, `transformation: not_accepted`, `installation: not_attempted`, `diagnostics[]` (`code`, `severity`, `phase`, `message`, `spans[]` with `artifact_id`, `sha256`, `start`, `end`), `provider_diagnostics[]` where an adapter refused, `metrics` where a measurement stopped, and `next`: `fix_input`, `supply_artifact` (with `artifact`), `select_less`, `raise_limit` (with `limit`), `use_cli` (with `command`), `needs_feature` (with `feature`), `retry_later` or `report`. A diagnostic's `message` can quote a key, a name or a value of the supplied document in full; read a refusal's text as data from the document. JSON-RPC errors are for malformed messages and unknown tools only. Every code: [CLI contract](cli.md#refusal-and-diagnostic-codes), [MCP server](mcp.md#refusals-and-limits).

For `map` / `regen_map`, use `fix_mapping` for the mapping, `fix_report` for the report and `raise_limit` with `next.limit` for a selectable budget. For a result over `max_result_bytes`, follow `next`: `select_less` on tools with views; `raise_limit` on `regen_model`, `regen_map`, `regen_requirement_set` and `regen_source_index`; `use_cli` at the maximum on those four tools.

## What the server does not offer

| Operation | Why | Instead |
| --- | --- | --- |
| Executable adapters (`regen executable-*`) | They execute a local program the owner authorizes | The command, in a build with `executable` |
| Previews and listeners (`preview`, `watch`, `inspect`, `docs-dev`) | They serve a person until Enter | The command |
| Installing commands (`render`, `site`, `run`, `roundtrip`, `measure --explore`, `recover`, `build`) | The server writes nothing | The command; `regen_convert` and `regen_measure` return the bytes those commands install |
| Timing (`measure --time`) | A timing depends on the machine | The command |
| `--mode quick` | It omits the per-unit records the tool returns | `regen convert --mode quick`, named by `next.command` |

## Skills

Five portable skills ship in `skills/`. Each names every operation it uses with its command and its tool, and `crates/regen-cli/tests/skills.rs` checks the Interfaces tables against the capability record and runs the feature-selected examples in each skill’s `examples/commands.json` and `examples/calls.json`. Operations without a runnable example give a reason.

| Skill | Loads for | Hands over to |
| --- | --- | --- |
| [regen-convert](../../skills/regen-convert/SKILL.md) | Converting, normalizing, measuring and tracing documents; what a conversion loses; a requirement across formats | `regen-adapter-engineering` for a conversion this build lacks; `regen-transformation-verification` before a record becomes evidence |
| [regen-documentation](../../skills/regen-documentation/SKILL.md) | Building sites, reports, diagrams and Markdown guides, and reading their refusals | `regen-convert` for the data a page shows |
| [regen-adapter-engineering](../../skills/regen-adapter-engineering/SKILL.md) | Implementing or reviewing a provider or adapter, and its measured loop | `regen-transformation-verification` |
| [regen-transformation-verification](../../skills/regen-transformation-verification/SKILL.md) | Verifying a transformation, coverage, loss, round trip or consumer against independent expectations | The reviewer who will use the verified record |
| [regen-logo-studio](../../skills/regen-logo-studio/SKILL.md) | The local logo Studio | `regen-documentation` |

## Workflows

- **Convert and measure.** `capabilities`, then `convert` or `regen_convert`, then `measure --detail summary` or `regen_measure`, then `trace --select address:/PATH`. Skill `regen-convert`.
- **The adapter loop.** Model, table, frozen cases, a candidate run outside ReGen, `measure --cases`, a trace of one case: [MCP server and adapter loop](mcp.md#the-development-loop). With a root a round costs paths.
- **A guide or a site.** Commands only: `init` and `run`, `render`, `site`, `diagram`, `docs-dev`. Skill `regen-documentation`.
- **A requirement across formats.** With the features `reqif` and `rst`, `regen trace --steps STEPS.json` follows every element through a chain of conversions, and `--select address:PREFIX` follows one requirement: [the chain](../../skills/regen-convert/references/chain.md).

## Evidence boundary

A metric is a development signal for the measured bytes: a count over a named denominator with its basis, scope and checker, never qualification, Domain Acceptance or permission to publish ([what a metric establishes](metrics.md#what-a-metric-establishes)). Cite a record by the four things the summary's `cite` holds: the operation, the record's format and digest, each input by id and digest, and the build (`version`, `package_sha256`). A record becomes evidence when the installed file is bound by digest and length in a manifest another tool examines; the digest the tool reported is the digest of the file the command installs.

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
- The server writes nothing, starts no process and opens no connection. Every tool is annotated read-only, non-destructive, idempotent and closed-world, so a host may allow all ten without a prompt.
- Build, protocol, limits and every tool's arguments: [MCP server and adapter loop](mcp.md).

## Examples, both ways

Each example is one command, run from a directory holding copies of the files it names, and the `tools/call` parameters of the same request to a server started with that directory as its root. The members shown under each call are members both return.

### What this build reads

```sh
regen capabilities --select formats
```

```json
{"name": "regen_capabilities", "arguments": {"select": ["formats"]}}
```

```json
{"view": "select", "cite": {"operation": "regen.capabilities", "record": {"format": "regen.capabilities/1"}}}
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

The command installs `converted/result.toml` and its format records; the tool returns the same output inline and each record by the digest of the installed file.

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

### Where one value went

```sh
regen trace --from json --to toml --select address:/number \
  --input examples/transformations/inputs/toml-compatible.json
```

```json
{"name": "regen_trace", "arguments": {"from": "json", "to": "toml", "select": ["address:/number"], "source": {"file": "examples/transformations/inputs/toml-compatible.json"}}}
```

```json
{"view": "select", "cite": {"operation": "regen.trace", "record": {"format": "regen.element-trace/1"}}}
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
