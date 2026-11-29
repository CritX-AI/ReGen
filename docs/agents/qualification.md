<!-- SPDX-License-Identifier: Apache-2.0 -->
# Qualification and testing

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Install ReGen and convert a file](../start.md).

**Use this page to:** find what 2.0.0 supports, choose the checks for a release or a change, and read what each check leaves open.

## Current status

ReGen 2.0.0 is built and tested with Rust 1.100.0 on:

- Linux x86_64 (`x86_64-unknown-linux-gnu`), glibc 2.44 or later.
- Windows 11 x64 (`x86_64-pc-windows-msvc`), build 26200 or later.
- macOS 27 or later on Apple silicon (`aarch64-apple-darwin`).

Hosted checks run in a Linux x86_64 container with glibc 2.44, on Windows Server 2025 x64 build 26100 and on macOS 27 on Apple silicon. Before release, a maintainer runs the checks on Windows 11 x64 build 26200 or later, outside the hosted workflow.

The `regen` executable and the `regen-assets` extension require Rust 1.100.0. The other eight libraries build with Rust 1.98.1 or later and their tests run with Rust 1.100.0. Older operating systems and other targets are not supported. The supported user paths are the default site and report workflows and the JSON-to-TOML reconstruction check. The [release notes](../release.md) distinguish these from features included without full qualification.

A result covers the target, build, inputs and relation actually checked. A test file or CI job is not a run, and a passing case does not qualify a whole grammar.

## Supported user paths

- **Sites and reports.** Create a site or report with `regen init`, edit its content and shared template, build it with `regen run` and open it with `regen preview`. Check the routes and local links. A missing include or malformed edit must leave the last good generation in place. Restart the preview if you change its frozen launch manifest.
- **JSON to TOML and back.** Run `regen roundtrip` on the JSON, then compare the TOML with an independently written expectation, including the large integer. Check the way back against the selected relation (JSON values or exact bytes). The two comparisons answer different questions: an incorrect mapping can still be reversible.

