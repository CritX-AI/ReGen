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

Format conversion looks routine, yet a silent coercion or dropped field can corrupt engineering artifacts long before anyone notices.

**ReGen converts structured documents, markup, specifications, and diagrams offline with explicit refusal and per-element traceability.** When a target format cannot represent a value, ReGen stops at the offending byte offset and leaves earlier output intact; when you need an audit trail, it records counts, digests, dispositions, and source byte ranges at the level you select.

Use the command line offline or explore worked examples in the [ReGen guide](https://regen.critx.ai/). Run the examples below in a scratch directory or a fresh checkout: they overwrite `input.json` and replace `out/`, `trip/`, `measured/`, and `explored/` completely, so keep other files outside those directories.

```sh
regen convert --from json --to toml --input input.json --output out
```

The [supported conversions table](docs/convert.md#supported-conversions) shows direct conversions, checked chains and single-format normalizations. Both SQLite and PostgreSQL dumps exchange ordered tables with every group. The [CritX Foundation profiles](docs/formats.md#critx-foundation) include plans, policies, assurance cases and examination results.

ReGen **2.2** runs offline. [Transform and rebuild deployments](docs/deployment.md) across ten formats (`compose`, `k8s`, `pod`, `nixos`, `quadlet`, `ansible`, `terraform`, `puppet`, `chef`, and `salt`), [compare projections and derive policies](docs/deployment-audit.md) with four-tier disposition ledgers and deterministic `critx-cert-policy/1` generation, or [plan startup waves](docs/orchestration.md) directly from any manifest and verify supplied readiness observations. ReGen never activates services or contacts clusters.

## Quickstart

For the examples below, build from the root of the ReGen 2.2 checkout. Install [Rust and a native linker for your system](https://regen.critx.ai/guide/start/#install). The CLI requires Rust **1.100.0** or later; the checkout pins Rust 1.100.1 through rustup.

For the latest published version, use `cargo install --locked regen-cli`, [cargo-binstall or a release archive](https://regen.critx.ai/guide/start/#install-a-prebuilt-executable), or the [Linux container](https://regen.critx.ai/guide/start/#run-the-container). Check `regen --version` before following version-specific instructions.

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

Use `--via auto` to [select a checked chain](https://regen.critx.ai/guide/convert/). A CSV file reaches CommonMark through an HTML table. JSON Lines, CSV and TSV convert directly to TOML through an array of `[[records]]` tables. Run `regen capabilities` to list the profiles available to the CLI and MCP, including the narrower `binder` and `add-bundle` readers and the YAML and TOML front-matter profiles.

Convert a file, then check the way back. The examples assume `REGEN_EVIDENCE` is unset.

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

By default, `regen convert` writes only `out/result.toml` (`--evidence none`). Add `--evidence summary` for counts and digests in `regen-summary.json` or `--evidence complete` for [per-element records](https://regen.critx.ai/guide/start/#read-what-it-wrote) in `regen-evidence.zip`. Chained conversions with `--via` require `none`.

`regen measure` writes the counts to `measured/regen-metrics.json` instead of installing another copy of the converted file. Add `--inverse` to check what comes back:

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

All three values reached TOML. The JSON reader passes every digit of `9007199254740993` to the TOML writer. Check how the receiving application reads it: a 64-bit float would round that integer to `9007199254740992`.

The [byte check](https://regen.critx.ai/guide/verify/) passed while the measurement reported `restored: values` because the measurement started from the original JSON and counted 76 units of punctuation and spacing that did not carry over. The byte check used `--preformat native`, so it compared the reconstruction with the same compact JSON the writer produces.

In the [guide’s larger example](https://regen.critx.ai/guide/start/#see-a-transformation), all 12 values come back from TOML, but only 11 reach the HTML report. Select **Render** to see why: neither template reads `owner`. Select **Refuse null** to see why TOML refuses a separate input.

The [deployment showcase](docs/deployment.md#from-local-storage-to-postgresql) migrates a Podman service from SQLite to PostgreSQL and checks the resulting Compose, Kubernetes and Podman Quadlet manifests. Follow six Sphinx-Needs requirements into ReqIF and a CERT policy. Compare the two HTML guides to see exactly what the regulated edition adds.

<a href="assets/readme/round-trip-light.svg"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/round-trip-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="assets/readme/round-trip-light.svg">
  <img alt="The guide’s example: 12 of 12 values return through TOML, 11 reach the HTML report, and a separate JSON input with null is refused." src="assets/readme/round-trip-light.svg">
</picture></a>

Choose **Explore** in the [deployment example](https://regen.critx.ai/guide/deployment/#from-local-storage-to-postgresql). In **Chain overview**, open a file to browse its elements or a joint to compare adjacent representations. **Element trace** follows one value across branches. **Coverage & exclusions** accounts for each step. **Differences** shows changes in spelling, type and structure.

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

To find the rule behind a single value, add a trace to the same conversion:

```shell
regen measure --from json --to toml --input input.json --output explored --inverse --trace --explore
```

```text
Convert: 3 of 3 values, 3 of 3 names, 1 of 1 containers carried; 6 of 6 same value, 8 of 8 same class, 8 of 8 same place, 1 of 1 in order, 6 of 6 same spelling; 76 units not carried; restored: values; 9 of 16 rules exercised. Installed explored/regen-metrics.json and regen-trace.json and explore.html. Evidence none from the default: no record kept.
```

Open `explored/explore.html` offline. In the top bar, enter `9007199254740993` in **Find…** and select `number` under **Input**. **Element trace** shows the rule on each link. Follow **number → integer** into TOML and **integer → number** back to JSON. **Reconstruct** checks that the values returned. Converting the rebuilt JSON again reproduces the TOML byte for byte. [Follow the path to its source bytes](https://regen.critx.ai/guide/trace/).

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

The intermediate representation (IR) determines what ReGen can check. A plain CSV or TSV conversion can stream rows into a JSON array, whereas verifying that each requirement names an existing parent needs the IDs from the whole table. [Compare both conversions](https://regen.critx.ai/guide/decisions/#compare-two-conversions-of-the-same-table) or run `regen capabilities --select conversions --select chains` to see the routes in your build.

The default CLI includes the following [format features](https://regen.critx.ai/guide/features/).

- The `csv` feature reads and writes [comma- and tab-separated tables](https://regen.critx.ai/guide/formats/#csv-and-tsv-tables) (`csv` and `tsv`). Both exchange ordered rows with JSON Lines, JSON arrays and TOML. An identifier such as `007` stays text.
- The `yaml` profile reads one document. For Kubernetes manifests, `k8s` accepts multi-document YAML streams of up to 256 documents, each with its own anchors.
- Bounded AsciiDoc (`asciidoc`) and [plain reStructuredText](docs/formats.md#convert-plain-restructuredtext) (`rst`) convert to and from CommonMark, HTML and each other. Select `rst-needs` for Sphinx-Needs directives.
- `xml` converts an XML document to and from its JSON tree. `xhtml` includes [XML and XHTML](https://regen.critx.ai/guide/agent-formats/#xml-and-xhtml). `html-convert` converts CommonMark to HTML and representable fragments back. Review raw HTML and links; ReGen does not sanitize them.
- The `sql` feature exchanges ordered tables between [PostgreSQL or SQLite dumps](https://regen.critx.ai/guide/formats/#sql-dumps) and CSV, TSV, JSON, TOML or YAML in both directions. Use `--via auto` for checked chains such as TSV through CSV, and `--strict` to refuse dump omissions.

For other formats, [add an adapter](https://regen.critx.ai/guide/adapters/).

## Draw and exchange diagrams

Use `regen diagram` to [render a diagram](https://regen.critx.ai/guide/diagrams/) as interactive HTML, SVG, PNG or an editable TikZ or CeTZ figure. The ReGen 2.2 [gallery](docs/diagram-layouts.md) covers 24 native layouts.

| What to show | Native layouts |
| --- | --- |
| Components, changes and dependencies | `architecture`, `architecture_delta`, `high_level`, `deployment`, `dependency_graph` |
| Decisions, transitions and messages | `flowchart`, `state_machine`, `steps`, `loop`, `sequence` |
| Work, quantities and schedules | `kanban`, `data_flow`, `sankey`, `schedule_network`, `timing_diagram` |
| Parts, layers and records | `tree`, `exploded_axonometric`, `layer_stack`, `packet_structure`, `uml_class`, `database_schema` |
| Requirements, failures and evidence | `requirement_traceability`, `fault_tree`, `assurance_case` |

Generate a [diagram book](docs/diagrams.md#generate-diagrams-from-traces-and-deployments) with `regen diagram --from trace|workload|rollout|repo-graph --depth summary|steps|structure|full`. Choose `summary` for an overview, `steps` for operations or `structure` for artifact details. The default `full` includes both and any available field mappings.

For a [repository overview](docs/diagrams.md#generate-repository-overview-books), use `--from repo-graph --layout bubble_graph`. Open a package to inspect its modules and follow a dependency to its source. Generated books size bubbles by byte count. The native example below uses module count.

<a href="assets/readme/layout-bubbles-light.svg"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/readme/layout-bubbles-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="assets/readme/layout-bubbles-light.svg">
  <img alt="A collector repository with modules nested inside the Collector, Storage, API and Tests packages." src="assets/readme/layout-bubbles-light.svg">
</picture></a>

ReGen reads and writes [Mermaid and PlantUML subsets](https://regen.critx.ai/guide/diagrams/#support-matrix). For the guide’s `pipeline.mmd`, run `regen diagram --from mermaid --input pipeline.mmd --to plantuml --output uml`. Omit `--to plantuml` and use a separate output directory for the offline HTML view.

## Turn a specification into a model

The default build reads ReqIF, Sphinx-Needs and SysML v2 text and API element arrays. Check the [requirements profiles and limits](https://regen.critx.ai/guide/agent-formats/#requirements-formats).

This example exports a Sphinx-Needs specification to ReqIF for a supplier, builds a SysML v2 model from the exchange file and traces the values through both steps:

| Step                                                   | ReGen measured                                                                                                |
| ------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------- |
| Specification to exchange file, `rst-needs` to `reqif` | 117 of 117 values carried, each at the same place; restored: bytes                                            |
| Exchange file to model, `reqif` to `sysml`             | 110 of 392 values carried; 848 units not carried, each under a named policy                                   |
| The chain, `regen trace --steps`                       | 484 typed values in the specification, 1,285 in the exchange file, 447 in the model, every link with its rule |

[Follow one requirement into the model](https://regen.critx.ai/guide/model/) to see why its type changes at each step while its text stays the same.

To tie those measurements to explicit release claims, [build an assurance case](https://regen.critx.ai/guide/assurance-cases/) in Goal Structuring Notation (GSN) with `regen diagram`. Cite the evidence, record open challenges and use `regen gsn` to trace a claim into another case.

Use [`regen formalizations`](https://regen.critx.ai/guide/documentation/#include-formalizations) to connect Lean theorems and Kani harnesses to requirements and recorded results. Guides render `$...$` and `$$...$$` as native MathML Core without JavaScript.

## Build a site or report

Create a two-page site in a new directory:

```shell
regen init --kind site --output my-site
regen run --root my-site
regen preview --root my-site
```

Open the printed address beside your editor. Compare the two pages side by side: `page.html` uses the same `<h1>{{ page.data.heading }}</h1>` for both.

| Content in `my-site/` | Heading in the browser    | File in `public/`    |
| --------------------- | ------------------------- | -------------------- |
| `home.json`           | Where to change this page | `index.html`         |
| `guide.json`          | Edit the home page        | `editing/index.html` |

Change `data.heading` in `home.json`, save and reload. Only the home page changes. Press Enter to stop the preview. [Set the site address](https://regen.critx.ai/guide/site/#share-it), run `regen run --root my-site` again and share only `my-site/public/`.

For a [one-file report](https://regen.critx.ai/guide/report/), use `--kind report` in a new directory. To [import tool reports](https://regen.critx.ai/guide/report-mapping/) offline, select a mapping or a built-in reader with `regen map`.

- Use `--mapping` for Clippy, JUnit XML or SARIF 2.1.0. The SARIF reader records a failed analyzer invocation as an error even when it produced no findings.
- Use `--format` for LCOV, Cobertura or LLVM-cov. Add `--output-format critx.coverage-report/1` to produce a coverage summary bound to the report digest.
- Built-in readers also accept GCC JSON, Open Test Reporting, CycloneDX 1.6 and [Kani and CBMC verification reports](docs/report-mapping.md#import-c-c-and-rust-verification-results).

### Open a source from the browser

[Pair a static site or live Markdown guide](https://regen.critx.ai/guide/edit-from-browser/) with VSCodium. This requires `--evidence complete` and a private catalog; ordinary `regen preview` has no editor connection. Install **ReGen Source Navigation** from the VSIX and **ReGen Dev Inspector** from the Mozilla-signed Firefox XPI or unpacked Chromium ZIP. In the paired preview, Ctrl+click a paragraph for its content or Alt+click for its template.

If the ReGen checkout includes `serve.sh`, [run `./serve.sh --open`](https://regen.critx.ai/guide/edit-from-browser/#launch-the-regen-checkout) with the inspector in your default browser. In VSCodium, check the origin and paths for the trusted folder and choose **Always Pair This Folder**. Later launches open the paired guide automatically with a fresh single-use link. **Pair Once** applies only to the current session.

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

ReGen gives Workflow a common requirements view (`regen.requirement-set/1`), deterministic multi-target deployment files, GSN `/2` projections, and offline manuals. Teams can follow an identifier across ReqIF, SysML v2, and Sphinx-Needs and check where a field or verification link changed.

With Foundation 0.4.0, [`regen project` exports repository file bindings](docs/formats.md#export-repository-records) from `critx.add-bundle/2` to an inventory or packet. ReGen also reads `critx.add-bundle/1`. Export a repository brief as a table or generate a [requirements view](docs/diagrams.md#inspect-requirements-and-verification-links) to review the bundle’s implementation and verification counts.

Use [`regen edit`](docs/convert.md#edit-and-restore-a-file) or the MCP tool `regen_edit` for surgical edits. By default, ReGen preserves every byte outside the edited spans and records the changes in a reversible trace.

For CERT review, ReGen validates and exchanges `policy`, `test-discovery`, `assurance-case`, and `examination` profiles alongside `regen.transformation-metrics/2`, `regen.element-trace/2`, and `regen.roundtrip/2`. Derive `critx-cert-policy/1` criteria directly from pinned deployments, structured requirements, Foundation plans, or assurance cases without natural-language heuristics, assess them offline with `critx-cert assess`, and import `critx.examination/1` results back into CSV, Sphinx-Needs, or `critx.inventory/1`.

## For coding agents and integrators

[Integrate ReGen into third-party tooling](docs/integration.md) shows how applications and platform teams embed ReGen for multi-format import and export and migrate off proprietary file formats. [Tuning size limits](https://regen.critx.ai/guide/workload-size/) explains which settings can resolve a refusal and when to split the input instead.

Start at [Agents: what to read](https://regen.critx.ai/guide/agent/) for exact contracts, limits, refusal codes and evidence boundaries. Use [Commands, MCP tools and skills](https://regen.critx.ai/guide/agent-interfaces/) to choose an interface.

Copy the directories you need from `skills/`: [convert](skills/regen-convert/SKILL.md), [diagrams](skills/regen-diagrams/SKILL.md), [documentation](skills/regen-documentation/SKILL.md), [transformation verification](skills/regen-transformation-verification/SKILL.md) and [adapter engineering](skills/regen-adapter-engineering/SKILL.md). The [Logo Studio example](examples/logo-studio/README.md) has its own [local skill](examples/logo-studio/skills/regen-logo-studio/SKILL.md).

The workspace contains ten product packages (nine publishable crates plus the standalone image helper) and one unpublished test package; nine publishable vendored forks sit outside the workspace, making 18 published crates in total. Eight libraries build with Rust 1.98.1 or later; `regen-cli` and `regen-site-images` require Rust 1.100.0, and the checkout pins Rust 1.100.1. See [Crates: purpose, design and use](https://regen.critx.ai/guide/crates/).

## Status and license

Use the [latest release](https://github.com/CritX-AI/ReGen/releases/latest) and check `regen --version`. The [installation guide](https://regen.critx.ai/guide/start/#install) lists the targets for ReGen 2.2. See [supported workflows](https://regen.critx.ai/guide/agent-qualification/#supported-user-paths) and the [assurance case](https://regen.critx.ai/guide/qualification/#read-the-assurance-case) for the checks that apply to your build.

The [Lean 4.33.0 correspondence check](docs/agents/qualification.md#lean-agreement) replays the [release model](proofs/lean/Release22.lean) and 45 assessment modules, then compares CLI results with model predictions for selected inputs. [`assurance-case.json`](assurance-case.json) binds the sources of nine [bounded Kani proof harnesses](docs/agents/qualification.md#bounded-rust-checks) and the [Kani 0.68.0 toolchain pin](proof-tools.toml).

The default CLI reads CritX Foundation records without linking Foundation. The [generated constraints](crates/regen-formats/NOTICE) are Apache-2.0; the separate Foundation implementation is not part of ReGen. For a smaller conversion-only build, use `cargo build --locked -p regen-cli --no-default-features --features yaml,toml,jsonl`.

`regen init --kind site` and `regen init --kind report` start with system fonts and editable text, without brand images or font files. Keep the starter license and notice when redistributing the templates.

Code and documentation are [Apache-2.0](LICENSE) with a [NOTICE](NOTICE). The ReGen artwork, fonts and third-party material keep their own terms: see [Licenses and notices](https://regen.critx.ai/guide/license/).

- [Contribution policy](CONTRIBUTING.md)
- [Security](SECURITY.md)
- [Changelog](CHANGELOG.md)
