<!-- SPDX-License-Identifier: Apache-2.0 -->
# Separately installed browser observation adapter

This original Apache-2.0 package is an **environment-bound observation adapter**,
not the deterministic model-to-SVG renderer, browser extension UI, SDK, semantic
oracle, independent round-trip experiment or completeness qualification. It has
no npm dependencies, installer, downloader, browser relay, TCP debugger, shell,
PDF/archive/workflow feature or dependency on private geometry. Do not add it to
the minimal host's runtime closure by implication. No Cargo workspace member or
host recompilation is needed to register changed adapter/runtime/resource bytes.

## Native prerequisites and host limits

Select an already installed Node **22 or later**, a Chromium supporting the exact
CDP commands below, an already built `regen` with its `executable` facade, exact
browser version pins, and a complete explicit runtime/data/library inventory.
No script here installs, resolves or searches for any of these. Browser/runtime
rights and native evidence remain separate from this source license.
The facade **refuses the descriptor on every
target**: its executable descriptor decoder/view and provider registry accept or
hardcode only `pure_deterministic`. The integrating host must preserve and admit the
already frozen `environment_bound` enum through a separately selected observation
policy. Without that policy, `executable-identity` rejects this
descriptor; preparation stops there rather than relabel the browser pure. Native
scratch support below is a second independent prerequisite, not that gate's fix.


The existing frozen executable registration is `regen.local-executable/2`; its
schema and native profiles belong to the host. **Current Linux
`linux-landlock-seccomp/2` and macOS `macos-seatbelt/2` cannot run the observer:**
they intentionally prohibit the profile/cache writes Chromium needs; macOS also
prohibits its child fork. The adapter rejects these profiles as
`native_writable_profile_unavailable` before creating a browser profile. Preparation
and inert identity checks may still be used to inspect their exact closures. A
Node startup/address reservation failure can precede even that rejection. Do not
weaken those profiles or add `--no-sandbox`, relax frozen generic limits, silently
switch to a trusted policy, or interpret a bound JSON asset as a new native grant.

Windows `windows-job-trusted/1` is the only existing selectable execution path in
this source. It is **trusted**, not filesystem/network isolation. Its Job controls
and native descendants/pipe behavior require actual target qualification. Supplying
CDP request interception or host-resolver flags is not an OS sandbox. Its actual
Node/Chromium committed-memory feasibility under the effective budget is unknown.

**A hard browser-profile spool limit additionally requires an externally enforced
quota on the exact caller-authorized work root.** Chromium disk-cache flags alone
are advisory and do not meter the whole profile; this extension reports that
limitation. Do not qualify the spool cell without a real quota/native control.
The host's existing stream spool budget still strictly bounds observation output.
The work root must be initially empty, owned by the caller, private to this
invocation and unavailable to concurrent writers (private ACL on Windows).
Source files and installed runtime members must be protected from mutation.

Required host integration capability, not a new schema implemented here:

1. One explicit scratch-capable native selector, preserving the existing deny-write
   selectors, with a canonical initially-empty owned root bound in native authority.
2. Writes only beneath its fresh invocation profile; deny source/member mutation,
   ambient filesystem, navigation/network and process-group/Job escape.
3. Enforced work-root disk quota no greater than negotiated spool bounds; owned
   descendant-tree termination on cancellation/failure/deadline and retained EOF.
4. Separate explicit virtual-reservation ceilings and measured/enforced private
   resident/committed process-tree budgets. The host's existing 8 GiB AS ceiling
   is not proof Node/Chromium can start, and changing it is not an RSS bound.
5. Exact executable/argv/environment/library/data/font custody, target-native fault
   evidence, and runtime license inventories. Held-file hashes are not immutable
   loaded-image proof.

Those native controls, not additional browser flags, close the stronger Linux/macOS
and hard-spool/RSS cells. A new reviewed native selector must be integrated into
this leaf's `checkPolicy`, preparation and closed report schema as part of the same
host cutover. This source does not invent its ID, registration fields or approval.

