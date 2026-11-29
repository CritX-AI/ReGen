<!-- SPDX-License-Identifier: Apache-2.0 -->
# Generic native current-state host

## Scope and evidence

This crate coordinates one current-state store with the existing byte-observed
`regen-state::Registry` and `PureModel`. It is not a workflow executor, archive,
SQL connector, SDK, HTTP server, session service, effect grant or CritX engine
transaction. The reserved frozen `delegated` backend is not implemented here.
Memory is explicitly nondurable. JSON is always available; YAML and SQLite are
independent optional features with no web or async runtime dependency.

Durability depends on the storage backend and platform. Test the chosen combination before relying on it.

## Composition

- `Host<B: Store>`: named `Initialization` inputs, anchored `read`, `mutate`,
  same-request `reconcile`, explicit `resolve_uninstalled`, quiescent `export`
  and `import`.
- `Authentication`: the embedding host independently checks real native
  principal/session/capability/issuance/revocation/clock observations. Neither a
  wire actor/session correlation string nor an object deserialized from a request
  can supply `NativeObservation`. Administrative operations have a separate seam:
  `Read` authorizes current state plus its complete receipt inventory; `Export`
  separately authorizes the quiescent exact-head export.
- `model::Models`: an already admitted `Registry`, selected complete resources
  and actual `ArtifactReader`. Validation, reduction, public `project` and
  operand-bearing `snapshot` reuse ordinary registered calls and declared outputs,
  not a second evaluator or schema-ID oracle. Both read APIs return owning
  `ObservedModelOutput { document, bytes }`, require completed results and retain
  the exact input state with `semantic_changed=false`. Project accepts only state;
  Snapshot requires a real schema-bound command and accepts an optional exact
  prior model snapshot collection. All inputs bind observed bytes and selected
  schemas/limits; retained prior bytes must use the model's snapshot schema.
  Input IDs must remain disjoint from declared outputs and resources. To reuse an
  emitted snapshot with the same fixed output declarations, explicitly capture
  its unchanged bytes under a caller-owned input handle using `model::document`;
  do not pass its output-port ID back as an input. A no-op preserves the exact
  supplied prior input document, with no hidden alias rewriting by the helper.
  Emitted buffers are moved, not cloned; retaining a borrowed unchanged prior
  needs one owning copy. Neither API writes store state, receipts, or a Head.
  The returned snapshot collection is **not** a frozen `regen.snapshot/1` wrapper;
  a consumer must separately bind that wrapper to the captured Head, model,
  recipe and semantic dependencies through `revisions::validate_snapshot_binding`.
- `backend::Store`: bounded native transaction, read-only reconciliation and
  explicit non-executing recovery. Candidate preparation and the physical
  `before_install` admission callback run under the same cooperating native lock.
  The callback is checked after serialization/staging and immediately before
  memory replacement, file rename or SQLite commit. Native callers implementing
  this trait must preserve that ordering; low-level backend access is trusted
  embedding code, not a remotely exposed authority surface.
  Reconciliation first admits the exact original request bytes, full expected head,
  native actor/session and installed receipt under that same lock; fresh native
  authority is required before cleanup. A locator alone cannot authorize cleanup.
  Wrong-workspace requests do not receive current or pending heads in responses
  or backend failures.
- `backend::Memory`, `file::FileStore`, optional `sqlite::Sqlite`: same host API.
- `time::Clock`, `Budget`, caller cancellation and `file::Faults`: explicit time,
  one fixed transaction deadline, bounded lock wait and fault-boundary seams.

The owning frozen wire is in `regen-state::store`; matching borrowed declarations
and callback views are in `regen-state::store_contracts`. Required nullable members
remain required, including predecessor/checkpoint and unresolved candidate head.
The existing Head, ModelIdentity and Snapshot definitions are reused. Native I/O,
SQLite and authentication do not enter `regen-state` or `regen-core`.

