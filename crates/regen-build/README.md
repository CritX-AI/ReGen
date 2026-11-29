<!-- SPDX-License-Identifier: Apache-2.0 -->
# regen-build

A parser-independent supplied-provider DAG, staged output acceptance and explicit
native host installation/recovery. No default features are enabled. `json` adds
the baseline transforms and JSON plan/control routes; `executable` independently
adds explicit local worker registration/transport. This is not a durable scheduler.

## Choose a consumer seam

For ordinary JSON work, use `baseline` or the CLI's `select`, `extract-text`,
`project`, `rename`, `collect`, `order`, `index` and `resolve` commands. For an
explicit graph of compiled operations, supply providers to `ProviderRegistry`,
complete byte-bound declarations and an admitted plan to `evaluate`. Non-JSON
providers use the same registry, not a second data-specific scheduler.

`DeclarationStorage`, `StagingSink` and `AcceptedGeneration` separate provisional
streams from a complete accepted inventory. A poisoned, duplicate, undeclared or
unfinished stream cannot become a successful generation. `PayloadStore` permits
explicit bounded memory/file custody. `assurance` composes selected experiments;
a report does not establish all-profile qualification or external authority.

## Installation is a separate host action

`host::HostRoot::authorize` selects an exclusively controlled root. Capture and
bind source bytes before pure evaluation. `HostRoot::install` stages and reads
back every accepted output before replacing the dedicated destination tree. Its
`InstallObservation` distinguishes old, new and uncertain outcomes, synchronization
and pending cleanup. Retained journals require an explicit `recover` action.
Never treat an existing output path as proof that installation completed.

Path checks are not descriptor-relative no-follow opens; hostile concurrent
ancestor replacement is not excluded. Keep valuable files and inputs out of
replaceable output directories. A logical byte ledger is not an OS sandbox,
process RSS meter or universal disk quota.

## Explicit workers

The optional `executable` module pins a selected runtime closure and uses bounded
framed transport. Catalog inspection is inert metadata; executable inspection
itself executes code. Nothing is discovered through PATH, installed, retried or
registered implicitly. Read the full
[executable adapter guide](../../docs/agents/adapters.md) before enabling it.

See [the offline API example](examples/offline.rs),
[baseline declarations and recovery](../../docs/agents/operations.md),
[integration assumptions](../../docs/agents/architecture.md) and the generated local
API reference. Source availability is not native platform qualification.

## Export an original supplied receipt fixture

Run the example from a checkout.

The explicit finite Boolean experiment example observes the actual executing
package, runs the native assurance SDK once and exports its original report,
manifest, invocation and complete artifact/resource/output/evidence bytes:

```sh
CARGO_INCREMENTAL=0 cargo run --locked --offline --release -p regen-build \
  --features json --example receipt_fixture -- /tmp/new-receipt-fixture identity
```

The destination must not exist. `flip` instead of `identity` runs the actual
finite inverse counterexample; its reported failures are not rewritten. The
original schemas and all reports remain byte-exact. `source-index.json` uses
`regen.receipt-fixture/1` as an example-only source map, with native artifact
metadata and distinct `report`, `manifest`, `invocation` occurrence IDs. It is
not a new production receipt protocol or an authority record.

The example shares the genuine finite producer/capture source with
`tests/verification.rs` through `examples/support/receipt.rs` and
`tests/support/assurance.rs` in the repository. It uses
the actual executable bytes, never a synthetic package identity. Every artifact
must fit 8 MiB, the index 1 MiB, the complete closure 64 MiB and the mapped
population 255 (reserving one consumer input source). Oversized debug or release
executables are refused rather than replaced or silently granted larger custody.
`--release` is a size prerequisite, not proof that a particular binary fits.

Artifact export uses a fixed buffer, incremental SHA-256 and an exact EOF probe;
the emitted digest must match original native metadata before success is printed.
Files and the destination are created new, never replaced. A failed write,
changed source or digest/length mismatch leaves any fresh partial output intact
and reports no completion; there is no blanket cleanup or durability claim.

The finite grammar/comparator is a fixture, not all-profile semantics or
independence qualification. Unknown, unsupported and not-run dimensions remain
exactly those native dispositions. Supplied receipt admission neither repeats
the experiment nor establishes independent assurance, Domain Acceptance or
external-action authority.
