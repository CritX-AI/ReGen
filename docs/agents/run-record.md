<!-- SPDX-License-Identifier: Apache-2.0 -->
# Run record contract (2.1)

Choose `summary` to compare counts and digests, or `complete` to inspect individual decisions later. The default, `none`, keeps the requested artifact alone. See [Evidence and authority](evidence.md) for the scope of a transformation claim.

ReGen 2.1 introduces these options and commands; earlier versions refuse them.

## Names and levels

| 2.1 interface | On success |
| --- | --- |
| `--evidence none` | The requested product only. No companion, audit collector or serialized audit rows. No record means loss is unknown. |
| `--evidence summary` | `regen-summary.json`: producer, operation, input and output totals and fingerprints, and counts by outcome. |
| `--evidence complete` | `regen-evidence.zip`: a standard ZIP containing the tracked populations, outcomes, policies, origins (including unknown origins) and actual check observations. |

ReGen takes the first setting it finds: explicit command option or MCP `evidence`, environment `REGEN_EVIDENCE`, selected project `evidence`, then `none`. It neither reads nor decodes lower-priority settings. A set value must name one of the three levels; even an empty value is invalid. The MCP server reads `REGEN_EVIDENCE` once at startup. Required products, native receipts and checks belong to the operation at every level.

### Inspect a complete record

