# regen-dev: read-only views and watches

Native watch/build authority is separate from browser reads. The default View serves
only reviewed accepted outputs, status, and an optional disposable-page client.
It has **no rebuild, export, command, mutation or authentication route**.
Loopback is not authentication. Selected output can still be confidential or active
HTML; choose its audience and external protection deliberately.

## Scope and completion boundary

Outcome: ordinary accepted build → selected installation and exact readback →
complete generation descriptor commit → inventory-only view, with truthful stale
last-good after failures. In scope: native callback watch, sanitized status,
external static publication, optional HTTP/1 loopback transport, explicitly opted-in
stateless refresh, generic ordinary consumer and behavioral test sources.
Out: a second authored store/reducer/scheduler, TLS or authentication inside View,
tool installation, browser shell commands, engine enrollment or effect authority.

## Features and dependency boundary

| Feature | Contents |
| --- | --- |
| no default features | `HostRoot` capture, accepted-generation admission, synchronous callback watch, in-memory read-only response API and explicit directory publisher; no HTTP/TLS/async runtime |
| `ordinary` | runnable real JSON baseline extraction consumer |
| `refresh` | built-in disposable-page client; still no HTTP runtime |
| `http` | exact optional Axum 0.8.9 bodies, Hyper 1.11.0 HTTP/1 server/parser and Tokio 1.54.1 transport/runtime; defaults disabled; no TLS/H2/auth features |
| `inspection` | explicit flat byte-inventory and native artifact-record loaders; no filesystem fallback or outer-format semantic claim |
| `editor` | shared private generation catalog |

`http` enables Tokio's single-thread runtime, net, time, sync, I/O and select macro
support. The maintained parser handles framing; the small Tokio/Hyper I/O adapter
does not parse HTTP. Versions are source requirements, not advisory/platform or
runtime qualification. There is no filesystem watcher dependency: polling is native,
deterministic and bounded. No Node/npm runtime or package is needed by the product.
The optional client-development test uses Node's built-in runner only.

## Managed documentation sessions

`service::Session` is the explicit file-backed documentation/inspection profile;
it does not relax `View`, `Watch`, or project-preview defaults. Inspection admits
the complete typed `Inventory` against a `HostRoot`. The optional `inspection`
feature adds `service_inventory::byte_inventory` for an explicitly selected flat
`files:{path:{bytes,sha256}}` layout; it does not claim owning-format semantics or
discover files from disk. MIME comes from that closed layout policy or actual
native artifact metadata. Private paths/catalogs, case aliases, symlinks, missing
resources and byte drift fail closed.

`service_inventory::artifact_inventory(host,path,limits,entrypoints)` accepts the
alternative explicit `files:[{destination,artifact}]` shape. Closed entries reuse
native `ArtifactStorage` validation; actual native MIME and byte bindings remain
unchanged. The default entry is `index.html`, with optional explicit override.
Both layouts include the exact manifest itself. Destinations are root-relative;
outer-format semantic admission is neither implied nor claimed.

Native consumers implement `service::Builder::{sources,build}`. Cache the
independently authorized `Arc<HostRoot>` handles: their exact authority is frozen
on first capture. Complete source bindings may refresh only under those handles.
`build` receives exact original `Captured` bytes, cooperative cancellation, a
generation identity, and an existing empty private generation directory. Return
all actual public products in `Product.inventory`; never silently reduce the
population. Native installers needing a new destination use a new subdirectory
and prefix inventory/entrypoint paths accordingly. `Product.editor_catalog` is
private catalog bytes, not an HTTP route.

With `http`, `service_run::run(session,address,Some(Development{builder,output,
interval}))` creates a new private output root and generation directories,
performs the initial real build, emits one `regen.service-ready/1` JSON line,
and owns watch/listener cancellation until a newline. Inspection passes `None`.
Status at `/__regen/status.json` uses `regen.service-status/1`, the same session
identity, actual generation/last-good, attempt and bounded diagnostic. It contains
no source locators. Development reuses the native preview chrome and immutable
`/g/<generation>/...` routes; it never patches generated HTML. Publication checks
the refreshed complete original closure, retains last-good on ordinary failures,
and stops on uncertainty rather than retrying. Two successful private generations
are retained; failed and obsolete disposable attempts are removed.

