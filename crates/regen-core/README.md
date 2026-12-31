<!-- SPDX-License-Identifier: Apache-2.0 -->
# `regen-core`

> [!NOTE]
> This package is the contract library in the ReGen suite. For the `regen` command, install [`regen-cli`](../regen-cli/README.md) with `cargo install --locked regen-cli`. See the [installation guide](https://regen.critx.ai/guide/start/#install).

Use `regen-core` to pass an artifact between a reader, a provider and an output
sink without losing the identity of the original bytes. The crate enables no
features by default. Select `evidence-zip` to read and write complete run records.

## Start here

Capture the supplied bytes with `ArtifactStorage::capture`. Keep `ArtifactStorage`,
`BindingStorage` and the backing bytes alive while the frozen contract views
borrow them. When a consumer receives the bytes, use `verify` to compare them
with the retained identity. `sha256` and `StreamHasher` identify raw bytes,
not normalized text or a filename.

Read bounded ranges from explicit handles through `ArtifactReader`. For immutable
slices, use `BorrowedReader`. Limit caller-owned serialization with `BoundedBytes`
and send declared provisional streams to `OutputSink`. The host chooses where
to install the outputs.

## Contracts and limits

`contracts` defines the frozen shared types for artifacts, providers, operations,
provenance, assurance and output inventories. The package supplies the exact
bytes in `COMMON_SCHEMA_BYTES`, `PROFILES_BYTES` and
`EMPTY_INVENTORIES_SCHEMA_BYTES`. A resource ID does not authorize a fetch.

Start with `Limits::bounded()` and lower any ceiling as needed. `validate()`
rejects zero and values above the bootstrap ceilings. `ByteLedger` and
`ByteLease` account for the logical bytes you select, not process RSS or
machine-wide disk usage.

The compact carriers store source units once and refer to them by occurrence.
`COMPACT_SOURCE_UNITS_SCHEMA_BYTES` and `COMPACT_DISPOSITIONS_SCHEMA_BYTES`
define `regen.source-units.compact/2` and `regen.dispositions.compact/2`.
`COMPACT_PROVENANCE_SCHEMA_BYTES` defines `regen.provenance.compact/1`.
The `regen.run-summary/2` record states whether the conversion grouped
lexical units and gives the byte threshold for grouping.

`TRANSFORMATION_METRICS_SCHEMA_BYTES` (`regen.transformation-metrics/1` and `/2`,
`regen.transformation-metrics-set/1` and `/2`) and `ELEMENT_TRACE_SCHEMA_BYTES`
(`regen.element-trace/1` and `/2`) define the closed metrics and trace schemas.
See `contracts/fixtures/measure/` for validated examples and
[transformation metrics](../../docs/agents/metrics.md) for field definitions;
`regen-formats` computes the records, and these schemas may still change between releases.

`graph` validates typed capability/artifact/domain graph data. A graph describes
supplied occurrences and findings; it neither executes dependencies nor grants
authority. Rendering belongs to the optional renderer.

Four [bounded Kani harnesses](../../docs/agents/qualification.md#bounded-rust-checks)
check these contracts. One in `src/compact.rs` checks span lengths. Three in
`src/evidence/accounting.rs` check disposition totals, trace populations and
the exact comparison required for byte restoration.

## Consumer assumptions

Assign a new artifact ID when the bytes change. Preserve exact numbers without
rounding them through floating point, and keep unknown and lost provenance
distinct. Compiled providers share the host process and its privileges; these
contracts do not sandbox them.

See the [architecture](../../docs/agents/architecture.md),
[baseline API examples](../../docs/agents/operations.md) and
[verification strategy](../../docs/agents/qualification.md). The assembled local
API reference is generated from this crate's actual public declarations.
