# regen-db 2.0.0

Optional pure typed snapshot/text codec and independently selectable DB03
schema/row comparator. No SQL driver, SQL effects, capture/import connector, Git
access, network, source handles, SDK or durable engine. Minimal/default ReGen
consumers need not depend on this package. Original source is Apache-2.0;
dependency rights are separate.

## Exact contract

The frozen `regen-core/contracts/common.schema.json` Db* definitions control all
wire shapes. `contracts/codec-spec.md` pins the implemented canonicalization/type
policy; `contracts/profiles.json` is this optional leaf's exact profile identity.
Neither replaces or mutates the core format-profile registry.

Semantic profiles:

- `regen.db.pg-relational/1`: PostgreSQL 17 ordinary logical relations, qualified
  pg_catalog types and exact schema parameters; capture receipt binds actual
  minor/library/driver/locale and consistency evidence.
- `regen.db.sqlite-relational/1`: SQLite 3.51.3 or documented fixed descendant,
  per-cell storage classes and declared type/affinity/STRICT/WITHOUT ROWID.
- `regen.db.common-relational/1`: **explicit** optional `common-relational`
  feature and caller selection. Never an automatic comparison fallback.

`regen.db.typed-text/1` is layout, **not** snapshot semantic profile. Every DB
SHA-256 is unprefixed lowercase hex. Table IDs use domain-separated length-framed
schema/table name bytes; full tuple order is independent of insertion elsewhere.
Schema/rows use UTF-8-key canonical JSON with exact lowercase control escaping,
minimal integer metadata and exactly one final LF. Empty tables are zero bytes.
Rows sort by complete canonical encoded bytes; all duplicates survive. Logical
inventory binds exact schema/table bytes and counts, not capture metadata,
receipt IDs, snapshot self, time or addresses.

Integers never pass through floating point. Decimal coefficient and exponent
retain scale. Floats retain IEEE bits and signed zero; NaNs normalize with
explicit `nan_payload` loss disclosure. SQLite reals must be finite. PG json
retains original lexical text, including duplicate keys and large/exponential
numbers; it is not JSONB. JSONB's tagged tree has unique sorted object keys.
Unknown tags, schema fields/objects, type conversions, malformed Unicode,
noncanonical decoding, conflicting identities and bounds fail closed.

## Callable streaming APIs

- `schema::Schema::{admit,decode,canonical}`: closed native schema admission,
  table/column/constraint identities, ordinals, references, FK arity and key
  targets, exact engine flags/type population.
- `codec::encode_table`: bounded unsorted typed JSON row input to sorted canonical
  JSONL, with streamed SHA-256, count/byte inventory and normalization losses.
- `codec::decode_table`: strict canonical inverse to a per-row typed callback;
  validates the entire stream, ordering, multiplicity, types and final LF.
  The callback must not retain the complete dataset under the codec's RSS claim.
- `codec::decode_borrowed_table` lends the exact shared frozen `DbRow`/`DbCell`
  declarations, including full bounded JSONB trees. `views::{schema,snapshot,row}`
  accepts shared `DbSchema`/`DbSnapshot`/`DbRow` input, without a second borrowed
  facade. `Limits::{from_contract,contract}` preserves every frozen DbLimits field.
- `codec::{logical_inventory,verify_package}` and `logical_digest`: final sealed
  package/receipt closure and exact logical identity, including empty tables.
- `compare::{schemas,rows}`: independent typed field comparison, not comparison of
  re-encoded bytes/digests. It validates both complete canonical streams even
  after finding inequality. Decimal scale, sign-zero, native JSON lexical text
  and row multiplicity are significant. This is logical typed content, never SQL
  collation/application equivalence or proof of native live state.
