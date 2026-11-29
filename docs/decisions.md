<!-- SPDX-License-Identifier: Apache-2.0 -->
# Design decisions and trade-offs

One command shows the first rule:

```sh
echo '{"name":null}' > null.json
regen convert --from json --to toml --input null.json --output out
```

```text
regen: … {"code":"json_toml_null", … "message":"JSON null has no native TOML value", … "start":8,"end":9}
```

TOML has no `null`. ReGen names the place, writes nothing, and an earlier `out/` stays as it was.

## See where each decision acts

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "decisions-on-the-path",
  "title": "Where each decision acts",
  "description": "Select a step to read the decisions that apply there.",
  "root": "path",
  "views": [
    {
      "id": "path",
      "title": "The path every command takes",
      "description": "From named inputs to a complete result and its records.",
      "layout": {"kind":"architecture","direction":"right"},
      "size": "fit",
      "nodes": [
        {"id":"name","label":"You name the inputs","technical":"files, formats, output","description":"Only the files you name are read, and you say which format each one is. Parent directories, environment variables and the network are never consulted.","data":{"kind":"component","role":"input"}},
        {"id":"capture","label":"Capture","technical":"regen-build","description":"Each named file is read once and identified by its length and SHA-256. Numbers keep their digits; a missing member, null, false and zero stay different things."},
        {"id":"evaluate","label":"Evaluate","technical":"one provider registry","focal":true,"description":"A value with no counterpart stops the run. An unknown field is an error. Every operation has a ceiling, and nothing is cut to fit. The same bytes in give the same bytes out."},
        {"id":"install","label":"Install","technical":"all or nothing","child":"install","description":"The complete result replaces the output directory in one step. A refusal earlier leaves the previous output untouched."},
        {"id":"result","label":"Result with its records","technical":"files that open offline","description":"Records sit beside every result: what was written, what was carried, where each byte came from. Measures are counts over named totals. A record describes these bytes; whether to accept them is your decision.","data":{"kind":"component","role":"store"}},
        {"id":"preview","label":"Preview","technical":"regen-dev","description":"A build that fails keeps the last good one on screen. The browser can only read.","data":{"kind":"component","role":"optional"}}
      ],
      "edges": [
        {"id":"named","from":"name","to":"capture","label":"NAMED FILES"},
        {"id":"bytes","from":"capture","to":"evaluate","label":"EXACT BYTES"},
        {"id":"complete","from":"evaluate","to":"install","label":"WHOLE RESULT"},
        {"id":"installed","from":"install","to":"result","label":"NEW DIRECTORY"},
        {"id":"served","from":"result","to":"preview","label":"ACCEPTED BUILD","relation":"read"}
      ]
    },
    {
      "id": "install",
      "title": "From a complete result to an installed directory",
      "description": "The previous output is renamed only after every new file has been written and read back.",
      "layout": {"kind":"flowchart","direction":"down"},
      "size": "fit",
      "nodes": [
        {"id":"accepted","label":"A complete result is accepted","description":"Every declared output is present and finished. An incomplete result never reaches this point.","data":{"kind":"start"}},
        {"id":"stage","label":"Write every file beside the output","technical":"sibling stage","data":{"kind":"step"}},
        {"id":"journal","label":"Record the old and the new tree","technical":"regen.installation/2 journal","description":"A bounded journal binds every file and directory of both trees before any rename.","data":{"kind":"step"}},
        {"id":"swap","label":"Rename, read back, synchronize","data":{"kind":"step"}},
        {"id":"confirmed","label":"Everything confirmed?","data":{"kind":"decision"}},
        {"id":"done","label":"New directory in place","technical":"exit 0","description":"Everyday commands remove their own journal; expert commands keep it as a receipt.","data":{"kind":"end"}},
        {"id":"kept","label":"Journal kept, state reported","technical":"exit 8, regen recover","focal":true,"description":"The observation says old, new or uncertain. Nothing is retried, adopted or cleaned up for you: regen recover --action observe shows both trees, and you choose the next step.","data":{"kind":"end"}}
      ],
      "edges": [
        {"id":"to-stage","from":"accepted","to":"stage"},
        {"id":"to-journal","from":"stage","to":"journal"},
        {"id":"to-swap","from":"journal","to":"swap"},
        {"id":"to-check","from":"swap","to":"confirmed"},
        {"id":"yes","from":"confirmed","to":"done","label":"YES"},
        {"id":"no","from":"confirmed","to":"kept","label":"NO"}
      ]
    }
  ]
}
```

## What ReGen reads

| Decision | Gives you | Costs you | Where |
| --- | --- | --- | --- |
| **Only the files you name.** No parent directory, environment variable or network address is consulted | The same command gives the same result on another machine | Every page, include and copied file is listed by hand | `HostRoot::authorize` and `capture` in [`host.rs`](../crates/regen-build/src/host.rs); [paths and roots](agents/cli.md#roots-paths-and-output-replacement) |
| **You name the format.** A file name decides nothing | A `.txt` that holds JSON is read as JSON, and nothing is guessed | `--from` and `--to` on every conversion | `profile` in [`format_cli.rs`](../crates/regen-cli/src/format_cli.rs); [regen-formats](../crates/regen-formats/README.md) |
| **Exact values.** A number keeps its digits; a missing member, `null`, `false` and zero stay distinct | `9007199254740993` arrives digit for digit | Each format has its own typed reader; there is no shared value tree to convert through | `Document` in [`json.rs`](../crates/regen-formats/src/json.rs); [exact source values](agents/operations.md#exact-source-values) |
| **Schemas travel inside the executable** | Checks work offline and never fetch | A copy you supply must match the packaged bytes | `include_bytes!` in [`regen-core`](../crates/regen-core/src/lib.rs); [regen-core](../crates/regen-core/README.md) |

## What ReGen does with it

| Decision | Gives you | Costs you | Where |
| --- | --- | --- | --- |
| **Refuse, never guess.** A value with no counterpart stops the run and is named | No silent change to your data | You change the source or choose a format that holds the value | The refusal codes in [`toml.rs`](../crates/regen-formats/src/toml.rs) and [`yaml.rs`](../crates/regen-formats/src/yaml.rs); [refusal instead of substitution](agents/evidence.md#refusal-instead-of-substitution) |
| **Closed formats.** An unknown field is an error | A typo is reported with its line and column | No private extension fields | `deny_unknown_fields` on every model, for example [`diagram/model.rs`](../crates/regen-render/src/diagram/model.rs); [diagram contract](agents/diagrams.md#scope) |
| **A ceiling on every operation.** Over the limit, the whole operation fails | Memory and time stay predictable; nothing is cut to fit | Very large inputs are refused; a big diagram is split into views | `Limits::bounded` and `validate` in [`regen-core`](../crates/regen-core/src/lib.rs); [limits](agents/operations.md#limits) |
| **One registry for every provider.** Built-in formats and your own adapter run through the same evaluator | Your adapter gets the checks the built-in ones get | An adapter declares its inputs, outputs and identity in full | `ProviderRegistry` and `evaluate` in [`regen-build`](../crates/regen-build/src/lib.rs); [operations](agents/operations.md#registry-and-execution-identity) |
| **Evaluate first, install after.** A provider writes to a staging sink and never to your directory | A failed run changes nothing on disk | Two phases to report: the transformation and the installation | `StagingSink` and `HostRoot::install`; [installation](agents/installation.md#evaluation-versus-installation) |

## What ReGen writes

| Decision | Gives you | Costs you | Where |
| --- | --- | --- | --- |
| **The whole directory or nothing.** `--output` is replaced in one step | No half-written result; a refusal keeps the previous output | Each command needs an output directory of its own; an interrupted install waits for `regen recover` | `HostRoot::install` in [`host.rs`](../crates/regen-build/src/host.rs); [installation states](agents/installation.md#installation-states) |
| **Records beside every result.** What was written, what was carried, where each byte came from | Coverage and lineage can be answered later, from files | Three more files for each conversion | `FormatProvider` in [`provider.rs`](../crates/regen-formats/src/provider.rs); [report files](agents/formats.md#installed-report-files) |
| **Counts over named totals, never a score.** Each number says what it was counted over and who counted it | Like is compared with like | No single figure to rank converters by | Module text of [`measure.rs`](../crates/regen-formats/src/measure.rs); [reading a metric](agents/metrics.md#reading-a-metric) |
| **Shared parsers are stated.** The measuring host reads with the format's own parser and records `correlated_parser` | One parser to maintain, and no hidden agreement | An independent check needs an [assurance experiment](agents/assurance.md) | [`measure/step.rs`](../crates/regen-formats/src/measure/step.rs); [regen-formats](../crates/regen-formats/README.md) |
| **Output opens offline.** A report, a diagram and the explorer are single files with their fonts inside | Mail it, print it, open it from disk | Larger files; a long diagram book is split across pages | `explore_page` in [`measure_cli.rs`](../crates/regen-cli/src/measure_cli.rs); [budgets](agents/diagrams.md#budgets) |
| **A record describes; you decide.** Command reports state `qualification: not_claimed`; a diagram receipt states `presentation-not-evidence` | No report passes for an approval | Acceptance stays a separate, human step | [`format_cli.rs`](../crates/regen-cli/src/format_cli.rs), [`diagram.rs`](../crates/regen-render/src/diagram.rs); [evidence and authority](agents/evidence.md#separate-records) |

## Preview and extension

| Decision | Gives you | Costs you | Where |
| --- | --- | --- | --- |
| **The last good build stays on screen.** The preview polls the files you named | A broken save never blanks the page | Changes to the project file need a restart | [`watch.rs`](../crates/regen-dev/src/watch.rs); [regen-dev](../crates/regen-dev/README.md) |
| **The browser can only read.** The preview answers `GET` and `HEAD` on a loopback address | No page can rebuild, write or run anything | No editing from the browser; sharing needs your own server | `View::respond` in [`regen-dev`](../crates/regen-dev/src/lib.rs); [regen-dev](../crates/regen-dev/README.md) |
| **Nothing registers itself.** An executable adapter is registered by path; the MCP server keeps no state and reads a path only under the root its operator fixed at start | You know what can run | Registration is manual; MCP callers pass content inline, or a path under that root | Module text of [`executable.rs`](../crates/regen-build/src/executable.rs) and [`mcp_cli.rs`](../crates/regen-cli/src/mcp_cli.rs) |
| **Rule tables describe; conversions never consult them** | A table cannot change behaviour | Table and code are kept in step by tests | Module text and tests of [`rules.rs`](../crates/regen-formats/src/rules.rs) |

## How the workspace is built

| Decision | Gives you | Costs you | Where |
| --- | --- | --- | --- |
| **Libraries start empty; the executable chooses.** The `regen` default selects what this guide uses | A minimal build links 29 packages, the default 153 | A missing command names the feature to add | Each `Cargo.toml`; [feature sets](agents/features.md) |
| **Dependencies point at shared contracts.** `regen-core` depends on no other ReGen crate | One definition of an artifact, a limit and a diagnostic | A change to a shared shape touches every crate | [`regen-core`](../crates/regen-core/README.md); [architecture](agents/architecture.md#packages-and-owning-layers) |
| **Extensions are leaves.** Asset and database snapshot extensions are never linked into `regen` | The executable stays small | You compose them yourself | Workspace `Cargo.toml`; [crates](agents/crates.md) |
| **Exact pins.** Toolchain and versions resolved in the lock file | No surprise upgrade | Upgrades are deliberate work | Release builds use `--locked`; an `=` requirement in a manifest pins that dependency exactly; [SECURITY.md](../SECURITY.md#exact-pins) |
| **Parsers are changed at the source.** Tera and html5ever are vendored forks that report what they read; the YAML scanner fork keeps line breaks exactly | Records come from the real parser, never from matching output text | Forks to maintain, each with its provenance | Module text of [`template.rs`](../crates/regen-render/src/template.rs) and [`html.rs`](../crates/regen-render/src/html.rs); [formats](agents/formats.md#feature-and-dependency-selection) |
| **One pure model for native code and the browser** | A Studio page computes what the command line computes | A WebAssembly build with a fixed interface | [regen-state](../crates/regen-state/README.md) |
| **No incremental compilation** in any profile | Compiler caches such as sccache can reuse work | Slower rebuilds without a cache | Workspace `Cargo.toml`; [CLI contract](agents/cli.md#feature-selection) |

## Decided, reason not recorded

The code makes these choices and no source in the repository states why:

- The release profile uses thin link-time optimisation, one codegen unit and stripped symbols.
- A bare `cargo build` builds `regen-cli` only (`default-members`).
- `regen-cli` links `regen-dev` in every build, the minimal one included.
- `regen-state` is the one library with a default feature, `builtin-model-wasm`.
- The diagram limits are nine boxes and twelve arrows in a view (twelve boxes and sixteen arrows in an assurance-case view) and 32 views in a book; the rule to refuse is explained, the numbers are given without a derivation.

## Next

[Qualification and testing](qualification.md): see which checks exercise the supported workflows.

The same decisions as contracts, with codes and limits, are in the [agent track](agents/README.md).