The explicit `Limits::documentation()` ceilings are 4,096 source files / 64 MiB
capture, 100,000 inventory files / 8 GiB total / 64 MiB each / 16 MiB metadata.
The native HTTP transport retains sixteen bounded connections. File bodies are
loaded on demand instead of preloading an API tree; a documentation supervisor
should allow the admitted concurrent bodies and metadata (the OMP adapter uses
a 2 GiB ceiling). Ordinary preview retains its 256-route / 8 MiB bounds.
Host/Origin/body/parser/deadline/cancellation guards are shared, not
reimplemented. This crate introduces no process supervisor, expiry or automatic
restart.

The `editor` feature owns private independent-root catalog. On successful development publication, `editor-session.json` is
atomically replaced outside HTTP inventory. An attached editor
must separately authorize those frozen roots. Authored templates stay precise;
Markdown is an explicit whole-original document, not invented element provenance.

**Check it.** Exercise inspection, the editor and documentation:
`cargo +1.100.0 test --locked --offline -p regen-dev --features http,inspection,editor`
and `cargo +1.100.0 test --locked --offline -p regen-cli --features documentation`.


## Native API

- `Sources { paths, maximum_bytes }`: ordered explicit dependencies, no repository
  discovery. `capture(&HostRoot)` returns immutable `CapturedSource { path, bytes,
  sha256 }`; `observe` hashes actual selected bytes, not mtimes. Private native
  paths never enter status. Public source digests use the native inventory order.
- `Builder::build(&mut self, &[CapturedSource], attempt_id, &dyn Cancellation)`:
  trusted native code producing an ordinary `AcceptedGeneration`. It consumes the
  captured dependency bytes, not an uncontrolled live-tree reread. It is not a
  sandbox and must bound its work and cooperate with cancellation. There is no
  automatic subprocess or shell fallback. A caller needing a command provider
  supplies its own trusted exact-argument native callback.
- `View::new(launch, epoch, Mode::ReadOnly | Mode::Disposable)` fixes mode natively.
  Launch/epoch IDs are explicit canonical ASCII alphanumeric/`._-` identifiers
  starting with an alphanumeric (maximum 128 bytes; epoch maximum 100), and must
  not be reused on restart.
  Disposable mode fails without `refresh`. One `Watch` may attach to a `View`.
- `Watch::new(view, Arc<HostRoot>, sources, routes, fresh_output_prefix, interval,
  limits)` and `tick(builder, publisher, cancel)`: at most one build and one dirty
  bit, no event history/queue. Poll interval is 25 ms–60 s. Sources: at most 256,
  at most 16 MiB total. Every dependency is hashed; the provider receives that
  immutable snapshot. A monitor samples during the callback; any sampled change,
  read failure, final digest mismatch, or cancellation invalidates the attempt.
  A dirty attempt schedules the next tick without installing obsolete output.
  A sub-poll edit-and-restore cannot be promised as a filesystem event; it also
  cannot change the captured provider inputs. This is not an atomic repository
  snapshot or a malicious-writer isolation claim. Exclusive trusted root custody
  is required, as by the reused host/install contract.
- `Builder::sources(host, current)` may refresh an explicitly configured source
  closure before capture. The default keeps the fixed selection. A failed refresh
  publishes failed/stale status without replacing last-good output. Changed path
  selections force a build even when the new files have identical digests.
  `Builder::routes()` may return a complete configuration-driven route set after
  a successful build; it is admitted against the same native route constraints
  before any installation. Neither callback discovers undeclared files.
- `Cancel::cancel`: explicit native cancellation; no new install/publication after
  cancellation is observed. Arbitrary uncooperative in-process code cannot be
  forcibly terminated safely. Use a separately bounded provider if that is needed.
- `Route { artifact_id, path, destination }`: exactly one route per accepted output,
  no omitted accepted outputs. Paths are canonical relative ASCII components;
  no percent encoding, Unicode aliases, dot/hidden components, empty components,
  source maps, backslashes, query aliases, duplicate/case-fold-colliding routes or
  reserved `descriptor.json`. `index.html` is explicit, never a directory fallback.