- `common::project` (feature-gated): explicit /1 schema projection. PG ordinary
  int2/int4/int8/text/varchar/bytea or SQLite explicit STRICT INT/INTEGER/TEXT/BLOB
  with corresponding declared type and affinity. Source width/length checks
  precede projection; these native limits/durability are not common promises.
  No inferred bool/date/affinity, decimal/float
  conversion, defaults/collations, MATCH FULL, deferrability, SET DEFAULT or
  NULLS NOT DISTINCT. Names remain exact; no implicit `public`/`main` renaming.
  Common text excludes NUL, which native PostgreSQL text cannot represent.

`Budget` applies the effective minimum of host/adapter/pinned-policy limits and
checks cancellation/deadline. Individual allocation, row/tree, run, merge and
spool admission failures return `limit_exceeded`, never truncation or changed
ordering. Limits are qualification ceilings, not observed capacities.

### Scratch custody and memory

`sort::Scratch::create(path)` requires an explicitly supplied **new** directory
in a private stable caller-owned parent. Existing directories/symlinks reject.
The extension creates exclusive owned run files; no ambient temp directory,
PATH, environment or source-path discovery. Writes reserve the full attempted
append before I/O, including the 8-byte row header. A failed sort attempts to
remove its owned files before returning; only confirmed removal refunds a
reservation. Cleanup failure retains the failed file's full attempted charge;
dropping unresolved ownership poisons future admission in the shared scope.
The caller retains custody of the private parent.

Runs are bounded by 32 MiB (row buffers and Vec headers included), fan-in at most
16, live spool at most 2 GiB, with remaining decoder/merge/output admission within
the 64 MiB reference RSS ceiling. A single row is at most 16 MiB encoded and a
cell at most 8 MiB decoded. Insufficient working space/fan-in rejects before
allocation. Metadata trees are bounded and conservatively charged; no whole
row population is retained. Host input snapshots and accepted outputs now share
an explicitly selected `HostRoot` payload spool rather than whole-data Vec
retention; default in-memory mode is still intentionally finite. Host metadata,
Reports, source snapshots and sort scratch are **not free**. The offline consumer
separately prebinds DB sort scratch (at most 2 GiB), the shared host payload spool
(at most 2 GiB across original and generated bytes), and final emitted files
(up to the selected input/output/evidence inventory ceilings). If installation
is selected elsewhere, its existing stage/backup/journal custody is additional;
it is not silently charged to the DB sort quota. Retained forward/inverse bytes
may exhaust the shared host quota before the individual input/output ceilings:
that rejects rather than increasing caps or dropping information. These are
separate finite capacities, not a claim their maxima fit one 2 GiB quota or
the 64 MiB whole-process RSS ceiling. Measure peak RSS on the selected target.

## Ordinary OperationProvider seam

`provider::CodecProvider::new(descriptor, supplied_scratch, adapter_limits)`
serves whole-package Parse (decode) and Serialize (encode).
`provider::ComparatorProvider::new(descriptor, adapter_limits)` serves Compare.
`provider::FormatValidator::new(descriptor, adapter_limits)` separately serves
the ordinary host's **one-artifact, zero-output Parse** checks. Codec Parse is
not a format-validator substitute. They are independently selected ordinary
providers, not aliases/shims/second runtimes. Register them with the existing
`regen_build::ProviderRegistry` and
actual package/descriptor/runtime identity observations. Use existing assurance
forward/inverse/comparator/extractor policy, provenance/byte observations and
host staging/installation/recovery; do not replace those with a DB verified bool.

Configuration is the closed `contracts/config.schema.json`: `format`, `action`,
`snapshots` (one ID for encode/decode, two for compare), `codec_policy` resource
ID, explicit `common_projection`, `limits`, and exact `outputs` declarations.
Compare additionally requires explicit `comparison_dimension`, either
`semantic_round_trip` or `forward_domain_validation`; the latter also requires
the ordinary policy's bound expected relation. Codecs reject that compare-only
selection. The provider never impersonates host structural reconciliation.
All bytes come from `ArtifactReader`; output goes only to `OutputSink`.
Schema/profile/result policy resources must be explicitly supplied offline and
hash-bound. Config binds `regen.db.config/1`; descriptor result schema binds
`regen.db.result/1`; versions are `1.0.0`. Semantic/layout profile digests bind
exact leaf `PROFILES_BYTES`, not the core registry or layout-as-semantics.

