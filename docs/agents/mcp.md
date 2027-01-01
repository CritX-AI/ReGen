<!-- SPDX-License-Identifier: Apache-2.0 -->
# MCP server and the adapter loop

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Getting started: installing ReGen](../start.md).

Register `regen mcp` to convert supplied bytes or measure an adapter's output. If you want to pass file names instead, select the project root at launch. Call `regen_capabilities` first to check which formats and conversions the executable supports.

The server exposes each operation of [`regen capabilities`](interfaces.md#operations) that names a Model Context Protocol tool. For the same bytes, names, parameters and view, a tool returns the record its command prints or installs, or the refusal the command prints with `--json`. See [Commands, MCP tools and skills](interfaces.md) for paired examples.

Read `serverInfo.version` in the response to identify the running server. It can differ from the `regen` on your shell’s `PATH`.

## Build and register

The [prebuilt executable](../start.md#install-a-prebuilt-executable) and the default build of `regen-cli` include `regen mcp`. The `mcp` feature adds no dependency: the protocol uses `serde_json` and the standard library.

Install with `cargo install --locked regen-cli` to use the dependency versions tested for this release. The executable is in Cargo's bin directory (`~/.cargo/bin` by default). Alternatively, build from a checkout with the locked dependencies already cached:

```sh
cargo build --locked --offline --release -p regen-cli
```

The checkout build writes `target/release/regen`. Register the absolute path to the executable you installed or built. The server reads no configuration and needs no environment; `--root` is optional:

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

`regen mcp` accepts only `--root DIR`. Any other argument or a nonabsolute root gives `usage`, exit 2 (*observed*). A build without the feature returns `mcp_unavailable`, exit 3.

### Choose which files the server can read

With `--root`, a call can supply `{"file": PATH}`. The server applies the command's capture rules and limits: root-relative paths, no symbolic links. Records use those same root-relative names. No request can select or change the root. Without a root, supply the artifact bytes in the request. The server reads its own executable once to bind the package identity in evaluation records.

The server starts no process, opens no connection and writes no caller files. For a complete record, `regen_convert`, `regen_measure`, `regen_measure_set` and `regen_trace` use a file in the system's temporary directory. On Linux the system removes the unnamed file (`O_TMPFILE`) when the call ends, even if the server is killed. Elsewhere the server removes a private directory after the call; an interruption can leave it behind.

Use commands for `--output`, `--explore`, `--time`, executable adapters, sites and previews. See [what the server does not offer](interfaces.md#what-the-server-does-not-offer).

## Protocol

Send JSON-RPC 2.0 messages one per line on stdin. The server reserves stdout for responses, one per line. A single process supports both request styles:

- **Revision `2026-07-28`, without a handshake.** A request whose `params._meta` names `io.modelcontextprotocol/protocolVersion` and carries `io.modelcontextprotocol/clientCapabilities` is served on its own: `server/discover`, `tools/list`, `tools/call`. Each result begins with `"resultType":"complete"` and the server's identity under `_meta`; the discovery result and the tool list carry `ttlMs: 300000` and `cacheScope: public`. Another version named there is answered with error `-32022` and the versions served; `ping` is no method of this revision.
- **Revisions `2025-11-25` and `2025-06-18`, after `initialize`.** `2025-11-25` is announced, `2025-06-18` is served when asked, and any other requested revision is answered with `2025-11-25`. Served: `initialize`, `notifications/initialized`, `ping`, `tools/list`, `tools/call`, `notifications/cancelled`; capabilities: `tools`. `ping` is answered at any time, also before `initialize` and while a call runs (*observed*).

### Handle protocol errors and outstanding calls

JSON-RPC errors use fixed messages. Distinguish them from [tool refusals](#refusals-and-limits), which arrive in a result with `isError: true`.

| Error | Trigger |
| --- | --- |
| `-32600` | `tools/list` or `tools/call` before a required `initialize` (`not initialized`), a second `initialize`, a batch, a wrong `jsonrpc` member, an ID other than a string or integer, an ID still in use, or a request line over 8 MiB |
| `-32601` | A method outside the selected revision |
| `-32602` | An unknown tool, a cursor, `initialize` without `protocolVersion`, `server/discover` without `_meta`, or `params` or `arguments` that are not objects |
| `-32700` | A line that is not JSON; the response ID is `null` |

Match responses by ID; they arrive as calls finish. One call runs and four can wait. The server immediately refuses a further call with `busy` (`next: retry_later`). On stdin EOF it finishes admitted calls and exits 0.

A cancelled request gets no response. The server drops a waiting call. For a running call it requests cancellation and discards the result. A measurement stops at its next check; a conversion already in progress finishes first.

## Tools

`regen_capabilities` lists the [profiles](formats.md#profiles) for structured data, CSV and TSV tables, SQL dumps, markup (including plain reStructuredText, AsciiDoc and YAML/TOML front matter), requirements, deployment, configuration management and CritX Foundation records. The default build includes the narrower `binder` and `add-bundle` readers. The names `cert-policy` and `critx-cert-policy` both select `policy`. `conversions` lists direct modes; `chains` lists available [indirect routes](../convert.md#convert-through-an-intermediate-format). For `regen_convert`, set `via` to `"auto"` or to a comma-separated intermediate list in input-to-output order. `regen_convert` also reads SysML v2 element arrays (`sysml-json`, included by default); `"to":"json"` writes the [requirements view](formats.md#sysml-v2-element-arrays).

The CSV adapters exchange one SQL table in row order. For SQL dumps (`sql`, included by default), `regen_convert` accepts `sql-pg` and `sql-sqlite` in memory and adds `strict` and the `sql` selection; use `regen convert` to stream large dumps. For a dump source, `strict: true` refuses statements the reader would omit. Select `conversion: "sql-to-json-rows"` for table arrays, `"sql-to-toml-typed"` or `"toml-to-sql-typed"` for lossless typed TOML dumps, or `to: "toml"` (`sql-to-toml-mapping`) for plain-row table mappings, then supply that mapping as `mapping` with `conversion: "json-rows-to-sql"`. The result's `sql` member lists omissions, excluded tables, and rule counts; a build without `sql` refuses `strict`, `sql`, or a dump conversion name as `unsupported` with `next` `{"action":"needs_feature","feature":"sql"}`.

For `"from": "sql-pg"` and `"to": "sql-sqlite"`, the default `sql-pg-to-sqlite` maps integers to `INTEGER`. SQLite generates omitted single-column primary keys of this type. Set `"conversion": "sql-pg-to-sqlite-explicit-keys"` to use `INT` and require explicit keys.

### Supply artifacts and tool arguments

Every tool has the annotations `readOnlyHint: true`, `destructiveHint: false`, `idempotentHint: true`, `openWorldHint: false`, a title, a description of at most 700 characters and one example. Its `outputSchema` specifies `format` as an enum of possible record formats, and `next`. The [input schemas](../../crates/regen-cli/contracts/mcp/regen-measure.schema.json) in `crates/regen-cli/contracts/mcp/` are closed; an unknown member gives `invalid_arguments`. [`crates/regen-cli/src/mcp_cli.rs`](../../crates/regen-cli/src/mcp_cli.rs) bounds the serialized `tools` object to 20 KiB (20,480 bytes) across both start modes, excluding JSON-RPC framing. The [handshake test](../../crates/regen-cli/tests/in_process/mcp.rs) checks that bound on the unrooted list.

An artifact is `{"content": "<UTF-8 text>"}` or `{"content_base64": "<RFC 4648 with padding>"}`, with an optional `"sha256"` (lowercase hexadecimal) that must match the decoded bytes; in a server started with `--root` it may instead be `{"file": "<path under the root>"}`. Format names are the commands'.

| Tool | Arguments | Result |
| --- | --- | --- |
| `regen_capabilities` | None | What `regen capabilities` prints, `regen.capabilities/2` |
| `regen_convert` | `from`, `to`, `source`; optional `via` or `conversion`, `evidence` (`none`, `summary`, `complete`), `capacity`, `needs_config`, `mapping`, `loss`. `to` equal to `from` normalizes. `mode` and `records` are refused with `removed_option` and the level that replaces them | `regen.conversion/2`: the output `regen convert` or `regen normalize` installs, inline up to 64 KiB with its digest, and `evidence` (level, origin, companion). At `summary` and `complete` the companion follows as a second content item, an embedded resource: `regen-summary.json` as text, `regen-evidence.zip` as base64, the bytes the command installs |
| `regen_rules` | None: every table. `from` and `to`: one conversion. `candidate` (a `regen.adapter-rules/2` artifact) with optional `source_model` and `target_model` (`regen.format-model/2` artifacts): the analysis of a supplied table | What `regen rules` prints, `regen.rule-tables/1`. A table whose rules conflict returns `accepted: false` with `isError: true`, as the command exits 2 |
| `regen_model` | `format`: a declared model. Or `candidate` (a `regen.format-model/2` artifact), optionally with `elements` (a `regen.element-list/1` artifact) and `source` (the artifact it lists) | What `regen model` prints: `model` and `conversions`, or `regen.format-model-check/1`. A list the model does not fit returns `accepted: false` with `isError: true` |
| `regen_measure` | `from`, `to`, `source`; optional `candidate`, `reference`, `reference_origin`, `inverse`, `trace`, `conversion`, `evidence`, `capacity`, `needs_config`, `mapping`, `loss`. With `candidate` also `source_elements`, `candidate_elements`, `rules`, `rule_trace`, `source_model`, `target_model`, `inverse_candidate` | The `regen-metrics.json` `regen measure` installs. With `trace`: `{"format":"regen.mcp-measure/1","metrics":…,"trace":…}`, the trace being `regen-trace.json` |
| `regen_measure_set` | `from`, `to`, `cases` (1 to 256, each `id` with optional `label`, `source`, `candidate`, `reference`, `source_elements`, `candidate_elements`, `rule_trace`, `inverse_candidate`, `expect`, `hold`); optional `title`, `reference_origin`, `expect_population`, `inverse`, `rules`, `source_model`, `target_model`, `conversion`, `evidence`, `capacity`, `needs_config`, `mapping`, `loss` | `{"format":"regen.mcp-measure-set/1","metrics_set":…,"members":[{"id":…,"metrics":…}]}`: the `regen-metrics-set.json` `regen measure --cases` installs and, in the set's order, every member's `members/ID.metrics.json` byte for byte, for each case with a record. The summary and a selection are the set's view with `member_records`, each member record's `id`, `bytes` and `sha256`. When a case is missing, a measurement fails, or an `expect` predicate does not hold, the tool still returns the records with `isError: true`, matching CLI exit 4. A full reply larger than `max_result_bytes` is refused whole with `result_limit` and its size: `next` is `raise_limit` up to 8 MiB, else `use_cli`, and names `regen measure --cases`; no member is left out |
| `regen_trace` | One transformation: the members of `regen_measure` without `trace`. Or a chain: `steps` (1 to 15, each `from`, `to`, optional `source` and `candidate`) with `evidence`, `capacity` and the three resources. Both: optional `max_elements` (16 to 4096) | What `regen trace` prints, `regen.element-trace/2` |
| `regen_source_index` | `source` and `format`: `json`, `yaml`, `toml`, `jsonl`, `commonmark`, `yaml-frontmatter`, `toml-frontmatter`, `csv` or `tsv` (all enabled in the default build) | `regen.source-index/1`: source digest, length and nodes with addresses, kinds and byte spans |
| `regen_requirement_set` | `source`, `format`; optional `mapping`, `property`, `needs_config` and `emit` (`report` or `set`) | [Requirement import contract](formats.md#importing-a-requirement-set) |
| `regen_map` | `source` and either `format` or `mapping`. Optional `sources` (one exact `uri` string with its `artifact` per binding), `limits` and `max_result_bytes` | [Map a tool report](formats.md#mapping-a-tool-report) with a built-in reader or a TOML mapping. Each used source binding carries its URI, SHA-256 and length. A URI never selects a host path. |
| `regen_edit` | Pass `mode`, inline UTF-8 `input` and JSON text for `patch`, `trace` or `openings`. See [Surgical edits](cli.md#surgical-edits). | `regen.edit-result/1` or `regen.edit-verification/1`. Set `return_openings` only over a private channel. |
| `regen_workload` | `public_data: true` and `ack_projection_only: true` with one [review](cli.md#workload-review). Choose `from`, `to`, `input` (with optional `candidate`, `allow_loss`, and `include_trace`) across `compose`, `k8s`, `pod`, `nixos`, `quadlet`, `ansible`, `terraform`, `puppet`, `chef`, and `salt`; or `stack` and `launch`; or `rollout` (optional `from`, `observations`); or `plan` and optional `observations`. | `critx.public-workload/1` receipt, `critx.workload-review/2` receipt (with optional `element_trace`), `critx.stack-verdict/1`, or `critx.rollout-review/1` |

For [`regen_workload`](../../crates/regen-cli/contracts/mcp/regen-workload.schema.json), send exact UTF-8 strings including final line feeds. A rooted server also accepts `input_path`, `candidate_path`, `stack_path`, `launch_path`, `plan_path`, `rollout_path`, and `observations_path`. Supply one spelling per input. The tool writes no files. Blocked and unsupported reviews return the record with `isError: true` (CLI exit 4). The default build enables `regen_workload` directly; builds compiled with `--no-default-features --features mcp` list the tool and return `workload_unavailable` with `next.feature=workload`.

### Read a record or request a smaller view

`regen_model`, `regen_requirement_set`, `regen_map`, `regen_source_index`, `regen_workload` and `regen_edit` return full records. Every other tool accepts `detail` (`summary` or `full`) and `select`. Without either option, tools that support views return the summary, `regen.view/1`.

Every tool takes `max_result_bytes` (1,024 to 8,388,608 bytes). The default is 32,768 bytes. When a tool returns `regen-evidence.zip` with complete evidence, whether requested explicitly or through `REGEN_EVIDENCE`, the default rises to 8,388,608 bytes. A smaller explicit bound wins. See [Tuning size limits](workload-size.md#fit-a-trace-or-tool-response).

On success, `isError: false`. Read the record or view from `structuredContent` or the same bytes as text from `content[0].text`. With `detail: "full"` the record matches what the command prints or installs for the same bytes under the same names. [`crates/regen-cli/tests/in_process/mcp_parity.rs`](../../crates/regen-cli/tests/in_process/mcp_parity.rs) compares each view, with supplied bytes and with a root.

### Bind measurement cases and trace steps

- Names: with a root, the paths the call names, as on the command line. With supplied bytes, fixed by the server by role: `input`, `candidate` and `reference` for one transformation; `cases/ID/input`, `cases/ID/candidate` and `cases/ID/reference` in a set. A set's `title` defaults to `FROM to TO`. A case without `source` is counted as missing and stays in the population.
- If a transformation stops, inspect `provider_diagnostics` for the adapter's own diagnostic and span and `metrics` for the record of the stop. For example, `json_toml_null` gives `isError: true`; `regen measure --json` prints the same document and exits 3.
- A chain names its layers `input`, `output-1` … `output-N` and its steps `step-1` … `step-N`. Supply `source` on the first step. Later steps read the previous output; if you supply a later `source`, its format and digest must match that output or the call returns `chain_broken`.
- Every step converts between formats this build reads. Combining `steps` with `from`, `to`, `source`, `candidate`, `inverse`, `conversion` or the supplied lists, table, rule trace and models gives `invalid_arguments`. The equivalent command is `regen trace --steps STEPS.json`; it measures each step as `regen measure` measures one conversion.

## Refusals and limits

A refused call has `isError: true` and, as its structured content, the failure document the command prints with `--json`: `disposition`, `diagnostics[]` with `code`, `phase`, `message` and `spans`, the adapter's `provider_diagnostics[]` where it refused, and `next`, what to do: `fix_input`, `supply_artifact`, `select_less`, `raise_limit` (with `limit`), `use_cli` (with `command`), `needs_feature` (with `feature`), `retry_later` or `report`. A failure message escapes controls and fits in 400 characters. It may still quote input. Use codes and spans for automation and keep sensitive input out of logs.

`regen_map` distinguishes `fix_mapping` from `fix_report`. Its refusal messages escape control characters and mark truncated text with `…`. For a selectable budget, `next.action` is `raise_limit` and `next.limit` names the option in `limits`. All bound artifacts together share `report_bytes`, separate from the report's own allowance.

These refusals are specific to the MCP interface:

| Code | Disposition | When | `next` |
| --- | --- | --- | --- |
| `invalid_arguments` | `invalid_input` | Arguments outside the tool's closed schema: an unknown member, a missing required one, a wrong type or pattern; `where` holds the pointer and the keyword | `fix_input` |
| `argument_limit` | `limit_exceeded` | A schema bound: text over 4,194,304 characters, more than 256 cases or 15 steps, `max_elements` over 4096; `where` as above | `fix_input` |
| `artifact_encoding` | `invalid_input` | Not exactly one of `content`, `content_base64` and (with a root) `file`; base64 that is not canonical | `fix_input` |
| `artifact_digest` | `invalid_input` | A stated `sha256` that differs from the bytes | `fix_input` |
| `artifact_name` | `invalid_input` | Two artifacts of one call under one name with different bytes | `fix_input` |
| `artifact_limit` | `limit_exceeded` | A supplied artifact over 4 MiB decoded | `use_cli` |
| `artifact_count` | `limit_exceeded` | More than 256 artifacts in one call | `use_cli` |
| `inline_limit` | `limit_exceeded` | A converted output over 64 KiB | `use_cli`, `regen convert` |
| `reqifz_use_cli` | `unsupported` | A `.reqifz` source on `regen_convert` | `use_cli`, `regen convert` |
| `removed_option` | `invalid_input` | `mode` or `records` on `regen_convert` | `replace_option`, with `option` and the `evidence` level in `replacement` |
| `result_limit` | `limit_exceeded` | The view and any encoded companion together exceed `max_result_bytes`. `next` gives `result_bytes` and what to request next. | With a companion or a full `regen_measure_set`, `raise_limit` up to 8 MiB, otherwise `use_cli`. For other selectable views, `select_less`. On `regen_model`, `regen_map`, `regen_requirement_set`, `regen_source_index`, `regen_workload` and `regen_edit`, `raise_limit` or, at the maximum, `use_cli`. |
| `busy` | `limit_exceeded` | One call runs and four wait | `retry_later` |
| `internal_result`, `internal_error` | `provider_error` | The server could not form the result | `report` |

Every other code is the command's own, with the command's disposition and exit code: [refusal and diagnostic codes](cli.md#refusal-and-diagnostic-codes), [measure](metrics.md#commands).

### Apply the measurement constraints

- As on the command line, the server refuses a reference whose stated origin is the candidate, enforces an expected population and keeps refused, held and missing cases in the denominator.
- With `candidate` any two formats this build reads are measured as a pair, and a format it cannot read is measured from `source_elements` or `candidate_elements`; without the list the call is refused with `format_unreadable` (`next: supply_artifact`, `element_list`). Without `candidate` a pair this build does not convert is refused with `conversion_profile` (`next: supply_artifact`, `candidate`).
- Inside a call the command's limits apply. An explicit `capacity` overrides the format default. A trace over 4 MiB is `limit_exceeded`. See [Tuning size limits](workload-size.md#fit-a-trace-or-tool-response) to distinguish the trace limit from the response budget.

## One step, worked

To measure an INI-to-JSON adapter with a build that cannot read INI, run the candidate outside ReGen and supply its output. In this example the agent ran [`examples/transformations/candidate/ini_to_json.py`](../../examples/transformations/candidate/ini_to_json.py) on this input:

```ini
; Service settings
[server]
host = example.org
port = 8080
debug = true

[paths]
root = /srv/www
note =
```

The script wrote the JSON below and listed the INI elements in `regen.element-list/1`. For rule metrics it also recorded which rule each element followed in the agent's table (`regen.rule-trace/2`).

```json
{"server":{"host":"example.org","port":8080,"debug":true},"paths":{"root":"/srv/www"}}
```

The agent supplies the six artifacts as bytes and asks for the full metrics record, in the revision without a handshake:

```text
> {"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"regen_measure","arguments":{"from":"ini","to":"json","source":{"content":"; Service settings\n[server]\nhost = example.org\nport = 8080\ndebug = true\n\n[paths]\nroot = /srv/www\nnote =\n"},"candidate":{"content":"{\"server\":{\"host\":\"example.org\",\"port\":8080,…"},"source_elements":{"content":"…"},"rules":{"content":"…"},"rule_trace":{"content":"…"},"source_model":{"content":"…"},"detail":"full"},"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}

< {"jsonrpc":"2.0","id":1,"result":{"resultType":"complete","_meta":{"io.modelcontextprotocol/serverInfo":{"name":"regen","title":"ReGen","version":"2.2.0"}},"content":[{"type":"text","text":"{\"format\":\"regen.transformation-metrics/2\",\"i…"}],"structuredContent":{"format":"regen.transformation-metrics/2","id":"convert",…},"isError":false}}
```

`…` marks shortened members. The artifacts are under `examples/transformations/inputs/ini/`. Start the server with `--root` set to the absolute path of `examples/transformations/` to pass the six paths instead of their contents.

With `detail: "full"`, the structured content matches `regen-metrics.json` byte for byte when `regen measure` uses the same files and artifact names. Omit `detail` for the summary, or use `select: ["metric:coverage.", "metric:exercise."]` to request just coverage and rule exercise.

### Interpret counts over a supplied list

```text
disposition: completed    conversion: ini-to-json-candidate    implementation: null
measured.denominators: supplied
caveats: single_input, producer_asserted_mapping, correlated_parser, no_independent_oracle, supplied_elements

coverage.typed_values  14 of 16 typed values        [observation, input, declared]
coverage.scalars       4 of 5 scalar values         [observation, input, declared]
coverage.names         6 of 7 member names          [observation, input, declared]
accounting.reconciled  unknown                      [observation, input, host]
fidelity.value         10 of 10 names and scalars   [observation, input, declared]
fidelity.lexeme        2 of 10 names and scalars    [observation, input, declared]
table.source_kinds     10 of 10 source kinds        [table, adapter, declared]
table.kind_collapses   3 target kinds               [table, adapter, declared]
exercise.rules         10 of 11 rules               [observation, input, producer]
exercise.undeclared    0 kind pairs                 [observation, input, declared]
```

Read the checker before interpreting a count. A host that cannot parse INI can check the supplied list against bytes and spans, but cannot establish that the list covers the whole file.

- 14 of 16 elements and 4 of 5 values arrived. The two that ended are the empty `note` and its key, which the agent's table excludes (`excluded: empty`, `excluded: key` fired once each). An exclusion is the candidate's choice, so the agent checks it against a reference: with an authored reference that keeps `"note": ""`, `agreement.elements` reads 14 of 16 and names `/paths/note` as missing.
- Every carried name and value is the same value (10 of 10). Only 2 of 10 keep their spelling: JSON quotes its strings and names.
- 10 of 11 rules were exercised on this one input; `float → number` has no input yet. Over the two-case set of the example, `exercise.rules` is 11 of 11.
- Coverage and fidelity are `declared`: the host counted the elements the script listed. Rule exercise is `producer`: the host counted claims from the script's trace where they fit the table and the pair.
- `accounting.reconciled` stays `unknown`. The listed leaves cover 59 of 104 bytes. The agent and reviewer must inspect the 9 unlisted runs, such as `; Service settings [`, for omitted elements.
- Three kind collapses (`json/object`, `json/string-key`, `json/number` each receive two INI kinds) predict that a way back cannot rest on kinds alone.

The same measurement runs without the server: [a supplied candidate](metrics.md#measure-a-supplied-candidate).

### A second step: a defect in a readable pair

When the build reads both formats, it needs no supplied list. Every share below is `checked_by: host`. Given `{"service":{"name":"api","port":8443,"enabled":false},"tags":["a","b"]}`, a JSON-to-TOML candidate wrote:

```toml
tags = ["a", "b"]

[service]
name = "api"
port = "8443"
```

With `from: json`, `to: toml`, that `source` and that `candidate`, `regen_measure` reports the missing value and the change in type. The record includes:

```text
coverage.scalars     4 of 5 scalar values       [observation, input, host]
coverage.names       4 of 5 member names        [observation, input, host]
fidelity.value       7 of 8 names and scalars   [observation, input, host]
fidelity.type        11 of 12 typed values      [observation, input, host]
fidelity.order       2 of 3 containers          [observation, input, host]
exercise.rules       5 of 16 rules              [observation, input, host]
exercise.undeclared  1 kind pairs               [observation, input, host]
```

- The candidate dropped `enabled`: 4 of 5 values and names, and `boolean → boolean` fired 0 times.
- `exercise.undeclared` is 1 and has to be 0: the part `json/number → toml/string` says the number 8443 was written as a string. The same element is the one `class_changed` part of `fidelity.type` and the one unequal value.
- `fidelity.order` is 2 of 3: the candidate wrote `tags` before `service`.

Next calls: `regen_trace` with the same arguments and `select: ["ended"]` lists each element that ended with the rule and the reason; `regen_measure` with `reference` and `reference_origin` adds agreement; `regen_measure_set` measures the frozen cases.

## The development loop

Before running the candidate, [define the capability boundary](../../skills/regen-adapter-engineering/SKILL.md) and [freeze the claim, population and oracle](../../skills/regen-transformation-verification/SKILL.md). Use this loop to measure the implementation before handing it to verification. Every step also works with commands alone.

| Step | Do | Read | Better means |
| --- | --- | --- | --- |
| 1. Model | Declare the format's kinds with their classes (`regen.format-model/2`) | `regen model --format` for a declared format; `regen model --check MODEL --elements LIST --input FILE` for your own | Every construct you intend to support has a kind; the rest is listed as outside. No kind of a list is undeclared; an unwitnessed kind needs an input |
| 2. Table | Draft the rule table as data before code | `regen rules --check`: `table.source_kinds`, `table.target_kinds`, `table.kind_collapses`, `conflicts` | No `unaddressed` kind and no conflict. Each kind is carried, refused with a code, or excluded. Honestly refused beats carried wrongly |
| 3. Implement and measure | Run the candidate yourself on the frozen cases; supply each output as `candidate`, and for a format this build cannot read the element list and the rule trace the candidate wrote | `regen measure --cases` with `--rules`: `exercise.undeclared`, `exercise.rules`, `acceptance.inputs`, `refusal.*`, the fidelity shares, the parts of `accounting.reconciled` | `exercise.undeclared` is 0; each unfired rule gets an input from the specification or a suite; fidelity is complete on accepted input; no unlisted byte run hides an element |
| 4. Compare | Supply references with their origin | `agreement.elements` first (it names addresses), then `agreement.values`, then `agreement.bytes` | Every difference is explained and classified: spelling, value, kind, order |
| 5. Laws | Select the declared inverse, or supply the candidate's own reconstruction | `--inverse` or `--inverse-candidate`: `roundtrip.*`, `normalize.*`; in a set `congruence.sample`, `injectivity.sample` | The declared relations hold on every member and each declared exception has a witness |
| 6. Inspect | Trace one case | `regen trace` with `--select ended` or `--select address:PREFIX`; `regen measure --trace --explore` for a person | Each ended element has the intended reason |
| 7. Hand over | Verification with an independent extractor and oracle | [Assurance experiments](assurance.md) | Outside the loop |

### What the loop reaches today

Run the candidate outside ReGen. The formats the build can read determine which artifacts you supply and whose observations the record contains.

| The pair | Steps 3 to 6 need | Who checked |
| --- | --- | --- |
| A conversion this build checks | The candidate's output | The host, against the build's own table |
| Two formats this build reads | The candidate's output; its table for rule metrics | The host for coverage, fidelity and agreement |
| A side this build cannot read | That side's element list; the table and a rule trace for rule metrics | The caller for the denominators (`declared`); the candidate for rule exercise (`producer`) |

Limits that remain:

- The host cannot know that a supplied list is complete. It binds the list to the artifact by digest, checks structure, number lexemes and spans, and shows the byte runs no listed leaf covers.
- A reference or a reconstruction in a format this build cannot read is compared in bytes only.
- A chain (`regen trace --steps`, `regen_trace` with `steps`) takes conversions between formats this build reads, with a supplied output for a step, and no lists.
- `independence` of a reference is `not_stated`, and `measured.oracle` is `none`, for a supplied candidate: the host does not know what produced it, so say in your report what the reference shares with the candidate. Where an adapter of this build wrote the output and the host read the reference with the same format reader, the record says `correlated` in both members, whatever origin is given.

### By starting point

| You start from | First metric | Guard |
| --- | --- | --- |
| Known input and output pairs | `agreement.elements` | Freeze the pairs as cases and pass `--expect-population` on every run. The candidate never produces or refreshes an expected output. Split the pairs: you see one part, the owner runs the held-out part |
| An engine you can run | `agreement.values`, and `refusal.expected` with each expectation taken from the engine's outcome | Run the engine on inputs you did not author and supply its outputs as references with `engine:NAME VERSION`. Where the candidate wraps the engine or shares its parser, the agreement is correlated: say so in your report, because the host does not know what produced a supplied candidate and writes `independence: not_stated` |
| A specification | `table.source_kinds` against a model you derived from it | Pin the revision. Take the inputs for unfired rules from its examples. `spec.constructs_ruled` and `spec.constructs_tested` are `unsupported` in this build, so construct coverage is your own accounting |
| A theoretical model | The laws, with the table's `round_trip` declaration as the stated intent | Compare the table's prediction with the observation. A declared collapse (`table.kind_collapses`) together with a byte-exact round trip means the sample never exercised the collapse: a weak sample |

### What stops gaming

| Temptation | What exposes it |
| --- | --- |
| Refuse hard input and report complete fidelity | `acceptance.inputs` counts completed cases over the frozen population; refused, held and missing cases stay in the denominator |
| Special-case the test inputs | The held-out cases the owner runs; `adapters[].rules[].inputs` shows a rule that only one case fires; every condition is a `when` in the table |
| Raise rule exercise by deleting rules | `table.source_kinds` falls, the kind becomes `unaddressed`, and its observed pairs appear in `exercise.undeclared` |
| Report generous dispositions | Fidelity and reconciliation are `checked_by: host`; `producer` numbers are labeled; pair mode takes no dispositions at all |
| List only the elements the candidate handles | Every number over a supplied list is `declared` and the result line says who listed the elements; `accounting.reconciled` stays `unknown` and shows each unlisted byte run with its text; the list is bound to the artifact's digest, and its digest is part of `manifest_sha256`. Have the owner or a second tool write the lists of the held-out cases |
| Claim rules generously in the rule trace | A claim fires a rule only where the element's kind, the rule and what stands at that address in the candidate agree; claims that do not fit are counted as a failing part; the trace is bound to its table by digest; the count is `producer` |
| Regenerate expected outputs from the candidate | `reference_origin` refuses a reference whose origin is the candidate; reference digests are part of `manifest_sha256`; a reference equal to the output without a stated origin carries `reference_origin_not_stated` |
| Shrink the set | `population` carries the counts and the digest; `--expect-population` and `expect_population` refuse a changed set |
| Present a sample as a property | `basis` and `scope` travel with every number; `single_input` and `sample_not_population` are caveats of the record |
| Optimize one number | The records hold no composite; the result line states its parts |

**Evidence boundary.** For record scope and authority boundaries, see [Evidence and authority](evidence.md) and [What a metric establishes](metrics.md#what-a-metric-establishes).

## Authored regression coverage

**Check it.** Build the debug binary first, then run the protocol, parity, and skill matrices under `crates/regen-cli/tests/in_process/`:

```sh
cargo build --locked --offline -p regen-cli --bin regen
cargo test --locked --offline -p regen-cli --bin regen -- testing::mcp testing::skills
```

Run `cargo test --locked --offline -p regen-cli --test mcp --test mcp_parity --test skills` for the narrower stdio and binary boundary checks.

- [`crates/regen-cli/tests/in_process/mcp.rs`](../../crates/regen-cli/tests/in_process/mcp.rs) exercises the server over both local pipes and spawned child processes across both protocol revisions, the tool list and its budget, the views, a server with a root, refusals, cancellation, and admission. [`crates/regen-cli/tests/mcp.rs`](../../crates/regen-cli/tests/mcp.rs) checks option handling and feature availability at the stdio boundary.
- [`crates/regen-cli/tests/in_process/mcp_parity.rs`](../../crates/regen-cli/tests/in_process/mcp_parity.rs) runs each command and the matching tool call in each view, with supplied bytes and with a root, and compares the bytes (and failure documents on refusal). [`crates/regen-cli/tests/mcp_parity.rs`](../../crates/regen-cli/tests/mcp_parity.rs) compares CLI and MCP stdio transports on malformed input.
- [`crates/regen-cli/tests/in_process/skills.rs`](../../crates/regen-cli/tests/in_process/skills.rs) runs the feature-selected commands and tool calls in each skill’s `examples/commands.json` and `examples/calls.json` and checks the operation table and paired examples in [Commands, MCP tools and skills](interfaces.md). [`crates/regen-cli/tests/skills.rs`](../../crates/regen-cli/tests/skills.rs) checks the published format feature table against the built binary.
- The `candidate-mcp` group of the [example library](../../examples/transformations/README.md) repeats the INI measurement through the server and compares the record with the command's (*observed*: passes).
