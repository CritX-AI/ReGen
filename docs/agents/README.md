<!-- SPDX-License-Identifier: Apache-2.0 -->
# Agents: start here

> **Agent track.** Exact contracts, limits and boundaries for coding agents and integrators. To get ReGen running, read [Install ReGen and convert a file](../start.md).

**Use this page to:** pick the way in for your task, load the machine-readable index, and know what a ReGen record does and does not establish.

## Three ways in

Prefer them in this order: a skill for a task, an MCP tool for supplied bytes, a command for files and evidence.

1. **Skills.** Five portable skills in [`skills/`](../../skills/regen-convert/SKILL.md), each a folder with `SKILL.md`, references and examples. Each names every operation it uses with its command and its tool; [`crates/regen-cli/tests/skills.rs`](../../crates/regen-cli/tests/skills.rs) runs them.

   | Skill | Load for |
   | --- | --- |
   | [regen-convert](../../skills/regen-convert/SKILL.md) | Convert, normalize, measure, trace; what a conversion loses; a requirement across formats |
   | [regen-documentation](../../skills/regen-documentation/SKILL.md) | Build and check sites, reports, diagrams and Markdown guides; read their refusals |
   | [regen-transformation-verification](../../skills/regen-transformation-verification/SKILL.md) | Verify a transformation, chain, conformance, coverage, loss, round trip or consumer without overstating the evidence |
   | [regen-adapter-engineering](../../skills/regen-adapter-engineering/SKILL.md) | Implement or review a compiled provider or executable adapter and its measured loop |
   | [regen-logo-studio](../../skills/regen-logo-studio/SKILL.md) | Operate or extend the logo Studio |

2. **MCP.** `regen mcp [--root DIR]` serves ten read-only tools on standard input and output: `regen_capabilities`, `regen_convert`, `regen_rules`, `regen_model`, `regen_measure`, `regen_measure_set`, `regen_trace`, `regen_requirement_set`, `regen_map`, `regen_source_index`. Call `regen_capabilities` first. Registration, protocol revisions, arguments, limits and refusals: [MCP server and adapter loop](mcp.md); the operation table and both frontends: [Commands, MCP tools and skills](interfaces.md).

3. **Machine-readable artifacts.** Load these instead of crawling pages:

   | Artifact | Holds |
   | --- | --- |
   | [`agent-index.json`](index/agent-index.json) | `regen.agent-index/1`: every guide page with its track, route and source SHA-256; every operation with its command and tool; the MCP tools with their input schemas; the skills; every schema with its `$id` and SHA-256 |
   | [`agent-index.jsonl`](index/agent-index.jsonl) | The same as plain text, one entry a line: `{"kind":"page"…}`, `operation`, `tool`, `skill`, `schema`; `grep` it |
   | `regen capabilities` | `regen.capabilities/1` of the build you run: features, formats, conversions, limits, protocol revisions, operations |
   | [`crates/regen-cli/contracts/mcp/`](../../crates/regen-cli/contracts/mcp/regen-measure.schema.json) | The closed input schemas of the ten tools |

   ReGen writes both index files itself: `python3 scripts/agent_index.py write --regen /absolute/path/to/regen` collects the index and lets `regen normalize` write both files; `python3 scripts/agent_index.py check` refuses an index that no longer matches the tree.

## Boundaries

