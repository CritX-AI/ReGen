<!-- SPDX-License-Identifier: Apache-2.0 -->
# Pure state models

## Scope and evidence boundary

Outcome: a registered pure reducer/validator/projector, a real selected Rust model shared by native and browser WASM, exact byte-bound transport, and revision-bound snapshot behavior. This package owns no persistence, authentication, web server, command execution, engine, clock, randomness, history restoration, or business logic in JavaScript. The host-side examples read caller-selected local qualification files; those effects are outside the model.

This guide specifies the API and conformance procedure, **not a per-build qualification report**. Retain exact source, build, artifact, target and browser observations separately. Domain Acceptance and external-action authority are not supplied by any API here.

## API composition

`contracts` preserves the frozen borrowed `ModelIdentity`, `ModelCall`, `ModelResult`, `Head`, `Snapshot`, and `PureModel` shapes. Common identities/readers/sinks come from `regen-core`; there is no second common artifact type or replacement operation-provider registry. `wire` provides separate closed owning storage and callback-scoped views. `Registry::register` compares every model/source/schema/numeric/toolchain/dependency/native/optional-WASM binding against explicit `Observations` byte slices. Evaluation requires the exact registered identity, a complete resource closure, checked input identities, and declared bounded outputs; incomplete/poisoned output generations are not accepted.

Generic admission compares each state/command/prior-snapshot document's complete valid schema ID/version/digest with the registered model's selected schema. The explicit Schema resource must have that same profile and the observed bytes must hash to that digest before the provider is invoked. This is identity admission, not a replacement JSON Schema interpreter: domain payload validation remains model-owned.

A generic provider returning `invalid_input` cannot expose primary or inverse-support outputs. If it emits a report, the only retained output is one declared `model-result` with the exact selected model profile and a valid closed common `ModelResult`: its state and optional snapshot must match every original document/artifact field, projection must be null, semantic change must be false, and invalidations must be empty. Unbound or proposed rejection results fail output admission rather than being accepted as partial generation.

`regen-state` explicitly selects `regen-formats/json` for strict JSON admission. This does not add a parser to `regen-build --no-default-features`. All metadata and domain documents reject duplicate decoded names, unknown fields, NUL, bad UTF-8/escapes/surrogates, excess depth/units/bytes and invalid typed values. Mathematical integer tokens such as `1.0`, `10e-1` and `-0` decode with the existing exact decimal-integer helper, never `f64`. Only a temporary typed decoding view is normalized; hashes and unchanged-state results always refer to original source bytes. Native and WASM use the same pinned serialization/numeric policy. Closed model schemas are validated by the selected compiled model's typed admission and relational checks, not an open JSON-value callback. Schema IDs do not authorize network resolution.

### Frozen current-state wire, without persistence

`store` adds closed owning `StateEnvelope`, `Command`, `RequestWindow`,
`MutationReceipt`, the four mutation dispositions, and noncircular `CommittedState`.
It reuses the existing `Head`, model identity and snapshot contracts; required nullable
members cannot be omitted. `store_contracts` supplies the matching frozen borrowed
declarations and callback-scoped command/receipt/disposition views. Head hashing still
uses `revisions::head_sha256`; ordered receipt inventory binds the exact canonical
receipt bytes emitted under `regen.metadata-json/1`. No storage, authentication or
clock is added to this package.

The separate [`regen-host`](../regen-host/README.md) native crate supplies current-state
transactions, explicit native authentication observations, bounded receipt retention,
and optional YAML/SQLite storage. Its closed leaf storage envelope carries exact
artifact bytes alongside the unchanged frozen state wire. `wire::decode_storage_limited`
uses the same strict JSON and mathematical-integer metadata policy with the separate
16 MiB whole-store ceiling and a caller cancellation seam; ordinary model/bundle
decoding retains its existing 8 MiB ceiling. This API/documentation is not evidence
that any native persistence target, model consumer or browser has run.

### The supplied model

`example::TwoChannel` has two signed integer channels in `[-1000000000,1000000000]`, a scalar-exact title of at most 64 Unicode scalars/256 UTF-8 bytes, authored/model/channel revisions, and checked exact sum/difference projection. Revisions in model JSON are integers bounded at `9007199254740991`; arithmetic and emitted integer tokens are deterministic. Empty title, zero values and an empty snapshot set are real states. There are no floating-point operations or map-order dependencies in domain serialization.

- `validate`: validates state and any prior snapshot collection; command must be explicit null.
- `reduce`: `set {channel,value}` or `rename {title}`. Invalid commands return `ModelResult.disposition=invalid_input`, original state/snapshot artifact identities, false semantic change, no invalidations and no domain output artifacts. Malformed state or stale/mismatched snapshot input rejects the invocation before an accepted result. No call commits anything.
- `classify_change`: the same reducer decisions and exact invalidated IDs, but returns original state/snapshot bindings and emits no proposed state. This is not a commit or an action.
- `project`: exact integer sum/difference, title and explicit authored/model basis; command must be null. Its authored basis is **not** a projection generation.
- `snapshot`: `capture {id,channel}` creates a preview; `select {id}` explicitly selects one existing preview and demotes any previous selection. Selection does not change authored/model state, domain acceptance, permission or action eligibility. Re-selecting the same snapshot is a no-op.

