# ReGen typed relational codec policy /1

Semantic profiles are `regen.db.pg-relational/1`, `regen.db.sqlite-relational/1`, and explicitly selected `regen.db.common-relational/1`. Layout is `regen.db.typed-text/1`; canonicalization is `regen.db.canonical-json/1`. DB SHA-256 values are unprefixed lowercase hex. Unknown versions reject. This specification is an offline policy binding, not a claim of native capture or qualification.

## Canonical bytes

UTF-8 without BOM; object keys ordered by UTF-8 bytes; no insignificant whitespace. Arrays preserve order. Escape quote and backslash; encode every U+0000–001F as lowercase `\u00xx`; emit other Unicode scalars literally. No normalization or invalid surrogates. Envelope duplicate/unexpected keys reject. Metadata is minimal signed integer tokens only (no negative zero); database numbers are tagged. Nonempty schema and every row end in exactly one LF; empty tables contain zero bytes. Decode rejects noncanonical spelling, blank records, unsorted rows, missing LF and CRLF.

Tables sort by `(schema_name,table_name)` UTF-8 byte tuple. Table ID is `table-` followed by SHA256(UTF8(`regen.db.table-file/1\n`) || u32be(schema UTF-8 length) || schema UTF-8 || u32be(table UTF-8 length) || table UTF-8); filename adds `.jsonl`. Columns have contiguous zero-based ordinals, unique names and explicit nullability/native type parameters. Constraint names are unique; at most one primary key; column references are unique, exist and preserve order. Foreign keys have equal arity and reference a matching ordered primary/unique key. Constraints sort by complete canonical bytes. Rows sort by complete canonical encoded bytes, retaining every duplicate, not physical/key/collation order.

Logical inventory has exactly format/profile/schema/tables. Format is `regen.db.logical-inventory/1`; schema has exactly sha256/bytes; tables have exactly id/rows/sha256/bytes in schema table order. Logical digest is SHA256(UTF8(`regen.db.logical-inventory/1\n`) || canonical inventory INCLUDING final LF). Include empty tables and multiplicity. Receipt, time, server identity, logical digest and snapshot self are excluded. Capture receipt captured_inventory contains exactly schema/tables and binds the complete final canonical inventory. All package references belong to the exact sealed inventory; no extra files. Raw byte identity, logical identity and native observation are separate.

## Closed typed population

Cells: null `{t}`; bool `{t,v}`; int `{t,v}` with minimal signed integer string checked against int2/int4/int8 or SQLite/common int64; decimal `{c,e,t}` with minimal coefficient <=1024 digits excluding sign and absolute exponent <=1024, preserving coefficient/exponent/scale; float `{bits,t,width}` with width 32/64 and fixed lowercase big-endian IEEE hex bits, preserving signed zero. All NaNs normalize to sign-clear quiet `7fc00000` or `7ff8000000000000`; disclose `nan_payload` loss. SQLite reals are finite 64-bit only. Text is exact Unicode scalar sequence; bytes use canonical padded RFC4648 base64 including zero unused bits. UUID uses fixed lowercase hyphenated form. Date has signed `days` string since 2000-01-01 in finite PostgreSQL range. Timestamp/instant have signed `us` strings since 2000-01-01T00:00:00 civil/UTC respectively, finite PostgreSQL range and declared precision, without session timezone inference. JSON has original valid JSON text `v`, preserving lexical duplicates/whitespace/numbers. JSONB has tagged `v` tree with kinds null/bool/string/decimal/array/object; decimal value has c/e; object entries have key/value, unique UTF-8-sorted keys; arrays preserve order.

PostgreSQL ordinary relations: pg_catalog bool/int2/int4/int8/numeric/float4/float8/text/varchar/bytea/uuid/date/timestamp/timestamptz/json/jsonb. Finite exact numeric only. Precision, scale, varchar character length, timestamp precision and UTF-8 byte limits checked separately. No arrays, domains, enums, composites, extension types, interval, money, infinite dates/times, arbitrary DDL, defaults, identity, sequences, generated expressions, CHECK/custom index/collation, triggers, views, routines, privileges or executable schema fields. SQLite retains declared type/affinity/STRICT/WITHOUT ROWID and per-cell null/integer/real/text/blob storage classes. No inferred bool/date or hidden-rowid reconstruction.

Common projection is optional and explicitly selected: checked int64, exact text/binary, nullability and primary/unique/foreign keys. PostgreSQL int2/int4/int8/text/varchar/bytea ordinary tables, or SQLite explicit STRICT INT/INTEGER/TEXT/BLOB with corresponding declared type and affinity, project. Source-native width/length validation happens before explicit projection; native width/length/durability are not common-profile promises. SQLite declaration tokens match their explicit STRICT types case-insensitively, not by inferred affinity. No native default/collation or decimal/float/date/bool conversion. Reject SET DEFAULT, MATCH FULL, deferrable or initially deferred FKs, NULLS NOT DISTINCT and unsupported native objects. Schema/table/column names remain exact; no implicit cross-engine renaming. Native enforcement/application equivalence is not inferred.