### Isolated parser selection

Validator configuration binds the exact `contracts/validator-config.schema.json`
under `regen.db.validator-config/1`. Its descriptor carries the frozen wire's
nonempty media/profile alternatives in both input and output slots; alternatives
constrain types, not invocation cardinality. Supply configuration,
validator/result/profile schema bytes and the frozen common schema explicitly
as resources. The actual one-artifact input, operation profile, advertised
media/profile and configuration pair must all agree. The Parse invocation emits
neither primary outputs nor Reports and accepts the host's existing
zero-cardinality output expectation without weakening it.

Select one callable config per media/profile in each node closure:

- `relational-metadata`: `application/json` under the exact PG/SQLite/common
  profile. The actual `format` selects schema or snapshot validation; one union
  grammar avoids ambiguous parsers for the shared pair. Schema validation checks
  real native types/constraints/FKs; snapshot validation checks local inventory,
  references, digests, policy binding and omissions, **not referenced bytes**.
- `capture-receipt`: JSON under the exact receipt profile. Checks real local
  receipt grammar, native/profile consistency, evidence reference identities and
  captured inventory/count bindings, **not native event authenticity or closure**.
- `snapshot`: JSON under `regen.db.snapshot/1` with exact DB profile-resource
  bytes. This is the same local closed snapshot grammar, for a separately
  declared snapshot profile rather than the shared semantic-profile pair.
- `capture-request`: JSON under `regen.db.capture-request/1` with exact DB
  profile-resource bytes. Checks the closed request, IDs, selection digest,
  supported profile/consistency vocabulary and every native limit. It does not
  authenticate the selected source, establish capture or grant Read authority.
- `table`: `application/x-ndjson` under exact typed-text layout. Supply
  `table_schemas:[{"schema":"schema-resource","artifacts":["source-table","codec-1"]}]`.
  Each explicit occurrence selects one declared Data schema resource (role
  `schema`, exact native profile); the table is selected by actual artifact role.
  This avoids ambiguous per-table configs under the shared layout. It reads only
  the selected schema, validates it, then performs native type/width/nullability
  checks through the actual row machinery. `canonical:true` additionally enforces
  canonical JSONL spelling/framing/order; `false` admits supported source
  noncanonical/unsorted rows without emitting a normalized payload.
- Caller-owned, non-DB evidence can explicitly select `metadata-json` for
  `application/json` or `utf8` for `text/plain`, with its own exact profile bytes
  declared as a Schema resource. Metadata JSON is the closed integer-metadata
  JSON grammar, **not arbitrary fractional/exponential JSON**. UTF-8 checks the
  entire stream including split scalars and requires `canonical:false`.
  Neither grammar is an opaque pass or a native receipt qualification. Other
  pairs require a genuinely registered caller grammar and remain held otherwise.

All configs include `format`, `grammar`, `media_type`, exact `profile`, `canonical`
and `limits`. Non-table configs reject `table_schemas`. Unknown/null selectors,
duplicate occurrence mappings, absent schema resources, changed bytes, wrong
descriptor/config/profile bindings and invalid types reject. The inverse's
table map names only its neutral `codec-N`/`reconstructed-N` occurrences and
independent schema resources, not original handles or descriptive labels.
See the complete [auxiliary contract](contracts/codec-spec.md).

Successful isolated Parse establishes only that artifact's selected local
grammar/type validity. Actual encode/decode/compare retain complete relational
verification, native-evidence stream/digest checks and independent side custody.

### Complete source-extraction assurance

