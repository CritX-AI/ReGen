<!-- SPDX-License-Identifier: Apache-2.0 -->
# CLI contract

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Install ReGen and convert a file](../start.md).

**Use this page to:** look up any `regen` command: synopsis, flags, defaults, feature gate, installed files, channels, exit and refusal codes, path rules.

## Command index

Authoritative surface: `regen --help` (short), `regen --help-expert` (full command, feature and recovery reference). `regen --version`: *observed* `regen 2.0.0`.

- `init`, `run`, `preview`: [project](#project-commands), a starter site or report; feature gate: default
- `select`, `extract-text`: [pointer](#pointer-commands), one value or one string's exact bytes; minimal
- `project`, `rename`, `collect`, `order`, `index`, `resolve`: [direct structured operations](#direct-operations); minimal
- `normalize`, `convert`: [serializer rewrite; checked conversion](#normalize-and-convert); `json` minimal, else each format's feature
- `roundtrip`: [check a declared inverse](#roundtrip); both profiles must be installed.
- `rules`, `model`, `measure`, `trace`: [rule tables, format models, transformation metrics and element traces](#measure-rules-and-model); the formats' features; `measure --explore` needs `diagram`
- `capabilities`: [what this build offers](#capabilities-and-mcp), one `regen.capabilities/1` record; minimal
- `mcp`: [the operations of `capabilities` as MCP tools](#capabilities-and-mcp) on stdin and stdout; `mcp`, in the default build
- `render`, `site`: [one JSON object through one HTML template; multi-page, multi-language site](#render-and-site); `site`
- `watch`: [rebuild one document](#watch) on file change; `watch`, with `--http` `watch-http`
- `graph`: [render a supplied graph](#graph); `graph`
- `diagram`: [render supplied diagram presentation data](#diagram); `diagram`
- `inspect`, `docs-dev`, `documentation`: [serve or produce generated guides](#documentation-commands); [documentation.md](documentation.md)
- `build`, `transform`, `recover`, others: [expert](#expert-commands), explicit controls, `--root DIR` required; `executable-*` need `executable`

Ordinary commands (`init` to `diagram`):

- Need no CritX service, model provider, database, account, authored BuildPlan, request file or declaration file.
- Receipt: each completes only its own verified receipt, so repeats need no cleanup (*observed* also for `init`, `run`, `roundtrip`, `diagram`); expert commands retain theirs: [receipts](installation.md#receipts-and-automatic-completion).
- Composition (`render`, `site`, `graph`): one ordinary `BuildPlan` (resource closure, native parse validators, format-validity-only policy, complete output declarations) over the observed executable `PackageIdentity` and exact compiled descriptors, via ordinary registry, staging sink and `HostRoot::install`; no direct renderer writes; fallible inspection reads and report serialization precede installation. `graph`: `build::wire::with_plan`, `GraphProvider`, all three unchanged graph schemas, three source/output parser registrations, five output declarations.
- Generated output maximum (pointer commands, `render`, `site`): `min(Limits.output_bytes, Limits.stream_bytes, Limits.memory_bytes / 8)` = 33,554,432 bytes with current bounded limits; raises no limit. Native limits apply to every command: parser, source/configuration storage, template, origin, graph, resource, provenance/report, sink, installer.

## Feature selection

The [prebuilt executable and container](../start.md#install-a-prebuilt-executable) have every CLI feature. Run `regen capabilities` to inspect the installed build.

`cargo install --locked regen-cli` installs the default `regen` command with the dependency versions tested for this release. Add `--no-default-features` for a minimal build or `--features reqif,rst,sysml-json` for the requirements formats. The checkout builds below write `target/debug/regen`.

```sh
cargo +1.100.0 build --locked --offline -p regen-cli --bin regen
./target/debug/regen init --kind site --output my-site
./target/debug/regen run --root my-site
./target/debug/regen preview --root my-site
```

```sh
cargo +1.100.0 build --locked --offline -p regen-cli --no-default-features --bin regen
./target/debug/regen --help
./target/debug/regen --version
```

```sh
cargo +1.100.0 build --locked --offline -p regen-cli --no-default-features \
  --features jsonl,yaml,toml,markdown,frontmatter --bin regen
```

- Default: site rendering, loopback preview, YAML, TOML, JSONL, the MCP server.
- Minimal (`regen-cli --no-default-features`), library defaults: no `regen-render` or HTML/site dependency.
- Formats: `markdown` gives `commonmark`; `frontmatter` selects the parsers for `yaml-frontmatter` and `toml-frontmatter` (already in the default build); curated formats group `yaml,toml,jsonl`; the formats of the default build: third block. [Profiles](formats.md#profiles).
- `watch-http` adds `watch` and the bounded loopback HTTP server.
- `graph = ["dep:regen-render", "regen-render/graph"]`: graph renderer and its HTML parser, not site/Tera composition.
- No capability, dependency or provider is acquired or discovered at run time and no private checkout is read: rebuild to change available commands. Network transports need explicit selection.
- `mcp = []`: `regen mcp` is in the default build and adds no dependency.
- Every feature with what it selects, and the named builds with their package counts: [Feature sets and builds](features.md).
- Unavailable, exit 3 before source capture or installation: `site_unavailable` (`render`, `site` without `site`; stated in sources, not observed), `graph_unavailable` (`graph` without `graph`; message carries rebuild guidance), `format_feature` (`--format`, `--from` or `--to` names a format not compiled in; rejects before the host root opens), `mcp_unavailable` (`mcp` in a build made without `mcp`), `explore_unavailable` (`measure --explore` without `diagram`; stated in sources).
- Source build: Rust 1.100.0 (edition 2024), native linker, locked cached Cargo dependencies, repository root; `--offline` installs nothing missing.
- Compiler cache: workspace `dev`, `test`, `release` profiles disable incremental compilation so wrappers such as sccache reuse eligible compilations; wrapper and cache location are host Cargo settings, not repository paths; Cargo links binaries normally.
- *Observed* binary has `site`, `preview`, `watch` with `--http`, `yaml`, `toml`, `jsonl`, `roundtrip`, `diagram`; the default build also reads `commonmark`, `yaml-frontmatter` and `toml-frontmatter`. Add `graph` to render a graph.

## Roots, paths and output replacement

- Root: the current directory authorizes the default host root; `--root DIR` selects another existing root; expert commands require it (`usage: missing --root`).
- Paths: every input, control, `--project`, `--source` file and `--output` is root-relative, safe UTF-8; physical names may contain spaces or Unicode. `host_path`: non-normal or ambiguous path component (`..`, absolute path).
- Fail closed: symlinks (`symlink`: a host path traverses one), unsafe paths, incomplete bindings, duplicate IDs or keys, portable-target collisions. Races, sandbox: [host limits](installation.md#host-authorization-and-durability-limits).
- `--output` (always explicit), `--destination`: frozen portable ASCII paths. `destination`: output or manifest `output` is no valid portable destination, for example `.`; the output cannot be the root.
- `output_parent`: output parent does not exist; reported as installation observation `outcome: old`, `synchronized: false`, `cleanup_pending: true`.
- Replacement: `--output` replaces the complete directory, never individual files (*observed:* a prior `sub/x.json` is gone after the next install). Keep sources and unrelated files outside.
- `input_output_overlap`: the output must be separate from every supplied file or directory. Paths are compared in both directions, ignoring ASCII case; Windows also resolves existing long names. On Unix, an existing output directory must not have the same device and inode as any existing ancestor of a source (including the source itself). The same rule applies in reverse: a source directory must not contain the output, even if the output's final components do not yet exist. Overlap is refused before anything is written or removed.
- Capture first: sources are frozen before pure operations; pure pointer and configuration preparation reads no filesystem, clock, random, environment or network state. No ancestor search, network discovery, filename-based format guess, template or asset directory scan, hidden default, time/random identity.
- Arguments: valid UTF-8; a flag repeats only where its synopsis shows `...` (`--select`, `--source`, registration pairs).
- Embedded: exact public schemas and profiles; supplied `--schema`, `--profiles` copies must match the packaged bytes; no schema or catalog network lookup.

## Output channels

- Success: stdout one line naming the installed path and any explicit non-dot root, `Installed o/result.json (under --root "rr")` (*observed*); stderr empty.
- Success with `--json`: stdout one JSON document: complete evaluation ([observed fields](operations.md#evaluation-result)), closure, inventory, command-specific report, `installation_initial` (install observation), `installation` (final completion observation).
- Refusal before installation: stderr `regen: <code>: <message>`; stdout empty or, with `--json`, the structured failure document. Install commands first print `regen: no successful installation reported; correct the error and retry.` and a `regen recover --root "ROOT" --output "DIR" --action observe --json` hint for retained recovery state. Provider failures first print `regen: provider <request_id> <node_id> <stage>: <diagnostic JSON>` (*observed*).
- Exit 8 (*observed*): stdout, with stderr empty, `Installation needs attention: <code>: <message>. Outputs may be old or uncertain. …`; with `--json` the full result with `installation.error` set.
- Expert command: stdout JSON success result with or without `--json` (*observed* for `recover`); stderr human error line.
- `rules`, `model`, `trace`, `capabilities`: stdout one JSON document with or without `--json`, nothing installed (*observed*). `measure`: stdout one result line of counts and the installed records; with `--detail` or `--select`, the view of the installed record instead. `mcp`: stdout carries protocol messages only.
- `watch`, `preview` with `--json`: stdout one JSON event per line; stderr build failure diagnostics.

Structured failure document (*observed*): `disposition`, `transformation` (`not_accepted`), `installation` (`not_attempted`), `diagnostics[]` (`code`, `severity`, `phase`, `message`, `related_ids`, `spans`, `units`), `byte_offset`, `host_validation`, and `provider_diagnostics[]` when a provider refused. Spans: `artifact_id`, `sha256`, `start`, `end`. `measure` adds `metrics`, the record of a run that stopped. `capabilities`, `trace`, `rules`, `model`, `measure`, `convert` and `normalize` add `next`, what to do: `fix_input`, `supply_artifact` (with `artifact`), `select_less` (with the option and its command), `use_cli`, `needs_feature` (with `feature`), `retry_later` or `report`. `regen mcp` returns the same document as a refusal ([MCP server](mcp.md#refusals-and-limits)). A `message` can quote a key, a name or a value of the input in full.

`map` distinguishes `fix_mapping`, `fix_report` and `raise_limit` (with `next.limit`). `mapping_line` is one-based; `byte_offset`, when present, is in the report.

## Exit codes

Exit, `--help-expert` label: meaning; `disposition`.

- 0, complete/new: completed, synchronized, clean installation or verification; `completed`
- 2, invalid/usage; `invalid_input` (*observed*)
- 3, unsupported: format, pair, value or absent feature; `unsupported` (*observed*)
- 4, dependency incomplete, for example an undeclared template prerequisite; `dependency_incomplete` (*observed*)
- 5, limit exceeded; `limit_exceeded` (*observed* for `measure --trace` with a listing budget too small for the trace)
- 6, cancelled
- 7, host/provider failure: other host, protocol or report failure; `provider_error` (*observed*)
- 8, install old/uncertain: installation or recovery incomplete or uncertain; `attention_required` for `recover`; ordinary commands keep `disposition: completed` and set `installation.error` (*observed*)

Exit code and human status reflect the final installation observation; a completed transformation never becomes installation success.

## Refusal and diagnostic codes

Unless stated: refused before installation, nothing installed, prior output byte-identical. This page's codes are *observed* unless marked; each trigger is here or in the linked section.

- Exit 2: `usage`, `type`, `constant`; [paths](#roots-paths-and-output-replacement): `input_output_overlap`, `destination`, `host_path`, `symlink`; [pointer](#pointer-commands): `pointer_missing`, `pointer_index`, `pointer_escape`, `pointer_type`; [roundtrip](#roundtrip): `roundtrip_relation`, `roundtrip_preformat`, `roundtrip_relation_failed`; [project](#project-commands): `project_exists`, `project_path`, `project_kind`; [render](#render-and-site): `render_resource`, `tera`; [diagram](#diagram): `diagram_render`; [watch](#watch): `view_bind`, `watch_output`; [inventory](#inventory-verification): `source_type`, `undeclared_source`; [measure](#measure-rules-and-model): `rule_table`, `rule_conflict`, `reference_origin`, `population_changed`, `measure_cases`, `measure_candidate`, `element_list`, `rule_trace`, `format_model`, `trace_steps`, `chain_broken`, `view_select`
- Exit 3: [features](#feature-selection): `format_feature`, `site_unavailable`, `graph_unavailable`, `mcp_unavailable`, `explore_unavailable`; [roundtrip](#roundtrip): `roundtrip_profile`; [measure](#measure-rules-and-model): `rule_table_undeclared`, `format_model_undeclared`, `inverse_undeclared`, `format_unreadable`
- Exit 5: [measure](#measure-rules-and-model): `limit_exceeded`
- Exit 4: `dependency_incomplete` ([render](#render-and-site), [inventory](#inventory-verification))
- Exit 7: `host_io`: root, input, manifest, site resource or recovery journal does not exist
- Exit 8: [paths](#roots-paths-and-output-replacement): `output_parent`
- Exit 2, 3 or 4, following the inner provider diagnostic: `provider_operation`, wrapper line `compiled provider did not complete`
- No exit: [project](#project-commands): `project_settings_changed`
- Exit 2, `changed_source`: the named file was replaced or modified while ReGen opened or read it, or the read ended early or continued past the observed length. This can also be the `regen` executable itself: ReGen reads it to identify which program produced the record. Wait for the save or build to finish, then run again.
- `usage`: missing, unknown, duplicate or conflicting flag; missing or out-of-range value. Messages include `missing --pointer`, `missing value for --bogus`, `unknown explicit format`, `the command selects the operation; do not supply --kind`, `--source is not valid for this command`, `choose exactly one of --pointer and --selection`, `--ticks must be 1..86400`, `--interval-ms must be 25..60000`, `disposable refresh requires an explicit --http or --export transport`, `--config cannot be mixed with --view`, `destination must be a portable path distinct from format reports`, `unknown recovery action`.
- `type`: provider diagnostic `expected string` (`extract-text` on a nonstring), `expected object` (`render` input is not an object).
- `constant`: a fixed format member differs, for example manifest `format` is not `regen.project/1`.

`run`, `convert`, `measure`, `site`, `render`, `diagram` and `documentation` do not wait or retry a changed file. The check is not configurable. A save after capture does not update bytes already read. In `measure --cases`, an unread case input counts as missing rather than supplying bytes for that case.

A running `preview` or `watch` keeps the last good page, if any, when capture fails or a save makes the build obsolete. The next poll checks again. `docs-dev` needs a successful first build to start; after that it keeps the last good guide and rebuilds on changed inputs or after an obsolete build.

Owned by other pages:

- [Conversion matrix](formats.md#conversion-matrix), exit 3: `conversion_profile`, `json_toml_null`, `json_toml_root`, `json_toml_integer`, `json_toml_float`, `toml_json_datetime`, `toml_json_nonfinite`, `yaml_json_nonfinite`, `yaml_toml_root`, `yaml_toml_null`, `yaml_toml_integer`, `yaml_toml_float`, `toml_yaml_datetime`, `toml_yaml_nonfinite`, `json_jsonl_root`
- [Per-format behaviour](formats.md#per-format-behaviour), exit 2 at stage `original_format_validity`: `duplicate_key`, `json_syntax`
- [Installation states](installation.md#installation-states), [recover actions](installation.md#recover-actions): `recovery_required` (exit 8), `recovery_conflict` (exit 2); exit 8 handling and journals
- [Adapter CLI commands](adapters.md#cli-commands): `executable_unavailable` (exit 3)
- [Documentation producer](documentation.md): `docs_output`, `docs_selection`, `service_initial_build`

## Request identity

`--request ID` supplies an explicit valid ID. Defaults take no time, random, host-path or output-directory value. Default ID; preimage:

- `select`, `extract-text`: `simple-<sha256>`; versioned tag `regen.simple-request/1`, operation name, original captured input, configuration and declaration SHA-256 values, newline-separated
- Direct operations: `simple-<sha256>`; `regen.simple-request/2`: length-framed operation, input count, each ordered source ID, then exact source, configuration and declaration digests
- `normalize`, `convert`: `format-<sha256>`; the complete generated plan
- `render`: `render-<sha256>`; `regen.render-cli-request/1\n<completed_plan_sha256>`
- `site`: `site-<sha256>`; `regen.site-cli-request/1\n<completed_plan_sha256>`
- `graph`: `graph-<sha256>`; `regen.graph-cli-request/1\n<plan_sha256>` (domain-separated)
- `roundtrip`: `roundtrip-<sha256>` (*observed;* same ID for the same input in two output directories); preimage not stated
- `measure`: `measure-<sha256>` (*observed*); `regen.measure/1\n<conversion>\n<input_sha256>\n<metrics_record_sha256>`; with `--cases`, `regen.measure-cases/1\n<conversion>\n<population_sha256>\n<metrics_set_sha256>`. `<conversion>` is the conversion mode, the id of a table supplied with `--rules`, or `supplied-pair`
- `diagram`: `diagram-<sha256>` (*observed*); preimage not stated
- `init`: `regen-project-init` (*observed*), fixed

Defaults are stable across fresh output directories (request, result, closure identity), physical root and source-file relocation without ID or byte change. They change with any captured input byte (whitespace included, even with unchanged parsed meaning), exact control or declaration bytes, selected controls, a selected source, logical names. A completed plan binds exact operation, configuration, context, template and prerequisite bytes, logical names, embedded controls and resources, schemas, parser/policy/declaration resources, limits, implementation identity.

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
- `preview --http IP:PORT`: numeric loopback IP (`view_bind`); default: a loopback port is chosen and the actual URL printed; *observed:* port `0` binds a free port. `--ticks N`: 1 to 86400. `--json`: the [Watch](#watch) events; `watch_stopped` adds `project` and `message`.

Files (*observed*):

- `init --kind site`: `artwork-notice.txt`, `brand/logo.svg`, `brand/mono.svg`, `brand/motion.svg`, `font-notices.txt`, `fonts.css`, `guide.json`, `home.json`, `language.json`, `LICENSE`, `page.html`, `presentation.js`, `regen.project.json`, `shared.json`, `site.css`, `site.json`
- `init --kind report`: `brand.html`, `fonts.css.html`, `licenses.html`, `presentation.js.html`, `regen.project.json`, `report.css.html`, `report.html`, `report.json`
- `run`, site, under `public/`: `index.html`, `editing/index.html`, `assets/*`, `offline-packet.json` (`regen.offline-packet/1`), `regen-site.json` (`regen.site-report/1`), `regen-site-pages/page-<sha256>.json` (one per page), `sitemap.xml`
- `run`, report, under `public/`: `index.html`, `regen-render.json`
- `run`, guide, under `output`: `index.html`, `<slug>/index.html` for each selected chapter, `agents/all.txt`, the shell stylesheet and only the component assets the pages select
- `preview` (site or document): the same tree under `public/current/`; files outside `current/` untouched

Manifest: only `ROOT/regen.project.json`, unless `--project FILE` (root-relative). Members of `regen.project/1`:

- `format`: `regen.project/1`
- `kind`: `site`, `document` (the report starter), or `guide`; else `project_kind`
- `config`: site configuration or guide selection; `null` for a document
- `input`, `template`: for a document, its data and entry template; for a guide, `input` is `null` and `template` names the plain-text edition template; both are `null` for a site
- `resources`: logical names mapped to root-relative files. Name each template include as the template uses it. A guide exposes its named JSON originals as `shared.NAME`.
- `output`: dedicated root-relative destination (starters: `public`)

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
cargo +1.100.0 build --locked --offline -p regen-cli --no-default-features --bin regen
./target/debug/regen select --input examples/baseline/input.json \
  --pointer /records/0/number --output target/review-number --json
./target/debug/regen project --input examples/baseline/input.json \
  --config examples/baseline/project.json --output target/review-packet --json
```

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
    [--records auto|compact] [--capacity NAME] [--mode full|quick]
    [--needs-config FILE] [--mapping FILE] [--loss FILE]
    [--root DIR] [--destination FILE] [--request ID] [--json]
regen convert --from FORMAT --to FORMAT --input FILE --output DIR
    [--conversion MODE] [--records auto|compact] [--capacity NAME] [--mode full|quick]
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
cargo +1.100.0 build --locked --offline -p regen-cli --no-default-features \
  --features toml --bin regen
./target/debug/regen convert --from json --to toml \
  --input examples/transformations/inputs/toml-compatible.json \
  --output target/relation-toml --json
./target/debug/regen convert --from toml --to json \
  --input target/relation-toml/result.toml \
  --output target/relation-json --json
```

- `FORMAT`: `json`, `yaml`, `toml`, `jsonl`, `commonmark`, `yaml-frontmatter`, `toml-frontmatter`, with the table and HTML formats `csv` and `html`, and with the requirements features `reqif`, `rst`, `rst-needs`, `needs-json`, `sysml`, `sysml-json`; always explicit. Extensions and filenames never select a format or frontmatter. `regen capabilities` lists the formats a build reads.
- With `xml` or `xhtml`, the additional format names are `xml` and, for an `xhtml` build, `xhtml`. Their default result names are `result.xml` and `result.xhtml`. `select` and `extract-text` still use JSON pointers on JSON, not XPath on XML. Convert XML to its JSON tree first to use those operations.
- `convert` pairs: JSON, YAML and TOML in either direction; JSON arrays to and from JSON Lines; and the same profile (*observed:* equal `--from` and `--to` completes); features outside the default build add the conversions `capabilities` lists under `conversions`. Every other pair refuses (`conversion_profile`). `--conversion MODE` names a declared conversion that the two formats do not select alone.
- `--records auto` (default) writes `format-dispositions.json` and `format-provenance.json` per unit for a source of at most 131,072 bytes and in the compact form above it; `--records compact` writes the compact form at any size. CommonMark and the front-matter formats write per unit at any size and refuse `compact` (`compact_records`). [Compact records](formats.md#installed-report-files).
- `--mode full` (default) writes every record; `--mode quick` installs the result and `format-inventory.json` alone. `--capacity bounded` (16 MiB of reports, 256 MiB of accounted memory) or `large` (64 MiB, 1 GiB); a command that names a requirements format starts `large`, any other `bounded`. A run whose records exceed the capacity is refused with `limit_exceeded`, and its message and `next` name `--records compact` first and `--mode quick` second.
- `--needs-config`, `--mapping`, `--loss`: the files a requirements conversion reads beside its input.
- Installs the result (`--destination` default `result.json`, `result.jsonl`, `result.yaml`, `result.toml`, `result.md`, `result.reqif`, `result.rst`, `needs.json` or `result.sysml`) plus `format-inventory.json`, `format-dispositions.json`, `format-provenance.json`, and for compact records `format-source-units.json` and `format-output-units.json`. These five names are reserved: a `--destination` that names one is refused with `usage` (`destination must be a portable path distinct from format reports`).
- A refusal creates no output directory (*observed*).
- *Observed* TOML bytes for `toml-compatible.json`: `"number" = 9007199254740993`, `"enabled" = false`, `"name" = "Delta"` on three lines.
- Accepted and rejected input, refusal codes, declared losses, writer bytes, report contents, chain rules: [conversion matrix](formats.md#conversion-matrix), [per-format behaviour](formats.md#per-format-behaviour).

Maintained `formats` group expectations need Python 3.9+ and a caller-selected binary:

```sh
cargo +1.100.0 build --locked --offline -p regen-cli --no-default-features \
  --features yaml,toml,jsonl --bin regen
REGEN="$(pwd)/target/debug/regen"
scratch="$(mktemp -d)"
python3 examples/transformations/run.py --binary "$REGEN" \
  --work-dir "$scratch" --group formats
```

The [runner](../../examples/transformations/README.md) uses a fresh scratch child, retained command logs, immutable expectations and exact rejection checks. Its JSON comparison preserves member order, duplicate members, decoded Unicode and number lexemes; it establishes no independent format semantics.

## Roundtrip

```text
regen roundtrip --from FORMAT --via FORMAT --input FILE --output DIR
    [--relation FORMAT-values|bytes] [--preformat native] [--records auto|compact]
    [--capacity NAME] [--mode full|quick] [--needs-config FILE] [--mapping FILE]
    [--loss FILE] [--root DIR] [--json]
```

Reconstructs from the actual forward output, checks the selected relation, then installs both outputs and the native reports together. Sources: `--help` and observation.

- Select a pair with a declared inverse: JSON via TOML, YAML or JSON Lines; YAML via JSON or TOML; TOML via YAML; JSON Lines via JSON. With `csv` enabled, ReGen also checks CSV via JSON Lines and JSON Lines via CSV. See [conversion matrix](formats.md#conversion-matrix). With the requirements features, a requirements format can also go through another with a conversion each way. An unsupported route gives `roundtrip_profile`. `--records`, `--capacity`, `--mode` and the resource files are those of `convert`.
- `--relation`: source values or `bytes`. The default is the source relation: `json-values`, `yaml-values`, `toml-values`, `jsonl-values` or `csv-values`. Other names give `roundtrip_relation`. `json-values`: member order significant, numbers compared as exact lexemes; JSON formatting and string escape spelling ignored (*observed:* `{"a":"\u007f"}` passes). `bytes`: reconstruction byte-identical to the compared input.
- `--preformat`: `native` or `none` (*observed*); else `roundtrip_preformat`; omitted means no preformat stage. `native` first writes the input through its source writer (`formatted.EXT`), keeps and identifies the original bytes, and compares the reconstruction with the formatted input. A byte comparison still requires identical reconstructed bytes.

Cases (*observed*):

- Compact input: `Roundtrip json-values: pass. Installed trip/forward.toml, reconstructed.json and regen-roundtrip.json.`
- Pretty-printed input: passes `json-values`, also with `--preformat native`; fails `bytes` (`roundtrip_relation_failed: actual JSON -> TOML -> JSON reconstruction does not satisfy bytes; prior output retained`, nothing installed); passes `bytes` with `--preformat native`, `formatted.json` equal to `reconstructed.json` byte for byte.
- `{"c":-0}` fails `json-values` (`roundtrip_relation_failed`).
- `{"name":null}`: `json_toml_null`, exit 3; an earlier installed output stays unchanged.

Installs `forward.EXT` (via format), `reconstructed.EXT` (source format), `regen-roundtrip.json`, and `forward/`, `inverse/` (each stage's `format-inventory.json`, `format-dispositions.json`, `format-provenance.json`, and with compact records `format-source-units.json` and `format-output-units.json`). Only with `--preformat native`: `formatted.EXT` and `preformat/` (formatted input, that stage's three reports).

Members of `regen.roundtrip/1` (`regen-roundtrip.json`):

- `request_id`: `roundtrip-<sha256>`
- `input`: `path`, `sha256`, `bytes` of the original input, also when preformatted
- `relation`: `selected`, `verdict`, `object_order: "significant"`, `number: "exact_lexeme"`, `scope: "actual selected forward and inverse implementation outputs; not independent domain qualification"`
- `forward_output`, `reconstructed_output`: `id`, `role`, `media_type`, `profile`, `bytes`, `sha256`
- `forward`, `inverse`: the two stage reports (full evaluations)
- `checks`: `forward_format_validity`, `reconstruction_format_validity`, `selected_reconstruction_relation`; `forward_domain_validation: not_run`, `independent_implementation_equivalence: not_run`
- `qualification`: `not_claimed`
- `preformat` (with `--preformat native`): `mode`, `profile`, `original_bytes`, `formatted_output`, `compared_input: "formatted_output"`, `typed_values{kept,total}`, `other_units_excluded`, `stable_when_formatted_again`, `original_relations{FORMAT-values,bytes}`, `stage`

`--json` prints the report plus `inventory`, `installation`, `installation_initial` and `message`. Other dimensions need an [assurance experiment](assurance.md).

## Measure, rules and model

```text
regen rules [--from FORMAT --to FORMAT]
    [--check TABLE.json [--source-model FILE] [--target-model FILE] [--root DIR]]
regen model --format FORMAT
regen model --check MODEL.json [--elements LIST.json --input FILE] [--root DIR]
regen measure --from FORMAT --to FORMAT --input FILE --output DIR
    [--candidate FILE] [--inverse] [--reference FILE
    [--reference-origin authored|engine:NAME|suite:NAME]] [--trace
    [--max-elements N]] [--explore] [--time N] [--records auto|compact]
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
    [the pair options of measure] [--conversion MODE] [--records auto|compact]
    [--needs-config FILE] [--mapping FILE] [--loss FILE]
    [--max-elements N] [--capacity NAME] [--root DIR] [--json]
regen trace --steps STEPS.json [--records auto|compact] [--needs-config FILE]
    [--mapping FILE] [--loss FILE] [--max-elements N] [--capacity NAME] [--root DIR] [--json]
rules, model, measure, trace and capabilities: [--detail summary|full] [--select PART]...
```

```sh
regen measure --from json --to toml --input examples/transformations/inputs/toml-compatible.json \
  --output measured --inverse
```

*Observed:* `Convert: 3 of 3 values, 3 of 3 names, 1 of 1 containers carried; 6 of 6 same value, 8 of 8 same class, 8 of 8 same place, 1 of 1 in order, 6 of 6 same spelling; 71 units not carried; restored: bytes; 9 of 16 rules exercised. Installed measured/regen-metrics.json.`

- `rules`: prints the rule tables this build holds with their table metrics (`regen.rule-tables/1`); `--check` analyses a supplied `regen.adapter-rules/1` table against format models, and a table with conflicting rules exits 2 with its analysis printed.
- `model`: prints a `regen.format-model/1` and the conversions that read or write the profile; `--check` reads a supplied model and holds a supplied element list to it (`regen.format-model-check/1`).
- `measure` with `--candidate` measures any pair without running anything: a checked conversion, two formats this build reads, or a format it cannot read, named by `[a-z0-9][a-z0-9-]{0,31}` and measured from a supplied element list (`regen.element-list/1`). `--rules` and `--rule-trace` supply the candidate's own rule table and its account of the rule each element followed (`regen.rule-trace/1`); `--inverse-candidate` its own reconstruction. Numbers over a supplied list are stated as declared.
- `measure`: runs the compiled conversion, or measures a supplied `--candidate`, and installs `regen-metrics.json` (`regen.transformation-metrics/1`) beside the result and its format records (five with compact records); `--cases` measures a frozen set into `regen-metrics-set.json`; `--trace` adds `regen-trace.json` (`regen.element-trace/1`); `--explore` adds `explore.html`. `--records`, `--capacity` and the resource files act as on [`convert`](#normalize-and-convert); `--conversion MODE` names the conversion where the two formats do not select one.
- A refused input behaves as `convert`: exit 3, nothing installed, prior output unchanged; with `--json` the failure document carries the refusal's metrics record. A refused case inside `--cases` is a counted outcome and the command exits 0.
- `trace`: prints the element trace (`regen.element-trace/1`) of one transformation, with the options of `measure`, or of a chain of 1 to 15 conversions named by a `regen.trace-steps/1` file (`{"format":"regen.trace-steps/1","steps":[{"from","to","input","candidate"}]}`; `input` on the first step, a later step reads the previous output; `chain_broken` where a stated input differs from it, `trace_steps` for a document outside that shape). Nothing is installed; `measure --trace` installs the trace of one transformation beside its metrics.
- `--detail summary` prints the record without its long parts (`regen.view/1`): every number with its denominator, basis, scope and checker, every caveat, the digest of the full record under `cite`, what was left out under `omitted`, and the parts to ask for under `more`. `--select PART` (repeatable, at most 16) prints named parts: `metric:ID`, `metric:PREFIX.`, `address:PREFIX`, `kind:KIND`, `ended`, `table:ID`, `member:ID` or a member name; a selector the record does not answer is `view_select`, exit 2. With either, `measure` prints the view of the record it installed. Default: `full`, the record.
- Every option, installed file, refusal, the metric catalogue and the record contracts: [transformation metrics](metrics.md). The `/1` record shapes may change between releases.

## Capabilities and MCP

```text
regen capabilities [--detail summary|full] [--select PART]...
regen mcp [--root DIR]
```

- `capabilities`: prints `regen.capabilities/1` (*observed*: 6,826 bytes in the default build, the summary 2,748): the version, `package_sha256` (the digest of the executable that printed it), the compiled features, the protocol revisions, the limits of the server, the views, every operation with its class, command, tool and records, the formats with whether this build reads each and the feature that adds it, the conversions with their inverse and rule table, the resources of the requirements formats, the modes, the record files and `per_unit_source_bytes`, and the schemas by `$id` and digest. It reads nothing but the executable. `--select` takes `operations`, `formats`, `conversions`, `resources`, `modes`, `records`, `schemas`, `limits`. The table of operations: [Commands, MCP tools and skills](interfaces.md#operations).
- `mcp`: serves the operations of `capabilities` that name a tool, as ten Model Context Protocol tools on stdin and stdout, with the records and refusals of these commands. `--root DIR` (absolute) lets a call name files under that directory; nothing is written. Registration, protocol, tools and limits: [MCP server and adapter loop](mcp.md).

## Render and site

```text
regen render --input DATA.json --template DOCUMENT.html --output DIR
    [--source NAME=FILE ...] [--root DIR] [--capacity bounded|large] [--request ID] [--json]
regen site --config SITE.json --output DIR
    [--source NAME=FILE ...] [--root DIR] [--request ID] [--json]
```

```sh
cargo +1.100.0 build --locked --offline -p regen-cli --no-default-features \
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
  --template examples/build-report/page.html \
  --source components.html=examples/build-report/components.html \
  --source theme.html=examples/build-report/theme.html \
  --source reader.js=crates/regen-render/src/graph/reader.js \
  --output target/build-report-workflow --json
```

- Provider. `render`: generic `RenderProvider` with `Profile::Tera`, `regen.render-config/1`, HTML-text escaping, safe quoted-attribute policy; baseline JSON parser, generic HTML parser; embedded common and document schemas, profile catalog; no generated site configuration, metadata, locales, canonical URL, sitemap or source defaults. `site`: `SiteProvider` with its parsers; selected bytes decoded by `site::Config::decode` as unchanged `regen.site-config/1`, keeping the native meaning of languages, complete translation sets, localized routes, mount, deployed/offline links, root context, explicit static inventory and adapted-original declarations; also site and static-inventory schemas.
- Template context. `render`: the input object's keys directly: `{"name":"Ada"}` serves `{{ name }}`; no `title`, `description` or `page` wrapper; the template owns HTML title and language. `site`: page data under `page` with required string `title`, `description`: `{{ page.title }}`; `{{ page.data.message }}` reads authored nested `data.message`; locale and routing namespaces.
- Required logical sources. `render`: `document.json` (exact input context), `document.html` (exact entry template); `--source` cannot replace either, portable case aliases included. `site`: configuration plus referenced shared, locale and page data, templates, assets, original sources, static inventory.
- File resolution. `render`: `--input`, `--template` root-relative. `site`: relative to the configuration file's parent, under the root: with `--config examples/site/site.json`, `en/home.json` means `examples/site/en/home.json`.
- Products. `render`: primary `document` at `index.html`; native `observations` at `regen-render.json`: lookups and insertions bound to the original JSON artifact, digest, pointer and byte span. `site`: one file a page (`index.html` in its route directory, or the page's `file`, with `media_type` declared or named by the extension), copied assets, native site reports; `site::plan_outputs` owns destinations, media types, profiles, mounted paths, collision checks (portable case, file/directory). A `text/html` page has the HTML profile and HTML processing (autoescape, link and fragment checks, source-binding comment, navigation projection, tailored-build banner); an `application/json` page the unique-key JSON profile and a JSON parse; every other page the opaque profile, rendered in Tera's plain-text context (no autoescape) and written byte-exact. Routes in `regen-site.json` carry `media_type`; `sitemap.xml` lists `text/html` routes. A non-HTML page report has empty `navigation` and `dom_sha256` the SHA-256 of the page bytes.
- Site data (`pages[].data`, `languages[].data`, `shared`, `root_context`): JSON, TOML (`toml11`) or YAML (`yaml12-core-single-string-keys`), by `data_formats` (`{NAME: "json"|"toml"|"yaml"}`) else the extension (`.json`, `.toml`, `.yaml`, `.yml`) else JSON. Captured with that media type and profile; TOML and YAML are converted by the checked conversions `toml-to-json-checked`, `yaml-to-json-checked`; origins of their values have basis `native_converted` and spans in the original file. A declared format that differs from the supplied artifact, or a `data_formats` name that is no selected data, refuses with `site_config`. TOML and YAML need the `toml` and `yaml` features (both default).
- Trust: never granted by a filename, `.html` suffix, local file or source override; no `safe` escape bypass for unreviewed HTML. `render`: environment and `trusted_safe_inputs` empty. `site`: configuration artifact ID `site-configuration`; its `trusted_safe_inputs` selects exact artifact IDs over the configuration, every selected value artifact and the complete template closure.
- Output: `--json` adds `render` (native template observations) or `site` (unchanged native site report); the `site` human line also names the configured site mount.
- Source JSON: never wrapped, normalized or reserialized through a generic value. Admitted: unique-key UTF-8 JSON objects, exactly representable Tera values (precise large integers included). Rejected, never coerced or filled: unsupported shapes, duplicate keys, lossy numeric conversion, missing referenced variables (`tera`: template rendering failed).
- Site `--source NAME=FILE`: overrides one logical resource's default file. `FILE` is root-relative, not config-relative: `--source en/home.json=alternate/home.json` replaces only that source.
- Template closure: includes, imports, parents are never scanned, downloaded or loaded from an ambient directory, and no alternate Tera parser guesses a target. Declare each with an extra `--source` under the exact logical name the template uses: `--source partials/nav.html=templates/nav.html`. `dependency_incomplete` (*observed*): one lies outside the declared closure; admission names the missing logical target or candidate group with `--source` guidance.
- Logical names: portable exact-path rules. `render_resource`: `--source` names `document.json`, `document.html` or anything under `regen-cli-controls/` (reserved for generated controls). Resource artifact IDs: `source-<sha256(logical_name_utf8)>`.
- Originals: exact opaque bytes under the opaque-copy profile; adapted origin mappings stay author-declared. Static inventory: declared external custody, not an observed copy or installed external tree.
- Assets: copied byte for byte. Opaque media inferred from the declared destination: CSS, SVG, PNG, JPEG, WebP, GIF, AVIF, icons, JavaScript, fonts, JSON/XML/text, PDF, WASM; else `application/octet-stream`. No logical resource under conflicting resource kinds or media. No implicit image or font processing, data conversion or source-format adapter.
- Site example output: `index.html`, `bearbeiten/index.html`, `en/index.html`, `en/edit/index.html`, exact copied `assets/site.css`. *Observed* also: `assets/fonts.css`, `assets/font-notices.txt`, and `offline-packet.json`, `regen-site.json`, `regen-site-pages/`, `sitemap.xml` as for a [starter site](#project-commands). No JavaScript or network dependency.
- System fonts need no resource. Author duties, acceptance checks: [evidence](evidence.md#acceptance-examples). Context detail: [regen-render package page](../../crates/regen-render/README.md).
- `render --capacity`: a [named capacity](#documentation-commands), default `bounded`; stated as `convenience.capacity` in the record. It bounds the rendered page through the HTML admission below and the renderer's own limits.
- HTML admission (the format validators of `render`, `site`, `graph` and `diagram`, and the template insertion check): no single factor of the page length. The validity parse reserves 30 bytes per input byte before the native tokenizer starts (copied input, tokenizer strings, coalesced text, pending table text) and charges each tree node, attribute slot and vector at the native callback that creates it; the observed parse (`html::parse`, whose ledger the `render` observations and source units carry) reserves 21 bytes per input byte and charges each ledger record (token, attribute, tokenizer step, diagnostic) and each node with its snapshot. Both charges count against the selected `memory_bytes` and refuse at the first excess (`limit_exceeded`), naming the capacity that admits an upfront refusal. *Measured* with a counting allocator (requested bytes, both buffers of a reallocation): on ReGen's graph pages and deployed guide pages the validity parse held 3 to 22 bytes per input byte and charged 35 to 78, the observed parse held 5.5 to 82 and charged 54 to 148; the densest shape, a page of nothing but `<p>`, held 445 and charged 593 (observed) or 126 and 200 (validity). The single factor it replaces reserved 512. Units (`limits.units`, 1,000,000 in every named capacity) count the observed parse's records and nodes and the validity parse's nodes; storage that is no node (appended text, vector growth, attribute slots) is charged as bytes only.

## Watch

```text
regen watch --input DATA.json --template DOCUMENT.html --output DIR
    [--source NAME=FILE ...] [--root DIR] [--http IP:PORT] [--export NEW_DIR]
    [--refresh read-only|disposable] [--interval-ms N] [--ticks N] [--json]
```

```sh
cargo +1.100.0 build --locked --offline -p regen-cli --no-default-features --features watch
./target/debug/regen watch --input examples/document/data.json \
  --template examples/document/page.html --output target/document-watch
```

```sh
cargo +1.100.0 build --locked --offline -p regen-cli --no-default-features \
  --features watch --bin regen
./target/debug/regen watch --input examples/build-report/data.json \
  --template examples/build-report/page.html \
  --source components.html=examples/build-report/components.html \
  --source theme.html=examples/build-report/theme.html \
  --source reader.js=crates/regen-render/src/graph/reader.js \
  --output target/build-report-watch
```

`render` renderer plus `regen-dev::watch::Watch` and an inventory-only view; no authored BuildPlan, launch identity or source declaration file. Site configuration, dynamic source and route changes need `preview`.

- `--input`, `--template`, `--source NAME=FILE`: the only watched files, under the `render` logical-name rules. Several logical resources may share one captured physical file without copying its bytes. No recursive scan, shell hook or prerequisite discovery; generated files trigger no build.
- `--output DIR`: created or reused as installation directory; `index.html` and `regen-render.json` install under `current/`, replaceable by a later session; files outside `current/` stay untouched.
- `--export NEW_DIR` (default off): bounded output-only directory publisher for an independently configured static server: serve the export, not the source or installation root. Keeps complete generation/status relationships; stops on uncertain publication; no history archive. *Observed* layout: `g/<build_id>/descriptor.json`, `g/<build_id>/index.html`, `g/<build_id>/regen-render.json`, `__regen/status.json`.
- `--http IP:PORT` (default: no listener, local files only): needs `watch-http`. `--http 127.0.0.1:3000` starts the bounded loopback server and prints the installed generation URL. `view_bind`: not a numeric loopback IP (public addresses rejected). A refused bind selects no other port and leaves no started session. Source contract: port zero rejected; *observed:* `127.0.0.1:0` accepted, free port bound.
- `--refresh` (default `read-only`): `disposable` requires `--http` or `--export` and an authored `<script src="/__regen/client.js"></script>` in the template; no HTML rewritten after acceptance, no script injected.
- `--interval-ms N` (default 250): 25 to 60000. `--ticks N` (default unbounded): finite poll bound, 1 to 86400.
- `watch_output`: output parent does not exist, or `--export` directory already exists. Output and export parents: real directories, not symlinks. Sources, output and export stay separate, portable case aliases included.
- Failed render: last good installed bytes kept, failure reported natively as stale, watcher waits for a source change. An in-flight build made obsolete cannot become the published view.
- Installation or publication uncertainty, or a retained journal, stops the watcher: inspect `DIR/current` per [failure cases](installation.md#failure-cases).
- Identity: executable package observed once per invocation; each render uses the ordinary plan-bound deterministic request. Host launch and attempt identities are view metadata outside document and report bytes: unchanged inputs give identical bytes; an input reverted to the same source closure restores the same payload bytes under a new attempt identity.
- HTTP server: serves only admitted inventory resources and status; checks the exact Host/Origin/path boundary; GET and HEAD only. No filesystem fallback, browser build dispatch or dashboard authority.
- URLs: generation URL `/g/BUILD/index.html`. *Observed:* human line `Preview http://127.0.0.1:<port>/ (generation watch-<...>-<n>)`; JSON `url` carries `/g/<build_id>/index.html`, `preview_url` the root.
- Refresh client: keeps a stale last-good page on failed builds or unverifiable updates; producer restarts need manual navigation. Not for an editor, dashboard or stateful application.
- Stop: Enter cancels gracefully and shuts the listener down; installed files are retained (*observed*). Closed stdin does not stop a noninteractive watcher.

Events (*observed* members):

- `watch_started`: `output`, `export`, `http`, `refresh`, `launch_id`, `capture_limitations`
- `watch_status`: `url`, `preview_url`, `status`
- `watch_failure`: the structured failure document
- `watch_stopped`: `status`, `last_build`, `output`, `ticks`, `qualification: not_claimed`

`status` is `regen.disposable-view-status/1`: `launch_id`, `build_epoch`, `attempt_sequence`, `event_sequence`, `latest_attempt` (`installed`, `failed`, `cancelled`), `diagnostic` (`installed`, `build_failed`, `cancelled`), `last_installed` (`build_id`, `descriptor_sha256`, `inventory_sha256`, `entry`, `source_sha256`), `disposable`, `source_sha256`. Native status and last build are retained separately. Embedding: [regen-dev package page](../../crates/regen-dev/README.md).

## Graph

```text
regen graph --input FILE --output DIR [--root DIR] [--config FILE]
    [--select ID]... [--from ID --to ID --max-hops N] [--capacity bounded|large]
    [--request ID] [--json]
```

```sh
# Example producer, not an independently verified conversion. Directory must be NEW.
cargo +1.100.0 run --locked --offline -p regen-render --no-default-features \
  --features graph --example graph_consumer -- regen-graph-producer-example
cargo +1.100.0 build --locked --offline -p regen-cli --no-default-features \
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

Read-only browser surface through the existing graph provider. Not added: another graph engine, evaluator or conversion engine, JavaScript, network, assets, live layout service, external artifact fetching, automatic execution or check execution.

- `--select ID` (default: all occurrences, `selected: []`): repeatable; `graph` only. The generated `selected` vector keeps argument order and repeated IDs (unsorted, not deduplicated); both enter configuration and request identity even when the displayed projection is unchanged. Every occurrence counts toward the selection bound.
- `--from ID --to ID --max-hops N` (default: no path, `path: null`): all three together. `N` is a strict unsigned decimal: `0` is valid; signs, whitespace, leading zeros, fractions, exponents and values beyond the node bound reject. No path, endpoint or cap is guessed.
- `--config FILE` (default: generated `regen.graph-config/1` with `Bounds::selected` of the selected limits, the same in both capacities): exact configuration bytes, the full selected-bounds interface. Cannot mix with `--select` or a path flag.
- `--capacity bounded|large` (default `bounded`): the [named capacity](#documentation-commands) of the whole run, stated as `convenience.capacity`. The graph provider declares the selected limits, so its render and its format validators run under them.
- Size: every product holds at most `graph::product_maximum` = `min(output_bytes, report_bytes, memory_bytes / 64)`: 4 MiB under `bounded`, 16 MiB under `large`. The input graph is captured and admitted under the same bound, because `graph-data.json` is its exact copy. Every product is measured before any is produced: a drawing whose pages, overview, data copy or report exceed the product bound, whose products together exceed `memory_bytes / 8`, whose pages exceed the HTML validity admission, or whose page could build more nodes than `units` (an element per start tag, as the page spells out every element, and a text run before each tag and after the last) is refused (`limit_exceeded`, *graph drawing admission*) with each product's size, the selected bounds and the capacity that would admit it; installation is not attempted. Pages are checked by the validity parse (see [HTML admission](#render-and-site)). The graph tests draw the 576-occurrence packet lineage under `bounded` and check that its page exceeds 2,000,000 bytes.
- Bounds do not imply drawability: within `Bounds` (4,096 occurrences, 16,384 edges, 1 MiB of text), each prerequisite of an edge draws a path whose title repeats the edge and transformation identities. A graph of 4,000 occurrences and 80 edges with 3,900 prerequisites each (939,312 text bytes, 2,413,080 JSON bytes) measures an `index.html` of 144,662,875 bytes and a `regen-graph.json` of 110,771,360 and is refused under every capacity (*observed*). Draw a selection (`--select`).
- Admission: graph and configuration pass native duplicate-key-checking JSON admission before typed graph admission; the source graph is never reserialized through a generic JSON value.
- Occurrences: equal-content artifact occurrences stay distinct by occurrence ID; planned and observed lanes stay distinct.
- Rejected before host effects, prior output kept: invalid IDs, unknown occurrences, excessive selections, cycles, incompatible selection or configuration, unknown or incompatible flags, duplicate options other than `--select`.
- Installs `index.html` (full view, node links, exact occurrence/edge ledger), `filtered.html`, `graph.svg`, `graph-data.json` (exact raw source copy, not reconstructed JSON), `regen-graph.json` (binds source and configuration, full and filtered projections, optional path obligations, actual generated payload receipts).
- Filtering: keeps prerequisite boundary occurrences and hidden incoming counts; deletes no source members. A structural path's declared obligation closure is independent of display filtering and never establishes execution or admissibility.
- `--json` adds the unchanged graph report and the actual observed controls.

## Diagram

```text
regen diagram --input SOURCE.json --output DIR [--root DIR] [--config CONFIG.json]
    [--view ID] [--capacity bounded|large] [--request ID] [--json]
```

- `--view ID`: initial view. `--config CONFIG.json`: cannot mix with `--view`. Default: `regen.diagram-config/1`, theme `critx-ai-2026`, appearance `system`.
- `diagram_render`: the source does not match the schema, or the selected view does not exist.
- Installs exactly `index.html`, `diagram-data.json` (exact input bytes), `regen-diagram.json` (`regen.diagram-results/1`, `evidence_status: "presentation-not-evidence"`). *Observed:* `--json` adds a `diagram` member to the evaluation.
- `--capacity bounded|large` (default `bounded`): the [named capacity](#documentation-commands) of the run, stated as `convenience.capacity`; the diagram provider declares the selected limits.
- Model, layouts, admission limits, receipt members: [diagram contract](diagrams.md#budgets).

## Documentation commands

```text
regen inspect --root DIR --inventory FILE --layout byte-inventory|artifact-inventory|regen-guide
    --session ID [--entry FILE] [--http IP:PORT]
regen docs-dev --source-root DIR --output NEW_DIR --session ID [--http IP:PORT]
    [--inputs-root DIR] [--resource-root DIR] [--source-routing FILE] [--glossary PATH --glossary-page ID]
regen documentation [--capacity bounded|large] [--mode full|dev|quick] [--font-base-url https://HOST/PATH/]
    [--memo-cache DIR] [--glossary PATH --glossary-page ID] SOURCE_ROOT PREPARED_INPUT_ROOT NEW_ASSEMBLY_STAGE
    [RENDERER_RESOURCE_ROOT [SOURCE_ROUTING_JSON]]
```

`--glossary PATH --glossary-page ID` (together) names a `regen.glossary/1` file below the source root and the page it fills; `docs-dev` reads the same from the `glossary` member of `docs/guide-pages.json`, and refuses it named both ways. Annotation, references, the page, the record and the limits: [Glossaries and term help](glossary.md).

`--font-base-url` makes the guide load its Terminess subset from `<base><sha256>/` instead of shipping it below `guide/assets/fonts/<sha256>/`; the base is an absolute https directory URL.

`--capacity` and `--mode` are also accepted by `site`, `run` (site or guide), `preview` (site), `docs-dev` and `editor-session`. A document project takes neither option. `graph`, `diagram`, `render` and the format commands (`convert`, `normalize`, `roundtrip`, `measure`, `trace`) accept `--capacity` alone.

| Capacity | Id | Reports | Memory | Products | Default for |
| --- | --- | --- | --- | --- | --- |
| `bounded` | `regen.site-capacity.bounded/1` | 16 MiB | 256 MiB | 32 MiB | `site`, `run` or `preview` of a site, `graph`, `diagram`, `render` |
| `large` (hard maximum) | `regen.site-capacity.large/1` | 64 MiB | 1 GiB | 128 MiB | `run` of a guide, `documentation`, `docs-dev`, `editor-session` |

| Mode | Omits | Accepted by verification |
| --- | --- | --- |
| `full` (default) | Nothing | Yes |
| `dev` | The rendering trace in page reports; source maps stay | No |
| `quick` | All page reports | No |

- Recorded: `generation {capacity, limits, mode, omitted}` in `regen-site.json` and `adapter.json`.
- `--memo-cache DIR` (`documentation` only): explicit guide memo; stdout carries one outcome record: [incremental evaluation](operations.md#incremental-evaluation).
- A `dev` or `quick` build carries `regen-tailored-build.txt`, a trailing page comment and a fixed `<div data-regen-tailored-build="MODE">` strip as the last body element of every page.
- Refusing a tailored build: static catalogs, `check_links`.
- Report formats: `regen.site-report/2`, `regen.site-page-report/3`, profile `2.0.0`. A single language index identifies each element’s own-language counterpart.

```sh
python3 scripts/documentation.py --case-sensitive-output --output target/regen-documentation
```

*Observed:* `inspect` with a missing flag is `usage`. Service behaviour, layouts, producer prerequisites, ceilings: [documentation producer](documentation.md).

## Expert commands

Structured JSON output, explicit controls, caller-declared destinations; the installation receipt is retained.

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
regen verify-inventory --root DIR --inventory FILE --source ID=FILE ... [--json]
regen recover --root DIR --output DIR
    [--action observe|finish-new|restore-old|cleanup] [--json]
regen identity --root DIR --package FILE --descriptor FILE --runtime-closure FILE
regen executable-build [build arguments] --registration FILE
    --adapter-descriptor FILE --adapter ID
regen catalog --root DIR --catalog FILE [--json]
regen compiled-descriptor --root DIR --package FILE [--json]
regen site-descriptor --root DIR --package FILE [--asset-media JSON_FILE] [--json]
regen site-build [build arguments]
regen source-index --format FORMAT < source [--json]
regen editor-session --root DIR --report-root DIR --report FILE --source ID=FILE ... [--json]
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

- `transform`: `KIND` is `select`, `project`, `rename`, `collect`, `order`, `index` or `resolve`. `extract-text --selection`: selection file instead of a pointer.
- `build`: `--source ARTIFACT_ID=RELATIVE_PATH` bindings under the root. The descriptor file must be the exact `descriptor_json` bytes of the compiled JSON descriptor for that package. `--source` may omit declared exact embedded schema/profile resources, not data, configuration or declarations. [Build plans](operations.md#build-plans-and-dag-rules).
- `identity`: hashes the supplied identity inputs to help prepare a plan; qualifies nothing.
- `--schema`, `--profiles`: only `HostRoot::open_build_inputs` permits the embedded build-input convenience; held `open_artifacts` and `verify-inventory` require every actual physical source binding, even when output metadata matches embedded schema/profile bytes.
- `--payload-spool NEW_RELATIVE_DIRECTORY` (`build`, `site-build`, `executable-build`, `executable-assure`): [payload custody](installation.md#payload-custody).
- `--memo-cache RELATIVE_DIRECTORY` (`build`, `site-build`, `executable-build`): explicit memo cache below the root, disjoint from `--output`; [incremental evaluation](operations.md#incremental-evaluation).
- `recover`: without `--action` behaves as `observe` (*observed*); [recover actions](installation.md#recover-actions).
- `site-build`: same ordinary plan, source custody, registry, staged install and recovery commands.
- `catalog`: inert listing; no discovery, install, shell or retry.
- `executable-*`: optional `executable` feature, explicit local registration: [adapters](adapters.md#cli-commands), [`executable-assure`](assurance.md#supplied-provider-cli).
- `source-index`: reads bounded raw stdin without root authorization, adapters or files. *Observed* output: `regen.source-index/1` with `source_format`, `sha256`, `bytes`, `nodes[]` (`address`, `kind`, `start`, `end`, `occurrence`).
- `editor-session`: independently selected source `--root` and installed `--report-root`; `--report` is relative to `--report-root`. Keep its private catalog outside served output.

## Inventory verification

Accepted `OutputInventory` (`regen.outputs/1`): every accepted output's ID, role, media type, profile, exact length, SHA-256 and kind, plus `disclosure_state: "unknown"`, `disclosures: []`, `source_carrying_codec: false`, `inverse_mode: primary_output_only` (*observed*). These values show neither that source or residual payload is absent nor that an inverse is unavailable: a generic compiled provider may emit source-carrying bytes whose disclosure semantics this host has not established. Installation results and destinations are separate records.

Retain the result's nested `inventory` object as a root-authorized JSON file (`INVENTORY.json`: caller-retained, not a shipped fixture or hidden generated registry), then supply every actual output binding:

```sh
./target/debug/regen verify-inventory --root . --inventory INVENTORY.json \
  --source result=regen-example-json/result.json --json
```

- Rejects missing, truncated, altered, duplicate or unexpected output bindings (*observed*). `dependency_incomplete`: a listed output has no binding. `source_type`: a binding is not an exact-length regular file matching the inventory. `undeclared_source`: a binding names an artifact the inventory does not list.
- Method: reads and hashes the actual bytes; a manifest's asserted digest alone is not trusted. Establishes exact lengths and digests, not who produced the files.
- Success (*observed*): `disposition: completed`, `verification{request_id, artifacts[], total_bytes}`, `assurance: not_claimed`.

## Authored regression coverage

**Check it.** `cargo test -p regen-cli --features graph --tests` exercises the cases below.

- `render`, `site` ([`site.rs`](../../crates/regen-cli/tests/site.rs)): direct context, lookup spans, HTML and link semantics, exact values, template closure and prerequisites, multilingual routes, opaque assets and media conflicts, inventory receipts, payload determinism, path-independent requests, overrides, retained journals, overlaps, invalid data, ungranted safe/environment use, deployed, root-context, static-inventory and lineage semantics, human output, absent feature.
- `graph` ([`graph.rs`](../../crates/regen-cli/tests/graph.rs)): raw copies, receipts, equal-content occurrences, hidden prerequisites, failed/unknown findings, repeat installs, retained journals, rejections preserving prior output.
- `rules`, `model`, `measure` ([`measure.rs`](../../crates/regen-cli/tests/measure.rs)), compact records ([`compact_records.rs`](../../crates/regen-cli/tests/compact_records.rs)), `capabilities` ([`capabilities.rs`](../../crates/regen-cli/tests/capabilities.rs)), `--detail` and `--select` ([`views.rs`](../../crates/regen-cli/tests/views.rs)), `trace --steps` ([`trace_chain.rs`](../../crates/regen-cli/tests/trace_chain.rs)) and `mcp` ([`mcp.rs`](../../crates/regen-cli/tests/mcp.rs), [`mcp_parity.rs`](../../crates/regen-cli/tests/mcp_parity.rs)): [transformation metrics](metrics.md#authored-regression-coverage), [MCP server](mcp.md#authored-regression-coverage). The commands the skills and [Commands, MCP tools and skills](interfaces.md) name: [`skills.rs`](../../crates/regen-cli/tests/skills.rs).

## Container mounts and users

The image runs as user 65532 and works in `/work`. Mount your project there with `:Z` for a private SELinux label. Use your host user and group IDs with rootful Docker, or `--userns=keep-id` with Podman. With rootless Docker, use `--user 0:0`: container root maps to your host user. The mapped user needs write access to the output directory. Use a local install for preview; the image serves no preview.