- `Generation::admit` takes an `Installation { host, output, receipt }` and requires
  the actual complete accepted inventory, successful
  `New`/synchronized/no-cleanup-pending installation receipt, full installed readback,
  and exact digests. No fabricated receipt or merely successful compiler process is
  sufficient. `build_id`, `inventory_sha256`, `descriptor_sha256`, `resources`,
  `descriptor` getters expose admitted metadata/bytes without mutable generation
  fields; `Resource::body` exposes immutable selected bytes for external adapters.
  The descriptor binds all served resource paths/MIME/length/digests.
- `Publisher::commit(&Status, Option<&Generation>)`: caller-selected complete
  descriptor/status publication contract. Return `Ok` only at its real commit
  point. `Watch` conservatively reports any error as uncertain, never installed
  success; this does not mean every publisher refusal changed the filesystem.
  It may read the previous `View` without a status-mutex deadlock.
  `MemoryPublisher` commits verified held bytes; `DirectoryPublisher` explicitly
  exports a new output-only directory.
- `View::status`, `status_json`, `respond("GET"|"HEAD", exact_path)`: generic
  external-server integration with no ReGen HTTP. `Response` carries status,
  MIME, full representation length/hash, and immutable bytes. HEAD has no body but
  the same identity/length. All other methods return 405, with no dispatch effect.
- Optional `http::{Config, bind, serve, serve_bound, Bound}`: one numeric loopback
  IP and exact Host authority. Port zero explicitly selects an ephemeral port;
  `Bound::address()` returns the actual bound address, which is also used for Host
  and Origin admission. A requested occupied port fails without fallback.
  No alias, public bind, proxy trust, TLS or H2 listener.
- Optional `ordinary::OrdinaryBuilder::current_executable`: actual running
  executable identity, ordinary `baseline::extract_text`, then explicit opaque
  authored-HTML acceptance through `StagingSink`. This is not a second evaluator
  or a claim to sanitize active authored HTML. The resulting accepted generation
  uses the same ordinary host installation/readback path as other callbacks.
- `Builder::build` and `Watch::tick` return the shared, data-parser-independent
  `regen_build::EvaluationFailure` on failure: the original core `error` plus
  complete bounded `provider_diagnostics`. Core-only/pre-provider failures
  explicitly have an empty inventory. `Watch` does not replace native provider
  causes with generic `view_build` text or a mutable last-failure side slot.
  Cancellation/obsolete/publication transitions retain admitted provider
  prefixes; an obsolete failed build may therefore return its native failure
  while public status still correctly says `obsolete`.
  Successful `Builder::build` returns `Built { generation, provider_diagnostics }`;
  `Watch::tick` returns `Tick { changed, provider_diagnostics }` instead of a bare
  boolean. Unchanged ticks carry an explicitly empty inventory, never the prior
  attempt's warnings. Success, obsolete-success, installation rejection and
  cancellation transfer the current bounded observations to the native caller.
  There is no acknowledgement requirement or diagnostic-consumption gate before
  another tick.
- These native details are **not** public status or HTTP resources. `Status`,
  output-only exports and refresh events retain their sanitized static code/state
  boundary; provider messages can contain private source material.
  The `ordinary` example returns the same typed failure on fatal attempts and emits
  complete failure events through its native stderr channel for nonfatal
  last-good-retaining attempts. Successful observations containing diagnostics
  emit their complete inventory on that same native channel; empty-detail
  invocation records may be intentionally dropped by this CLI consumer. None
  are served. Its example entrypoint preserves the typed failure. Lower-level
  Builder/Watch do not print.

## Status, installation and bounds

The closed view leaf is **`regen.disposable-view-status/1`**, not the stateful
`regen.refresh/1`. It intentionally has no head/model/lease or state authority.
Fields: `format`, `launch_id`, `build_epoch`, `attempt_sequence`, `event_sequence`,
`latest_attempt`, fixed sanitized `diagnostic`, nullable `last_installed`, native
`disposable`, and ordered `source_sha256`. `last_installed` independently binds
`build_id`, `descriptor_sha256`, `inventory_sha256`, `entry`, `source_sha256`.
The closed descriptor is `regen.disposable-generation/1`: `format`, `build_id`,
`inventory_sha256`, `resources`; each resource has `path`, `media_type`, `bytes`,
`sha256`. Status/descriptor bodies are capped at 256 KiB.