Select the optional `source-extraction` feature for
`provider::{SourceExtractor,SourceGrammar}` and complete standard codec reports.
Index is not the validator's Parse operation. Each extraction configuration
binds `regen.extract-config/1`, the exact input profile, the preselected
universes, `include_unexecuted_branches:true` and
`malformed_intervals:"retain_unknown"`. Supply the exact
`regen-formats::CONFIG_SCHEMA_BYTES`, `regen_core::COMMON_SCHEMA_BYTES` and
`regen_core::COMPACT_SOURCE_UNITS_SCHEMA_BYTES` as explicit Schema resources.
The Index descriptor's result schema and its `source-units` declaration bind
`urn:regen:compact-source-units:2`, not the ordinary formats result schema.
Metadata and typed-row grammar are explicitly installed; typed rows stream
through the owning DB structural parser and retain the native depth-64 JSONB
population without increasing a generic JSON parser's depth. Extraction retains
supported original row spelling; the separately selected format validator owns
canonicality requirements. Separately selected operations are not independent
parser implementations: they reuse the owning DB parser/row machinery.

For `regen_build::assurance::evaluate_bound`, predeclare every original
occurrence in `extractor`, `extractor-1`, … and every non-report primary output
in `output-extractor`, `output-extractor-1`, …, with exact single-artifact ports.
The sealed input order is schema, tables, receipt evidence as returned by
`records::receipt`, receipt, snapshot. The codec policy is an explicit resource,
not an extra package input. Encode declares distinct ordered `codec-N` primary
outputs, then logical-inventory/output-metadata and the complete ordered trio
output-inventory/dispositions/provenance. Standard reports are selected together,
not synthesized by a consumer. Their two concurrently streamed reports require
at least two open output streams. Register actual serialized descriptors and
observed package/runtime identities; share the host payload store and scratch
byte ledger. Retain all original inputs/resources and resulting evidence,
including the implementation bytes, for supplied-receipt consumers.

The selected byte/lexical/syntax/typed populations remain complete. Lexical
leaves retain Unicode scalars, punctuation, escapes, spaces/tabs, CRLF and final
line endings, with every byte partitioned exactly once. Empty artifacts retain
their byte/lexical/syntax/typed roots; syntax parents do not inflate the lexical
denominator. Large streams never substitute whole-file synthetic lexical leaves.

The source report is the lossless array carrier
`["regen.source-units.compact/2", artifact, universe_version, ...rows]`;
rows are `[universe_code, occurrence, [start,end] or null, path]`. Codes `0..5`
select source bytes, lexical/trivia, syntax, typed values, domain obligations and
program branches. The exact single-artifact input supplies shared ownership;
the core `regen.unit/1` identity helper reconstructs the same full unit IDs.
Dispositions use
`["regen.dispositions.compact/2", universe_version, source_artifacts, output_artifacts, reasons, ...rows]`.
Each row is `[source_reference, disposition, output_references, policy or null, reason_index]`.
References are canonical `owner/universe_code/occurrence` decimal strings, not
paths. The owner selects the respective complete artifact dictionary.
The host checks exact dictionary owners, full occurrence keys and reason
indexes against independent ledgers. Every logical unit/disposition remains;
shared immutable metadata and indexed flags avoid repeated retained allocations.
Original report bytes remain evidence; these carriers do not amend the frozen
common `UnitRef` or `DispositionRecord` shapes.

Codec result declarations still bind the exact `regen.db.result/1` schema.
Its compact disposition branch references
`urn:regen:compact-dispositions:2`; supply the original
`regen_core::COMPACT_DISPOSITIONS_SCHEMA_BYTES` alongside the common/result
schemas in the explicit resource closure. Declaring a schema ID without its
exact admitted bytes cannot satisfy this reference.

Unchanged same-role/media/profile artifacts emit one whole-artifact `Copy`
edge plus every per-unit passthrough disposition, rather than duplicating
whole `UnitRef` values in every row/edge. The host compares actual passthrough
ranges before joining the span-only edge through a bounded sorted
source/target occurrence index. It requires exact owner IDs/digests,
containment, equal parent widths and corresponding relative offsets.
Containment alone, or equal bytes in another occurrence, establishes no origin.
The join supports origin accounting, not syntax/typed semantic preservation.