The consumer's local authority explicitly admits exact in-process request digests.
Its principal/scope evidence binds the actual process ID and supplied native
boot/generation observations; it is not a network session, TLS authenticator or
human-presence check. Historical-session admission after issuer restart is an
embedding policy decision, separate from the new issuer's live-window generation.

## Commit and request identity

`Head.head_sha256` uses the existing `regen.state.head/1` body rule, excluding only
that digest. Receipt inventory hashes canonical `regen.metadata-json/1` metadata
containing the **ordered byte identities of the recorded canonical receipt
artifacts**. Exact receipt artifact bytes are retained separately; pretty envelope
substrings are not the receipt identity. A committed receipt holds the old
`expected_head` and a noncircular `CommittedState`, never the resulting full Head.
Whole authored bytes, complete head and receipts are installed together.

Authored and metadata revisions are distinct. Real no-op, rejection or stale-CAS
conflict can retain a receipt and advance metadata without advancing authored
revision. The model's own counters and rendering/installation counters are not
borrowed as store revisions. Recorded commit receipts truthfully say
`readback=not_observed` and `render=not_requested`: an immutable receipt cannot be
rewritten after observing its own enclosing commit. The separate host response
reports exact native readback of a candidate installed by **that invocation**.
Historical receipt lookup/reconciliation and pre-install conflicts report
`readback_observed=false`; receipt presence does not claim that an old committed
state is still current. Rendering is not performed here and rendering failure
cannot roll back an authored state commit.
Memory commits report `readback_observed=false`: replacing the in-process value
is not a separate native byte readback.

CAS compares workspace, epoch, lineage, entire model identity and full expected
head. Independent continuity anchors detect lower revisions, same-revision
state/head divergence and directly observable predecessor forks. A cold start
without an independently retained anchor does not establish global rollback
protection or ancestry through unseen history. A self-consistent hash is not an
authentication signature.

Dedup keys are workspace/epoch/request ID plus exact original command bytes and
independently observed actor/session byte bindings. Native authentication and any
independently supplied continuity anchor are checked before duplicate lookup.
Same binding returns the original recorded disposition before live-window or
model re-evaluation; changed binding conflicts without executing or overwriting
that receipt. Receipt capacity is at most 4096, with explicit
24-hour `recorded_at`/`retain_until` bounds. Expired records are removed only during
a later successful metadata transaction; idle storage is not a timed erasure
service. Young records are never evicted to make room. The whole-envelope limit
may impose a smaller effective capacity, which fails closed before installation.
An anchor older than the directly observable predecessor can supersede an otherwise
matching recorded receipt with a continuity conflict. Use `reconcile` to query that
original receipt without asserting unobserved ancestry; do not silently discard
an anchor to authorize a new mutation.

Issued windows last at most five minutes and bind explicit native boot and
per-launch generation. The host never issues or renews a window while processing
a request. The embedding issuer must supply a genuinely fresh generation on
restart and invalidate issuance when clock continuity is unavailable. Existing
receipts survive restart; old live windows do not. An expired or old-generation
unknown request returns `reconciliation_required`, never a new reduction. Receipt
absence is not evidence that no mutation occurred.

## Limits and byte custody

Ceilings are state 8 MiB, raw command 1 MiB, snapshot/projection 8 MiB, complete
stored envelope and each pending marker 16 MiB, depth 64, lock wait 2 seconds and
transaction 5 seconds. `Limits` may lower these ceilings. Pending-marker admission
includes both heads and the complete original receipt; the longest phase is
admitted before marker creation, and phase updates reuse the bounded buffer.
The frozen state-rejection limit of 128 diagnostics is selected before invoking
the model; admitted diagnostics are retained exactly, not silently dropped or
truncated. Input lengths precede domain decoding; bounded
writers refuse growth; file capture checks regular-file metadata, exact length,
EOF and post-read custody. Metadata has its own bounded control budget rather
than treating model resource declarations as domain commands. The original
transaction deadline is retained through model evaluation, native staging,
physical admission and readback; expensive work does not create a fresh deadline.

