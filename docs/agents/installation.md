<!-- SPDX-License-Identifier: Apache-2.0 -->
# Installation and recovery

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Install ReGen and convert a file](../start.md).

**Use this page to:** read an installation observation, pick the permitted next action or `regen recover` action, and know host limits.

## Evaluation versus installation

- Evaluation: provider writes provisional streams through declared bounded sinks.
- Completion needs complete output inventory, exact identities, selected validation, no poisoned or unfinished stream.
- Installation is observed separately ([states](#installation-states)); file present in output is not success.
- Exit codes, output channels: [CLI contract](cli.md#exit-codes).

## Acceptance checks

`StagingSink` accepts declared opaque or custom outputs; assumes no concrete data parser.

- Sink bounds: unique handles and IDs; aggregate output bytes; per-stream bytes; total streams, already-ended included; simultaneous open streams; allocated buffer capacities and replacement peaks; diagnostics; completion; required output completeness.
- Failed operation poisons sink even if provider ignores error and returns completed.
- DAG acceptance enforces aggregate byte, stream and diagnostic bounds across successive nodes, and actual per-node output cardinalities.
- Host destinations, not provider names, authorize output paths.
- Installation maps every accepted output exactly once; never silently discards artifacts. Intentional final-subset selection creates separately scoped accepted generation.
- Portable-target admission rejects ASCII case collisions, path-prefix conflicts, trailing-dot ambiguity, reserved device names.

## Payload custody

- Default: `ProviderRegistry` uses bounded `PayloadStore::memory()`.
- File-backed, explicit only: `registry.set_payload_store(root.payload_store("new-relative-spool", limits)?)`, also inside JSON and executable composition callbacks via `&ProviderRegistry`; CLI `--payload-spool NEW_RELATIVE_DIRECTORY` ([expert commands](cli.md#expert-commands)). No temporary-directory, environment or `PATH` selection, assurance capture included.
- `StagingSink::new`: memory mode. `StagingSink::with_store`: explicit store.
- Spool directory: new, under authorized root, existing private stable parent, disjoint from installation, output, stage, backup and journal trees.
- Ordinary and assurance capture share one immutable payload implementation and registry's selected store with generated outputs and format-check Reports.
- Held `open_build_inputs` ingress avoids earlier whole-input capture. Evaluator hashes and freezes exact streams once in 64 KiB blocks; verifies declared length, EOF, digest, cancellation; keeps no whole-data `Vec` in file mode.
- Bounded materializations: policy, configuration, schema, declaration reads.
- Separate ceilings: original input/resource totals; accepted-output totals.
- `spool_bytes`: shared by all live source and output payload files; also bounded by each writer's effective selected limit. Failed partial appends stay charged until confirmed payload cleanup.
- File count: at most store's `artifacts + resources + streams`, and `4096 * live_files <= min(store_memory, effective_memory) / 16`.
- Held physical ingress independently admits `artifacts + resources` entries, 4096 bytes per entry, within memory/16.
- Memory payloads: capacities and replacement peaks share memory/4; source snapshot bytes also within memory/8.
- Sink and DAG metadata, per-stream, aggregate, diagnostic and completion bounds still apply. All are ceilings, not a promise that every combined maximum fits.
- `AcceptedArtifact::read_at(offset, buffer)` streams held bytes. `read_bytes(maximum, cancellation)` checks caller maximum, borrows already-charged memory without copying. `AcceptedGeneration` implements `ArtifactReader`.
- Owned materialization also admits creating invocation's memory/8 limit, actual `Vec` capacity included; no silent materialization of a large file.
- Streaming consumers: inventory verification, generated and inverse readers, installation. Installation hashes bytes written into owned stage before commit, then keeps readback, journal and recovery path.
- Unix payload files unlink under their held owner; other platforms close before owned-path deletion.
- Failed close or unlink keeps full attempt charged and poisons future admission: unresolved path or handle blocks admission even for empty payload with zero reservation.
- Adopted host evidence: same store-level resident-capacity, handle and metadata ceilings.
- Best-effort `Drop` is not crash recovery or OS memory or isolation guarantee. Whole-process RSS and platform failure behavior need measurements on the target system.

## Byte ledger

`regen_core::ByteLedger`: one explicit, effect-free logical envelope for composed native custody; no filesystem, parser or web dependency.

- Share: pass same ledger to `PayloadStore::memory_shared(limits, ledger)` or `root.payload_store_shared(name, limits, ledger)` and to extension scratch owners. Independent default constructors select independent scopes.
- Cloned handles do not reserve again; actual owned payload or evidence copies, and sort headers and rows, do.
- Every accepted generation retains its store's ledger (`generation.custody()`).
- Install precharge, before effects: whole new stage, old output's backup/recovery transition, exact journal, besides still-live payloads. Reservation stays while journal remains.
- Release: only an explicit successful `recover_shared(output, Cleanup, limits, &ledger)`, after exact readback, owned recovery-file cleanup and parent synchronization; output tree then crosses into durable caller custody. `Observe`, `FinishNew`, `RestoreOld` and failed or uncertain cleanup keep reservation.
- Live handles reopened on same explicitly authorized root share custody and reject cross-ledger reuse. Dropping last unresolved owner poisons further admission instead of manufacturing capacity.
- After restart or loss of all handles, `recover_shared` re-admits actual retained journal, stage and backup bytes and any renamed new output before recovery effects. Unchanged old durable output is not newly charged.
- Recovery admission failures perform no recovery effects. Later failures keep existing layout reservation: corrected explicit action can proceed without poisoning unrelated custody.
- Standalone `recover` uses retained custody or new independent scope; composed callers select `recover_shared` explicitly.
- `regen-db` offline consumer: reserves each final physical copy; releases only at its documented file-plus-parent synchronized durable handoff. Earlier durable files remain if later copy or report fails; no directory transaction.
- Boundary: reservation account for retained attempted bytes within one logical envelope. Not machine-wide disk or RSS, native peak measurement, independent memory, metadata and stream ceilings, persisted recovery authority or resettable allowance.

## Installation sequence

1. Only a complete accepted generation enters the native installer; written to a sibling stage.
2. Existing output is inventoried before replacement.
3. Bounded private `regen.installation/2` recovery journal binds file and directory identity, empty directories included, for both complete old and new trees before commit renames.
4. Commit renames, readback, synchronization, cleanup.

- Journal location (*observed*): `.regen-recovery-<output name>.json` beside output directory: output `ek` gives `.regen-recovery-ek.json`, `nest/out` gives `nest/.regen-recovery-out.json`. Observation's `recovery` member is this root-relative path.
- Journal members (*observed*): `format`, `output`, `stage`, `backup`, `before`, `after`, `phase`.
- `regen.installation/1` journals fail closed; not read as complete ownership evidence.
- Transformation and precommit failures preserve previous output.
- Failure after journal creation returns ordinary installation observation (old, new or uncertain, with synchronization and cleanup status) and retained recovery locator: never guessed success, universal rollback or unqualified error.
- Cleanup never assumes shorter replacements, unaccounted empty directories or incomplete stage files belong to candidate. Unresolved ownership remains a conflict.
- No recovery silently overwrites divergent user changes.
- Incomplete journal stays retained; not a receipt authorizing automated cleanup.
- Failure injection: deterministic `InstallHooks` cover stage writes, journal, rename, sync and cleanup boundaries and explicit recovery. Not a production CLI flag.

## Installation states

Observation: `installation` object, *observed* members `outcome` (`old`, `new`, `unchanged`, `uncertain`), `synchronized`, `cleanup_pending`, `recovery` (journal path or `null`), `error`. Ordinary commands with `--json` report `installation_initial` (install) and `installation` (final completion).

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
- `recovery: null` in failure: this result carries no locator, nothing more. Null path from pre-install failure wrapper does not rule out existing journal; synchronization can stay uncertain after journal removal. Inspect output and existing state; run `recover --action observe` when journal is present.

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
    [--action observe|finish-new|restore-old|cleanup] [--json]
```

Prints JSON observation with or without `--json` (*observed*): `disposition`, `transformation: "not_run"`, `installation`, `capture_limitations`.

| Action | Effect; journal afterwards | *Observed* on complete retained receipt |
| --- | --- | --- |
| `observe` (default, *observed*) | Reads retained state, no mutation; kept. Unsynchronized, cleanup-pending or uncertain state reports `disposition: "attention_required"`, also when visible tree is `new` | `attention_required`, `outcome: new`, `synchronized: false`, `cleanup_pending: true`, exit 8 |
| `finish-new` | Explicit choice of retained new tree; kept as receipt | `completed`, `synchronized: true`, `cleanup_pending: false`, `recovery` still set, exit 0 |
| `restore-old` | Explicit choice of retained old tree; kept | Refused after `finish-new`: `recovery_conflict: refusing to overwrite present/divergent output`, exit 2 |
| `cleanup` | Revalidates journal and layout bindings and exact installed bytes, removes receipt, synchronizes parent, releases installation lease and custody; removed | `completed`, `recovery: null`, exit 0 |

- `observe` first; then `finish-new` or `restore-old` per observed retained old and new trees. No blind alternatives.
- Keep journal until intended complete tree is synchronized and obsolete trees are safely accounted for.
- No journal (*observed*): every action fails with `host_io: No such file or directory`, exit 7.
- Unknown action (*observed*): `usage: unknown recovery action`, exit 2.
- Watch output: `regen recover --root ROOT --output DIR/current --action observe --json`.

## Failure cases

- Refused before installation ([state](#installation-states) `not_attempted`; codes in [CLI contract](cli.md#refusal-and-diagnostic-codes)): invalid input, missing reference, unsupported value, missing required projection path, invalid pointer, duplicate key, unsafe overlap; missing translation, invalid route, missing template prerequisite or include, rejected source, data renderer cannot represent exactly; unknown graph ID, cycle, incompatible selection or configuration; JSON `null` in JSON-to-TOML conversion or round trip; `roundtrip_relation_failed`. Fix authored source or explicit binding, then rebuild. On JSON `null`, stop chain and retain diagnostic.
- Failed render during `watch` or `preview`: reported natively; watcher waits for source change; last good generation kept and served; no journal.
- Installation or publication uncertainty during `watch`, or retained journal when it starts or runs: watcher stops; no retry or automatic recovery; journal and last-good files not rewritten.
- Watch restart: does not authorize recovery or adopt old launch or refresh identity.
- Abrupt `watch` termination can leave recovery state; graceful stop ends listener and loop without crash durability.
- Uncertain custody reported by `run` or `preview`: use original recovery record; do not rebuild repeatedly into that state.

## Host authorization and durability limits

- Host authorizes existing root and caller-selected relative output destinations. Path, overlap and whole-directory replacement rules: [CLI contract](cli.md#roots-paths-and-output-replacement).
- `HostRoot` rejects symlink components, including links that stay inside root (*observed:* `symlink: host paths may not traverse symlinks`, exit 2).
- Regular-file kind is checked before opening nonregular inputs, Linux FIFOs included.
- Capture is checked and bounded: file identity, length and digest.
- Path-based checks are not race-free against malicious concurrent filesystem writer; grant no such writer access to authorized root. *Observed* `capture_limitations`: `component checks and opened-file before/after metadata; descriptor-relative no-follow opens are not implemented; hostile concurrent ancestor/file replacement races are not excluded; exclusive root custody required`.
- Path checks are not an OS sandbox.
- Replacement is not claimed to be universally atomic.
- Directory and file sync availability depends on platform and filesystem. Unsupported or failed sync is not reported as durable success.
- On Windows, install to a writable NTFS directory. ReGen opens directory handles for writing and asks Windows to flush them; it does not treat a failed flush or a non-NTFS volume as synchronized.

## Commands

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

- "The transform command above": first expert example (`--request example-json`) in [CLI contract](cli.md#expert-commands).
- *Observed* 2026-11-10 with these inputs: failing command reports `duplicate_key: duplicate object member duplicate (byte 19)`, exit 2; `result.json` stays byte-identical.