Changed spelling emits a `Normalization` edge for every actual output unit,
with that exact target unit/span and its whole source artifact as contributor.
This records origin, not a source-to-target semantic mapping or preservation
claim. Canonical schema/snapshot buffers are borrowed; changed table output is
captured as it is emitted, under the same scratch/host byte ledger. The native
receipt's expected identity only selects whether capture is needed: final actual
output must still match its complete canonical inventory. Captures are sealed
by observed length, read back with full digest verification, and released only
after their owned file is closed and removed. No second transformation or
unbounded in-memory table copy supplies these origins.

Provenance retains the frozen `regen.provenance/1` wire shape. Host schema
admission, origin reconciliation and supplied-receipt verification process its
complete edge array one record at a time. Exact operation/invocation bindings,
source and target ownership, aggregate node/depth limits and selected report
ceilings still apply. A large normalization can exhaust the full provenance
report ceiling; it fails rather than dropping origins or increasing the bound.

Passthrough claims bind actual unchanged same-profile bytes and independently
extracted unit identities; changed spellings remain unknown. A complete
denominator/report is not universal semantics, independent review, native event
authenticity or a proof of confinement. Selecting no pure inverse leaves the
ReGen round-trip dimensions unsupported, even if a native consumer separately
imports into a database and recaptures it. Native acquisition/readback
observations must remain separate, not impersonate ReGen invocation evidence.
Complete inventories may exhaust report, metadata, spool or consumer-specific
custody bounds; refuse rather than narrowing universes or dropping lineage.
Compact encoding does not remove generic host per-buffer materialization,
report-admission or expanded-ledger bounds. A complete report can be refused
before the DB evidence ceiling even when its payload is file-backed; retain
that counterevidence rather than relabeling partial work as assurance.

**Check it.** Test the public provider, configuration and records:

```sh
CARGO_INCREMENTAL=0 cargo test --locked --offline -p regen-db \
  --features source-extraction --test provider
```

This command is a rerun instruction, not an execution or qualification claim.



The codec policy is the frozen DbCodecPolicy shape. It binds the exact shipped
specification digest/length and frozen common-schema identity, selected native
semantic profile, exact ordering/escaping/numeric/Unicode constants, losses,
primary-output-only inverse policy and effective limits. Unknown policy/version
rejects. Common comparison additionally requires the original native snapshot
policies in the explicit resource set; the selected common policy does not
replace native provenance.

Input package consists of snapshot plus schema, tables, capture receipt and the
receipt's complete consistency-scope/native-evidence artifact closure. The
receipt's `captured_inventory` contains **only schema/tables**, never logical
identity, snapshot or receipt self. Native evidence is retained and byte-bound,
not interpreted as proof that a live native operation happened.

Encode requires `output_layout:"codec-ordinals/1"` and exact predeclared
`codec-0` through `codec-(N-1)` output occurrence IDs. Package order is schema,
tables in **canonical schema order**, receipt-ordered evidence, capture receipt,
snapshot; logical-inventory/output-metadata Reports follow. Declare those output
ordinals in canonical order even when the original snapshot/table inputs are
reordered. Encoding rearranges only borrowed source references for that binding,
retaining every original artifact and associating each output with its actual
source. All output IDs must be distinct from held inputs/resources/configuration,
including copied evidence/receipt/schema. No host IDs are assigned from claims.

Canonical schema/table content uses the original embedded package identities
and names; only external occurrences are new. Source schema/table spelling/order
may be noncanonical, as before. The supplied NativeReceipt must already bind the
complete final **canonical** schema/table inventory. Its own bytes, embedded
references and evidence bytes are never rewritten to fix an occurrence collision.
Final canonical schema bytes stay exact through ordinal transport and inverse;
this does **not** promise byte recovery of noncanonical source schema whitespace.
Semantic roundtrip and host original-byte roundtrip remain independently measured.
Do not report a byte-roundtrip pass merely because canonical typed content agrees.
NaN normalization still requires the existing explicit native loss disclosure.