Each model-owned snapshot collection binds the full externally admitted model identity and its own snapshot revision. Records bind their captured authored revision and the exact channel value/dependency revision. No-op preserves the entire prior snapshot byte identity, including selected status. A meaningful channel edit removes **all and only** previews/selected records depending on that channel and increments the snapshot revision once. The independent channel is retained unchanged. Renaming the title changes authored state but does not invalidate channel-only snapshots or advance the channel/model revision. Stale values/revisions, future authored basis, duplicate IDs, multiple selections, and mismatched model identity reject. A changed command is evaluated before emission; any invalid command, including revision exhaustion, has no proposed partial state.

`revisions` keeps authored, model, metadata, snapshot, projection, draft edit, build attempt, installed generation and engine revisions as distinct types, with the frozen `Count` ceiling. `ProjectionBinding::observe` increments a separate projection generation only when actual projected bytes/model change, and records the separate authored basis. `PresentationBinding` compares workspace/epoch/lineage/model/authored/snapshot/projection/draft/installed bindings together rather than borrowing a store revision as render or engine history. Host-owned metadata/draft/build/install/engine counters are explicit inputs, never advanced by the reducer. `head_sha256` implements the noncircular frozen head-body rule. `validate_snapshot_binding` verifies head identities, model/recipe/schema/lineage, the independently supplied recipe bytes, and every declared current semantic dependency; unrelated later authored revisions do not alone invalidate snapshots. Its byte-binding check is not payload schema validation, permission, domain acceptance, or an action grant. The selected model must validate the payload before use. Import/reopen by itself supplies none of these decisions; the browser host starts with a fresh module and requires an independently pinned identity before identity eligibility exists.

### Logo authoring model

`logo::Logo` adds the independently authored Cut Aperture study through the same
`PureModel`, Registry and native/WASM bundle boundaries. It selects
`regen.logo.cut-aperture` and exact `contracts/logo/` schemas/numeric policy;
unknown model IDs and mismatched schemas still reject. The TwoChannel model and
its identities remain unchanged.

Bounded integer geometry, four sRGB inks, a four-role placement bijection and a
Unicode name produce static transparent SVGs for mark, avatar and signature
contexts. Shape edits advance geometry revision; palette/placement edits
advance palette revision. Both invalidate dependent snapshots. Renaming affects
signature snapshots only. Capture/select advances the separate snapshot record,
with at most 32 snapshots, and never authored state or acceptance. Admission
checks snapshot model identity, dependency revisions and exact rendered SVG;
same-revision payload substitution cannot turn arbitrary SVG into model output.

The browser [logo Studio](../../examples/logo-studio/README.md) uses the existing
dedicated worker, compares its initial result to actual native output and
performs every subsequent operation in Rust. `model_native prepare-logo` observes
the same source/toolchain/native/WASM closure and creates a fresh bundle with
an initial call/result and readable projection. The separate explicit assembler
selects local brand resources with their notices; corporate artwork is neither
part of the model nor licensed by it. Local JSON import/reset opens a study,
not a current-state-store mutation or engine action.

### Supplied-resource four-part model

The optional `four-part` feature selects `four_part::FourPart`, model
`regen.four-part` version `1.0.0`, and the closed schemas in
`contracts/four-part/`. This is a generic four-physical-part/four-role model,
not an embedded corporate specimen. Its optional pure `regen-render` dependency
renders explicitly supplied Tera resources with the existing encoding and HTML
observation APIs. Native and WASM run the same Rust semantics; browser code
marshals commands and displays/downloads already-produced bytes.

`State` binds an immutable specimen and projection recipe, a scalar-exact title,
one complete physical-slot-to-role bijection and one complete role-ordered palette
recipe. Initialization uses the specimen's explicitly named **literal** source
preset. It never infers a saved owner palette or silently seeds. Physical IDs,
geometry, source bindings and role-ordered colors remain independent of placement.
`exchange {role,part}` exchanges the target physical holder with the current
holder; repeating it is an exact no-op. `reset_mapping` restores only the declared
mapping. `mapping`, `palette`, `use_palette`, `rename` and `noop` have no implicit
side effects. Meaningful edits increment authored revision once; exhausted
revisions reject changes but still admit no-ops.

`seed_palette` always supplies explicit `base`, exact Unicode `seed` and integer
`amplitude`. The versioned SHA-256 integer policy in `numeric.json` uses no
floating point, ambient randomness, normalization or evolving-palette recapture.
Literal/seeded and byte-distinct seed recipes remain distinct even when their
resolved RGB colors coincide. This is a new generic policy, **not historical
Opal numerical or saved-record compatibility**. Unlike generic metadata's
mathematical-integer decoder, this model rejects fractional, exponent and
negative-zero tokens even when mathematically integral.