The closed `regen.host.storage/1` leaf contains schema version 1, the unchanged
`regen.state/1` envelope, exact state artifact bytes and exact receipt byte custody.
UTF-8 payload is stored as a string; other bytes use lowercase hex. Neither form
reparses domain data into a universal IR. Immutable payload/receipt strings are
shared during candidate preparation; UTF-8 validation/model input borrows those
bytes. Hex/JSON escaping and metadata count toward the complete 16 MiB envelope,
so not every theoretically maximal standalone payload fits every encoding.
These are serialized-size, grammar and receipt-count limits, not an exact
whole-process RSS guarantee. Owning conflict/commit/unresolved values and pending
failures use indirect storage instead of padding every receipt/result for the
largest variant; frozen serialized fields and borrowed views do not change.
Typed receipts still require owned allocations and validation; maximum counts
alone do not promise every population fits the selected envelope or deadline.

JSON uses deterministic typed field order, pretty indentation and one final LF.
It uses the same strict duplicate-name, UTF-8, depth and exact mathematical-integer
metadata admission as the pure model wire, without `f64` numeric coercion. YAML
uses the selected native parser and typed serializer, rejects duplicate decoded
keys and invalid types, has bounded parsing/alias replay, does not apply merge
keys and rejects unsupported tags. The selected vendored YAML serializer/parser
normalizes envelope formatting; no source-YAML byte identity is claimed. Payload
and receipt artifact bytes remain distinct and exact. Unknown storage versions,
corrupt bytes, unsupported state and hand edits are not automatically repaired.

## Native custody and uncertainty

The caller supplies authority over an **existing exclusive directory**. It is
canonicalized once; fixed children reject symlinks and nonregular nodes. All
writers/readers must use the same cooperating native lock and preserve root
custody. Backend selection is persisted once per root. The caller must not select
two independent roots/backends as authorities for one logical workspace.

Files use exclusive staging, file sync, replace, directory sync and exact complete
readback. `.regen-store.pending` retains the request locator, prior/candidate head,
phase and the candidate receipt with its unchanged original request binding;
staged files are not a second authoritative head, archive or request scheduler.
An installed non-executing recovery therefore carries its reconciliation receipt,
not the superseded uninstalled mutation disposition. Uncertain mutation results retain the exact
candidate/phase/locator instead of reporting unconditional failure or success.

1. Query **the same original request** with `reconcile`, not a mutation retry.
2. If the installed candidate matches, readback/cleanup can finish and the original
   receipt is returned unchanged.
   An unrelated pending request does not suppress an already installed receipt:
   querying it returns the recorded outcome without cleaning or changing that
   unrelated marker. Receipt absence remains `reconciliation_required`.
3. If the prior head is still present, an authenticated, explicitly quiescent
   `resolve_uninstalled` checks that exact independent prior and original pending
   request/actor/session binding. It does not reduce the command. It atomically
   retains a `reconciliation_required` receipt with unchanged authored bytes and a
   new metadata head, so the original still-live request cannot later execute.
4. A subsequent failure resolving that metadata remains uncertain and is queried
   by the same locator. A complete matching uninstalled recovery candidate may be
   replaced only by another explicit non-executing recovery under the same lock.
5. `abort_administrative` applies only to a pre-install `initialize`/`import`
   operation with no mutation receipt and an exact unchanged prior. It cannot
   discard an uncertain mutation or reopen its execution authority.

Malformed or unbound pending/recovery custody holds instead of overwriting it.
If corruption destroys the only original binding, this library cannot invent
that evidence or automatically recover authority. Preserve the root and trusted
external evidence for the embedding recovery owner.

