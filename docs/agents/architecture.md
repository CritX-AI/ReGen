<!-- SPDX-License-Identifier: Apache-2.0 -->
# Architecture and integration

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Install ReGen and convert a file](../start.md).

**Use this page to:** choose the owning package, the smallest feature closure and the integration order for a consumer.

## Core terms

| Term | Definition | Consequence |
| --- | --- | --- |
| Artifact | Invocation-local identity, role, media type, profile, exact length, SHA-256 | A filename is a host locator, not evidence that bytes match |
| Original, parsed view, derived artifact | Three identities | Keep original bytes alive while borrowing source views |
| Exact value | Large integers, signed zero, absent, `null`, `false` and empty collections stay distinct | No universal value representation |
| Resource set | Explicit closure of templates, schemas, configuration and other prerequisites | A schema ID is not permission to fetch it; an undeclared include is a missing dependency |
| Host | Captures and binds the selected bytes | Pure providers see only supplied handles |

ReGen is an offline artifact pipeline: no implicit filesystem, no ancestor search, no network discovery. Evaluation and installation are separate: see [installation and recovery](installation.md).

## Packages and owning layers

Rust **1.100.0**, edition **2024**. Dependencies point toward shared contracts, never back toward an application.

| Package | Owns | Does not own |
| --- | --- | --- |
| [`regen-core`](../../crates/regen-core/README.md) | Raw-byte SHA-256 identities, frozen borrowed declarations, owning backing storage, bounded readers/writers/sinks, source coordinates, graphs, the embedded common schema and profile catalog | Filesystem discovery, an execution service |
| [`regen-formats`](../../crates/regen-formats/README.md) | Source-bound JSON, JSON Lines, YAML, TOML, front matter, CSV, CommonMark and HTML, XML and XHTML, and requirements formats operations by explicit feature; exact typed comparison; normalization; selectable provider/extractor/comparator entrypoints | Site trees, database connections |
| [`regen-build`](../../crates/regen-build/README.md) | Parser-independent provider registry/DAG, staged inventories, byte-bound assurance experiments, explicit-root installation/recovery. Features: `json` (baseline transforms), `executable` (local process registration/transport) | A durable scheduler, implicit provider installation |
| [`regen-cli`](../../crates/regen-cli/README.md) | Executable **`regen`**: feature selection and composition of the commands in the [CLI contract](cli.md) | New library semantics |
| [`regen-state`](../../crates/regen-state/README.md) | Pure reducer/validator/projector, byte-observed external model identity admission, import-free native/WASM model ABI, distinct revision/snapshot invalidation controls | Authentication, a database, effects, stores |
| [`regen-host`](../../crates/regen-host/README.md) | Explicit filesystem custody, bounded stores, native model reads, expected-head transactions | Domain decisions, effect scheduling |
| [`regen-render`](../../crates/regen-render/README.md) | Feature-selected HTML, Tera, site routes/composition, graph presentation, source navigation, inert rendering | Persistence, an HTTP service, external static copying |
| [`regen-dev`](../../crates/regen-dev/README.md) | Source navigation, watch/build coordination, native model transport, browser/editor glue | A second model implementation in JavaScript |
| [`regen-assets`](../../extensions/regen-assets/README.md) | External asset-provider registration, control-CSS admission | Being a dependency of the minimal JSON pipeline |
| [`regen-db`](../../extensions/regen-db/README.md) | Database-provider adapter, typed transfer boundaries | A generic row JSON IR |

- Interfaces, contracts, dependencies and tests of each package: [Crates and interfaces](crates.md).
- Libraries have no default features and no mandatory data parser, site/template engine, HTTP client, SQL engine, WASM runtime, minifier, identity service or executor. One exception in the manifests: `regen-state` defaults to `builtin-model-wasm`, which compiles only on `wasm32`; workspace dependents take every crate with `default-features = false`.
- `regen-build --no-default-features` does not depend on `regen-formats`. Control/report metadata is JSON; there is no mandatory JSON data IR.
- The CLI enables `json` and registers JSON through the provider registry that compiled opaque/custom providers use.
- Runtime use reads no private files, parent checkout or network: schema and profile catalog are embedded.
- Authentication, business model and execution authority stay with the consumer.
- The binary is `regen`.

## Feature closure

| Need | Select |
| --- | --- |
| JSON/text pipeline | `regen-core`, `regen-build` with `json`, the JSON format route |
| Opaque compiled provider | `regen-build` without JSON |
| YAML, TOML, JSONL, Markdown/frontmatter, HTML/Tera, site, assets, graph, store, watch, HTTP, executable transport | Each only when needed |

Cargo features are additive: a `default-features = false` edge cannot cancel another edge's selection. Every feature of every crate, with the named builds: [Feature sets and builds](features.md).

Start with an ordinary command (`select`, `extract-text`, `normalize`, `render`, `site`). Move to an expert plan for explicit declarations, several provider stages, independent policies or retained installation receipts. Use the existing registry and installer; never build another to bypass them.

## Integration order

1. Authorize a controlled root and a dedicated output directory. Keep source, valuable files and private configuration out of replaceable output.
2. Capture exact inputs, configuration and resources, including every template, schema and adapter runtime member. A file that changes during capture is refused (`changed_source`, exit 2). Register only selected providers.
3. Select finite control, input/resource, stream/output/report, memory, spool, count, nesting and time bounds. Bootstrap maxima are ceilings, not measured capacity.
4. Predeclare all outputs and the intended comparison/oracle relation. Retain the complete original population, including failed or unsupported rows.
5. Accept the complete staged result, install through the native host, interpret its old/new/unchanged/uncertain observation separately.

