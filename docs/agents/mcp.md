<!-- SPDX-License-Identifier: Apache-2.0 -->
# MCP server and the adapter loop

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Install ReGen and convert a file](../start.md).

**Use this page to:** register `regen mcp`, call its ten tools, and run the measured development loop for an adapter.

`regen mcp` serves every operation of [`regen capabilities`](interfaces.md#operations) that has a tool, as Model Context Protocol tools on standard input and output: the capability record (`regen_capabilities`), conversion and normalization (`regen_convert`), rule tables (`regen_rules`), format models (`regen_model`), measurement of one transformation or a set (`regen_measure`, `regen_measure_set`), element traces (`regen_trace`), source byte spans (`regen_source_index`), specification imports (`regen_requirement_set`) and tool report mappings (`regen_map`). Each tool returns the record its command prints or installs for the same bytes and parameters, or the refusal the command prints with `--json`. The model of the two frontends and examples run both ways: [Commands, MCP tools and skills](interfaces.md).

*Observed*: one local `regen 2.0.0` build with the default features; every quoted message was sent to it or printed by it.

## Build and register

`mcp` is a default feature of `regen-cli`. It adds no dependency: the protocol uses `serde_json` and the standard library.

The [prebuilt executable](../start.md#install-a-prebuilt-executable) also includes `regen mcp`.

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

- `regen mcp` takes `--root DIR` and nothing else: any other argument is `usage`, exit 2, and so is a root that is not absolute (*observed*). A build made without the feature answers `mcp_unavailable`, exit 3.
- The server creates no state and no authority. It launches no process, opens no connection and writes no file. It reads its own executable once, because every evaluation record binds the package identity of the executable that ran.
- Started with `--root`, it also reads the files under that directory that a call names as `{"file": PATH}`, with the capture of the commands: root-relative paths, no symbolic link, the commands' limits. No request can name or change the root, and the records name those files by their root-relative paths, as the command does.
- What only the commands do (`--output`, `--explore`, `--time`, `--mode quick`, executable adapters, sites and previews): [what the server does not offer](interfaces.md#what-the-server-does-not-offer).

## Protocol

JSON-RPC 2.0, one message a line on stdin and stdout; stdout carries nothing else. The server serves two eras of the protocol on one process.

- **Revision `2026-07-28`, without a handshake.** A request whose `params._meta` names `io.modelcontextprotocol/protocolVersion` and carries `io.modelcontextprotocol/clientCapabilities` is served on its own: `server/discover`, `tools/list`, `tools/call`. Each result begins with `"resultType":"complete"` and the server's identity under `_meta`; the discovery result and the tool list carry `ttlMs: 300000` and `cacheScope: public`. Another version named there is answered with error `-32022` and the versions served; `ping` is no method of this revision.
- **Revisions `2025-11-25` and `2025-06-18`, after `initialize`.** `2025-11-25` is announced, `2025-06-18` is served when asked, and any other requested revision is answered with `2025-11-25`. Served: `initialize`, `notifications/initialized`, `ping`, `tools/list`, `tools/call`, `notifications/cancelled`; capabilities: `tools`. `ping` is answered at any time, also before `initialize` and while a call runs (*observed*).
- Errors: `-32600` for `tools/list` or `tools/call` before `initialize` (`not initialized`), a second `initialize`, a batch, a wrong `jsonrpc` member, an id that is neither a string nor an integer, a request id still in use, and a request line over 8 MiB; `-32601` for any other method; `-32602` for an unknown tool, a cursor, `initialize` without `protocolVersion`, `server/discover` without `_meta`, and `params` or `arguments` that are not an object; `-32700` with id `null` for a line that is not JSON. Messages are fixed text.
- One call runs and four wait; a further call is answered at once with the refusal `busy` (`next: retry_later`). Responses arrive as calls finish, so match them by id.
- Cancellation: a cancelled request gets no response. A waiting call is dropped. A running call is told to stop and its result is discarded; a measurement stops at its next check, while a conversion that is already running finishes first.
- The server ends when stdin ends, after the calls it already admitted; exit 0.

## Tools

`regen_capabilities` lists the formats in this build. With `sysml-json`, `regen_convert` reads SysML v2 element arrays; `--to json` on the command line, or `"to":"json"` in a tool call, writes the [requirements view](formats.md#sysml-v2-element-arrays).

Every tool is annotated `readOnlyHint: true`, `destructiveHint: false`, `idempotentHint: true`, `openWorldHint: false`, and has a title, a description of at most 700 characters and one example. Its `outputSchema` states the envelope every result has: `format` as the enum of the record formats the tool returns, and `next`. The input schemas are closed and authored: [`crates/regen-cli/contracts/mcp/`](../../crates/regen-cli/contracts/mcp/regen-measure.schema.json); an unknown member is `invalid_arguments`. `tests/mcp.rs` holds the whole `tools/list` under 18 KiB in either start mode.

An artifact is `{"content": "<UTF-8 text>"}` or `{"content_base64": "<RFC 4648 with padding>"}`, with an optional `"sha256"` (lowercase hexadecimal) that must match the decoded bytes; in a server started with `--root` it may instead be `{"file": "<path under the root>"}`. Format names are the commands'.

| Tool | Arguments | Result |
| --- | --- | --- |
| `regen_capabilities` | None | What `regen capabilities` prints, `regen.capabilities/1` |
| `regen_convert` | `from`, `to`, `source`; optional `conversion`, `records`, `capacity`, `mode` (`full` only), `needs_config`, `mapping`, `loss`. `to` equal to `from` normalizes | `regen.conversion/1`: the output `regen convert` or `regen normalize` installs, inline up to 64 KiB with its digest, and each format record by the digest of the installed file; `detail: "full"` or `select` adds the records |
| `regen_rules` | None: every table. `from` and `to`: one conversion. `candidate` (a `regen.adapter-rules/1` artifact) with optional `source_model` and `target_model` (`regen.format-model/1` artifacts): the analysis of a supplied table | What `regen rules` prints, `regen.rule-tables/1`. A table whose rules conflict returns `accepted: false` with `isError: true`, as the command exits 2 |
| `regen_model` | `format`: a declared model. Or `candidate` (a `regen.format-model/1` artifact), optionally with `elements` (a `regen.element-list/1` artifact) and `source` (the artifact it lists) | What `regen model` prints: `model` and `conversions`, or `regen.format-model-check/1`. A list the model does not fit returns `accepted: false` with `isError: true` |
| `regen_measure` | `from`, `to`, `source`; optional `candidate`, `reference`, `reference_origin`, `inverse`, `trace`, `conversion`, `records`, `capacity`, `needs_config`, `mapping`, `loss`. With `candidate` also `source_elements`, `candidate_elements`, `rules`, `rule_trace`, `source_model`, `target_model`, `inverse_candidate` | The `regen-metrics.json` `regen measure` installs. With `trace`: `{"format":"regen.mcp-measure/1","metrics":…,"trace":…}`, the trace being `regen-trace.json` |
| `regen_measure_set` | `from`, `to`, `cases` (1 to 256, each `id` with optional `label`, `source`, `candidate`, `reference`, `source_elements`, `candidate_elements`, `rule_trace`, `inverse_candidate`, `expect`, `hold`); optional `title`, `reference_origin`, `expect_population`, `inverse`, `rules`, `source_model`, `target_model`, `conversion`, `records`, `capacity`, `needs_config`, `mapping`, `loss` | The `regen-metrics-set.json` `regen measure --cases` installs, with full records for at most 32 members |
| `regen_trace` | One transformation: the members of `regen_measure` without `trace`. Or a chain: `steps` (1 to 15, each `from`, `to`, optional `source` and `candidate`) with `records`, `capacity` and the three resources. Both: optional `max_elements` (16 to 4096) | What `regen trace` prints, `regen.element-trace/1` |
| `regen_source_index` | `source` and `format`: `json`, `yaml`, `toml`, `jsonl`, `commonmark`, `yaml-frontmatter`, `toml-frontmatter`, or `csv` with the `csv` feature | `regen.source-index/1`: source digest, length and nodes with addresses, kinds and byte spans |
| `regen_requirement_set` | `source`, `format`; optional `mapping`, `property`, `needs_config` and `emit` (`report` or `set`) | [Requirement import contract](formats.md#importing-a-requirement-set) |
| `regen_map` | `source`, `mapping`; optional `sources` (one exact `uri` string with its `artifact` per binding), `limits` and `max_result_bytes` | [Map Clippy JSON Lines, SARIF or JUnit XML](formats.md#mapping-a-tool-report); JUnit requires `xml`. Used URI, SHA-256 and length accompany source ranges. A URI never selects a host path. |

The four tools `regen_model`, `regen_requirement_set`, `regen_map` and `regen_source_index` return full records. Every other tool also takes `detail` (`summary` or `full`) and `select`, and every tool takes `max_result_bytes` (1,024 to 8,388,608, default 32,768).

- Success: `structuredContent` is the record, or the view asked for; `content[0].text` the same bytes as text; `isError: false`. Without `detail` or `select` the view is the summary, `regen.view/1`. With `detail: "full"` the record is byte for byte what the command prints or installs for the same bytes under the same names: [`tests/mcp_parity.rs`](../../crates/regen-cli/tests/mcp_parity.rs) holds every tool to it in each view, with supplied bytes and with a root.
- Names: with a root, the paths the call names, as on the command line. With supplied bytes, fixed by the server by role: `input`, `candidate` and `reference` for one transformation; `cases/ID/input`, `cases/ID/candidate` and `cases/ID/reference` in a set. A set's `title` defaults to `FROM to TO`. A case without `source` is counted as missing and stays in the population.
- A transformation that stops is refused as on the command line: the failure document, with the adapter's own diagnostic (for example `json_toml_null` with its span) under `provider_diagnostics` and the record of the stop under `metrics`, and `isError: true`; `regen measure --json` prints the same document and exits 3.
- A chain names its layers `input`, `output-1` … `output-N` and its steps `step-1` … `step-N`. The first step needs `source`; a later step reads the previous output and may omit it. A later `source` must equal that output by format and digest, otherwise `chain_broken`. `steps` cannot be combined with `from`, `to`, `source`, `candidate`, `inverse`, `conversion` or the supplied lists, table, rule trace and models (`invalid_arguments`), and every step is a conversion between formats this build reads. `regen trace --steps STEPS.json` is the same chain as a command; each step is measured as `regen measure` measures one conversion.

### Refusals and limits

A refused call has `isError: true` and, as its structured content, the failure document the command prints with `--json`: `disposition`, `diagnostics[]` with `code`, `phase`, `message` and `spans`, the adapter's `provider_diagnostics[]` where it refused, and `next`, what to do: `fix_input`, `supply_artifact`, `select_less`, `raise_limit` (with `limit`), `use_cli` (with `command`), `needs_feature` (with `feature`), `retry_later` or `report`. A diagnostic's `message` can quote a key, a name or a value of the supplied document in full, as on the command line.

`regen_map` distinguishes `fix_mapping` from `fix_report`. Its refusal messages escape control characters and mark truncated text with `…`. For a selectable budget, `next.action` is `raise_limit` and `next.limit` names the option in `limits`. All bound artifacts together share `report_bytes`, separate from the report's own allowance.

The refusals of the channel, which the command has no reason to give:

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
| `mode_served` | `unsupported` | `mode: "quick"` on `regen_convert` | `use_cli`, `regen convert --mode quick` |
| `result_limit` | `limit_exceeded` | The view exceeds `max_result_bytes`; `next` gives `result_bytes` and what to request next | For a result over `max_result_bytes`, follow `next`: `select_less` on tools with views; `raise_limit` on `regen_model`, `regen_map`, `regen_requirement_set` and `regen_source_index`; `use_cli` at the maximum on those four tools. |
| `busy` | `limit_exceeded` | One call runs and four wait | `retry_later` |
| `internal_result`, `internal_error` | `provider_error` | The server could not form the result | `report` |

Every other code is the command's own, with the command's disposition and exit code: [refusal and diagnostic codes](cli.md#refusal-and-diagnostic-codes), [measure](metrics.md#commands).

- The guards of the commands are the guards here: a reference whose stated origin is the candidate is refused, an expected population is enforced, and refused, held and missing cases stay in the denominator.
- With `candidate` any two formats this build reads are measured as a pair, and a format it cannot read is measured from `source_elements` or `candidate_elements`; without the list the call is refused with `format_unreadable` (`next: supply_artifact`, `element_list`). Without `candidate` a pair this build does not convert is refused with `conversion_profile` (`next: supply_artifact`, `candidate`).
- Inside a call the limits of the commands apply: `bounded`, or `large` where `capacity` says so or a requirements format is named. A trace over 4 MiB is `limit_exceeded`.

## One step, worked

The agent is writing an INI-to-JSON adapter. This build cannot read INI. The candidate is a short script outside the product, [`examples/transformations/candidate/ini_to_json.py`](../../examples/transformations/candidate/ini_to_json.py); the agent ran it itself on this input:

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

It wrote the JSON, and with it the two records a format this build cannot read needs: the element list of the INI file (`regen.element-list/1`) and the rule each element followed in the agent's own rule table (`regen.rule-trace/1`).

```json
{"server":{"host":"example.org","port":8080,"debug":true},"paths":{"root":"/srv/www"}}
```

The agent supplies the six artifacts as bytes and asks for the full metrics record, in the revision without a handshake:

```text
> {"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"regen_measure","arguments":{"from":"ini","to":"json","source":{"content":"; Service settings\n[server]\nhost = example.org\nport = 8080\ndebug = true\n\n[paths]\nroot = /srv/www\nnote =\n"},"candidate":{"content":"{\"server\":{\"host\":\"example.org\",\"port\":8080,…"},"source_elements":{"content":"…"},"rules":{"content":"…"},"rule_trace":{"content":"…"},"source_model":{"content":"…"},"detail":"full"},"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}

< {"jsonrpc":"2.0","id":1,"result":{"resultType":"complete","_meta":{"io.modelcontextprotocol/serverInfo":{"name":"regen","title":"ReGen","version":"2.0.0"}},"content":[{"type":"text","text":"{\"format\":\"regen.transformation-metrics/1\",\"i…"}],"structuredContent":{"format":"regen.transformation-metrics/1","id":"convert",…},"isError":false}}
```

Long members are cut with `…`; the artifacts are the files under `examples/transformations/inputs/ini/`. The request is 8,294 bytes and the response 28,295. Its structured content is byte for byte the `regen-metrics.json` that `regen measure` installs for the same files under the server's names. Without `detail` the summary answers in 11,751 bytes, with every number below; `select: ["metric:coverage.", "metric:exercise."]` in 5,905. A server started with `--root` on `examples/transformations/` takes the same call as six paths, 549 bytes. From the record:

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

How the agent reads it:

- 14 of 16 elements and 4 of 5 values arrived. The two that ended are the empty `note` and its key, which the agent's table excludes (`excluded: empty`, `excluded: key` fired once each). An exclusion is the candidate's choice, so the agent checks it against a reference: with an authored reference that keeps `"note": ""`, `agreement.elements` reads 14 of 16 and names `/paths/note` as missing.
- Every carried name and value is the same value (10 of 10). Only 2 of 10 keep their spelling: JSON quotes its strings and names.
- 10 of 11 rules were exercised on this one input; `float → number` has no input yet. Over the two-case set of the example, `exercise.rules` is 11 of 11.
- The checkers say whose statement each number is. Coverage and fidelity are `declared`: the host counted over the elements the script listed and never read the INI file. Rule exercise is `producer`: the script's own trace, counted where each claim fits the table and the pair. `accounting.reconciled` stays `unknown`; its parts show what the host could check of the list against the bytes, here 59 of 104 bytes inside a listed leaf and 9 unlisted runs such as `; Service settings [`. Whether an unlisted run hides an element is the agent's and the reviewer's judgement.
- Three kind collapses (`json/object`, `json/string-key`, `json/number` each receive two INI kinds) predict that a way back cannot rest on kinds alone.

The same measurement runs without the server: [a supplied candidate](metrics.md#measure-a-supplied-candidate).

### A second step: a defect in a readable pair

For two formats this build reads no list is needed, and every share is `checked_by: host`. A JSON-to-TOML candidate wrote, for `{"service":{"name":"api","port":8443,"enabled":false},"tags":["a","b"]}`:

```toml
tags = ["a", "b"]

[service]
name = "api"
port = "8443"
```

`regen_measure` with `from: json`, `to: toml`, that `source` and that `candidate` answers with a summary of 7,695 bytes (22,511 with `detail: "full"`), in whose record:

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

The loop sits between implementing an adapter and handing it to verification; the adapter-engineering skill carries it as step 7. The skills stay in force: fix the capability boundary first ([regen-adapter-engineering](../../skills/regen-adapter-engineering/SKILL.md), step 1) and freeze the claim, the population and the oracle before the candidate runs ([regen-transformation-verification](../../skills/regen-transformation-verification/SKILL.md), steps 1 and 3). Every step works with the commands alone.

| Step | Do | Read | Better means |
| --- | --- | --- | --- |
| 1. Model | Declare the format's kinds with their classes (`regen.format-model/1`) | `regen model --format` for a declared format; `regen model --check MODEL --elements LIST --input FILE` for your own | Every construct you intend to support has a kind; the rest is listed as outside. No kind of a list is undeclared; an unwitnessed kind needs an input |
| 2. Table | Draft the rule table as data before code | `regen rules --check`: `table.source_kinds`, `table.target_kinds`, `table.kind_collapses`, `conflicts` | No `unaddressed` kind and no conflict. Each kind is carried, refused with a code, or excluded. Honestly refused beats carried wrongly |
| 3. Implement and measure | Run the candidate yourself on the frozen cases; supply each output as `candidate`, and for a format this build cannot read the element list and the rule trace the candidate wrote | `regen measure --cases` with `--rules`: `exercise.undeclared`, `exercise.rules`, `acceptance.inputs`, `refusal.*`, the fidelity shares, the parts of `accounting.reconciled` | `exercise.undeclared` is 0; each unfired rule gets an input from the specification or a suite; fidelity is complete on accepted input; no unlisted byte run hides an element |
| 4. Compare | Supply references with their origin | `agreement.elements` first (it names addresses), then `agreement.values`, then `agreement.bytes` | Every difference is explained and classified: spelling, value, kind, order |
| 5. Laws | Select the declared inverse, or supply the candidate's own reconstruction | `--inverse` or `--inverse-candidate`: `roundtrip.*`, `normalize.*`; in a set `congruence.sample`, `injectivity.sample` | The declared relations hold on every member and each declared exception has a witness |
| 6. Inspect | Trace one case | `regen trace` with `--select ended` or `--select address:PREFIX`; `regen measure --trace --explore` for a person | Each ended element has the intended reason |
| 7. Hand over | Verification with an independent extractor and oracle | [Assurance experiments](assurance.md) | Outside the loop |

### What the loop reaches today

Every step works for any format, because nothing of the candidate runs inside ReGen.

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
| Report generous dispositions | Fidelity and reconciliation are `checked_by: host`; `producer` numbers are labelled; pair mode takes no dispositions at all |
| List only the elements the candidate handles | Every number over a supplied list is `declared` and the result line says who listed the elements; `accounting.reconciled` stays `unknown` and shows each unlisted byte run with its text; the list is bound to the artifact's digest, and its digest is part of `manifest_sha256`. Have the owner or a second tool write the lists of the held-out cases |
| Claim rules generously in the rule trace | A claim fires a rule only where the element's kind, the rule and what stands at that address in the candidate agree; claims that do not fit are counted as a failing part; the trace is bound to its table by digest; the count is `producer` |
| Regenerate expected outputs from the candidate | `reference_origin` refuses a reference whose origin is the candidate; reference digests are part of `manifest_sha256`; a reference equal to the output without a stated origin carries `reference_origin_not_stated` |
| Shrink the set | `population` carries the counts and the digest; `--expect-population` and `expect_population` refuse a changed set |
| Present a sample as a property | `basis` and `scope` travel with every number; `single_input` and `sample_not_population` are caveats of the record |
| Optimise one number | The records hold no composite; the result line states its parts |

**Evidence boundary.** A result of this server or of `regen measure` is a development signal. It is never qualification, Domain Acceptance or permission to publish: [what a metric establishes](metrics.md#what-a-metric-establishes).

## Authored regression coverage

**Check it.** `cargo test -p regen-cli --test mcp --test mcp_parity --test skills` exercises the cases below.

- [`crates/regen-cli/tests/mcp.rs`](../../crates/regen-cli/tests/mcp.rs) drives the built binary through both protocol revisions, the tool list and its budget, the views, a server with a root, the refusals, cancellation and admission.
- [`crates/regen-cli/tests/mcp_parity.rs`](../../crates/regen-cli/tests/mcp_parity.rs) runs each command and the tool call that states the same request, in each view, with supplied bytes and with a root, and compares the bytes; refusals as the failure document.
- [`crates/regen-cli/tests/skills.rs`](../../crates/regen-cli/tests/skills.rs) runs the feature-selected commands and tool calls in each skill’s `examples/commands.json` and `examples/calls.json` and checks the operation table and paired examples in [Commands, MCP tools and skills](interfaces.md).
- The `candidate-mcp` group of the [example library](../../examples/transformations/README.md) repeats the INI measurement through the server and compares the record with the command's (*observed*: passes).
