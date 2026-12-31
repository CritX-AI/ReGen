<!-- SPDX-License-Identifier: Apache-2.0 -->
# Qualification and testing

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Getting started: installing ReGen](../start.md).

Choose checks by the behavior that changed. For a local fix, pair a successful consumer task with a consequential refusal. For a release, match the observations to the shipped configurations and the claims in [ReGen’s assurance case](../qualification.md#read-the-assurance-case). The case binds each 2.2 claim to fixtures and test sources by digest. See [Building assurance cases](../assurance-cases.md) for notation and cross-case links.

## Select the smallest useful check

For a parser change, check the last admitted value, the first refusal and a late error after valid records. Compare the installed bytes with an independently written expectation. For a renderer, open the delivered page, exercise links and keyboard controls and compare the last good output after a failed rebuild.

Use `cargo nextest run` with the affected packages and test targets for local Rust checks. For a workspace branch measurement, select `cargo llvm-cov nextest --branch --workspace --all-features` on a compatible nightly with LLVM tools. Record the toolchain, selected features, tested platform, covered and total branches and skipped cases. Investigate missed decisions that can change a result or refusal. Keep native browser and operating-system checks separate from Rust coverage.

## Current status

ReGen 2.2 pins Rust 1.100.1 for source builds. The [hosted workflow](../../.github/workflows/ci.yml) selects the following systems. Record hosted and native results at the release commit for each shipped feature selection, including skipped tests and their reasons.

| Target | Hosted configuration | Native release check |
| --- | --- | --- |
| `x86_64-unknown-linux-gnu` | Linux x86_64 container with glibc 2.44 | Linux x86_64 with glibc 2.44 |
| `x86_64-pc-windows-msvc` | Windows Server 2025 x64 build 26100 | Windows 11 x64 build 26200 or later, outside the hosted workflow |
| `aarch64-apple-darwin` | macOS 27 on Apple silicon | macOS 27 on Apple silicon |

Linux CI runs [measurement verification](../../examples/transformations/README.md#measurement-verification) in scratch. To repeat it, run `python3 -B examples/transformations/measurements.py --binary "$REGEN"`. The check matches each of the 22 complete records to its metrics and to the version and executable SHA-256 in `regen capabilities`. It also compares the 11 figure downloads byte for byte.

Use the [CI results](https://github.com/CritX-AI/ReGen/actions/workflows/ci.yml) for the commit you are testing. See [supported paths](../qualification.md#supported-user-paths) and [qualification limits](../qualification.md#scope-and-assumptions) for the current scope.

### Supported user paths

- **Sites and reports.** Create a site or report with `regen init`, edit its content and shared template, build it with `regen run` and open it with `regen preview`. Check the routes and local links. A missing include or malformed edit must leave the last good generation in place. Restart the preview if you change its frozen launch manifest.
- **JSON to TOML and back.** Run `regen roundtrip` on the JSON, then compare the TOML with an independently written expectation, including the large integer. Check the way back against the selected relation (JSON values or exact bytes). The two comparisons answer different questions: an incorrect mapping can still be reversible.

Exercise both paths with the CLI built from the pinned sources on a clean machine. Follow the examples in [reading order](../../README.md#read-the-guide-in-order) and consult [Build checks](#build-checks) for the scope of the smoke test.

### Scope of a check

Select the platform, features and consumer path. Exercise the CLI or embedding API, the installed contents, the rendered guide and known regressions for that path. For downstream integration, run the consumer against its pinned ReGen revision.

State what the caller supplies: a controlled host, source and destination trees, the toolchain and any explicitly registered native workers. A test over supplied bytes cannot establish the behavior of an authenticated service, state change or native runtime it never exercised.

## Routine checks and release checks

Pushes and pull requests to `main` select all three hosted systems. On `ci/<targets>/<name>` branches or by manual dispatch, select `linux`, `windows`, `macos` or `all`. A hosted run covers its selected suite and image. Test an extracted installation separately. Stage records distinguish `skipped`, `failed` and successful outcomes.

For a change confined to release prose or CI scheduling, render affected manuals and exercise the changed scheduling or consumer path. Keep earlier evidence with its original source scope. You need not rebuild unchanged API documentation or replay the full native and browser campaign. A runtime, dependency, packaging or trust-boundary change makes its relevant checks mandatory again.

### What a release check establishes

The release workflow checks the full CLI from each platform archive, the Linux image and installation from the packaged crates. A rehearsal tests the build and installation paths. It does not publish an artifact. To check a download, compare its SHA-256 with the entry for that filename in the release’s `SHA256SUMS`, then run `regen --version` from the extracted archive.

## Checks on every selected path

1. Compare realistic input and output from the installed CLI or public embedding API against an independently authored expectation. Include the workflow's awkward cases: large integers, Unicode, false/null, nested links and a deliberately lossy transformation.
2. Check that malformed or missing input, resource or size refusals and failed replacement preserve the last good output. For an uncertain installation, follow [Installation states](installation.md#installation-states).
3. Exercise source and destination confinement, changed digests, duplicate members, undeclared resources and escaping. Check that public packets exclude credentials, private source paths and runtime state.
4. Inspect the selected package, lockfile, feature closure and notices. Run the documented command from the delivered artifact. Missing prerequisites need actionable diagnostics. No advertised command may be a stub.
5. Open the rendered pages and exercise local navigation, keyboard controls and a narrow viewport. Record source, binary, toolchain, features, profile, platform, input, configuration and output bindings with the native result.

A demonstrated integrity, authorization, recovery or incorrect-output defect on an advertised path blocks release of that revision. Address it before lint or formatting debt. For safety or security claims, the owner also supplies the hazard or threat model and acceptance relation. A release confers no certification, establishes no whole-domain result and cannot make a correlated oracle independent.

## Lean agreement

Use the pinned `leanprover/lean4:v4.33.0` toolchain with `lake`, `lean` and `leanchecker` available. From the repository root:

```sh
cargo build --locked --offline --release -p regen-cli
LEAN_NUM_THREADS=1 python3 -B proofs/lean/check.py --regen target/release/regen
```

The command uses one Lean worker to limit peak memory during kernel replay. It checks the full module list.

The 45 assessment modules in `proofs/lean/assessment` retain the bytes supplied in CritX Assessment NJ-26-06 (December 23, 2026), under Apache-2.0. Their manifest is `assessment.sha256`. The original standalone suite inventory digest is `e618fcf1b7d323d7e4217b844d55bb240fdbf818d605dd8f4430536cc644f090`. Historical examples include observations of incorrect results in 2.1.1. They are not results for this build.

`Release22.lean` joins the two canonical document comparisons to the source expression and threshold, proves uniqueness of the forward bytes and separates directed projection from stack eligibility. The launch theorem covers a typed model. Its Quadlet text result requires the framing predicate. The stack argument derives mandatory obligations from present features, independent of the requested subset. The model never authorizes an operational deployment.

The table model reads back canonical TSV and CSV and proves that distinct admitted tables have distinct TSV encodings. It requires a header with 1 to 4,096 distinct names and the same width on every row. Each cell contains 1 to 1,048,576 printable ASCII bytes, excluding commas and double quotes. The writer terminates every row with LF. Quoted cells and Unicode lie outside this theorem.

`Observe.lean` emits predictions before the driver starts the CLI. The driver checks the source inventory, rebuilds and replays the modules, checks the new theorems for extra axioms and compares the executable’s outputs with the predictions.

- For each of 778 exact integral results, render JSON operands and literals. Compare all six decisions at the result and each adjacent representable integer. Lean also predicts 215 refusals for overflow and zero divisors. Fractional division lies outside the integer model. The driver separately checks a fraction that would round to an integer, a nonfinite product, grouped negation, absolute value and divisibility.
- For 48 ordered documents, compare the TOML, compact JSON and recovered TOML bytes. Lean emits the compact bytes from tokens without parsing the numbers a second time. The driver pairs one rendered threshold and its six decisions with two valid converted documents. Lean’s `thresholdPage` and the executable outputs agree only for the document whose threshold matches the displayed value.
- For 48 TSV inputs, compare the emitted CSV and recovered TSV on 12 accepted tables. For the other inputs, check the diagnostic and confirm that installation never starts. The panel includes 12 cases each for empty names, duplicate names and inconsistent widths.
- For one public workload, compare all six directed launch products and receipts, then alter each product and require a blocked result. In a separate stack, request only the image. Both routes must still report the eight demands that Lean derives from the inventory. Neither may offer a candidate.
- For the [startup plan](../orchestration.md), compare the proposed waves and obligations with `Rollout.propose` and check seven observation bags against `Rollout.review`. Both orders of the two positive rows must pass. Omissions, duplication, a stale generation, a shifted boundary and negative observations must fail.

These finite checks depend on the driver, toolchains and supplied executable. They do not prove Rust refinement or platform equivalence.

## Deferred qualification

Keep the original architecture and case inventories as the comparison baseline, including the full denominators, failures and unrun cells. Deferral changes scheduling and advertised scope. It never turns `not_run` into `pass` or removes a failed row from an existing report.

A feature may ship without full qualification. Check [the limits of qualification](../qualification.md#scope-and-assumptions) and the [Changelog](../../CHANGELOG.md) for subsequent changes. If a supported user path starts to require the feature, run its positive, refusal and recovery cases.

The table describes gaps in the available evidence, not approved exceptions. For example, a link check on the guide alone does not cover the full API assembly.

| Deferred population | Reason | Residual risk | Reopen when |
| --- | --- | --- | --- |
| All grammar constructs and operation/profile combinations | The named profiles exercise pinned cases and boundary regressions. | An untested construct can convert incorrectly. | A profile adds a construct; add its pinned cases and run the corresponding corpus slice. |
| Other native targets and feature combinations | Native checks cover the supported matrix, not every Cargo selection. | An untested combination can build or behave differently. | A native runner is enrolled for a new target or a new feature profile is offered. Cross-compilation alone does not count. |
| Browser, device and screenshot combinations | Reader checks select desktop and narrow layouts, keyboard use and resource closure. | Layout or navigation may fail in an untested browser. | A browser is advertised, an interaction changes, or a compatibility defect is reported. |
| Authenticated services, external engines and database integrations | Local checks exercise individual components, not each deployed combination. | A runtime join may mishandle access, mutate state incorrectly or misread data. | A supported workflow first calls that runtime, or its service, engine or database version changes. |
| Pure browser models and resource packs | Native and WebAssembly checks exercise selected models and resources. | The two runtimes can disagree on a different pack. | A representative pack becomes available or a consumer selects a new model or pack. |
| Longer fuzz, load and fault campaigns | Routine checks cover finite size, depth, time and interruption cases. | A larger or longer run may crash or exhaust resources. | A size or depth limit changes, or a user reports a fault the finite checks missed. |
| Broader proofs and preservation relations | The reconstruction check compares only the declared relation. | A reversible conversion can still map a value incorrectly. | A release claims a preservation property beyond the declared reconstruction relation. |
| Full API assembly and native rebuilds on each prose edit | A guide render and link check exercise edited pages directly. | The API reference or package contents can go stale between releases. | Before each release, or when a public API or package changes. |
| Editor dispatch, concurrent large edits and assistive technology | These need the actual editor, transport and devices. | Dispatch may fail, concurrent edits may saturate the transport, or a reader may be unable to edit. | A platform, capacity or accessibility claim is made, or a defect is reported. |
| Diagram and showcase input and device combinations | Native regressions and browser checks use selected graphs and gestures. | Other graphs may overlap or touch navigation may fail. | A new layout, input boundary, device claim or reported defect requires its own case. |
| Documentation producer: upstream APIs and reader populations | Local checks cover generated pages, not upstream API correctness or long-term usability. | A linked API or an untested reading task may fail. | The guide claims support for that API or reader population, or a reader reports a defect. |
| Diagram components: arbitrary layouts, scripts and assistive technology | The examples use named layouts, fonts and browser tasks. | Glyphs, navigation or legibility may fail for other readers. | A new script, device or usability claim is selected; test the same diagram with that population. |

## Reusable qualification work

Fix the release's use cases, profiles and required observations before running checks. Pair a real end-to-end consumer with focused boundary regressions. Reuse upstream fixtures, pinned independent expectations and immutable oracle bytes rather than building a second corpus.

Reuse evidence only while source, executable, dependencies, profile, inputs and relevant environment match. A previous digest helps identify changes; it cannot make an earlier result current. On a shared workstation, admit one validation tree at a time. Avoid overlapping unconstrained builds, browsers and VMs. In CI, partition independent parts of the corpus across jobs.

Give each omitted population a deferral row with the reason, residual risk and reopening trigger. Name the owner in each row or once above the table. Before publication, review supported scope, failures and deferrals together. Record artifact verification, release acceptance and human publication authorization separately.

### Materialize the upstream suites

The repository pins upstream suites without shipping them. `python3 scripts/materialize_upstream.py` reproduces them from the pins and refuses any difference. Run the materialized suites with `python3 scripts/native_ci.py conformance --target TARGET --output NEW_DIR`. Ordinary `cargo test` ignores these tests. Count an ignored suite as not run. See [Materialization](formats.md#materialization).

The requirements formats have [separate pins](../../crates/regen-formats/tests/upstream-requirements/sources.json) in `crates/regen-formats/tests/upstream-requirements/sources.json`. Download and verify them with `python3 scripts/materialize_upstream.py --suite reqif --suite reqif-tools --suite sphinx-needs --suite docutils --suite sysml --suite sysml-api`. Use `--list` to print the pins and `--offline` to verify them again without the network. The `docutils` pin names a release archive by digest on `files.pythonhosted.org` rather than a commit.

`upstream_requirements_pins` always runs. The targets `upstream_reqif`, `upstream_reqif_tools`, `upstream_rst` and `upstream_sysml` remain ignored until materialization. Two pins under review have separate targets: `reqif-tools` (tool exports of unestablished provenance) and `sysml` (EPL-2.0). To drop either, remove its pin, directory and target together. See [requirements evidence](formats.md#requirements-evidence) for observations.

### Prepare reference engines

[`crates/regen-formats/tests/engines/engines.json`](../../crates/regen-formats/tests/engines/engines.json) records each wheel, schema file and archive with URL, size, SHA-256 and stated license. The host supplies `xmllint` (libxml2) and a Java 21 runtime. The wheel pins cover CPython 3.13 and 3.14 on Linux x86_64.

`python3 scripts/reference_engines.py prepare` builds one environment per engine under the git-ignored `.regen-engines/`. It installs the pinned wheels in a virtual environment (`pip install --no-index --no-deps --require-hashes`), places the ReqIF schemas behind a local XML catalog and extracts the selected members of the Pilot Implementation's archive. It installs no host tools and changes neither system nor user Python. `prepare --offline` verifies the environments again without the network; `list` prints each pin.

Run `python3 scripts/reference_engines.py run ENGINE INPUT --result FILE [--needs-config TOML] [--show NAME]` to produce the reference artifact. Its companion `FILE.engine.json` records the engine, version, origin and digests of input, resources and output. Pass the artifact and origin to `regen measure --reference FILE --reference-origin 'engine:NAME VERSION'`.

### Interpret engine agreement

Separate independent observations from work the engine shares with ReGen. The record keeps `independence: not_stated` unless the caller states it.

| Reference origin | Independent observation | Limit |
| --- | --- | --- |
| `engine:docutils 0.23` | Block and directive boundaries, section structure | Docutils does not know the need directive. |
| `engine:sphinx-needs 9.2.0` | Need detection, identifiers, types, titles, option values and links | The comparison passes `content` through ReGen's RST reader. |
| `engine:reqif 0.1.0` | Parser and object model | ReGen supplies the [view mapping](../../crates/regen-formats/tests/engines/reqif_view.py) in `tests/engines/reqif_view.py`, which shares its interpretation. |
| `engine:xmllint-reqif 20110401` | Another parser and the normative schema | `xmllint` does not check the view. |
| `engine:sysml-v2-pilot 2026-09.1` | Parsing, validation, name resolution with model libraries and [element exports](formats.md#sysml-v2-element-arrays) for listed textual fixtures | The Pilot Implementation assigns fresh element identities on each run. |

Agreement tests remain ignored until the engines are ready. `tests/engines.rs` runs one example per engine. `rst_engines`, `sysml_engine`, `sysml_json_engine` and `requirements_engines` use the [same harness](../../crates/regen-formats/tests/common/engine.rs).

- To verify the environments offline and run `engines` and all agreement targets, run `python3 scripts/native_ci.py engines --target x86_64-unknown-linux-gnu --output NEW_DIRECTORY` by hand. A missing environment fails the check.
- For element exports only, set the prepared `REGEN_ENGINES_DIR` and run `cargo test --locked --offline -p regen-formats --features reqif,rst,sysml-json --test sysml_json_engine -- --ignored --test-threads=1`. The test produces each export at runtime and follows references within that run. It does not compare newly assigned identities across runs. No engine payloads ship as fixtures.

Compare Sphinx-Needs records separately from their bytes. The builder writes timestamps into `needs.json`, so two runs can agree on the records while producing different bytes.

## Testing strategy

Start with the [supported user path](#supported-user-paths) and profile. Select observations from the [CLI contract](cli.md), [pinned format populations](formats.md) and [executable conformance procedures](adapters.md). Extend to the relevant packages and platforms in [Build checks](#build-checks).

Keep consumer checks alongside unit and boundary regressions. A private helper test misses argument parsing, feature selection, input custody, report transfer, installation and real browser behavior. For JSON selection, compare the exact expected array bytes, including large numeric tokens and false/null values. For a site, inspect readable headings, all routes and local resources. For a current-state mutation, check the full expected Head, request identity and unchanged state on rejection.

### Pair observations with counterexamples

| Boundary | Positive observation | Counterexample |
| --- | --- | --- |
| Source custody | Supplied bytes match retained identities | Changed source, symlink, missing resource or replayed digest |
| Parser and profile | Independently expected typed value and original spans | Duplicate keys, malformed Unicode, depth or size limits, unsupported profile |
| DAG and sinks | Complete declared inventory and exact EOF | Undeclared or duplicate outputs, poisoned stream, missing terminal |
| Installation | Independent readback of accepted bytes | Pre-install rejection preserves old output; an interrupted install stays explicit |
| Models and stores | Native/WASM output parity and exact expected-head transition | Stale or forked Head, wrong request, duplicate or uncertain receipt |
| Browser and view | Working no-script links, keyboard, narrow and print reading | Missing resource, stale generation, no-action refusal |
| Executable adapter | Selected worker with its frozen runtime closure | Changed runtime member, timeout, extra stdout, bad framing, inherited authority |

Keep failures, parser and oracle disagreements, unobserved outcomes and unrun cells visible. Never weaken the guard, shrink a selected population, discard a failing case or replace a failing broad check with a narrower passing one. An expected rejection can satisfy a negative case without making the rejected capability supported.

Exercise minimal, selected and all-feature builds independently with the pinned lockfile. An all-features result cannot establish that the minimal binary excludes SQL, HTTP, Tera or a runtime. Likewise, a screenshot cannot establish filesystem safety, two calls to the same parser yield correlated results and source availability is no native platform observation. See [Evidence and authority](evidence.md).

## Check recipes

### Workspace and package verification

- Workspace build can unify optional features: it does not establish that embedding application is parser-free.
- Run behavioral suite in both development and release profiles, then actual CLI/API and extracted-package scenarios.

```sh
cargo +1.100.1 test --locked --offline --workspace --no-default-features -- --test-threads=1
cargo +1.100.1 test --release --locked --offline --workspace --no-default-features -- --test-threads=1
cargo +1.100.1 test --locked --offline -p regen-formats --no-default-features --features json
cargo +1.100.1 test --locked --offline -p regen-build --no-default-features --features json,serde_json/preserve_order -- --test-threads=1
cargo +1.100.1 check --locked --offline -p regen-core --no-default-features
cargo +1.100.1 check --locked --offline -p regen-build --no-default-features
cargo +1.100.1 test --locked --offline -p regen-build --no-default-features --test compiled -- --test-threads=1
cargo +1.100.1 test --locked --offline -p regen-build --no-default-features --test compiled ordinary_report -- --test-threads=1
cargo +1.100.1 test --locked --offline -p regen-cli --test offline ordinary_data_cannot_bypass_report_schema_or_replace_previous_output -- --exact
cargo +1.100.1 build --locked --offline -p regen-cli --no-default-features --bin regen
cargo +1.100.1 tree --locked --offline -p regen-build --no-default-features
cargo +1.100.1 tree --locked --offline -p regen-cli --no-default-features
cargo +1.100.1 package --locked --offline -p regen-core --allow-dirty --no-verify
```

- Package check: extracted `regen-core` source holds both exact resources `contracts/common.schema.json` and `contracts/profiles.json`. Then build extracted minimal consumer offline with no parent workspace or private paths. `--no-verify` packaging alone is not execution qualification.
- Offline: execute API and CLI examples ([CLI contract](cli.md), [operations](operations.md#commands-and-regression-source)), inventory failure cases and recovery tests ([installation](installation.md#commands)). Keep observed outputs and dispositions separate from acceptance decisions.
- Behavioral regressions cover: exact large decimals and spelling; duplicate/escaped keys; UTF-8/BOM/surrogates and checked bounds; absent/null/falsy distinctions; CRLF/non-BMP coordinates; pure operations and stable ordering; graph/resource cycles/closure; missing/duplicate/wrong-node/wrong-role/changed output declarations; independent resource identity vectors and mutations; poisoned staging; portable collisions; old-output preservation; install interruption/readback/cleanup ambiguity and recovery; real subprocess CLI diagnostics, inventory mutation and offline string extraction.

### Managed documentation editing

Follow [Edit from the browser](../edit-from-browser.md) with disposable browser and desktop profiles. Check content and template selection against saved originals. After a static rebuild, replace the catalog at the same path and select from the rebuilt page with the original pairing. The editor must refuse a catalog that redirects an existing source ID to another file. For a live guide, introduce a broken edit, check that the last good page remains, repair the edit and select from the current frame. Verify that private catalogs and reports cannot be fetched from the preview. Unlink, detach and stop the service.

- Focused regressions (CI-run; no full API rebuild per documentation edit): complete inventory admission, private-route refusal, source-root changes, obsolete-input rescheduling, final-capture cancellation, byte-identical repair generations, attachment removal without changing editor authority.
- A historical Linux probe exercised editing and desktop and narrow layouts. It did not establish desktop URI delivery. The paired inspector uses a loopback listener; verify the opened file and selection in VSCodium itself.

### Native diagrams and static showcases

Use the generated product for these checks. A hand-built demonstration page skips the steps that bind the downloads, assemble the shell and load the native model.

- Generate the default ReGen examples; compare downloaded bytes with their native bindings.
- Check selected reconstruction relation separately from byte identity. Retain unsupported conversions; invent no target.
- Exercise each advertised diagram family and actual consumer topologies. Keep counterexamples for fan-in clearance, rank-order crossings, nested views and complete populations.
- Native geometry stays inside its declared world; reader fit/zoom inside page's local viewport.
- Real browser: minimap selection, keyboard source/return, scoped history, combined display options, restored artifact filters; narrow, no-script, print and reduced-motion reading. Navigation must not create review declarations or mutate palette exports.
- Maintained browser entrypoints (real generated pages and models): `crates/regen-render/tests/viewport.browser.mjs`, `crates/regen-render/tests/coverage.browser.mjs`, `crates/regen-render/tests/terms.browser.run.mjs`.
- Term help: `node --test crates/regen-render/tests/terms/component.test.mjs` checks the browser matcher against the vectors the Rust matcher computes (`cargo test -p regen-render --features terms --test terms` refuses stale vectors); `node crates/regen-render/tests/terms.browser.run.mjs STAGE/guide [SCREENSHOTS]` checks the modes on the built glossary example. Both run by hand: [Glossaries and term help](glossary.md#checks).

### Embedded viewport in Firefox and Chromium

Select browser runtimes explicitly. A passing Cargo test does not exercise these readers. CI requires the native test pages to build. `regen-embedded` reports browser failures, skips, timeouts and missing engines as warnings in the job summary. They do not block release. Local browser tests still exit unsuccessfully on failure. Without selected runtimes, the browser cases report a skip.

1. Build the page producers with `cargo build --locked -p regen-cli -p regen-render --features regen-cli/graph,regen-cli/reqif,regen-cli/sysml,regen-render/exploration --bin regen --example exploration_consumer --example graph_consumer --example showcase_rows --example coverage_scene`.
2. Set `FIREFOX` with geckodriver on `PATH`, or set `PLAYWRIGHT_MODULE` and `CHROMIUM`. Hosted Linux runs both engines.
3. From the repository, use a new output directory and run `pages=$(python3 -B scripts/embedded_pages.py target/debug target/embedded-pages) && REGEN_VIEWPORT_PAGES="$pages" node --test crates/regen-render/tests/embedded.browser.test.mjs`.

Both engines check whole-command copy, camera controls, case outline addresses, guide bars in columns and full screen, and preview status after a bad edit, repair and restart. Only Chromium runs the reading-options case. The Firefox transport cannot select a device color scheme or disable page scripts before navigation.

At 1440 and 390 pixels the checks cover opening type, box stability before enhancement and during interactions, visible controls and detail, navigation and collisions. The phone cases also exercise page scrolling from the drawing. The reader check samples a flight at its start, midpoint and end, then compares the settled positions with reduced motion. The copy check observes “Copied” and the selection label that returns afterward. The preview check reads the failed attempt from the command and the stale status on the page.

### Diagram frame matrix

The frame checks use the guide's diagrams, architecture and assurance case pages, the embedded diagrams and three standalone examples (one view, one view with a line key, a board). These cover four frame kinds: several views, an assurance case, one view with a Key and one view without.

Hosted CI runs the routine selection in both browsers:

| Check | Routine selection |
| --- | --- |
| Frame audit | Names, icons, the slots each figure's data requires, focus and every announcing action in four width, theme and motion combinations |
| Panel transitions | Every route into each panel by pointer and keyboard, including **Text and settings** and the inspector's digest. The guide's diagrams page and the line-key example cover all four kinds at 1440 and 320 px inline and 1440 px in full screen. |
| Detail and announcements | A real double click and double tap into a detail view; the live region in native and window-filling full screen |
| Inspector | **Close details** beside the longest names at 1440, 390 and 320 px; the drawing beside the dock at its default size and at End; the smallest inspector dock |
| Bar hit areas | Inline: 280, 300, 320, 327, 328, 356, 390, 391, 392 and 880 px. Full screen: 280, 327, 328, 391, 392 and 880 px. |
| Tooltip sample | Per frame kind, the first and last control of each bar, the minimap and **Close details**. Check placement and dismissal by an outside press. |

For the full matrix, set `REGEN_DIAGRAM_MATRIX` to a JSON list of additional pages, for example a gallery of every example diagram and each standalone example. The suite can then take up to two hours. It runs those pages and the routine pages in the other four combinations too. It walks the panels on every frame page and adds 390 px inline and 390 and 320 px in full screen.

The full tooltip sweep hovers every control of every frame kind on the routine pages. The routine audit checks all names but can miss a missing or misplaced tooltip outside its sample. Only the full matrix covers differences confined to the additional combinations or pages.

### Coverage explorer and retained selections

Use generated scenes to distinguish the controls available for a full trace, a sampled trace and metrics alone.

  - Coverage explorer: `coverage.browser.mjs` exports `coverageExplorer`, `sampledTrace` and `metricsOnly`; its parent `coverage.browser.run.mjs` drives headless Chromium over the DevTools protocol without a dependency. `CHROMIUM` names the browser (default `chromium`); a page that is not given is printed as `not run, no page given`; exit 1 when a check fails.

    ```sh
    node crates/regen-render/tests/coverage.browser.run.mjs TRACED_URL [SAMPLED_URL] [METRICS_ONLY_URL]
    ```

    `TRACED_URL` is a generated page whose showcase names an element trace, such as `guide/trace/index.html`. The other pages come from a sampled trace and from metrics alone (`regen measure --trace --max-elements N --explore` and `regen measure --explore`). The checks exercise keyboard paths, toggles, filters, group expansion, focus return, labels for sampled traces and the reduced controls for metrics-only scenes. Earlier observation with Node 22 on a live landing page and two `regen measure` pages: `coverageExplorer: ok`, `sampledTrace: ok`, `metricsOnly: ok`, exit 0.
  - Viewport, diagrams and showcase: the embedded guard runs `openingViewReadable`, `inspectorFloats`, `bookLayersInPlace`, `showcaseBandAndRows` and `showcaseLevelsInPlace` from `viewport.browser.mjs`, and checks that a text-only exploration in a closed host measures its pane when revealed. Its other cases (`retainedFocusCamera`, `relationshipKeyboardReturn`, `showcaseSelectionReload` and others) are available for a parent that supplies the required generated diagrams, scene or page handle and records what ran.

### Documentation producer

Generate the native guide. The adapter renders every selected page, reconciles source downloads and the archive, and checks local HTML, SVG and CSS links, fragments and resource boundaries before exposing the output. See [Documentation producer](documentation.md) for inventories, prerequisites and ceilings.

Before assembling a release guide, build the default CLI, record the eight project figures plus `document-engine` and `deployment-review`, check the committed agent index, and assemble the guide:

```sh
export CARGO_TARGET_DIR="$PWD/target"
cargo build --locked --offline --release -p regen-cli
python3 scripts/record_guide_cases.py --binary "$CARGO_TARGET_DIR/release/regen"
python3 scripts/agent_index.py check --regen "$CARGO_TARGET_DIR/release/regen"
python3 scripts/documentation.py --profile guide --output /tmp/regen-guide
```

To include the API reference, build the full profile on a case-sensitive filesystem:

```sh
python3 scripts/documentation.py --profile full --case-sensitive-output \
  --output /tmp/regen-full-documentation
```

The full profile includes private items and dependency APIs by default. Select `--api-scope public` for public library items without dependencies or source pages. See [Documentation producer](documentation.md) for the build inputs and output inventory.

#### Check the generated pages and index

Check the required pages and agent entry points of the built guide:

```sh
python3 scripts/check_guide_pages.py /tmp/regen-guide
```

`check_guide_pages.py` checks navigation and worked examples on the pages its `HUMAN_PAGES` list names. It resolves internal links and fragments, checks the retained conversion table against the advertised profiles and compares installed agent operations and MCP tools with the selected executable. Use `--regen PATH` or `REGEN_BIN` to select the same binary as the guide build. It also checks the agent entry, its MCP, skill and index links, and the pages named in both index files. After changing a selected page, skill, schema or MCP input schema, run `python3 scripts/agent_index.py write --regen "$CARGO_TARGET_DIR/release/regen"` with the default build before `check`. Without `--regen`, `check` skips the operations.

Source-owned regressions (Markdown tables/fences/heading IDs/relative links, attachment path escape, duplicate headings, output refusal, local fragment failure, unchanged prior output, figures against their source records, feature badges against commands, and refusal of missing or changed case citations):

```sh
cargo +1.100.1 test --locked --offline -p regen-cli --no-default-features \
  --features documentation --bin regen documentation::tests
python3 -m unittest discover -s scripts -p test_documentation.py
```

Before the Rust builds, CI runs `test_run_evidence`, `test_check_guide_pages`, `test_release`, `test_release_workflow` and two workflow-selection tests in `test_native_ci`. After building the default CLI, `regen-python` runs `test_documentation_cache`, `test_documentation`, `test_documentation_notices` and `test_measurement_packet`. Windows omits the cache module. The other Python modules run by hand. The hosted Linux job runs all twelve groups of `examples/transformations/run.py`, then verifies the measurements with the same executable. On Windows and macOS the runner is manual. The local hook installed by `python3 scripts/pre_commit.py --install` checks formatting, lint sites on Linux x86_64, Python, workspace and doc tests, and the default CLI smoke test.

#### Inspect the guide in a browser

Open the root landing page, starter workflow, reconstruction workflow, source-path explorer and a dense reference page. The checking owner records the following observations:

- 320px, 390px and 1440px, and 200% text: commands, source downloads and local-overflow table reachable without clipped content or horizontal page scroll.
- Keyboard only: skip/contents links, filter missing term, clear with Escape, expand/collapse source stages, reset reading options.
- Reading options: dark by default, light when selected, more spacing, navigation focus. Follow direct fragment; navigate between pages in one tab. Reset restores documented defaults. With storage blocked, controls still affect this page.
- Motion and static baselines: static documentation artwork, explicit animation, reduced-motion priority, forced colors, print, JavaScript-disabled native baseline. Check that starter sites and reports use system fonts and text headers and that their step links work without JavaScript.
- Source records: downloaded original equals source bytes; actual heading ranges and native route. Byte and range records, not semantic equivalence or content approval.
- Refusals: existing output is refused; missing source, resource or fragment fails; guide population is never silently weakened.
- Full profile only: actual rustdoc item/source links and bundled search; ordinary item links work without scripts.

### Reusable diagram components

Build a diagram-enabled CLI and exercise it with the maintained examples. This checks how a reader opens and navigates the selected diagrams.

```sh
python3 scripts/diagram_smoke.py --binary /absolute/path/to/regen
```

1. Run the smoke check above (bounded to 150 seconds). It covers the 26 gallery examples across 24 layouts and the palette example. It checks shared child views, exact source retention, installed receipts and payloads, computed snapshot changes and refusal without partial products.
2. Run focused `regen-render` diagram and CLI/documentation adapter regressions: malformed/unknown data, missing or cyclic child views, limits, cancellation, unsafe supplied text, wrong native profiles.
3. Inspect native output in browser: keyboard selection and child links, the title's path and views menu, **Up to** the parent view and browser Back, focus/reset, light/dark appearance, reduced motion, narrow local scroller, complete no-script/print output. Wide canvases at full width and at phone width: viewport screenshot cannot show content beyond local scrollbar. Fit and arrangements: [Diagram contract](diagrams.md).
4. Generate owning product manuals; check actual routes, exact source downloads and single shared CSS/controller capture. Hosted mounts stay at their declared origin routes; different local mount uses explicit offline producer, never rewritten generated HTML.

- The diagram smoke job also checks eight refusals. `regen-minimal` checks the YAML refusal instead.
- Generated HTML is qualification output, not a source or release-bundle member.
- Native consumer admits only exact product-owned exploration controller and approved local font masters; rejects unbound active containers/event attributes and external resource URLs; checks complete DOM/fragment geometry. Browser qualification separately covers actual interactions, local fonts and network-free reading.
- Result: intended-use qualification of reader's path; not universal accessibility, clinical usability, deployed-system correctness or independent evidence acceptance.

## Use-case checklist

1. Name the actor, real input, profile, useful output and intended output relation before running the check.
2. Select the smallest supported feature set and a concrete platform.
3. Run the five [checks](#checks-on-every-selected-path). Pair a successful path with a consequential rejection. Inspect the last good output and record any uncertainty and recovery.
4. For sites and reports, check local links, resource custody and reading with a narrow viewport, keyboard, print and no JavaScript.
5. For transformations, check exact values, occurrence order, declared exclusions and the selected reconstruction relation.
6. Report `pass`, `fail`, `unknown`, `unsupported`, `not_run` and justified `not_applicable` separately for each dimension.
7. State which additional grammar populations, fault matrices and platforms the release covers.

## Release checks

Use this table to identify where a check runs. For a manual activity, retain the result from the release commit separately from hosted results. An entry here specifies work to perform, not a recorded pass.

| Activity | Runs in | Scope and command |
| --- | --- | --- |
| Requirement trace | Not applicable | ReGen reads and traces supplied requirements. It ships no requirement set of its own to check. |
| Documentation | Native suite checks: Build and check the guide | Record all ten showcase cases with the all-features release CLI and check the agent index with the default release CLI. `python scripts/documentation.py --profile guide --output NEW_DIR` builds the guide, including glossary and local links. `python scripts/check_guide_pages.py NEW_DIR` checks the required pages and index. |
| Miri | By hand before a release; no workflow runs it. | Append the selector for the host to `cargo +nightly-2026-11-15 miri test --locked --offline`: Linux: `-p regen-allocation-tests --test html_admission object_budget_covers_measured_tree_allocations`; Linux x86_64 and macOS arm64: `-p regen-build --features executable --lib an_empty_worker_pipe_is_nonblocking`; Windows x64: `-p regen-build --features executable --lib system_nonce_is_a_hex_digest`. A run reporting zero passed tests is not a Miri pass. Miri cannot execute `host_fs` directory sync or `CreateDirectoryW`, CPU accounting via `getrusage`, or the WebAssembly linear-memory intrinsic. These tests do not exercise native sandbox setup or child startup; use native tests for those paths. |
| Dependencies | Native suite checks: Audit locked dependencies | `cargo deny --locked check bans licenses sources` checks the locked all-feature graph against `deny.toml`. The advisories command runs cargo-audit against the pinned RustSec database and records the lock digest and database revision in `CHECKS.json`. |
| Rust formatting | Native suite checks: Formatting and recorded lint sites | `cargo fmt --all -- --check` on the toolchain in `rust-toolchain.toml`. |
| Rust lints | Native suite checks: Formatting and recorded lint sites | `python ci/lint-sites.py --base REV` compares Linux x86_64 Clippy sites across four builds. [Review the added sites](#review-recorded-lint-sites) even when totals hold. |
| Native suite | Native suite checks on each hosted system; `library-msrv` on Linux | Every hosted system runs `regen-default`, `regen-minimal`, `regen-optional-formats` and `regen-full`. An empty nextest selection fails. CERT reconciles each discovery manifest with its own JUnit report and examines the assurance case. CI retains the inputs and examination results for each target. Default and minimal also run doc tests, build a release CLI and exercise it with `scripts/native_ci.py smoke`. The full job tests both `regen-cli` and `regen-formats` with all features. On Linux, `library-msrv` builds eight libraries and the nine forks as roots with Rust 1.98.1, and the CLI with 1.100.0. |
| Native portable | Native archive installation | Build, unpack and install the full CLI at the same commit on Linux x86_64, Windows 11 x64 and macOS on Apple silicon. Hosted Windows Server does not establish a Windows 11 result. |
| Native extended | Native suite checks: First-use examples, `regen-node`, `regen-python`; `regen-embedded` on Linux | Each platform checks guide sources, release contracts and Node components before building the Rust profiles. The Python product tests run after the default CLI build. A separate Linux job checks the guide, extensions and browsers in parallel with the native profiles. Chromium covers native full-screen double clicks and timed double taps. Firefox covers the full-window layer. CI warns about skipped cases and names any missing Chromium-only scenario. For release use results from the exact release commit. |
| Kani | Release check with the tools pinned in [`proof-tools.toml`](../../proof-tools.toml) | Run `cargo kani -p regen-formats` and `cargo kani -p regen-core` with the [bounds declared in each harness](#bounded-rust-checks). Require every property and unwinding check to pass and every `kani::cover!` witness to be reachable. Bind the result to the source revision, source digest, `Cargo.lock` digest, proof-tool manifest digest and executable digests for the compiler, verifier, CBMC and solver used. |
| Lean build and Lean–Rust agreement | [2.2 correspondence check](#lean-agreement) | Build with Lean 4.33.0, replay the model and compare the selected executable's actual outputs with the model's finite test population. |
| Fuzzing | By hand before a release; no workflow runs it. | On Linux x86_64, run the [parser campaign](#run-the-parser-campaign) for 3,600 seconds per target. An interrupted or short run does not meet the default budget. |
| Editor and browser extensions | Native suite checks on Linux | Build the shared WebAssembly reader, VSIX, Chromium ZIP and unsigned Firefox ZIP. Exercise the reader and pairing with the packaged editor. Compare the Firefox ZIP with the submitted digest. Linux sealing also checks the signed XPI. |
| GSN completeness | Native suite checks: Build and check the self-hosted guide | The guide build checks the structure of [ReGen’s own case](../qualification.md#read-the-assurance-case) and compares each solution and context citation with the SHA-256 of the file at that path in the source archive. A missing file or a different digest stops the build. A match does not establish the claim. See [the scope of the assurance case](assurance.md#scope-of-the-assurance-case). |
| Upstream suites | By hand before a release; no workflow runs it. | `python3 scripts/native_ci.py conformance --target TARGET --output NEW_DIR` |
| Reference engines | By hand before a release; no workflow runs it. | `python3 scripts/native_ci.py engines --target TARGET --output NEW_DIR` |
| Process fixtures | By hand before a release; no workflow runs it. | `python3 scripts/native_ci.py process --target TARGET --output NEW_DIR` |
| Release archives, image and crates | Release ReGen: archives, rehearse | Build and install each archive, check the Linux archive in the image and exercise the sealed crates against the registry overlay. |

### Review recorded lint sites

For a package exception, put the changed setting in that package's complete `[lints.rust]`, `[lints.clippy]` and `[lints.cargo]` tables. Record its `value` and `reason` under `[package.metadata.critx-guidelines.deviations.<group>.<lint>]` in the same `Cargo.toml`. Start the reason with a justification class such as `J-PLATFORM:`.

CI uses the branch point with the default branch as `REV`. The comparison covers default, minimal, requirements and all-features builds on Linux x86_64. Code compiled only for Windows, macOS or WebAssembly falls outside this record. An unavailable revision is an error. Without a base record covering the same profiles, the check still compares current sites with the checked-in record.

`--write` regenerates `ci/lint-sites.tsv`. The first line names the profiles. Subsequent columns identify the lint, package, file, enclosing item, source fingerprint and number of sites. Line movement alone does not create a new site.

For code moved between crates, `ci/lint-groups.tsv` names the workspace crates, the commit of the move and the reason. A crate can belong to at most one group. Malformed rows fail the check. The comparison sums each group's sites before comparing totals. No lint total for a group or an ungrouped crate may exceed its total at `REV`. Review every added row: removing a site elsewhere can hide a new one in the total.

### Bounded Rust checks

The [route harness](../../crates/regen-formats/src/route/formal.rs) selects every ordered pair of profiles. It checks direct precedence, deterministic selection, symmetry of the domain classification and compatibility of successive hops. A frontmatter bridge works in both directions. An ADD bundle projects through the inventory in one direction. A separate check fills all six intermediate slots and verifies that a seventh insertion leaves the path unchanged.

The [table harnesses](../../crates/regen-formats/src/csv_record/grammar/proofs.rs) check cell admission through four bytes, pairs of names through three bytes each and arbitrary machine-sized field lengths and widths. The round trip covers a header and one data row in one or two columns, with one-byte names and zero or one byte per value. It exercises the [writer and field scanner](../../crates/regen-formats/src/csv_record/grammar.rs) before UTF-8 conversion. Tabs and line breaks require quoting. NUL always fails.

The [table tests](../../crates/regen-formats/tests/csv.rs) check the [whole table](../../crates/regen-formats/src/csv.rs) and streaming readers at the column and decoded byte limits. The [record reader](../../crates/regen-formats/src/csv_record.rs) keeps the original field spans. Separate tests check [SysML ownership depth](../../crates/regen-formats/tests/sysml_json.rs) and [private edit openings](../../crates/regen-formats/src/edit.rs).

The [accounting harnesses](../../crates/regen-core/src/evidence/accounting.rs) check [summary counts](../../crates/regen-core/src/evidence.rs) against wider sums. The [span check](../../crates/regen-core/src/compact.rs) covers unsigned 64-bit endpoints. Link coverage counts linked units even when their values change. The [restoration check](../../crates/regen-formats/src/measure/laws.rs) reports `bytes` only for exact equality. Its harness covers every pair of byte strings up to eight bytes each.

A workspace test can link a format reader through a different package. The [example checks](../../crates/regen-cli/tests/support/levels.rs) distinguish the available readers from the CLI comparison needed for TOML via JSON.

The [requirements tests](../../crates/regen-cli/tests/requirements_pages.rs) check the quoted output with the selected features. Without ZIP support they check each archive refusal directly, before a pipe or file comparison can hide the exit status. They still compare the products at the supported evidence levels.

### Run the parser campaign

On Linux x86_64, use nightly-2026-11-15 and Clang 23 with its libFuzzer runtime. Allow 8 GiB to build and 1,536 MiB RSS per simultaneous fuzzer plus a margin for the batch (8 GiB for four).

- Run `python fuzz/run.py json --output NEW_DIR` for one parser.
- Run `python fuzz/run.py tsv --output NEW_DIR` to check stable refusals, canonical output and round trips through CSV and JSON. JSON needs a data row and enough room for the repeated column names.
- For all parsers, `python fuzz/run.py all --jobs 4 --output NEW_DIR` runs the same campaign four targets at a time. The default is one target at a time.
- Append `--runner PREFIX [OPTIONS]` to wrap the build and each batch session separately. Use `--seconds 60` to exercise changed targets without claiming a full campaign.

The [runner](../../fuzz/run.py) builds the [TSV target](../../fuzz/src/bin/tsv.rs) with the [shared harness](../../fuzz/src/lib.rs), [feature selection](../../fuzz/Cargo.toml) and [locked dependencies](../../fuzz/Cargo.lock). It adds a field at the decoded byte limit to the starting corpus.

- The accepted seeds cover a [byte order mark](../../fuzz/corpus/tsv/bom.tsv), an [empty record](../../fuzz/corpus/tsv/empty-line.tsv), a [header without rows](../../fuzz/corpus/tsv/header-only.tsv), [quoted controls](../../fuzz/corpus/tsv/tab-escape.tsv) and [Unicode](../../fuzz/corpus/tsv/unicode.tsv).
- The refusal seeds contain a [lone carriage return](../../fuzz/corpus/tsv/lone-cr.tsv), a [NUL byte](../../fuzz/corpus/tsv/nul-byte.tsv) and a [ragged row](../../fuzz/corpus/tsv/ragged-row.tsv).

Each target directory holds `result.json` (initial and final corpus digests, job count, budget and completion), `libfuzzer-N.log`, the evolved corpus and `artifacts/`. Keep any crashing input with its regression test.

## Build checks

Native sealing (`ci/dist.py seal`), hosted rehearsal and the comparison build (`ci/dist.py build`) use the same archive builder. `ci/dist.py install` checks the resulting executable over loopback. The full smoke check exports a PNG in the unpacked archive and again in the image.

### Linux runtime compatibility

Linking against a newer host library can select `acosf` and `atan2f` versions that the runtime lacks. On Linux, Docker reads `/usr/lib/x86_64-linux-gnu/libm.so.6` from the `linux/amd64` Debian image pinned in `Dockerfile`. Cache the image before sealing. Only `--pull-base` permits the builder to fetch a missing image. The final `cargo rustc` step uses `-- -L native=DIR` to select this library at link time without copying it into the archive.

The Linux x86_64 executable must use `/lib64/ld-linux-x86-64.so.2` as its ELF interpreter and require `libc.so.6`. The only other permitted `DT_NEEDED` names are `ld-linux-x86-64.so.2` (for thread-local storage), `libm.so.6` and `libgcc_s.so.1`. The check refuses private or unknown glibc versions and numeric versions above `GLIBC_2.41`. This does not qualify older systems.

### Exercise a local executable

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "release-path",
  "title": "Check a local build",
  "description": "The release build produces the binary used by both checks.",
  "root": "path",
  "views": [
    {
      "id": "path",
      "title": "From source to a checked binary",
      "description": "The release build produces the binary used by both checks.",
      "layout": {"kind":"architecture","direction":"right","groups":[{"id":"prepare","label":"Build"},{"id":"check","label":"Check"}]},
      "size": "fit",
      "nodes": [
        {"id":"source","label":"Workspace sources","technical":"Cargo.lock","group":"prepare","data":{"kind":"component","role":"input"}},
        {"id":"binary","label":"Native executable","technical":"cargo build --release","group":"prepare","focal":true,"data":{"kind":"component","role":"store"}},
        {"id":"smoke","label":"CLI smoke","technical":"native_ci.py smoke","group":"check"},
        {"id":"diagrams","label":"Diagram examples","technical":"diagram_smoke.py","group":"check"}
      ],
      "edges": [
        {"id":"source-binary","from":"source","to":"binary"},
        {"id":"binary-smoke","from":"binary","to":"smoke"},
        {"id":"binary-diagrams","from":"binary","to":"diagrams"}
      ]
    }
  ]
}
```

1. Build the CLI with `cargo build --release --locked --offline -p regen-cli`. The executable is `target/release/regen` (on Windows, `regen.exe`). For an offline build, run `cargo fetch --locked` once while online.
2. Run `python3 scripts/native_ci.py smoke --profile default --binary target/release/regen`. The result names the version, exact input identity and observed workflows. A nonzero exit identifies the failed check.
3. Run `python3 scripts/diagram_smoke.py --binary target/release/regen` for a diagram-enabled build. The script reads the teaching examples and checks the generated products without starting a browser.

These checks exercise a local executable. Packaging, signing and publication are separate from ReGen.
