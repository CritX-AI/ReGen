<!-- SPDX-License-Identifier: Apache-2.0 -->
# regen-core

Shared byte identities and borrowed contracts for ReGen 2.0. This crate owns no
filesystem, HTTP client, concrete parser, SQL connection, model runtime or durable
executor. Its default feature set is empty.

## Start here

Use `ArtifactStorage` and `BindingStorage` as owning backing storage for frozen
borrowed contracts. `ArtifactStorage::capture` observes supplied bytes;
`verify` checks actual bytes against the retained identity. `sha256` and
`StreamHasher` identify raw bytes, not normalized text or a filename.

`ArtifactReader` supplies bounded ranges from explicit handles. `OutputSink`
accepts declared provisional streams; it does not choose installation paths.
`BorrowedReader` holds immutable supplied slices, while `BoundedBytes` bounds
caller-owned serialization. `ByteLedger`/`ByteLease` account selected logical
byte custody; they do not measure process RSS or machine-wide disk usage.

## Contracts and limits

`contracts` owns the frozen shared artifact, provider, operation, provenance,
assurance and output-inventory shapes. `COMMON_SCHEMA_BYTES`, `PROFILES_BYTES`
and `EMPTY_INVENTORIES_SCHEMA_BYTES` are package-owned exact resources. Resource
IDs do not authorize fetching. `Limits::bounded()` gives bootstrap ceilings;
`validate()` rejects zero or values above those ceilings. A caller can select
smaller positive bounds, not claim larger supported capacities.

`TRANSFORMATION_METRICS_SCHEMA_BYTES` (`regen.transformation-metrics/1` and
`regen.transformation-metrics-set/1`) and `ELEMENT_TRACE_SCHEMA_BYTES`
(`regen.element-trace/1`) are the closed schemas of the two measurement
records, with validated example instances under `contracts/fixtures/measure/`.
The `/1` record shapes may change between releases. `regen-formats` computes the records and
[transformation metrics](../../docs/agents/metrics.md) defines every member.

`graph` validates typed capability/artifact/domain graph data. A graph describes
supplied occurrences and findings; it neither executes dependencies nor grants
authority. Rendering belongs to the optional renderer.

## Consumer assumptions

Keep backing bytes alive for borrowed views. Do not reuse an artifact ID for
changed bytes or round exact numbers through a floating-point universal value.
Retain unknown/lost provenance honestly. Pure compiled code shares its process
and privileges; the contracts are not a sandbox.

See the [architecture](../../docs/agents/architecture.md),
[baseline API examples](../../docs/agents/operations.md) and
[verification strategy](../../docs/agents/qualification.md). The assembled local
API reference is generated from this crate's actual public declarations.