All five existing operations retain their wire roles. `validate` and `project`
reject commands; `reduce` and `classify_change` admit only editing commands;
`snapshot` admits only capture/select. Classification reports the exact same
semantic invalidations without emitting changed authored or snapshot documents.
No-op and rejected-command reports retain the exact original state and snapshot
artifact bindings, including noncanonical whitespace. Malformed initial state,
forged resource/schema identity and forged/stale snapshots reject admission.

Projection contains one complete export record, exact JSON/CSS/seven standalone
SVG products, product bindings, source maps, actual native Tera observation
traces and bounded UI options. Geometry and templates are supplied inert data;
the model adds no SVG runtime or coordinate interpreter. Explicit per-view
prefixes depend only on recipe namespace/instance IDs, never title, revision,
mapping or render order. Static policy rejects active/remote markup rather than
sanitizing it. HTML observation is not independent XML or actual-browser proof.

Capture retains the full admitted model identity, original state-document
binding, exact original UTF-8 state bytes, typed state and context. Reopening
checks the exact byte digest/length, decoded basis, declared dependency digest
and rederived payload; a self-consistent supplied digest alone is insufficient.
Retained basis bytes avoid undeclared reads of obsolete state artifacts.
Artwork depends on source/model/recipe bindings, mapping and resolved colors;
rename or changed seed spelling with equal colors invalidates export only.
Export also binds title, complete palette recipe and captured authored revision.
Selection advances only the collection revision and never grants acceptance.
At most 32 snapshots, 32 resources, one MiB per template/map/specimen/recipe
document or primary product, and eight MiB aggregate model resource/output
ceilings apply independently of the selected host transport profile. Inert
source resources also obey the existing input-resource limit and aggregate
ceiling. Nothing silently raises a profile or truncates output.

**Check it.** Exercise the model and generate the native fixtures:

```sh
cargo +1.100.0 test --locked --offline -p regen-state --features four-part --test four_part --test four_part_projection --test model --test boundaries
cargo +1.100.0 run --locked --offline -p regen-state --features four-part,model-capacity-large --example four_part_fixtures -- IDENTITY_JSON INITIAL_INPUT_BUNDLE NEW_OUTPUT_DIRECTORY
```

The generator takes an explicitly prepared complete native input bundle and
selects the existing `LargeV1` transport profile explicitly. It emits real ABI
inputs and, **only when executed**, exact native expected-output files after
checking independent semantic expectations. `cases.json` uses the existing
native/WASM replay operation/status/input/expected shape. Its maintained finite
denominator is **1,484 cases**, admitted under an explicit 2,048-case harness
ceiling (never a maximum derived from the supplied corpus). This includes all 24
placements, all 384 exchanges (96 initial no-ops/288 changes), repeated exchanges,
inverse exchanges, resets, Unicode/numeric/seed/revision adversaries, exact
snapshot invalidation, selection, forged bases/payloads and resource/capacity
failures. The integer oracle uses a separately expressed
nearest-lattice search rather than the implementation quantizer. Synthetic fixtures do not qualify other artwork. Check native/WASM/browser replay, XML/CSS inverses and native persistence separately with the actual geometry and materials.

## Resources and identities

| Binding | Source of actual bytes | Comparison boundary |
| --- | --- | --- |
| model contract | `contracts/model.json` | embedded selected model + host observation |
| state/command/projection/snapshot schemas | `contracts/*.schema.json`, bindings use their exact `$id` | compiled closed validator + explicit Schema resources + host observation |
| common metadata schema | existing `regen-core::COMMON_SCHEMA_BYTES` | explicit offline Schema resource; declarations use `urn:regen:contract:common:1`, version `1.0.0` |
| numeric policy | `contracts/numeric.json` | embedded selected policy + host observation |
| source | deterministic `source.bundle` of sorted public workspace manifests and complete core/formats/state crate files | caller/qualification observation; no self-hash embedded in source |
| toolchain | caller-supplied actual toolchain/build observation bytes | host hash; retain records showing their correspondence to the build |
| dependency inventory | actual workspace `Cargo.lock` bytes | host hash; not a dependency download |
| native provider | actual running `model_native` executable bytes | native runner compares itself and retained copy; browser hashes the retained actual native artifact |
| WASM module | actual completed `regen_state.wasm` bytes | host hash and actual module import/export/type/memory inspection |

`model_native prepare` captures these bytes into a separate qualification directory and emits `identity.json`. It does not prove source-to-binary correspondence or authenticate its own observation. Retain the exact source inventory, actual build invocation, compiler/target observations and artifact hashes. Native and WASM artifact identities are separate from contract/schema/source identity and may not be substituted for one another. No all-zero identity or guessed artifact digest is shipped.