Decode verifies the complete package before emitting neutral `reconstructed-N`
primary occurrences in that same order plus logical/metadata Reports. Sealed
input mode and explicit ordinal mode share that one reconstruction path.
Receipt/schema/evidence/snapshot package bytes and embedded references stay exact.
Typed consumers use `decode_borrowed_table` or `decode_table`; no entire-dataset
materialization or schema/value stringification is introduced.

Both codec actions predeclare the explicit `output-metadata` Report under the
selected `regen.db.result/1` schema, carrying the unchanged `OutputInventory`.
It lists only the actual complete primary package, with real final lengths and
hashes and desired descriptive names retained from sealed source references.
The ordinary host admits all Reports, verifies every non-name field against
completed payload observations, and atomically attaches valid names before
format/relational validation. Duplicate names may describe distinct byte-bound
IDs; names never authorize paths or alter original metadata. Full native
capture-receipt references remain exact and are never rewritten to make a
comparison pass. Comparator behavior/result shape is unchanged.

Inverse codec transport is an explicit decode-only
`input_layout:"codec-ordinals/1"` selection: unnamed `codec-N` inputs and neutral
`reconstructed-N` declarations bind the complete positional
schema/tables/evidence/receipt/snapshot closure from actual P. No original
ID/name/digest is a configuration hint; strict ordinary full-reference matching
and frozen host inverse exclusions remain unchanged. Labels encoded in P can
describe reconstructed handles, but the snapshot's own absent self-name cannot
be recovered. Native receipt/snapshot bytes and references are not rewritten.
See the selected `contracts/codec-spec.md` ordering/mapping contract.

Every compare config now requires two `comparison_inputs` inventories, each
with explicit `layout` (`sealed-package/1` or `codec-ordinals/1`) and ordered
`artifacts` IDs including snapshot last. They must be disjoint and exactly cover
the actual combined inputs. Both package verification and row comparison use
separate closed readers, so X' embedded original IDs cannot read X instead.
Unknown layouts, incomplete/overlapping/reordered/changed bindings reject;
self-consistent differing reconstructed rows produce semantic `fail`.


Compare emits one ordinary `DimensionResult` report with role `comparison`,
dimension explicitly selected as semantic round trip or forward domain validation,
typed-content pass/fail and exact comparison artifact inventory. Host validation
uses its separately bound selected comparator/expected relation; no correlated F/I cycle
or provider success is promoted to host byte equivalence or native observation.

All declarations must match expected roles/counts/media/profile/kinds exactly.
Schema/table/receipt/evidence/snapshot outputs are primary; logical inventory,
output metadata and comparison are reports. Unknown/missing prerequisites reject; partial output is quarantined
by the ordinary host. Stable errors preserve frozen DB codes and ordinary
dispositions; native conflict/commit-unknown remain native receipt outcomes,
never SQL effects of this provider.

## Actual offline consumer

`examples/offline.rs` is a first-party registry/build/assurance consumer, not a
mock DB, generator or SQL bridge:

```text
cargo run -p regen-db --example db_offline -- describe PLAN_JSON CATALOG_JSON NEW_DB_SORT_SCRATCH NEW_OUTPUT_DIRECTORY NEW_HOST_PAYLOAD_SPOOL
cargo run -p regen-db --example db_offline -- run PLAN_JSON CATALOG_JSON NEW_DB_SORT_SCRATCH NEW_OUTPUT_DIRECTORY NEW_HOST_PAYLOAD_SPOOL
cargo run -p regen-db --example db_offline -- assurance PLAN_JSON CATALOG_JSON NEW_DB_SORT_SCRATCH NEW_OUTPUT_DIRECTORY NEW_HOST_PAYLOAD_SPOOL
```

The final argument explicitly names a new host spool in an existing private
parent, separate from DB sort scratch and output custody. Registry selection is
explicit; retained artifacts/evidence stream through bounded `read_at` blocks,
not whole-payload materialization. Small control/report JSON remains bounded.

