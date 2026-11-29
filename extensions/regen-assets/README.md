# Explicit asset providers

Apache-2.0 original ReGen code. This leaf supplies ordinary `regen_core::OperationProvider` implementations; it does not install, discover, trust-register or silently select a provider. HTML optimization belongs to the renderer, and browser/watch/distribution orchestration is outside this leaf.

## Package and feature split

`regen-assets` has no default features. Its baseline is generic opaque inventory/copy plus reusable source-inventory/configuration code. `native` explicitly enables the existing shared `regen-build/executable` native host; it downloads/builds nothing. Compiler/VM packages are not Cargo dependencies. Baseline Rust dependencies are `regen-core`, `regen-formats/json`, `serde` and `serde_json`; native additionally uses `regen-build`, and consumer tests use its ordinary staging host.

With Rust 1.100.0, add `regen-assets = { version = "2.0.0", default-features = false }` to `[dependencies]`.

A consumer opts into the dependency and separately opts into `regen-assets/native` when supplying actual native workers. The native implementation requires the shared invocation-scoped raw-worker/evidence API, not a private launch implementation. No dependency-version/default-feature expansion is required for baseline consumers.

## Provider selections

Construct `AssetProvider::new(&descriptor, language, engine)` and invoke the ordinary generic API. `Language::Copy` needs no engine and handles arbitrary finite byte strings, including empty and non-UTF8 files. CSS, JavaScript, SCSS and indented Sass require an explicitly supplied genuine engine. Their source syntax is selected by this constructor and the descriptor identity, never by filename guessing. JavaScript also requires explicit per-file `script` or `module` mode.

* Opaque: `asset-inventory-and-opaque-copy`. Transform/compare implements exact byte copying/comparison. The ordinary Parse/Index callbacks validate bytes and enumerate only SourceBytes/DomainObligations; profile/descriptor admission remains authoritative and must explicitly admit every selected operation. No internal binary grammar or archive/backup claim.
* CSS/SCSS/Sass: `css-pinned-asset-transform`, parse/index/transform/compare. Native CSS and Sass source trees remain separate. Generated CSS is parsed with the genuine selected CSS parser; it is not substituted for original Sass source.
* JavaScript: `javascript-pinned-asset-transform`, parse/index/transform/compare. Full selected LoaderJS grammar, ESNext, no TS/JSX auto-switch, implicit bundling, tree-shaking, identifier renaming, defines, drop options, or annotation-based purity assumptions.

Both native families use genuine pinned source. Official package binaries are reference/acquisition artifacts, not substitutes for an instrumented extractor:

| Source | Version | Exact commit | Upstream license |
| --- | --- | --- | --- |
| [esbuild](https://github.com/evanw/esbuild/tree/609683d892977362a0f99026cb74b96263d728a9) | 0.28.2 | `609683d892977362a0f99026cb74b96263d728a9` | MIT |
| [Dart Sass](https://github.com/sass/dart-sass/tree/811ecc67bc5ed16d410d76e8bde343d9770f08c0) | 1.106.1 | `811ecc67bc5ed16d410d76e8bde343d9770f08c0` | MIT |

No upstream implementation source is vendored here. The bounded upstream test material below is pinned, not carried: it keeps its own MIT terms where it is materialized. Source preparation preserves the original implementation license files. A distributed native package must also retain the actual Go SDK/runtime, `x/sys`, Dart SDK and every resolved Dart dependency's applicable notices. Do not relabel those inputs Apache-original.

## Prepare the native workers

These commands build on Linux. They do not test Windows or macOS. Select canonical absolute paths for every variable. `LEAF` is this directory; `PROFILES` is the exact selected profile-registry JSON. `ESBUILD_ARCHIVE` and `SASS_ARCHIVE` are independently acquired, authenticated original archives at the commits above; `ESBUILD_SOURCE`/`SASS_SOURCE` are new original snapshot destinations. `ESBUILD_CLOSURE` and `SASS_CLOSURE` are new complete `regen.original-implementation-source/2` receipts; `DART_CLOSURE` is the separately resolved exact production receipt; `PACKAGE_CONFIG` is its locked original package config. Snapshot, receipt and `PREPARED` parent directories must already be private, current-owner `0700` directories; destinations must not exist. `PYTHON`, `GO`, `GOROOT`, `GOMODCACHE`, `GOCACHE` and `TMPDIR` name explicit independently bound tools/input/cache directories. The selected compilers are official Go 1.27.3 and Dart SDK 3.13.7. Python is a build-preparation tool, not a product runtime. Receipts bind supplied bytes and evidence lineage; hashes alone establish neither upstream authenticity nor immutable loaded-byte identity.

```sh
"$PYTHON" -I -S "$LEAF/native/source_tree.py" \
  --archive "$ESBUILD_ARCHIVE" --root esbuild-609683d892977362a0f99026cb74b96263d728a9 \
  --destination "$ESBUILD_SOURCE" --receipt "$ESBUILD_CLOSURE"
"$PYTHON" -I -S "$LEAF/native/source_tree.py" \
  --archive "$SASS_ARCHIVE" --root dart-sass-811ecc67bc5ed16d410d76e8bde343d9770f08c0 \
  --destination "$SASS_SOURCE" --receipt "$SASS_CLOSURE"

"$PYTHON" -I "$LEAF/native/prepare_sources.py" \
  --profiles "$PROFILES" --dart-closure "$DART_CLOSURE" \
  --esbuild-closure "$ESBUILD_CLOSURE" --sass-closure "$SASS_CLOSURE" \
  --esbuild-source "$ESBUILD_SOURCE" --sass-source "$SASS_SOURCE" \
  --package-config "$PACKAGE_CONFIG" --destination "$PREPARED"

/usr/bin/env -i GOROOT="$GOROOT" GOMODCACHE="$GOMODCACHE" GOCACHE="$GOCACHE" \
  TMPDIR="$TMPDIR" GOPROXY=off GOSUMDB=off GOTOOLCHAIN=local GOWORK=off \
  GOOS=linux GOARCH=amd64 CGO_ENABLED=0 \
  "$GO" run "$LEAF/native/esbuild/instrument.go" \
  "$PREPARED/esbuild" "$PREPARED/source-bindings.json"

"$PYTHON" -I "$LEAF/native/sass/prepare.py" \
  "$PREPARED/sass" "$PREPARED/source-bindings.json"

/usr/bin/env -i GOROOT="$GOROOT" GOMODCACHE="$GOMODCACHE" GOCACHE="$GOCACHE" \
  TMPDIR="$TMPDIR" GOPROXY=off GOSUMDB=off GOTOOLCHAIN=local GOWORK=off \
  GOOS=linux GOARCH=amd64 CGO_ENABLED=0 \
  "$GO" -C "$PREPARED/esbuild" build -mod=readonly -trimpath \
  -o "$PREPARED/esbuild-observe" ./cmd/regen-assets
```

The source extractor validates the complete archive graph before creating a tree. Receipts bind the raw archive and every regular file, directory and exact relative link target. Safe in-tree dangling build-output links remain links; no target bytes are invented. Hardlinks, special files, escaping/cyclic links, missing intermediate components and members beneath link parents reject. Snapshot ownership is the current user; privilege bits reject, file/directory modes are masked with `0755`, and snapshot roots are `0700`. Enumeration failures reject rather than hiding unreadable populations. The preparer rederives both receipts from their original archives and verifies complete original and copied trees without following links. Grammar inputs and adapter/patch destinations must have nonsymlink ancestors and leaves.

This is stable, owner-controlled source custody, not protection from a compromised same-UID process changing files between checks and opens. The preparation receipt is `regen.asset-source-preparation/2`; historical `/1` receipts are not reinterpreted. Source links do not become admissible runtime members: ordinary runtime registration still requires canonical nonsymlink exact-byte inputs.

Capture both patch tools' exact JSON stdout, source-preparation JSON, exact build invocation/environment and real compiler observations. Only fresh disposable copies are instrumented; never reuse the partially modified before-repair subject. The esbuild instrumenter opens exactly the selected, digest-bound grammar-source population and requires its native observation hooks. It does not scan all parser-directory implementation files, skip arbitrary unbound required sources, instrument TS/JSX, or weaken hashes. The separately bound complete original compiler implementation closure still includes upstream implementation files; grammar admission and compilation-source custody are distinct. Source preparation checks every selected grammar-source binding and the complete immutable original Sass production package; it derives a separate package config pointing Sass to the patched copy. It does not resolve dependencies or change custody inputs.

The full VM/JIT Sass worker's fixed argv is:

```text
ABSOLUTE_DART_EXECUTABLE --packages=ABSOLUTE_PREPARED_PACKAGE_CONFIG ABSOLUTE_PREPARED_SASS_ADAPTER_MAIN_DART
```

These denote required concrete registration paths, not executable literals. The corresponding concrete paths are `$DART`, `$PREPARED/package_config.json`, and `$PREPARED/sass-adapter/main.dart`. Do not build this `dart:mirrors` extractor as AOT, claim an official stock snapshot identity, or add a stock-snapshot fallback. Bind the actual interpreter/compiler/platform/SDK bytes, every locked package and patched Sass/adapter source file, package config, build receipts, binary and fixed argv. The full Dart production lock closure is required even where the production package's build/test tooling creates transitive dependencies; a production package's metadata is not permission to import ambient packages.

### Optional kernel/JIT subject, not an assumed solution

The supplied SDK is Dart 3.13.7, revision `416e33b0ffaef062a60ec966bb8c82ed2b83f128`. Its [exact `CompileKernelSnapshotCommand`](https://github.com/dart-lang/sdk/blob/416e33b0ffaef062a60ec966bb8c82ed2b83f128/pkg/dartdev/lib/src/commands/compile.dart) implements `--packages`, `--depfile`, `--link-platform` and `--embed-sources`; its JIT-snapshot command runs the program once to train the snapshot. The supplied [`dart:mirrors` library](https://github.com/dart-lang/sdk/blob/416e33b0ffaef062a60ec966bb8c82ed2b83f128/sdk/lib/mirrors/mirrors.dart) documents VM-only support. This supports evaluating a kernel loaded by the full VM, not asserting that mirrors or this instrumented adapter has already worked from that kernel.

Build the kernel from a fresh, immutable source tree:

```sh
"$DART" compile kernel --packages="$PREPARED/package_config.json" \
  --depfile="$PREPARED/sass-observe.d" --link-platform --embed-sources \
  -o "$PREPARED/sass-observe.dill" "$PREPARED/sass-adapter/main.dart"
```

A candidate fixed runtime argv is `--disable-dart-dev ABSOLUTE_SASS_OBSERVE_DILL`, using the full registered `$DART` executable, not `dartaotruntime`. The [same SDK VM dispatcher](https://github.com/dart-lang/sdk/blob/416e33b0ffaef062a60ec966bb8c82ed2b83f128/runtime/bin/main_options.cc) handles `--disable-dart-dev`; its [VM loader](https://github.com/dart-lang/sdk/blob/416e33b0ffaef062a60ec966bb8c82ed2b83f128/runtime/bin/main_impl.cc) distinguishes JIT/kernel and AOT loading. Bind the exact resulting kernel, depfile, actual compiler/platform/runtime bytes and original-to-patched source/package/build receipts. Observe actual runtime opens and execute the genuine mirrors/scanner/failure-prefix/resource/cancellation scenarios before reducing the runtime-read closure. Embedded sources are source-carrying data and require disclosure. Do not erase source/toolchain provenance or the immutable production dependency receipt. The parent separately reported a successful SDK 3.13.7 kernel compile with embedded sources, direct valid-SCSS transformation and invalid-SCSS prefix observations, and one successful valid-SCSS run under a 256 MiB address-space limit. These bounded observations establish feasibility for those cases only, not the complete runtime-open closure, immutable loaded bytes, the repaired retention subject, or full sandbox/grammar/target qualification. The SDK launcher and its separate full `dartvm` executable must both be accounted for where actually loaded. A training JIT snapshot would also need an explicitly bounded genuine worker training input; it is not a no-execution alternative.

For a kernel subject whose optimizing compiler exceeds the selected memory
envelope, the same SDK exposes a baseline-JIT alternative:
`--disable-dart-dev --no-background-compilation --optimization_counter_threshold=-1 ABSOLUTE_SASS_OBSERVE_DILL`.
It retains the full VM and `dart:mirrors`, but disables optimizing/background
compilation; it is not AOT, a stock snapshot or a reduced Sass grammar. The
tradeoff is execution speed. Select these exact arguments before qualification
and bind a distinct registration/runtime identity. Keep the original failure
and exercise the complete selected population under unchanged AS/DATA limits;
a small successful transform is not sufficient qualification.

The Sass worker emits its unchanged JSON result through direct 16 KiB UTF8
chunks. It does not allocate a whole JSON string and then another whole UTF8
output beside the retained native inventory. Native observation counts, host
output bounds and the complete result population are unchanged. Chunked
serialization reduces that avoidable peak; it is not an aggregate VM/RSS bound.


`NativeEngine::new(family, registrations, expected_identity)` takes only the existing `regen_build::executable::Registration` records, never a private registration/member/trust schema. CSS/JS uses one esbuild registration; Sass uses the ordered pair `[Dart Sass, esbuild CSS/JS]`. The engine runtime identity is SHA-256 of `serde_json::to_vec(&registrations)` for that exact ordered array. Both environment registration files used by the tests are ordinary single Registration JSON objects. `Engine::start` opens one invocation-owned shared `RawInvocation` over the predetermined workers; its complete union of member paths is opened/hashed once and held across original-resource, fragment and generated-output calls. Fixed executable/argv, target/isolation, bounded process-tree termination and nonblocking pipe lifetime are enforced by the existing shared target backend; the leaf has no Command/thread/kill/registration implementation.

These are required `regen.local-executable/2` registrations, admitted by the shared host's crate-owned registration schema and decoder, not a leaf compatibility path. Each record must explicitly include `address_space_bytes`: Linux (`linux-landlock-seccomp/2`) and macOS (`macos-seatbelt/2`) require a positive integer at least the selected `Limits.memory_bytes` and at most 8 GiB (8,589,934,592 bytes). Windows (`windows-job-trusted/1`) requires explicit `null`; a missing key rejects on every target. The registered bound is part of the shared `regen.execution-closure/2` identity and, through ordinary Registration serialization, the engine's ordered-array identity. Changing it requires rebinding the exact selected runtime closure; no runtime detection or automatic relaxation is performed.

Linux installs that exact bound as `RLIMIT_AS` and the effective `Limits.memory_bytes` as `RLIMIT_DATA`, a **private writable data limit**, not a total/shared/file-mapping/aggregate RSS bound. macOS installs the registered address-space bound without claiming a separate data cap. Windows retains the actual Job committed-memory bound, with no reserved virtual-address enforcement claim. The Linux settings here are 2 GiB AS for Go/esbuild and 256 MiB AS for Dart Sass with 256 MiB effective memory; the earlier 256 MiB Go startup failures remain adverse observations, not grammar rejection or permission to relax a registration.

Runtime environment is cleared and ordinary registration gates remain authoritative. No PATH/shell discovery, install, retry or parser fallback exists. Opened member hashes are **observed custody**, not proof of immutable actual loaded bytes: the shared `LOAD_LIMITATION` is retained verbatim in `parser-observations.execution.custody`, together with actual opened members/effective limits/isolation and ordered registration hashes. Every raw call carries actual bounded input/output identities, root/EOF/termination facts and disposition details. Failed transport keeps captured partial stdout/stderr; nonzero/invalid-response worker bytes and any successful-worker stderr remain losslessly in `execution.retained_responses` with their actual retention reason. Main's immutable-custody, loaded-runtime, process-tree/pipe, memory, filesystem/network and actual-platform scenarios remain required; successful source authoring proves none of them.

Every `execution.processes` record requires typed `address_space_bytes` and `native_memory_control`, emitted directly by the shared native host. Mechanisms are exactly `linux-rlimit-as-and-private-data/1`, `macos-rlimit-as/1`, or `windows-job-committed/1`; Windows address space is `null`. These identify the selected/installed mechanism, never measured memory use or RSS proof. A pre-launch failure does not prove that a mechanism was installed; preserve the host's launch-failure evidence rather than synthesizing a successful process observation. The exact result schema is `contracts/result.schema.json`; consumers must bind its current bytes, not a stale digest.

### Invocation-wide retained-data admission

The native session owns one cumulative requested-payload allowance of `memory_bytes / 2` across **all** entries, resources, Sass dependency-fragment CSS parses and generated-output parses. It admits its fixed session storage, exact request serialization, raw-response capacities, decoded results, recursive CSS/range buffers, replacement owner/kind strings and vector-reallocation destinations before allocating them. A raw call reserves `2 * (stdout_max + stderr_max) + 65536`: old and new heap destinations may coexist while the shared bounded pipe vectors grow, and the shared pipe loop also holds a fixed 65,536-byte scratch buffer. Each stream maximum is constrained by the remaining session allowance as well as its ordinary per-stream/output/stderr limits. Captured raw bytes, including shared rejected-transport partials, are covered by that same reservation. Consumed allowance is **not refunded**, even when temporary buffers are dropped; this intentionally conservative policy can reject a later call before actual live payload reaches the configured maximum.

Native-result decoding first scans borrowed wire slices using a fixed delimiter stack and the existing closed typed shape; it rejects malformed/duplicate/unknown/missing fields, invalid scalar escapes and over-limit populations without a JSON DOM or heap-backed escape/nesting scratch. A counting pass sums actual decoded UTF8 string lengths and exact element counts times Rust `size_of::<T>()`, including nested paths/encodings, before admitting the complete result. Only then does the materializing pass use `try_reserve_exact` for those strings and arrays. Encoded output also reserves a later decoded-output workspace: UTF8 hex uses at most one decoded byte per two encoded characters; UTF16 hex uses at most three UTF8 bytes per four encoded characters, so its complete encoded wire-string length is a conservative byte bound, not an empirical amplification factor. Text decoding uses one exact output buffer, with no intermediate UTF16/hex collections.

The provider separately pre-admits source payload and typed capture-container slots under `memory_bytes / 16`, retaining its existing stricter source-byte ceiling. The shared host independently admits its call-observation metadata under `memory_bytes / 16`. Evidence serialization uses an independent protected workspace of at most `memory_bytes / 8`: count first, then allocate exactly, retaining cancellation/grace and stream/report bounds. Successful stderr retention moves only stderr, with empty retained stdout; genuine rejected-response stdout remains available. Native postprocessing failure latches the original typed Error and preserves detached recursive decoded prefixes through the existing report `results` array. No later `evaluate` can launch another worker after that latch. `EngineSession::failure` and `retained_results` are required source APIs; the shipped native session implements both explicitly, with no compatibility defaults, new wire schema, registry or trust protocol.

Invocation/report policy and source-population state are borrowed views over the existing context, declarations, captured byte vectors and native results. Evaluation, rejection, output-unit and disposition paths share these views without a copied population or a second owning buffer; incomplete input/resource/result lengths on failure remain distinct. Required failure/prefix APIs, original typed error identity and finite failure grace are unchanged.

These are requested Rust payload/capacity bounds, not an allocator-header, allocator-bin, total host RSS or native-worker/JIT RSS guarantee. Custody storage, general report/inventory processing, OS/runtime overhead, hostile CPU/allocator behavior and each native confinement target still require their own maintained qualification. Failure-only delivery can itself hit its finite time or byte/storage bounds; this cannot turn the original disposition/code/location/phase into a different failure or authorize primary/support output.


## Configuration and outputs

Transform binds `contracts/config.schema.json` as configuration schema `regen.assets-config/1`, version `1.0.0`, with its exact bytes supplied as a Schema resource. Ordinary Parse/Index/Compare instead bind the exact common schema and frozen ParseConfig/ExtractConfig/CompareConfig: strict/scalar-exact/no-frontmatter/no-lossless-source parse; selected universes plus `include_unexecuted_branches:true`/`malformed_intervals:"retain_unknown"` extraction; actual bound equivalence/expected-relation comparison. Their asset file/path/closure decisions live in a digest-bound Data resource with role `asset-policy`, profiled by the asset config schema. Its **exact logical ID** is `policy_logical_id(selected_adapter_id)`, exported by `regen_assets::provider`: `asset-policy-` + lowercase SHA-256 of the exact adapter ID UTF8 bytes + `.json`. This is not adapter-ID-as-path: every valid identifier, including colons, slashes, reserved device spellings and maximum-length IDs, remains selectable without imposing filename restrictions or case folding. Exactly one policy may match that selector; other adapters' independently scoped policies may coexist in the same ordinary closure. There is no unscoped compatibility alias. Supply the common schema and exact `contracts/result.schema.json` (`regen.assets-result/1`, `1.0.0`) offline. Every asset operation descriptor binds that closed result schema; common UnitRef/OutputInventory/DimensionResult/Provenance definitions remain authoritative. Native transforms additionally require the exact bytes of `contracts/source-loss.json`, role `loss-policy`, named by `loss_policy`. Nullable keys are required, not omitted defaults. `conformance/css-config.json` and `conformance/opaque-config.json` are reusable transform/asset-policy payloads whose artifact/declaration IDs the caller binds normally.

Every source appears exactly once in `files`, in input order, with a safe portable path, exact stage owner, explicit output decision, dependencies and notice associations. Every supplied import/partial appears exactly once in `resources`, with explicit syntax **and mode**, logical path, aliases and exact request-to-target edges. Script/module is never inferred for a JS resource. The same ASCII-case collision rule covers source/output/resource canonical paths and aliases while preserving the parser's exact strings. A canonical resource alias equal to its own exact path is redundant; another resource's canonical path, a source path or case-only ambiguity is not. Byte comparison may compare two distinct artifact occurrences at the same logical path without merging their ownership. Traversal, reserved device names, trailing dots/spaces, duplicate/ambiguous aliases, missing/extra edges and cycles reject. No import resolution scans a filesystem or network. Sass resolves only the explicitly supplied manifest and approved built-in modules. CSS fragment/data URLs do not grant JavaScript data-module imports. Generated CSS requests are reconciled with the same authorized closure.

Logical paths and artifact IDs are separate namespaces: for example, resource logical path `theme/_unused.scss` may bind artifact ID `source-resource-0`. Parser observations retain the exact logical path; every source-unit Span and inventory artifact binds the valid actual artifact ID and digest. Do not sanitize a path into an artifact identity or relax core ID rules. Unsafe, duplicate or ASCII-case-colliding supplied resource paths are `InvalidInput`; a genuinely absent supplied source resource remains `DependencyIncomplete`.

Declare reports before invocation:

| Selection | Required report roles |
| --- | --- |
| opaque transform | `asset-inventory`, `source-units`, `dispositions`, `output-units`, `disclosures`, `provenance`, `output-inventory` |
| opaque report-bearing parse/index | `asset-inventory`, `source-units`, `output-inventory` |
| opaque compare | `asset-inventory`, `source-units`, `comparison`, `output-inventory` |
| native zero-ordinary-output Parse | report-only host evidence: `source-units`, `parser-observations`, `disclosures` |
| native report-bearing parse/index | `asset-inventory`, `source-units`, `parser-observations`, `disclosures`, `output-inventory` |
| native compare | `asset-inventory`, `source-units`, `parser-observations`, `disclosures`, `comparison`, `output-inventory` |
| native transform | opaque-transform report set plus `parser-observations` |

A single-input Index may additionally declare `empty-inventories`. It emits the exact `regen_core::EMPTY_INVENTORIES_SCHEMA_BYTES` document shape: actual input ArtifactRef, actual ExtractConfig artifact, and the actual zero domain/branch universes with their own version. No synthetic branch root substitutes for an empty universe. Native syntax/typed-value/source/lexical roots remain owned; path/grammar metadata create genuine domain obligations. Branch units arise only from genuine native events. The ordinary assurance consumer always declares the empty report for its per-artifact extractors, including branchless and empty inputs. An interrupted/rejected extraction cannot attest a successful zero.

Non-validation Parse/Index/Compare declare and complete `output-inventory` even though its primary/support `entries` are empty: Report artifacts do not belong in that array. An opaque zero-ordinary-output Parse is reportless. Reports use `application/json` and the exact `regen.assets-result/1` profile; the ordinary host admits their bodies through that exact result schema. Only primary/support products need independent grammar validation, not a second JSON-profile/parser wrapper for schema-admitted reports. Advertise the actual report media/profile and bind report-bearing expected outputs rather than accidentally selecting zero-output validation.

Declare every primary output and optional `InverseSupport` output by the exact config ID. Undeclared/unclaimed ordinary outputs reject. Ordinary zero-output Parse uses only exact Report-kind declarations already bound in the node's resource closure; the shared host routes ended schema-admitted reports to separate evidence, never parser primary/support outputs. Success and rejection retain available genuine parser/lifecycle evidence. On failure, the held-data parser-observations report is drained **before** source rereads under an independent evidence-only grace of `min(cancel_grace_ms, kill_grace_ms)` measured from failure. This retains normal report/stream/output/memory byte limits and permits no native calls or primary/support writes. Original Cancelled/Timeout additionally forbids source rereads; its source census is explicitly unknown/incomplete metadata and its source-derived report disclosure remains unknown extent. No NeverCancel gate is used. Expired grace, report exhaustion or sink errors can prevent completed delivery; `asset_evidence_delivery` records both errors while preserving the original disposition. No incomplete report is accepted evidence, and private staging never grants installation. Last accepted generation protection/atomic installation remain the host's responsibility.

`output-inventory` is the ordinary `regen.outputs/1` contract: actual request/inverse mode, ordered primary/support entries matching emitted stream order, actual artifact identities and disclosure fields. `asset-inventory` is additional typed path/ownership metadata, never its replacement. Dispositions are exact per-unit ordinary rows; source representation loss does not imply semantic/runtime preservation or a C-wide authorization for all rows. Provenance uses the ordinary request/operation edge contract and binds actual sources/destinations with unknown pointers, not invented JSON roots. Notice resources are digest-checked, associated by source notice ID, and require exactly one separately declared opaque-copy owner; association or metadata admission does not distribute a notice. Require the final host inventory to join source notice identity to actual copied output bytes/path. Legal comments remain inline.

An exact opaque copy's SourceBytes root is `passthrough` to its actual output root; checked path/grammar/closure obligations have their own policy-bound records. Never replace these distinct meanings with a blanket disposition expectation. Regression reconciliation compares the provider's ordered primary/support entries against the independent real staging inventory, including exact output metadata and copied bytes.

Consumed/excluded disposition policy Bindings identify the **actual supplied artifact ID, version and digest**, not a synthetic policy name or the resource-closure digest. Supply the forward configuration itself as a Data resource and select its ID in `equivalence.allowed_losses` for checked path/grammar/resource metadata; select the actual loss resource ID for source-representation exclusions. A closure hash cannot be its own digest-bound policy artifact. Selection alone is not independent per-unit loss authorization and never proves preservation. Provenance emits an actual unit-bearing output location for every genuine output unit. Derived inputs remain explicitly unknown source correspondence; the unit's known output ownership does not invent a source mapping. Opaque copy attaches its real output root to the actual copied input, not to an unused resource.

## Source and assurance boundaries

The esbuild source patch records real lexer/production ranges and takes original JS statement/name/scope/import snapshots before destructive visitation. A native AST starting location is not invented into a complete span. Original dynamic string imports are observed before dead-code pruning. Reflection order and map keys are deterministic; scope parent edges use the enclosing native child occurrence rather than cyclic pointer walking. Native CSS unknown at-rule bodies are copied as exact original consumed token extents by the genuine printer, and opaque rules cannot be merged/deduplicated. Valid unsupported-rule warnings are not indiscriminately converted to grammar errors; actual CSS recovery/error IDs reject. Non-UTF8 declared encoding can be indexed but is outside the explicit UTF8 transform policy.

CSS `program_branches` are static application-control occurrences selected
from the original native AST, including selector rules/complex selectors and
the classifier's conditional at-rule structures. They are not observed browser
executions or runtime path coverage, and not every CSS AST node is a branch.
A selector-bearing stylesheet is therefore not a zero-branch fixture merely
because it has no `@media`. Genuine empty CSS remains a separate zero-universe
case requiring its exact artifact/configuration-bound empty-inventory evidence.

Sass patches the exact selected parser/scanner sources and the exact production string-scanner dependency in the disposable copy, binding their original bytes before inserting hooks. Real parser methods emit enter/return/throw observations; scanner operations emit enter/leave/success/failure and before/after UTF16 locations. Successful prefixes and backtracking are retained even when no AST is returned. Original AST/mirrors observations are additional, not substitutes for grammar hooks. Spanless observations retain the current explicit source owner, independently of their null location; no Rust entry-source reassignment occurs. Every supplied source is parsed, including unexecuted module/branch bodies. CSS decoding of parser-classified value/import fragments uses the selected genuine CSS parser, not a regex substitute. Impure evaluation functions are denied in the instrumented compiler without removing their source grammar. Complete finite grammar/transition witnessing is still required: mirrors, function lists, token enums and parser success alone prove neither grammar coverage nor a semantic oracle.

A separate full-byte lexical ledger owns original BOM, Unicode scalars, combining sequences, escapes, whitespace, CRLF and terminal trivia exactly once. Genuine scanner/production observations may overlap/backtrack and remain separately inspectable; they are not a second disjoint lexical denominator. Native sources have owned Syntax/TypedValues roots and a zero-length lexical root for empty input. Half-open ranges bind actual source bytes/digests and are checked at UTF8 boundaries. `UnitRef.span` remains a direct optional Span. Output/provenance/disclosure Selectors use required nullable `json_pointer:null`; empty string and slash are only genuine JSON root/empty-member pointers.

Observation transport preserves valid language data that closed control strings cannot carry. `text` is ordinary scalar text without NUL; `utf8-bytes-hex` is lowercase two-digit hexadecimal per byte; `utf16-code-units-hex` is lowercase four-digit hexadecimal per UTF16 code unit, including NUL and unpaired surrogate units. Event values and every path component carry explicit encoding tags; imports, output and generated CSS fragments have their own tags. Encoded path components remain paired with their tags in the source-unit path. JS native string-code-unit observations preserve original unit values. Raw output is decoded only at the actual byte-output boundary. Unsupported external request identities do not alias their hex spelling to an admitted portable resource; intrinsic CSS data/fragment URLs remain language data. Report/diagnostic/source-derived encodings are disclosed as unknown-extent representations, not source-free evidence.

Native diagnostics use an unambiguous whole-message prefix: `utf16hex:` for Dart messages and `utf8hex:` for Go messages. Decoding is once at that declared boundary, never by stripping arbitrary source substrings. Native raw rejected-response byte arrays are independently retained and disclosed.



The dimensions remain separate:

* Structural comparison is exact source or a fresh, explicitly correlated pinned normalizer relation. Different source modes do not compare equal merely because generated bytes match.
* CSS browser/visual and JavaScript runtime equivalence need a separately selected bounded oracle. This leaf does not decide arbitrary program equivalence or promote parsing to semantic pass.
* Host direct streaming byte comparison owns `HostByteRoundTrip`; neither copying nor a minifier's own comparator supplies that verdict.
* Optional raw source support is explicitly a full source-carrying codec (`regen.raw-source/1`), not evidence of output-only invertibility. An ordinary opaque-copy I can consume a separately authorized raw support artifact without original X; the host must bind that real I and independent C and exercise isolation. No inverse is automatically granted by the forward provider.
* Primary output can retain source literals/comments; unknown representation extent is disclosed rather than claiming source absence. Native observation/diagnostic reports contain source-derived AST/value data, are digest-bound and disclosed separately, and are not implicit inverse inputs or independent semantic oracles. Failed-operation disclosure remains unknown rather than inventing a reconstruction map.

## Runnable ordinary registry/assurance consumer

`examples/ordinary_host.rs` and `examples/ordinary_host/scenario.rs` use the existing `ProviderRegistry`, actual `AssetProvider`/`NativeEngine`, ordinary BuildPlan decoder and `assurance::evaluate_bound_observed`. They introduce no registry implementation, worker protocol, parser substitute, installer or source-discovery mechanism. A separate fresh instance of the **same** ordinary registry serves the standalone Compare plan because ordinary node policies must cover exactly that plan; it is not a parallel registration/trust system.

**Check it.** Build and run the ordinary-host consumer:

```sh
cargo build --locked -p regen-assets --features native --example assets_ordinary_host
"$CONSUMER" "$NEW_EXTERNAL_EVIDENCE_DIRECTORY" "$CONSUMER" \
  "$RUSTC_EXECUTABLE" "$EXACT_RUSTC_VERSION" \
  "$ESBUILD_REGISTRATION" "$SASS_REGISTRATION" \
  "$INDEPENDENT_EXPECTED_DIRECTORY" all
```

`CONSUMER` is the absolute path to the just-built first-party example executable. The package argument is independently streamed through `PackageIdentity::from_reader`, copied to external evidence with a fixed-buffer tee, and required to equal the observed running executable. Toolchain identity is streamed separately. Registration files are existing ordinary Registration2 objects; original bytes, normalized ordered runtime arrays, descriptors and embedded source receipts are retained. No whole executable is loaded merely to obtain its package identity. Native source/runtime/memory/report/cancellation limits are unchanged. The wrapper remains trusted in-process even when workers install their native process controls.

The evidence directory must be new, absolute and outside this source tree. The expected-artifact directory must also be external. The last argument may be one exact case name from `CASES` instead of `all`. No private machine paths, worker locations or organization data are embedded in public fixtures.

### Precommit the independent oracle before launching F

The caller must freeze the following expected files independently **before** execution. The consumer only reads them; it never obtains them by transforming its source, copying current F outputs, rerunning a minifier, or accepting a mismatching spelling. Its exact-byte oracle binds the complete ordered primary inventory, manifest, relation specification and policy in the plan before F. These small semantic specifications define the expected programs/documents; the pinned tool contract defines exact printer/minifier spelling. Where that spelling is uncertain, independently freeze the correct artifact first, not regenerate it to agree with this consumer's F.

| Expected file | Independently specified baseline |
| --- | --- |
| `opaque.bin` | Exact bytes `opaque`, NUL, `original`, byte `ff`, CRLF. No UTF8 assumption. |
| `opaque-empty.bin` | Zero bytes. |
| `css.css` | Minified CSS for `/* original */a { width: 6px; }` followed by CRLF; the ordinary comment need not survive the explicitly selected loss policy. |
| `css-empty.css` | The pinned esbuild printer's output for empty CSS. |
| `script.js` | Script `if(false){globalThis.unselected=99;}globalThis.answer=1+2;`, no bundling/target lowering/identifier minification; answer is 3 and the false branch contributes no output. |
| `module.js` | Module `import {value} from './dep.js';export const answer=value+3;`; preserve the explicit import, no bundling/inlining of `dep.js`. The separately bound module exports `value=2`. |
| `javascript-empty.js` | The pinned esbuild printer's output for an empty JS source, used in both explicit source modes. |
| `scss.css` | Compressed CSS `a` width 6px from `@use 'tokens'`, `tokens.$n=2`, multiplication by 3px, false `.unselected` branch. Exact pinned Sass printer bytes, not an esbuild rewrite of them. |
| `sass.css` | The same independently specified CSS from the exact indented Sass source in `source(case)`, with its own frozen artifact. |
| `sass-empty.css` | The pinned Sass compressed printer's output for empty SCSS/indented Sass. |

Every family has correct, empty, changed-value and replayed-policy counterparts. Script and both Sass syntaxes challenge a changed branch. Module/SCSS/Sass include actual missing-resource and postbinding changed-byte challenges; Sass additionally changes the correctly rebound variable resource from 2 to 3, which must fail the original 6px oracle. Malformed CSS, script, module, SCSS and indented Sass are actual grammar failures. JS resources and Sass partials include a separate unselected source that must remain a distinct original owner.

Every original input/import/partial/unselected resource gets its exact independent pre-F extraction context, source/lexical denominator and actual grammar validation. F still validates the complete declared resource closure. Generated CSS from Sass has a separate CSS provider and independently scoped output policy, backed by the real ordered Sass+esbuild engine so it can also validate the retained Sass resource grammar. It is never interpreted as the original Sass syntax or given the original source's `@use` dependencies.

The program retains each actual plan/config/schema/policy/resource/input/expected binding and byte body, original/registered evaluation policies, independent extraction/parser evidence, native process/custody/observation reports, accepted primary/report products, exact host assurance report, ordinary Compare plan/result and negative rejection bodies. The postbinding mutation is separately recorded, and original bound bytes are not overwritten. Exact report identities are indexed rather than turned into filenames. Unexpected rejection evidence is retained before the consumer returns failure.

Its authored invariants require independent reconciliation and exact expected-output pass/fail, while keeping structural preservation distinct, missing inverse and wrapper input isolation `unsupported`, and one-run determinism `not_run`. The actual standalone Compare operation additionally parses both operands and compares exact source bytes. It shares genuine grammar implementation with F and is not an independent runtime/visual semantic proof. No original-as-inverse substitution, fake branches, hidden unselected source or qualifier success is reported.

`tests/ordinary_host.rs` is an ignored end-to-end boundary runner, not a mock. Set `REGEN_ASSETS_ORDINARY_HOST`, `REGEN_ASSETS_ORDINARY_EVIDENCE`, `REGEN_ASSETS_RUSTC`, `REGEN_ASSETS_RUSTC_VERSION`, `REGEN_ASSETS_ESBUILD_REGISTRATION`, `REGEN_ASSETS_SASS_REGISTRATION` and `REGEN_ASSETS_EXPECTED_DIRECTORY`. It deliberately retains all external evidence and exercises every authored positive/negative case.


## Bounded upstream native fixtures

[`conformance/tests/upstream/manifest.json`](conformance/tests/upstream/manifest.json)
is an explicit offline selection, not an exhaustive specification campaign.
`tests/upstream_native.rs` exposes the existing-convention runner in
`conformance/tests/upstream.rs` as a normal Cargo integration target. It invokes
the actual `NativeEngine::new` → `Engine::start` → `evaluate` entrypoints and
requires native grammar observations as well as the independently expected
result. No alternative parser, reference-binary pass, mock engine or generated
candidate oracle is involved.

The upstream material is pinned, not carried.
[`conformance/tests/upstream/sources.json`](conformance/tests/upstream/sources.json)
records each source repository, exact revision, archive URL, size and SHA-256,
license and attribution; each `files.json` records the size and SHA-256 of
every file used; the [`NOTICE`](conformance/tests/upstream/NOTICE) states the
attributions. `python3 scripts/materialize_upstream.py --suite esbuild --suite sass-spec`
downloads the pinned archives, verifies them and writes the files into the
git-ignored `.regen-upstream/` directory at the repository root.
`tests/upstream_pins.rs` always runs and checks the pins.

| Upstream source | Pin/license and materialized notice | Required cases |
| --- | --- | --- |
| [esbuild 0.28.2 parser/printer tests](https://github.com/evanw/esbuild/tree/609683d892977362a0f99026cb74b96263d728a9/internal) | `609683d892977362a0f99026cb74b96263d728a9` (tag `v0.28.2`), MIT; `esbuild/LICENSE` | 12 CSS escapes/identifiers/hash/function/string/at-keyword/dimension cases, 12 JavaScript script-mode expression/directive/statement/sloppy-syntax cases |
| [sass-spec](https://github.com/sass/sass-spec/tree/1e2e5ddafe02d81dfc589d15c5218478672892fd/spec) | `1e2e5ddafe02d81dfc589d15c5218478672892fd`, MIT; `sass-spec/LICENSE` | 4 SCSS variable normalization cases; 7 indented Sass cases: 5 successful indentation/semicolon cases and 2 syntax rejections |

The esbuild JSON names each original upstream `expectPrinted` statement by
its one-based source line and binds the complete source file, the statement,
its decoded input and its independent expected output by SHA-256; it holds
none of their text. The test reads the statement from the materialized source
file and decodes the pair. The three Sass HRX files are original complete
archives with SHA-256 bindings, not reconstructed syntax examples, materialized
unchanged. Every member case in these selected archives is listed with reason
and expected disposition.
The small HRX container reader removes only HRX's specified separator LF; it
does not parse Sass. Expected successful CSS comes directly from `output.css`.
Exactly one final fixture LF is removed for comparison to the existing
`compileStringToResult` string API (the fixture is a CLI/file-writer oracle);
no other whitespace or content is normalized. Error cases require genuine
`InvalidInput` plus native observations, not exact CLI diagnostic formatting.

The selected profile is **expanded output**, `transform=true`, `minify=false`,
ESNext/default format, no bundling, target lowering, identifier minification,
ambient imports or custom host functions. This intentionally does not establish
minification, JavaScript modules/JSX/TypeScript, browser execution, module
resolution, Sass imports/modules, effectful builtins, diagnostic text/locations,
or any unselected upstream population. Each selected case is required; there
are no skip-as-success exclusions.

### Real native prerequisites and execution

Ordinary offline source tests do not acquire or build engines. Deliberately
ignored native tests require the same concrete registrations as `tests/native.rs`:

- `REGEN_ASSETS_ESBUILD_REGISTRATION`: an ordinary single
  `regen.local-executable/2` JSON registration for the genuine instrumented
  esbuild worker built from the pinned source above.
- `REGEN_ASSETS_SASS_REGISTRATION`: an ordinary single registration for the
  genuine full Dart VM/JIT Sass worker, Dart Sass **1.106.1**
  (`811ecc67bc5ed16d410d76e8bde343d9770f08c0`), with exact SDK/package/config,
  source, adapter, fixed-argv and host-isolation custody described in
  [native preparation](#prepare-the-native-workers).
  Sass requires the ordered pair `[Sass, esbuild]`; a stock Sass snapshot or
  AOT build of the mirrors worker is not a substitute.

Both use shared registration admission and SHA-256 of the exact serialized
ordered registration array. Missing/invalid registrations or unavailable real
workers fail the explicitly invoked test; no PATH discovery, network, retry or
mock fallback exists. Registration files and machine-specific worker custody
remain host inputs, not checked-in public fixture data.

Two further ignored tests need only the materialized material, no worker:
every selected esbuild statement is at its pinned line and decodes to its
bound pair, and every selected Sass member is in its pinned archive.

```sh
python3 scripts/materialize_upstream.py --suite esbuild --suite sass-spec
cargo +1.100.0 test --locked --offline -p regen-assets --features native \
  --test upstream_native pinned -- --ignored
```

From the repository root, after the material is materialized and those genuine
workers and dependencies exist:

```sh
REGEN_ASSETS_ESBUILD_REGISTRATION="$ESBUILD_REGISTRATION" \
  cargo +1.100.0 test --locked --offline -p regen-assets --features native \
  --test upstream_native esbuild_upstream -- --ignored --test-threads=1
REGEN_ASSETS_ESBUILD_REGISTRATION="$ESBUILD_REGISTRATION" \
REGEN_ASSETS_SASS_REGISTRATION="$SASS_REGISTRATION" \
  cargo +1.100.0 test --locked --offline -p regen-assets --features native \
  --test upstream_native sass_spec -- --ignored --test-threads=1
```

All 35 cases compare a registered native worker with pinned independent expectations. They cover the selected inputs, not the whole grammar.
HTML/Tera selections are documented in
[`regen-render`](../../crates/regen-render/README.md#bounded-upstream-conformance-regressions);
format selections are indexed in [format profiles](../../docs/agents/formats.md).

## Consumer regressions and qualification

`tests/inventory.rs` exercises arbitrary bytes, exact lexical ownership, empty native roots, malformed UTF8, cancellation, direct nullable Span locations and encoded code-unit paths. `tests/provider.rs` invokes the real AssetProvider through ordinary frozen operation configs and the real bounded StagingSink, checking primary/support inventory order, byte identity, dispositions, provenance, parser zero-output behavior, comparator results and portable collisions. Its deliberately ignored native scenarios cover post-parse missing dependencies, separate-resource rejection, later-entry prefixes and empty-entry Sass resource failure. These are consumer/staging scenarios, not a substitute for the complete registered ordinary-assurance experiment. `tests/native.rs` uses only actual explicit native registrations, no fake parser or skip-as-success path. Its ignored tests require deliberate parent invocation and cover original dead branches/scopes, actual JS token transitions, Sass scanner/production failure prefixes, spanless resource ownership, regex/template rescans, legal comments, exact opaque CSS, valid warning syntax, imports, source modes, Sass records/modules/indentation, lossless control data and pure-effect denial. `conformance/grammar-seeds.json` supplies authored source seeds, not a completeness verdict.

Ordinary fixtures bind actual resource-closure hashes, distinct logical paths/artifact IDs, exact report profiles and explicit report-bearing output expectations. A transparent diagnostic recorder forwards every call to the real bounded StagingSink and retains only its last admitted code/phase/message; failure assertions include that bounded diagnostic and any staging-finalization error instead of hiding an early setup failure behind a later missing-report assertion. Completed callbacks must finish every declared report. These source regressions do not substitute mocks for registered workers or turn staging observations into independent assurance qualification.

Source-only unit regressions additionally cover exact typed/counting admission at the last byte, cumulative decoded-result exhaustion, escaped/duplicate keys, malformed Unicode, exact request serialization, moving vector destinations, single-buffer text decoding, source/result capture slots, typed error identity and stderr-only retention. The ignored genuine-worker aggregate regression holds earlier results, exhausts invocation allowance and checks that another evaluation leaves the actual process/raw evidence unchanged. The pinned Go observation producer uses the actual upstream `logger.Source.PrettyPaths.Rel` API, initialized from the admitted request path; `KeyPath` is not repurposed as a disclosed source identity.


**Check it.** Exercise the provider with the registered workers:

```sh
cargo test --offline -p regen-assets
REGEN_ASSETS_ESBUILD_REGISTRATION="$ESBUILD_REGISTRATION" \
REGEN_ASSETS_SASS_REGISTRATION="$SASS_REGISTRATION" \
  cargo test --offline -p regen-assets --features native --test native -- --include-ignored --test-threads=1
REGEN_ASSETS_ESBUILD_REGISTRATION="$ESBUILD_REGISTRATION" \
REGEN_ASSETS_SASS_REGISTRATION="$SASS_REGISTRATION" \
  cargo test --offline -p regen-assets --features native --test provider -- --include-ignored --test-threads=1
```

Separate formal qualification, when requested, uses the independently selected finite witness contract. `conformance/obligations.json` preserves every family × operation × six universes × nine case classes, actual node/token/alternative/context/transition census, mutation/resource/limits/chunks/inverse isolation, explicit nonapplicability and separate per-target results. The local regressions cover only their selected inputs. Expected classifications/oracles must be prebound independently, never taken from F's output.

## Explicit native control-stylesheet admission

With `native` enabled, `regen_assets::native::control_css::admit` is a separate
callable policy for a future native stylesheet publisher. It does not change
ordinary asset configuration, generic CSS parsing, transform behavior, common
contracts, or ABI. Select a CSS `NativeEngine` with the existing ordinary
registration and its exact ordered registration identity. The worker must be
freshly prepared/instrumented from the selected pinned source closure; an old
worker or absent observation helper fails closed, including for an empty sheet.

```rust,ignore
use regen_assets::native::control_css::{
    admit, AdmissionEvidence, Resource, ResourceKind, DependencyDeclaration, DependencyKind,
};
// engine: the real registered NativeEngine, selected with Language::Css.
// resources: borrowed immutable Resource values with id/path/kind/MIME,
// bytes/byte_length/sha256, including every stylesheet/font/image alternative.
// roots: ordered explicit stylesheet IDs.
// dependencies: exact DependencyDeclaration { from, request, to, kind } entries.
let mut evidence = AdmissionEvidence::default();
let styles = match admit(&engine, &resources, &roots, &dependencies, &limits, &cancel, &mut evidence) {
    Ok(styles) => styles,
    Err(error) => {
        // The unchanged primary Error carries disposition/code/message/offset/phase.
        // Inspect evidence.native_results, evidence.execution and the separate
        // evidence.evidence_error here before propagating the primary error.
        return Err(error);
    }
};
for edge in styles.dependencies() {
    // edge.from/to carry the original byte identities. The request and native
    // half-open UTF8 byte span are parser observations, not text matches.
    // import_rule identifies the exact source rule including layer/supports/media.
}
for face in styles.font_faces() {
    // Per-stylesheet occurrence, family, normal/italic/oblique style, integer
    // weight/stretch, and exact full original @font-face source range.
}
```

`ResourceKind` selects parameter-free `text/css`, `font/woff`, `font/woff2`,
`image/png`, `image/jpeg`, or `image/webp`; charset is not part of resource
identity. The API checks the supplied SHA-256 and byte length over the borrowed
bytes. It does not transform/rewrite those bytes or copy the resource bodies.
Resources must have unique IDs and portable case-noncolliding paths, using the
same native package path policy as ordinary resources. Exact case-sensitive
resolution must find an explicitly supplied resource; no filesystem, URL fetch,
alias registry, fallback worker, shell, server or browser CSSOM is consulted.

The explicitly selected worker mode/profile is
`trusted-control-stylesheet/1`. Instrumentation traverses the actual original
pinned CSS AST before parser visitation can discard inactive material. Existing
bounded native events now include `control-css/dependency`, `import-rule`,
`font-face`, and a mandatory `complete` observation. The result schema describes
their shapes; a schema-valid event is **not** an admitted policy result.
Imports preserve an exact original whole-rule range, so condition/layer/supports
spelling remains available without a second parser or lossy normalization.
All URL import records, including candidates in inactive rules/custom
properties, must be represented. Every actual face has all finite source
alternatives observed and declared. The whole exact face range retains other
descriptors for independent browser CSSOM reconciliation.

The selected control profile rejects every parser warning/error (including
recovery), opaque/unknown at-rules, bad declarations, missing observation seams,
undeclared or missing candidates, role mismatch, unused declarations, cycles,
and supplied resources outside the roots' complete closure. URL policy rejects
external/protocol-relative/absolute URLs, root escapes, percent encoding, CSS
escape spelling in resource requests, query/fragment/data URLs, control/space/
backslash/duplicate-separator aliases and nonportable resolved paths. Ordinary
relative `./` and nonescaping `../` are resolved within the same resource set.
Whitespace around a quoted `url()` argument is supported. Control-mode
instrumentation retains the genuine original lexer string token's extent,
including quotes and escapes, rather than the preceding whitespace token or a
length reconstructed from decoded text. Generic-mode native ranges are unchanged.

Font faces require a single string/identifier family (128 UTF8 bytes), a single
normal/italic/oblique style, integer weight 1..1000, and integer percentage
stretch 50..200 (normal defaults are 400/100). Weight keywords normal/bold are
observed as 400/700. A face's `src` must be a finite comma-separated sequence of
explicit `url()` alternatives with optional `format(woff|woff2)` hints.
`local()`, `tech()`, variable ranges, unknown descriptors and unsupported source
alternatives are explicit errors. Dynamic/ambient resource functions (`var`,
`env`, `attr`, `image`, `image-set`, `src`, `paint`, `element` and their selected
vendor forms) are unsupported, not omitted. This is a deliberately narrow
control policy, **not** a restriction on arbitrary ordinary asset CSS.

Population ceilings are the smaller selected existing limits and 1024 resources,
4096 actual/declaration edges, 256 roots and 256 faces; paths/requests/IDs are
bounded to 512 UTF8 bytes. Aggregate source bytes and observation units are
bounded. Traversal/token depth is additionally capped at 256. Typed metadata
uses pre-admitted cumulative `memory_bytes/8` storage, native parsing reuses the
existing invocation retention/custody/stream ceilings, and bounded execution
evidence uses the existing `memory_bytes/8` drain. Cancellation, source
validation, closure traversal and the total wall deadline are checked.

`AdmittedStylesheets` has private state and no `Deserialize` or public
constructor. Read-only accessors expose original resources/root order,
`engine_identity`, `native_results`, typed dependency/font iterators and
`execution_evidence` from the ordinary `RawInvocation`. `admit` returns the
ordinary `Result<AdmittedStylesheets<'_>>`, preserving the complete primary
`Error` (disposition, code, message, offset and phase), and takes a mutable
caller-owned `AdmissionEvidence` as its final argument. On failure, decoded
native prefixes move into `native_results` without cloning, and the bounded
execution drain yields either `execution` bytes or a separate `evidence_error`.
A drain failure/cancellation never replaces the primary diagnostic.

Every call clears the supplied evidence before validation, including early
invalid input, cancellation, deadline, allocation or engine-start failure.
Those pre-session failures leave it empty. Success leaves it empty too, because
the admitted value owns the native results and execution evidence. Reusing the
same custody value cannot expose stale evidence from a previous call; retain or
move any wanted failure evidence before calling again. No partial failure value
can be installed as an admitted set. This ownership split adds no heap allocation
or diagnostic/result copies merely to represent the error return.

**Trust and readiness remain external.** A caller's resource role, a digest,
native observation or this admission result cannot grant launcher-owned shell
provenance. Font/image bodies are byte-bound opaque data here, not
decoder-qualified fonts or verified safe rasters. The caller must independently
qualify actual browser MIME/hash/closure/CSSOM correspondence and load every
font face/alternative, including inactive rules, before applying the complete
generation. This helper implements no style-plan model; if one is supplied by
the caller it cannot suppress any native/browser face or dependency.

Source regressions include pure resolution/identity/collision/cancellation/
limit/missing-observer/closure cases and ignored genuine-native consumer tests,
including complete native failure diagnostics/prefixes, independent drain
failure and custody reuse across native failure, early rejection and success.
**Check it.** Rebuild and rebind the instrumented worker, then run:

```sh
cargo +1.100.0 clippy --offline --locked -p regen-assets --features native --all-targets -- -D warnings
cargo +1.100.0 test --offline --locked -p regen-assets --features native --lib
cargo +1.100.0 test --offline --locked -p regen-assets --features native --test provider --test inventory
cargo +1.100.0 test --offline --locked -p regen-assets --features native --test native control_css_ -- --ignored
```

The ignored tests require the explicit `REGEN_ASSETS_ESBUILD_REGISTRATION`
registration. The tests do not search PATH.