Incremental builds use the same evaluator and installer: an explicit memo replays a node's stored outputs through its own sink and checks, and an install whose output already holds the accepted tree is `unchanged` and writes nothing ([incremental evaluation](operations.md#incremental-evaluation)).

| Assumption | Limit |
| --- | --- |
| Pure compiled code | Shares host process and privileges; not a sandbox |
| Host component checks | Do not exclude hostile concurrent ancestor replacement; exclusive root custody is a use assumption |
| Native isolation | Record its target-specific mechanisms and limits: [executable adapters](adapters.md) |

## Need to owner

| Need | Owner | Preserve |
| --- | --- | --- |
| Borrow exact source values | [Formats](formats.md), `regen-formats` | Exact lexemes, occurrences, null/false/missing, selected normalization losses |
| Evaluate compiled providers | `regen-build`, [operations](operations.md) | Explicit resource/provider/validator closure, bounds, evidence |
| Register an executable adapter | [Adapters](adapters.md) | Explicit descriptor/registration, framed transport, qualified native effect support; not a plugin search |
| Check an independent preservation relation | [Assurance](assurance.md), `regen_build::assurance::evaluate_bound` | Reconstruction, semantic equivalence, domain oracle and authority stay distinct |
| Reuse document/site rendering | `regen-render`, `regen_render::site::{plan_outputs,render}` | Explicit templates/resources, complete native product inventory |
| Watch or couple a browser view | `regen-dev` | Last-good generations, bounded loopback transport, stop/recovery; not remote hosting |
| Share a pure native/WASM model | `regen-state` | Exact model/schema/ABI identity; written conformance is not observed parity |
| Persist native current state | `regen-host` | Expected Head, original request, custody/transaction, same-request reconciliation |
| Admit assets or typed DB artifacts | `regen-assets`, `regen-db` | Original native references, policies, codec/capture/verification semantics |
| Build an offline manual/API/source bundle | [Documentation producer](documentation.md) | All ten package APIs, exact sources, notices, separate native/final inventories |

The guide selection names each page, its address and the build features its examples use. A `regen-showcase` fence renders a measured chain from records kept with the examples. The release archives and image contain the full build.

In the complete documentation bundle, **Package API reference** links every package: `regen_build` → `assurance` → `evaluate_bound`, or `regen_render` → `site` → `plan_outputs`/`render`, then rustdoc's source reader. Private items in all-feature docs explain architecture; they are neither a stability promise nor the feature set of a minimal binary.

## State and authority

| Rule | Detail |
| --- | --- |
| Deterministic model logic | `regen-state`'s pure seam |
| Current-state transactions, backend custody | `regen-host` |
| Reading preferences, drafts | Separate from authored model state |
| Bindings | Full expected Heads, model/schema identities, snapshot revisions, request identities. A stale preview is not a fresh mutation admission |
| Model admission | Pins exact supplied schema identities before provider execution |
| Rejected model commands | Expose no proposed domain outputs. Retained rejection reports bind the original state/snapshot without semantic change or invalidations |
| Memory | Registry and direct native/WASM model paths admit selected report and allocation-peak memory bounds |
| External execution owner | Integrate through explicit engine observations/intents. ReGen acquires no durable scheduler, replays no effects, accepts no domain outcomes, authorizes no actions because an adapter returned a successful report |
| Rendering, source navigation | A click never becomes write authority |

`regen-state`'s authored native/browser conformance runners are not observed parity or platform qualification evidence.

## Private paths and source lineage

- Public identities and reports are not private source-session locator catalogs. Give an editor its catalog separately, under explicit root authority.
- Source navigation that claims original spans retains exact text copies.
- An adapter that knows only "whole document produced this fragment" discloses that lineage; it never manufactures field-level coordinates.
- Served trees hold no personal source paths, source-session catalogs, credentials or user profile information.

## Documents, sites and assemblies

- A serving mount may differ from canonical site identity.
- An external static inventory declares metadata; it is not observed copying or installation.
- The assembly's combined inventory and link checks do not enlarge the native site report's scope and do not make rustdoc a native renderer product: see [documentation producer](documentation.md).

## Deployment assumptions to revisit

- Pinned toolchain, locked public dependency cache and selected native tools are already installed; offline generation installs nothing.
- The caller controls source and output-parent custody during generation.
- A static assembly's canonical identity does not imply a running service; local file links and hosted routes need their own observations.
- CSS/HTML resource custody does not prove visual readiness, script behavior, font decoding, accessibility or browser security.
- Release claims need native foreign-platform results and released dependency/registry closure; local source builds are not publication.
- Apache-2.0 terms and third-party notices stay distinct; a generated inventory is not a legal clearance decision: [Licenses](../license.md).

## Related examples

- [Logo Studio](../../examples/logo-studio/README.md): Rust/WASM graphical-authoring workbench (shape, palette, role placement, contextual SVGs, dependency-bound snapshots, explicit JSON/SVG exports). Presentation tailoring never changes authored state. Its assembler accepts a separately selected brand pack; the guide's package-local Mineral/R1/font capture is not an automatic Studio brand import. The authenticated TwoChannel consumer is a separate example. Skill: [regen-logo-studio](../../skills/regen-logo-studio/SKILL.md).
- [Transformation library](../../examples/transformations/README.md): curated chains, conversions, documents/sites and graphs run against a selected real binary.
- [Build-report example](../../examples/build-report/README.md): shared Tera macros/includes, inline dependency diagram, evidence ledger; public data is synthetic.