Outcomes are `idle`, `started`, `failed`, `installed`, `uncertain`, `cancelled`,
`obsolete`. Attempt/event counters use checked monotonic u64 arithmetic; overflow
is a native error requiring a fresh launch/epoch, never a wrap or reset. A changed
source starts a new attempt; an unchanged failed input is not blindly rebuilt.
A source observation failure stays retryable. A cancelled or obsolete build is not
installed. Failed build, readback, installation or descriptor publication preserves
the last-good generation in memory and does not expose the rejected candidate.
An initial failure returns an error, with no successful empty site. Status remains
available; an asset request before first admission returns 503.

Installation reuses one owned physical `current` slot below the caller's fresh
launch prefix. Browser generation identities still change per attempt; they are
not filesystem slot names. Exact installation/readback and successful native
recovery cleanup precede publication. Held last-good bytes survive replacement.
An uncertain installation or cleanup does not publish success or silently remove
an ambiguous tree.

Each accepted candidate is currently limited to
`min(limits.memory_bytes / 8, MAX_GENERATION_BYTES)` (at most 8 MiB);
previous and candidate held bytes are bounded by twice that plus explicit source
snapshots/provider quotas. Client verification has the same 8 MiB cap. The ordinary
fixture caps its output at 1 MiB. These capacities are not a claim to support
arbitrarily large site assets.

External publication retains the current generation and at most one candidate or
retired generation under its selected byte quota. Before the next commit, retired
trees are removed only after exact path, regular-file, length and digest checks
against their recorded complete inventory. Foreign files, changed bytes, links and
missing entries prevent cleanup; no unrecognized directory is recursively deleted.
`DirectoryPublisher` holds itself against every later commit if an error follows
any possible filesystem mutation in that commit: staging/client/status creation,
partial writes/sync/rename, **or retirement deletion**. Even successful retirement
followed by a quota refusal holds the publisher; it is not a rollback. Unknown
creation I/O outcomes are conservatively held too. A known exclusive-create
refusal (existing entry, denied permission, missing/non-directory parent, invalid
input, or read-only filesystem) does not arm the hold unless an earlier action
already may have mutated the filesystem. Pure quota, encoding, generation-identity
or owned-tree integrity refusal before effects likewise permits a corrected later
commit. Foreign entries are never removed to make retry work: an operator must
restore the exact protected tree first. There is no reset/reconcile method on a
held publisher; native reconciliation and a new publisher in a new output-only
directory are required, not an automatic retry or claimed rollback. The old
current tree remains protected until the new status commits. This is bounded
current-view retention, not an archive or a fixed lifetime edit quota.

Before any retirement or status publication, a repeated **retained** `build_id`
must match its recorded complete descriptor length/digest and every resource
path/length/digest, with the incoming sealed bytes verified. The descriptor also
binds inventory identity and MIME metadata. A changed retained identity returns
`view_generation_reused` without publishing status or retiring bytes; an exact
identity can be reused. Retirement forgets that generation's identity: a fully
retired ID requires a fresh complete export, never a skip based on old history.
This is not lifetime nonreuse enforcement. `Watch` owns monotonically increasing
epoch-attempt identities; direct `Publisher` callers must likewise supply fresh
identities across retirement/restart to avoid stale URL/client identity reuse.

Served generations retain immutable `Arc` bytes. GET/HEAD responses reuse their
admitted length/digest rather than rehashing every unrelated resource on each
request. A later removed/tampered installation file cannot substitute bytes in a
held generation. Initial missing/tampered/symlinked readback rejects admission.
The in-memory router serves only the current last-good generation; old generation URLs become unavailable
rather than silently aliasing the new one. An in-flight response retains its exact
old bytes. It does not promise that all requests across a browser navigation are
transactional; missing old resources fail closed. External exports retain their
bounded complete generations and rely on the external server's explicit inventory
routing and trusted immutable-output custody. Do not serve the source/install root.