This is **not** hostile-directory race protection: no descriptor-relative
`openat`/`O_NOFOLLOW` security claim is made, and a hostile process able to replace
roots/locks or edit files violates the exclusive-root assumption. Native locks,
rename-over-existing, file/directory sync, filesystem/hardware caches and process
crash behavior differ by OS/filesystem. Unsupported operations fail visibly.
Cancellation/deadlines are checked between native operations and SQLite steps;
they cannot preempt a blocked kernel syscall or guarantee hard real-time latency.
There is no universal crash-durability, power-loss, network-filesystem or
multi-host-consensus claim. Qualification must name the actual OS/filesystem.

## SQLite feature

The optional dependency is pinned to `rusqlite = =0.40.2`, default features off,
with `bundled`, `hooks`, and `limits`. No loadable-extension feature is enabled.
Record the SQLite and C build dependencies and their licenses when packaging this feature.

An explicit, quiescent `migrate_empty_v0` creates the sole version-1
`regen_current` singleton table only from an empty version-0 database. Existing or
unknown schemas/versions are not destructively upgraded. Exact expected schema
and absence of extra tables/triggers are admitted before use. Reads use a bounded
transaction; writes use one immediate transaction for the complete envelope.
Fixed statements, SQLite length/column/SQL limits, the original remaining busy
budget and a native step deadline bound execution. Database/journal/WAL/SHM files
are admitted before native open against a derived `2 * envelope_bytes + 1 MiB`
file ceiling, accounting for the selected single-row replacement/free-page policy.
Temporary SQL storage is memory-only, not an ambient temporary-directory service.
Trusted schema is disabled; DELETE journal mode and FULL synchronous policy are
selected. SQLite commit,
directory sync and exact reopened blob readback retain the same uncertainty and
same-request recovery rules. A SQLite file is not an external SQL connector.

## Import and export

Both require explicit quiescence, native administrative admission and an exact
expected destination/current head. Export is a consistent validated JSON leaf,
including from YAML/SQLite. Import validates source byte custody and the actual
selected model, keeps destination workspace/model, requires **new epoch and new
lineage**, advances destination authored/metadata revisions, and clears inherited
receipts/checkpoint/window authority. It does not automatically consume an edited
current file or authenticate foreign source bytes merely because they are JSON.
The destination must already be explicitly initialized.

## Local current-state consumer

`examples/current_state.rs` is a local native consumer, not the root `regen` CLI.
It selects **one backend and one workspace per invocation**. It never initializes
on read, auto-selects a backend, adopts the current head for a write, repairs a
corrupt record, or retries an uncertain installation. It runs explicit operations:

```text
current_state <init|read|export|import> \
  --backend <json|yaml|sqlite> --root EXISTING_EXCLUSIVE_ROOT --workspace ID \
  --toolchain-observation FILE --boot-id FILE --generation-id FILE \
  [OPERATION_OPTIONS]

init   --empty --quiescent --epoch ID --lineage ID --state STATE_JSON
read   [--anchor HEAD_JSON]
export --quiescent --expected-head HEAD_JSON
import --quiescent --expected-head HEAD_JSON --source EXPORT_JSON \
       --epoch NEW_ID --lineage NEW_ID
```

`--help` prints usage. Unknown, repeated and operation-inapplicable options fail.
JSON is always available; YAML and SQLite require their respective build features.
Memory is deliberately unavailable: a new process cannot reopen the same memory
object. Existing backend-selection markers remain authoritative; changing
`--backend` does not convert a root.

- **Initialize:** `--empty` explicitly expects no current record, not permission
  to erase a directory. Supply complete TwoChannel state JSON, an initial epoch
  and lineage. The real registered model validates those bytes. An existing or
  corrupt current record fails without replacement. SQLite initialization also
  explicitly performs its empty-v0 schema migration; other operations never do.
