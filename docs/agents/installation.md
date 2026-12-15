<!-- SPDX-License-Identifier: Apache-2.0 -->
# Installation and recovery

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Getting started: installing ReGen](../start.md).

On exit 8, stop writing to the destination. Check the final [installation state](#installation-states), even if the transformation completed. If a journal remains, run `regen recover --root ROOT --output DIR --action observe --json` before choosing a [recovery action](#recover-actions).

This page covers installation of generated files. For the `regen` program, install the `regen-cli` package with `cargo install --locked regen-cli`. For a prebuilt executable or the tested systems, see [Install ReGen](../start.md#install).

## Evaluation versus installation

During evaluation, the provider writes provisional streams through declared, bounded sinks. Completion requires the full output inventory, exact identities, the selected validation and no poisoned or unfinished stream. Installation has a separate [outcome](#installation-states). The presence of a file alone does not establish success. See the [CLI contract](cli.md#exit-codes) for exit codes and output channels.

### Acceptance checks

`StagingSink` accepts declared opaque or custom outputs without assuming a particular data parser. It checks unique handles and IDs, aggregate and per-stream bytes, total streams (including ended streams), simultaneous open streams, buffer capacities and replacement peaks, diagnostics, completion and required outputs. A failed operation poisons the sink even if the provider ignores the error and reports completion.

Across successive nodes, the DAG checks aggregate byte, stream and diagnostic limits and each node's actual output cardinality. The host authorizes destinations independently of provider names. It rejects ASCII case collisions, path-prefix conflicts, trailing-dot ambiguity and reserved device names.

Installation maps each accepted output exactly once. To install only a final subset, create a separately scoped accepted generation.

## Payload custody

`ProviderRegistry` defaults to bounded `PayloadStore::memory()`. Use `StagingSink::new` for memory mode or `StagingSink::with_store` to choose a store explicitly. Ordinary and assurance capture use the same immutable payload implementation and registry store as generated outputs and format-check Reports.

For file-backed payloads, call `registry.set_payload_store(root.payload_store("new-relative-spool", limits)?)`, also available through `&ProviderRegistry` in JSON and executable composition callbacks. The CLI equivalent is `--payload-spool NEW_RELATIVE_DIRECTORY` ([expert commands](cli.md#expert-commands)). Choose a new directory under the authorized root, with an existing private, stable parent. Keep it separate from the installation, output, stage, backup and journal trees. Neither ordinary nor assurance capture selects a store through a temporary directory, environment or `PATH`.

### Account for live payloads

With held `open_build_inputs` handles, the evaluator can hash and freeze exact streams once in 64 KiB blocks without an earlier whole-input capture. It checks declared length, EOF, digest and cancellation. File mode keeps no whole-data `Vec`; reads of policies, configurations, schemas and declarations still require bounded materialization.

- Separate ceilings: original input/resource totals; accepted-output totals.
- `spool_bytes`: shared by all live source and output payload files; also bounded by each writer's effective selected limit. Failed partial appends stay charged until confirmed payload cleanup.
- File count: at most store's `artifacts + resources + streams`, and `4096 * live_files <= min(store_memory, effective_memory) / 16`.
- Held physical ingress independently admits `artifacts + resources` entries, 4096 bytes per entry, within memory/16.
- Memory payloads: capacities and replacement peaks share memory/4; source snapshot bytes also within memory/8.
- Sink and DAG metadata, per-stream, aggregate, diagnostic and completion bounds still apply. All are ceilings, not a promise that every combined maximum fits.

### Read and release payloads

- `AcceptedArtifact::read_at(offset, buffer)` streams held bytes. `read_bytes(maximum, cancellation)` checks caller maximum, borrows already-charged memory without copying. `AcceptedGeneration` implements `ArtifactReader`.
- Owned materialization also admits creating invocation's memory/8 limit, actual `Vec` capacity included; no silent materialization of a large file.
- Streaming consumers: inventory verification, generated and inverse readers, installation. Installation hashes bytes written into owned stage before commit, then keeps readback, journal and recovery path.
- Unix payload files unlink under their held owner; other platforms close before owned-path deletion.
- Failed close or unlink keeps full attempt charged and poisons future admission: unresolved path or handle blocks admission even for empty payload with zero reservation.
- Adopted host evidence: same store-level resident-capacity, handle and metadata ceilings.
- Best-effort `Drop` is not crash recovery or OS memory or isolation guarantee. Whole-process RSS and platform failure behavior need measurements on the target system.

## Byte ledger

Use `regen_core::ByteLedger` when several native components must charge retained bytes to one allowance. The ledger has no filesystem, parser or web dependency. It accounts for reservations, not machine-wide disk use, RSS or measured peaks. Memory, metadata and stream limits still apply independently.

- Share: pass same ledger to `PayloadStore::memory_shared(limits, ledger)` or `root.payload_store_shared(name, limits, ledger)` and to extension scratch owners. Independent default constructors select independent scopes.
- Cloned handles do not reserve again; actual owned payload or evidence copies, and sort headers and rows, do.
- Every accepted generation retains its store's ledger (`generation.custody()`).

### Retain the reservation through recovery

Before changing files, the installer reserves space for the whole new stage, the old output's backup and recovery transition, and the exact journal, in addition to live payloads. The reservation stays while the journal remains.

Only a successful `recover_shared(output, Cleanup, limits, &ledger)` releases the reservation. It requires exact readback, cleanup of owned recovery files and parent synchronization before the caller takes custody of the durable output. `Observe`, `FinishNew`, `RestoreOld` and failed or uncertain cleanup keep the reservation.

- Live handles reopened on same explicitly authorized root share custody and reject cross-ledger reuse. Dropping last unresolved owner poisons further admission instead of manufacturing capacity.
- After restart or loss of all handles, `recover_shared` re-admits actual retained journal, stage and backup bytes and any renamed new output before recovery effects. Unchanged old durable output is not newly charged.
- Recovery admission failures perform no recovery effects. Later failures keep existing layout reservation: corrected explicit action can proceed without poisoning unrelated custody.
- Standalone `recover` uses retained custody or new independent scope; composed callers select `recover_shared` explicitly.
- `regen-db` offline consumer: reserves each final physical copy; releases only at its documented file-plus-parent synchronized durable handoff. Earlier durable files remain if later copy or report fails; no directory transaction.
- The ledger neither persists recovery authority nor lets a caller reset the allowance.

## Installation sequence

1. Write the complete accepted generation to a sibling stage.
2. Inventory the existing output before replacement.
3. Bind both complete trees in a bounded private `regen.installation/2` recovery journal. The journal identifies files and directories, including empty directories, before either commit rename.
4. Commit the renames, read back the installed tree, synchronize it and clean up.

### Journal ownership and interruptions

- Journal location (*observed*): `.regen-recovery-<output name>.json` beside output directory: output `ek` gives `.regen-recovery-ek.json`, `nest/out` gives `nest/.regen-recovery-out.json`. Observation's `recovery` member is this root-relative path.
- Journal members (*observed*): `format`, `output`, `stage`, `backup`, `before`, `after`, `phase`.
- `regen.installation/1` journals fail closed; not read as complete ownership evidence.

Transformation and precommit failures preserve the previous output. After journal creation, a failure returns the observed outcome (old, new or uncertain), synchronization and cleanup status, and a locator for retained recovery state. Do not assume a rollback.

Cleanup cannot assume that shorter replacements, unaccounted empty directories or incomplete stage files belong to the candidate. Unresolved ownership is a conflict. Recovery never silently overwrites divergent user changes. An incomplete journal stays in place and cannot authorize automated cleanup.

Deterministic `InstallHooks` exercise stage writes, journal, rename, sync and cleanup boundaries and explicit recovery. Failure injection is not a production CLI flag.

## Installation states

Ordinary commands with `--json` report `installation_initial` at install time and `installation` after completion. Use the latter to decide what to do next. Its *observed* members are `outcome` (`old`, `new`, `unchanged`, `uncertain`), `synchronized`, `cleanup_pending`, `recovery` (journal path or `null`) and `error`.

| Observation | Meaning | Exit | Permitted next action |
| --- | --- | --- | --- |
| `installation: "not_attempted"` | Refused before installation; prior output byte-identical, no journal created | 2 to 7 | Correct input, rerun |
| `new`, `synchronized: true`, `cleanup_pending: false`, `recovery: null`, `error: null` | Complete; no journal | 0 | Any, including another install into same output with changed input |
| Same with `recovery: "<journal>"` | Complete; journal retained as receipt (expert commands, `finish-new`) | 0 | `recover --action cleanup` once receipt is not needed; until then another install into that output refuses with `recovery_required` (*observed*) |
| `unchanged`, `synchronized: true`, `recovery: null` | Output already held exactly the accepted tree; no journal, stage or write | 0 | Any |
| `new`, `synchronized: false` or `cleanup_pending: true` | Visible tree new; durable synchronization or cleanup not established | 8 | Inspect; then `finish-new` or `cleanup` per observed trees |
| `old` with `error` | Previous output in place; nothing installed. *Observed* errors: `recovery_required` (journal already exists; untouched), `output_parent` (parent missing). Both: `synchronized: false`, `cleanup_pending: true`, `recovery: null` | 8 | `recover --action observe`, or create parent |
| `uncertain` | Sync, readback or cleanup ambiguity after interruption or cleanup error | 8 | Retain journal; `recover --action observe`; choose one explicit action. Do not rebuild into that output |

- Exit 8, ordinary commands (*observed*): result keeps `disposition: completed` and `transformation: completed`. Message text: [CLI contract](cli.md#output-channels).
- On failure, `recovery: null` means only that this result carries no locator. A pre-install failure can leave an existing journal untouched, and synchronization can remain uncertain after journal removal. Inspect the output and run `recover --action observe` if a journal is present.

## Receipts and automatic completion

- Ordinary (`select`, `extract-text --pointer`, `project`, `rename`, `collect`, `order`, `index`, `resolve`, `normalize`, `convert`, `graph`, `render`, `site`; *observed* also `init`, `run`, `roundtrip`, `diagram`): completes only its own verified receipt. `installation_initial.recovery` names journal; `installation.recovery` is `null`.
- Expert (`transform`, `extract-text --selection`, `build` and the other expert build commands): retains receipt while reporting synchronized and clean, until caller runs `recover --action cleanup`.
- Watch (`watch`, `preview`): each good generation replaces `current/` through ordinary staged installer; later session reuses healthy watch output.

Completion of an ordinary command's receipt:

- Guard: only when this invocation's install reports `new`, synchronized, no pending cleanup, no error. A pre-existing journal fails the install closed before the guard.
- Action: existing `recover --action cleanup` implementation (`report_installation` path); same output can then be installed again without manual cleanup.
- Never automatic: retry, adoption, `finish-new`, `restore-old`, or cleanup of old, uncertain, foreign or pre-existing state. Inspection and recovery decision stay with caller.
- Completion failure: reports actual final observation and exits 8 although installation already changed output. Hard cleanup error is retained as uncertain, unsynchronized and cleanup-pending with initial journal path; never `installation: not_attempted` after effects.
- Cleanup observation may report synchronization uncertainty after removing journal, with null recovery path.

## Recover actions

```text
regen recover --root DIR --output DIR
    [--action observe|finish-new|restore-old|cleanup] [--capacity bounded|large] [--json]
```

Start with `observe`. Choose `finish-new` or `restore-old` only if the retained trees support that action. Keep the journal until the intended complete tree is synchronized and you can account for the obsolete trees.

With or without `--json`, the command prints a JSON observation (*observed*): `disposition`, `transformation: "not_run"`, `installation`, `capture_limitations`. Recovery defaults to `bounded/2`. Use `--capacity large` if the journal or retained trees require the larger site limits; the `site` feature is not required.

| Action | Effect; journal afterwards | *Observed* on complete retained receipt |
| --- | --- | --- |
| `observe` (default, *observed*) | Reads retained state, no mutation; kept. Unsynchronized, cleanup-pending or uncertain state reports `disposition: "attention_required"`, also when visible tree is `new` | `attention_required`, `outcome: new`, `synchronized: false`, `cleanup_pending: true`, exit 8 |
| `finish-new` | Explicit choice of retained new tree; kept as receipt | `completed`, `synchronized: true`, `cleanup_pending: false`, `recovery` still set, exit 0 |
| `restore-old` | Explicit choice of retained old tree; kept | Refused after `finish-new`: `recovery_conflict: refusing to overwrite present/divergent output`, exit 2 |
| `cleanup` | Revalidates journal and layout bindings and exact installed bytes, removes receipt, synchronizes parent, releases installation lease and custody; removed | `completed`, `recovery: null`, exit 0 |

- No journal (*observed*): every action fails with `host_io: No such file or directory`, exit 7.
- Unknown action (*observed*): `usage: unknown recovery action`, exit 2.
- Watch output: `regen recover --root ROOT --output DIR/current --action observe --json`.

## Failure cases

For a refusal before installation ([state](#installation-states) `not_attempted`; codes in [CLI contract](cli.md#refusal-and-diagnostic-codes)), correct the authored source or explicit binding before rebuilding. Examples include invalid input, a missing reference or required projection path, an unsupported value, an invalid pointer, a duplicate key or unsafe overlap.

A renderer can refuse a missing translation, invalid route, missing template prerequisite or include, rejected source or data it cannot represent exactly. A graph can have an unknown ID, cycle, incompatible selection or configuration. A round trip can return `roundtrip_relation_failed`. For JSON `null` in a JSON-to-TOML conversion or round trip, stop the chain and retain the diagnostic.

### Distinguish a failed rebuild from uncertain installation

- Failed render during `watch` or `preview`: reported natively; watcher waits for source change; last good generation kept and served; no journal.
- Installation or publication uncertainty during `watch`, or retained journal when it starts or runs: watcher stops; no retry or automatic recovery; journal and last-good files not rewritten.
- Watch restart: does not authorize recovery or adopt old launch or refresh identity.
- Abrupt `watch` termination can leave recovery state; graceful stop ends listener and loop without crash durability.
- Uncertain custody reported by `run` or `preview`: use original recovery record; do not rebuild repeatedly into that state.

## Host authorization and durability limits

- The host authorizes the existing root and caller-selected relative output destinations. Keep exclusive control of those roots ([RG-AoU-3](../assumptions.md#ID-RG-AoU-3)). Path, overlap and whole-directory replacement rules: [CLI contract](cli.md#roots-paths-and-output-replacement).
- `HostRoot` rejects symlink components, including links that stay inside root (*observed:* `symlink: host paths may not traverse symlinks`, exit 2).
- Regular-file kind is checked before opening nonregular inputs, Linux FIFOs included.
- Capture is checked and bounded: file identity, length and digest.
- Path-based checks are not race-free against malicious concurrent filesystem writer; grant no such writer access to authorized root. *Observed* `capture_limitations`: `component checks and opened-file before/after metadata; descriptor-relative no-follow opens are not implemented; hostile concurrent ancestor/file replacement races are not excluded; exclusive root custody required`.
- Path checks are not an OS sandbox.
- Replacement is not claimed to be universally atomic.
- Directory and file sync availability depends on platform and filesystem. Unsupported or failed sync is not reported as durable success.
- On Windows, install to a writable NTFS directory. ReGen opens directory handles for writing and asks Windows to flush them; it does not treat a failed flush or a non-NTFS volume as synchronized.

## Commands

First create the good output with the first expert example (`--request example-json`) in the [CLI contract](cli.md#expert-commands). The failing transform below tests preservation of that output. After observation, choose only the recovery action that fits the retained state; the alternatives are not a sequence.

```sh
# First make a good output using the transform command above. This next
# command must fail; the existing result.json must remain byte-identical.
./target/debug/regen transform --root . --kind select \
  --input examples/baseline/invalid.json --config examples/baseline/select.json \
  --declaration examples/baseline/output-json.json --request invalid-json \
  --output regen-example-json --destination result.json --json
cmp examples/baseline/expected.json regen-example-json/result.json

# Observe without mutating recovery state, then choose an explicit action.
./target/debug/regen recover --root . --output regen-example-json --action observe --json
./target/debug/regen recover --root . --output regen-example-json --action finish-new --json
# Alternatives, according to the observed retained old/new trees:
./target/debug/regen recover --root . --output regen-example-json --action restore-old --json
./target/debug/regen recover --root . --output regen-example-json --action cleanup --json
```

*Observed* 2026-11-10 with these inputs: the failing command reports `duplicate_key: duplicate object member duplicate (byte 19)`, exit 2; `result.json` stays byte-identical.