The HTTP profile allows 16 active/tracked connections, 32 parsed headers, 16 KiB
parser buffer, 8 KiB admitted header bytes, zero request body, and one request per
connection. A five-second total connection deadline aborts slow headers/reads/writes.
Cancellation stops acceptance and closes remaining connections; no unbounded drain.
At the cap, extra accepted sockets are immediately dropped; tracked connections
retain their deadlines. No queued-work or authenticated fairness guarantee is
made. Source analysis of the pinned Tokio 1.54.1 does **not** establish the proposed
accept-loop starvation defect: `net/tcp/listener.rs::accept` awaits
`runtime/io/registration.rs::async_io`, which calls cooperative `poll_proceed`
and records progress on every successful accept. `task/coop/mod.rs` uses a finite
per-poll budget (currently 128) and returns `Pending` when exhausted; the
current-thread scheduler polls tasks under that budget. Thus an always-ready
kernel accept backlog is not proof that Tokio's accept future stays ready
indefinitely. The bounded socket test below checks saturation on the system where it runs; scheduler behavior is not portable.

GET/HEAD return exact MIME/length, identity ETag, `nosniff`, `no-store` and
`no-referrer`; conditional/range requests receive a normal complete response, not
an unverified 304/range shortcut. Host/Origin/absolute-target rejection happens
before routing. No incoming forwarding header is trusted or echoed.

Neither descriptor rename, immutable URL, digest, nor native status establishes
universal atomic whole-tree installation, crash durability, authenticity, state
acceptance, or permission. Source freshness is relative to the last complete
native observation before descriptor publication; a subsequent edit is detected
on the next polling cycle. Publication failures cannot magically update an
unreachable external server: its last status may remain stale; the client explicitly
marks unconfirmed producer freshness after 15 seconds without a new event.

## Disposable refresh

Select `refresh` **and** `Mode::Disposable` / `--disposable`, and explicitly include:

```html
<script src="/__regen/client.js" data-regen-scroll="session"></script>
```

The include is part of the accounted authored HTML; the server does not mutate or
inject installed artifacts. The separate client and status responses have their
own exact byte identities. Do not put this include in editable/stateful pages,
protected dash, or controller shells. A query parameter cannot enable it.

The client uses same-origin, credential-free, no-store polling with bounded
response sizes, sequential queues and fetch deadlines. A native installed status
is only a candidate: the client checks epoch/counter consistency, descriptor SHA,
complete resource length/SHA/MIME and inventory relationship, then rechecks current
status before navigating to its admitted generation URL. Build/network/uncertain,
missing/tampered resource, out-of-order or changed same-event status preserves the
current page and announces stale status through a restrained native live region.
A producer restart requires manual recovery, not silent anchor reset. Scroll
retention uses one bounded session value only if the explicit include opts in;
denied storage does not block refresh. There are no credentials, form actions,
rebuild requests, CSS hot-swaps or stateful reload heuristics.
The client requires browser WebCrypto and streaming fetch in a secure context
(the supported numeric loopback origin is potentially trustworthy). Missing
browser prerequisites fail stale; there is no hash-bypass or remote-origin fallback.

## Ordinary watch example

`--ticks` is 1..86400 native polls (default 120); the example polls every 100 ms.
Press Enter on native stdin to cancel. EOF does not cancel unattended finite runs.
All source files are the three explicitly named fixture inputs. The consumer
creates a new `ROOT/view-LAUNCH` install prefix and a **new** export directory;
reuse of either is a native error, not destructive replacement. Detailed private
provider errors are not printed into served status.

## Check it

Run from the workspace root. For offline builds, first fetch the locked dependencies with `cargo fetch --locked` while online.

```sh
cargo test -p regen-dev --no-default-features --offline
cargo test -p regen-dev --no-default-features --features ordinary,refresh,http --offline
cargo test -p regen-dev --no-default-features --features http --offline --lib http::tests::current_thread_saturation_preserves_tracked_requests_timers_and_cancellation -- --ignored --exact --nocapture
node --test crates/regen-dev/tests/client.test.cjs
cargo tree -p regen-dev --no-default-features --edges normal,build --offline
```