- **Read/reopen:** validates the existing record and registered model, with no
  initialization. Stdout is a JSON observation containing `head`, `state`,
  `receipts` and `continuity`. The full head separately identifies workspace,
  authored `revision`, `metadata_revision` and `head_sha256`. `state` is decoded
  JSON for inspection, not an exact-byte export.
- **Export:** supply the full exact current head, not just its digest. Stdout is
  the exact existing `Host::export` JSON envelope bytes, including for YAML and
  SQLite; no wrapper, projection or new export format is added.
- **Import:** initialize the destination first and supply its full exact expected
  head, the existing exported envelope, and epoch/lineage distinct from the
  destination's current values. The host preserves destination workspace/model,
  imports exact source authored payload, advances destination authored/metadata
  revisions, and clears inherited receipts/checkpoint/window authority. A stale
  expected head, malformed source, wrong model or reused epoch/lineage fails
  without replacing the destination.

Successful initialization/import print the exact resulting head JSON on stdout.
Keep it independently for the next explicit administrative action. `read` without
`--anchor` reports `cold-read-no-independent-anchor`: this is not rollback
protection. `--anchor` must be a head independently retained by the caller; it is
checked by `Host::read`, not reconstructed from the file being checked. A head
extracted from a cold read can select a later exact-head operation but cannot
retroactively establish independent continuity.

### Local authority and runtime inputs

The invoking local process explicitly authorizes the selected root and requested
operation through the existing `LocalAuthority` seam. This assumes the caller
controls the root and its cooperating writers. It is **not** an OS ownership
verifier, remote authenticator, human-presence check, owner enrollment, external
action grant or acceptance by the caller.

Stop all writers before asserting `--quiescent` for initialization/export/import;
the flag is the caller's explicit administrative assertion, not a service that
suspends other processes. Normal native locks/CAS still apply.

Every invocation requires:

- an existing caller-authorized exclusive root (no directories are created for
  the caller), with no competing authoritative backend;
- an actual toolchain/build observation file, unchanged when reopening the same
  registered model;
- native boot and **fresh per-launch** generation observation files. Linux callers
  can use `/proc/sys/kernel/random/boot_id` and `/proc/sys/kernel/random/uuid`.
  Other targets need truthful native equivalents; never reuse a saved generation;
- the same preserved executable and corresponding source/lock/toolchain bytes for
  normal reuse. Registration observes `current_exe`, embedded model sources and
  lockfile as well as the supplied toolchain bytes. Rebuilding/changing those
  bindings is not a supported implicit model migration. The executable path must
  not be concurrently replaced.

Heads, state inputs and imports are bounded regular files. Stdout must be captured
outside backend-owned filenames; **never redirect into `current.json`,
`current.yaml`, `current.sqlite`, selection/lock files or an input file**. Shell
redirection can truncate a file before the program runs. Use separate artifact
paths for each result. A stdout failure after a successful store write does not
undo the write: inspect the store rather than retrying blindly.

Native failures report their original error, uncertainty phase and pending
candidate/prior details when available. No automatic rollback, cleanup or
recovery is attempted. Successful cold reopen/export is not an independent
rollback anchor or a backup/history service.

### Check it

Run the state and backend tests, then build the example:

```sh
cargo +1.100.0 test --locked --offline -p regen-host --no-default-features --test current_state consumer_
cargo +1.100.0 test --locked --offline -p regen-host --all-features --test current_state consumer_
cargo +1.100.0 test --locked --offline -p regen-state
cargo +1.100.0 test --locked --offline -p regen-host --all-features
cargo +1.100.0 clippy --locked --offline -p regen-host --all-targets --all-features -- -D warnings
cargo +1.100.0 build --locked --offline --release -p regen-host --all-features --example current_state
```

For an actual local smoke, supply three existing exclusive directories:
`SOURCE_ROOT`, `DESTINATION_ROOT`, and a separate `ARTIFACT_ROOT`; also supply
`TOOLCHAIN_OBSERVATION`. Choose one `BACKEND` (`json`, `yaml` or `sqlite`) for
the whole sequence. Repeat with fresh roots to observe another backend. These
example input states satisfy the actual TwoChannel schema; the full state
includes model/channel revisions, values and title, not merely a value argument.