## Exact source inventory and entry points

| Files | Responsibility |
| --- | --- |
| `src/adapter.mjs` | One-invocation direct executable entry; fixed `--descriptor FILE --launch-policy FILE`; stdout is only framed bytes. |
| `src/wire.mjs` | HELLO/ACK/INVOKE/READY, positive bounded duplex credit, raw DATA, cancellation, COMPLETE, finite queues/streams/frames. |
| `src/data.mjs` | Bounded duplicate-key-free UTF-8 JSON and streaming SHA-256 file identity. |
| `src/config.mjs` | Closed config, exact declared resource identities, selected output declarations. |
| `src/cdp.mjs` | Bounded NUL-delimited Chromium fd3/fd4 transport, serialized writes, bounded in-flight commands/events; no event backlog. |
| `src/browser.mjs` | Fixed browser launch policy, owned profile, interception, actual sampling and environment report. |
| `schemas/config.schema.json` | `urn:regen:browser:config:1` exact supplied host config schema. |
| `schemas/environment.schema.json` | `urn:regen:browser:environment:1` closed Report schema; explicit dependencies on config and common schemas. |
| `schemas/octets.schema.json`, `profiles/octets.txt` | Closed parser config and honest finite-octet output profile. |
| `fixtures/vector.html`, `fixtures/palette.css` | Public font-independent rectangle, real palette change and paused CSS animation. |
| `fixtures/stall.js` | Explicit browser-only noncooperating failure fixture for native timeout/cancellation; never Node eval. |
| `tools/prepare.mjs` | Installed-byte hashing, static package copy, native registration, closed resources, complete plan/consumer argv. |
| `tools/run.mjs` | Single ordinary `executable-build` invocation; retain exact stdout/stderr/status; never retry. |
| `test/protocol.test.mjs`, `test/config.test.mjs` | Authored strict metadata/resource/credit/cancellation/EOF regressions, without a browser. |
| `test/browser.native.test.mjs` | Opt-in actual native facade/browser style, palette, PNG/SVG, denial, cap, timeout, environment/fallback regressions. |
| `package.json`, `LICENSE`, `NOTICE`, this file | Independent source packaging and rights. |

The package exposes no generic plugin API. Internal module exports are specific
to this driver and its tests. `prepare(selectionPath, output, regen)` and
`consume(root)` prepare a package and run its consumer; neither registers a provider implicitly.

## Configuration, resources and actual observations

Every browser resource is a supplied ordinary host artifact with a unique exact
synthetic-origin path, artifact ID, MIME type, kind, byte count and SHA-256. Only
`https://regen.invalid` exact path requests are fulfilled, in memory from verified
bytes. Queries, fragments, credentials, redirects, undeclared imports/fonts/images,
new navigations, workers/frames, downloads, sockets, event streams, non-GETs and
undeclared scripts reject. CSP and CDP loading/audit failures reject missing
resources rather than silently sampling an ambient fallback. Browser startup still
requires the selected native ambient-access boundary discussed above.

Default script mode is `deny`. `declared_external_only` admits only explicitly
supplied external script resources at the synthetic origin. No caller expression,
inline script, Node eval, host command or source write is accepted. Inspector
observation functions are fixed registered package code in an isolated browser
world. Their execution is observation machinery, not caller script authorization.

Config selects viewport/device scale (1 or 2), color scheme, reduced motion,
locale/timezone, exact browser product/revision/protocol/JS and Node version,
unique semantic target IDs with exact-one CSS selectors, bounded selected computed
properties, explicit animation names and sample time, readiness and output roles.
There is no readiness JavaScript callback. The selected condition waits for the
new document, document fonts and declared images, then pauses and seeks every
admitted CSS animation. An undeclared/ambiguous animation or target rejects.
Arbitrary JavaScript clocks/randomness are not frozen or declared deterministic.