Common text excludes NUL, which native PostgreSQL text cannot represent. JSONB's decoded-cell bound is aggregate across its complete tree's UTF-8 strings/object keys and numeric coefficients, not a separate allowance for every child. Comparison's total-row/input-byte ceilings cover both supplied sides; already immutable source data is never replayed as a success substitute after exhaustion.

## Explicit package transport and descriptive metadata

Encode reads exact sealed input references. Forward configuration must select
`"output_layout":"codec-ordinals/1"`: predeclared `codec-0` through `codec-(N-1)`
are distinct host output occurrences in the package order below. Their metadata
retains role/media/profile and observed final bytes/digests, not source IDs.
Every output ID (including Reports) must be disjoint from held input/resource/
configuration IDs. Decode emits `reconstructed-N` occurrences, never reuses input
IDs. No host ID is inferred from provider claims.

Embedded schema/table/receipt references retain the native package identities
and descriptive names. Canonical schema/table bytes and complete final inventory
must match the unchanged supplied NativeReceipt. Input schema whitespace/key
order may still normalize during encode; this does not promise byte recovery of
noncanonical source schema. It is the final NativeReceipt-bound canonical schema,
not every source spelling, whose bytes stay exact in ordinal transport/inverse.
Semantic comparison and host original-byte comparison remain separate.

Accepted names travel only in the predeclared
`output-metadata` Report under `regen.db.result/1`, carrying the unchanged
`regen.outputs/1` OutputInventory. It covers the complete actual primary package
with observed final lengths/digests. The ordinary host validates all Reports,
then checks exact ID/role/kind/media/profile/length/digest and attaches only valid
names atomically before format/relational validation. Names are data, not paths,
authority, byte identity, original access, or a replacement for native receipt
references. Core full-reference equality is unchanged.

Every codec emits primary package members in this order: schema; tables in
sealed snapshot/schema table order; consistency-scope evidence followed by each
first-occurring native-evidence identity in receipt order (the existing exact
duplicate-reference rule is unchanged); capture receipt; snapshot. Logical
inventory and output-metadata Reports follow, outside P. This order is part of
the explicit transport binding, including for empty tables or empty schemas.

Decode may explicitly select `"input_layout":"codec-ordinals/1"`.
Absence selects exact sealed inputs in the same complete package order;
both modes emit neutral reconstructed occurrences. Unknown/null values reject, with no
automatic name/ID mismatch fallback. In ordinal mode the entire input sequence must be unnamed
`codec-0` through `codec-(N-1)` in that emitted order, with the one `snapshots`
selector equal to the last alias. Read the snapshot and penultimate receipt only
through those actual held aliases; derive all original schema/table/evidence/
receipt references from those P bytes, never configuration or originals.
Require the exact complete one-to-one positional closure, valid unique decoded
identities, and exact role/media/profile/length/digest compatibility. Missing,
extra, reordered, wrong-role or changed-byte bindings reject. Existing bounded
stream readers verify actual EOF/digests and typed content, not digest equality
as a substitute for reading.

This mode's first N output declarations are source-neutral
`reconstructed-0` through `reconstructed-(N-1)` in the same order, with the
preserved roles/media/profiles, followed by exactly the logical-inventory and
output-metadata Reports. Labels encoded in P may describe these new transport
handles. The snapshot cannot contain its own ArtifactRef/name, so its
reconstruction name is explicitly absent; no name is invented or obtained from
the inverse invocation. Copy snapshot/native receipt bytes and their embedded
references unchanged. A bounded DB-local reader exposes exact decoded references
only over their authorized positional aliases. It never weakens core equality,
uses hash-only/ambiguous matching, imports original IDs/names/digests into inverse
configuration, falls back to ambient context, or gains access to X.

Compare requires exactly two explicit `comparison_inputs` objects:
`{"layout":"sealed-package/1"|"codec-ordinals/1","artifacts":[...]}`
in the same package order, with `snapshots[i]` equal to that side's last ID.
The actual transport IDs are explicitly predeclared; ordinal comparison sides
may name released X or `reconstructed-N` handles rather than inverse `codec-N`
handles. Their inventories must be disjoint and their union exactly the
invocation's input inventory, admitted before package/policy/schema payload
reads. Unknown layouts reject. Each side derives its own closure solely from
its own snapshot/receipt. Sealed layout requires full reference matching;
ordinal layout excludes only transport ID/name in the explicit positional
binding. Both retain every other reference field and actual stream checks.
Each side's closed reader is used throughout receipt/evidence/schema/table
verification **and** typed row comparison. The comparator never resolves X'
embedded original IDs against X inputs in the combined context. A genuinely
self-consistent changed reconstruction must produce semantic `fail`; stale
bindings reject. Frozen comparison dimensions/result shape are unchanged.

## Isolated ordinary format validation

