<!-- SPDX-License-Identifier: Apache-2.0 -->
# Agents: start here

> **Agent track.** Exact contracts, limits and boundaries for coding agents and integrators. To get ReGen running, read [Getting started: installing ReGen](../start.md).

Before automating a task, check what the installed build supports. Use `regen capabilities` in a shell or call `regen_capabilities` from an agent host. The [operation table](interfaces.md#operations) pairs commands with tools and names the records they return.

## Three ways in

Start with a skill for the task. Use an MCP tool for supplied bytes or files under a registered root. Use a command to install files, produce evidence, start a preview or run an executable adapter.

Each of the five portable skills in [`skills/`](../../skills/regen-convert/SKILL.md) includes `SKILL.md`, references and examples. Each lists its operations with the corresponding commands and tools. [`crates/regen-cli/tests/in_process/skills.rs`](../../crates/regen-cli/tests/in_process/skills.rs) (`cargo test --locked --offline -p regen-cli --bin regen -- testing::skills`) runs the examples; [`crates/regen-cli/tests/skills.rs`](../../crates/regen-cli/tests/skills.rs) checks the binary's format table.

| Skill | Load for |
| --- | --- |
| [`regen-convert`](../../skills/regen-convert/SKILL.md) | Convert, normalize, measure, trace; what a conversion loses; a requirement across formats |
| [`regen-diagrams`](../../skills/regen-diagrams/SKILL.md) | Draw the gallery’s 24 native layouts, explore `bubble_graph` repository views, generate books at four depths, exchange Mermaid and PlantUML, and trace GSN cases |
| [`regen-documentation`](../../skills/regen-documentation/SKILL.md) | Build sites, reports and Markdown guides; pair a preview with the browser and editor extensions |
| [`regen-transformation-verification`](../../skills/regen-transformation-verification/SKILL.md) | Verify a transformation, chain, conformance, coverage, loss, round trip or consumer without overstating the evidence |
| [`regen-adapter-engineering`](../../skills/regen-adapter-engineering/SKILL.md) | Implement or review a compiled provider or executable adapter and its measured loop |

`regen mcp [--root DIR]` serves twelve read-only tools on standard input and output: `regen_capabilities`, `regen_convert`, `regen_edit`, `regen_rules`, `regen_model`, `regen_measure`, `regen_measure_set`, `regen_trace`, `regen_requirement_set`, `regen_map`, `regen_source_index`, and `regen_workload` (all enabled in the default build; add `--features workload` only with `--no-default-features`). See [MCP server and adapter loop](mcp.md) for registration, protocol revisions, arguments, limits and refusals, and [Commands, MCP tools and skills](interfaces.md) for examples through both interfaces.

## Load the machine-readable index

Use the index to locate a page or schema by digest. Use the capability record to check the executable you will actually run.

| Artifact | Holds |
| --- | --- |
| [`agent-index.json`](index/agent-index.json) | `regen.agent-index/1`: every guide page with its track, route and source SHA-256; every operation with its command and tool; the MCP tools with their input schemas; the skills; every schema with its `$id` and SHA-256 |
| [`agent-index.jsonl`](index/agent-index.jsonl) | The same as plain text, one entry a line: `{"kind":"page"…}`, `operation`, `tool`, `skill`, `schema`; `grep` it |
| `regen capabilities` | `regen.capabilities/2` of the build you run: features, formats, conversions, limits, protocol revisions, operations |
| [`crates/regen-cli/contracts/mcp/`](../../crates/regen-cli/contracts/mcp/regen-measure.schema.json) | The closed input schemas of the twelve tools |

`python3 scripts/agent_index.py write --regen /absolute/path/to/regen` collects the index and uses `regen normalize` to write both files. `python3 scripts/agent_index.py check` refuses an index that no longer matches the tree.

The checked-in index uses the `default` Cargo feature profile. Both files report `build.feature_profile` and the complete `build.features` list. The release binary adds `executable` (`release-executable`). Other selections are `custom`.

Run `python3 scripts/agent_index.py check --regen /absolute/path/to/regen` to compare the index with a binary. A matching index returns `current` and exits 0. For the same version and source tree, a different feature set returns `profile_mismatch` and exits 1. Compare `committed_features` with `observed_features` and refresh the client’s operations from that binary’s `regen capabilities` record.

## Boundaries

- For record scope, refusal preservation, and authority boundaries, see [Evidence and authority](evidence.md).
- Interpret each metric against its named total (no composite score): [What a metric establishes](metrics.md#what-a-metric-establishes).
- MCP tools write no caller files; bind evidence to files written by a command, never to bytes retyped by a model.
- See [Qualification and testing](qualification.md#current-status) for the supported environments and the limits of each check.

## Read by task

| Task | Read first | Then |
| --- | --- | --- |
| Run `regen` from a script or tool | [CLI contract](cli.md) | [Installation and recovery](installation.md) on exit 8 |
| Compare deployment inputs or check orchestration evidence | [Workload review](cli.md#workload-review) | [Startup observation contract](cli.md#startup-plan-review) |
| Resolve a limit refusal | [Tuning size limits](workload-size.md) | [Rendering limits](component-libraries.md#set-rendering-limits) or [MCP limits](mcp.md) |
| Open a preview’s source in VSCodium | [Edit from the browser](../edit-from-browser.md) | [Private paths and source lineage](architecture.md#private-paths-and-source-lineage) |
| Reach ReGen from an agent: command, MCP tool or skill | [Commands, MCP tools and skills](interfaces.md) | [MCP server and adapter loop](mcp.md) |
| Compose operations or a build plan | [Operations, plans and resources](operations.md) | [CLI contract](cli.md) |
| Embed a library crate | [Architecture and integration](architecture.md) | [Crates and interfaces](crates.md), then the package page it names |
| Choose the features of a build or a crate | [Feature sets and builds](features.md) | [CLI contract](cli.md#feature-selection) |
| Learn why ReGen refuses, replaces or records | [Design decisions and trade-offs](../decisions.md) | [Evidence and authority](evidence.md) |

### Convert and verify data

| Task | Read first | Then |
| --- | --- | --- |
| Convert, measure or trace documents as an agent | Skill [`regen-convert`](../../skills/regen-convert/SKILL.md) | [Transformation metrics](metrics.md) |
| Convert formats, judge a conversion | [Format profiles and providers](formats.md) | [Evidence and authority](evidence.md) |
| Edit selected spans and preserve all other bytes with `regen edit` or `regen_edit` | [Integration pipeline](../integration.md#build-an-import-and-export-pipeline) | [Surgical edits and reversal](cli.md#surgical-edits) |
| Project Foundation 0.4.0 `critx.add-bundle/2` file bindings with `regen project` | [Export repository records](../formats.md#export-repository-records) | [ADD versions and binding rules](formats.md#critx-foundation) |
| Derive a `critx-cert-policy/1` policy from a deployment, requirements, a plan or an assurance case | [Derive deterministic CritX CERT policies](../deployment-audit.md#derive-deterministic-critx-cert-policies) | [CERT profiles](formats.md#critx-cert) |
| Convert requirements: ReqIF, Sphinx-Needs, `needs.json`, SysML v2 | [Requirements formats](formats.md#requirements-formats) | [Convert and check requirements](../requirements.md) |
| Measure a conversion: coverage, fidelity, rules exercised | [Transformation metrics](metrics.md) | [Evidence and authority](evidence.md) |
| Verify a transformation, round trip or coverage | Skill [`regen-transformation-verification`](../../skills/regen-transformation-verification/SKILL.md) | [Evidence and authority](evidence.md), [Assurance experiments](assurance.md) |
| Write a compiled provider or executable adapter | Skill [`regen-adapter-engineering`](../../skills/regen-adapter-engineering/SKILL.md) | [Executable adapters](adapters.md), [Operations](operations.md) |
| Develop an adapter against measurements, with or without MCP | [MCP server and adapter loop](mcp.md) | [Transformation metrics](metrics.md) |

### Build and inspect documentation

| Task | Read first | Then |
| --- | --- | --- |
| Build a site or report in automation | Skill [`regen-documentation`](../../skills/regen-documentation/SKILL.md) | [CLI contract](cli.md), [Build a site](../site.md), [Build a report](../report.md) |
| Author, exchange or embed a diagram | Skill [`regen-diagrams`](../../skills/regen-diagrams/SKILL.md) | [Diagram contract](diagrams.md), [Draw and exchange diagrams](../diagrams.md) |
| Trace linked assurance cases | [Set and trace](diagrams.md#linked-case-input) | [Follow a claim into another case](../assurance-cases.md#follow-a-claim-into-another-case) |
| Author a guided story or scene | [Exploration contract](exploration.md) | |
| Generate, extend or inspect documentation | [Documentation producer](documentation.md) | [Write a guide in Markdown](../documentation.md) |
| Define the terms of a guide, or mark them in another renderer | [Glossaries and term help](glossary.md) | [Glossary example](../../examples/glossary/README.md) |
| Operate or extend Logo Studio | [Logo Studio example](../../examples/logo-studio/README.md) | Its local skill [`regen-logo-studio`](../../examples/logo-studio/skills/regen-logo-studio/SKILL.md) |

### Assess a result or build

| Task | Read first | Then |
| --- | --- | --- |
| State what a result proves | [Evidence and authority](evidence.md) | [Assurance experiments](assurance.md) |
| Decide whether something is qualified | [Qualification and testing](qualification.md) | [Build checks](qualification.md#build-checks) |
| Check a local product build | [Build checks](qualification.md#build-checks) | [Security policy](../../SECURITY.md) |

## Pages

Use this directory when you know which contract you need.

### Ways in

- [Start here](README.md): choose an interface and load the page index.
- [Commands, MCP tools and skills](interfaces.md): operations from `regen capabilities`, records, views, refusals, CLI-only operations, the five skills and paired examples.
- [CLI contract](cli.md): every command with flags, defaults, feature gates and installed files; exit codes; path rules; refusal-code index.
- [MCP server and the adapter loop](mcp.md): register `regen mcp`, select a protocol revision, bind files, handle refusals and measure adapter output.
- [Installation and recovery](installation.md): staged installation, old/new/uncertain states, journals, `regen recover`.
- [Operations, plans and resources](operations.md): exact source values, the seven operations, build plans, declarations, resource-set identity, bounded limits.
- [Tuning size limits](workload-size.md): capacity choices, project overrides, fixed ceilings and measured workloads.

### Formats and measurement

- [Format profiles and providers](formats.md): features, profiles, per-format behavior, supported conversions, refusals, writer bytes, upstream suites and requirements formats.
- [Transformation metrics](metrics.md): `regen rules`, `regen model`, `regen measure`, supplied candidates and element lists, rule traces, metric definitions, records and limits on interpretation.
- [Evidence and authority](evidence.md): what each record establishes; who may act.
- [Assurance experiments](assurance.md): stages, report roles, dimensions, isolation, `executable-assure`, JSON value and spelling cases.
- [Executable adapters](adapters.md): registration, worker lifecycle, frames, platform support cells, native adapter tests.

### Pages and figures

- [Documentation producer](documentation.md): Markdown profile, page selection, `docs-dev`, `inspect`, showcase component, inventories, ceilings.
- [Component libraries](component-libraries.md): shared templates, guide shells, Sass, browser models and project limits.
- [Diagram contract](diagrams.md): `regen.diagram/1`, layouts, budgets, palette, embedding API, events, receipt.
- [Exploration contract](exploration.md): `regen.exploration/1`, events, limits.
- [Glossaries and term help](glossary.md): `regen.glossary/1`, recognition rules, the guide option, the glossary page, the build record, the term component and its modes, the Rust interface.

### Workspace

An application can use `regen-host` to persist model state and pass an exported JSON file to `regen-cli`. The CLI links the preview libraries directly and reads the export without linking the storage host.

<a href="../../assets/readme/crate-dataflow-light.svg"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../assets/readme/crate-dataflow-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../../assets/readme/crate-dataflow-light.svg">
  <img alt="Artifact identities and input bytes reach the conversion, storage and preview crates. The CLI reads exported JSON and reports the preview URL." src="../../assets/readme/crate-dataflow-light.svg">
</picture></a>

- [Architecture and integration](architecture.md): core terms, package ownership, feature closure, integration order, state and authority rules.
- [Crates and interfaces](crates.md): the workspace as a diagram with one view for each crate; what the `regen` executable links; each crate's interfaces, contracts, dependencies and tests.
- [Feature sets and builds](features.md): the named builds with their package counts; every feature of every crate and what it selects.
- [Qualification and testing](qualification.md): supported paths, historical results and the checks to run for a changed build.

Package pages: [`regen-core`](../../crates/regen-core/README.md), [`regen-formats`](../../crates/regen-formats/README.md), [`regen-build`](../../crates/regen-build/README.md), [`regen-cli`](../../crates/regen-cli/README.md), [`regen-state`](../../crates/regen-state/README.md), [`regen-host`](../../crates/regen-host/README.md), [`regen-render`](../../crates/regen-render/README.md), [`regen-dev`](../../crates/regen-dev/README.md), [`regen-db`](../../extensions/regen-db/README.md).

## Conventions

- **Status.** An *observed* result applies to the inputs and build that produced it. Check `regen --version` and `regen capabilities` before repeating a command.
- **Limits** are selected ceilings. Exceeding one fails the whole operation; nothing is truncated to fit.
- **Commands** are verbatim; repository paths are relative to the repository root.
- **Cite** artifacts by SHA-256, role and profile, not by file name.
- **Report** unrun, unsupported and failed dimensions separately.
