<!-- SPDX-License-Identifier: Apache-2.0 -->
# Architecture and integration

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Getting started: installing ReGen](../start.md).

To embed a conversion, decide who captures the input, who evaluates the plan and who installs the result. For example, `regen-formats` can compare two supplied documents without installing anything. For a plan that replaces a directory, use the evaluator and installer in `regen-build`.

## Core terms

ReGen works offline. The host supplies the exact bytes for each operation; providers do not search ancestor directories, discover network resources or implicitly read the filesystem. Evaluation produces a result for the host to [install or recover](installation.md).

| Term | Definition | Consequence |
| --- | --- | --- |
| Artifact | Invocation-local identity, role, media type, profile, exact length, SHA-256 | A filename is a host locator, not evidence that bytes match |
| Original, parsed view, derived artifact | Three identities | Keep original bytes alive while borrowing source views |
| Exact value | Large integers, signed zero, absent, `null`, `false` and empty collections stay distinct | No universal value representation |
| Resource set | Explicit closure of templates, schemas, configuration and other prerequisites | A schema ID is not permission to fetch it; an undeclared include is a missing dependency |
| Host | Captures and binds the selected bytes | Pure providers see only supplied handles |

## Packages and owning layers

The checkout pins Rust **1.100.1** and uses edition **2024**. Dependencies point toward shared contracts, never back toward an application.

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

The consumer owns authentication, the business model and execution authority. ReGen embeds its schemas and profile catalog, so runtime lookup needs neither a checkout nor a network connection. See [Crates and interfaces](crates.md) for each package's contracts and tests.

### Feature closure

