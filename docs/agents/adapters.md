<!-- SPDX-License-Identifier: Apache-2.0 -->
# Executable adapters

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Getting started: installing ReGen](../start.md).

To run a local program as a ReGen operation, register its exact executable, arguments and runtime files. Check the [target's isolation policy](#platform-support-cells) before preparing the registration. Each invocation uses a fresh process.

## Scope and non-features

An executable adapter handles one operation over framed pipes. It uses the same `ProviderRegistry`, `OperationProvider`, borrowed invocation and bounded staging sink as a compiled operation.

- `regen-build/executable`: independent of `regen-build/json`; adds fixed JSON control metadata and opaque raw-byte process transport, no concrete data parser.
- `regen-cli/executable`: explicitly selects it; ordinary CLI builds do not.
- `json,executable`: optional composition helper adding an executable to JSON/text registry.
- Source/output format validators stay independently selected operation bindings in node's resources.

Registration authorizes local execution. It does not install a provider or make a catalog trustworthy. The host performs no shell expansion, PATH or environment search, automatic retry, trust update or catalog execution. It never infers an envelope, substitutes a backend or relaxes an old registration at startup.

The interface supplies no SDK, discovery service, second registry, universal JSON data representation, dylib loader, WASI runtime, web client, compatibility alias or implicit general-purpose sandbox. The host controls destination paths.

Select providers explicitly ([RG-AoU-4](../assumptions.md#ID-RG-AoU-4)). In-process providers are trusted code, not a security boundary. See the [security policy](../../SECURITY.md) for reportable violations.

## Choose an intermediate representation

For compiled providers and executables, start with the observations the receiving application needs. [Intermediate representations and transformations](../intermediate-representations.md) compares direct writers, record streams and shared models in the Rust implementation.

### Test whether a model is sufficient

1. Fix the route. Run `regen capabilities` and match `mode`, `from` and `to` in `conversions` for this build. If the route is absent, check the [features and named conversions](../convert.md#features-and-named-conversions). Two installed readers do not imply a writer. Bind the profiles, resources, loss policy and limits explicitly; input data never selects a reader, executable or policy.
2. Define equivalence on the admitted inputs. List the observations that must agree: exact values and types, missing versus null, order, repeated occurrences, identifiers, reference endpoints, spelling or original bytes. Include required refusals and their locations. For a shared model, take the union of the observations required by its consumers.
3. Look for two inputs the model conflates. Let `R(x)` be everything the operation receives, including retained source or residue. For each required observation `O`, `R(x) = R(y)` must imply `O(x) = O(y)`. One counterexample rules out that IR. Keep the missing distinction in the model, retain it locally with its owner, or restrict the profile and refuse the unsupported input.
4. Check the writer separately. Read its output with the target reader and compare with an independently specified forward result. A semantic [round trip](../verify.md) also requires a reverse operation `G` such that `G(F(x))` is equivalent to `x` for every input in the claimed domain of `F`. Byte recovery requires identical bytes. If `G` needs a sidecar, the output alone is insufficient. A permitted exclusion still counts as loss.
5. Choose the least costly sufficient path. Account for peak live input, decoded objects, indexes, expansion, staged output and any requested records. Stream in order if each decision needs only bounded state. Otherwise budget the whole model or a separate sort. Check cancellation during the work; install only after the last record and all required checks succeed.

### Where ReGen shares a model

[`regen_formats::route::Route::select`](../../crates/regen-formats/src/route.rs) resolves the mode and both profiles. `Route::plain` checks availability. `conversions[].representation` describes direct file output without evidence. A caller still supplies any required resources.

| `model` | `plain` | Selection |
| --- | --- | --- |
| `records` | `record-stream` | CSV or JSON Lines rows, including conversion to a JSON array |
| `sql-tables` | `sql-sort` | Schema-bound SQL routes. A sort can spill. JSON input or a non-dump result can still need a buffer. |
| `requirements-view` | `buffered` | Requirements conversions, including named records and table modes |
| `sysml-graph` | `buffered` | SysML JSON normalization retains the element graph. |
| `json-events`, `source-tree` | `buffered` | JSON normalization uses events. JSON array to JSON Lines and checked JSON, YAML and TOML pairs use the source's model. |
| `xml-events`, `xml-tree`, `xhtml-document` | `buffered` | XML input, the JSON tree for XML output, and XHTML input respectively |
| `commonmark-events`, `html-fragment` | `buffered` | Markdown with optional frontmatter, or the HTML fragment reader |

[`requirements::to_view` and `from_view`](../../crates/regen-formats/src/requirements.rs) use a common view across ReqIF, RST, Sphinx-Needs, `needs.json` and both SysML profiles. In a plain provider run, `Handoff` lets the conversion take the input check’s validated view once for matching bytes, profile, resources and limits. Direct `convert_plain` does not use this slot.

Check target distinctions separately. `sysml-json-to-rst-needs` refuses explicitly empty documentation (`req_needs_value`) because a directive cannot distinguish it from an absent body. `reqif-to-rst-needs` requires a [residue loss selection](formats.md#requirements-losses) for the header. Keep the original when it must survive. `reqifz::Reqifz` separates attachments; `requirement_set::import` produces a specification for checking claims, not an exchange file.

For [diagram exchange](../diagrams.md#exchange-diagrams), validate `regen_render::diagram::Book` with `regen_render::diagram::validate`. Compare the selected view’s node IDs, labels, direction, ordered edge occurrences and initial and final roles. Keep external text ranges with their own artifact, separate from IDs and layout coordinates. `regen.graph/1` describes a different input.

### When to keep the representation local

| Task | Decision and counterexample |
| --- | --- |
| Convert structured values | Keep the [source tree and exact number tokens](../intermediate-representations.md#keep-a-direct-path-when-it-suffices) when the writer checks the target range. A TOML date and a string with the same spelling are distinct. |
| Convert rows or resolve links | `StreamingConversion::select` admits `csv-to-json-checked`, not [`csv-table-to-requirements`](../intermediate-representations.md#compare-two-conversions-of-the-same-table). `jsonl::Lines` preserves record ordinals even for identical values. |
| Exchange SQL dumps | `sql::Codec` separates PostgreSQL and SQLite dump handling from generic JSON. `sql-to-json-typed` carries schema and rows. An empty array of plain rows cannot tell an integer column from a text column; `json-rows-to-sql` needs the table mapping. `sql::Codec::convert_stream` allows a scan and sort before writing. |
| Preserve mixed content | In `<p>a<b/>c</p>`, moving `c` before `b` changes the content. `xml::tree::to_json` and `xml::tree::from_json` use ordered arrays and explicit namespaces. `xml::Grammar` distinguishes XML, XHTML and ReqIF. Sharing a tokenizer does not make their roots interchangeable. |
| Render markup | `markdown::Document` keeps CommonMark events and separately selected YAML or TOML frontmatter. `html_conversion::Reader` handles the HTML fragment boundary. A matching rendered tree does not recover the original Markdown delimiters. |

### Keep execution and observation separate

`regen_build::ProviderRegistry` binds `regen_core::OperationProvider` implementations, including `provider::FormatProvider` and `regen_build::executable::ExecutableProvider`. The [JSON operations](operations.md#operation-reference) resolve typed paths against named inputs; `regen_build::text::TextProvider` can extract a string. Neither the registry nor its JSON control metadata requires a JSON payload. An opaque copy by `regen_assets::AssetProvider` needs the original bytes.

`model::Model` describes kinds and `rules::Adapter` describes a conversion. Neither runs the writer. For a supplied candidate, `measure::pair` compares artifacts without running an adapter; `measure::agreement` compares output with a supplied reference. A shared parser can repeat the same error on both sides.

Keep the [element trace](../trace.md) optional. `records::dispositions` and `records::provenance` read what a recorded conversion reports. Bind each occurrence to its artifact and any known half-open byte range; leave unknown origins unknown. `report_map::apply` selects report rows with source ranges, whereas `regen_render::template::render_product` can render a site product without building a trace. A count cannot reconstruct a missing link.

### Lessons from other converters

These are design comparisons, not compatible runtimes or interchange protocols.

- **Separate logical structure from encoding.** [Apache Daffodil](https://daffodil.apache.org/infoset) maps the DFDL infoset to several representations; its JSON mapping lacks namespaces. Specify what each encoding carries, as the XML exchange tree does. [Pandoc filters](https://pandoc.org/filters.html) transform a shared document syntax tree between readers and writers. Share structural edits this way only where the tree captures their operands, not for exact source spelling.
- **Distinguish editing from regeneration.** [Red Hat Augeas lenses](https://augeas.net/docs/lenses.html) can restore matched text with `del` on update and supply a default on creation. A source-preserving editor needs that residue. [Mike Farah's yq](https://mikefarah.gitbook.io/yq/operators/comment-operators) associates a mapping's line comment with the key node. Preserve that attachment if edits must move the comment; normalized values alone cannot locate it.
- **Choose what a trace identifies.** [Eclipse Epsilon ETL](https://eclipse.dev/epsilon/doc/etl/#source-elements-resolution) uses a transformation trace to resolve source elements to targets by rule. Keep those links when one input produces several outputs; they do not establish byte spans. [jq](https://jqlang.org/manual/#invoking-jq) streams paths and leaf values for incremental reductions. Use that approach for local counts; a path alone cannot resolve a forward reference.

## Registration and identity

1. Read the shipped static descriptor without executing the program.
2. Approve the absolute executable path, fixed argv, descriptor and complete runtime closure.
3. Construct `executable::DescriptorStorage` and call `ExecutableProvider::new`.
4. Obtain the observed `PackageIdentity` and separately bound descriptor and execution-closure bytes from `provider.identity()`.
5. Call `registry.register_executable(node_scope, &provider, &identity, &limits)` and bind the same node evaluation policy with `bind_node`.
6. Evaluate the frozen plan.

Complete borrowed API composition, with its independently identified opaque-format parser: [`tests/executable.rs`](../../crates/regen-build/tests/executable.rs). `json,executable` embeddings can use `executable::with_registry`.

### Registration document

Closed `regen.local-executable/2`; schema `executable::REGISTRATION_SCHEMA_BYTES` ([`local-executable.schema.json`](../../crates/regen-build/src/executable/local-executable.schema.json)).

- `adapter_id`.
- `executable`: exact path string of its executable or interpreter member.
- `argv`: fixed strings, order significant.
- `descriptor_sha256`: exact descriptor digest.
- `target`: native target.
- `isolation`: exact profile ([Platform support cells](#platform-support-cells)).
- `address_space_bytes`: required, nullable. The maximum positive budget is 8 GiB on Linux and 84 GiB on macOS ARM64. Linux uses it as `RLIMIT_AS`; [macOS ARM64](#macos-arm64-address-space) excludes two fixed kernel reservations. Before launch, the budget must cover the negotiated operation's `memory_bytes`, rather than the outer build's memory budget. Windows requires explicit `null`; its Job Object bounds committed memory separately.
- `members`: ordered. Each: absolute canonical `path`; `kind` (`executable`, `interpreter`, `script`, `import`, `runtime` or `asset`); exact `bytes`; lowercase `sha256`. Cover every interpreter, entry script, imported module/package, shared runtime file and owned asset, including descriptor metadata the fixture reads.
- On Windows use the ordinary absolute canonical spelling (`C:\…` or `\\server\share\…`) or its extended-length spelling (`\\?\C:\…` or `\\?\UNC\server\share\…`). Use the case the file system reports and backslashes only; do not use 8.3 short names, junctions or dot components.

### Admission and launch checks

The decoder checks unsigned decimal integer tokens, UTF-8 byte and storage bounds, canonical physical paths and selected invocation limits. It refuses symlinks, nonregular files, missing or changed members, unknown fields, malformed IDs, unsupported native profiles, old `/1` registrations and old Linux/macOS isolation selectors.

The host holds the opened regular files and hashes them at construction and again immediately before launch, subject to aggregate hashing bounds. It also checks the registration against the effective limits before launch.

The host streams the verified execution member into a private-field `PackageIdentity` and checks it against the registered length, digest and descriptor. Both `Limits::stream_bytes` and aggregate closure bounds apply. Descriptor bytes use `descriptor_json` encoding; configuration and resource bytes retain their own identities.

### Closure identity

Execution-identity body: bounded compact JSON, field order `format: regen.execution-closure/2`, `executable`, `argv`, `target`, `isolation`, `address_space_bytes`, `members`; member fields `path`, `kind`, `bytes`, `sha256`. Member and argv order significant.

- Its exact bytes, separate from registration document, are the runtime-closure binding. Read them from `provider.identity()` or `executable-identity`; never guess encoding.
- Invalidated by a change to only script, interpreter, import, owned asset, launcher, descriptor, argv, selected address-space ceiling or policy; continuing requires explicit renewed registration and matching plan bindings.
- A registration may select a launcher and an absolute interpreter argv ([fixture](#fixture-scripts)).

### Catalog metadata

- `catalog` reads only closed bounded metadata; listing an unregistered entry cannot download, install, register, inspect-by-execution or run it.
- Signature/publisher/qualification strings: declarations, not verified signatures or execution rights.
- Runtime dependency licenses/notices, package redistribution rights and publisher verification need their own inventory/review.
- The fixture copies a caller's local runtime only into a disposable local test directory; its Apache-2.0 source license neither relicenses nor qualifies redistribution of that interpreter, launcher or libraries.

## Worker lifecycle

Use `executable::RawInvocation` when a compiled extension runs a fixed native parser or compiler over raw pipes. For an executable that implements the adapter protocol, use [frames](#frames) instead.

- `open(registration, limits, cancellation)` or `open_workers(&[&registration, ...], limits, cancellation)` admits existing local registrations; opens and hashes union of their runtime members once. Conflicting identities for a shared path reject.
- Each `run` or `run_worker(index, input, stdout_max, stderr_max)` starts a fresh process with that worker's prebound executable/argv under target-specific containment backend.
- One absolute wall deadline covers member verification and every recursive worker call.
- Input and both output pipes progress independently; root exit alone is not stdout/stderr EOF.
- Cancellation, output limits and retained-descendant pipes trigger bounded process-tree termination without blocking thread joins.
- Nonzero exit: bounded raw stdout/stderr with `completed: false`.
- Transport rejection: partial bytes kept in a typed process observation.
- Launch failure: raw can keep selected control fields while `completed` and `root_reaped` stay false; framed leaves no process observation.
- `custody()`: opened file identities. `observations()`: each call.
- Not added: arbitrary later launch, shell, inherited environment, discovery, new registration schema, registry authority. Windows: explicitly selected trusted Job profile.

### Process observation fields

- `address_space_bytes: Option<u64>` (framed `ProcessObservation`, `RawProcessObservation`): selected address-space ceiling.
- `native_memory_control: &'static str` (both): `linux-rlimit-as-and-private-data/1`, `macos-rlimit-as/2` or `windows-job-committed/1`.
- `invocation_sha256` (framed): digest of the actual sorted invocation object with negotiated limits, excluding INVOKE envelope; set only after entire INVOKE frame is written. Native diagnostic observations use the same digest; unavailable identity, silent success, sink precedence, `executable-assure` companion: [`operations.md`](operations.md#provider-diagnostics).

#### Worker host allocations

The host admits observation storage and pipe buffers separately:

- Retained raw observation slots and their three digest strings, including moving-vector capacity: pre-admitted under `memory_bytes / 16`.
- Raw pipe buffers: admitted moving-buffer peak `2 * (stdout_max + stderr_max)`; that sum bounded by `memory_bytes / 4`.
- Larger selected virtual reservations relax none of these, nor union custody, deadlines or pipe limits.

### Raw worker fixture

Explicitly compiled [`tests/executable/raw_worker.rs`](../../crates/regen-build/tests/executable/raw_worker.rs), run through [`tests/raw_worker.rs`](../../crates/regen-build/tests/raw_worker.rs). Set `REGEN_RAW_WORKER` to absolute compiled path before selecting ignored native tests.

- Exercises: pipe draining, nonzero exit evidence, inherited descendant pipes, cancellation, output overflow, conflicting union identities, virtual reservations, private writable data denial.
- Same binary under registered 256 MiB and 2 GiB AS ceilings: checks kernel hard/soft limits; attempts `PROT_NONE` mappings admitted only by the larger; rejects mappings above either; attempts writable mappings below/above unchanged private-data cap.
- Under the larger AS: root-map/thread/namespace, unregistered-file/network/group refusal and descendant-pipe controls.
- Private-data regression: AS fixed at 2 GiB; effective memory 256 MiB, then 128 MiB. The same 192 MiB writable mapping must succeed only in the first case.

## Frames

One fresh process handles exactly one invocation. Frame prefix: exactly 13 bytes: `u8 kind`, `u32be metadata_length`, `u64be payload_length`.

- Kinds. Host: `01` `HELLO`, `03` `INVOKE`, `0a` `CANCEL`. Provider: `02` `HELLO_ACK`, `04` `READY`, `05` `REJECT`, `0b` `COMPLETE`. Either: `06` `STREAM_BEGIN`, `07` `CREDIT`, `08` `DATA`, `09` `STREAM_END`.
- Control (every kind except DATA): metadata bounded, closed, duplicate-free UTF-8 JSON; payload zero.
- DATA: metadata exactly 16 bytes (`u64be stream_id`, `u64be offset`); payload raw bytes, never base64, JSON arrays or text-decoded, never joined with a prefix/metadata allocation into a full frame.
- Host validates kind, lengths, checked offsets, stream/state, limits and credit before reading raw payload into reusable bounded buffers.
- Empty artifacts still have begin/end frames. Host stream IDs even, provider IDs odd; none reused.
- Byte counters, hashes and exact inventories are host observations, not accepted provider assertions.

## Admission and acceptance rules

### Negotiation

The `HELLO` and `HELLO_ACK` exchange binds the descriptor digest, nonce, protocol 1.0, both required features (`raw-data/1`, `duplex-credit/1`) and the smaller limit for each resource. The host sends `INVOKE` only after a match and content only after `READY`. A provider that replies with `REJECT` receives no input content.

The host intersects its selected limits with the operation's limits, then clamps each field to the common contract named by the executable's descriptor. A `common:1` executable in a `common:2` build still receives a `common:1` invocation. If one invocation needs more inputs, resources, or outputs than the descriptor and negotiated limits admit, the host refuses it before launch with `executable_wire_count`. Partition the work if the operation supports batching; otherwise reduce the invocation or use a compatible `common:2` executable.

### Configuration admission

- Admitted against an exact supplied offline schema before process launch; schema IDs never authorize a fetch.
- Closed evaluator: frozen control-schema subset, local `$defs` references, pinned common-schema reference. Unknown keywords, patterns, types, reference siblings or unavailable references fail closed: not general Draft2020-12.
- Mathematical unsigned metadata integers decode exactly; raw data/config identities unchanged.
- Malformed caller configuration, or failing a supported configuration schema: `invalid_input`, before launch. Unsupported schema keywords: `unsupported`. Provider metadata/schema violations: `protocol_error`.

### Report schema dialect

Finite control dialect. Schema closure, retention and bounds: [`operations.md`](operations.md#report-declarations).

- Conditionals: bounded `allOf` and `if`/`then`/`else` applicators; `$comment` as string annotation only.
- Condition forms are admitted independently of instance before branch selection; an unsupported type, pattern, keyword or malformed predicate is an error, not a false condition.
- Preflight follows selected offline reference roots and schema-bearing properties/applicators; skips unreferenced `$defs` catalogs and literal `const`/`enum` data. Fixed stack storage, reference/schema depth 128, at most 1,000,000 node/reference visits; exhaustion is a limit error.
- Patterns: ASCII decimal strings (required or optionally empty), anchored literal prefixes without regular-expression metacharacters; others need their explicitly supported frozen form.
- Array-wide combinators use bounded whole-value path (an empty header constrains no rows); row-local conditions keep complete predicates on streaming path.
- No report, memory or native worker limit is enlarged for these contracts.
- The native transport retains admitted closure (same as compiled providers) before launch and reuses it for completion/failure validation; no second schema engine reinterprets custom Report bodies.

### Credit and writes

- Credit starts at zero; grants positive and finite; one grant may cover several DATA frames; queued writes bounded.
- The event loop drains stdout/stderr while writing stdin. Cancellation/control is independent of data credit.
- Streaming operations may produce provisional output before all inputs/resources finish; nonstreaming may not.
- A frame submitted to an asynchronous writer stays at the front until its acknowledgement and remaining bytes complete, even at acknowledged position zero; CANCEL cannot splice a different frame.
- stderr: finite byte ceiling; conservative selected-memory admission for raw retention plus lossy UTF-8 conversion; `stderr_utf8_lossy` is JSON-escaped data.

### Site image helper

For a site's `images` recipes, generate the descriptor from the final helper binary with `regen-site-images --write-descriptor OUT`. Install the packaged `regen-site-images` and `regen-site-images.descriptor.json` together beside the running `regen` or in `../lib/regen` relative to its directory. The host resolves the pair only at those locations and checks the executable digest against the descriptor.

Each invocation streams a batch of originals whose variants need to be built. The helper returns its record after the variant streams; the host checks it.

### Reports and provenance

- Report streams: independently hashed, in complete inventories, validated against supplied result schema before their sink ends.
- Report decoding and retained diagnostics: separate conservative working-set admission within invocation memory bound. Each report must fit the smaller report-byte bound and the `memory_bytes / 512` decoding working-set bound; exhaustion rejects, never truncates.
- Closed diagnostics keep source spans and complete unit references; span artifact/digest/range and UTF-8/CRLF boundaries validated.
- Common `regen.provenance/1` reports also bind: exact invocation object bytes inside INVOKE (excluding envelope, including negotiated limits), each edge's exact operation, observed closed output artifacts, declared source artifact digests/ranges.
- Attached `source_bytes/1.0.0` units carry their location's span; unknown locations still name an actual artifact.
- Non-byte unit universes, and known text output coordinates without a readable output-byte source: explicit `unsupported`.
- The operation's **exact result schema** controls report admission; extra result fields fail closed. Untagged DimensionResult is not accepted by guessing a common document format: the mapping fixture supplies a closed, byte-bound schema referencing precisely common `DimensionResult` and `ProvenanceMap`, bound by its descriptor, its bytes supplied by the experiment as a schema resource.
- Invocation objects and retained native evidence share one bounded, sorted-object encoding with negotiated limits, unaffected by serde_json `preserve_order`. Strict native parser evidence uses that encoder and limits, not typed-struct serialization or semantic JSON equality.
- Host stage/phase versus provider diagnostic assertions: [`operations.md`](operations.md#provider-diagnostics). Rejected assurance attempts keep failed native invocation/process evidence: [`assurance.md`](assurance.md#failed-stage-evidence).

### Contextual comparison

A Compare operation with a predeclared `checked-mappings` report selects [contextual comparison](assurance.md#contextual-mappings). It binds the comparator's actual source and target input groups and independently supplied unit ledgers, not outputs the comparator generated. The host rejects cross-group, unknown, rebound and duplicate pairs. Ordinary forward provenance rules still apply.

### Acceptance

The host accepts a generation only when every input, output and report stream closes, required outputs and cardinalities match, and it receives one terminal with hashes and inventories matching its own observations. The process must exit zero and both stdout and stderr must reach EOF without trailing protocol bytes.

A missing output, nonzero exit after COMPLETE, premature EOF, trailing frame or banner, duplicate key or offset, oversized allocation request or out-of-credit DATA rejects the generation. The host accepts no partial generation. Staging, independent format validation, explicit-root destinations, installation and recovery follow the ordinary build rules.

### Cancellation and termination

- After READY, cancellation wins until host acceptance, including over a late success.
- Host drains bounded data during grace, requests process/group termination, waits a second finite kill grace, reaps the root process.
- A signal accepted by the OS is recorded separately from root's actual reaping/exit.
- After failure, inspect `provider.observation()`. `executable-build --json` keeps an available process observation with unsuccessful evaluation and says installation was not attempted.
- Provider closes its input while a credit or cancellation frame is queued: host stops writing and drains bounded terminal/EOF path before deciding. Unacknowledged input streams stay incomplete; a closed pipe cannot turn partial input or output into a successful generation.

## Frame rejection companion

`ExecutableProvider::transport_observation()` borrows the same attempt's optional `TransportObservation`.

- Format `regen.transport-observation/1`, closed and host-only. The schema follows the executable descriptor's common contract: `urn:regen:host:transport-observation:1` ([`executable/transport-observation.schema.json`](../../crates/regen-build/src/executable/transport-observation.schema.json)) or `urn:regen:host:transport-observation:2` ([`executable/transport-observation-v2.schema.json`](../../crates/regen-build/src/executable/transport-observation-v2.schema.json)).
- Adds no field to closed serialized `ProcessObservation`; changes no protocol frame.
- Native consumers keep it beside process/diagnostic evidence on success and failure, outside frozen assurance report.
- Binds: request, registration and descriptor digests; executable digest from actually opened closure; effective selected limits; fully written INVOKE digest (null before that write completes).
- Request ID: null if a malformed direct caller supplied no contract-bounded ID; never copied without that bound.
- Prelaunch failure: no companion.
- Both observation slots are cleared before every attempt, including cancellation and unsupported-target dispatch.
- A launched transport retains the companion before cleanup; a cleanup error cannot discard an observed decoder rejection.

### Frame rejection record

One optional fixed-size `FrameRejection` records only an actual decoder/session admission error; accepted frames leave it absent.

- Stage: prefix rejection `before_metadata_resize`; DATA session rejection `before_data_payload`; control decoding/dispatch failure `control_metadata_dispatch`.
- Frame: actual kind; declared metadata/payload lengths; metadata/payload bytes consumed; bounded check/error identifiers.
- Capacity: retained metadata `Vec` capacity before this frame and at error.
- DATA facts: observed stream ID and offset; known host offset/credit/ended state; declaration ceiling. Missing stream state is null, not zero.
- `checked_end`: checked arithmetic from observed offset and declared payload length; null means overflow or unavailable DATA metadata.
- Aggregate counters: values **at rejection**; a failed aggregate admission may already have incremented its accounting counter.
- Effective bounds: the companion's unchanged `Limits`.
- Built only on error; no rejected payload capture, large error string, frame copy or per-valid-frame measurement allocation.
- A prefix error manufactures no unread DATA metadata. Partial-prefix/read failures without an admission record stay unavailable.

## Platform support cells

| Cell: target, requested policy | Backend; memory control | Authored controls | Disclosed limits | Still required for qualification |
| --- | --- | --- | --- | --- |
| Linux x86-64, `confined_process` | `linux-landlock-seccomp/2`; `linux-rlimit-as-and-private-data/1` | Exact open-member read/execute rules plus read-only launched-root mapping metadata; no filesystem mutation; network/privilege/group/namespace escape syscall denial; cleared environment; root cwd; CPU/file limits; exact registered `RLIMIT_AS`; effective `Limits.memory_bytes` as private writable data `RLIMIT_DATA`; nonblocking duplex pipes; dedicated process group | Neither limit is an aggregate RSS bound or general shared/file-mapping cap. Unsupported Landlock/seccomp/rlimit setup fails closed | Native kernel support; actual representative/fault/raw-stream/closure runs; packaging/rights review |
| macOS ARM64, `confined_process` | `macos-seatbelt/5`; `macos-rlimit-as/2` | Deny-default Seatbelt rules for registered members, the system loader and shared cache; no network/write permission; cleared environment; `RLIMIT_AS` = registered budget + 385 GiB; CPU/file limits; nonblocking duplex; dedicated process group | No separate private-data cap. Profile denies `process-fork`: native child coverage must observe that refusal, not infer an exercised descendant-kill scenario | Actual ARM64 compilation/execution; compatible Seatbelt/runtime/shared-cache closure packaging; syscall/limit and replacement/child tests |
| Windows x86-64, `trusted_in_process` trust policy | `windows-job-trusted/1`; `windows-job-committed/1` | Explicit null AS (reserved-address bound unavailable); real fresh process; environment clearing; bounded duplex pipe workers; Job Object CPU/committed-memory/process limits; suspended launch/job assignment; no job breakaway; job termination | Policy label denotes trust, not the process address space. File/network isolation and a pinned loaded image **not enforced**: not a filesystem or network sandbox; ambient loading/access permitted. Needs enough selected queue/memory for its finite native worker buffers | Actual native pipe/job/closure/package runs |
| Windows x86-64, `confined_process` | None: explicit `unsupported` before invocation | None | The trusted Job path cannot close this stronger cell | A separately selected and implemented containment/closure mechanism plus native qualification |
| Other native targets, browser-WASM, feature disabled | None: explicit unavailable/unsupported | None | No hidden backend substitution | A selected implementation/profile and its own evidence |

### Linux backend details

- Descendants permitted in fixed group; no process-count limit (none in frozen invocation limits).
- Before confinement is installed, native `close_range(CLOSE_RANGE_CLOEXEC)` marks every descriptor above stderr close-on-exec (stdio, launch-error pipe and Landlock control survive until exec), so ambient non-CLOEXEC read handles cannot bypass file admission. Its failure fails launch closed.
- The root process may read its own kernel-generated `/proc/self/maps` inode for native stack discovery; the host pins that inode after fork. No general `/proc` directory, other-process maps or process-memory access. This dynamic mapping metadata is not a hashed artifact input.
- `clone3` denied with `ENOSYS`, leaving libc's inspectable legacy-clone route for threads; legacy clone rejects namespace flags.
- Actual controls and limitations stay in the process observations.

### macOS ARM64 address space

Select `macos-seatbelt/5` and rebind the registration. The host rejects older profiles. The helper can read registered files. Only executables and interpreters can run as programs. These and runtime libraries can map as code; scripts, imports and assets are read-only data. To start a dynamically linked executable, Seatbelt also permits reads and executable mappings of the system loader, libSystem and the dyld shared cache. The loader can open `/` as a directory. This exposes root entry names but grants no access to the contents of those entries. The loader and shared cache belong to the trusted platform, not the hashed provider inventory. The profile does not grant access to other files beside the helper.

XNU [reserves two inaccessible regions](https://github.com/apple-oss-distributions/xnu/blob/xnu-12377.1.9/osfmk/arm64/machine_routines.c#L187-L205) in every ARM64 process: [384 GiB for the GPU](https://github.com/apple-oss-distributions/xnu/blob/xnu-12377.1.9/osfmk/mach/arm/vm_param.h#L159-L162) and [1 GiB for commpage nesting](https://github.com/apple-oss-distributions/xnu/blob/xnu-12377.1.9/osfmk/arm/cpu_capabilities.h#L192-L193). The host adds only those 413,390,602,240 bytes to the registered budget when it sets both `RLIMIT_AS` limits.

The site image helper registers 84 GiB, for a 469 GiB `RLIMIT_AS`. On [macOS 27.0.1 ARM64](https://github.com/CritX-AI/ReGen/actions/runs/49715406775/job/153146000434), the test launcher mapped 488,786,528 KiB (466.14 GiB) before starting its helper. A 417 GiB limit failed at `setrlimit`. The registration includes the loader, allocator reservations and other process mappings. It does not measure or limit resident memory separately.

The inherited map must also fit before `exec`; [XNU rejects a lower limit](https://github.com/apple-oss-distributions/xnu/blob/xnu-12377.1.9/bsd/kern/kern_resource.c#L1641-L1648) with `EINVAL`. The host never increases a selected budget to fit the running process.

### Closure and load limits

- Every supported registration compares complete declared closure with opened bytes. Linux/macOS enforce named-file access, but mutable files can be changed in place or replaced between admission and path-based OS loading: protect registered files from concurrent writers.
- Observations include exact `LOAD_LIMITATION` string.
- Wall, stream, stderr, output/spool and protocol working sets: independently bounded.
- Source optionality or unsupported stronger policies do not narrow separately selected portable CLI/formats/render platform population.

## Observation boundaries

Also: [Corpus boundaries](#corpus-boundaries), [Regression boundaries](#regression-boundaries).

- Closure hashing, `provider.identity()`, raw worker `custody()`, held descriptors: opened bytes and file identities only. Not immutable loaded bytes, authenticated custody, independently measured loaded interpreter/import or shared-library images, or immutable-image/pinned-load qualification; in-place-write, path-replacement and dynamic-load [limits](#closure-and-load-limits) apply.
- `address_space_bytes`, `native_memory_control`: selected controls, not observed memory usage or total/shared/file-mapping RSS; after a raw launch failure, not proof that controls were installed.
- `FrameRejection` capacity and read counters: host decoder observations, not allocator overhead, process RSS, descendant containment or forbidden-effect proof.
- Provider diagnostic/unit claims (JSON-pointer/path, relation, occurrence, semantic unit): reported separately from host byte/exit facts; not independent semantic proof.
- `stderr_utf8_lossy`: **untrusted, lossy diagnosis**, not a protocol fallback.
- Termination records: no independent census or proof that every descendant disappeared.
- CPU/address-space controls, file-size limits, Linux per-process rlimits: no exact host+descendant aggregate RSS/CPU/spool meter, no aggregate descendant resource containment.

## Native corpus consumer

[`crates/regen-build/examples/corpus_consumer.rs`](../../crates/regen-build/examples/corpus_consumer.rs): ordinary caller of existing registry, evaluator, `ExecutableProvider`, `/2` native observer and `CaseOutput` APIs. It does not execute a test harness, discover executables, replace loader/transport, install output or generate its own review.

```sh
corpus_consumer prepare ROOT NAMED_ROOT FIXTURE_ROOT SOURCE_ROOT SOURCE_PATHS_JSON LIMITS_JSON OBSERVER_BINARY NEW_PACKAGE
corpus_consumer run ROOT PACKAGE REVIEW_JSON NEW_OUTPUT
```

### Arguments and custody

- `ROOT`: existing exclusively controlled host scope. Other arguments: confined paths relative to `ROOT`, without `..` or symlink traversal.
- `NEW_PACKAGE`, `NEW_OUTPUT`: must not exist; their parents must.
- `OBSERVER_BINARY`: byte-identical to running consumer, at preparation and execution.
- Keep source, binary, package and runtime closure free of concurrent writers ([closure and load limits](#closure-and-load-limits)).
- A registered system runtime member may be outside `ROOT`: executable canonical-path/regular-file/length/hash admission runs before its snapshot is captured through a separately selected member parent. This neither widens corpus output root, relocates loader paths nor authorizes undeclared reads.

### Preparation package

`prepare` admits registrations and hashes their members; it never launches a provider.

- Snapshot: complete original35 manifest, unchanged; original source/requirements/index/384-activity design ledger; explicit source inventory; consumer binary; selected limits; each registered member; descriptor; `identity().runtime_closure`; exact constructed `BuildPlan` and all plan resources; literal input/oracle bytes; owning schemas.
- `package.json` binds every retained artifact and its private locator; `review-package.json` binds exact package bytes and lists selected and unselected original ledger identities.
- Native specs use the actual `case_activities_profile()` identity, not a hand-written schema hash.
- Private formats are source-bound to [`corpus_package.rs`](../../crates/regen-build/examples/support/corpus_package.rs), not new shared contract schemas.

### Selected activities

Activity identity, registered direct-protocol stimulus:

- `major`: wrong protocol major in HelloAck.
- `raw-feature`: HelloAck omits `raw-data/1`.
- `feature`: HelloAck omits `duplex-credit/1`.
- `nonce`: wrong HelloAck nonce.
- `minimum`: wrong negotiated minimum.
- `reject`: explicit `dependency_incomplete` after INVOKE, before content; no accepted output.
- `duplicate-offset`: second offset 0 after two accepted bytes.
- `gap-offset`: first offset 1 rather than 0.
- `oversize-metadata`: kind-2 prefix declaring `u32::MAX` metadata bytes, without allocating that body.
- `oversize-data`: second native occurrence in the oversized-prefix activity; DATA prefix declares frame ceiling + 1 without constructing that payload.
- `identity`: literal `00 ff 0a 22 5c`, split frames and batched credit, accepted output compared directly to independently prebound literal oracle.

### Coverage of the selected population

| Case | Selection and remaining obligations |
| --- | --- |
| Negotiation | All six frozen variants selected. Bad HelloAck and Reject observations bind field facts, not a complete trace of forbidden effects. |
| Framing | Partial. Missing overlength, offset-overflow, declared-length-overflow, duplicate-key, banner, trailing and no-EOF activities. |
| Raw data | Partial. Missing limit, empty, provisional and provider-minimum activities. |

Without an `ActivityAdmission`, the API retains native observations but leaves all three named-case matches Unknown. The other 32 named cases stay missing/Unknown in the 35-case denominator. The complete grammar population remains outstanding.

### Observer behaviour

The observer constructs one executable provider from the exact admitted request, subject and input bytes. It calls `register_executable`, runs the ordinary evaluator once and captures that provider's `ProcessObservation` and `TransportObservation`. It receives no expected answer.

- Typed facts come from those records' actual fields (identity joins, registered-versus-opened members, effective limits, [rejection record](#frame-rejection-record)). Absent companions, invocation identities or nullable DATA measurements stay absent/unknown.
- Transmitted-byte expectations include prebound plan's unique input, configuration and resource streams, not only the five primary input bytes; pre-handshake oversized-metadata activity expects zero transmitted bytes.
- Bad HelloAck (first five activities) binds: kind-2 control-metadata rejection, complete metadata consumption, zero payload/input DATA, no written INVOKE, zero accepted outputs.
- Explicit Reject binds: written INVOKE, zero input DATA, native exit zero, stdout EOF, no recorded host failure.
- Forward provider failure (`provider_operation`): a successfully captured native subject observation with evaluator's disposition and phase; original transport failure code/message stays in the process record.
- Registration/setup, evaluator infrastructure, serialization, capture or destination failure propagates as an error, never a matching subject negative.
- Accepted output inventory comes only from completed evaluator.

### Prepare the fixtures

On Linux, choose fresh private paths. This recipe changes no existing evidence or registration. Install the selected Rust toolchain and Python and `env` executables before starting.

```sh
# Explicit owner-selected locations beneath one controlled scope:
ROOT=/absolute/controlled-scope
R="$ROOT/source/ReGen"
P="$ROOT/private-qualification"
NAMED="$P/authored-corpus/named"
CASES="$P/transport-fixtures-r1"
PACKAGE="$P/transport-package-r1"
OUTPUT="$P/transport-run-r1"
REVIEW="$P/transport-independent-review-r1.json"
SOURCES="$P/transport-source-paths-r1.json"
LIMITS="$P/transport-limits-r1.json"
BIN="$ROOT/build/release/examples/corpus_consumer"

/usr/bin/python3.14 -I -S -B "$R/crates/regen-build/tests/executable/prepare.py" \
  "$CASES" /usr/bin/env
CARGO_INCREMENTAL=0 cargo +1.100.1 build --manifest-path "$R/Cargo.toml" --target-dir "$ROOT/build" --locked --offline \
  --release -p regen-build --no-default-features --features executable \
  --example corpus_consumer

/usr/bin/python3.14 -I -S -B - "$R" "$CASES" "$SOURCES" "$LIMITS" <<'PY'
import json, pathlib, sys
r, fixtures, sources, limits = map(pathlib.Path, sys.argv[1:])
paths = {"Cargo.toml", "Cargo.lock", "crates/regen-build/Cargo.toml",
         "crates/regen-core/Cargo.toml",
         "crates/regen-build/examples/corpus_consumer.rs",
         "crates/regen-build/examples/support/corpus_package.rs",
         "crates/regen-build/examples/support/corpus_transport.rs",
         "crates/regen-build/tests/executable/adapter.py",
         "crates/regen-build/tests/executable/prepare.py"}
for prefix in ("crates/regen-build/src", "crates/regen-core/src",
               "crates/regen-core/contracts"):
    paths.update(str(p.relative_to(r)) for p in (r / prefix).rglob("*")
                 if p.is_file())
with sources.open("x", encoding="utf-8") as f:
    json.dump(sorted(paths), f, separators=(",", ":"))
selected = json.loads((fixtures / "identity.descriptor.json").read_bytes())
selected = selected["operations"][0]["limits"]
selected.update(frame_bytes=65536, credit_bytes=131072)
with limits.open("x", encoding="utf-8") as f:
    json.dump(selected, f, separators=(",", ":"))
PY

"$BIN" prepare "$ROOT" \
  "${NAMED#"$ROOT"/}" \
  "${CASES#"$ROOT"/}" "${R#"$ROOT"/}" \
  "${SOURCES#"$ROOT"/}" "${LIMITS#"$ROOT"/}" \
  "${BIN#"$ROOT"/}" "${PACKAGE#"$ROOT"/}"
```

- Limits file: explicit pre-execution input, not a request to raise an envelope; the recipe keeps default corpus limits, reducing only frame/credit to 65,536/131,072.
- Per native request: invocation wall/cancel/kill bounds also reduced to at most 5,000/100/100 ms.
- Corpus wall budget: separately selected and kept; the eleven subprocesses and pre-execution custody do not share one five-second deadline.
- Materialized files: bounded by the selected memory/8 budget; exceeding it fails without changing the selected denominator or limits.
- Shared registered member paths: captured once with exact identity checks; per-activity occurrences and full registration inventories stay distinct.

### Review record

**Stop after `prepare` for independent review.**

- Provide the independent reviewer with `review-package.json`, `package.json`, all referenced bytes and source, build and toolchain provenance.
- Include third-party and build provenance in the source list before preparation. Changed package bytes require a review of the new package.
- Check each source-to-registration/runtime join, literal oracle, native assertion and incomplete expansion. The preparer neither writes nor signs the review.

The reviewer supplies `REVIEW`, a closed JSON object:

- `package_sha256`: lowercase SHA-256 of exact prepared `package.json`.
- `reviewer`: actual reviewer identity, not producer's claimed role.
- `decision`: `proceed_with_held_observations` only if that bounded execution was actually reviewed; otherwise do not run.
- `limitations`: review limitations, including incomplete named-case expansion and any independence/authenticity/provenance boundary.

### Check it

Run only after the independent review covers this exact package:

```sh
"$BIN" run "$ROOT" "${PACKAGE#"$ROOT"/}" \
  "${REVIEW#"$ROOT"/}" "${OUTPUT#"$ROOT"/}"
```

Before execution, the consumer captures every declared byte in file-backed storage. Destination callbacks start only after complete population admission. The consumer transfers each evidence payload before its case row.

| Caller-owned output | Contents |
| --- | --- |
| `cases.jsonl` | Ordered case rows |
| `evidence.jsonl` | Original case, role, occurrence and ArtifactRef for each file |
| `payload-*.bin` | Exact streamed payloads |
| `summary.json` | Written last, only on complete execution |
| `failure.json` | On failure, the caller attempts to retain the error and original required count 35. A write failure never replaces the execution or destination error; the ordered prefix stays intact. |

Payloads, evidence rows, case rows and terminal records share the selected spool budget. The consumer charges record bytes before writing. Keep the private observations, including contradictions and unknowns; never rewrite historical receipts.

### Corpus boundaries

[Observation boundaries](#observation-boundaries) cover root reaping, capacity and configured resource ceilings: recorded values, not complete absence of forbidden effects.

- `prepare`: the source selection retains owning product/core sources, not complete compiler, dependency, operating-system or dynamic-loader provenance.
- `REVIEW` check: exact byte join to `package.json`, original review bytes retained. Not reviewer authenticity or independence, `ActivityAdmission` or a full-corpus review.
- Successful `run`, exit zero: selected native observations executed and retained; not whole-case completion.
- Accepted-output count zero: not that no bytes arrived; rejected attempts may have emitted provisional bytes.
- Compiled opaque parser: admits all finite octet sequences; no structured-format or independent-parser claim; explicitly correlated with consumer.

## CLI commands

See [expert commands](cli.md#expert-commands) for signatures. Check `regen capabilities` for the features in your build.

- `compiled-descriptor`: exact compiled JSON descriptor and packaged common-schema/profile metadata; executes no provider. Observed members: `descriptor_utf8`, `common_schema_utf8`, `profiles_catalog_utf8`, `qualification: not_run`, `metadata_execution: none`.
- `site-descriptor`: observed: prints compiled site descriptor, its digest, profile and schema members with `qualification: not_run`.
  In 2.1, `common_schema_utf8` gives the `common:2` catalog and `processing_schema_utf8` gives the exact `regen.site-processing/1` companion schema.
- `executable-identity --root DIR --registration FILE --adapter-descriptor FILE [--json]`: checked registration identity, closure encoding and memory-control selection, with `execution: not_run` and `native_controls: not_launched`; executes no provider.
- `executable-build`: ordinary `build` plan/package/descriptor/runtime/source/request/output flags, plus `--registration FILE`, `--adapter-descriptor FILE` and `--adapter ID`; no retry. Complete argv: `cli-arguments.json` from `prepare-cli.py`.
- `executable-assure`: no-install byte-bound assurance experiments through the same registry/evaluator; no overall provider-controlled qualification. Flags: [`assurance.md`](assurance.md#supplied-provider-cli).
- `catalog --root DIR --catalog FILE [--json]`: inert, nonauthorizing listing ([Catalog metadata](#catalog-metadata)).

Observed without the `executable` feature: `catalog`, `executable-identity` and `executable-assure` refuse with diagnostic code `executable_unavailable` ("select the executable feature explicitly"), disposition `unsupported`, `installation: not_attempted`, exit 3. `compiled-descriptor` and `site-descriptor` run.

## Conformance commands

- Run against exact selected source and binary; retain their identities and output. Rust/toolchain/dependencies must already be available offline.
- `$PYTHON`, `$ENV_LAUNCHER`, `$REGEN`, `$CASES`: caller-selected absolute paths. `$CASES` must not exist; preparation creates it; all replacement experiments stay in that disposable directory. Run groups in order.

### Build the selected features

```sh
cargo +1.100.1 check --locked --offline -p regen-build --no-default-features
cargo +1.100.1 check --locked --offline -p regen-build --no-default-features --features executable
cargo +1.100.1 tree --locked --offline -p regen-build --no-default-features --features executable
cargo +1.100.1 build --locked --offline -p regen-cli --no-default-features --features executable --bin regen
```

### Transport library and `native_memory`

```sh
cargo +1.100.1 test --locked --offline -p regen-build --no-default-features \
  --features executable --lib executable::transport::regression_tests -- --nocapture
cargo +1.100.1 test --locked --offline -p regen-build --no-default-features \
  --features executable --lib executable::transport::measurement_tests -- --nocapture
cargo +1.100.1 test --locked --offline -p regen-build --no-default-features \
  --features executable --test native_memory
```

### Native adapter and raw worker tests

```sh
"$PYTHON" crates/regen-build/tests/executable/prepare.py "$CASES" "$ENV_LAUNCHER"
REGEN_EXECUTABLE_CASES="$CASES" REGEN_PARENT_SECRET=conformance-only-sentinel \
  cargo +1.100.1 test --locked --offline -p regen-build --no-default-features \
  --features executable --test executable -- --include-ignored --test-threads=1 --nocapture
```

Raw worker:

```sh
# Explicit Linux lifecycle fixture; choose an absolute disposable output path.
rustc +1.100.1 --edition=2024 -C target-feature=+crt-static \
  crates/regen-build/tests/executable/raw_worker.rs -o "$RAW_WORKER"
REGEN_RAW_WORKER="$RAW_WORKER" \
  cargo +1.100.1 test --locked --offline -p regen-build --no-default-features \
  --features executable --test raw_worker -- --include-ignored --test-threads=1 --nocapture
```

### Compiled and native assurance tests

```sh
cargo +1.100.1 test --locked --offline -p regen-build --no-default-features \
  --features json --test assurance -- --test-threads=1
cargo +1.100.1 test --locked --offline -p regen-build --no-default-features \
  --features json --test assurance_proof_regressions --test assurance_repairs \
  --test assurance_policy --test assurance_relation_api -- --test-threads=1
REGEN_EXECUTABLE_CASES="$CASES" \
  cargo +1.100.1 test --locked --offline -p regen-build --no-default-features \
  --features json,executable --test assurance \
  native_contextual_mapping_parity_and_rebound_endpoint_negatives \
  -- --ignored --exact --test-threads=1 --nocapture
REGEN_EXECUTABLE_CASES="$CASES" \
  cargo +1.100.1 test --locked --offline -p regen-build --no-default-features \
  --features json,executable --test assurance_repairs \
  native_parser_wire_evidence_and_host_stage_override_and_empty_mapping_loss \
  -- --ignored --exact --test-threads=1 --nocapture
```

### CLI fixture, catalog and identity

```sh
"$PYTHON" crates/regen-build/tests/executable/prepare-cli.py "$CASES" "$REGEN"
"$PYTHON" crates/regen-build/tests/executable/run-cli.py "$CASES"
"$REGEN" catalog --root "$CASES" --catalog catalog.json --json
"$REGEN" executable-identity --root "$CASES" --registration cli-json.registration.json \
  --adapter-descriptor cli-json.descriptor.json --json
```

### Fixture scripts

- `prepare.py`: Linux-only conformance preparation. Copies the selected Python binary and its actually imported stdlib files and startup landmark into an owned prefix as separately hash-bound runtime members; captures loaded runtime mappings; binds script/import/asset/launcher separately. Launch: supplied `env` executable, fixed `PYTHONHOME=` argv assignment naming that prefix, absolute Python interpreter, `-X utf8 -P -s -S -B` (UTF-8; no unsafe search, user/site loading or cache writes); no environment/PATH search. Also creates the `mapping-*` descriptors/registrations, `mapping-results.schema.json` and every named mode. Does not relax host environment clearing or file admission, run an unknown provider to discover metadata, or create implicit missing fixture aliases.
- Direct Python provider: implements framing itself; not a reusable client library. Ordinary finite corpus capped at 1 MiB aggregate input; blocked-output fault generates bounded chunks without a giant buffer.
- `prepare-cli.py`: renews only the `cli-json` fixture descriptor/closure, reads the selected ReGen's own compiled descriptor/package-owned metadata, writes a complete offline plan, sources and exact JSON argv vector. Does not invoke provider.
- `run-cli.py`: executes that vector without a shell, compares falsy/empty/null JSON output, checks native exit/EOF and disposable installation, then invokes inventory verification. Retains `cli-result.json` and `cli-verification.json` in the caller's case directory.

### Mapping fixture modes

The contextual fixture parses only the strict Boolean grammar (`false`/`true`, no whitespace/recovery), independently reconstructs all source/output occurrence fields and checks supplied ledgers. It compares actual values, not a producer equality flag or echoed report.

- `mapping-valid`: must agree with compiled checker's complete measurements, and fail preservation for a Boolean flip even when a second flip restores X.
- `mapping-empty`: deliberately returns a mapping pass with no checked pairs and no loss-authorization report.
- `parser-wire`: captures literal received INVOKE object bytes in bounded stderr.
- `parser-forged-phase`: rejects real malformed output while deliberately labeling its diagnostic `input`.
- Negative modes: substitute wrong endpoint group, unknown occurrence, replayed invocation, changed universe version or owner; require protocol rejection.
- `mapping-dimension-shape`: adds an illegal field to test the closed result schema; requires protocol rejection.
- The tests compare the invocation bytes and the stage and phase reported by the host; adapter diagnostics alone cannot establish these facts.

## Regression mapping

[`tests/executable.rs`](../../crates/regen-build/tests/executable.rs) checks the following behaviors. Run the [conformance commands](#conformance-commands) with the prepared fixtures.

- Replacement: false/empty/null preserved; launcher-only replacement rejected; explicit new package/descriptor/registration accepted and recorded; no host rebuild. The CLI fixture is a second invocation path.
- Negotiation: major/features/nonce/minimum mismatch and typed rejection, with native input-bytes-sent equal to zero.
- Incomplete output and failed exit: missing one of two required outputs; exit 7 after both outputs.
- Framing, Decoder/Session library tests: repeated/gap offsets, length/credit overrun, independently oversized metadata and DATA prefixes, reserved kind, duplicate JSON keys, banner, trailing frame, no EOF. Same-attempt companion: rejection stage, retained capacity, payload nonconsumption, identity joins. Library tests add checked offset overflow, stream/declaration/aggregate bounds, retained-capacity reuse, accepted-frame record absence.
- Credit and byte bounds: aggregate input/output ceilings; DATA with actually zero credit (zero-byte output declaration).
- Cancellation: finite slow-sink pipe backpressure, cancellation/late success, noncooperating descendant/group termination. Retain timing and native signal/reaping observations; check pipe and containment observations separately.

### Access, identity and report checks

- Ambient access, `regression_inherited_undeclared_descriptor_is_closed`: escaping/undeclared file lookup, network refusal, missing environment dependency, plus a separately successful cleared-environment case. The regression opens an undeclared sentinel at a non-CLOEXEC FD >=200 and requires provider output `closed`, not its contents.
- Catalog, the `catalog` CLI: signed-looking unregistered metadata stays unverified/inert.
- Schema and provenance, `regression_configuration_rejection_precedes_launch`, `regression_provenance_relational_admission`: `text/plain` input, combining/non-BMP/CRLF exact spans and full units; split-scalar, split-CRLF and wrong-digest coordinates reject at their intended phase. Configuration regression: distinguishes invalid config, malformed config and unsupported keywords, with no native observation. Provenance regression: accepts one byte-bound report; rejects unrelated invocation/operation, source/output artifacts, digests/ranges and unit-span mismatches; unsupported unit universes stay explicitly unsupported.
- Raw frames: exact `00 ff 0a 22 5c`, split frames, batched credit, empty streams, early provisional output, host-varying limits, a strictly narrower provider limit profile.
- Closure renewal: stable launcher plus separate script/interpreter/import/asset; each unauthorized change rejected, each explicitly renewed closure executed and recorded, without rebuilding ReGen.

### Pipe and fixture regressions

- Asynchronous write, common library regression: deterministically delays acknowledgement of an already-submitted prefix; checks literal wire bytes: original CREDIT, then separately framed CANCEL. On a Windows x86-64 runner the same library command also exercises the native `WritePort` worker with a bounded gate.
- Fixture restoration, `regression_fixture_restores_all_mutations_on_panic`: unwinds after changing three disposable fixture files; requires every original byte restored.
- stderr, `regression_stderr_is_bounded_untrusted_lossy_data`: invalid UTF-8 and quote/backslash/newline stderr stays bounded lossy data through JSON encoding.
- Raw worker, `tests/raw_worker.rs`: [Raw worker fixture](#raw-worker-fixture).
- Contextual mapping, `native_contextual_mapping_parity_and_rebound_endpoint_negatives`, `native_parser_wire_evidence_and_host_stage_override_and_empty_mapping_loss`: [Mapping fixture modes](#mapping-fixture-modes).

### Execution rules

- Prepare a fresh fixture root and run native cases serially with `--ignored`. The replacement and renewal tests restore bytes on normal return and on panic. Never reuse a damaged prefix. `--nocapture` prints native observation JSON.
- Test extracted packages and run native checks on each target. Workspace tests, Clippy and formatting checks do not exercise installed packages.

### Regression boundaries

- Missing or failed native observation: counterevidence, not a passed cell.
- Startup failure, or just any error, where a transport fault or protocol rejection was intended (framing, nonzero exit or mapping fault): no exercised fault.
- Framing tests: bounded native regressions, not RSS or whole-corpus qualification.
- Cross-compilation checks alone: configuration compiles; no process, pipe, permission, child-containment or loaded-runtime cell.
- Asynchronous-write regression on a Windows runner: authored wire-byte check through `WritePort`, not Windows runtime qualification.
- Raw worker fixture: process lifecycle, not a grammar oracle; launch failure: separate non-claim.
- Mapping fixture: a deliberately finite custom grammar, not all-profile coverage or native format qualification.