Each command opens the record before returning any members. See [What opening a record establishes](#what-opening-a-record-establishes) for the checks you can rely on.

| Command | On success |
| --- | --- |
| `regen evidence list FILE [--json]` | Print the file's length and SHA-256, the operation and producer stated in the manifest, and the manifest rows. |
| `regen evidence read FILE PATH [--expand]` | Write the exact logical bytes at `PATH` (a row's path or `manifest.json`), or the [expanded rows](#limits-and-expansion). |
| `regen evidence unpack FILE --output DIR` | Publish the staged extraction. Print the destination, members and bytes written, and the record file's length and SHA-256. |

Choose a parent directory you control. `unpack` follows the parent path as named, but never follows a link in the destination name or below it or replaces an existing entry. Without link-safe extraction (Windows in 2.1), it refuses. Read the members individually, or use an archive tool that extracts the ZIP without checking members against the manifest.

## Summary

[Summary schema](../../crates/regen-core/contracts/run-summary.schema.json) (`urn:regen:run-summary:2`): format conversions emit `regen.run-summary/2` with `lexical_grouping: {"active": bool, "threshold_bytes": 131072}` disclosing when inputs over 131,072 bytes group lexical trivia instead of enumerating each unit; other summaries use `regen.run-summary/1`. Writers emit RFC 8785 UTF-8; readers accept JSON whitespace and other field orders without a BOM or duplicate fields, up to 4,096 bytes.

`regen_core::evidence::Summary::operation` reads the whole summary and returns its operation. `regen trace` uses the same reader before replacing a summary beside its output.

### Recompute the fingerprints

Use exactly the `inputs` and `outputs` that a complete record of the same run lists. For each list:

1. Sort unique bindings by `(role,key)` in unsigned UTF-8 byte order.
2. Hash the compact UTF-8 JSON array of `[role,key,bytes,sha256]` tuples in that order. Use RFC 8785 string escaping and decimal integers, with no whitespace, BOM or newline. The empty set hashes `[]`.
3. Record `count`, total `bytes` and `set_sha256`. For exactly one file, also require `sha256` of that file's bytes; omit it otherwise. Omit filenames and binding lists.

### Interpret the counts

`basis: producer` identifies the producer's counts, not an independent check. `counts` names six universes: `source_bytes`, `lexical_trivia`, `syntax`, `typed_values`, `domain_obligations`, `program_branches`.

For each measured universe, `denominator` counts input elements, not bytes or encoding groups. It equals `mapped + consumed + passthrough + excluded + failed + unknown`: produced output, used up, unchanged, left out, failed and outcome unknown, respectively.

Use `not_measured` for an unchecked universe. Without a loss model all six are `not_measured`; measured zero requires an enumerated empty population. The markers `evidence: summary`, `per_element: not_recorded` and `checks: not_recorded` are mandatory. Counts neither identify an element nor authorize its loss.

## ZIP profile

A writer produces exactly this profile, and a reader refuses an archive that departs from it.

Single-disk ZIP32, method 8 only (raw DEFLATE, not a zlib wrapper). The first local record is `manifest.json` at offset zero. The remaining locals are contiguous in manifest order, then the central directory in exactly the same order, then one end-of-central-directory record ending at EOF. Both end-record disk numbers are zero; both counts equal the number of raw entries, before any name de-duplication: at most 65,534 including the manifest. The directory length and offset describe exactly those central records. No ZIP64, encryption, data descriptors, padding, prefix or trailer.

In both headers the version needed to extract is 20 (`0x0014`), flags are zero, DOS date is 33 (1980-01-01) and time is zero. The name length is the ASCII byte count; extra length is zero. In the central header the version made by is `0x0314` (Unix, version 20), starting disk and internal attributes are zero, and external attributes are `0100644` shifted left 16 bits, with no other bits set. Entry and archive comment lengths are zero.

The reference writer uses seekable output, `zip` 9.9.0 with defaults off and only `deflate-flate2-zlib-rs`, `flate2` 1.1.10 and `zlib-rs` 0.6.8. Level 9, feed 64 KiB chunks, no intermediate flush. It must reproduce the pinned bytes. Other conforming encoders need not produce identical compressed streams. Inspect both headers: names, methods, flags, CRC-32, lengths, order and offsets must agree. Verify CRC-32 and both lengths against the actual stream. Refuse overlaps, gaps, prepended or trailing bytes, malformed or truncated streams, surplus compressed data and limits exceeded. Do not silently skip a non-profile entry.

Require unique relative regular-file names satisfying `regen_core::portable_path`: 1 to 4,096 ASCII bytes from letters, digits and `._@+/-`, with no empty, `.` or `..` component. Refuse case-folded component aliases, Windows device names (including with an extension), trailing dots, file/directory conflicts and extraction through links. Never treat a changed spelling as the requested path.

## Control documents and stages

The reader refuses unresolved control references and any violation it can determine. Only the checks under [What opening a record establishes](#what-opening-a-record-establishes) carry a guarantee. Rules about what a run binds or retains apply to the writer.

The [manifest](../../crates/regen-core/contracts/run-evidence.schema.json) and [run](../../crates/regen-core/contracts/run.schema.json) are canonical UTF-8 JSON (RFC 8785, no BOM or trailing newline). All control objects are closed; reject unknown or duplicate fields, wrong tags or ordering. Do not canonicalize a noncanonical input to admit it. Other members keep their exact logical bytes. When an external identity is needed, bind the entire archive separately.

* `manifest.json`: `format: regen.run-evidence/1`, `evidence: complete`, `operation`, `producer`, `inputs`, `outputs`, `members`. Each input or output has `role,key,bytes,sha256`, strictly ordered within its own list by `(role,key)`. Each payload has `stage,role,path,bytes,sha256`, strictly ordered by `(stage,path)`. Compare tuple components as unsigned UTF-8 bytes, not locale or numeric order. SHA-256 is lowercase hex. Lengths and digests cover uncompressed bytes, including `run.json`, never the manifest itself. Refuse missing, extra or duplicate members or a length/digest mismatch. No listed row uses the role `manifest`, which belongs to the unlisted `manifest.json`.
* Stage grammar: `[case/N/][layer/N/](main|preformat|forward|inverse)`. Each `N` is `0` or a positive decimal integer without leading zeros. Assign indices from zero in declared case or chain order, not file order. Omit inapplicable prefixes and phases. Only bare `main` uses unprefixed paths; all other paths start with the entire stage followed by `/`. A root member cannot claim a stage-qualified name belonging to another stage. Keep rows, targets and edges in emission order, not path order.

### Run selection and bindings

* Exactly one member has role `run`: `main`, `run.json`, `format: regen.run/1`. Its `operation` matches the manifest. `selection` holds effective `evidence`, winning `origin` (`explicit`, `environment` or `project`), `capacity` (`bounded` or `large`), resolved `parameters` and selected `[stage,id]` checks. A default of `none` cannot produce this member.
* `selection.capacity` sets the archive limits. The optional `selection.site_capacity` names the build capacity: `regen.site-capacity.bounded/1`, `regen.site-capacity.bounded/2`, `regen.site-capacity.large/1` or `regen.site-capacity.large/2`. Its short name must match `selection.capacity`. When present, the full identifier must match `generation.capacity` in the site report. Older records may omit this field. Update readers that reject unknown fields before writing 2.1 site records.
* `parameters` uses the named slots and option lists below. A reader refuses duplicate or unknown option names and noncanonical value text. What a value means, such as whether a subcommand exists or whether a file option has a binding, is the writer's statement, and a writer records a selection consistent with the native invocation; the exception is `command` and `kind` of `regen.site` and `regen.serve`, which a reader requires to be one of the values listed under the required payload roles.
* `bindings` has one entry per unique `(role,key)`, strictly ordered as in the manifest. Bind every actual input, output, resource and its closure, invocation, profile/descriptor, implementation, configuration, policy and checker. Manifest inputs and outputs must match their run bindings exactly. Prefix stage-local keys outside bare `main` with the full stage and `/`. Only digest-only identities may have `bytes: null`. Do not replace expanded legacy bindings with digests of compact members.

### Resolve a check to its observation

`checks` has exactly one `{stage,id,checker,outcome,observation}` for each selection, in the same strict `(stage,id)` byte order. `checker` is a `[role,key]` present in `bindings`. `outcome` is `passed`, `failed`, `refused` or `not_run`.

Retain each actual native observation separately under `native-observation`. `observation` names a same-stage member by `path` and a resolving RFC 6901 JSON `pointer` into it (empty means the whole document). Only an unexecuted check allows null. A recorded refusal still names its native refusal. A missing result is not `not_run`.

The reader refuses repeated object names in a pointer's target document, even for equal values. In every document it reads as JSON, including the control documents, the reference reader refuses keys reserved by its JSON library (`$serde_json::private::Number`, `$serde_json::private::RawValue`, even when escaped). This keeps pointers relative to the literal document.

The value at `pointer` must be the outcome string itself or an object whose `outcome` member is that string. A `format-validator` check using the native format receipt instead points at `/nodes/N/format_validity`. The node must list the check's `id` among its `format_validators`, the value must be `actual_inputs_and_outputs_checked_by_registered_parser` and the outcome `passed`. Reject mismatched selections, bindings, check references or outcomes. The writer applies the same checks before writing the archive.

## What opening a record establishes

Opening a record establishes three things and no more:

1. The archive conforms to the ZIP profile above within the [limits](#limits-and-expansion) that also bound reading and listing.
2. Every member except `manifest.json`, which has no row of its own, has the length and SHA-256 of its manifest row, and no member is missing or extra.
3. The two control documents, `manifest.json` and `run.json`, keep these rules:
   - canonical closed JSON in the stated order;
   - the stage grammar;
   - exactly one run member;
   - the operation, one of the table's and the same in both;
   - the closed list of option names the operation's parameters may use and each value's canonical spelling, with `command` and `kind` of `regen.site` and `regen.serve` one of their listed values; what a value otherwise means is the writer's statement;
   - the manifest's inputs and outputs equal to their run bindings;
   - for each check, its selection, its checker among the bindings, and its observation pointer resolving, in a document read strictly, to the stated outcome.

The reader applies every other rule it can decide and refuses detected violations. It gives no guarantee about required roles and fixed paths, report-role admission, round-trip stages, agreement between a member and a run binding, or agreement between payload documents. Examine the content separately against your policy.

To detect changes, keep the archive's SHA-256 where the record's holder cannot alter it. `regen evidence list` and `regen evidence unpack` print the file's length and SHA-256. Identifying the writer requires authenticated provenance, which this format does not carry.

### Extraction limits and cleanup

Before creating a staging directory, `unpack` checks the listing against the admitted logical byte total, 65,534 entries, 262,144 directories below staging, 32 path components including the filename, and 255 bytes per component.

It creates one staging directory beside the destination, writes only inside it and renames it to the destination. On failure it removes the staging directory or reports that it could not. The filesystem determines allocation for files and directories, name encoding, case folding beyond the alias rule above, quotas and free space.

## Writer vocabulary

`producer.version` is the running ReGen version. Measurement and trace summaries state the version alone so they need not read the executable. Complete records and other summaries also state `producer.sha256`, the SHA-256 of the entire running ReGen executable file, first byte to last, the `package_sha256` of `regen capabilities`. Do not hash the version string, package archive, descriptor, launcher or external adapter instead.

### Operations and parameters

Use the [capability operation ID](interfaces.md#operations), not the command line or tool name. In the table, prepend `regen.` to each ID. A grouped ID retains the actual subcommand in the string option `command`. `mcp` is a transport; record the called tool's operation, not a server session. Help and version printouts are not runs. Reading evidence does not create another record of the run being read.

The five named slots are strings. Include a slot when the operation resolves it; conversion and normalization require all five:

* `conversion`: resolved native conversion identifier, not the `--from`/`--to` shorthand.
* `source_format`: input profile ID after resolving `from` (or the normalization format).
* `target_format`: output profile ID after resolving `to` (or the normalization format).
* `destination`: portable logical primary output name, including its default; not the host output directory.
* `request_id`: actual native request ID, explicit or generated. The format CLI default is `format-` followed by SHA-256 of UTF-8 `regen.format-cli-request/1`, LF and the lowercase SHA-256 of the prepared plan bytes, with no final LF.

For every other parameter that changes the product or its checks, record its effective value, including defaults. Omit optional arguments with no effective value and parameters inapplicable to the selected variant. For a structure with defaults (for example `limits`), record the resolved structure, not the sparse override.

Use the operation's MCP argument name (`^[a-z][a-z0-9_]{0,63}$`); for CLI-only parameters use the table spelling. `options` is an array of `[name,value]` pairs, once per name in UTF-8 byte order. Do not repeat a named slot; omit an empty array. `value` is RFC 8785 JSON text, including the quotes around a JSON string. Refuse noncanonical text.

For a file argument, use the canonical text of its binding's `[role,key]`, never a host path. Apply the same substitution inside ordered lists and structures; retain declared names, case IDs and URIs. CLI case and step files resolve to the MCP `cases` and `steps` arrays; also bind the supplied file.

Omit presentation (`json`, response `detail` and response `select`), transport and installation locations (`root`, `output`, cache/spool directories, listener, protocol IDs, `max_result_bytes`), and the capacity and retention choice already in `selection`. A graph's selected occurrences, unlike a response view, change the product. For an operation without a tool, `source` is the primary `--input`; `sources` holds additional named inputs in the native operation's order.

### Option names by operation

| ID suffix | Command / MCP tool | Additional effective parameter names |
| --- | --- | --- |
| `capabilities` | capabilities / `regen_capabilities` | None |
| `convert`, `normalize` | convert, normalize / `regen_convert` (equal resolved profiles select normalize for the tool) | `source`, `mapping`, `loss`, `needs_config` |
| `rules` | rules / `regen_rules` | `candidate`, `source_model`, `target_model` |
| `model` | model / `regen_model` | `format`, `candidate`, `elements`, `source` |
| `measure`, `measure-time`, `explore` | measure / `regen_measure`; measure with `--time` or `--explore` (CLI only) | `source`, `candidate`, `source_elements`, `candidate_elements`, `reference`, `reference_origin`, `inverse`, `inverse_results`, `inverse_candidate`, `trace`, `max_elements`, `rule_trace`, `rules`, `source_model`, `target_model`, `needs_config`, `mapping`, `loss`, `time`, `explore` |
| `measure-set` | measure with `--cases` / `regen_measure_set` | `cases`, `title`, `expect_population`, `inverse`, `reference_origin`, `rules`, `source_model`, `target_model`, `needs_config`, `mapping`, `loss`, `time`, `explore` |
| `trace` | trace, including requirement chains / `regen_trace` | `source`, `candidate`, `source_elements`, `candidate_elements`, `inverse_candidate`, `steps`, `inverse`, `inverse_results`, `rules`, `rule_trace`, `source_model`, `target_model`, `max_elements`, `needs_config`, `mapping`, `loss` |
| `roundtrip` | roundtrip | `source`, `relation`, `preformat`, `needs_config`, `mapping`, `loss` (`via` resolves the target format) |
| `requirement-set` | requirement-set / `regen_requirement_set` | `format`, `source`, `mapping`, `needs_config`, `property`, `emit` |
| `map` | map / `regen_map` | `source`, `sources`, `format`, `mapping`, `limits` |
| `source-index` | source-index / `regen_source_index` | `source`, `format` |
| `select` | select, extract-text | `command`, `source`, `pointer`, `selection`, `declaration`, `schema`, `profiles` |
| `operate` | project, rename, collect, order, index, resolve | `command`, `source`, `config`, `sources`, `declaration` |
| `render` | render | `source`, `template`, `sources` |
| `site` | init, run, site | `command`, `kind`, `project`, `config`, `sources` |
| `serve` | preview, watch, inspect, docs-dev | `command`, `kind`, `project`, `source`, `sources`, `template`, `refresh`, `export`, `ticks`, `interval_ms`, `inventory`, `layout`, `session`, `entry`, `source_routing`, `source_root`, `inputs_root`, `resource_root` |
| `documentation` | documentation | `source_root`, `inputs_root`, `resource_root`, `source_routing` |
| `documentation-assembly` | documentation assembler | `profile`, `api_scope`, `case_sensitive_output`, `diagram_model_bundle`, `sources` |
| `diagram` | diagram | `source`, `config`, `view` |
| `graph` | graph | `source`, `config`, `select`, `from`, `to`, `max_hops` (graph IDs, not format slots) |
| `verify-inventory` | verify-inventory | `inventory`, `sources` |
| `recover` | recover | `action` (bind the selected recovery state) |
| `identity` | identity, compiled-descriptor, site-descriptor, catalog | `command`, `package`, `descriptor`, `runtime_closure`, `asset_media`, `catalog` |
| `build` | build, transform, site-build | `command`, `plan`, `source`, `sources`, `package`, `descriptor`, `runtime_closure`, `config`, `kind`, `declaration`, `schema`, `profiles` |
| `executable` | executable-build, executable-identity, executable-assure | `command`, `plan`, `sources`, `package`, `descriptor`, `runtime_closure`, `registration`, `adapter_descriptor`, `adapter` |
| `editor-session` | editor-session | `report`, `sources` |
| `evidence-list`, `evidence-read`, `evidence-unpack` | the three read operations above, respectively | `source`; read also takes `path` (logical member name) and `expand` |

For combined measurement selections use `measure-set` first, then `measure-time`, then `explore`, then `measure`; keep every active modifier. For project and live commands bind the selected project/configuration and its resolved inputs. `export` is whether an export was selected, not its destination. Directory inputs stand for the ordered `[role,key]` list of their captured files in relative-name byte order. Do not walk a directory to invent a population.

### Binding roles and keys

Keys are exact UTF-8 and are never normalized. A stage-local key outside bare `main` is `stage + "/" + key` before sorting, hashing or referencing it. Keep a shared run-level binding once. Identical `(role,key)` entries coalesce only if length and digest agree; refuse conflicting identities. A known zero length is `0`, not `null`.

| What the run binds | `role` | Key before the stage prefix; bytes identified |
| --- | --- | --- |
| Native artifact or resource, including plan inputs, inventory entries, closure, policy and checker objects | Its native `role`, verbatim | Native `id`; exact artifact bytes and length. For example `source/input`, `primary/result`, `configuration/parse-0`, `format-validator/validator-0` denote role/key pairs, not filenames. Other format roles include `schema`, `output-declaration`, `conversion-policy`, `evaluation-policy`, `loss-policy`, `output-inventory`, `source-unit-table`, `output-unit-table`, `dispositions`, `provenance`. Do not rename a policy or checker to a generic role. |
| Versioned profile, schema, policy or other identity `{id,version,sha256}` | `identity` | `id + "@" + version`; native digest, length of the bound artifact with this digest if known, otherwise null. |
| Adapter implementation and descriptor | `implementation`, `descriptor` | `adapter_id + "@" + version`; `package_sha256` and `descriptor_sha256`, respectively. |
| Adapter runtime closure | `runtime-closure` | Same adapter key; native runtime closure length and SHA-256. |
| Node invocation and resource closure | `invocation`, `resource-set` | Native node ID; invocation SHA-256 (also carried by compact provenance) and the plan node's `resources.closure_sha256`, respectively. |
| External argument without a native artifact identity | `source` for data, `configuration` for control files, `policy` for a policy, `checker` for a checker | Argument name from the table; for a named collection append `/` and its declared ID (its relative logical name for a directory); for an unnamed list append `/` and its zero-based decimal index. Use `source/input` for the single primary source. |
| Delivered product without a native artifact identity | `primary` | Logical product name in its output inventory; for a single unnamed stream or inline product use `result`. Hash the logical product bytes before response wrapping. |

For the last two rows, `loss` and `rules` are policies, `mapping`, `config`, `needs_config`, `plan`, `project`, `declaration`, `schema`, `profiles`, `template`, `selection`, `source_routing`, `source_model` and `target_model` are control files; other supplied data are sources unless explicitly declared as a policy or checker. Digest-only native commitments have null length unless their body length is supplied. Do not substitute the length of a JSON object *describing* that body.

### Distinguish delivered products from retained members

Manifest `inputs` cover the external inputs consumed by the run: bound plan inputs plus supplied argument files and resources not already represented. `outputs` cover products delivered outside the record, including declared receipts. Neither list includes the retention companion. Without a plan or inventory, use the argument and product rules above.

A 2.1 `convert` or `normalize` lists one output, the result. Its summary therefore includes the result's `sha256`. The five format records are stage members inside the ZIP, not installed products. Every conversion inventory entry still has a run binding with the same role, key, length and digest. The writer refuses a primary entry missing from the outputs, an output missing from the inventory, or any other inventory entry missing from its stage or differing in length or digest.

The run binds both manifest lists plus the actual node, closure, configuration, policy and checker bindings. Member roles describe payloads inside the ZIP and cannot replace these bindings.

## Required payload roles

The writer determines the population from the bound plan and native observations, never from the payloads present. It refuses inconsistent records, including mismatches with pages, cases, inputs or outputs declared by another member and mistakes in which binding names a member.

The reader checks the writer's work and refuses violations it finds. It checks required roles and paths, allowed report roles and agreement with run bindings from the manifest and run document where possible. One format role in a stage requires all five. Only the single occurrence of the run member across all stages is guaranteed here; see [What opening a record establishes](#what-opening-a-record-establishes).

| Operation | Required roles and bindings |
| --- | --- |
| Convert, normalize | One each of `output-inventory`, `source-unit-table`, `output-unit-table`, `dispositions`, `provenance` for each successful format stage. |
| Measure, measurement set | `metrics` for a measurement; `metrics-set` for a set and `member-metrics` per attempted case, including failures. Each completed conversion adds the five format roles and `converted-output`. For supplied pairs bind both actual sides and their selected element lists instead. |
| Trace, roundtrip, requirements chains | `trace` with ordered layer bindings for a trace; `roundtrip` with forward, inverse and any selected preformat for a roundtrip. Include the five format roles per completed conversion. Bind delivered stage outputs and retain intermediate bytes not otherwise delivered. Bind every selected mapping, loss policy and checker. |
| Document, diagram, graph | One `render-report`, `diagram-report` or `graph-report`, respectively. |
| Site, guide, documentation assembly and live variants | `site-report`, one `page-report` per declared page and `offline-packet` if offline. Complete `site` and `run` builds of a site add `site-processing`. Guides add `adapter` and each `native-input`. Assembly adds `assembly` and all selected source, link and API bindings. Maps belong to the bound generation. |
| Declared plans, checks, queries, direct operations | Every declared output or receipt and its referenced roles for the actual plan or query. Do not invent an element population. Retain the declaring plan, check or query document as a member bound by the digest in its run binding, so that a reader can enumerate the declared outputs from it. |

### Match stages to the declared population

The site report lists each page report under `page_reports` by `report.destination` (its path within the stage) and `report.artifact` (`bytes`, `sha256`). Retain exactly one `offline-packet` with `mode: offline` and none in any other mode.

A measurement set lists its cases under `members`; `population.cases` equals their number. Measured case `N` (its position in `members`) names its record's digest in `record_sha256` and keeps the record at `case/N/main/regen-metrics.json`. Only a case whose input could not be read may omit the digest. It has disposition `dependency_incomplete` and no stage.

A completed measurement that ran its conversion requires `forward`, or `case/N/forward` in a set. The reader refuses both a missing stage and a stage missing its members. A supplied pair has no forward stage. A round trip has only `forward`, `inverse` and any selected `preformat`, each with `format-inventory.json` and none with a converted output member.

### Match reports to bindings and paths

Before reading a report, the reader refuses a role outside the operations, variants and stages above. For example, a measurement set belongs only to `measure-set` in bare `main`.

Except for the run document and native observations, each retained member must match the length and digest of a binding of its role in its stage. A measurement stage's converted output must match that stage's single `primary` binding row (two keys with equal length and digest are two rows). The reader refuses mismatches and unbound roles. The writer must retain exactly the member a binding names by receipt destination or output key. Agreement with the manifest row alone is insufficient.

For `regen.site` and `regen.serve`, a reader requires the effective `command` option, and for project `run` and `preview` also `kind` from the selected project, each one of the values listed here. The variant selects the required roles: a render report for `document`, the site roles for `site` and the guide roles for `guide` (run only); direct `site`, `watch` and `docs-dev` select site, document and guide roles respectively. `init` (starter `kind` is `report` or `site`) and `inspect` bind the actual products or inventory but do not generate a document, site or guide report. A reader refuses generation roles from a different variant, and never selects a variant by inspecting which reports are present.

Use the native logical destination within the stage, never the outer installation directory. The five format roles use `format-inventory.json`, `format-source-units.json`, `format-output-units.json`, `format-dispositions.json` and `format-provenance.json`, respectively. Keep the primary destination for `converted-output`. Use `regen-metrics.json` for both single and per-case metrics (the case stage distinguishes them), `regen-metrics-set.json` for the set, `regen-trace.json` for a trace and `regen-roundtrip.json` for a comparison. The set, trace and comparison are in bare `main`; their stages hold the local results. Keep declared native names for presentation reports, page reports, guide inputs, receipts and assembly products. A stage with one native observation uses `native-observation.json`; with several, use `native-observations/N.json` in declared node order, numbering from zero. A reader refuses another path for a role whose path is fixed here, and a writer never resolves a collision by renaming a payload.

### Site processing

For `regen site` and `regen run` on a site project, a complete record binds and retains `site-processing.json` with role `site-processing` in bare `main`, even when `products` is empty. The site's mount does not prefix this member. It is not a manifest output. The reader also accepts earlier complete records without this member.

`regen.site-processing/1` names the running package's `package_sha256`. Each product names the installed `path`, the `processor` (`html`, `css` or `js`), and the `{bytes, sha256}` bindings for `input` and `delivered`. A product's `edits` are ordered, non-overlapping half-open byte ranges `[start,end)` in the input, with UTF-8 `replacement` strings. Replay them against the matching input bytes and check the delivered length and digest. A derived asset also records its reuse `key`, ordered input SHA-256s (`inputs`) and normalized `recipe`. Get the exact shape contract from `regen site-descriptor --root DIR --package FILE --json` as `processing_schema_utf8`.

For responsive images, the optional `derived_images` array has one entry per original. Each entry holds the reuse `key`, `inputs` (a one-element array with the original's SHA-256), `normalized_recipe` (the variant specification), `helper_identity` (the registered descriptor's SHA-256), and `record` (the helper's row for that original). The helper reports dimensions; the host checks each variant's length and SHA-256 against the streamed bytes. Originals receive input bindings; emitted variants receive output bindings.

Page report element and template observation offsets into a product refer to the delivered HTML. Source spans still refer to the bound source files. A summary keeps only the delivered bindings under the unchanged `regen.run-summary/1` contract; `none` keeps no processing member.

### Measurement, trace and round trip

`measure` and `roundtrip` replace their whole output directory on success, including unrelated files. A refusal of arguments, transformation, view or ownership happens before the first rename and changes nothing. Failure between the installer's renames leaves a journal; the next run reports `recovery_required`. Run `regen recover --root ROOT --output DIR --action observe --json` and follow the [recovery actions](installation.md#recover-actions). `trace` replaces only its own companion; after a successful rename it reports an old companion it could not remove.

For `--inverse`, `selection.parameters.options` in `run.json` includes `inverse_results`, a pair in execution order: inverse, then forward on the reconstruction. A set puts that pair on each attempted entry of its `cases` option. Each value is `"completed"`, `{"refused":"CODE"}` or `"not_attempted"`. Only a completed conversion has a stage. For example, the option row `["inverse_results","[\"completed\",\"completed\"]"]` requires both `inverse` and `layer/1/forward`. A single run-mode trace requires `forward`; a chain requires `layer/N/forward` for each step without a supplied candidate. A run-mode measurement's selected destination, forward receipt destination and retained output path within `forward` must agree.

A reader refuses a complete record with `inverse: true` if an attempted measurement or an attempted case of a set has no `inverse_results`. An attempted set row must match its case selection and its retained metrics by ID, and match the metrics' disposition. `dependency_incomplete` is reserved for an unread case.

The product is the same at every level. It is a manifest output, and in a complete record it is also retained in bare `main` under its role and fixed path, bound under that role and the product's name: `metrics` (`regen-metrics.json`), `metrics-set` (`regen-metrics-set.json`), `trace` (`regen-trace.json`), `roundtrip` (`regen-roundtrip.json`). A product delivered on standard output (`regen trace`) or inline (the tools) counts as delivered under the same name. Each conversion the run completed fills its own stage, with its five format records, its receipt at `native-observation.json` and, for a measurement or a trace, its `converted-output` under the conversion's destination, which no level installs:

| Operation | Outputs (delivered) | Stages |
| --- | --- | --- |
| `measure`, `measure-time`, `explore` | `metrics/regen-metrics.json`; with `--trace` `primary/regen-trace.json`; with `--explore` `primary/explore.html` | `forward` (the measured conversion; `--time` keeps the first of its repeats); with `--inverse` also `inverse` (the declared inverse on the output) and `layer/1/forward` (the conversion of the reconstruction) |
| `measure-set` | `metrics-set/regen-metrics-set.json`, `member-metrics/members/ID.metrics.json` per measured case, `primary/explore.html` | `case/N/main` (the case's metrics, `member-metrics`, bound under `case/N/main/regen-metrics.json`), `case/N/forward`, and with `--inverse` `case/N/inverse` and `case/N/layer/1/forward` |
| `trace` | `trace/regen-trace.json` (standard output) | as `measure` for one transformation; `layer/N/forward` for step `N` of a chain that ran |
| `roundtrip` | `primary/forward.EXT`, `primary/reconstructed.EXT`, with `--preformat native` `primary/formatted.EXT`; `roundtrip/regen-roundtrip.json` | `forward`, `inverse` and the selected `preformat`; no converted output, since the outputs are delivered |

### Supplied inputs and summary counts

A supplied pair (`--candidate`) binds both sides and each supplied list, table, trace and model as inputs. Only `--inverse` running on the supplied output can add a conversion stage. ReGen never runs the forward conversion again on that reconstruction.

Bind files under their argument names (`source/input`, `source/candidate`, `source/reference`, `policy/rules`, `configuration/needs_config` and so on). Use `source/cases/ID/MEMBER` for a set's case files, `source/steps/N/source` and `source/steps/N/candidate` for a chain, and `configuration/cases` for the CLI case file. An unread case has no stage and no bound source. Retain each converted output at the destination its stage's native observation names.

A summary counts the conversion that read the run's input:

| Run | Counted stage |
| --- | --- |
| `measure` (also with `--inverse`, `--time` or `--explore`) or a one-transformation `trace` | `forward` |
| Chain | `layer/0/forward` |
| `roundtrip` | `preformat` with `--preformat native`, otherwise `forward` |
| Supplied pair or set | None; all six universes are `not_measured` |

### Timing and record storage

`--time` delivers `regen-timing.json` (`regen.timing/1`, role `timing`) separately. The metrics, set and member results contain no clock values.

ReGen builds a complete record in the system's temporary directory. On Linux the system removes the unnamed file (`O_TMPFILE`) when it closes, even if the process is killed. Elsewhere ReGen removes a private directory after the run; an interruption can leave it behind. The command installs those bytes; a tool returns them.

At `none` and `summary`, `measure` and `trace` count live conversion decisions. At `complete`, they retain and read compact rows. At every level, the `/2` products omit the executable identity, format record digests and retained sizes. A complete record carries these details in its stage bindings and members.

## Limits and expansion

The limits bind a writer and a reader alike. The writer applies the same component, depth and directory limits as unpack, so its records pass those listing checks; the destination's filesystem can still refuse them. The rules for compact rows bind a writer, whose reader applies them as a check on the writer; expansion is what a reader does with a member.

All maxima are inclusive. A report stream counts the compressed payload of one logical report, excluding ZIP headers and the product. For a site, add the compressed site index and all its page reports.

| Limit | `bounded` | `large` |
| --- | ---: | ---: |
| Report stream | 16 MiB | 64 MiB |
| Working memory | 256 MiB | 1 GiB |
| Units per artifact in a format stage | 1,000,000 | 4,000,000 |
| Depth in child steps from the root at depth zero | 64 | 64 |

The archive, aggregate temporary spool and expanded total each have a separate maximum of **2 GiB (2,147,483,648 bytes) per run**. Expanded total counts inflated members plus emitted per-unit bytes. Charge advertised sizes before allocation and actual bytes before each write. Stream rows rather than building a whole expanded document.

On overflow name the level, role, attempted size or count, limit and remedy (larger capacity if it fits, otherwise split the run). Leave previous output unchanged; do not trim witnesses or relax policy.

The ZIP profile keeps those archive limits in 2.1. A site build also checks the aggregate encoded page reports and index before compression, and charges retained provenance separately. Its [versioned site capacity](workload-size.md#size-a-site-build) sets the build's memory and file counts; a small ZIP on disk does not imply the complete build fits.

### Expand compact rows within one stage

The writer accounts for independently enumerated input and output units, not edges. An edge covers its own output unit or a unit contained in its span on that stage's output. Never combine several spans to cover a unit. A unit without a span requires an edge spanning the whole output.

Provenance names the invocation bound to the same stage. The writer refuses invalid owners, indices, spans, reasons or role populations. Resolve compact references by owner, universe and occurrence, not by path. Use only the member's stage dictionaries, unit tables and policies:

| Member | Expanded form |
| --- | --- |
| `format-source-units.json`, `format-output-units.json` | `UnitRef[]` for each table |
| `format-dispositions.json` | Dispositions with unit paths and spans, ordered targets, full policies and reasons |
| `format-provenance.json` | Edges with sources, outputs, operations, reasons and artifact-scoped unknowns |

Keep bare spans and pointers; never invent a unit or address for an unknown. Finish the bounded stream before publishing output. Other members support raw reading only. Reading requires neither a rerun nor a manual join.

## Fixed examples

`s.zip` and `s-summary.json` under `crates/regen-core/contracts/fixtures/run/` model explicit retention for the same frozen **2.0.0** JSON-to-TOML observation. Neither is a 2.1 execution. The summary counts the original input and all six outputs of that observation, not an imagined 2.1 output tree: a 2.0.0 conversion installed the result and its five format records as separate files, so all six were products. A 2.1 conversion of the same input lists the result alone. The ZIP is 12,925 bytes, SHA-256 `e5729a3fbed58d2c309a138c9906e97bc1d159dcdedb4b4b3560dea6055d4d0f`. It covers a single successful stage, two native checks, compact rows and the summary fingerprints. Until a real multi-stage record exists, a generated layout checks stage-prefixed paths and binding keys, cross-stage check order, native observation resolution and same-stage compact joins; it is not evidence that a chain ran.

C01 wraps another frozen 2.0.0 observation with the same vocabulary, not a 2.1 execution. Its 1,000-field input exercises size, not another wire rule. ZIP: **488,638 bytes**, SHA-256 `9081ed1d663566ff7da4d85e818c3e51e3f2a89ca8b3f139a37578543a983c83`. All payloads use `main`:

| Path | Role | Uncompressed bytes | SHA-256 |
| --- | --- | ---: | --- |
| `manifest.json` | Control (not self-listed) | 2297 | `e122d7cce613de0cdde807424bc84e0917f1cfd30e27e0913bb962bb64b9a963` |
| `format-dispositions.json` | dispositions | 3102499 | `1c848836d2d32ee64ce3f29ef82a280f544b8050d30f91a24f20ad2f71d3eefd` |
| `format-inventory.json` | output-inventory | 575 | `9b92a2b2b178ab98b28ae44c66841e427023f278533a7f512f2672264e8602b0` |
| `format-output-units.json` | output-unit-table | 1123221 | `5fa4632ed56fdaccaacb3697537f894fd65375e93b8639711f3dac69bb2c0d28` |
| `format-provenance.json` | provenance | 1305519 | `5c43506e6a3c1e2d10812616adeb4bbc8f683bbcdfc23a92c985dd9893d0ceb2` |
| `format-source-units.json` | source-unit-table | 906028 | `013053004371908ac4701f76d9f693e2461aee320cb8e5b7741c5443cab6ffe9` |
| `native-observation.json` | native-observation | 30979 | `fb5d0167804897550414c76e9a3d9b69d20110368ba86e963d73e3dfad710a4d` |
| `run.json` | run | 8184 | `6493e50a9f72667b6e2ea0eae2536d9311ecd3974c1cbb398208eea71e3f9428` |

## Exchange and claims

ReGen defines `regen.run-summary/1`, `regen.run-summary/2`, `regen.run-evidence/1`, `regen.run/1`, and `regen.project/2`; no shared record registry lists them. To pass a record to another program, send the file's exact bytes and name ReGen's reader for it; refer to the primary output through its `regen.outputs/1` inventory. Formats already registered, such as `regen.requirement-set/1`, are unchanged.

A successful ZIP integrity check establishes byte agreement, not a verified transformation. A transformation claim needs the named population, policy, checker, independence and actual results of that run. Nothing here establishes another application's interpretation, acceptance or authority to publish. A later replay is a different observation; it cannot supply missing history.