```sh
CONSUMER=target/release/examples/current_state
BACKEND=json
printf '%s' '{"revision":0,"model_revision":0,"channel_revisions":[0,0],"channels":[23,0],"title":"local source"}' > "$ARTIFACT_ROOT/source-state.json"
printf '%s' '{"revision":0,"model_revision":0,"channel_revisions":[0,0],"channels":[0,0],"title":""}' > "$ARTIFACT_ROOT/destination-state.json"
current_state() {
  "$CONSUMER" "$@" --backend "$BACKEND" \
    --toolchain-observation "$TOOLCHAIN_OBSERVATION" \
    --boot-id /proc/sys/kernel/random/boot_id \
    --generation-id /proc/sys/kernel/random/uuid
}
current_state init --root "$SOURCE_ROOT" --workspace source --empty --quiescent \
  --epoch source-epoch --lineage source-lineage \
  --state "$ARTIFACT_ROOT/source-state.json" > "$ARTIFACT_ROOT/source-head.json"
current_state read --root "$SOURCE_ROOT" --workspace source \
  --anchor "$ARTIFACT_ROOT/source-head.json" > "$ARTIFACT_ROOT/source-read.json"
current_state export --root "$SOURCE_ROOT" --workspace source --quiescent \
  --expected-head "$ARTIFACT_ROOT/source-head.json" > "$ARTIFACT_ROOT/export.json"
current_state init --root "$DESTINATION_ROOT" --workspace destination --empty --quiescent \
  --epoch destination-epoch --lineage destination-lineage \
  --state "$ARTIFACT_ROOT/destination-state.json" > "$ARTIFACT_ROOT/destination-head.json"
current_state import --root "$DESTINATION_ROOT" --workspace destination --quiescent \
  --expected-head "$ARTIFACT_ROOT/destination-head.json" --source "$ARTIFACT_ROOT/export.json" \
  --epoch imported-epoch --lineage imported-lineage > "$ARTIFACT_ROOT/imported-head.json"
current_state read --root "$DESTINATION_ROOT" --workspace destination \
  --anchor "$ARTIFACT_ROOT/imported-head.json" > "$ARTIFACT_ROOT/imported-read.json"
# Must fail: the retained destination head is now stale.
current_state import --root "$DESTINATION_ROOT" --workspace destination --quiescent \
  --expected-head "$ARTIFACT_ROOT/destination-head.json" --source "$ARTIFACT_ROOT/export.json" \
  --epoch another-epoch --lineage another-lineage
```

Observe source head revisions `0/0`, destination imported head revisions `1/1`,
unchanged source payload, destination workspace `destination`, imported channels
`[23,0]` and title `local source`, and an empty destination receipt inventory.
Reopen after the rejected stale import and compare with `imported-read.json`;
do not treat a command's failure alone as proof of unchanged state.

Focused `consumer_` regressions invoke this same argument parser and native
consumer path, covering reuse, explicit empty/quiescent/head inputs, exact export,
stale heads, malformed import/corrupt-store preservation, same epoch/lineage and
wrong-model rejection, backend selection and feature/ephemeral boundaries.
`tests/current_state.rs` additionally covers actual registered model transitions,
deduplication, CAS writers, anchors and real file rollback, corruption, capacity,
expiry, native cancellation and injected installation uncertainties. Test
identities bind the actual test binary and explicitly labeled toolchain
configuration; those configuration bytes do not claim a compiler command ran.

Record JSON/YAML/SQLite observations separately for each actual target.
Linux, Windows, macOS, power-loss and hostile-writer cells are **unobserved until
actually exercised**; one local run does not qualify another cell. Execution
evidence, Domain Acceptance and external authorization remain separate.