The WASM module **cannot observe its own final artifact hash**, nor independently
know a native artifact or qualification manifest, through this import-free ABI.
It checks embedded model/schema/numeric contracts and metadata; external hosts
admit source/toolchain/dependency/native/WASM assertions. Native
`bundle::evaluate(input, expected_identity)` requires an independently admitted
identity. The browser API is now `ModelHost.openObserved` (below), not a URL loader.
An identity pin read from the same unchecked manifest is not independent admission.
`actionEligible` means **identity compatibility only**, never permission, acceptance,
snapshot freshness or effect authority.

### Call resource map

The bundle contains exactly once every state, optional command, optional prior snapshot, and resource artifact referenced by `ModelCall`. Extra/missing/duplicate IDs, resource/input aliases and declared-output/input collisions reject. Metadata is at most 1 MiB, each command at most 1 MiB, and the whole framed call/result at most 8 MiB; the state/snapshot/projection limit is also 8 MiB. Generic selected limits can lower these bounds. Resource-set identity uses the existing `regen.resources/1\n` prefix and `regen.metadata-json/1` body (ASCII-key sorted, compact, minimal integers, one final LF), not source JSON canonicalization.

Hash-only resource/document admission uses an 8 KiB bounded streaming buffer, not a whole-resource temporary. Domain/control bytes that must be retained for typed decoding are bounded by selected stream/control/memory policy before allocation. Call metadata first scans borrowed raw JSON policy fields, then admits strict JSON parsing against the selected memory policy; the `serde_json/raw_value` feature is confined to this crate's metadata handling and adds no `regen-build` parser dependency. Borrowed identity views use stack-backed sibling bindings without cloning model/source metadata.

Selected `report_bytes` applies to the aggregate bytes of all declared Report outputs, independently of declaration capacities and aggregate `output_bytes`. Registry collection and direct native/WASM model serialization admit retained output payload capacity and buffer-growth allocation peaks against selected `memory_bytes`; final bundle framing also admits the simultaneously retained payloads plus the complete framed result. Report/output/memory exhaustion returns `limit_exceeded` with no accepted partial generation. These selected payload/scratch accounting boundaries are not a measurement or guarantee of total process/browser resident memory.

For the example, declare four output resources with artifact role `output-declaration`, kind `data`, `application/json`, and the exact common-schema profile. Their closed frozen `OutputDeclaration` bodies declare these unique roles:

| Role | Kind | Profile/schema |
| --- | --- | --- |
| `model-state` | `primary_optional` | exact state schema |
| `model-projection` | `primary_optional` | exact projection schema |
| `model-snapshots` | `primary_optional` | exact snapshot schema |
| `model-result` | `report` | exact selected model contract |

IDs and capacities are caller declarations, not hidden derived IDs. `examples/support` constructs complete real calls, including the actual local schemas and declarations. Input bytes remain distinct from emitted canonical state. When unchanged, result documents can reference original input artifacts; the output bundle contains only newly emitted domain artifacts. The `model-result` output becomes bundle metadata, not a duplicate artifact entry. Original input bytes resolve unchanged document references.

## Exact `regen.model.linear-memory/1`

Imports: none. Exports: exactly `memory`, `regen_abi_version()->i32` (=65536), `regen_alloc(i32)->i32`, `regen_free(i32,i32)`, and `regen_call(i32,i32,i32,i32,i32,i32)->i32`. The browser checks actual WASM function signatures and memory declaration, not just names. Memory is unshared memory32, initial 16 pages, maximum 1024 pages (64 MiB). The package's `build.rs` enforces those memory declarations, a 64 KiB stack, no entry point and exported memory for the actual WASM cdylib. Use `panic=abort` and retain the explicit build flags below as part of qualification. Generic JSON parser scratch admission is capped at 32 MiB; 64 owned host allocations/24 MiB live owned bytes are the selected transfer ceiling, with individual allocation <=8 MiB. These are ceilings, not measured capacity. The linker memory maximum is the module's hard overall ceiling; allocation failure/stack exhaustion can trap and requires discarding the module. Native in-process providers are cooperative trusted Rust, not an OS memory/CPU sandbox.

`regen_alloc` returns an 8-byte-aligned module-owned buffer or zero. `regen_free` requires the exact live base pointer/length; bad ownership, alias/double-free or free during call traps. `regen_call` admits contained owned ranges, including disjoint subranges of an allocation; input/output/result ranges must be disjoint and in current memory, with checked addition. Result is an owned range of 8 bytes. A zero-capacity query uses `(output_ptr,output_cap)=(0,0)`. Positive capacity requires an owned output range. Invalid range admission writes **nothing**, including the result area. After admission, result is two u32 little-endian words: written then required. On insufficient capacity, status=4, written=0, required=the complete output bundle size; output bytes remain untouched. Computation is pure and repeated capacity probes cannot commit state. No output is copied until the complete result and bound checks succeed. One call can be in flight per module; a trap invalidates the invocation and the host discards/recreates the instance before any independent use.

