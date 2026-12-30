<!-- SPDX-License-Identifier: Apache-2.0 -->
# `regen-db`

> [!NOTE]
> This package is the database library in the ReGen suite. For the `regen` command, install [`regen-cli`](../../crates/regen-cli/README.md) with `cargo install --locked regen-cli`. See the [installation guide](https://regen.critx.ai/guide/start/#install).

Read a typed snapshot or compare two database exports without connecting to a running database. Select the DB02 codec for snapshots and DB03 for schema and row comparisons. For a captured package, start with the [offline consumer](#actual-offline-consumer). For a text dump, choose a SQL reader below. Reading a dump does not produce a capture receipt.

Original ReGen code uses Apache-2.0; dependencies keep their own licenses.

## Read and write SQL dump text

Select `sql-sqlite` for `sqlite3 .dump` or `sql-pg` for plain `pg_dump`
input. Both features are optional. The reader extracts the native schema and
typed rows. Use `dump::scan` to send each row to a sink as you read it, or
`dump::read` to keep rows in memory with the source byte ranges of their cells.

Both readers count the statements and clauses they omit. If a table falls
outside the supported subset, the reader omits the table and all its rows.
`ReadDump::excluded` names each excluded table, gives its class and counts its
dump rows. An inline `DEFAULT` or `CHECK` instead counts as an omitted clause.
Set `ReadOptions::strict` to refuse those statements.

SQLite dumps a virtual table's definition and lists its storage tables as ordinary
tables. The typed dump data keeps those tables and their rows, not the virtual table.
The virtual table cannot be created again beside them: its storage names are
already in use. Strict reading refuses a dump that defines a virtual table.

`dump::write` emits ordinary tables, rows and key constraints as text. It uses
SQLite `INSERT` or PostgreSQL `COPY` regardless of the input spelling.
Use a UTF-8 SQLite database or a UTF8 PostgreSQL client with standard-conforming
strings. The SQLite writer uses a UTF-8 hex cast for text containing NUL.
SQLite 3.54.1 `.dump` truncates such text; a reader cannot restore the suffix.
The writer refuses cells whose type or decimal scale would change on load.

With `sql` enabled, `regen-cli` pairs these readers and writers with
`regen-formats` for [ordered table exchange](../../docs/formats.md#exchange-one-ordered-table)
between dumps and CSV, TSV, JSON, TOML or YAML, using checked chains where needed.
[Migration traces](../../docs/deployment.md#from-local-storage-to-postgresql)
link schema elements and cell values across SQLite and PostgreSQL dumps.

The adapters do not execute SQL, recover information a dumping tool omitted,
or create capture receipts. See the [statement subset and reference
versions](tests/dumps/subset.md) for the supported tool output.

## Exact contract

The frozen Db* definitions in `regen-core/contracts/common.schema.json` control
all wire shapes. [Canonical bytes](contracts/codec-spec.md#canonical-bytes) and
the [closed typed population](contracts/codec-spec.md#closed-typed-population)
define the policy in `contracts/codec-spec.md`. `contracts/profiles.json`
identifies this extension's profiles separately from the core format-profile
registry.

Select a semantic profile for the snapshot:

- `regen.db.pg-relational/1`: PostgreSQL 17 ordinary logical relations, qualified
  `pg_catalog` types and exact schema parameters; capture receipt binds actual
  minor/library/driver/locale and consistency evidence.
- `regen.db.sqlite-relational/1`: SQLite 3.51.3 or documented fixed descendant,
  per-cell storage classes and declared type/affinity/STRICT/WITHOUT ROWID.
- `regen.db.common-relational/1`: **explicit** optional `common-relational`
  feature and caller selection. Never an automatic comparison fallback.

`regen.db.typed-text/1` describes the layout, not the snapshot semantics.
Every DB SHA-256 is unprefixed lowercase hex. Table IDs use domain-separated,
length-framed schema and table name bytes. Inserting a table elsewhere does
not change the relative order of existing name pairs.

Schemas and rows use canonical JSON with UTF-8 key order, lowercase control
escapes, minimal integer metadata and exactly one final LF. Empty tables have
zero bytes. Rows sort by their complete canonical encoding and retain all
duplicates. The logical inventory binds schema and table bytes and counts.
It excludes capture metadata, receipt IDs, the snapshot itself, time and addresses.

Integers never pass through floating point. The decimal coefficient and
exponent retain scale. Floats retain IEEE bits and signed zero except that
NaNs normalize with explicit `nan_payload` loss disclosure. SQLite reals
must be finite.

PostgreSQL JSON retains the original text, including duplicate keys, large
numbers and exponent notation. JSONB uses a tagged tree with unique, sorted
object keys. The codec rejects unknown tags, schema fields or objects,
type conversions, malformed Unicode, noncanonical decoding, conflicting
identities and limit violations.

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

A run may use at most 32 MiB including row buffers and Vec headers. Merge
fan-in is at most 16 and live spool at most 2 GiB. Decoder, merge and output
admission must fit the remaining space within the 64 MiB reference RSS ceiling.
A row may use at most 16 MiB encoded and a cell at most 8 MiB decoded.
The codec charges metadata trees conservatively and rejects insufficient
space or fan-in before allocation. It does not retain the full row population.

The offline consumer selects a `HostRoot` payload spool for input snapshots
and accepted outputs. The default in-memory mode is also bounded. Sort scratch
and the host payload spool each have a 2 GiB ceiling, but the consumer charges
both to [one shared ledger](#shared-logical-custody-envelope). Final copies
must fit that ledger while retained payloads remain live, as well as their
input, output and evidence limits. Forward and inverse bytes together can
exhaust the shared quota before either operation reaches its individual limit.

If you also select installation, account for stage, backup and journal bytes.
The DB sort limit alone does not cover them. Measure peak RSS on the selected
target, including host metadata, Reports and source snapshots.

## Ordinary OperationProvider seam

Choose the provider by the scope of the operation. Whole-package Parse cannot
substitute for a one-artifact format check.

| Provider | Operation |
| --- | --- |
| `provider::CodecProvider::new(descriptor, supplied_scratch, adapter_limits)` | Parse (decode) or Serialize (encode) a complete package. |
| `provider::ComparatorProvider::new(descriptor, adapter_limits)` | Compare two complete packages. |
| `provider::FormatValidator::new(descriptor, adapter_limits)` | Parse one artifact without emitting outputs. |

Register them independently with `regen_build::ProviderRegistry` and the
observed package, descriptor and runtime identities. The host selects the
forward, inverse, comparator and extractor policies, records provenance and
byte observations, and manages staging, installation and recovery.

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

Use the [isolated validation contract](contracts/codec-spec.md#isolated-ordinary-format-validation)
to check one artifact's grammar and types. Encode, decode and compare still
verify the complete relational package, including native-evidence streams and
digests. Comparison keeps the two sides separate.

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

## Complete source-extraction assurance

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

### Read the compact reports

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

### Trace copied and normalized units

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

### Interpret the extraction result

Passthrough requires unchanged same-profile bytes and independently extracted
unit identities. For changed spellings, preservation remains unknown. Even a
complete report cannot establish general semantic equivalence, independent
review, native event authenticity or confinement. Without a pure inverse,
ReGen round-trip dimensions remain unsupported. A native import and recapture
supply separate observations, not ReGen invocation evidence.

If the full inventory and lineage exceed report, metadata, spool or consumer
limits, refuse the operation. The host still bounds each materialized buffer,
report admission and expanded ledger. It can refuse a file-backed report
before reaching the DB evidence ceiling. Retain the refusal rather than
dropping units to fit.

**Check it.** Test the public provider, configuration and records:

```sh
CARGO_INCREMENTAL=0 cargo test --locked --offline -p regen-db \
  --features source-extraction --test provider
```

## Bind the package and codec policy

Follow the [package transport contract](contracts/codec-spec.md#explicit-package-transport-and-descriptive-metadata)
for the order and identity of each package member. Supply the snapshot, schema,
tables, capture receipt and every artifact the receipt references for consistency
scope and native evidence. The receipt's `captured_inventory` contains only
schema and tables. It excludes logical identity, the snapshot and the receipt
itself. Retaining the native evidence bytes does not authenticate a live operation.

The frozen DbCodecPolicy binds the shipped specification digest and length,
common-schema identity, native semantic profile, ordering, escaping, numeric
and Unicode constants, losses, primary-output-only inverse policy and effective
limits. Unknown policies or versions cause rejection. For common comparison,
include the original native snapshot policies as explicit resources. The common
policy does not replace them.

### Encode the canonical inventory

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

### Decode and recover descriptive names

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

### Compare independent inputs

Every compare config requires two `comparison_inputs` inventories, each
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

Use `examples/offline.rs` to describe the registered providers, run the build
or evaluate a supplied package. Bring a captured package and freeze the plan,
policies and expected relation before evaluation. The consumer does not
generate database inputs or connect to a SQL server.

```text
cargo run -p regen-db --example db_offline -- describe PLAN_JSON CATALOG_JSON NEW_DB_SORT_SCRATCH NEW_OUTPUT_DIRECTORY NEW_HOST_PAYLOAD_SPOOL
cargo run -p regen-db --example db_offline -- run PLAN_JSON CATALOG_JSON NEW_DB_SORT_SCRATCH NEW_OUTPUT_DIRECTORY NEW_HOST_PAYLOAD_SPOOL
cargo run -p regen-db --example db_offline -- assurance PLAN_JSON CATALOG_JSON NEW_DB_SORT_SCRATCH NEW_OUTPUT_DIRECTORY NEW_HOST_PAYLOAD_SPOOL
```

Use new sort scratch, output and host spool directories for each invocation.
The final argument names a new spool in an existing private parent. Retained
artifacts and evidence stream through bounded `read_at` blocks. Control and
report JSON have separate bounds. Add `--features common-relational` when
explicitly selecting common projection.

### Describe the providers and bind the plan

The catalog is closed `{format,artifacts,policies}`, format
`regen.db.offline-catalog/1`; artifacts are `{artifact: ArtifactRef, path: absolute
host-local captured-file path}`, policies are `{node,artifact: policy-artifact-ID}`.
Paths stay on the host. Providers receive only immutable handles and metadata.

The consumer hashes the supplied bytes and its executable. Codec and comparator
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

1. Renew the policy specification digest and length from `SPECIFICATION_BYTES`.
   Renew configuration and validator bindings from the shipped byte constants.
   Retain the original native semantic and layout profile bytes.
2. Declare the schema resources and occurrence maps. Predeclare ordered `codec-N`
   outputs and Reports in the forward plan. Use only neutral
   `codec-N`/`reconstructed-N` ports in inverse configuration.
3. Reuse the original NativeReceipt, evidence bytes and canonical inventory.
   Do not relabel embedded references or substitute a new receipt.
4. Repeat `describe` after recompilation or any change to the catalog,
   configuration or media closure. Use fresh output, scratch and spool paths.

The consumer rejects missing or unsupported evidence grammars. For evidence
outside the supported metadata JSON and plain UTF-8 grammars, register a
caller-owned provider in the consuming application.

### Inspect results and diagnostics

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
No native DBC case, platform/RSS capacity, source qualification, domain acceptance
or external action is established by these source files. Original receipts and
independently frozen expected-case bytes must not be rewritten to force a pass.

The ordinary host retains descriptive names through the declared output-metadata
Report and full-reference matching remains strict. The leaf does not rewrite
NativeReceipt references or recover inverse source names from original access.

## Shared logical custody envelope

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

### Recover unresolved reservations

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
