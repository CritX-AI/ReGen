<!-- SPDX-License-Identifier: Apache-2.0 -->

# ReGen: Document transformation engine

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/brand/regen-v3-rendezvous.svg">
  <source media="(prefers-color-scheme: light)" srcset="assets/brand/regen-v3-rendezvous-light.svg">
  <img alt="ReGen" src="assets/brand/regen-v3-rendezvous-light.svg">
</picture>

[![GitHub release](https://img.shields.io/github/v/release/CritX-AI/ReGen?label=GitHub&style=flat-square)](https://github.com/CritX-AI/ReGen/releases/latest)
[![crates.io release](https://img.shields.io/crates/v/regen-cli?label=crates.io&style=flat-square)](https://crates.io/crates/regen-cli)
[![GHCR container image](https://img.shields.io/badge/GHCR-container-blue?logo=github&style=flat-square)](https://github.com/orgs/CritX-AI/packages/container/package/regen)
[![CI status](https://img.shields.io/github/actions/workflow/status/CritX-AI/ReGen/ci.yml?branch=main&label=CI&style=flat-square)](https://github.com/CritX-AI/ReGen/actions/workflows/ci.yml)

ReGen 2.2 is an offline Rust document transformation, measurement, and publication engine that delivers reproducible transformations between supported formats with built-in per-element traceability, coverage measurement, and reversibility assessment. When a target representation cannot preserve a value within declared rules and upfront resource budgets, ReGen refuses the operation (reporting the offending byte offset or field location where applicable) and leaves any prior output untouched. With `--evidence none`, it writes only the result; `summary` adds counts and digests, and `complete` packages per-element provenance and source spans.

Across its Convert, Trace, and Reconstruct workflows, ReGen exchanges structured data (`json`, `jsonl`, `toml`, `yaml`, `xml`, `xhtml`, `csv`, `tsv`, and SQLite or PostgreSQL dumps) alongside [CritX Foundation profiles](docs/formats.md#critx-foundation). It [transforms and audits deployments](docs/deployment.md) across ten infrastructure formats (`compose`, `k8s`, `pod`, `nixos`, `quadlet`, `ansible`, `terraform`, `puppet`, `chef`, and `salt`) — strictly offline without activating services or contacting clusters — with [four-tier disposition ledgers, deterministic `critx-cert-policy/1` derivation](docs/deployment-audit.md), and [startup-wave planning](docs/orchestration.md). ReGen checks value- or byte-level round-trip reconstruction and maps compiler, test, static-analysis, formal-proof, SBOM, and coverage reports (Clippy, JUnit XML, SARIF 2.1.0, Kani, CBMC, CycloneDX 1.6, LCOV, Cobertura, and LLVM-cov). For traceability, `regen measure --trace --explore` renders interactive `explore.html` coverage and single-hop trace views, whereas `regen trace --steps` follows individual elements across multi-hop chains and supplies diagram books via `regen diagram --from trace`. For engineering specifications, it exchanges CommonMark tables, Sphinx-Needs (`rst-needs`), ReqIF, and SysML v2 models, and renders [24 native vector gallery layouts](docs/diagram-layouts.md) (plus `bubble_graph` for repository overview books, totaling 25 native layouts in the renderer) alongside Mermaid, PlantUML, Dialectical GSN `/2` cases, and JavaScript-free MathML formalization tables. The publication pipeline builds multilingual sites, single-file reports, and Markdown guides paired with VSCodium and browser source navigation.

Explore worked examples in the [ReGen guide](https://regen.critx.ai/), inspect direct routes and checked chains in the [supported conversions reference](docs/convert.md#supported-conversions), or run `regen capabilities` to list the profiles enabled in your build.

## Quickstart

Build the CLI from the root of a ReGen 2.2 checkout after installing [Rust and a native linker for your system](https://regen.critx.ai/guide/start/#install); `regen-cli` requires Rust **1.100.0** or later, and the checkout pins Rust 1.100.1 through rustup. For a published release instead, install via `cargo install --locked regen-cli`, [cargo-binstall or a release archive](https://regen.critx.ai/guide/start/#install-a-prebuilt-executable), or the [Linux container](https://regen.critx.ai/guide/start/#run-the-container), and confirm the executable with `regen --version`. Run the examples below in a scratch directory or a fresh checkout because they overwrite `input.json` and replace `out/`, `trip/`, `measured/`, and `explored/` completely.

In a POSIX shell:

```sh
cargo build --locked --release -p regen-cli
export PATH="$PWD/target/release:$PATH"
```

On Windows, use PowerShell:

```powershell
cargo build --locked --release -p regen-cli
$env:Path = "$PWD\target\release;$env:Path"
```

Use `--via auto` to [select a checked chain](https://regen.critx.ai/guide/convert/) when no direct conversion exists, such as routing CSV to CommonMark through an HTML table; JSON Lines, CSV, and TSV convert directly to TOML as arrays of `[[records]]` tables. Run `regen capabilities` to list the profiles available to the CLI and MCP, including the narrower `binder` and `add-bundle` readers alongside the YAML and TOML front-matter profiles.

Convert a JSON file to TOML and check the return path, assuming `REGEN_EVIDENCE` is unset:

```sh
echo '{"name": "Delta", "number": 9007199254740993, "enabled": false}' > input.json
regen convert --from json --to toml --input input.json --output out
regen roundtrip --from json --via toml --input input.json --output trip --preformat native --relation bytes
```

In PowerShell:

```powershell
[IO.File]::WriteAllText((Join-Path $PWD 'input.json'), '{"name": "Delta", "number": 9007199254740993, "enabled": false}' + "`n")
regen convert --from json --to toml --input input.json --output out
regen roundtrip --from json --via toml --input input.json --output trip --preformat native --relation bytes
```

```text
Installed out/result.toml. Evidence none from the default: no record kept.
Roundtrip bytes: pass. Installed trip/formatted.json, forward.toml, reconstructed.json and regen-roundtrip.json. Evidence none from the default: no record kept.
```

By default, `regen convert` writes only `out/result.toml` (`--evidence none`); add `--evidence summary` for counts and digests in `regen-summary.json` or `--evidence complete` for [per-element records](https://regen.critx.ai/guide/start/#read-what-it-wrote) in `regen-evidence.zip` (chained conversions with `--via` require `none`). To record counts in `measured/regen-metrics.json` without installing another converted copy, run `regen measure` with `--inverse` to check what returns:

```sh
regen measure --from json --to toml --input input.json --output measured --inverse
```

In PowerShell:

```powershell
regen measure --from json --to toml --input input.json --output measured --inverse
```

```text
Convert: 3 of 3 values, 3 of 3 names, 1 of 1 containers carried; 6 of 6 same value, 8 of 8 same class, 8 of 8 same place, 1 of 1 in order, 6 of 6 same spelling; 76 units not carried; restored: values; 9 of 16 rules exercised. Installed measured/regen-metrics.json. Evidence none from the default: no record kept.
```

## See a transformation

All three values reach TOML intact because the JSON reader passes every digit of `9007199254740993` directly to the TOML writer; check how the receiving application parses that integer, since a 64-bit float rounds it to `9007199254740992`. The [byte check](https://regen.critx.ai/guide/verify/) passes while `regen measure` reports `restored: values` because the measurement starts from the original input and counts 76 units of JSON punctuation and whitespace that do not carry across TOML. Passing `--preformat native` lets the byte check compare the reconstruction against the compact JSON the writer itself emits.

In the [guide’s larger example](https://regen.critx.ai/guide/start/#see-a-transformation), all 12 values return through TOML while only 11 reach the rendered HTML report; select **Render** to inspect why neither template reads `owner`, and select **Refuse null** to see how TOML refuses a separate null-bearing input before touching earlier output.

<a href="assets/readme/round-trip-light.svg"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/round-trip-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="assets/readme/round-trip-light.svg">
  <img alt="The guide’s example: 12 of 12 values return through TOML, 11 reach the HTML report, and a separate JSON input with null is refused." src="assets/readme/round-trip-light.svg">
</picture></a>

The ReGen 2.2 showcase ([From local storage to PostgreSQL](docs/deployment.md#from-local-storage-to-postgresql)) extends the same measured pipeline across database, deployment, requirements, and publication boundaries. It migrates a local Podman and SQLite prototype to PostgreSQL across Compose, Kubernetes, and Podman Quadlet manifests. The same run renders standard and Sphinx-Needs regulated HTML guides whose shared sections match byte for byte while differing only in the added requirements appendix, and exports six requirements to ReqIF alongside deterministic `critx-cert-policy/1` criteria. Choose **Explore** in the [rendered showcase](https://regen.critx.ai/guide/deployment/#from-local-storage-to-postgresql) to open files or joints in **Chain overview**, follow one value across branches in **Element trace**, review step-by-step accounting in **Coverage & exclusions**, and inspect spelling, type, and structure changes in **Differences**.

<a href="assets/readme/chain-light.svg"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/chain-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="assets/readme/chain-light.svg">
  <img alt="The PostgreSQL migration and local Pod supply Compose, Kubernetes and Quadlet." src="assets/readme/chain-light.svg">
</picture></a>

<a href="assets/readme/guide-light.svg"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/guide-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="assets/readme/guide-light.svg">
  <img alt="The service guide reaches both HTML editions, ReqIF and CERT policy." src="assets/readme/guide-light.svg">
</picture></a>

## Trace a result to its source

Add `--trace --explore` to the same JSON-to-TOML measurement to capture the exact rule and source span behind each emitted value:

```shell
regen measure --from json --to toml --input input.json --output explored --inverse --trace --explore
```

```text
Convert: 3 of 3 values, 3 of 3 names, 1 of 1 containers carried; 6 of 6 same value, 8 of 8 same class, 8 of 8 same place, 1 of 1 in order, 6 of 6 same spelling; 76 units not carried; restored: values; 9 of 16 rules exercised. Installed explored/regen-metrics.json and regen-trace.json and explore.html. Evidence none from the default: no record kept.
```

Open `explored/explore.html` offline, enter `9007199254740993` in **Find…**, and select `number` under **Input**. **Element trace** follows **number → integer** into TOML and **integer → number** back to JSON, while **Reconstruct** verifies that converting the rebuilt JSON again reproduces the TOML byte for byte; see [Follow the path to its source bytes](https://regen.critx.ai/guide/trace/) for full span inspection.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/chain-explorer-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="assets/screenshots/chain-explorer-light.png">
  <img alt="Interactive chain overview and element trace in explore.html" src="assets/screenshots/chain-explorer-light.png">
</picture>

<a href="assets/readme/number-trace-light.svg"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/number-trace-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="assets/readme/number-trace-light.svg">
  <img alt="Convert and Reconstruct both held. The number 9007199254740993 passed through TOML and returned to JSON without losing a digit." src="assets/readme/number-trace-light.svg">
</picture></a>

## Choose a format and a build

The intermediate representation (IR) determines what a conversion can verify: streaming CSV or TSV rows directly into a JSON array runs within bounded memory, whereas verifying that every requirement names an existing parent requires holding all identifiers from the table in scope. [Compare both conversions](https://regen.critx.ai/guide/decisions/#compare-two-conversions-of-the-same-table) or run `regen capabilities --select conversions --select chains` to inspect the routes enabled in your build.

The default CLI enables the following [format features](https://regen.critx.ai/guide/features/), and external formats can be integrated through [custom adapters](https://regen.critx.ai/guide/adapters/):

- The `csv` feature reads and writes [comma- and tab-separated tables](https://regen.critx.ai/guide/formats/#csv-and-tsv-tables) (`csv` and `tsv`), exchanging ordered rows with JSON Lines, JSON arrays, and TOML while keeping string identifiers such as `007` verbatim.
- The `yaml` profile admits a single document, whereas `k8s` accepts multi-document Kubernetes YAML streams of up to 256 documents, each with independent anchors.
- Bounded AsciiDoc (`asciidoc`) and [plain reStructuredText](docs/formats.md#convert-plain-restructuredtext) (`rst`) convert to and from CommonMark, HTML, and each other; select `rst-needs` for Sphinx-Needs directives.
- `xml` exchanges an XML document with its JSON tree, `xhtml` includes [XML and XHTML](https://regen.critx.ai/guide/agent-formats/#xml-and-xhtml), and `html-convert` converts CommonMark to HTML and representable fragments back; review raw HTML and link destinations because ReGen does not sanitize them.
- The `sql` feature exchanges ordered tables bidirectionally between [PostgreSQL or SQLite dumps](https://regen.critx.ai/guide/formats/#sql-dumps) and CSV, TSV, JSON, TOML, or YAML; pass `--via auto` for checked chains such as TSV through CSV, and `--strict` to refuse dump omissions.

## Draw and exchange diagrams

Use `regen diagram` to [render a diagram](https://regen.critx.ai/guide/diagrams/) as interactive HTML, SVG, PNG, or an editable TikZ or CeTZ figure across 25 native renderer layouts: the 24 layouts in the ReGen 2.2 [gallery](docs/diagram-layouts.md) listed below, plus `bubble_graph` for repository overview books.

| What to show | Native layouts |
| --- | --- |
| Components, changes and dependencies | `architecture`, `architecture_delta`, `high_level`, `deployment`, `dependency_graph` |
| Decisions, transitions and messages | `flowchart`, `state_machine`, `steps`, `loop`, `sequence` |
| Work, quantities and schedules | `kanban`, `data_flow`, `sankey`, `schedule_network`, `timing_diagram` |
| Parts, layers and records | `tree`, `exploded_axonometric`, `layer_stack`, `packet_structure`, `uml_class`, `database_schema` |
| Requirements, failures and evidence | `requirement_traceability`, `fault_tree`, `assurance_case` |

Generate a [diagram book](docs/diagrams.md#generate-diagrams-from-traces-and-deployments) from existing artifacts with `regen diagram --from trace|workload|rollout|repo-graph --depth summary|steps|structure|full`, choosing `summary` for an overview, `steps` for operations, `structure` for artifact details, or the default `full` for both views plus available field mappings. For a [repository overview](docs/diagrams.md#generate-repository-overview-books), run `--from repo-graph --layout bubble_graph` to inspect nested package modules and follow dependency edges to their sources; generated books size bubbles by byte count, whereas the native example below sizes them by module count.

<a href="assets/readme/layout-bubbles-light.svg"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/layout-bubbles-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="assets/readme/layout-bubbles-light.svg">
  <img alt="A collector repository with modules nested inside the Collector, Storage, API and Tests packages." src="assets/readme/layout-bubbles-light.svg">
</picture></a>

ReGen also reads and writes [Mermaid and PlantUML subsets](https://regen.critx.ai/guide/diagrams/#support-matrix): run `regen diagram --from mermaid --input pipeline.mmd --to plantuml --output uml` on the guide’s `pipeline.mmd`, or omit `--to plantuml` with a separate output directory to generate the offline HTML view.

## Turn a specification into a model

The default build reads ReqIF, Sphinx-Needs, and SysML v2 text alongside SysML API element arrays; see [requirements profiles and limits](https://regen.critx.ai/guide/agent-formats/#requirements-formats) for bounded grammar rules. The worked chain below exports a Sphinx-Needs specification to ReqIF for a supplier, projects a SysML v2 model from that exchange file, and traces values across both hops:

| Step                                                   | ReGen measured                                                                                                |
| ------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------- |
| Specification to exchange file, `rst-needs` to `reqif` | 117 of 117 values carried, each at the same place; restored: bytes                                            |
| Exchange file to model, `reqif` to `sysml`             | 110 of 392 values carried; 848 units not carried, each under a named policy                                   |
| The chain, `regen trace --steps`                       | 484 typed values in the specification, 1,285 in the exchange file, 447 in the model, every link with its rule |

[Follow one requirement into the model](https://regen.critx.ai/guide/model/) to see why its element type shifts across hops while its text remains unchanged. To connect transformation measurements directly to release claims, [build an assurance case](https://regen.critx.ai/guide/assurance-cases/) in Goal Structuring Notation (GSN) with `regen diagram`, citing supporting evidence, recording open challenges, and tracing cross-case claims with `regen gsn`. Use [`regen formalizations`](https://regen.critx.ai/guide/documentation/#include-formalizations) to bind Lean theorems and Kani harnesses to requirements and recorded outcomes; guides render inline `$...$` and display `$$...$$` notation as native MathML Core without JavaScript.

## Build a site or report

Create, build, and preview a two-page site in a fresh directory:

```shell
regen init --kind site --output my-site
regen run --root my-site
regen preview --root my-site
```

Open the printed local address beside your editor and compare both pages: `page.html` renders `<h1>{{ page.data.heading }}</h1>` for each route from its own JSON source.

| Content in `my-site/` | Heading in the browser    | File in `public/`    |
| --------------------- | ------------------------- | -------------------- |
| `home.json`           | Where to change this page | `index.html`         |
| `guide.json`          | Edit the home page        | `editing/index.html` |

Editing `data.heading` in `home.json` and reloading updates only the home page; press Enter to stop the preview, then [set the site address](https://regen.critx.ai/guide/site/#share-it), rebuild with `regen run --root my-site`, and publish only `my-site/public/`. Use `--kind report` in a new directory for a [single-file report](https://regen.critx.ai/guide/report/), or invoke `regen map` to [import tool reports](https://regen.critx.ai/guide/report-mapping/) offline with a named mapping or built-in reader:

- Select `--mapping` for Clippy, JUnit XML, or SARIF 2.1.0; the SARIF reader records a failed analyzer invocation as an error even when it produces zero findings.
- Select `--format` for LCOV, Cobertura, or LLVM-cov, adding `--output-format critx.coverage-report/1` to emit a coverage summary bound to the report digest.
- Use built-in readers for GCC JSON, Open Test Reporting, CycloneDX 1.6, and [Kani or CBMC verification reports](docs/report-mapping.md#import-c-c-and-rust-verification-results).

### Open a source from the browser

A static site or live Markdown guide can be [paired with VSCodium](https://regen.critx.ai/guide/edit-from-browser/) when built with `--evidence complete` and a private catalog, whereas ordinary `regen preview` opens no editor connection. Install **ReGen Source Navigation** from the VSIX and **ReGen Dev Inspector** from the Mozilla-signed Firefox XPI or unpacked Chromium ZIP; in the paired preview, **Ctrl+click** on a rendered element opens the inspection overlay (where **Open in VSCodium** jumps to its content source), while **Alt+click** opens its template directly.

When a ReGen checkout includes `serve.sh`, [run `./serve.sh --open`](https://regen.critx.ai/guide/edit-from-browser/#launch-the-regen-checkout) with the inspector active in your default browser. Verify the origin and paths in VSCodium and choose **Always Pair This Folder** so later launches pair automatically over a fresh single-use link, or choose **Pair Once** to limit pairing to the current session.

## Read the guide in order

| Stage           | Page                                                                                                           | You leave with                                                                                                                            |
| --------------- | -------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| Transform       | [What ReGen does](https://regen.critx.ai/guide/)                                                               | What ReGen converts, checks and builds                                                                                                    |
|                 | [Assumptions of use](https://regen.critx.ai/guide/assumptions/)                                                | Trust assumptions and the limits of round trips                                                                                           |
|                 | [Getting started: installing ReGen](https://regen.critx.ai/guide/start/)                                       | A working `regen` and your first `result.toml`                                                                                            |
|                 | [Convert between formats](https://regen.critx.ai/guide/convert/)                                               | A route and a diagnosis for refused values                                                                                                |
| Check and trace | [Check round trip, coverage and reversibility](https://regen.critx.ai/guide/verify/)                           | A round-trip verdict and per-step coverage                                                                                                |
|                 | [Trace a result to its source](https://regen.critx.ai/guide/trace/)                                            | The input bytes and rule behind a result                                                                                                  |
|                 | [Import a tool report](https://regen.critx.ai/guide/report-mapping/)                                           | A diagnostic traced to its source location                                                                                                |
| Deployment and orchestration | [Transform and rebuild deployments](docs/deployment.md) | Hardened manifests and a reconstructed stack                                                                           |
|                 | [Compare projections and derive policies](docs/deployment-audit.md) | Launch checks and CritX CERT policies                                                                   |
|                 | [Plan startup waves](docs/orchestration.md) | Earliest starts checked against observations                              |
| Diagrams        | [Draw and exchange diagrams](https://regen.critx.ai/guide/diagrams/)                                           | Editable figures and Mermaid or PlantUML text                                                                                             |
|                 | [Explore diagram layouts](https://regen.critx.ai/guide/diagram-layouts/)                                       | Source JSON and examples for 24 layouts                                                                                                   |
|                 | [Styling diagrams](https://regen.critx.ai/guide/diagram-styling/)                                              | Reusable palettes for screen and print                                                                                                    |
| Requirements    | [Import a specification](https://regen.critx.ai/guide/requirement-set/)                                        | A requirement linked to its acceptance condition                                                                                          |
|                 | [Convert and check requirements](https://regen.critx.ai/guide/requirements/)                                   | A requirement in ReqIF, Sphinx-Needs and SysML v2                                                                                         |
|                 | [Turn a specification into a model](https://regen.critx.ai/guide/model/)                                       | A SysML v2 model with a step-by-step trace                                                                                                |
| Site Rendering  | [Build a site from template and contents](https://regen.critx.ai/guide/site/)                                  | A site in `public/` with live preview                                                                                                     |
|                 | [Rendering standalone reports](https://regen.critx.ai/guide/report/)                                           | A single `index.html` to send or print                                                                                                    |
|                 | [Write a guide in Markdown](https://regen.critx.ai/guide/documentation/)                                       | A manual with navigation and live preview                                                                                                 |
|                 | [Edit from the browser](https://regen.critx.ai/guide/edit-from-browser/)                                       | A preview linked to source files in VSCodium                                                                                              |
| Assurance and qualification | [Building assurance cases](https://regen.critx.ai/guide/assurance-cases/)                          | A GSN argument with evidence and open challenges                                                                                          |
|                 | [Design decisions and trade-offs](https://regen.critx.ai/guide/decisions/)                                     | How `--via` affects memory and verification                                                                                               |
|                 | [Qualification and testing](https://regen.critx.ai/guide/qualification/)                                       | Test results and gaps in the assurance case                                                                                               |
| Inside ReGen    | [Architecture: crates and data flow](https://regen.critx.ai/guide/architecture/)                               | The path your bytes take through the crates                                                                                               |
|                 | [Crates: purpose, design and use](https://regen.critx.ai/guide/crates/)                                        | A quickstart for each crate                                                                                                               |
|                 | [Feature sets: choose a build](https://regen.critx.ai/guide/features/)                                         | The build flags for your task                                                                                                             |
|                 | [Format profiles: what ReGen reads](https://regen.critx.ai/guide/formats/)                                     | The input each reader accepts                                                                                                             |
|                 | [Metrics: what ReGen counts](https://regen.critx.ai/guide/metrics/)                                            | The counts behind a measurement                                                                                                           |
|                 | [Adapters: add a format](https://regen.critx.ai/guide/adapters/)                                               | A way to add a format and check its conversions                                                                                           |
|                 | [Integrate ReGen into third-party tooling](docs/integration.md)                                                | Import and export paths for existing tools                                                                                                |
| Look up         | [Command reference](https://regen.critx.ai/guide/reference/)                                                   | Flags, exit codes, MCP tools and skills                                                                                                   |
|                 | [Changelog](CHANGELOG.md)                                                                                      | Changes to commands and records between releases                                                                                          |
|                 | [Glossary](https://regen.critx.ai/guide/glossary/)                                                             | Definitions of the terms used in the guide                                                                                                |
|                 | [Licenses and notices](https://regen.critx.ai/guide/license/)                                                  | Terms for using and sharing the files                                                                                                     |

## Role in the CritX suite

ReGen supplies CritX Workflow with a common requirements view (`regen.requirement-set/1`), deterministic multi-target deployment manifests, Dialectical GSN `/2` projections, and offline manuals so teams can trace an identifier across ReqIF, SysML v2, and Sphinx-Needs and pinpoint where a field or verification link changed. With CritX Foundation 0.4.0, [`regen project` exports repository file bindings](docs/formats.md#export-repository-records) from `critx.add-bundle/2` (and reads `critx.add-bundle/1`) into an inventory or packet and exports `critx.repo-brief/1` summaries as tables, while `regen diagram --from requirements` renders [requirements views](docs/diagrams.md#inspect-requirements-and-verification-links) over implementation and verification counts.

For targeted file updates, [`regen edit`](docs/convert.md#edit-and-restore-a-file) and the MCP tool `regen_edit` preserve every byte outside the edited spans by default and record each change in a reversible trace. For CritX CERT review, ReGen validates and exchanges `policy`, `test-discovery`, `assurance-case`, and `examination` profiles alongside `regen.transformation-metrics/2`, `regen.element-trace/2`, and `regen.roundtrip/2`. It derives `critx-cert-policy/1` criteria deterministically from pinned deployments, structured requirements, Foundation plans, or assurance cases for offline `critx-cert assess` runs, then imports `critx.examination/1` results back into CSV, Sphinx-Needs, or `critx.inventory/1`.

## For coding agents and integrators

[Integrate ReGen into third-party tooling](docs/integration.md) covers embedding ReGen for multi-format import and export or migrating off proprietary formats, while [Tuning size limits](https://regen.critx.ai/guide/workload-size/) explains which capacity settings resolve a refusal and when to split oversized inputs instead. Coding agents should start at [Agents: what to read](https://regen.critx.ai/guide/agent/) for exact contracts, limits, refusal codes, and evidence boundaries, and consult [Commands, MCP tools and skills](https://regen.critx.ai/guide/agent-interfaces/) when selecting an interface.

Copy the required directories from `skills/` — [convert](skills/regen-convert/SKILL.md), [diagrams](skills/regen-diagrams/SKILL.md), [documentation](skills/regen-documentation/SKILL.md), [transformation verification](skills/regen-transformation-verification/SKILL.md), and [adapter engineering](skills/regen-adapter-engineering/SKILL.md) — or install the [local skill](examples/logo-studio/skills/regen-logo-studio/SKILL.md) bundled with the [Logo Studio example](examples/logo-studio/README.md).

The workspace contains ten product packages (nine publishable crates plus the standalone image helper) and one unpublished test package; nine publishable vendored forks live outside the workspace, totaling 18 published crates. Eight libraries build with Rust 1.98.1 or later, `regen-cli` and `regen-site-images` require Rust 1.100.0, and the checkout pins Rust 1.100.1; see [Crates: purpose, design and use](https://regen.critx.ai/guide/crates/).

## Qualification, scope, and license

Use the [latest release](https://github.com/CritX-AI/ReGen/releases/latest), verify `regen --version`, and consult the [installation guide](https://regen.critx.ai/guide/start/#install) and [supported workflows](https://regen.critx.ai/guide/agent-qualification/#supported-user-paths) for the checks that apply to your build. [Qualification and testing](docs/qualification.md) and revision 50 of [`assurance-case.json`](assurance-case.json) mark design goal `G1` as supported across the tested profiles and conformance fixtures (`set-a` through `set-d`), linking 51 solutions to source digests, tests, and formal artifacts. Verification combines the workspace suites, [measurement verification](examples/transformations/README.md#measurement-verification) (`examples/transformations/measurements.py`, checking 22 complete measurement records and comparing 11 `regen-metrics.json` figure-metric downloads byte for byte, while `scripts/documentation_figures.py` checks standalone SVG exports against fresh native renders), and nine [bounded Kani 0.68.0 proof harnesses](docs/agents/qualification.md#bounded-rust-checks) pinned in [`proof-tools.toml`](proof-tools.toml). In addition, the [Lean 4.33.0 correspondence check](docs/agents/qualification.md#lean-agreement) replays [`Release22.lean`](proofs/lean/Release22.lean) and 45 assessment modules in the Lean kernel and separately compares model predictions against CLI execution on selected inputs.

ReGen bounds untrusted inputs while relying on six explicit operating assumptions ([`RG-AoU-1` through `RG-AoU-6`](docs/assumptions.md)). Callers verify how downstream applications interpret converted results, review authored markup and templates before publication, and maintain a controlled host with single-writer working roots. They also select the rules and registered providers that run (input bytes never authorize code execution), declare every host dependency read by compiled providers before enabling incremental reuse, and compare the cited qualification fixtures against their own workload boundaries.

The default CLI reads CritX Foundation records without linking Foundation; the [generated constraints](crates/regen-formats/NOTICE) are Apache-2.0, and the separate Foundation implementation is not part of ReGen. For a minimal conversion-only binary, build with `cargo build --locked -p regen-cli --no-default-features --features yaml,toml,jsonl`. Starter projects from `regen init --kind site` and `regen init --kind report` start with system fonts and editable text, without brand images or font files; retain their starter license and notice when redistributing those templates.

Code and documentation are licensed under [Apache-2.0](LICENSE) with a [NOTICE](NOTICE), while ReGen artwork, fonts, and third-party material retain their own terms as listed in [Licenses and notices](https://regen.critx.ai/guide/license/). See also [Contribution policy](CONTRIBUTING.md), [Security](SECURITY.md), and [Changelog](CHANGELOG.md).