- A record describes the bytes it names. It does not establish truth, qualification, Domain Acceptance or permission to publish, sign or deploy: [Evidence and authority](evidence.md).
- A metric is a count over a named total, a development signal; there is no composite score: [What a metric establishes](metrics.md#what-a-metric-establishes).
- A refusal is the answer, not an error to route around: never stringify, default or invent a value ReGen refused ([Refusal instead of substitution](evidence.md#refusal-instead-of-substitution)).
- MCP tools write nothing; producing files, previews, sites and executable adapters are commands a person runs.
- A file that will be bound as evidence is written by a command, never retyped by a model.
- See [Qualification and testing](qualification.md#current-status) for the supported environments and the limits of each check.

## Read by task

| Task | Read first | Then |
| --- | --- | --- |
| Run `regen` from a script or tool | [CLI contract](cli.md) | [Installation and recovery](installation.md) on exit 8 |
| Reach ReGen from an agent: command, MCP tool or skill | [Commands, MCP tools and skills](interfaces.md) | [MCP server and adapter loop](mcp.md) |
| Convert, measure or trace documents as an agent | Skill [regen-convert](../../skills/regen-convert/SKILL.md) | [Transformation metrics](metrics.md) |
| Convert formats, judge a conversion | [Format profiles and providers](formats.md) | [Evidence and authority](evidence.md) |
| Convert requirements: ReqIF, Sphinx-Needs, `needs.json`, SysML v2 | [Requirements formats](formats.md#requirements-formats) | [Convert and check requirements](../requirements.md) |
| Measure a conversion: coverage, fidelity, rules exercised | [Transformation metrics](metrics.md) | [Evidence and authority](evidence.md) |
| Verify a transformation, round trip or coverage | Skill [regen-transformation-verification](../../skills/regen-transformation-verification/SKILL.md) | [Evidence and authority](evidence.md), [Assurance experiments](assurance.md) |
| Compose operations or a build plan | [Operations, plans and resources](operations.md) | [CLI contract](cli.md) |
| Embed a library crate | [Architecture and integration](architecture.md) | [Crates and interfaces](crates.md), then the package page it names |
| Choose the features of a build or a crate | [Feature sets and builds](features.md) | [CLI contract](cli.md#feature-selection) |
| Learn why ReGen refuses, replaces or records | [Design decisions and trade-offs](../decisions.md) | [Evidence and authority](evidence.md) |
| Write a compiled provider or executable adapter | Skill [regen-adapter-engineering](../../skills/regen-adapter-engineering/SKILL.md) | [Executable adapters](adapters.md), [Operations](operations.md) |
| Develop an adapter against measurements, with or without MCP | [MCP server and adapter loop](mcp.md) | [Transformation metrics](metrics.md) |
| Build a site or report in automation | Skill [regen-documentation](../../skills/regen-documentation/SKILL.md) | [CLI contract](cli.md), [Build a site](../site.md), [Build a report](../report.md) |
| Author or embed a diagram | [Diagram contract](diagrams.md) | [Draw a diagram](../diagrams.md) |
| Author a guided story or scene | [Exploration contract](exploration.md) | |
| Generate, extend or inspect documentation | [Documentation producer](documentation.md) | [Write a guide in Markdown](../documentation.md) |
| Define the terms of a guide, or mark them in another renderer | [Glossaries and term help](glossary.md) | [Glossary example](../../examples/glossary/README.md) |
| Operate or extend the logo Studio | Skill [regen-logo-studio](../../skills/regen-logo-studio/SKILL.md) | [Logo Studio example](../../examples/logo-studio/README.md) |
| State what a result proves | [Evidence and authority](evidence.md) | [Assurance experiments](assurance.md) |
| Decide whether something is qualified | [Qualification and testing](qualification.md) | [Build checks](qualification.md#build-checks) |
| Check a local product build | [Build checks](qualification.md#build-checks) | [Security policy](../../SECURITY.md) |

## Pages

One fact lives on one page; the others link to it.

### Ways in

- [Start here](README.md): choose an interface and load the page index.
- [Commands, MCP tools and skills](interfaces.md): the two frontends of one implementation, the table of operations from `regen capabilities`, records, views and refusals, what the server does not offer, the five skills, examples run both ways.
- [CLI contract](cli.md): every command with flags, defaults, feature gates and installed files; exit codes; path rules; refusal-code index.
- [MCP server and the adapter loop](mcp.md): registering `regen mcp`, its protocol revisions, its ten tools, a root, refusals and limits, one worked step, the development loop by starting point, what stops gaming.
- [Installation and recovery](installation.md): staged installation, old/new/uncertain states, journals, `regen recover`.
- [Operations, plans and resources](operations.md): exact source values, the seven operations, build plans, declarations, resource-set identity, bounded limits.

### Formats and measurement

- [Format profiles and providers](formats.md): features, profiles, per-format behaviour, conversion matrix and its refusals, writer bytes, upstream suites; the requirements formats with their resources, losses, limits and measured evidence.
- [Transformation metrics](metrics.md): `regen rules`, `regen model`, `regen measure`; measuring a supplied candidate, also for a format this build cannot read; the metric catalogue with basis, scope and checker; the metrics record, the set record, the element trace, supplied element lists and rule traces; what is unsupported; what a metric establishes.
- [Evidence and authority](evidence.md): what each record establishes; who may act.
- [Assurance experiments](assurance.md): stages, report roles, dimensions, isolation, `executable-assure`, JSON value and spelling cases.
- [Executable adapters](adapters.md): registration, worker lifecycle, frames, platform support cells, native adapter tests.

### Pages and figures

- [Documentation producer](documentation.md): Markdown profile, page selection, `docs-dev`, `inspect`, showcase component, inventories, ceilings.
- [Diagram contract](diagrams.md): `regen.diagram/1`, layouts, budgets, palette, embedding API, events, receipt.
- [Exploration contract](exploration.md): `regen.exploration/1`, events, limits.
- [Glossaries and term help](glossary.md): `regen.glossary/1`, recognition rules, the guide option, the glossary page, the build record, the term component and its modes, the Rust interface.

### Workspace

- [Architecture and integration](architecture.md): core terms, package ownership, feature closure, integration order, state and authority rules.
- [Crates and interfaces](crates.md): the workspace as a diagram with one view for each crate; what the `regen` executable links; each crate's interfaces, contracts, dependencies and tests.
- [Feature sets and builds](features.md): the named builds with their package counts; every feature of every crate and what it selects.
- [Qualification and testing](qualification.md): what 2.0.0 supports, which checks exercise those paths, and when to run them.

Package pages: [regen-core](../../crates/regen-core/README.md), [regen-formats](../../crates/regen-formats/README.md), [regen-build](../../crates/regen-build/README.md), [regen-cli](../../crates/regen-cli/README.md), [regen-state](../../crates/regen-state/README.md), [regen-host](../../crates/regen-host/README.md), [regen-render](../../crates/regen-render/README.md), [regen-dev](../../crates/regen-dev/README.md), [regen-assets](../../extensions/regen-assets/README.md), [regen-db](../../extensions/regen-db/README.md).

## Conventions

- **Status.** Rows marked *observed* describe the `regen 2.0.0` binary. Commands show how to check your build.
- **Limits** are selected ceilings. Exceeding one fails the whole operation; nothing is truncated to fit.
- **Commands** are verbatim; repository paths are relative to the repository root.
- **Cite** artifacts by SHA-256, role and profile, not by file name.
- **Report** unrun, unsupported and failed dimensions separately.