Add `--features common-relational` when explicitly selecting common projection.
The caller supplies a genuine captured package and precommitted plan/policies/
expected relation. The catalog is closed `{format,artifacts,policies}`, format
`regen.db.offline-catalog/1`; artifacts are `{artifact: ArtifactRef, path: absolute
host-local captured-file path}`, policies are `{node,artifact: policy-artifact-ID}`.
Paths stay entirely host-side; only immutable handles/metadata enter providers.
The consumer hashes actual supplied bytes and its executable. Codec/comparator
descriptors derive from the plan's finite declared media closure, with exact
media/profile alternatives deduplicated independently of operand multiplicity.
The enabled common comparator additionally advertises its selected common
semantic profile without relabeling native operands or adding a dummy input;
this does not broaden the codec descriptor. Validator alternatives come only
from exact plan-declared **Data** configurations present in the catalog under
`regen.db.validator-config/1`, not their schema resource or unrelated catalog
entries. Include at least one such configuration.
`describe` writes all three exact descriptors (`db-codec`, `db-comparator`,
`db-validator`) and implementation bindings, which the caller uses in the final
plan. Select `db-validator` Parse as the evaluation extractor, and declare its
callable bindings as `format-validator` resources for every other input/output
pair. Do not select whole-package codec Parse as that extractor.

For an actual supplied native package: renew policy specification digest/length
from `SPECIFICATION_BYTES`; renew config/validator bindings from the shipped
byte constants and retain the unchanged native semantic/layout profile bytes;
declare the exact schema resources and occurrence maps;
predeclare the ordered `codec-N` outputs and Reports in the forward plan, and
only neutral `codec-N`/`reconstructed-N` ports in inverse configuration. Reuse the
original NativeReceipt/evidence bytes and actual canonical inventory, never
relabel their embedded references or fabricate a replacement receipt. Re-run
`describe` after recompilation or any catalog/config/media closure change, using
new output/scratch/spool paths. The ordinary consumer rejects missing/unsupported
evidence grammars; add a real caller-owned provider in a consumer application
when the supplied evidence is neither supported metadata JSON nor plain UTF-8.

`run` uses ordinary build; `assurance` uses `evaluate_bound_observed` and preserves
rejection artifacts, AssuranceReport, final inventory and reconstruction.
Successful assurance writes a separate bounded `provider-diagnostics.json`
native companion; it does not add fields to the frozen AssuranceReport.
Failures transfer the scoped diagnostic inventory through `EvaluationFailure`
before the registry leaves scope. Stderr retains the original `code: message`
line and, when meaningful observations exist, a bounded
`provider_diagnostics: <JSON array>` line with actual stage/invocation bindings.
Companion-encoding failure is explicitly reported rather than silently
substituting an empty inventory. Native diagnostics are observations, not
accepted primary outputs or independent proof.

The output directory must be new; no source/native effects or output replacement
are done. The runtime manifest records a declared closure, not independently
observed loaded-library custody or isolation qualification.

## Acceptance and boundaries

Source tests cover exact integer widths/extrema, decimal scale, canonical NaNs,
signed zero, canonical base64, UUID, lexical JSON/JSONB distinction, Unicode and
invalid surrogates, duplicates/nonminimal metadata, empty tables, multiplicity,
external merge/spool cleanup, cancellation, canonical framing, schema identity,
logical digest tampering, independent wrong-value comparison, ordinary provider
reconstruction and explicit common projection. Authored ordinary-host regressions
add distinct forward occurrences, genuine one-artifact parser admission, native
cell-type/width/framing/order rejection before package execution, neutral typed
inverse, local-valid/relationally-invalid separation, wrong reconstruction despite
selfconsistent per-side receipts, and noncanonical source-schema compatibility.
Check formatting, run Clippy and workspace tests, then exercise the ordinary and native cases with the selected inputs.

