<!-- SPDX-License-Identifier: Apache-2.0 -->
# `regen-build`

> [!NOTE]
> This package is the build library in the ReGen suite. For the `regen` command, install [`regen-cli`](../regen-cli/README.md) with `cargo install --locked regen-cli`. See the [installation guide](https://regen.critx.ai/guide/start/#install).

Evaluate a graph of supplied providers and install its outputs as one generation. The default build separates scheduling from file installation and recovery. Enable `json` for baseline transformations and JSON plans, or `executable` to register local workers.

## Choose a consumer seam

For ordinary JSON work, use `baseline` or the CLI's `select`, `extract-text`,
`project`, `rename`, `collect`, `order`, `index` and `resolve` commands.
To evaluate a graph of compiled operations, register the providers in
`ProviderRegistry` and pass complete byte-bound declarations and an admitted
plan to `evaluate`. JSON and non-JSON providers share the registry and scheduler.

`DeclarationStorage`, `StagingSink` and `AcceptedGeneration` separate provisional
streams from a complete accepted inventory. A poisoned, duplicate, undeclared or
unfinished stream prevents acceptance. Use `PayloadStore` to bound payloads in
memory or on disk. `assurance` runs the selected experiments against the
supplied populations and relations.

## Installation is a separate host action

Choose a root you control exclusively with `host::HostRoot::authorize`. Capture
and bind source bytes before pure evaluation. `HostRoot::install` stages and
reads back every accepted output before replacing the dedicated destination tree.

Read `InstallObservation` to determine whether the old or new generation is in
place or the outcome is uncertain. Check synchronization and pending cleanup
separately. An existing output path cannot tell you whether installation
completed. Retained journals require an explicit `recover` action.

Path checks are not descriptor-relative no-follow opens; hostile concurrent
ancestor replacement is not excluded. Keep valuable files and inputs out of
replaceable output directories. A logical byte ledger is not an OS sandbox,
process RSS meter or universal disk quota.

## Explicit workers

Inspect catalog metadata without starting a worker. Inspecting an executable,
by contrast, runs code. The optional `executable` module pins the selected
runtime closure and uses bounded framed transport. It never searches PATH,
installs, retries or registers a worker implicitly. Read the full
[executable adapter guide](../../docs/agents/adapters.md) before enabling it.

On `linux-x86_64` and `linux-aarch64`, `linux-process-group-trusted/1`
supervises trusted workers as a process group. Windows uses a job object
(`windows-job-trusted/1`) for trusted workers. On macOS, `macos-seatbelt/5`
confines the worker to the registered resources and system dependencies.

See [the offline API example](examples/offline.rs),
[baseline declarations and recovery](../../docs/agents/operations.md),
[integration assumptions](../../docs/agents/architecture.md) and the generated local
API reference. Source availability is not native platform qualification.

## Export an original supplied receipt fixture

From a checkout, choose a destination that does not exist. This finite Boolean
experiment observes the running package, invokes the native assurance SDK once
and exports the original report, manifest and invocation along with every
artifact, resource, output and evidence byte:

```sh
CARGO_INCREMENTAL=0 cargo run --locked --offline --release -p regen-build \
  --features json --example receipt_fixture -- /tmp/new-receipt-fixture identity
```

Use `flip` instead of `identity` to run the finite inverse counterexample and
retain its failures. The export preserves the original schemas and reports
byte for byte. `source-index.json` uses `regen.receipt-fixture/1` as an
example-only source map with native artifact metadata and distinct `report`,
`manifest`, `invocation` occurrence IDs. It defines neither a production receipt
protocol nor an authority record.

### Check the export limits and outcome

The example and `tests/verification.rs` share the producer and capture code in
`examples/support/receipt.rs` and `tests/support/assurance.rs`. The export must
fit 8 MiB per artifact (including the running executable), 1 MiB for the index
and 64 MiB for the full closure. At most 255 sources can be mapped, leaving one
consumer input slot. Use `--release` to reduce executable size; the exporter
refuses oversized binaries even in release mode.

Artifact export uses a fixed buffer, incremental SHA-256 and an exact EOF probe;
the emitted digest must match original native metadata before success is printed.
Files and the destination are created new, never replaced. A failed write,
changed source or digest/length mismatch leaves any fresh partial output intact
and reports no completion; there is no blanket cleanup or durability claim.

The grammar and comparator cover this finite fixture only. Keep the native
unknown, unsupported and not-run dispositions distinct. Admitting the supplied
receipt neither repeats the experiment nor establishes independent assurance,
domain acceptance or external-action authority.