Exercise both paths with the CLI built from the pinned sources on a clean machine. The [task map](../map.md) links to the examples; the [Build checks](#build-checks) section describes what a local smoke run establishes.

## Scope of a check

- Select the platform, features and consumer path. Exercise the CLI or embedding API, the installed contents, the rendered guide and known regressions for that path.
- For downstream integration, run the consumer against its pinned ReGen revision.
- State what the caller must supply: a controlled host, source and destination trees, the toolchain, and any explicitly registered native workers. A supplied-byte test does not cover an authenticated service, a state change or a native runtime that was not exercised.

## Routine checks and release checks

- Pushes and pull requests to `main` run CI on every system. On `ci/<targets>/<name>` branches or by manual dispatch, select `linux`, `windows`, `macos` or `all`. A hosted run covers its selected suite and image. It does not qualify untested features or prove that an extracted installation works.
- Stage records keep `skipped`, `failed` and successful outcomes distinct.
- The workflow publishes only from `main`, with the version tag on the dispatched commit, in the `release` environment. Tag only a commit whose hosted checks passed.
- Release-prose or CI-scheduling change alone: render affected manuals, exercise changed scheduling/consumer path, keep earlier evidence with its original source scope. No rebuild of unchanged API documentation or replay of full native/browser campaign.
- Runtime, dependency, packaging or trust-boundary change: its relevant checks return to required set.

Push the release commit to `main` and wait for the hosted checks. Dispatch **Release ReGen** from `main` with the workspace version and `rehearse`. It builds every crate listed by `python3 ci/release.py order VERSION` from their archives, checks the three prebuilt executables and the linux/amd64 image, and leaves run artifacts without publishing. Check the package names and versions, then tag the same commit `v<version>` and dispatch `publish`.

Set `CRATES_IO_OWNER` in the `release` environment to your registry owner login. If it is unset, preflight accepts new names but stops before any crate upload if any name already exists. Publication repeats the checks, publishes the GitHub release assets, pushes the checked image, then publishes missing crates in dependency order. If an anonymous pull fails, publication stops before the crates. Make the package public and re-run the failed jobs. The first five new names can be uploaded at once; after that the job waits for crates.io to allow one more every ten minutes.

If a run stops, re-run its failed jobs: they keep the dispatched commit and the checked archives and image. A new dispatch works only while `main` still points at the tagged commit; it rebuilds and checks everything again, and an image already pushed must have the same digest. Published assets, images and crates cannot be withdrawn. If published assets are incomplete or a digest differs, investigate and use a new version. Never move the tag.

## Checks on every selected path

1. **Output is right.** Installed CLI or public embedding API, realistic input, independently authored expected output. Include workflow's awkward values: large integers, Unicode, false/null, nested links, deliberately lossy transformation.
2. **Failure preserves valuable state.** Malformed or missing input, resource/size refusal, failed replacement; last good output retained. Uncertain installation: [Installation states](installation.md#installation-states).
3. **Boundary holds.** Source/destination confinement, changed digests, duplicate members, undeclared resources, escaping on selected path. Public packets exclude credentials, private source paths, runtime state.
4. **Product can be consumed.** Selected package, lockfile, feature closure, notices; documented command run from delivered artifact, not only a developer's checkout. Missing prerequisites need actionable diagnostics. No advertised command may be a stub.
5. **User can inspect result.** Actual rendered pages, local navigation, keyboard use, narrow viewport. Record source, binary, toolchain, features, profile, platform, input, configuration and output bindings with native result.

- Demonstrated integrity, authorization, recovery or incorrect-output defect in advertised path blocks release of that revision; lint or formatting debt must not displace it.
- Required checks on `main`, required reviewers for `release`, Discussions and private vulnerability reporting are repository settings. Public visibility for `ghcr.io/critx-ai/regen` is a package setting.
- Security- or safety-conscious work: owner also supplies actual hazard/threat model and acceptance relation.
- A release grants no certification, proves no whole domain and makes no unsuitable oracle independent.

## Deferred qualification

- Original architecture and case inventories remain comparison baseline; keep their full denominators, failures and unrun cells.
- Deferral changes scheduling and advertised scope. It never turns `not_run` into `pass` or removes failed row from existing report.
- A feature may stay implemented but unqualified for a release. The release notes state its status, prerequisites and what is not claimed. If a supported user path starts to require the feature, run its positive, refusal and recovery cases.

These limits describe the available evidence; they are not approved exceptions. A link check on the guide alone does not cover the full API assembly.

| Deferred population | Reason | Residual risk | Reopen when |
| --- | --- | --- | --- |
| All grammar constructs and operation/profile combinations | The named profiles exercise pinned cases and boundary regressions. | An untested construct can convert incorrectly. | A profile adds a construct; add its pinned cases and run the corresponding corpus slice. |
| Other native targets and feature combinations | Native checks cover the supported matrix, not every Cargo selection. | An untested combination can build or behave differently. | A native runner is enrolled for a new target or a new feature profile is offered. Cross-compilation alone does not count. |
| Browser, device and screenshot combinations | Reader checks select desktop and narrow layouts, keyboard use and resource closure. | Layout or navigation may fail in an untested browser. | A browser is advertised, an interaction changes, or a compatibility defect is reported. |
| Authenticated services, external engines and database integrations | Local checks exercise individual components, not each deployed combination. | A runtime join may mishandle access, mutate state incorrectly or misread data. | A supported workflow first calls that runtime, or its service, engine or database version changes. |
| Studio models and resource packs | Native and WebAssembly checks exercise selected models and resources. | The two runtimes can disagree on a different pack. | A representative pack becomes available or a consumer selects a new model or pack. |
| Longer fuzz, load and fault campaigns | Routine checks cover finite size, depth, time and interruption cases. | A larger or longer run may crash or exhaust resources. | A size or depth limit changes, or a user reports a fault the finite checks missed. |
| Broader proofs and preservation relations | The reconstruction check compares only the declared relation. | A reversible conversion can still map a value incorrectly. | A release claims a preservation property beyond the declared reconstruction relation. |
| Full API assembly and native rebuilds on each prose edit | A guide render and link check exercise edited pages directly. | The API reference or package contents can go stale between releases. | Before each release, or when a public API or package changes. |
| Editor dispatch, concurrent large edits and assistive technology | These need the actual editor, transport and devices. | Dispatch may fail, concurrent edits may saturate the transport, or a reader may be unable to edit. | A platform, capacity or accessibility claim is made, or a defect is reported. |
| Diagram and showcase input and device combinations | Native regressions and browser checks use selected graphs and gestures. | Other graphs may overlap or touch navigation may fail. | A new layout, input boundary, device claim or reported defect requires its own case. |
| Documentation producer: upstream APIs and reader populations | Local checks cover generated pages, not upstream API correctness or long-term usability. | A linked API or an untested reading task may fail. | The guide claims support for that API or reader population, or a reader reports a defect. |
| Diagram components: arbitrary layouts, scripts and assistive technology | The examples use named layouts, fonts and browser tasks. | Glyphs, navigation or legibility may fail for other readers. | A new script, device or usability claim is selected; test the same diagram with that population. |

## Reusable qualification work

- Fix the release’s use cases, profiles and required observations before running them.
- One deferral row per omitted population: population, reason, residual risk and reopening trigger, with the owner named in each row or once above the table.
- One real end-to-end consumer plus focused boundary regressions, not several mock layers repeating same values.
- Reuse upstream fixtures, pinned independent expected bytes and immutable oracle bytes; no second corpus.
- Upstream suites are pinned, not carried: `python3 scripts/materialize_upstream.py` reproduces them from the pins and refuses any difference; `python3 scripts/native_ci.py conformance --target TARGET --output NEW_DIR` runs the materialized suites. Ordinary `cargo test` leaves these tests ignored. An ignored suite is a suite not run, never a pass: [Materialization](formats.md#materialization).
- Requirements formats have their own pins: [`crates/regen-formats/tests/upstream-requirements/sources.json`](../../crates/regen-formats/tests/upstream-requirements/sources.json) (suites `reqif`, `reqif-tools`, `sphinx-needs`, `docutils`, `sysml`, `sysml-api`). `python3 scripts/materialize_upstream.py --suite reqif --suite reqif-tools --suite sphinx-needs --suite docutils --suite sysml --suite sysml-api` downloads and verifies them; `--list` prints each pin, `--offline` re-verifies without the network. `docutils` is a release archive pinned by digest on `files.pythonhosted.org`, not a commit. Each of the two pins under review (`reqif-tools`: tool exports of unestablished provenance; `sysml`: EPL-2.0) is a test target of its own (`upstream_reqif_tools`, `upstream_sysml`) and is dropped by removing the pin, its directory and that target. The suites' targets, ignored until materialized: `upstream_reqif`, `upstream_reqif_tools`, `upstream_rst`, `upstream_sysml`; `upstream_requirements_pins` always runs. What they observed: [requirements evidence](formats.md#requirements-evidence).
- Reference engines are pinned, not installed: [`crates/regen-formats/tests/engines/engines.json`](../../crates/regen-formats/tests/engines/engines.json) records every wheel, schema file and archive with URL, size, SHA-256 and stated licence. `python3 scripts/reference_engines.py prepare` builds one environment an engine under the git-ignored `.regen-engines/`: a virtual environment with exactly the pinned wheels (`pip install --no-index --no-deps --require-hashes`), the ReqIF schema files behind a local XML catalog, the selected members of the Pilot Implementation's archive. Nothing enters the system or the user's Python. `prepare --offline` re-verifies without the network; `list` prints each pin. Host tools, never installed by the command: `xmllint` (libxml2) and a Java 21 runtime; wheels are pinned for CPython 3.13 and 3.14 on Linux x86_64.
- `python3 scripts/reference_engines.py run ENGINE INPUT --result FILE [--needs-config TOML] [--show NAME]` writes the engine's output as a reference artifact and `FILE.engine.json` beside it: engine, version, the origin to state (`engine:docutils 0.23`, `engine:sphinx-needs 9.2.0`, `engine:reqif 0.1.0`, `engine:xmllint-reqif 20110401`, `engine:sysml-v2-pilot 2026-09.1`), digests of input, resources and output. Supply it to `regen measure --reference FILE --reference-origin 'engine:NAME VERSION'`.
- What each engine is independent in. Docutils: block and directive boundaries, section structure; it knows no need directive. Sphinx-Needs: need detection, identifiers, types, titles, option values, links; compared in the view, its `content` passes through ReGen's own RST reader. `reqif`: parser and object model; the reshaping into the view ([`tests/engines/reqif_view.py`](../../crates/regen-formats/tests/engines/reqif_view.py)) is ReGen's and shares its reading. `xmllint`: another parser and the normative schema; it says nothing about the view. Pilot Implementation: parse, validation, name resolution with the model libraries, and the [element exports](formats.md#sysml-v2-element-arrays) of the listed textual fixtures. A record keeps `independence: not_stated` unless the caller states it.
- Agreement tests are ignored until the engines are prepared. `tests/engines.rs` runs one example per engine; `rst_engines`, `sysml_engine`, `sysml_json_engine` and `requirements_engines` use the [same harness](../../crates/regen-formats/tests/common/engine.rs). The by-hand reference-engines command (`python3 scripts/native_ci.py engines --target x86_64-unknown-linux-gnu --output NEW_DIRECTORY`) re-verifies the environments offline, fails where one is missing, and runs `engines` and every agreement target. For just the element exports, run `cargo test --locked --offline -p regen-formats --features reqif,rst,sysml-json --test sysml_json_engine -- --ignored --test-threads=1` with the prepared `REGEN_ENGINES_DIR`. The test produces each export at run time; no engine payloads ship as fixtures.
- `needs.json` from the builder carries build timestamps: two runs of the Sphinx-Needs engine differ in bytes and agree in records. The Pilot mints element identities per run. The export test follows references within that run; it does not compare minted identities across runs.
- Reuse evidence only while source, executable, dependencies, profile, inputs and relevant environment match. Prior hash shows what changed; it does not make old result current.
- Shared workstation: one admitted validation tree at a time; no overlapping unconstrained builds, browsers, VMs. CI sharding for independent corpus partitions.
- Before publication, review supported scope, all failed observations and deferrals together.
- Artifact verification, release acceptance and human publication authorization are separate records.

## Testing strategy

Order: advertised user path and supported profile ([Supported user paths](#supported-user-paths)); selected observations from [CLI contract](cli.md), [pinned format populations](formats.md), [executable conformance procedures](adapters.md); broader package and platform populations from [Build checks](#build-checks).

- Private helper test does not cover argument parsing, feature selection, input custody, report transfer, installation or real browser behavior. Keep consumer checks alongside focused unit and boundary regressions.
- JSON selection: assert exact expected array bytes, including large numeric tokens and false/null values.
- Site: assert readable headings, all routes and local resources. One `index.html` is not a complete site.
- Current-state mutation: assert full expected Head, request identity, unchanged-state expectations on rejection.

Uncertain boundaries, each with positive observation and counterexample:

- Source custody: exact supplied bytes match retained identities. Counter: changed source, symlink, missing resource, replayed digest.
- Parser/profile: independent expected typed value and original spans. Counter: duplicate keys, malformed Unicode, depth/size limits, unsupported profile.
- DAG/sinks: complete declared inventory and exact EOF. Counter: undeclared/duplicate outputs, poisoned stream, missing terminal.
- Installation: accepted bytes independently read back. Counter: pre-install rejection preserves old output; interrupted install stays explicit.
- Models/stores: native/WASM output parity and exact expected-head transition. Counter: stale/forked Head, wrong request, duplicate/uncertain receipt.
- Browser/view: actual no-JS links, keyboard, narrow and print reading. Counter: missing resource, stale generation, no-action refusal.
- Executable adapter: actual selected worker and frozen runtime closure. Counter: changed runtime member, timeout, extra stdout, bad framing, inherited authority.

Rules:

- Keep failures, parser/oracle disagreements, unobserved outcomes and unrun cells visible. Never weaken guard, shrink previously selected population, discard failing case, or replace failing broad sentinel with narrower passing one.
- Rejection can match negative case without making rejected capability supported.
- Exercise minimal, selected and all-feature closures independently, with pinned lockfile.
- Not established (other records: [Evidence and authority](evidence.md)): filesystem safety by browser screenshot; independent selection by shared parser code called twice (one correlated result); that minimal binary excludes SQL, HTTP, Tera or a runtime by all-features success; native observation by foreign-platform source availability.

## Check recipes

### Workspace and package verification

- Workspace build can unify optional features: it does not establish that embedding application is parser-free.
- Run behavioral suite in both development and release profiles, then actual CLI/API and extracted-package scenarios.

```sh
cargo +1.100.0 test --locked --offline --workspace --no-default-features -- --test-threads=1
cargo +1.100.0 test --release --locked --offline --workspace --no-default-features -- --test-threads=1
cargo +1.100.0 test --locked --offline -p regen-formats --no-default-features --features json
cargo +1.100.0 test --locked --offline -p regen-build --no-default-features --features json,serde_json/preserve_order -- --test-threads=1
cargo +1.100.0 check --locked --offline -p regen-core --no-default-features
cargo +1.100.0 check --locked --offline -p regen-build --no-default-features
cargo +1.100.0 test --locked --offline -p regen-build --no-default-features --test compiled -- --test-threads=1
cargo +1.100.0 test --locked --offline -p regen-build --no-default-features --test compiled ordinary_report -- --test-threads=1
cargo +1.100.0 test --locked --offline -p regen-cli --test offline ordinary_data_cannot_bypass_report_schema_or_replace_previous_output -- --exact
cargo +1.100.0 build --locked --offline -p regen-cli --no-default-features --bin regen
cargo +1.100.0 tree --locked --offline -p regen-build --no-default-features
cargo +1.100.0 tree --locked --offline -p regen-cli --no-default-features
cargo +1.100.0 package --locked --offline -p regen-core --allow-dirty --no-verify
```

- Package check: extracted `regen-core` source holds both exact resources `contracts/common.schema.json` and `contracts/profiles.json`. Then build extracted minimal consumer offline with no parent workspace or private paths. `--no-verify` packaging alone is not execution qualification.
- Offline: execute API and CLI examples ([CLI contract](cli.md), [operations](operations.md#commands-and-regression-source)), inventory failure cases and recovery tests ([installation](installation.md#commands)). Keep observed outputs and dispositions separate from acceptance decisions.
- Behavioral regressions cover: exact large decimals and spelling; duplicate/escaped keys; UTF-8/BOM/surrogates and checked bounds; absent/null/falsy distinctions; CRLF/non-BMP coordinates; pure operations and stable ordering; graph/resource cycles/closure; missing/duplicate/wrong-node/wrong-role/changed output declarations; independent resource identity vectors and mutations; poisoned staging; portable collisions; old-output preservation; install interruption/readback/cleanup ambiguity and recovery; real subprocess CLI diagnostics, inventory mutation and offline string extraction.

### Managed documentation editing

Routine path, in order: start native dev session, open its real reading surface, edit original, retain last-good page after broken edit, repair it, refresh attached editor, stop exact process. Generated output outside source; disposable editor/browser profile.

- Focused regressions (CI-run; no full API rebuild per documentation edit): complete inventory admission, private-route refusal, source-root changes, obsolete-input rescheduling, final-capture cancellation, byte-identical repair generations, attachment removal without changing editor authority.
- A local Linux probe exercised the original-source editing loop and desktop and narrow layouts. A browser request and a successful CLI exit did not establish that a desktop URI handler opened the editor. Open the original source in your editor if dispatch fails.

### Native diagrams and static showcases

Qualify generated product, not a hand-built demonstration page.

- Generate the default ReGen examples; compare downloaded bytes with their native bindings.
- Check selected reconstruction relation separately from byte identity. Retain unsupported conversions; invent no target.
- Exercise each advertised diagram family and actual consumer topologies. Keep counterexamples for fan-in clearance, rank-order crossings, nested views and complete populations.
- Native geometry stays inside its declared world; reader fit/zoom inside page's local viewport.
- Real browser: minimap selection, keyboard source/return, scoped history, combined display options, restored artifact filters; narrow, no-script, print and reduced-motion reading. Navigation must not create review declarations or mutate palette exports.
- Studio: reprepare both native and WASM products after source/schema changes; require their exact initial agreement; then exercise reader-camera retention during appearance/palette updates and explicit import/export through assembled workbench.
- Maintained browser entrypoints (real generated pages and models): `crates/regen-render/tests/viewport.browser.mjs`, `crates/regen-render/tests/coverage.browser.mjs`, `crates/regen-render/tests/terms.browser.run.mjs`, `examples/diagram-studio/tests/local-studio.browser.mjs`.
- Term help: `node --test crates/regen-render/tests/terms/component.test.mjs` checks the browser matcher against the vectors the Rust matcher computes (`cargo test -p regen-render --features terms --test terms` refuses stale vectors); `node crates/regen-render/tests/terms.browser.run.mjs STAGE/guide [SCREENSHOTS]` checks the modes on the built glossary example. Both run by hand: [Glossaries and term help](glossary.md#checks).
- Run the Studio browser module by hand against an assembled Studio served on localhost with its matching native/WASM model package. Open the architecture sample for the camera and selection checks.
- Browser selection is explicit; a green Cargo test does not exercise these readers.
  - Embedded viewport: build the page producers with `cargo build --locked -p regen-cli -p regen-render --features regen-cli/graph,regen-cli/reqif,regen-cli/sysml,regen-render/exploration --bin regen --example exploration_consumer --example graph_consumer --example showcase_rows --example coverage_scene`. Set `FIREFOX` with geckodriver on `PATH`, as hosted CI does, or set `PLAYWRIGHT_MODULE` and `CHROMIUM`. Both check whole-command copy, camera controls, case outline addresses and guide bars in columns and full screen. Only Chromium runs the reading-options case: the Firefox transport cannot select a device color scheme or disable page scripts before navigation. Hosted CI does not run that case. From the repository run `pages=$(python3 -B scripts/embedded_pages.py target/debug target/embedded-pages) && REGEN_VIEWPORT_PAGES="$pages" node --test crates/regen-render/tests/embedded.browser.test.mjs` (use a new output directory). The `regen-embedded` step builds native pages and checks the graph script policy independently of the Node tests; the browser cases report a skip without selected runtimes. At 1440 and 390 pixels they check opening type, box stability before enhancement and during interactions, visible controls and detail, navigation and collisions. The phone cases also exercise page scrolling from the drawing.
  - Coverage explorer: `coverage.browser.mjs` exports `coverageExplorer`, `sampledTrace` and `metricsOnly`; its parent `coverage.browser.run.mjs` drives headless Chromium over the DevTools protocol without a dependency. `CHROMIUM` names the browser (default `chromium`); a page that is not given is printed as `not run, no page given`; exit 1 when a check fails.

    ```sh
    node crates/regen-render/tests/coverage.browser.run.mjs TRACED_URL [SAMPLED_URL] [METRICS_ONLY_URL]
    ```

    `TRACED_URL` is a generated page whose showcase names an element trace, such as the guide landing page. The other pages come from a sampled trace and from metrics alone (`regen measure --trace --max-elements N --explore` and `regen measure --explore`). The checks exercise keyboard paths, toggles, filters, group expansion, focus return, labels for sampled traces and the reduced controls for metrics-only scenes. Earlier observation with Node 22 on a live landing page and two `regen measure` pages: `coverageExplorer: ok`, `sampledTrace: ok`, `metricsOnly: ok`, exit 0.
  - Viewport, diagrams and showcase: the embedded guard runs `openingViewReadable`, `inspectorFloats`, `bookLayersInPlace`, `showcaseBandAndRows` and `showcaseLevelsInPlace` from `viewport.browser.mjs`, and checks that a text-only exploration in a closed host measures its pane when revealed. Its other cases (`retainedFocusCamera`, `relationshipKeyboardReturn`, `showcaseSelectionReload` and others) are available for a parent that supplies the required generated books, scene or page handle and records what ran.

### Documentation producer

Routine documentation qualification generates the **actual native guide**, not a wording fixture or source-string echo. The command renders every source-selected page through the existing native site adapter, retains and reconciles exact source downloads/archive, and checks complete local HTML/SVG/CSS links, fragments and resource boundaries before exposing fresh output. Inventories, prerequisites, ceilings: [Documentation producer](documentation.md).

```sh
python3 scripts/documentation.py --profile guide --output /tmp/regen-guide
```

To include the API reference, build the full profile on a case-sensitive filesystem:

```sh
python3 scripts/documentation.py --profile full --case-sensitive-output \
  --output /tmp/regen-full-documentation
```

The full profile includes private items and dependency APIs by default. Select `--api-scope public` for public library items without dependencies or source pages. See [Documentation producer](documentation.md) for the build inputs and output inventory.

Required pages and agent entry points of a built guide, and the agent index against the tree:

```sh
python3 scripts/check_guide_pages.py /tmp/regen-guide
python3 scripts/agent_index.py check --regen "$PWD/target/release/regen"
```

`check_guide_pages.py` checks navigation and worked examples on the pages its `HUMAN_PAGES` list names. It also checks the agent entry, its MCP, skill and index links, and the pages named in both index files. After any change to a selected page, a skill, a schema or an MCP input schema, rewrite the index with `python3 scripts/agent_index.py write --regen "$PWD/target/release/regen"`; `check` without `--regen` compares everything but the operations.

Source-owned regressions (Markdown tables/fences/heading IDs/relative links, attachment path escape, duplicate headings, output refusal, local fragment failure, unchanged prior output, figures against their source records, feature badges against commands, and refusal of missing or changed case citations):

```sh
cargo +1.100.0 test --locked --offline -p regen-cli --no-default-features \
  --features documentation --bin regen documentation::tests
python3 -m unittest discover -s scripts -p test_documentation.py
```

`regen-python` runs `test_check_guide_pages`, `test_documentation_cache`, `test_release`, `test_release_workflow`, `test_documentation`, `test_asset_sources` and two workflow-selection tests in `test_native_ci`; Windows omits the cache and asset-source modules. The other Python modules and `examples/transformations/run.py` run by hand, not in hosted CI. The local hook installed by `python3 scripts/pre_commit.py --install` checks formatting, lint sites on Linux x86_64, Python, workspace and doc tests, and the default CLI smoke test.

Browser inspection after guide generation, on root landing, starter workflow, reconstruction workflow, source-path explorer and dense reference page:

- 320px, 390px and 1440px, and 200% text: commands, source downloads and local-overflow table reachable without clipped content or horizontal page scroll.
- Keyboard only: skip/contents links, filter missing term, clear with Escape, expand/collapse source stages, reset reading options.
- Reading options: dark by default, light when selected, more spacing, navigation focus. Follow direct fragment; navigate between pages in one tab. Reset restores documented defaults. With storage blocked, controls still affect this page.
- Motion and static baselines: static documentation artwork, explicit animation, reduced-motion priority, forced colors, print, JavaScript-disabled native baseline. Generated site/report products keep their existing animated default.
- Source records: downloaded original equals source bytes; actual heading ranges and native route. Byte and range records, not semantic equivalence or content approval.
- Refusals: existing output is refused; missing source, resource or fragment fails; guide population is never silently weakened.
- Full profile only: actual rustdoc item/source links and bundled search; ordinary item links work without scripts.
- Browser observations belong to checking owner.

### Reusable diagram components

Qualify reader's path, not an exhaustive population of all possible graphs.

```sh
python3 scripts/diagram_smoke.py --binary /absolute/path/to/regen
```

1. Build actual diagram-enabled CLI and run smoke above (bounded to 150 seconds): sixteen authored examples in fifteen layouts, shared-child navigation, exact-source retention, installed receipt/payload identities, computed snapshot changes, refusal without partial products.
2. Run focused `regen-render` diagram and CLI/documentation adapter regressions: malformed/unknown data, missing or cyclic child views, limits, cancellation, unsafe supplied text, wrong native profiles.
3. Inspect native output in browser: keyboard selection and child links, the layer name's path and index, Up and browser Back, focus/reset, light/dark appearance, reduced motion, narrow local scroller, complete no-script/print output. Wide canvases at full width and at phone width: viewport screenshot cannot show content beyond local scrollbar. Fit and arrangements: [Diagram contract](diagrams.md).
4. Generate owning product manuals; check actual routes, exact source downloads and single shared CSS/controller capture. Hosted mounts stay at their declared origin routes; different local mount uses explicit offline producer, never rewritten generated HTML.

- `regen-default` checks the sixteen diagram examples inline, shared-child navigation and eight refusals. `regen-minimal` checks the YAML refusal instead.
- Generated HTML is qualification output, not a source or release-bundle member.
- Native consumer admits only exact product-owned exploration controller and approved local font masters; rejects unbound active containers/event attributes and external resource URLs; checks complete DOM/fragment geometry. Browser qualification separately covers actual interactions, local fonts and network-free reading.
- Result: intended-use qualification of reader's path; not universal accessibility, clinical usability, deployed-system correctness or independent evidence acceptance.

## Use-case checklist

1. Before running, name actor, actual input, explicit profile, useful output and intended output relation.
2. Select smallest supported feature closure and concrete platform.
3. Run five [checks](#checks-on-every-selected-path). Pair successful path with one consequential rejection and last-good-output observation; keep uncertainty and recovery visible.
4. Sites and reports: real local links, resource custody, narrow, keyboard, print and no-JavaScript reading.
5. Transformations: exact values, occurrence order, declared exclusions, selected reconstruction relation.
6. Report `pass`, `fail`, `unknown`, `unsupported`, `not_run` and justified `not_applicable` as they are, per dimension.
7. Put additional grammar populations, broad fault matrices and extra platforms in the stated qualification scope of the release.

## Release checks

| Activity | Runs in | Scope and command |
| --- | --- | --- |
| Requirement trace | Not applicable | ReGen reads and traces supplied requirements. It ships no requirement set of its own to check. |
| Documentation | Native suite checks: Build and check the guide | `python scripts/documentation.py --profile guide --output NEW_DIR` builds the guide, including glossary and local links. `python scripts/check_guide_pages.py NEW_DIR` checks the required pages and index. |
| Miri | By hand before a release; no workflow runs it. | Append the selector for the host to `cargo +nightly-2026-11-15 miri test --locked --offline`: Linux: `-p regen-allocation-tests --test html_admission object_budget_covers_measured_tree_allocations`; Linux x86_64 and macOS arm64: `-p regen-build --features executable --lib an_empty_worker_pipe_is_nonblocking`; Windows x64: `-p regen-build --features executable --lib system_nonce_is_a_hex_digest`. A run reporting zero passed tests is not a Miri pass. Miri cannot execute `host_fs` directory sync or `CreateDirectoryW`, CPU accounting via `getrusage`, or the WebAssembly linear-memory intrinsic. These tests do not exercise native sandbox setup or child startup; use native tests for those paths. |
| Dependencies | Native suite checks: Audit locked dependencies | `cargo deny --locked check bans licenses sources` checks the locked all-feature graph against `deny.toml`. The advisories command runs cargo-audit against the pinned RustSec database and records the lock digest and database revision in `CHECKS.json`. |
| Rust formatting | Native suite checks: Formatting and recorded lint sites | `cargo fmt --all -- --check` on the toolchain in `rust-toolchain.toml`. |
| Rust lints | Native suite checks: Formatting and recorded lint sites | For a package exception, put the changed setting in that package's complete `[lints.rust]`, `[lints.clippy]` and `[lints.cargo]` tables. Record its `value` and `reason` under `[package.metadata.critx-guidelines.deviations.<group>.<lint>]` in the same `Cargo.toml`. Start the reason with a justification class such as `J-PLATFORM:`. `python ci/lint-sites.py --base REV` compares Linux x86_64 Clippy sites for default, minimal, requirements and all-features builds. CI uses the branch point with the default branch as `REV`. `--write` regenerates `ci/lint-sites.tsv`; no lint total in any crate may exceed its total at `REV`. A total that holds does not clear a re-record: review every row it adds, because fixing one site does not pay for a new one. Without a base record covering the same profiles, the check still compares current sites with the checked-in record; an unavailable revision is an error. The first line names the profiles; subsequent columns are lint, package, file, enclosing item, source fingerprint and number of sites. Line movement alone is not a new site. Code compiled only for Windows, macOS or WebAssembly is outside this record. |
| Native suite | Native suite checks on each hosted system; library-msrv on Linux | Every hosted system runs `regen-default`, `regen-minimal`, `regen-optional-formats` and `regen-full`. An empty nextest selection fails. Default and minimal also run doc tests, build a release CLI and exercise it inline. On Linux, `library-msrv` builds eight libraries and the nine forks as roots with Rust 1.98.1, and the CLI and regen-assets with 1.100.0. |
| Native portable | By hand before a release; no workflow runs it. | Run the shipped configurations on Linux x86_64, Windows 11 x64 and macOS on Apple silicon. For release, rerun on the exact release commit. Hosted images do not replace the tested systems. |
| Native extended | Native suite checks: First-use examples, regen-node, regen-python; regen-embedded on Linux | The Node, Python, embedded-browser and first-use suites exercise the installed and rendered products. A skipped browser test does not count. For release use results from the exact release commit. |
| Kani | Not applicable | No Kani harness ships in this workspace. No bounded-proof result is claimed. |
| Lean build and Lean–Rust agreement | Not applicable | No Lean model or corresponding model-to-Rust agreement set ships in ReGen. |
| Fuzzing | By hand before a release; no workflow runs it. | On Linux x86_64, use nightly-2026-11-15 and Clang 23 with its libFuzzer runtime. Run `python fuzz/run.py json --output NEW_DIR` for one parser. For all parsers, `python fuzz/run.py all --jobs 4 --output NEW_DIR` runs the same campaign four targets at a time; the default is one target at a time. Append `--runner PREFIX [OPTIONS]` to wrap the build and each batch session separately. Default: 3,600 seconds per target; `--seconds 60` exercises changed targets. Allow 8 GiB to build and 1,536 MiB RSS per simultaneous fuzzer plus a margin for the batch (8 GiB for four). Each target directory holds `result.json` (initial/final corpus digests, job count, budget and completion), `libfuzzer-N.log`, the evolved corpus and `artifacts/`. Keep any crashing input with its regression test. An interrupted or short run does not meet the default budget. |
| GSN completeness | Native suite checks: Build and check the guide | The guide build checks the structure of [ReGen’s own case](../assurance-case.md) and compares each solution’s citation with the SHA-256 of the file at that path in the source archive. A missing file or a different digest stops the build. A match does not establish the claim. See [the scope of the assurance case](assurance.md#scope-of-the-assurance-case). |
| Upstream suites | By hand before a release; no workflow runs it. | `python3 scripts/native_ci.py conformance --target TARGET --output NEW_DIR` |
| Reference engines | By hand before a release; no workflow runs it. | `python3 scripts/native_ci.py engines --target TARGET --output NEW_DIR` |
| Process fixtures | By hand before a release; no workflow runs it. | `python3 scripts/native_ci.py process --target TARGET --output NEW_DIR` |
| Release archives, image and crates | Release ReGen: archives, rehearse, image | Build and install each archive, build the packaged crates and check the image before publication. |

## Build checks

Each archive is built, unpacked, checked and installed by the release workflow. The Linux archive check allows only `libc.so.6`, `libm.so.6` and `libgcc_s.so.1` as shared library dependencies and refuses any glibc symbol newer than `GLIBC_2.41`. This does not qualify older systems.

1. Build the CLI with `cargo build --release --locked --offline -p regen-cli`. The executable is `target/release/regen` (on Windows, `regen.exe`). For an offline build, run `cargo fetch --locked` once while online.
2. Run `python3 scripts/native_ci.py smoke --profile default --binary target/release/regen`. The result names the version, exact input identity and observed workflows. A nonzero exit identifies the failed check.
3. Run `python3 scripts/diagram_smoke.py --binary target/release/regen` for a diagram-enabled build. The script reads the teaching examples and checks the generated products without starting a browser.

These checks exercise a local executable. Packaging, signing and publication are separate from ReGen.