Behavioral tests check the accepted
bytes/install/readback, initial failure, stale last-good, coalesced source changes,
sampled edit/restore, cancellation, uncertain descriptor and real faulted install,
missing/tampered/symlinked assets, exact/alias duplicate routes, traversal and writes,
sanitized external output, monotonic overflow, one writer, and nonblocking publisher
readback. Publication regressions exercise recoverable pre-effect quota/create
collisions and tree-integrity refusal, held retry after generation writes or
retirement effects, retained-ID byte/descriptor mismatch before status, exact
identity reuse, and fresh full writes after retirement. HTTP tests exercise the
actual maintained parser over sockets: Host and absolute target rejection, HEAD
length/body, method/body/header bounds, occupied bind without fallback, the
tracked-connection cap, slow-client deadline and cancellation. The ignored
saturation scenario runs both a control and two bounded OS-thread connection
producers against a current-thread runtime with 16 partial requests. Expected:
a 100 ms timer completes within one second, a completed tracked request returns
200/status bytes within two seconds, the other tracked sockets reach their
five-second deadlines, and cancellation joins within one second. The scenario
prints successful kernel connects and timer elapsed time, requires at least 64
successful flood connects, limits producers to seven seconds, and has an
independent eight-second cancellation watchdog. It does not prove a continuously
nonempty kernel backlog or scheduler fairness for all possible loads. Client tests execute
the actual shipped script: only complete verified generations navigate; failures,
restarts and duplicate/out-of-order identities retain the page. Node harness checks
are not real-browser qualification. Minimal active normal/build closure must contain
no Axum/Hyper/Tokio/TLS/auth stack. Optional lockfile package presence is not the same
as minimal active closure.

Prepare a disposable native root outside source, with explicit generic fixtures:

```sh
mkdir /tmp/regen-view-smoke-input
cp crates/regen-dev/examples/fixture/input.json /tmp/regen-view-smoke-input/input.json
cp crates/regen-dev/examples/fixture/selection.json /tmp/regen-view-smoke-input/selection.json
cp crates/regen-dev/examples/fixture/declaration.json /tmp/regen-view-smoke-input/declaration.json
cargo run -p regen-dev --no-default-features --features ordinary --example ordinary --offline -- /tmp/regen-view-smoke-input /tmp/regen-view-smoke-export launch epoch --ticks 600
```

Expected: stdout JSON has `latest_attempt:"installed"`, `attempt_sequence:1`,
`event_sequence:2`, `last_installed.build_id:"epoch-1"` and
`last_installed.entry:"/g/epoch-1/index.html"`. The new export has only selected
`g/epoch-1/index.html`, `g/epoch-1/descriptor.json`, and `__regen/status.json`;
no source files/client in this mode. The HTML contains “Field notes”. This path
requires no ReGen HTTP runtime. A separately configured external server may expose
**only** those exact manifest resources and status; for refresh also explicitly
expose the selected client. It must deny writes, directories/index listing,
`status.pending`, `__regen/pending-*`, symlinks, unrecognized/encoded/normalized
aliases and arbitrary fallbacks;
set explicit MIME/length/nosniff/no-store and its own bounds/access policy. A generic
repository file server is not an acceptable external configuration. An external
native adapter can instead forward exact `View::respond` results, preserving its
method/path admission and byte identities, without any ReGen HTTP dependency.

For the optional maintained embedded listener, use another fresh pair of roots
(or explicitly dispose of the previous **test-owned** directories first):

```sh
mkdir /tmp/regen-view-http-input
cp crates/regen-dev/examples/fixture/input.json /tmp/regen-view-http-input/input.json
cp crates/regen-dev/examples/fixture/selection.json /tmp/regen-view-http-input/selection.json
cp crates/regen-dev/examples/fixture/declaration.json /tmp/regen-view-http-input/declaration.json
cargo run -p regen-dev --no-default-features --features ordinary,refresh,http --example ordinary --offline -- /tmp/regen-view-http-input /tmp/regen-view-http-export browser epoch --ticks 6000 --disposable --http 127.0.0.1:43171
```

After an installed status is observed, in another terminal:

```sh
curl --noproxy '*' -i http://127.0.0.1:43171/__regen/status.json
curl --noproxy '*' -I http://127.0.0.1:43171/g/epoch-1/index.html
curl --noproxy '*' -i -X POST http://127.0.0.1:43171/__regen/rebuild
curl --noproxy '*' --path-as-is -i http://127.0.0.1:43171/g/epoch-1/../../input.json
curl --noproxy '*' -i -H 'Host: localhost:43171' http://127.0.0.1:43171/__regen/status.json
```