Input/output framing: u32le metadata length, strict UTF-8 metadata bytes, u32le artifact count, then repeated u32le ID length/UTF-8 ID/u32le content length/content. Input metadata is the full exact `ModelCall`; output metadata is the full exact `ModelResult`. No paths, imports or callbacks enter this protocol. Opcodes: validate=1, reduce=2, project=3, snapshot=4, classify_change=5. Opcode must agree with metadata. Status: ok=0, invalid_input=1, unsupported=2, limit_exceeded=3, output_capacity=4, model_mismatch=5, internal_error=6. A schema-valid invocation whose domain command is rejected uses status=0 with a complete `ModelResult.disposition=invalid_input`; malformed invocation/state, identity mismatch or resource failure has nonzero status and no accepted partial output.

### Observed-byte browser transport

`browser/model-host.mjs` exposes
`await ModelHost.openObserved(identityBytes, identityArtifact, observations)`.
Inputs are exact independently bound manifest bytes, their complete `ArtifactRef`,
and a `Map` of every identity field except `abi` to `{binding, bytes: Uint8Array}`.
Observed binding records must exactly equal the selected manifest records, not
merely share digests. Every observed digest/declared length is checked before
inspecting and compiling the actual WASM. There is no URL loader, filesystem
discovery, sibling fallback or old `ModelHost.open` alias. Custody and
source-to-binary correspondence remain the embedding host's obligations.

`browser/bundle.mjs` provides synchronous `packCall(metadataBytes, artifacts)` and
`decodeFrame(bundleBytes)` for the unchanged little-endian ABI. Artifacts are
`{id, bytes}` records when packing and an ID-to-byte-view `Map` when decoding.
Packing preserves exact metadata and opaque documents, not domain serialization.
Whole frames are at most 8 MiB, metadata 1 MiB, artifact count 1024, IDs 128 ASCII
bytes, metadata depth 64 and units 1,000,000. Strict metadata rejects duplicate
decoded names, invalid UTF-8/BOM/NUL/surrogates, trailing JSON and unsafe/noninteger
numeric metadata rather than rounding. Safe mathematical integers such as
`10e-1` remain supported.

`await decodeResult(bundleBytes, declarations)` snapshots the result and checks
closed result/diagnostic/document metadata. Every newly emitted artifact's ID,
role, media type, complete profile, length, digest and capacity must match actual
`OutputDeclaration` records. It returns `{metadata, artifacts}`. Unchanged references
resolve from retained input bytes, never invented output bodies. Shared Rust
admission still owns complete input/schema/resource joins, domain validation,
selected budgets and result semantics. No JS helper interprets state/commands.

Observed provenance is bounded to 64 MiB aggregate, WASM to 8 MiB. Shared/resizable/
detached buffers reject. Identity/executable bytes are snapshotted before the first
await; SubtleCrypto snapshots other observations at digest submission, after which
the host never uses those caller buffers again. Caller mutation cannot change the
admitted executable. `host.call(op, bundle, capacity)` returns actual ABI
`{status,written,required,bytes}` for all five operations. `host.close()` irreversibly
disables the instance. Trap, allocation/free failure and ABI protocol failure
discard it, without reset or replay. Conformance-only `adversarialExports`
irrevocably disables normal calls.