`FormatValidator` is separately registered Parse with an empty output descriptor.
It accepts exactly one held artifact and either no expected outputs or the host's
zero-cardinality `primary_optional` expectation; it emits no primary, support or
Report payloads. Its exact schema is `regen.db.validator-config/1`, result schema
is `regen.db.result/1`, and its configuration explicitly binds `media_type`,
`profile`, `grammar`, `canonical` and DB `limits`. Supply exact schema resources
for validator configuration, result, profiles and frozen common definitions, plus
the configuration artifact. Effective host/adapter/config minima apply. Descriptor
inputs and invocation profile must match the artifact's actual media/profile.

`relational-metadata` admits `application/json` under the exact PG/SQLite/common
semantic binding. Its `format` discriminator selects actual schema validation
(types, ordinals, constraints and FK targets) or closed snapshot metadata
validation (references, inventory identities/counts, policy/digests and omissions).
It is one union grammar because schema and snapshot share a media/profile pair.
`capture-receipt` admits `application/json` under the exact receipt binding,
checking the complete local receipt grammar, native/profile consistency, evidence
reference identities and captured-inventory/count bindings, without reading any
referenced package/evidence bytes or claiming a native event.

`table` admits `application/x-ndjson` under exact typed-text layout. Its one
`table_schemas` array contains closed `{"schema":resource_id,"artifacts":[ids...]}`
groups. Occurrence IDs are unique across the complete explicit map. Every group
admits a declared Data resource with role `schema`, JSON media and exact native
profile; only the selected occurrence's schema bytes are read and checked.
Select its actual table by the input role, then reuse the real typed row validator.
`canonical:true` additionally checks canonical spelling, LF and complete row order;
`false` checks supported unsorted/noncanonical source rows and native types without
emitting normalized bytes. Shared layout across tables is not permission to pick
an arbitrary schema. A forward map may explicitly name source and codec occurrences;
an inverse map names only neutral codec/reconstructed occurrences and independent
schema resources, never original source handles or descriptive names.

Caller-owned non-DB evidence may explicitly select `metadata-json` (the strict DB
metadata JSON grammar: minimal integer metadata, no fractional/exponent numbers,
duplicate-key rejection, valid Unicode and optional canonical spelling) or `utf8`
(`text/plain`, complete streaming UTF-8 checks, `canonical:false`). Its exact
caller profile bytes must be a declared Schema resource with that profile binding
and digest. This is a caller-selected grammar, not opaque success, arbitrary JSON
acceptance, evidence interpretation or native qualification. DB profiles cannot
select these weaker evidence grammars. Other media/profiles need an actual separately
registered caller-owned grammar provider; absent/unsupported selections remain held.

No isolated Parse establishes package closure, logical identity or equality.
Encode/decode/compare still verify the complete sealed/ordinal relational package,
including actual receipt/evidence/schema/table streams and independent comparison
of both sides. Config/validator/specification bindings must be renewed from the
changed auxiliary bytes. Native semantic/layout profile bytes and frozen core
schema/signatures remain unchanged, so no existing NativeReceipt is rewritten.


## Bounds and effects

Effective minima of host, adapter and policy before allocation. Ceilings: control/schema 1/8 MiB; frame 1 MiB; 1024 artifacts/diagnostics; 256 tables/columns; 1,000,000 total rows; identifier 256 UTF-8 bytes; decoded cell 8 MiB; encoded row 16 MiB; coefficient/exponent 1024; depth 64; aggregate input+resources/output 1 GiB each; evidence 16 MiB; RSS 64 MiB; spool 2 GiB; sorted runs 32 MiB; merge fan-in 16; reserve remaining 32 MiB for decoding/heap/output. Insufficient memory/fan-in/spool or arithmetic overflow rejects before allocation. Deadline 300 s and cooperative cancellation, checked per bounded read/row/merge. Native capture/statement/lock ceilings are 120/30/2 s, cancellation grace 5 s. These are qualification ceilings, not observed capacity. No whole-dataset buffer. Scratch is explicitly caller-supplied in a private stable parent and owns only new files; no ambient tempdir, environment, PATH or source capabilities. Host buffering must be assessed separately for whole-invocation RSS.

The codec emits or validates bytes and typed rows. The comparator is independently selected and compares typed schema/row fields, not codec digests/re-encoding. Ordinary host retains provenance, byte comparisons, inverse/comparator selection, AssuranceReport, quarantine, staging and installation/recovery. No SQL driver, SQL execution, native capture/import, Git/index access, credentials, network, durable engine or external action.

Stable DB error codes: unsupported_type/unsupported_schema_object map unsupported; inconsistent_snapshot/schema_changed/duplicate_identity/canonicalization_mismatch map invalid_input; bounded exhaustion maps limit_exceeded. Native target_conflict/migration_required/unsafe_target/trust_required and commit_unknown remain native receipt outcomes, not pure effects. No retry or fallback; partial staged output never establishes success.