Use the [crate dependency table](crates.md) for an embedded build and the [CLI feature list](features.md#the-regen-executable) for an executable. Workspace dependencies use `default-features = false`. When selected directly, `regen-state` defaults to `builtin-model-wasm`.

| Need | Select |
| --- | --- |
| JSON/text pipeline | `regen-core`, `regen-build` with `json`, the JSON format route |
| Opaque compiled provider | `regen-build` without JSON |
| YAML, TOML, JSONL, Markdown/frontmatter, HTML/Tera, site, assets, graph, store, watch, HTTP, executable transport | Each only when needed |

`regen-build --no-default-features` does not depend on `regen-formats`. JSON carries control and report metadata; the operation chooses the payload's [intermediate representation](../intermediate-representations.md). The CLI enables `json` and registers JSON providers in the same registry as compiled providers for opaque or custom data.

Cargo features are additive: `default-features = false` on one edge cannot cancel another edge's selection. Check the combined selection against [Feature sets and builds](features.md).

## Integration order

Start with an ordinary command (`select`, `extract-text`, `normalize`, `render`, `site`). Use an expert plan when you need explicit declarations, several provider stages, independent policies or retained installation receipts. Both paths use the same registry and installer.

1. Authorize a controlled root and a dedicated output directory. Keep source, valuable files and private configuration out of replaceable output.
2. Capture exact inputs, configuration and resources, including every template, schema and adapter runtime member. A file that changes during capture is refused (`changed_source`, exit 2). Register only selected providers.
3. Select finite control, input/resource, stream/output/report, memory, spool, count, nesting and time bounds. Bootstrap maxima are ceilings, not measured capacity.
4. Predeclare all outputs and the intended comparison/oracle relation. Retain the complete original population, including failed or unsupported rows.
5. Accept the complete staged result and install it through the native host. Read the installation outcome separately: old, new, unchanged or uncertain.

Incremental builds use the same evaluator and installer: an explicit memo replays a node's stored outputs through its own sink and checks, and an install whose output already holds the accepted tree is `unchanged` and writes nothing ([incremental evaluation](operations.md#incremental-evaluation)).

| Assumption | Limit |
| --- | --- |
| [RG-AoU-4](../assumptions.md#ID-RG-AoU-4): selected providers | Compiled providers share the host process and privileges. [RG-AoU-5](../assumptions.md#ID-RG-AoU-5) applies to reuse. |
| [RG-AoU-3](../assumptions.md#ID-RG-AoU-3): exclusive root custody | Component checks cannot prevent another writer from replacing a directory during installation. |
| Native isolation | Record its target-specific mechanisms and limits: [executable adapters](adapters.md) |

### Need to owner

Use the task to identify the interface, then check what you must preserve when passing its result to the next layer.

| Need | Owner | Preserve |
| --- | --- | --- |
| Borrow exact source values | [Formats](formats.md), `regen-formats` | Exact lexemes, occurrences, null/false/missing, selected normalization losses |
| Select a conversion path | [`regen_formats::route::Route`](../../crates/regen-formats/src/route.rs), [adapter decision rules](adapters.md#choose-an-intermediate-representation) | Match mode and profiles; distinguish the file path from the buffers an inline caller retains |
| Evaluate compiled providers | `regen-build`, [operations](operations.md) | Explicit resource/provider/validator closure, bounds, evidence |
| Register an executable adapter | [Adapters](adapters.md) | Explicit descriptor/registration, framed transport, qualified native effect support; not a plugin search |
| Check an independent preservation relation | [Assurance](assurance.md), `regen_build::assurance::evaluate_bound` | Reconstruction, semantic equivalence, domain oracle and authority stay distinct |
| Reuse document/site rendering | `regen-render`, `regen_render::site::{plan_outputs,render}` | Explicit templates/resources, complete native product inventory |
| Watch or couple a browser view | `regen-dev` | Last-good generations, bounded loopback transport, stop/recovery; not remote hosting |
| Share a pure native/WASM model | `regen-state` | Exact model/schema/ABI identity; written conformance is not observed parity |
| Persist native current state | `regen-host` | Expected Head, original request, custody/transaction, same-request reconciliation |
| Admit assets or typed DB artifacts | `regen-assets`, `regen-db` | Original native references, policies, codec/capture/verification semantics |
| Build an offline manual/API/source bundle | [Documentation producer](documentation.md) | Workspace package APIs, exact sources, notices, separate native and final inventories |

In the complete documentation bundle, open **Package API reference** and follow a package to its module, item and rustdoc source. For example, open `assurance` in `regen_build` for `evaluate_bound`, or `site` in `regen_render` for `plan_outputs` and `render`. Private items in all-feature docs explain the architecture; they carry no stability promise and do not describe a minimal binary.

## State and authority

| Rule | Detail |
| --- | --- |
| Deterministic model logic | `regen-state` validates, reduces and projects without committing state |
| Current-state transactions, backend custody | `regen-host` |
| Reading preferences, drafts | Separate from authored model state |
| Bindings | Full expected Heads, model/schema identities, snapshot revisions, request identities. A stale preview is not a fresh mutation admission |
| Model admission | Pins exact supplied schema identities before provider execution |
| Rejected model commands | Expose no proposed domain outputs. Retained rejection reports bind the original state/snapshot without semantic change or invalidations |
| Memory | Registry and direct native/WASM model paths admit selected report and allocation-peak memory bounds |
| External execution owner | Integrate through explicit engine observations/intents. ReGen acquires no durable scheduler, replays no effects, accepts no domain outcomes, authorizes no actions because an adapter returned a successful report |
| Rendering, source navigation | A click never becomes write authority |

`regen-state`'s authored native/browser conformance runners are not observed parity or platform qualification evidence.

### Private paths and source lineage

- [Edit from the browser](../edit-from-browser.md) uses a private catalog and an explicitly attached editor. The paired browser sends the origin, path, page and DOM identities and selected node to the editor on loopback. The editor checks the private reports and authorized workspace roots. The browser never needs the catalog or report URLs.
- Source navigation that claims original spans retains exact text copies.
- An adapter that knows only "whole document produced this fragment" discloses that lineage; it never manufactures field-level coordinates.
- Served trees hold no personal source paths, source-session catalogs, credentials or user profile information.

## Documents, sites and assemblies

The guide selection names each page, its address and the build features its examples use. A `regen-showcase` fence renders a measured chain from records kept with the examples. The release archives and image contain the full build.

A serving mount may differ from the canonical site identity. An external static inventory declares metadata; check the installed bytes separately. The [documentation producer](documentation.md) inventories the assembled tree and checks its links. The native site report still covers only the native products, excluding rustdoc.

### Deployment assumptions to revisit

- Pinned toolchain, locked public dependency cache and selected native tools are already installed; offline generation installs nothing.
- The caller controls source and output-parent custody during generation.
- A static assembly's canonical identity does not imply a running service; local file links and hosted routes need their own observations.
- CSS/HTML resource custody does not prove visual readiness, script behavior, font decoding, accessibility or browser security.
- Release claims need native foreign-platform results and released dependency/registry closure; local source builds are not publication.
- Apache-2.0 terms and third-party notices stay distinct; a generated inventory is not a legal clearance decision: [Licenses](../license.md).

## Related examples

- [Logo Studio](../../examples/logo-studio/README.md): Rust/WASM graphical-authoring workbench (shape, palette, role placement, contextual SVGs, dependency-bound snapshots, explicit JSON/SVG exports). Presentation tailoring never changes authored state. Its assembler accepts a separately selected brand pack; the guide's package-local Mineral/R1/font capture is not an automatic Studio brand import. The authenticated TwoChannel consumer is a separate example. Local skill: [`regen-logo-studio`](../../examples/logo-studio/skills/regen-logo-studio/SKILL.md).
- [Transformation library](../../examples/transformations/README.md): curated chains, conversions, documents/sites and graphs run against a selected real binary.
- [Build-report example](../../examples/build-report/README.md): reuse the report starter's graph reader and table to compare routes in a bilingual site.
