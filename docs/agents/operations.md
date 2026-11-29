<!-- SPDX-License-Identifier: Apache-2.0 -->
# Operations, plans and resources

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Install ReGen and convert a file](../start.md).

**Use this page to:** write or check a library call or build plan: source values, operations, resources, declarations, diagnostics, identity, limits.

## Package composition

- `regen-core`: borrowed shared declarations, frozen `OperationProvider` / `InvocationContext` facade, backing byte identities.
- `regen-build --no-default-features`: generic compiled-provider registration, DAG evaluation, byte staging, installation. No `regen-formats` dependency or JSON data IR; fixed control/declaration/report metadata stays JSON.
- `regen-formats` feature `json`: strict JSON, explicit.
- `regen-build/json`, optional: JSON provider, source operations, JSON plan decoder, baseline helpers.
- `regen-build/executable`, independently optional: explicit local executable registration, raw process transport through same registry; no data parser or web client ([Executable adapters](adapters.md)).
- `regen-cli`: separate `regen` executable package; explicitly selects JSON composition.
- [`regen-state`](../../crates/regen-state/README.md): separate pure state/model crate, exact native/WASM ABI, authored conformance runners; no observed parity claim.
- Absent: SDK, second provider registry, later-capability placeholder package.

## Exact source values

`regen_formats::json::Document::parse`:

- Accepts bounded UTF-8 JSON without BOM. Rejects duplicate decoded object names, invalid escapes/surrogates, malformed numbers, invalid UTF-8, trailing input, depth/unit/storage exhaustion.
- Numbers keep exact original decimal token (large integers, exponents, negative zero); never through `f64`.
- Typed views distinguish missing member, JSON null, false, zero, empty.
- Unescaped strings and decimal tokens stay borrowed; allocation only where decoding requires. Storage admission charges actual array/member/fingerprint capacities, decoded string capacity, digest storage and replacement-buffer peaks before returning view.
- Document identity: SHA-256 over original bytes, not a normalized tree.
- Value nodes carry source byte spans and stable preorder occurrences. Provenance: source ordinal, occurrence, original span; accompanying source IDs disambiguate ordinals across documents.
- `regen_core::coordinates`: valid navigation boundaries to one-based Unicode-scalar or UTF-16 line/column. CRLF is one line break. Positions inside UTF-8 scalar or between CR and LF reject.
- Metadata integers read (source-bound JSON metadata views, output-declaration counts): mathematical JSON integers, including `1.0` and `10e-1`, by checked exact decimal arithmetic; no string coercion, fraction rounding or respelled source number. Written: minimal unsigned decimal tokens.
- Plan decoder: nonallocating count; admits simultaneous decoding tables and reference-vector peaks against plan's selected memory bound before constructing tables or exposing callback.

## API entry points