The pure codec and comparator and native capture/import/Git evidence are separate.
No native DBC case, platform/RSS capacity, source qualification, Domain Acceptance
or external action is established by these source files. Original receipts and
independently frozen expected-case bytes must not be rewritten to force a pass.

The ordinary host retains descriptive names through the declared output-metadata
Report and full-reference matching remains strict. The leaf does not rewrite
NativeReceipt references or recover inverse source names from original access.

### Shared logical custody envelope

`regen_core::ByteLedger` is an effect-free, explicitly selected logical byte
counter with opaque, non-cloneable, nonserializable leases; it grants no file
authority. A cloned ledger/store handle does not duplicate the byte charge.
Standalone `Scratch::create` and host store constructors select independent
scopes. Composed consumers must instead pass the **same** ledger:

```rust,ignore
let custody = regen_core::ByteLedger::new(plan.limits.spool_bytes);
let scratch = regen_db::sort::Scratch::create_shared(sort_path, custody.clone())?;
let store = root.payload_store_shared(spool_name, plan.limits, custody.clone())?;
registry.set_payload_store(store);
```

The supplied `db_offline` ordinary consumer uses one ledger capped at the minimum
of the selected plan and existing DB ceilings, with no cap increase. It covers:

1. Original/resource snapshots, growing/retained output payloads and actual
   retained assurance evidence. Payload handles share custody; a distinct owned
   payload reserves its own exact bytes. Diagnostic metadata/memory accounting
   remains a separate admission bound, not another spool allowance.
2. Each sort run's headers and rows, including full partial-write attempts.
   Old runs remain charged throughout merge alongside the new run. File removal,
   not invocation return or on-disk length, releases the attempted reservation.
   `Scratch::live_bytes()` remains the DB-local attempted charge; the ledger's
   `retained_bytes()` also includes the other composed owners.
3. Final artifact and metadata copies while accepted payloads remain alive.
   Each entire copy is reserved before create/write. Its durable-output handoff
   is successful complete write/hash (for artifacts), file synchronization and
   parent synchronization. Only then does that file leave transient custody.
   These independent create-new files do not constitute transactional replacement.
   Failure refunds only after confirmed removal and parent synchronization;
   unresolved cleanup poisons all future admission to this scope.
4. Generic host installation automatically uses `AcceptedGeneration::custody()`.
   Before journal creation or stage writes it reserves all new stage bytes,
   existing output bytes transitioning into backup/recovery custody, and the
   exact immutable journal length. It conservatively retains this reservation
   until explicit successful `HostRoot::recover_shared(..., Cleanup, ..., &custody)`:
   exact output readback, owned stage/backup/journal removal and parent
   synchronization define the durable-output release boundary.

Reopened live `HostRoot` handles for the same explicitly authorized canonical root
share retained installation custody, reject cross-ledger reuse while unresolved,
and do not reserve the same files twice. Failed or uncertain host attempts retain
their reservation. Dropping the last live root handle with unresolved custody
poisons its ledger rather than refunding. There is no ledger reset.

After all handles are lost or a process restarts, `recover_shared` explicitly
re-admits the actual authorized journal/stage/backup bytes and any renamed new
output still under recovery custody **before** recovery mutations. An unchanged
old durable output is not newly charged. Inability to bound/admit residuals
rejects and poisons the selected scope; no rename/deletion occurs. The standalone
`recover` convenience selects retained root custody or a new independent scope;
composed callers must choose `recover_shared`. The in-memory ledger is not a
persistent disk monitor or crash-recovery receipt. Explicit authorized recovery,
not fresh work or a serialized token, resolves retained state.

Pre-existing durable caller/native source files are not newly owned transient
copies. No global disk/process-RSS accounting, filesystem metadata overhead,
ambient volume discovery or native qualification is claimed. Existing DB
memory, row/run/fan-in and host memory/stream/output ceilings still apply;
independent 2 GiB ceilings are never additive permission in a composed scope.
Whole-process/process-tree memory and simultaneous custody qualification require
measurements on the native target.
