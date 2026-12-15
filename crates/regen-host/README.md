<!-- SPDX-License-Identifier: Apache-2.0 -->
# Generic native current-state host

> [!NOTE]
> This package is the storage library in the ReGen suite. For the `regen` command, install [`regen-cli`](../regen-cli/README.md) with `cargo install --locked regen-cli`. See the [installation guide](https://regen.critx.ai/guide/start/#install).

Store a registered model's current state and reconcile an interrupted write
against its previous head. Use `regen-state::Registry` and `PureModel` with a
memory store for temporary state or a JSON file for persistence. YAML and SQLite
are independent features. The `delegated` backend is reserved.

## Scope and evidence

Keep the last observed head independently of the store. A cold read tells you
what is stored now; only a separate anchor lets you check continuity. If a
write has an uncertain outcome, retain the original request and use `reconcile`
before considering another mutation.

Durability depends on the storage backend and platform. Test the chosen
combination before relying on it.

## Composition

Use `Host<B: Store>` with `backend::Memory`, `file::FileStore` or the optional
`sqlite::Sqlite`. All three support named `Initialization` inputs, anchored
`read`, `mutate`, same-request `reconcile`, explicit `resolve_uninstalled` and
quiescent `export` and `import`.

Through `Authentication`, the embedding host independently checks the native
principal, session, capability, issuance, revocation and clock observations.
Neither an actor or session string on the wire nor a deserialized request
can supply `NativeObservation`. Authorize administrative operations separately:
`Read` covers current state and its complete receipt inventory; `Export` covers
a quiescent export at an exact head.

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

### Project state and reuse snapshots

Supply `model::Models` with an admitted `Registry`, the complete selected
resources and an `ArtifactReader`. Validation, reduction, `project` and `snapshot`
use registered calls and declared outputs. `project` accepts only state.
`snapshot` requires a schema-bound command and optionally accepts a prior
collection under the model's snapshot schema. Bind all inputs to observed
bytes and the selected schemas and limits.

Both read APIs require completed results, retain the exact input state with
`semantic_changed=false` and return owning `ObservedModelOutput { document, bytes }`.
Neither writes store state, receipts or a Head. Emitted buffers move to the
caller; retaining an unchanged borrowed prior requires one owning copy.

Keep input IDs distinct from declared outputs and resources. To reuse a snapshot
with the same output declarations, capture its unchanged bytes under a caller-owned
input handle with `model::document`; do not pass the output-port ID back as input.
A no-op preserves the supplied prior document exactly. The returned collection
is not a frozen `regen.snapshot/1` wrapper. Bind that wrapper separately to the
captured Head, model, recipe and semantic dependencies through
`revisions::validate_snapshot_binding`.

### Implement a storage backend

`backend::Store` provides bounded transactions, read-only reconciliation and
explicit recovery without executing the command. Keep low-level access inside
trusted native code. Use `time::Clock`, `Budget`, caller cancellation and
`file::Faults` for one transaction deadline, bounded lock wait and fault injection.

Prepare the candidate and check `before_install` under the same cooperating
native lock. Run the callback after serialization and staging, immediately
before memory replacement, file rename or SQLite commit.

Under that same lock, reconciliation first checks the original request bytes,
full expected head, native actor and session, and installed receipt. Cleanup
requires fresh native authority; a locator alone is insufficient. Neither a
response nor a backend failure may disclose current or pending heads to a
request for the wrong workspace.

## Commit and request identity

`Head.head_sha256` uses the existing `regen.state.head/1` body rule, excluding only
that digest. Receipt inventory hashes canonical `regen.metadata-json/1` metadata
containing the **ordered byte identities of the recorded canonical receipt
artifacts**. Exact receipt artifact bytes are retained separately; pretty envelope
substrings are not the receipt identity. A committed receipt holds the old
`expected_head` and a noncircular `CommittedState`, never the resulting full Head.
Whole authored bytes, complete head and receipts are installed together.

A no-op, rejection or stale compare-and-swap (CAS) conflict can retain a receipt
and advance metadata without advancing the authored revision. Model, rendering
and installation counters remain separate from store revisions.

Recorded commit receipts say `readback=not_observed` and `render=not_requested`.
An immutable receipt cannot record the later readback of its own enclosing
commit. Look in the host response for exact native readback of the candidate
installed by **that invocation**. Rendering happens separately; a rendering
failure cannot roll back an authored state commit.

Historical receipt lookup, reconciliation and pre-install conflicts report
`readback_observed=false`. A receipt does not establish that the recorded state
is still current. Memory commits also report `readback_observed=false` because
replacing the in-process value performs no separate native byte readback.

### Check continuity before reusing a request

CAS compares workspace, epoch, lineage, entire model identity and full expected
head. Independent continuity anchors detect lower revisions, same-revision
state/head divergence and directly observable predecessor forks. A cold start
without an independently retained anchor does not establish global rollback
protection or ancestry through unseen history. A self-consistent hash is not an
authentication signature.

To identify a duplicate, the host checks workspace, epoch and request ID along
with the exact original command bytes and independently observed actor and
session bindings. Native authentication and any independent continuity anchor
precede duplicate lookup. A match returns the recorded disposition before
live-window checks or model reevaluation. A changed binding causes a conflict
without executing the command or overwriting the receipt.

The store retains at most 4096 receipts, with explicit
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

Use `Limits` to lower any of these ceilings:

| Resource | Ceiling |
| --- | --- |
| State, snapshot or projection | 8 MiB each |
| Raw command | 1 MiB |
| Complete stored envelope or pending marker | 16 MiB each |
| Depth | 64 |
| Lock wait | 2 seconds |
| Transaction | 5 seconds |

The host budgets each pending marker for both heads, the complete original
receipt and the longest phase before creation. Phase updates reuse that buffer.
The frozen state-rejection limit of 128 diagnostics is selected before invoking
the model; admitted diagnostics are retained exactly, not silently dropped or
truncated. Input lengths precede domain decoding; bounded
writers refuse growth; file capture checks regular-file metadata, exact length,
EOF and post-read custody. Metadata has its own bounded control budget rather
than treating model resource declarations as domain commands. The original
transaction deadline is retained through model evaluation, native staging,
physical admission and readback; expensive work does not create a fresh deadline.

### Account for the encoded envelope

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

### Reconcile an uncertain mutation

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

### Select the platform for durability checks

Use an exclusive root. The path checks do not provide descriptor-relative
`openat`/`O_NOFOLLOW` protection against processes that replace roots or locks
or edit files. Locks, replacement, file and directory sync, caches and crash
behavior vary by OS and filesystem. Unsupported operations fail visibly.

Cancellation and deadline checks run between native operations and SQLite
steps. They cannot preempt a blocked kernel call or guarantee hard real-time
latency. Name the OS and filesystem in qualification results; local tests do
not establish power-loss recovery, network filesystem behavior or consensus
across hosts.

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
cargo +1.100.1 test --locked --offline -p regen-host --no-default-features --test current_state consumer_
cargo +1.100.1 test --locked --offline -p regen-host --all-features --test current_state consumer_
cargo +1.100.1 test --locked --offline -p regen-state
cargo +1.100.1 test --locked --offline -p regen-host --all-features
cargo +1.100.1 clippy --locked --offline -p regen-host --all-targets --all-features -- -D warnings
cargo +1.100.1 build --locked --offline --release -p regen-host --all-features --example current_state
```

### Transfer a state and reject a stale head

For a local check, supply three existing exclusive directories:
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

### Interpret the test results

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