- `baseline::transform_json(kind, named_inputs, configuration_document, declaration_document, request_id, execution_identity, limits)`: one [operation](#operation-reference). `named_inputs`: borrowed ordered slice of `(artifact_id, &Document)`; single input `&[("input", &document)]`. Duplicate/reserved IDs and aggregate count/byte/view exhaustion reject before execution.
- `baseline::extract_text(input_document, selection_path_document, declaration_document, request_id, execution_identity, limits)`: selects one JSON string, emits its decoded exact UTF-8 bytes under existing opaque-artifact profile. Number, boolean, null, object or array rejects without stringification. Not JSON-profile text serialization or whole-input reversible encoding.
- `regen_build::evaluate(plan, request_id, reader, registry, cancellation)`: consumes frozen borrowed `BuildPlan`, explicit artifact reader, `ProviderRegistry`.
- `wire::with_plan` (feature `json`): decodes JSON control metadata into same scoped borrowed plan.
- `json::with_registry(plan, identity, reader, additional, callback)`: compiled `JsonProvider` and `text::TextProvider` in one registry, passed to callback with those concrete observation producers. `additional`: explicit caller-owned `CompiledRegistration` slice, admitted before scoped registry exists; empty for built-ins alone. Providers may borrow descriptors/package identities: no leak, no static lifetime. Reads each node's actual bound policy resource; never invents policy from registry state.
- `json::with_descriptor(&observed_package, callback)`, `text::with_descriptor(&observed_package, callback)`: reuse observed package digest for actual typed descriptors. Other providers may hash their already-owned raw package input when constructing descriptors; registration still requires independently byte-observed `PackageIdentity`.
- `JsonProvider::record_selection`: attaches actual source-occurrence observations (not coverage or inverse proof). Generic providers otherwise report provenance unavailable.
- `descriptor_json(provider.descriptor(), maximum)`: descriptor bytes; registration binds those exact bytes to provider's typed descriptor.
- `policy_json(policy, maximum)`: `evaluation-policy` resource body. Convenience only: input needs no canonical whitespace or key order.
- `operation_json(binding, maximum)`: `format-validator` resource body.
- `BaselineClosure::with_resources`: the same frozen resource set the report serializes.
- `regen_build::resource_closure_sha256`: [Resource-set identity](#resource-set-identity) over frozen borrowed type.

Both `baseline` helpers:

- Build real frozen plan and call generic evaluator; no bypass of registry, sink or format check.
- Require actual declaration document and caller-selected `ExecutionIdentity` for compiled JSON implementation, with observed `PackageIdentity`. No hidden output-ID map or invented package digest.
- Create ordinary byte-bound `ResourceSet`: exact schema/catalog/declaration bytes, separate source and output parser configurations, evaluation policy, output-validator operation binding. Observed roles (`regen select --json`, 2.0.0): `schema` (two), `output-declaration`, `parser-configuration`, `output-parser-configuration`, `evaluation-policy`, `format-validator`.
- Declaration whitespace changes closure even with identical output bytes.
- Reserved helper input/configuration/resource IDs cannot be output IDs.
- Fail with `regen_build::EvaluationFailure` ([Provider diagnostics](#provider-diagnostics)).
- Text extraction: source parsed by JSON parser implementation, output by distinct `regen-text` compiled UTF-8 parser/transformer. JSON and mixed-profile text conversion use generic path, with real input and output format parsing.

## Operation reference

All seven: pure, closed. `KIND` for `baseline::transform_json` and `regen transform --kind` is one of these names.

- `select`, `regen.select-config/1` (observed): ordered typed key/index paths; explicit missing-value policy. Output: the operation's ordered array, one element for a single path even when the value is an array or object. `"missing":"reject"` (pointer command's generated policy, observed) rejects missing members or indices and traversal through scalars.
- `project`, `regen.project-config/1`: ordered named fields from typed paths; explicit missing and unselected policy. Duplicate destinations reject.
- `rename`, `regen.rename-config/1`: renames explicit object members at typed path; untouched source nodes retained. Collisions reject.
- `collect`, `regen.collect-config/1`: declared input roles; sequence and `named_inputs` order preserved; explicit one-level flattening. All inputs carry role `input`; select it in `input_roles`. Equal-byte inputs with different IDs stay distinct source occurrences.
- `order`, `regen.order-config/1`: stable scalar ordering, exact decimal keys; explicit missing, null, direction and comparison policy under bound comparison profile. Unknown profile rejects.
- `index`, `regen.index-config/1`: string keys; duplicate policy reject or ordered group; first-key occurrence order preserved; explicit missing policy.
- `resolve`, `regen.resolve-config/1`: explicit declared artifact IDs and typed paths. All named documents are explicit data resources; each reference names its `artifact_id`. Missing IDs or paths reject. No ambient lookup or filesystem discovery.

Rules:

- `collect` and `resolve` take several named inputs; every other kind exactly one. CLI `--source ID=FILE` ordering: [CLI contract](cli.md#direct-operations).
- Configurations: exact closed shared forms of [common schema](../../crates/regen-core/contracts/common.schema.json). Unknown fields, kinds, schema/profile bindings and comparison profiles fail; no open JSON extension point.
- Typed path: array of steps. Observed steps: `{"kind":"key","key":"records"}`, `{"kind":"index","index":0}`. Observed `select` configuration: `{"format":"regen.select-config/1","paths":[[...steps]],"missing":"reject"}`.
- Example controls: [`select.json`](../../examples/baseline/select.json), [`project.json`](../../examples/baseline/project.json), [`text-path.json`](../../examples/baseline/text-path.json) (one typed path for `extract_text`), [`output-json.json`](../../examples/baseline/output-json.json), [`output-text.json`](../../examples/baseline/output-text.json).
- Selection observation (observed `--json` member `selection`): `kind`, `sources` (ordered source IDs), `selected_occurrences`, `excluded_occurrences` (each `source` ordinal, `occurrence`, `start`, `end` byte offsets), `lexical_loss`: "JSON trivia and string escape spelling are not preserved; exact number spelling is retained; no whole-input inverse claim".

## Registry and execution identity

- `register(node_scope, provider, execution_identity, limits)`: `Some(node_id)` is an explicit node-local instance, `None` a shared compiled implementation. Exact matching node-local identity wins over explicitly registered shared one.
- `bind_node(node_id, evaluation_policy, limits)`: exactly one caller policy per node.
- `PackageIdentity::from_bytes(bytes, maximum, cancellation)`: hashes actual bytes; requires exact length and EOF; checks cancellation.
- `PackageIdentity::from_reader(&mut reader, exact_length, maximum, cancellation)`: same through fixed 16 KiB buffer; no full-package allocation.
- `HostRoot::observe_package(relative, maximum, cancellation)`: shares capture's preopen regular-file rejection, component/symlink resolution, before/after opened/path metadata checks. CLI package observations select `Limits::stream_bytes`, not a memory-budget fraction.
- `PackageIdentity`: private fields, no digest constructor or deserialization; claimed digest cannot be imported as an observation. With per-node implementation hashes it establishes length and SHA-256 of package, descriptor and runtime-closure bytes actually read; not that they are the loaded image, immutable or under independent runtime custody.
- `ExecutionIdentity` borrows observed `PackageIdentity` plus exact descriptor and runtime-closure byte slices, separately from plan requirements.
- Registration rejects duplicate identities in one scope; duplicate or missing node policies; changed package, descriptor or runtime bytes; unsupported operation, config-schema, media or profile bindings. It checks observed length against its own selected stream ceiling and digest against provider descriptor, without rereading or copying package bytes.
- One registry: forward, source-parser and output-parser implementations resolve by full matching identity; need not be one implementation.
- Descriptor operations, profiles, dependencies, targets and supported bounds are admitted. Per-node limits: elementwise minima of host/plan and provider limits.
- Evaluator constructs frozen invocation and context; never routes custom data through JSON value tree. Reader exposes only node's declared inputs, configuration and resources.
- Pure evaluator reads no filesystem path, environment, network, clock or random state. Capture and optional executable hosting are separate.
- In-process compiled Rust is trusted, not sandboxed: no enforcement of arbitrary provider allocations or effects, or of wall/CPU deadlines.

## Build plans and DAG rules

Graph admission validates: duplicate node, artifact and output IDs; full resource and configuration bytes and hashes; resource closure identities; missing, cyclic and duplicate edges; complete input-port dependency closure; expected-output roles, cardinalities, media, profile and kind; byte, storage and expansion limits; portable destination collisions.

- All actual source, configuration and resource bytes validate before any node runs. Later failure yields no accepted partial generation.
- Ordinary DAG evaluator checks actual format validity through registered parser paths only. Source-unit, semantic, round-trip and coverage experiments use separate byte-bound entry point: [Assurance experiments](assurance.md).
- Optional executable origin admits `confined_process` forward operation only on backend actually supplying that selected policy; Windows trusted Job execution does not.
- Compiled format validators stay separately trusted host operations: neither baseline's aggregate isolation note nor an executable descriptor makes them a sandbox. Per-node origin/isolation observations and separate native process record preserve that distinction.

## Node resources

`BuildPlan` has no policy slot: each node declares policy, validators and parser configurations as explicit byte-bound resources.

- `evaluation-policy`: exactly one per node. Common-schema JSON `Data`; its actual byte length and hash bind full frozen `EvaluationPolicy`. Separately supplied typed policy must represent same value. Forwarded unchanged.
- `format-validator`: required for every primary/support output declaration, plus one unambiguous binding per secondary source media/profile pair. Common-schema JSON `Data` carrying frozen `OperationBinding`: puts operation's actual implementation identity, profile and configuration inside node's byte-bound closure. Select one unambiguous callable validator accepting each primary/support output's actual media/profile.
- `parser-configuration`, explicit: in the optional JSON composition, a valid frozen `regen.parse-config/1` for the selected source JSON profile; not the forward transformation's configuration. Never silently rewritten or reused for another output profile: baseline binds separate output configuration, also for JSON string to opaque-profile UTF-8 text.
- Parser profile/configuration schemas: explicit schema resources, alongside parser configuration artifacts.
- `output-declaration`: one per expected output ([Output declarations](#output-declarations)).
- Selected `result_schema`: per Report declaration ([Report declarations](#report-declarations)).
- Build-plan policy: only `FormatValidity`, `TrustedInProcess`, `PrimaryOutputOnly`; no inverse, comparator, expected relation or required payload disclosure. Any other requested assurance obligation rejects before provider invocation; never ignored.
- Source side: operation is policy's real registered `Parse` extractor, for exactly the media/profile pairs it advertises. Each other pair (heterogeneous source operands) needs one unambiguous explicit `format-validator` binding in same node resource closure, admitted like output and assurance-stage parsers. Host invokes it on actual single operand before transformation; never changes operand's profile or guesses parser from bytes. Missing, ambiguous or rejecting secondary parser prevents transformation.

## Output declarations

- Node's `ResourceSet` carries caller-supplied JSON `OutputDeclaration` artifacts: `kind: "data"`, artifact `role: "output-declaration"`, exact common-schema binding, validated as existing frozen `OutputDeclaration` shape.
- Declaration `role` matches node's `ExpectedOutput`; `id` is exact downstream port or destination artifact ID.
- The containing node's resource set is the association: no output-ID derivation, unhashed registry or invented wire field.
- Missing, duplicate, wrong-node, wrong-role or changed declaration bindings reject before evaluation.
- Configuration and declaration IDs are not destination paths.

## Report declarations

- Report declaration requires operation's exact selected `result_schema` resource before any provider invocation.
- Host holds that schema under effective provider/plan bounds and admits each completed Report body against it in Output phase, before accepting or installing generation.
- Common-schema Reports need exact common document discriminator. Custom result schemas use same bounded offline schema interpreter.
- Not required: data-language parser, `format-validator`. Required: complete declaration, stream closure, byte bounds, cardinality, inventory.
- Reportless compiled providers keep implementation-owned non-JSON result contracts; no mandatory data-format feature.
- Report body saying `pass` is admitted evidence content, not a host-established property.

Custom Report schema closure:

- Resolved: only an explicitly supplied, byte-observed offline closure: selected root, schema documents referenced by exact `$id`, local `#/$defs/name` references, pinned common definitions; reference to custom document root.
- Not resolved: URI fetching, base-URI resolution, anchors, arbitrary JSON Pointer fragments, ambiguous identities, common-schema shadowing.
- References inside literal `const`/`enum` data are not schema dependencies.
- Reachable resources are retained before invocation, also for failure-report admission: at most 128 documents, plus selected shape/storage bounds.
- Cache reuse binds complete explicit schema-resource closure, not only root.
- Enforced keywords: object `minProperties`/`maxProperties`; schema-declared Unicode string lengths. Wire and memory admission are separate bounds.
- Closed positional report tuples use `prefixItems`: one schema per declared position; `items` covers only remaining suffix; explicit `minItems` and `maxItems` keep their length obligations. Tuple-position references join same pre-admitted closure; no network resolution or weakened bounds.

`output-metadata` Report (descriptive-name handoff), opt-in by explicit predeclaration:

- Uses unchanged `OutputInventory` shape under operation's actual selected result schema.
- After all Report bodies and schemas admit, its one unambiguous current-request inventory must cover every completed primary/support output exactly once: exact kind, ID, role, media/profile, length, observed digest.
- Only valid `display_name` may differ from initial unnamed staging. Names attach atomically before format and relational validation; full `ArtifactStorage::matches` stays exact.
- Unrelated historical `output-inventory` Reports are not reinterpreted.
- Replayed, partial, duplicate, foreign or contradictory metadata rejects without accepting primary/support outputs. Already admitted assurance Reports and invocation/process evidence stay in their bounded rejection custody.
- Names are not paths or authority, do not change input metadata, and are not passed on as original inverse-input names.

## Provider diagnostics

Auxiliary native observation shape; frozen common Error/Diagnostic/Report schemas and public `evaluate` signature are unchanged. Not accepted primary outputs, frozen `Report` documents, verification proof or authority.

- Location: `Evaluation::provider_diagnostics`; field `provider_diagnostics` of auxiliary `Evaluation::report_json()`.
- Content: that evaluation's meaningful invocation range only: admitted diagnostics (including warnings from zero-output source/output `Parse`), sink rejections, failed provider calls. Successful call without diagnostics adds no record, allocation, invocation hash or aggregate observation-retention gate.
- Record fields: request and node IDs, exact `OperationBinding`, host stage/phase, actual `disposition`, host `effective_disposition`, optional `sink_rejection`, complete admitted diagnostic prefix in emission order.
- Diagnostic's phase, severity, IDs, spans and units stay provider assertions, independent of host stage.
- `invocation_sha256` is optional; `invocation_identity` gives its basis:
  - `compiled_common_serialize`: hash of exact compact common Serialize bytes.
  - `executable_invoke_written`: transport's actual sorted invocation object with negotiated limits, only after entire INVOKE frame was written.
  - `actual_invocation_unavailable`: no digest. Planned digest never substitutes for launch, handshake, partial-write or bounded-encoding failure.

Failure paths:

- `evaluate` still returns `regen_core::Error`. Inspect `registry.provider_diagnostics()` before registry leaves scope, or take custody with `registry.take_provider_diagnostics()`.
- `ProviderDiagnostics`: `with_records`, `is_empty`, common `Serialize`, bounded `report_json(maximum)`.
- Inspection is a fixed invocation range, not a mutable last-observation slot. Taking starts new registry pool without clearing existing Evaluation or snapshot.
- Unconsumed observations from repeated calls stay ordered and request-bound, bounded by count, bytes and memory; never silently overwritten or truncated.
- Failure before invocation adds no provider record. Reusing registry: take previous call's observations before associating next failure with observation batch.
- `regen_build::EvaluationFailure`: sole native failure type of both `baseline` helpers, available without JSON/data-parser feature. `error` is original `regen_core::Error`; `provider_diagnostics` transfers exact bounded invocation inventory out of helper's scoped registry. `Display` and `Error::source` preserve underlying error. `From<regen_core::Error>` is lossless, with empty inventory for pre-provider failures. No reverse lossy conversion, `Error.message` JSON envelope, compatibility helper or fake Report.
- Successful helper objects expose same native `provider_diagnostics` handle as their auxiliary evaluation report. Inspect or forward typed failures; do not discard their observations.

Sink and retention:

- Sink validates frozen common Diagnostic/Span/UnitRef constraints before retention. Direct sink users can inspect `StagingSink::diagnostics()` before consuming it.
- Before admitting diagnostic bytes it counts exact encoded bytes and reserves binding/separator storage, RawValue conversion and container-growth envelopes. Bindings are allocated and charged only for meaningful calls.
- Metadata and diagnostic storage share selected `report_bytes` and `memory_bytes / 8` bounds across registry calls, assurance stages included. Per-invocation provider bounds still apply.
- Binding cannot fit: no new diagnostic admitted, meaningful call returns truthful retention limit, no earlier admitted prefix dropped.
- Sink rejection always controls effective host failure, even when provider ignores it and returns InvalidInput, Cancelled or Completed. Provider's actual disposition stays separately recorded.
- Before `evaluate` returns success, counting serializer admits complete report (base plan, nodes, closure, inventory, retained diagnostics) within its actual report envelope; diagnostics get no second full report budget. On failure same admitted prefix stays in registry. No truncation, arbitrary sub-budget or raised ceiling makes a report fit.
- `report_json` rechecks current public fields; caller mutation after success can still make it fail.

Assurance and CLI:

- Assurance stages use same dispatch; successful and rejected `assurance::AssuranceAttempt`s carry fixed-range native companion `provider_diagnostics`. Frozen AssuranceReport/Error contracts and evidence authority unchanged.
- Planned assurance invocation evidence does not claim INVOKE was written; only optional actual process/diagnostic digest establishes that byte identity.
- `build`, `executable-build` and `site-build` retain these observations before their scoped registry exits; `transform` and `extract-text` consume typed helper failure.
- `--json`: successful ordinary results expose warnings in `provider_diagnostics`; failures add it beside host error `diagnostics` and any executable process observation. stderr carries original admitted provider details ([CLI contract](cli.md#output-channels)).

## Evaluation result

DAG result records: per-node implementation hashes, implementation observations and effective limits; complete serialized snapshot of the same frozen plan (per-node resources, operation/profile/configuration, roles, dependencies, expected outputs, limits, destinations); input, resource and configuration metadata; output-declaration resource IDs; explicitly available provenance; accepted inventory.

- `baseline` helper results: field `evaluation` retains the generic plan, policy binding and value, actual format checks, explicit not-run assurance statuses.
- CLI additionally records SHA-256 of its exact raw plan bytes.
- Pure execution reports `input_isolation_not_enforced`.

Observed `evaluation` values (`regen select --json`, 2.0.0): `assurance: "not_claimed"`, `source_unit_extraction: "not_run"`, `independent_semantics: "not_run"`, `round_trip: "not_run"`, `coverage: "not_claimed"`, `input_isolation: "not_enforced"`.

## Incremental evaluation

Opt-in memo on the ordinary evaluator: `registry.set_memo(Memo::new(MemoStore::open(dir)?, context))` (`regen_build::memo`) before `evaluate`; CLI `--memo-cache RELATIVE_DIRECTORY` on `build`, `site-build`, `executable-build` (below `--root`, disjoint from `--output`). No implicit or global location; no memo, no change to evaluation or report.

- Key: SHA-256 of the compact `regen.memo-key/1` record of the node: node ID, request ID, operation binding with node kind, `ExecutionObservation`, configuration document binding, resource closure digest, ordered inputs (port role and full artifact metadata, generated upstream outputs included), expected outputs, effective limits, policy digest, `MemoContext` (running-executable SHA-256, compile-time feature list, toolchain identity when declared), declared environment values.
- Declaration: `memo.declare(node_id, InputDeclaration { environment, toolchain })`; the host observes the values (`InputDeclaration::observe_environment`), the evaluator reads no environment. Never reused: a node without a host declaration (`inputs_undeclared`), a node run by an executable provider (`executable_provider`, whatever is declared), a toolchain-dependent node without a toolchain identity (`toolchain_identity_unavailable`), a node whose key record exceeds `control_bytes` (`key_unavailable`).
- Guarantee boundary: the evaluator cannot observe what a compiled provider reads. A compiled provider's declaration is the host's assertion and is not checked; an input it omits is not keyed, and a stale output is reused (`a_declaration_omitting_an_input_reuses_a_stale_output_documented_limit` in `crates/regen-build/tests/memo.rs`). The CLI asserts every node of `build`, `site-build` and `executable-build` pure: its built-in compiled providers read only plan inputs, configuration and resources.
- Early cut-off: a recreated node with byte-identical outputs leaves its dependents' keys unchanged.
- Store: `objects/<sha256>`, `entries/<key>.json` (`regen.memo-entry/1`: exact key bytes, ordered outputs), written by temporary file and rename. Read verifies key bytes and every object's length and digest; an unreadable or failing entry is `entry_unverified` and recreates, never fails the build. Only a silent completed invocation (no provider diagnostics) is stored.
- Reuse: input format checks run; stored bytes are replayed through the node's own `StagingSink` (declarations, bounds, report admission, output metadata), output format checks run, digests are read back against the entry. The provider is not invoked.
- Record: `NodeObservation.memo` / report `nodes[].memo` = `{outcome: reused|recreated, key_sha256, reason, changed, stored}`; `reason` is `verified_entry` or why the node was recreated; `changed` names key fields that differ from the key last recorded for that node ID (explanation only). A reused JSON node reports `provenance: memo_reused_selection_not_observed` and no selection occurrences.
- Installation: `InstallOutcome::Unchanged` when the output already holds exactly the accepted tree (paths, lengths, digests read back): no journal, stage, swap or write; files and directories are synced. Exit 0 like `new`.
- Documentation: `regen documentation --memo-cache DIR` memoises the guide rendering and landing page (key `regen.documentation-guide-key/1`: configuration bytes, closure blobs, generation record, executable, features, brand and Studio switches, pages, font base URL (`--font-base-url`), present assembly links, showcase model); Markdown normalization still runs. The renderer is compiled into the keyed executable; the key covers what the host passes it. `DIR` must be disjoint from the stage and the prepared input root, must not contain the source or renderer root, and must hold no page source (below the source root elsewhere is allowed: the assembler keeps it in `target/`). A stored entry is untrusted: each output must carry the identity its destination implies (`kind/destination`, the site artifact ID, exact bytes), guide destinations portable, landing products portable and outside `guide/`, `native-inputs/` and the assembly products, landing inputs one file directly below `native-inputs/landing/`, no path twice, the landing complete; otherwise `entry_unverified` and recreated, nothing written from the entry. stdout carries one `regen.documentation-memo-outcome/1` record; the assembly never contains it. `scripts/documentation.py --cache DIR` adds the keyed API tree ([documentation producer](documentation.md#generation)).

## Resource-set identity

```text
SHA256(UTF8("regen.resources/1\n") || metadata_json(ResourceSet without closure_sha256))
```

- Encoding: existing `regen.metadata-json/1`: strict UTF-8, compact separators, sorted ASCII object field names, minimal integer tokens, ordinary JSON scalar escapes, exactly one terminal LF.
- Prefix separate from body; no second body LF.
- Body: `format`, `resolution`, every complete resource/artifact/profile field (including null `base` and `display_name`), resources in supplied array order.
- Independent of `serde_json::Map` iteration and `preserve_order`.
- Reordering resources or changing any field changes identity. Actual referenced artifact bytes are checked separately.
- Rejects duplicate logical IDs and conflicting artifact identities.
- Establishes exact declared fields, order and referenced identities; not authenticity or semantic equivalence.
- Observed top-level fields of a serialized resource set: `format`, `resolution`, `resources`, `closure_sha256`.

## Limits

- `Limits::bounded()`: memory 256 MiB, reports 16 MiB (16,777,216 bytes), depth 64.
- TOML arrays and inline tables share the selected `depth` limit (64 at both named capacities). A nested collection that exceeds it is refused at its opening delimiter with `limit_exceeded`.
- Control wire cap: `control_bytes`. Completed Report wire cap: host-selected `report_bytes`.
- Control decoder capacity envelope (formula below) must fit `memory_bytes / 2`.
- Decoded result-schema cache: one quarter of host memory ceiling. Ordinary evaluation shares decoded result schemas only when their exact bytes and relevant effective control/memory/unit/depth admissions match; every node still supplies its own bound schema resource. Cache reserves its share with separate conservative retained-storage reservation plus per-entry overhead before allocation; it cannot grow once per repeated node without accounting.

Control decoding:

- Shape is admitted before allocating keys, duplicate sets, escape scratch or `serde_json::Value` tree. Decoding requires no data parser, removes no Report field and raises no selected limit.
- Allocation-free lexical pass counts tokens `T` (including object keys), arrays `A`, objects `O`, object entries `E`, ignoring punctuation inside quoted or escaped strings.
- Saturating bound, for raw length `B`, `V = size_of::<serde_json::Value>()`, `K = size_of::<String>()`, `P = size_of::<usize>()`:

```text
8*B + 4*V*(T+A) + (16*(K+V)+32*P)*(O+1) + (4*(K+V)+16*P)*E
```

- Reserved: string/key and exact-number copies, escape scratch, old/new growth peaks, four-slot/doubling array capacity, BTree roots/splits and duplicate-key scan, or alternative `preserve_order` IndexMap entry/index tables; extra object envelope for root and synthetic-number scan scratch.
- Example: 72-byte Values and 24-byte Strings on 64-bit target give coefficients `8`, `288`, `1792` and `512`. Value size is not constant across serde feature selections.
- Cooperative, source-derived capacity bounds for pinned dependencies and container growth: owned buffer capacities and conservative decoding/reallocation peaks are accounted, not just logical lengths. Not allocator bookkeeping, stack/RSS proof or trusted-provider sandbox. Revisit envelope after any dependency or toolchain change.
- Serde remains the JSON grammar and UTF-8 authority. Separate checks stay in force: duplicate/NUL rejection, value-unit/depth checks (including serde's synthetic arbitrary-precision number map visits), exact decimal normalization, safe signed integers, unsigned schema counters.
- Literal object keys `$serde_json::private::Number` and `$serde_json::private::RawValue`, escaped spellings included, fail closed: serde otherwise coerces those objects or reparses string contents as hidden JSON outside admitted shape. Ordinary string values and actual numeric tokens are unaffected.
- Storage or wire excess is `LimitExceeded`. Malformed metadata is `ProtocolError`; translation to caller-input error stays with existing callers.

## Commands and regression source

`crates/regen-build/examples/offline.rs`, real consumer example: captures files under explicit authorized root, streams its own native executable to observe compiled package identity (explicit trusted-in-process runtime observation; independent custody not qualified), parses typed documents, calls same registry and evaluator as other compiled providers. Emits inventory, complete closure, bound policy/format checks, selection and installation observations. Arguments: caller paths, explicit request ID.

```sh
cargo +1.100.0 run --locked --offline -p regen-build --no-default-features --features json --example offline -- \
  . json examples/baseline/input.json examples/baseline/select.json \
  examples/baseline/output-json.json regen-example-api-json result.json --request api-json

cargo +1.100.0 run --locked --offline -p regen-build --no-default-features --features json --example offline -- \
  . text examples/baseline/input.json examples/baseline/text-path.json \
  examples/baseline/output-text.json regen-example-api-text title.txt --request api-text
```

Authored regression source:

- `crates/regen-build/tests/compiled.rs`: complete no-JSON-feature consumer: borrowed plan, descriptor and policy constructed directly; non-UTF-8 data, non-JSON configuration; two chained independently identified compiled providers (append, then reverse); intermediate and final artifacts keep exact IDs, bytes, hashes. Negative registration/binding, aggregate output/stream bounds, poisoned custom sinks.
- Same file, Reports: common and custom Report fixtures over same non-UTF-8 source grammar, without metadata-profile data parser or Report format-validator. Exact Report bytes/hash/inventory; selected-schema rejection, including duplicate-key and malformed bodies; missing/invalid schema rejection before any provider call; effective provider Report bounds; declared versus actual cardinality.
- `crates/regen-cli/tests/offline.rs`: transform relabeled as Report: schema rejection, no install or recovery journal, prior output tree byte-identical.
