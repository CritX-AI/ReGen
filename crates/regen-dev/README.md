<!-- SPDX-License-Identifier: Apache-2.0 -->
# regen-dev: read-only views and watches

> [!NOTE]
> This package is the preview library in the ReGen suite. For the `regen` command, install [`regen-cli`](../regen-cli/README.md) with `cargo install --locked regen-cli`. See the [installation guide](https://regen.critx.ai/guide/start/#install).

Watch selected sources and serve the last successful build while you edit. The native host runs the build. The browser can read accepted outputs and status and optionally reload the page. Choose who can reach the listener: loopback alone does not authenticate readers.

## Scope and completion boundary

Publish a generation only after the native host accepts the build, installs it,
reads the exact bytes back and commits the complete generation descriptor.
The view serves only the recorded inventory. If a later build fails, readers
keep the last good generation and see that it is stale.

Use the native watch callback with an external static publisher or the optional
HTTP/1 loopback transport. Both expose sanitized status. Stateless refresh
requires an explicit choice. The ordinary consumer and behavioral tests show
how to integrate the callbacks. The view provides no authored store, reducer,
scheduler, TLS or authentication. It cannot install tools, execute browser
shell commands, enroll engines or authorize effects.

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

### Build and serve a private generation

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

Use the printed URL to follow changes. The preview records the page under
`/__regen/preview/<session>/<page>`. **Open snapshot** opens the generated
page outside the preview. Reads of the current and previous generations
return their own bytes. Browser navigation to a retained older HTML page
returns to the live preview at that page. Expired pages return 404 with a
link to the preview. The service never substitutes newer bytes for an asset.

### Budget the session and bind the editor

`Limits::documentation()` allows up to 4,096 source files and 64 MiB per
capture. The inventory can contain 100,000 files totaling 8 GiB, with limits
of 64 MiB per file and 16 MiB for metadata. Site preview admits up to 256
generated routes and keeps at most 8 MiB of generated bytes in memory.

The native HTTP transport keeps up to sixteen connections and loads files
on demand. Budget for concurrent bodies and metadata in the documentation
supervisor (the OMP adapter uses a 2 GiB ceiling). The transport shares Host,
Origin, body, parser, deadline and cancellation checks. The crate provides no
process supervision, expiry or automatic restart.

Enable `editor` for a private catalog with independent roots. Static sites use
`regen.editor-session/2`. For live Markdown guides, `regen-cli` extends the
catalog to `regen.editor-session/3` so the editor can apply inline edits to
verified source ranges.

Successful publication atomically replaces `editor-session.json` outside the
HTTP inventory or removes it if the generation has no catalog. The attached editor must
authorize the frozen roots separately. It opens precise template spans and
uses a Markdown range only when the catalog binds it to the selected element.
A document binding alone opens the original without a selection.

**Check it.** Exercise inspection, the editor and documentation:
`cargo +1.100.1 test --locked --offline -p regen-dev --features http,inspection,editor`
and `cargo +1.100.1 test --locked --offline -p regen-cli --features documentation`.


## Native API

For a custom preview, give `Watch` the inputs to capture, a trusted builder
and a publisher. The builder receives a snapshot. The publisher commits a
verified generation and its status; the browser reads the resulting view.

### Capture sources and schedule builds

- `Sources { paths, maximum_bytes }`: ordered explicit dependencies, no repository
  discovery. `capture(&HostRoot)` returns immutable `CapturedSource { path, bytes,
  sha256 }`; `observe` hashes actual selected bytes, not mtimes. `signatures`
  reads length and modification time through the host’s path checks. Unix adds
  status-change time, device and inode. Windows uses creation time for idle
  polling and checks the bytes again before installation. Private native paths never enter
  status. Public source digests use the native inventory order.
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
  limits)` and `tick(builder, publisher, cancel)`: set a poll interval of
  25 ms–60 s. Supply up to 4,096 sources (`MAX_SOURCES`) totaling at most
  `maximum_bytes`, chosen from your build limits. The watch tracks one build
  and one dirty bit rather than queuing an event history.

  A change, pending rebuild or periodic `FULL_CHECK` (2 s) triggers capture
  and hashing of every dependency. Otherwise, when the metadata is unchanged
  and settled (older than 20 ms when read), a tick reads no bytes and skips
  the builder. The watch reports a selection or capture failure once and
  retries when source metadata changes.

  A monitor samples during the callback. A sampled change, read failure,
  final digest mismatch or cancellation invalidates the attempt. A dirty
  attempt schedules the next tick without installing obsolete output. An edit
  restored between polls may go undetected but cannot change the captured
  provider inputs. Capture is not an atomic repository snapshot; the host
  requires exclusive control of a trusted root.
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

### Admit routes and publish a generation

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

### Keep provider diagnostics private

`Builder::build` and `Watch::tick` return the parser-independent
`regen_build::EvaluationFailure` on failure: the original core `error` and
complete bounded `provider_diagnostics`. Failures before a provider runs have
an empty inventory. `Watch` preserves native causes instead of substituting
generic `view_build` text or storing a mutable last failure. Cancellation,
obsolescence and publication retain the provider observations admitted so far.
A failed obsolete build can return its native failure while public status says
`obsolete`.

Successful `Builder::build` returns `Built { generation, provider_diagnostics }`;
`Watch::tick` returns `Tick { changed, provider_diagnostics }`. Unchanged ticks
carry an empty inventory. Success, obsolete success, installation rejection and
cancellation return the current observations to the native caller. Another tick
requires no acknowledgment.

Provider messages can contain private source material. Keep them out of
`Status`, output-only exports, refresh events and HTTP resources. The `ordinary`
example returns typed fatal failures. It sends complete nonfatal failures and
successful diagnostic inventories to native stderr, and can omit invocation
records with no details. Builder and Watch do not print.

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
the last-good generation and does not expose the rejected candidate.
An initial failure returns an error, with no successful empty site. Status remains
available; an asset request before first admission returns 503.

Installation reuses one owned physical `current` slot below the caller's fresh
launch prefix. Browser generation identities still change per attempt; they are
not filesystem slot names. Exact installation/readback and successful native
recovery cleanup precede publication. Held last-good bytes survive replacement.
An uncertain installation or cleanup does not publish success or silently remove
an ambiguous tree.

### Retain and serve the last good generation

The held-memory share for generated products is `min(limits.memory_bytes / 8,
MAX_GENERATION_BYTES)` (at most 8 MiB). Site preview keeps larger products and
copied assets on disk, in a private temporary file per generation. Each response
reads only its admitted byte range. Allow temporary space for snapshots of both
the current and candidate generations. An in-flight response retains its snapshot
until it finishes. Other builders keep the held-memory limit unless they select disk pages.

For library consumers, `Resource::shared_body()` returns `Some` for an in-memory
product. For a disk product, use `Resource::file()` and `ServedFile::read_exact_at`
instead of reopening a pathname.

### Recover from an external publication failure

External publication retains the current generation and at most one candidate or
retired generation under its selected byte quota. Before the next commit, retired
trees are removed only after exact path, regular-file, length and digest checks
against their recorded complete inventory. Foreign files, changed bytes, links and
missing entries prevent cleanup; no unrecognized directory is recursively deleted.

`DirectoryPublisher` blocks all later commits if an error follows a possible
filesystem change. This includes creating staging, client or status files,
partial writes, sync, rename and retirement deletion. Even a successful
retirement followed by a quota refusal triggers the hold. Unknown creation
outcomes also trigger it.

Before any possible change, a quota, encoding, generation-identity or tree
integrity refusal permits a corrected commit. So does a known exclusive-create
refusal: existing entry, denied permission, missing or non-directory parent,
invalid input or read-only filesystem. An operator must restore the protected
tree; the publisher never removes foreign entries to enable a retry.

A held publisher has no reset or reconciliation method. Reconcile natively and
create a new publisher in a new output-only directory. The old current tree
stays protected until the new status commits. Retention bounds the current
view, not the lifetime number of edits, and provides no archive or rollback.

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

### Bound HTTP requests and report freshness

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
made.

A full kernel backlog alone does not establish accept-loop starvation. In
Tokio 1.54.1, `net/tcp/listener.rs::accept` awaits
`runtime/io/registration.rs::async_io`, which calls `poll_proceed` and records
each successful accept. The current-thread scheduler uses the finite per-poll
budget in `task/coop/mod.rs` (currently 128) and yields `Pending` on exhaustion.
Use the bounded socket test below to examine saturation on the selected system;
scheduler behavior is not portable.

GET/HEAD return exact MIME/length, identity ETag, `nosniff`, `no-store` and
`no-referrer`; conditional/range requests receive a normal complete response, not
an unverified 304/range shortcut. Host/Origin/absolute-target rejection happens
before routing. No incoming forwarding header is trusted or echoed.

Freshness refers to the last complete native observation before descriptor
publication. The next poll can detect later edits. An unreachable external
server may still show an old status; after 15 seconds without a new event the
client marks producer freshness as unconfirmed. Descriptor renames, immutable
URLs, digests and status do not establish atomic whole-tree installation, crash
durability, authenticity, state acceptance or permission.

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

### Check it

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
identity reuse, and fresh full writes after retirement.

HTTP tests exercise the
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
nonempty kernel backlog or scheduler fairness for all possible loads.

Client tests execute
the actual shipped script: only complete verified generations navigate; failures,
restarts and duplicate/out-of-order identities retain the page. Node harness checks
are not real-browser qualification. Minimal active normal/build closure must contain
no Axum/Hyper/Tokio/TLS/auth stack. Optional lockfile package presence is not the same
as minimal active closure.

### Export to a directory without HTTP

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

### Exercise the loopback listener and refresh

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

Expect, in order: 200 with sanitized installed status; HEAD 200 with the correct
content length and no body; 405 with `Allow: GET, HEAD` and an unchanged attempt
counter; a non-200 traversal response without source bytes; and 400 for the wrong
Host. While the listener is active, a second bind to its address must fail
without choosing a fallback.

Open the entry URL from status. Change the sentence in
`/tmp/regen-view-http-input/input.json` while keeping the JSON valid. Expect a
new installed attempt and descriptor, one verified navigation and the updated
text. Replace the file with `{invalid`. Expect `latest_attempt:"failed"`, an
unchanged last-good build and digest, and a visible stale notice without a
reload. Restore valid JSON and check for a new verified entry.

Change or delete an installed backing file after admission. The embedded view
must still return the original held bytes. The behavioral tests cover missing
or changed bytes before admission and uncertain descriptor or install outcomes.

Press Enter in the native consumer terminal. Connections should close and no
new admission should occur. Restart with fresh roots, launch and epoch; an
already-open client must require manual recovery before trusting the new producer.

In a desktop and a narrow browser, check normal operation, stale content, network loss, build failure, denied session storage, scroll retention and producer restart. These checks do not cover an external controller or native state storage.

## Dedicated model worker

`browser/model-worker.mjs` exports the actual dedicated-worker client:

```js
const worker = await ModelWorker.open(identity, observations, {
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
security qualification, domain acceptance or external-action authority.