Actual fonts are obtained from `CSS.getPlatformFontsForNode` for selected targets
and their bounded descendants, not inferred from CSS family names. `supplied_only`
rejects system fallback with rendered glyphs, and requires actually requested
supplied font bytes for a custom-font claim. `report_fallback` explicitly retains
fallback observations.
For supplied-only sampling, the driver first disables ambient `local()` font
resolution with Chromium's explicit
[`CSS.setLocalFontsEnabled`](https://chromedevtools.github.io/devtools-protocol/tot/CSS/#method-setLocalFontsEnabled)
control. A browser without that command is unsupported, never silently retried
with ambient local-font resolution. The selected setting is reported.
`no_observed_glyphs` is a selected-population observation,
not an assertion that the entire machine/browser is font-independent. Individual
custom-font-to-file attribution is unknown; no overall font-determinism claim is
made. Unsupported shadow/pseudo-content populations are not pinned-font evidence.

Declared outputs are: required `styles` JSON, required closed `environment` Report,
and optional raw selected-target PNG / browser-derived SVG. Role names are caller
selected, each with an exact host `output-declaration` resource and cardinality.
PNG is an in-viewport crop with conservative worst-case allocation admission.
SVG requires a selected SVG root, rejects active/external SVG constructs, removes
class/event/href links and inlines **only selected properties** at the paused time.
It is a browser/style snapshot, not an independently equivalent standalone SVG.
Layout outside the crop can affect any observed pixels. Source locations remain
`generated_unknown_source_locations`: browser DOM is not source-line provenance.

The environment Report records actual Browser.getVersion fields, actual Node
version/platform/architecture, exact browser/runtime member byte identities without
private paths, supplied resource identities and actual requests, selected viewport,
locale/timezone/media/sample/readiness, observed fonts, native selector, raw/CDP
bounds and limitations. It never calls browser output pure or verified semantics.
Its exact schema dependencies are supplied resources, never downloaded by `$id`.

Required installed CDP command closure (unsupported commands reject, with no
lower-claim fallback): `Animation.enable`; `Audits.enable`; Browser
`getVersion`, `setDownloadBehavior`, `close`; CSS `enable`,
`setLocalFontsEnabled`, `getPlatformFontsForNode`; DOM `enable`, `getDocument`,
`querySelector`, `querySelectorAll`, `describeNode`; Emulation
`setDeviceMetricsOverride`, `setLocaleOverride`, `setTimezoneOverride`,
`setEmulatedMedia`; Fetch `enable`, `failRequest`, `fulfillRequest`; Network
`enable`, `setCacheDisabled`, `setBypassServiceWorker`; Page `enable`, `navigate`,
`createIsolatedWorld`, and selected-PNG `captureScreenshot`; Runtime `enable`,
`evaluate`; Target `createBrowserContext`, `createTarget`, `attachToTarget`,
`setAutoAttach`. The actual document's Intl locale/timezone, navigator language,
viewport/device scale and media-query color/motion state must match selection;
accepting a setter command alone is insufficient.


The finite-octet parser is intentionally **not** PNG/SVG/JSON grammar validation.
It allows ordinary host acceptance of raw observational payloads without inventing
a semantic checker. The closed environment Report is separately schema admitted.
The host's `format_validity` label therefore means the declared finite-octet grammar
only; do not promote it to file-format, semantic, round-trip or coverage evidence.
Applications needing an independent PNG/SVG checker must explicitly register and
bind that real checker through the existing facade.

## Bounds and failure lifecycle

Provider limits are in `src/wire.mjs`; HELLO negotiates elementwise minimum
host/provider/selected limits and INVOKE must match. Input/resource retained bodies
are admitted **before allocation** to at most `memory_bytes/128`, each browser
resource at most 1 MiB, with at most 64 browser resources, 16 targets, 32 selected
properties/target, 32 animations, 4 open streams, 32 in-flight CDP commands and 16
resource interceptions. No whole unbounded source/DOM/CDP/event queue is kept.
CDP message storage is at most `min(16 MiB,memory_bytes/16)`, events at most 8192;
JSON nesting/tokens, protocol frames and all output/report inventories are bounded.
Selected target font traversal is bounded to 64 descendants; SVG to 1024 elements,
document sampling to 4096 elements. Exceeding a supported population rejects,
never truncates or returns a smaller successful observation.

All requested observations must fit stream/declaration/report/aggregate output and
spool bounds before any output starts. Raw host DATA is never base64. CDP requires
internal base64 for fulfill/screenshot, admitted under separate conservative memory
caps. Report JSON also fits the host's `memory_bytes/512` decode budget. The Node
heap flag does not replace native browser/process-tree memory control.

Cancellation is received independently of output credit while inputs arrive,
Chromium/CDP work runs, and output streams drain. Abort rejects pending CDP/credit
waits, kills the owned browser root and returns no partial successful generation.
The authoritative native host terminates its containing group/Job and enforces
wall/cancel/kill grace and EOF; this extension does not claim an independent
all-descendant census. Success requires Browser.close, zero browser exit, closed
browser pipes, then complete host stream/hash inventories and clean protocol EOF.
On failure a potentially still-owned profile is retained for host containment
and cleanup, not recursively deleted under an unknown descendant. Diagnostics use
finite codes, never browser stderr, arbitrary stack traces, source paths or URLs.
No automatic retry, partial install, hidden fallback or child-chosen destination.

## Install, register and run

Run only in an explicitly authorized disposable local environment. The variables
below are caller-selected **absolute canonical paths**, not executable names to
resolve through PATH. `$OUT` and `$TEST_ROOT` must not already exist; `$WORK_ROOT`
is an existing private empty root on the selected externally quota-controlled
volume. Do not use an existing user browser profile or ambient temporary root.
On Windows use the ordinary spelling that Node's native realpath returns
(`fs.promises.realpath`, as `tools/prepare.mjs` uses): `C:\…` or
`\\server\share\…`, in the case the file system reports, without 8.3 short names
or junctions. Use canonical parent directories for paths that do not yet exist.

Prepare these closed local inputs (outside the source package):

- `browser-version.json`: actual retained `Browser.getVersion` fields **only**:
  `product`, `revision`, `protocolVersion`, `jsVersion`, from the exact selected
  already-installed browser in a separately authorized native environment. Pin all
  four; product `--version` output alone is insufficient. This is a prerequisite,
  not a guessed expected value or permission to launch an unregistered provider.
- `runtime-inventory.json`: array of `{id,path,kind}` for every additional exact
  installed Node/Chromium library, browser helper/data/pak/ICU/snapshot/config and
  owned font needed by the selected deployment. Paths canonical regular files,
  kind `runtime` or `asset`, IDs path-free stable names. No directory wildcard,
  runtime discovery or inherited environment is assumed. Empty is valid only for
  a genuinely self-contained runtime closure, not as a convenience fallback.
- `selection.json`: exact fields `format: "regen.browser-selection/1"`, `browser`
  (absolute installed executable), `browser_version` (the four-field object above),
  `runtime_inventory` (absolute inventory file), `browser_environment` (explicit
  key/value closure, usually `{}`), `work_root`, `native_policy`,
  `address_space_bytes` (explicit `null` on Windows, registered positive ceiling
  on Linux/macOS), `profile_spool_bytes` (positive, at most 16777216, leaving room
  for all declared output maxima; the generic recipe reserves 622592 output bytes).
  An 8 MiB quota-controlled profile selection fits that declared spool reservation;
  actual browser disk feasibility still requires native execution.
  The allowed explicit browser environment keys are SystemRoot, WINDIR, LANG,
  LC_ALL, TZ, FONTCONFIG_FILE and FONTCONFIG_PATH. Bind files named by these values
  in the inventory. Clearing parent environment does not grant missing assets.

No hash placeholders are used: preparation streams actual installed/member bytes
and writes their exact SHA-256/lengths. It copies only this source package, not a
browser/runtime, then uses the **existing** compiled facade's inert metadata and
identity commands. The selected Node executable itself is the native registration
root/package identity; all imported modules, descriptor, fixed launch policy,
browser executable and supplied runtime members are separately registered.

```sh
"$NODE" extensions/regen-browser/tools/prepare.mjs "$SELECTION" "$OUT" "$REGEN"
"$REGEN" executable-identity --root "$OUT" \
  --registration browser.registration.json --adapter-descriptor browser.descriptor.json --json
# Only after the selected native writable-root/quota/memory prerequisites hold:
"$NODE" extensions/regen-browser/tools/run.mjs "$OUT"
```

`browser.registration.json` binds fixed Node argv (`--no-addons`,
`--disable-proto=throw`, 64 MiB old-space), canonical script, descriptor and launch
policy. Changing ANY installed member, argv, descriptor, runtime, environment or
launch policy requires explicit renewed registration/identity and matching plan
bindings. The launch policy is not a resource a page/config can choose. Browser
flags are fixed package code; no `--no-sandbox` or caller flag pass-through exists.

Preparation emits `browser.descriptor.json`, `browser.launch.json`,
`browser.registration.json`, `host-package.bin`, `host-descriptor.json`,
`host-runtime.json`, exact `*.bytes` sources, `browser-plan.json`,
`consumer-argv.json`, and `preparation.json`. The resource set includes configuration,
all three schemas plus their common dependency, octet profile, parser configuration,
policy, validators, each output declaration, and exact document/CSS bytes. Resource
closure is the existing sorted compact encoding, not a new host protocol.
After required host admission/policy integration, adding or renewing this
separately registered extension requires no host recompilation. The JSON argv
uses `executable-build`; `run.mjs` validates its fixed command/root, executes once
without a shell, and retains
`host-result.json`, `host-stderr.txt`, `host-exit.json`, including real failures.
Successful installed outputs are `observation-output/{styles.json,environment.json,
preview-png.png,snapshot-svg.svg}`. On success `run.mjs` also writes
`observation-inventory.json` and invokes the ordinary `verify-inventory` against
those exact installed files, retaining `inventory-verification.json`, stderr and
exit status. This is host byte-inventory checking only, not semantic/browser
qualification; the host remains the acceptance owner, not this script.

The compiled-facade recipe deliberately binds the disclosed octet parser for raw
outputs and the exact Report schema. This is **not** independent grammar/semantic
qualification. A downstream stronger validator is selected, not assumed.

### Check it

```sh
"$NODE" --test extensions/regen-browser/test/protocol.test.mjs \
  extensions/regen-browser/test/config.test.mjs
# On a selected native cell with the prerequisites above, serial disposable roots:
REGEN_BROWSER_SELECTION="$SELECTION" REGEN_BROWSER_HOST="$REGEN" \
REGEN_BROWSER_TEST_ROOT="$TEST_ROOT" \
  "$NODE" --test extensions/regen-browser/test/browser.native.test.mjs
```

Use the equivalent explicit environment map on Windows. Missing opt-in variables
skip the browser cell; a selected-but-broken native environment fails, never counts
as a browser pass. The automated Node suite runs config and protocol tests without
a browser, including a real provider child's raw lifecycle/cancellation/EOF and an
in-memory CDP concurrency test. It does not run the Windows observer. The opt-in
native test exercises real CSS palette,
250 ms paused animation, PNG/SVG/report output, undeclared import denial, PNG cap,
noncooperating browser-script timeout, environment mismatch and actual system/
`local()` font fallback. Retained authored tests or prepared registrations are
not observed execution evidence.

Integration qualification additionally requires the ordinary host cancellation
token **after browser launch**, withheld output credit, descendant-held pipes, actual
native quota/memory faults and renewed-member/no-recompile cases, with retained
native process/root-reaping/EOF observations. The direct protocol cancellation
regression alone cannot establish browser descendant containment. Check those properties with the browser running.

No source delivery, passing local check, package creation or runtime registration
grants publication, deployment, registry rights or replacement of a user profile.