Expected: 200 sanitized installed status; HEAD 200 correct content length and no
body; 405 with `Allow: GET, HEAD` and no attempt counter change; traversal non-200
with no source bytes; wrong Host 400. Open the exact admitted entry URL from status.
Change the sentence in `/tmp/regen-view-http-input/input.json` with an editor while
keeping valid JSON: expect a newer installed attempt/descriptor, a single verified
navigation, and changed visible text. Replace that file with `{invalid`: expect
`latest_attempt:"failed"`, unchanged last-good build/digest and visible stale notice,
not an empty page or a reload. Restore valid JSON: expect another verified installed
entry. Delete/tamper an installed backing file after admission: the embedded view
must still return its original held bytes, never the new bytes. Missing/tampered
**pre-admission** readback and uncertain descriptor/install outcomes are covered by
the named behavioral tests, rather than a fake success fixture. Press Enter in the
native consumer terminal: no new admission and connections close. Run the same
bind a second time while the first listener is active: it must fail, not choose a
fallback address. Restart with fresh roots/launch/epoch; an already-open old client
must require manual recovery rather than trust a new producer silently.

In a desktop and a narrow browser, check normal operation, stale content, network loss, build failure, denied session storage, scroll retention and producer restart. These checks do not cover an external controller or native state storage.

## Dedicated model worker

`browser/model-worker.mjs` exports the actual dedicated-worker client:

```js
const worker = await ModelWorker.openObserved(identityBytes, identityArtifact, observations, {
  workerURL: admittedWorkerModuleURL,
  hostURL: admittedModelHostModuleURL,
  signal
});
try {
  const result = await worker.call(3, exactProjectBundle, {
    capacity: 8388608, editGeneration, signal
  });
  // Compare result.editGeneration with the current edit before using result.bytes.
} finally {
  worker.close();
}
```

This module is also the worker entry point. `workerURL` and `hostURL` are explicit
already-admitted trusted shell module locators: absolute, same-origin HTTP(S),
without credentials/query/fragment. They must come from the caller's trusted asset
inventory, never author input or a guessed source-tree sibling. The host module
loads its adjacent `bundle.mjs`; optional `regen-state/browser-host` embeds both
exact sources for explicit package-safe native serving. The worker entry has no
source-tree imports, network loader, server discovery or dependency on a Rust
regen-dev feature. This is not a gateway/session/refresh-controller implementation.

Messages are closed and bounded: exact observed manifest/artifact/binding bytes
(1 MiB identity, 64 MiB aggregate provenance), an operation in 1–5, at most 8 MiB
framed input/output, capacity and safe request/edit counters. Caller-owned input
and draft bytes remain intact; only bounded snapshots are transferred. All five
operations invoke `ModelHost.call` and the actual shared Rust/WASM implementation.
No JS model callback, reducer, projection, credentials, actor or authority handle
crosses this channel.

One call may be in flight; a second rejects without queuing. Every response must
match the exact request and edit ticket, closed ABI result fields and current
lifecycle. Consumers additionally compare the returned edit generation against
their current editor state. Cancellation, explicit close, trap, channel failure,
malformed/stale response or the fixed 5-second monotonic deadline terminates the
worker, rejects pending work and disables identity eligibility. A delayed reply
cannot restore it. There is no automatic recreation/retry/mutation replay.
Recovery requires explicitly opening a new worker with the same independently
admitted observations for a new independent local operation. Cancellation is
neither a state write nor rollback or proof that a native action did not happen.

The ordinary `regen-state/examples/browser/conformance.mjs` consumer exercises all
real fixture operations in the worker and compares complete bytes with native
expectations, then exercises cancellation, close, trap, a nonreturning WASM call
and explicit fresh admission. Trap/loop modules are test-only adversarial ABI
fixtures.

**Check it.** Exercise worker scheduling and browser transport:

```sh
node --test crates/regen-dev/tests/dash_browser/model-worker.test.mjs crates/regen-state/tests/browser.test.mjs
```

The Node scheduling double covers races/tickets/late replies without pretending
to execute a model. Run the real-browser/native procedure in the
[`regen-state` guide](../regen-state/README.md#verification) for actual shared WASM
execution and 5-second termination. Source and transport checks do not establish
security qualification, Domain Acceptance or external-action authority.