Direct calls synchronously execute WASM and cannot enforce a UI deadline.
Interactive consumers use the dedicated
[`regen-dev` model worker](../regen-dev/README.md#dedicated-model-worker), terminating
blocked WASM after 5 seconds. Cancellation is not native mutation rollback.
Consumers must account retained old/new provenance, frames/results and transport
snapshots against their candidate allocation budget, separately from WASM's
64 MiB memory ceiling. Byte ceilings are not a process-RSS guarantee.

Native downstream packaging can enable dependency-free `browser-host` and inventory
exact `browser_host::{MODEL_HOST,BUNDLE}` byte slices. Serve them as
`model-host.mjs` and `bundle.mjs` in the same explicit directory, preserving the sole
relative import. There is no runtime source-tree lookup. Default/minimal builds do
not embed these sources; WASM targets do not embed them even with the feature.
No JS engine, network or HTTP/auth/runtime dependency is added.

## Verification

Run from the repository root with the selected toolchain and locked dependencies available. Use a fresh caller-selected qualification directory **outside** the source tree. Keep the exact same native executable for prepare/check/run; rebuilding changes its identity and requires a new manifest. Replace shell variables with actual caller paths, not invented digests.

For native preparation and replay, select `QUAL` as a new outside-checkout directory.
After generation, retain the exact original `cases.json` bytes outside the replay
candidate and freeze `PIN` (raw identity SHA-256), `CASE_MANIFEST_SHA256` (raw
original case-manifest SHA-256), and the independently maintained count 1484
before either consumer. Do not derive a new expected pin/count from replay bytes:

```sh
"$MODEL_NATIVE" prepare-four-part "$REGEN_ROOT" "$TOOLCHAIN_OBSERVATION" \
  "$WASM_MODULE" "$RESOURCE_INVENTORY" "$INITIAL_STATE" "$QUAL"
"$FOUR_PART_FIXTURES" "$QUAL/identity.json" "$QUAL/initial-call.bin" "$QUAL/cases"
"$MODEL_NATIVE" check --capacity-profile regen.model-capacity.large/1 \
  "$QUAL/identity.json" "$QUAL/cases" "$CASE_MANIFEST_SHA256" 1484
node scripts/check_model.mjs --capacity-profile regen.model-capacity.large/1 \
  --probe-case exchange-0-0-1 --max-cases 2048 "$QUAL" "$PIN" "$CASE_MANIFEST_SHA256" 1484
```

For the synthetic four-tile specimen, [prepare the supplied four-part resources](../../examples/logo-studio/README.md#four-part-model-resources) to obtain `RESOURCE_INVENTORY` and `INITIAL_STATE`.

The first two commands require new output directories; do not rerun preparation
over a directory it has completed. Supply explicit **absolute**
native/toolchain/WASM/inventory/state paths. All executables and observations
must be actual artifacts from the same build, not guessed paths or fabricated
identities. `exchange-0-0-1` is an actual state-changing reduce from
the generator's first permutation; the harness verifies `semantic_changed`.
The CLI chooses `regen.model-capacity.large/1` **before** reading identity or
cases. The corresponding browser conformance helpers require explicit
`{ caseManifestSha256, caseCount }` in addition to optional
`{ capacityProfile, probeCase, maxCases }` policy. `modelConformance` takes an
observation callback, raw manifest bytes, case reader and these options; it admits
the complete manifest before calling the observer or reading any named case and
returns `{ observed, cases, observations }`. `conformance` takes the options as
its fourth argument. `observeFixtures` still takes capacity policy after its
reader. Candidate metadata never selects capacity or its expected population.

| Selected LargeV1 bound | Bytes / count |
| --- | --- |
| Bundle / aggregate observations / shared payload | 268,435,456 each |
| Single observed resource | 134,217,728 |
| Command | 75,497,472 |
| Control / report | 1,048,576 each |
| Accounted call memory (not RSS) | 268,435,456 |
| ABI aggregate owned allocations / slots | 671,088,640 / 64 |
| WASM initial / maximum pages | 16 / 16,384 |
| Host working-memory ceiling (not an RSS guarantee) | 1,073,741,824 |
| Worker operation deadline | 60,000 ms |
| Generated corpus / explicit harness ceiling | 1,484 / 2,048 |

These are transport/host limits, not permission to exceed FourPart's independent
domain resource, template, product or snapshot bounds. Each fixture uses a fresh
actual VM; every successful result compares the complete native bundle bytes.
The native expected length supplies replay output capacity to avoid initializing
256 MiB for every small result. Independent short/zero/exact-capacity pure-repeat
probes, rejected raw inputs, opcode disagreement, range/ownership guards,
free/trap recovery, actual 640 MiB aggregate allocation, 64-slot exhaustion and
actual memory-growth refusal still run. External model/source/native/WASM identity
mismatches remain host observations, not a module self-hash claim; raw rejected
snapshot identity cases still exercise the module.

The private evidence root retains the original path-bearing supplied inventory
and initial state. `qualification/` retains exact resources, initial input/result/
projection, `PREPARATION.json`, source closure, native/WASM artifacts, identity,
all 1,484 inputs and accepted expected outputs. `CHECKS.json` retains selected
profile, probe, finite denominator, input/artifact byte bindings and actual step
statuses; `toolchain-observation.json` records build commands/flags.
`wasm-runtime.txt` retains direct/native parity and raw ABI observations. Source
observations are not, by themselves, source-to-binary provenance proof.
Nonzero build, native or runtime outcomes remain failures, not qualification.
This recipe is not an observed pass, final release-grade claim, Domain Acceptance,
or authority to distribute private artwork.


For separate native preparation using explicit caller paths:

```sh
cargo +1.100.0 test --locked --offline -p regen-state
cargo +1.100.0 test --locked --offline -p regen-state --test boundaries
cargo +1.100.0 clippy --locked --offline -p regen-state --all-targets -- -D warnings
cargo +1.100.0 build --locked --offline --release -p regen-state --examples
RUSTFLAGS='-C panic=abort -C link-arg=-zstack-size=65536 -C link-arg=--initial-memory=1048576 -C link-arg=--max-memory=67108864 -C link-arg=--no-entry -C link-arg=--export-memory' \
  cargo +1.100.0 build --locked --offline --release -p regen-state --lib --target wasm32-unknown-unknown

# TOOLCHAIN_OBSERVATION records rustc -vV, Cargo version, target and these flags.
# QUAL is a fresh, explicitly selected local directory outside the source tree.
target/release/examples/model_native prepare . "$TOOLCHAIN_OBSERVATION" \
  target/wasm32-unknown-unknown/release/regen_state.wasm "$QUAL"
target/release/examples/model_fixtures "$QUAL/identity.json" "$QUAL/cases"
# Freeze CASE_MANIFEST_SHA256 from the retained original manifest before replay.
target/release/examples/model_native check "$QUAL/identity.json" "$QUAL/cases" "$CASE_MANIFEST_SHA256" 40
node scripts/check_model.mjs "$QUAL" "$PIN" "$CASE_MANIFEST_SHA256" 40
target/release/examples/model_native run "$QUAL/identity.json" \
  "$QUAL/cases/meaningful-left.in" "$QUAL/meaningful-left.native"
sha256sum "$QUAL/identity.json" "$QUAL/model.wasm" "$QUAL/native.bin"
```

`PIN` and `CASE_MANIFEST_SHA256` are independently supplied expected SHA-256
values (64 lowercase hexadecimal digits), not sidecars auto-read from the replay
candidate. Retain the exact generated manifest before either native or WASM
consumer. Both reject a changed/truncated/replaced manifest or wrong exact count
before reading model observations or named cases. A changed count with a freshly
computed candidate hash is not verification of the original selected population.
The TwoChannel corpus has **40 cases**, FourPart **1,484**. Their 1,024/2,048 ceilings bound resources, not coverage. Record the original manifest length, digest and count before replay. Supply the same pin and count to both consumers and recheck the manifest, model identity, source and artifacts afterward. Browser replay needs those
original pins too. An explicitly independently selected smaller population reports
only that selected corpus; no finite corpus establishes complete model, compiler,
oracle, Studio or release qualification.

The test binary's native-only identity binds the actual test executable, supplied example source bytes, toolchain **configuration** bytes and current lockfile. These tests deliberately do not invent a WASM artifact or call toolchain configuration a compiler observation. Full paired qualification uses the separate actual native/WASM runner manifest above.

For a real browser using public generic inputs, create a **public staging
directory**, not a checkout server. Private FourPart inputs instead require a
caller-authorized **private isolated staging directory**; never publish them or
upload them to public CI. Copy only the following files, preserving repository-relative paths:

- `crates/regen-state/browser/{model-host,bundle}.mjs`
- `crates/regen-state/examples/browser/{index.html,conformance.mjs,fixtures.mjs}`
- `crates/regen-dev/browser/model-worker.mjs`
- `crates/regen-dev/tests/dash_browser/{model-worker.browser,wasm-boundaries}.mjs`

Copy the actual qualification directory as `qualification/` only within that
input's authorized data boundary. Do not copy the path-bearing
`supplied-resource-inventory.json` into a served directory. These are explicit
example-owned locators; downstream servers explicitly map admitted asset bytes.
The fixture reader uses known-length bounded streaming, a 4-second deadline, and
rejects truncation/overrun/redirects. Do not expose unrelated files or expose
private resources on a public listener. A caller-selected loopback server is a
harness, not a runtime dependency. From that **selected staging directory only**:

```sh
python3 -m http.server 8765 --bind 127.0.0.1
```

For default bounded TwoChannel, open the actual supported browser at
`http://127.0.0.1:8765/crates/regen-state/examples/browser/index.html?identity=../../../../qualification/identity.json&cases=../../../../qualification/cases/cases.json&pin=`
followed by the independently observed raw `identity.json` SHA-256, then append
`&case-manifest-sha256=CASE_MANIFEST_SHA256&case-count=40`, substituting the frozen
original manifest pin. Missing pins/counts refuse rather than silently selecting
the candidate population. The browser rechecks manifest and identity before
reporting success. `data-result=passed`
and `globalThis.regenConformance.result` appear only after direct and worker calls
compare every native fixture byte-for-byte, all five operations run, and raw ABI
plus worker cancellation/close/trap/5-second deadline/re-admission cases finish.
Trap/loop modules are explicitly adversarial ABI fixtures, never replacement
business models or successful outputs. Retain actual browser/version, pins and
complete observations. Failure sets `data-result=failed` with the actual error.
Compilation or Node harness checks are not real-browser results; repeat each
selected browser.

For FourPart, append
`&capacity-profile=regen.model-capacity.large/1&probe-case=exchange-0-0-1&max-cases=2048`
and use `case-count=1484` instead of 40, with its own actual identity and frozen
original case-manifest pins. The selection is
explicit URL policy, not read from the candidate identity. Direct conformance
and a new actual dedicated worker for **every** fixture compare all 1,484
native output bundles/statuses; result framing and emitted artifact bindings
use the same explicitly selected LargeV1 profile. Retain
`globalThis.regenConformance.result`, including browser/version, pin, selected
profile, denominator and worker outcomes, in private evidence when inputs are
private. Both explicit selections also exercise cancellation, single-flight
rejection, close-in-flight, trap termination, the selected worker deadline and
fresh re-admission with complete native-output byte comparison. The trap/loop
modules are explicitly adversarial ABI fixtures, not successful domain models;
their memory declaration follows the selected host profile. Bounded uses its
unchanged five-second deadline; LargeV1 uses its unchanged sixty-second deadline.
The returned `worker_lifecycle` is `exercised_selected_profile` only after all
these checks complete. Retain instrumented and independent-browser failures
separately; an automation transport timeout is not a reason to change a product
deadline or silently rerun an operation.
The Node operation never claims installed-browser or worker execution.

The following detailed corpus description is specific to default bounded
TwoChannel; the FourPart denominator, probe and limits are specified above.

The generated corpus asserts hard-coded consumer outcomes before retaining expectations: sum=12/difference=-2; invalid commands preserve exact noncanonical state bytes and snapshot identity; selected left snapshot survives no-op; a left edit changes authored/model/channel revisions and invalidates only `left`, preserving `right`; title edit invalidates neither; classification produces no proposed state; model/source/all four schemas/ABI/native/WASM/numeric/toolchain/dependency mismatches reject; stale snapshots, changed/missing artifacts, duplicate decoded/unknown/missing required metadata fields, framing overflow/trailing/empty inputs reject. The browser compares complete output bundles byte-for-byte with these native expectations, separately invokes the actual module for rejected metadata/resource fixtures (`raw-*` observations), and exercises the raw ABI: unowned/freed/out-of-memory pointers, legal interior and unaligned ranges, owned-range overrun, overlap, zero/negative lengths, zero/exact/one-short capacities, repeated pure calls, untouched input/output/result guards, buffer release/reallocation, interior/wrong-length/unowned/negative frees, double-free traps, discarded modules and fresh-instance recovery, 64 live allocation slots/24 MiB owned bytes, and refusal of actual memory growth past 1024 pages. Source/native/WASM/toolchain/dependency byte observations are external host checks, not claims that an import-free module observes its own final hash. No JS implementation computes a channel value, reduction, projection or snapshot.

Fixture delivery is exact bytes, not a second codec oracle: `model_fixtures` writes `cases/cases.json`, each named `cases/NAME.in`, and each accepted `cases/NAME.expected` complete result bundle, using the **actual admitted** identity and assertions above. `model_native check` re-executes those retained input bytes with the actual running artifact and checks both status and expected bytes. Raw ABI cases consume the same `meaningful-left.in` and retained expected bundle. They do not invent replacement state/schema/native/WASM identities. These bound fixture bundles cannot be truthfully produced without the built artifacts and observations.

The repair corpus additionally includes `report-cap-one-validate.in`, `report-cap-one-reduce.in`, and `selected-memory-one.in`, each with independently prescribed ABI status 3 and no accepted output bundle. Regenerate the corpus only from the final native/WASM artifacts and newly observed identity; expectations generated before a source change do not bind the repaired build.

`tests/boundaries.rs` exercises the public API with non-`TwoChannel` providers: rejected domain outputs and forged reports, exact original state/snapshot bindings, schema admission before invocation, report/output/memory ceilings, pre-read large-document admission, and hash-only streaming. Test identities bind actual executable/source/configuration/lockfile bytes. For failing-before evidence, run the unchanged regression file in a disposable replay of the earlier source; do not alter retained source evidence.

Additional optional transport regressions (no npm/install step):

```sh
node --test crates/regen-state/tests/browser.test.mjs crates/regen-dev/tests/dash_browser/model-worker.test.mjs
cargo +1.100.0 check --locked --offline -p regen-state --no-default-features
cargo +1.100.0 check --locked --offline -p regen-state --no-default-features --features browser-host
cargo +1.100.0 check --locked --offline -p regen-state --no-default-features --features browser-host --target wasm32-unknown-unknown
```

These sources cover byte/detachment/identity/ABI/result boundaries and deterministic
ticket/edit races, cancellation, delayed responses, failure and termination.
The Node worker double exercises channel scheduling only. Actual shared Rust/WASM,
trap and nonreturning-operation termination run in browser conformance.

| Frozen validation row | Required observations |
| --- | --- |
| `MODEL-01` | native consumer assertions, complete paired input/output bundles, real-browser module inspection and byte comparisons |
| `MODEL-02` | exact input state and revision unchanged for invalid commands, with no proposed domain artifacts |
| `MODEL-03` | selected snapshot preserved on no-op, independently bound snapshot revision, exact dependency retention and invalidated ID list |
| `MODEL-04` | externally observed identity mismatch disables eligibility; raw ABI ranges/capacities/ownership/traps and fresh-module recovery |


Qualification binds actual compilation, source/build/artifact correspondence, native execution, WASM import/export/page inspection, an independently observed manifest pin, and each selected browser run. A result applies only to its exact model, policies, artifacts and tested targets; other consumers supply their own schemas/resources and admitted identities. The generic example does not substitute for a private model or engine integration.
