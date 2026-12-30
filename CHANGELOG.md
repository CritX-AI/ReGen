# Changelog

## 2.2.0 (unreleased)

- Added [native MathML Core](docs/documentation.md#write-mathematics) for inline and display expressions in guides. [`regen formalizations`](docs/documentation.md#include-formalizations) connects Lean theorems, Kani harnesses and agreement checks to requirements and assurance claims in a reusable guide fragment.
- Added Foundation 0.4.0 [repository records and ADD handoffs](docs/formats.md#export-repository-records). Export original file bindings or a repository brief as a table. Historical ADD bundles remain readable.
- Added [repository bubble views](docs/diagrams.md#generate-repository-overview-books) for subsystems, packages, modules and symbol details. Inspect a read, declaration, verification link or stale note and return to the previous framing with the keyboard or wheel.
- Promoted all ten deployment, IaC, and configuration-management formats (Compose, Kubernetes, Pod, NixOS OCI, Podman Quadlet, Ansible, Terraform HCL, Puppet, Chef, and Salt, enabled by default under `workload`) to first-class two-way profiles in `regen convert`, `regen normalize`, `regen roundtrip`, `regen trace`, `regen measure`, `regen rules`, `regen model`, and `--via` chains, including bidirectional `critx.workload-spec/2` exchange with JSON, YAML, and TOML.
- Added bounded AsciiDoc and plain reStructuredText conversions, CommonMark pipe tables, HTML normalization and ordered CSV exchange with SQLite and PostgreSQL dumps. TOML accepts row data under `[[records]]`.
- Added tab-separated tables (`tsv`) to the `csv` feature. TSV exchanges ordered string fields with CSV, JSON Lines, JSON and TOML. The reader preserves unquoted commas and reports field spans in the original UTF-8 bytes.
- Grouped the CritX Foundation profiles in the [supported conversions table](docs/convert.md#supported-conversions). The CLI and MCP retain the narrower readers and accept both earlier policy names. Added GSN node tables, inventory-backed citations, verification recipe projections and byte-reversible `regen edit` traces.
- Retained `regen workload` (`critx.workload-review/2`, `critx.public-workload/1`, and `critx.stack-verdict/1`) for four-tier disposition ledgers, `--allow-loss` review mode, SHA-256 image-pin and secret screening, imperative CM/IaC host-hook refusals, and [startup-wave rollout analysis](docs/orchestration.md) (`--rollout` and `--plan`) with formal `OrchestratorRollout` availability bounds.
- Added `yaml::DocumentStream` for Kubernetes (`k8s`) manifests with up to 256 documents per stream and anchors scoped to each document. The `yaml` conversion profile still reads one document. Added offline readers for GCC JSON, Open Test Reporting, and CycloneDX 1.6 to `regen map --format`. Its new coverage readers (`lcov`, `cobertura`, and `llvm-cov`) all support `--output-format critx.coverage-report/1`. Hardened the SARIF 2.1.0 reader in `regen map --mapping` to report failed analyzer invocations as errors.
- Added multi-depth diagram generation (`regen diagram --from trace|workload|rollout|repo-graph --depth summary|steps|structure|full`, plus `--diagram` on `regen workload` and `regen trace`) emitting bounded `regen.diagram/1` books across all render, image, typesetter, and topology exchange targets.
- Updated the [deployment showcase](docs/deployment.md#from-local-storage-to-postgresql) to migrate a Podman service from SQLite to PostgreSQL and check the Compose, Kubernetes and Quadlet manifests. The example compares standard and regulated HTML editions and traces six Sphinx-Needs requirements into ReqIF and a CritX CERT policy.
- Split deployment guidance into [manifest conversions](docs/deployment.md), [projection review and policy derivation](docs/deployment-audit.md) and [startup waves](docs/orchestration.md). Moved [assumptions of use](docs/assumptions.md) ahead of installation and documented intermediate representations and checked chains in [Design decisions and trade-offs](docs/decisions.md#intermediate-representations).
- Kept page scrolling active over unfocused showcase views and allowed scrolling to continue from code blocks into the surrounding panel.
- Replayed the [2.2 Lean correspondence check](docs/agents/qualification.md#lean-agreement), hardened vendored Tera 64-bit integer comparisons and `pluralize` checks, tightened measurement agreement and `/2` metric and trace schemas, and withheld implicit JUnit passes on disabled, skipped, or unexecuted cases.

## 2.1.1

### Default build and workspace

- `cargo install --locked regen-cli` now includes every [format profile](docs/formats.md) (`csv`, `markdown`, `html-convert`, `frontmatter`, `xml`, `xhtml`, `sql`, `reqif`, `rst`, `sysml`, `sysml-json`), `graph`, `diagram`, `diagram-png`, `highlight`, and `fonts` by default alongside sites, reports, guides, and `regen mcp`. Only `executable` sits outside the default build; `--no-default-features` remains the minimal 32-package JSON binary ([Feature sets](docs/features.md)).
- Retiring `regen-assets` reduced the [published crate count](docs/crates.md) from 19 to 18, with nine workspace crates and nine vendored forks. The standalone `regen-site-images` helper in `providers/site-images` remains unpublished (`publish = false`), as in 2.1.0.

### Self-hosted documentation and declarative project steps

- ReGen’s guide now builds itself through a `regen.project/2` manifest and the first-party `libraries/regen-docs` component library, producing deterministic output with both ReGen 2.1.0 and ReGen 2.1.1.
- [Qualification and testing](docs/qualification.md) renders the supported ReGen 2.1 argument from `assurance-case.json`. Integration tests check forward values, verification targets, asset digests after edits and memo invalidation. Linux CI now verifies all 22 example measurements in scratch. Only the 11 metrics files used by guide figures remain in the example library.
- `regen.project/2` adds declarative [`steps`](docs/agents/component-libraries.md#generate-inputs-in-project-order) (`gsn` and `diagram`) for `regen run` on site and guide projects, holding generated intermediates in memory before assembly without writing into source directories.
- Moved [Tuning size limits](docs/agents/workload-size.md) into the agent track while preserving `/guide/workload-size/`, retired unindexed `docs/release.md`, and tightened guide prose, agent contracts, crate READMEs, and skills for the 2.1.1 defaults.

### Template and link-checker fixes

- Tera compares signed and unsigned 64-bit integers exactly and preserves integer precision in truth tests, `odd`, `even`, integral division and remainders. Division and modulo by zero stop rendering with exit 2.
- Missing variables in `{% if var %}`, `{% if not var %}` and nested conditions that evaluate `var` stop rendering with exit 3. Use `{% if var is defined %}` to check presence or `{% if var is defined and var %}` to test an optional value.
- Site and guide link checks now resolve fragment targets under WHATWG HTML rules, exclude inert IDs inside `<template>` elements, and check `formaction` and `imagesrcset` references.
- Short-segment GSN defeat crosses clamp to the segment endpoint on segments up to 28 px instead of extending past short edges.

### Format, contract, and diagnostic alignment

- Aligned streaming CSV profile checks with buffered validation, added ReqIF `SPEC-RELATION` `LOCAL-REF` validation, and made `roundtrip` refuse packed `.reqifz` inputs consistently with `chain_packed` (exit `3`); use direct conversion to keep attachments or supply an unpacked `.reqif` file for `roundtrip`.
- Unified JSON conversion receipts across all evidence levels (`regen.conversion-receipt/2` on CLI `--json` and `regen.conversion/2` over MCP) and updated `LimitRefusal` to format limit diagnostics with the exhausted budget, observed count, ceiling, and remedy consistently across CLI, evidence, and MCP surfaces.
- Added destination and temporary-directory preflight for `regen trace` before running steps or writing companions.
- Added `lexical_grouping` disclosure (`{"active": bool, "threshold_bytes": 131072}`) in `regen-summary.json` (`regen.run-summary/2`) when inputs over 131,072 bytes group lexical trivia ([Run record contract](docs/agents/run-record.md#summary)).
- `regen measure --cases` now installs set and member records and exits `4` (`isError: true` on `regen_measure_set`) whenever a case is missing, fails to measure, or violates its `expect` predicate, while preserving requested `--detail` and `--select` views.
- Migrated format, measurement, and record contracts to `/2` schemas (`regen.adapter-rules/2`, `regen.format-model/2`, `regen.rule-trace/2`, `regen.measure-cases/2`, `regen.records-mapping/2`, `regen.requirements-loss/2`, and `regen.run-summary/2`) and added `regen.provenance.compact/2` (`urn:regen:compact-provenance:2`) as a contract schema while encoder and CLI output remain `regen.provenance.compact/1`.
- Replaced x86-64-specific Linux executable confinement with architecture-portable Linux process-group supervision (`linux-process-group-trusted/1`, supporting `linux-x86_64` and `linux-aarch64`; [Executable adapters](docs/agents/adapters.md#platform-support-cells)), switched complete ZIP staging to streaming writes, and moved the CLI, MCP, and skill test matrices in-process so two-thread workspace test execution completes in about three minutes without spawning hundreds of subprocesses.

## 2.1.0

### New workflows

- [Chain conversions](docs/convert.md#convert-through-an-intermediate-format) with `regen convert --via json` or let `--via auto` choose an advertised route. `regen_convert` accepts the same `via` string. The [support matrix](docs/convert.md#supported-conversions) shows required features; `regen capabilities` identifies each [working model and file path](docs/architecture.md#choosing-an-intermediate-representation).
- Convert [HTML fragments through XHTML](docs/convert.md#convert-markup-through-xhtml), normalize and index [Markdown with front matter](docs/convert.md#markdown-with-front-matter), or exchange [PostgreSQL and SQLite dumps](docs/formats.md#sql-dumps) offline with the preview feature `sql`. Use `--strict` to refuse SQL omissions.
- Import CSV, JSON or JSON Lines tables with `regen.records-mapping/2` and the corresponding `*-table-to-requirements` conversion. Existing `/1` record mappings keep their inverses. [Packed ReqIF](docs/requirements.md) conversions install attachments with the document; measurement and trace examine the XML member.
- [Edit from the browser](docs/edit-from-browser.md) opens a verified source range in VSCodium. The release includes the VSIX, Chromium ZIP and signed Firefox XPI. `editor-session --config` uses site source bindings; `--source` alone still takes artifact IDs. **Explore** opens element traces and coverage; measurement symbols identify basis, scope and checker.
- [Draw and exchange diagrams](docs/diagrams.md) with Mermaid and PlantUML subsets. Use `--projection topology` for connections alone, SVG or PNG (`diagram-png`) for images, and [TikZ or CeTZ](docs/diagrams.md#use-a-figure-in-a-paper) for editable figures. Linked GSN maps open individual cases.
- [Search the guide](docs/documentation.md#search-the-guide) across pages and open a highlighted passage, including in an offline build. PowerShell examples use syntax highlighting.
- SVG and PNG diagrams have a transparent canvas by default. [Set `background` to `paper`](docs/diagram-styling.md#print-or-export-a-view) in the diagram configuration for an opaque image.
- Update bookmarks from `/guide/commands/` to `/guide/reference/`. [Command reference](docs/reference.md) retains the named sections, including [agent tools](docs/reference.md#give-an-agent-the-tools).

### Breaking changes: commands and files

- `convert`, `normalize`, `measure`, `roundtrip` and `trace` deliver the product alone by default. Replace `--mode quick` with `--evidence none`, other modes and `--records` with `--evidence complete`. `summary` adds `regen-summary.json`; `complete` adds `regen-evidence.zip` instead of loose records. Reserve both names and the format record names at the top level of `--destination`, regardless of case.
- An explicit [evidence level](docs/agents/run-record.md) overrides `REGEN_EVIDENCE`, then the project setting, then `none`. Unset the variable rather than leaving it empty. Custom CLI builds need `evidence-zip` for complete records and `regen evidence`.
- `measure` installs metrics, not the converted file. Use `regen convert` or read the retained result, for example `regen evidence read out/regen-evidence.zip forward/result.toml`. `roundtrip` installs the files and comparison without stage directories. Use `--conversion` only with an [applicable inverse](docs/agents/cli.md#roundtrip).
- Give `measure` and `roundtrip` dedicated directories: success replaces **everything** inside. After `recovery_required`, run `regen recover --root ROOT --output DIR --action observe --json` before choosing a [recovery action](docs/agents/installation.md#recover-actions). `trace` prints to stdout and replaces only its own verified companion.
- For `site`, `run`, `documentation` and `docs-dev`, replace quick mode with `--evidence none` and dev or full mode with `--evidence complete`. The last two commands refuse `summary`; live source inspection needs `complete` and a private catalog. Remove `--mode` from `preview` without replacement. Keep `site.json`’s URL `mode`.
- `site` and site or guide projects keep records privately in `.regen/runs/OUTPUT/`. Remove template links to `regen-site.json` and `offline-packet.json`, including the 2.0 starter link. Read the site index from the complete ZIP, prefixing its path with the mount if set.
- The [JUnit mapping](docs/report-mapping.md#read-a-test-outcome) now infers passes with `junit_implicit_pass = "passed"`. Omit the key for earlier records. ReGen 2.0 rejects that key and the new [guide selection](docs/documentation.md#document-your-own-project) option `"missing_links": "placeholder"`.

### Builds and limits

- `regen init` writes `regen.project/2`. Existing `/1` projects run; set `"format":"regen.project/2"` before adding `evidence`, `libraries`, `shell` or `limits`. `run` and `preview` accept [component libraries](docs/agents/component-libraries.md) and repeatable `--limit` overrides.
- Navigation follows `pages` within a language. To restore alphabetical order, sort by `translation_id` (`id` in guides). Integer `order` puts numbered pages first, lowest first, with ties by `translation_id`.
- Sites support exact `files`, content-addressed assets, Sass and SCSS, optional `minify` and responsive `images` via `regen-site-images`. Preview and editor sessions skip compaction. Project defaults rise from 128 to 4,096 resources and from 64 KiB to 1 MiB per manifest.
- Rebuilds can reuse installed files. `--verify`, `summary` and `complete` read inputs and installed bytes even when Linux Btrfs identities match. Wait for the first installer after `site_build_running`. Avoid output path components starting with `.regen-stage-`, `.regen-old-` or `.regen-recovery-` in any case.
- Plain CSV and JSON Lines conversions to CSV, JSON Lines or JSON stream rows to a stage. A bad final row preserves the previous output. JSON Lines allows 4,096 top-level fields per record. See [Tuning size limits](docs/agents/workload-size.md) for parser, site and record budgets.
- In Chromium, 70 of 116 resting canvas captures differed from 2.0.0 across shared example books and standalone examples (1440 and 390 px, light and dark): 46 opened at the top left, 10 gained 44 px of height at 390 px and 14 lost the control border on the last pixel row.

### Record readers and MCP clients

- Use `--select evidence` instead of `--select modes` in `regen.capabilities/2`. Refresh `:3` input schemas for capabilities, convert, measure, measure-set and trace through `tools/list`. MCP reads `REGEN_EVIDENCE` at startup. Request `evidence` instead of `mode` or `records`; read format members from the embedded ZIP, not `select`.
- `regen.conversion/2` keeps `output` and the level. `max_result_bytes` includes the encoded companion. `regen.mcp-measure-set/1` returns every measured member or refuses the whole reply. Measurement command JSON uses `regen.measure/2`.
- Upgrade to `regen.transformation-metrics/2`, `regen.transformation-metrics-set/2`, `regen.element-trace/2` and `regen.roundtrip/2`. Read timings from `regen-timing.json`. In a successful `regen.measure/2` response, `transformation` is `completed` and `conversion` names the mode. Round-trip comparisons use `transformation.forward` and `transformation.inverse`. Read native reports from complete [record stages](docs/agents/run-record.md#measurement-trace-and-round-trip). Metrics drop `implementation` and `size.record_bytes`; `evidence` lists supplied material only. Set digests bind `/2` members.
- Site JSON replaces `site`, `destinations` and `capture_limitations` with `inventory`. In complete records, read asset bindings from `resource` inputs and `copy` outputs. Keep `selection.capacity` for archive limits; optional `selection.site_capacity` identifies the build. New records use `urn:regen:contract:common:2` and `/2` site capacities; 2.0 records remain readable.
- HTML `regen diagram --json` returns `regen.diagram-publication/1`. Read `convenience.entry`, `destinations` and `diagram`; request a build plan for provider evaluation. Hosts: replace the Up link with `button.rgd-up`, use `.rgv-icon`, `[aria-disabled="true"]` and `.rgv-minimap[data-rgv-idle]`, and follow the new [control names](docs/agents/diagrams.md#reading-controls). Custom camera bars take `controls: {ownBar: true, glyph}`.

### Rust and browser integrations

- `Archive::unpack` returns `Result<()>`; drop `unpacked.note` and choose a parent directory you control. Read `Error` fields `code`, `message` and optional `hint` separately. Authored plan unit limits must be positive, at most 1,000,000 (`common:1`) or 8,388,608 (`common:2`).
- In `ModelIdentity` and `wire::Identity`, wrap native `source`, `toolchain`, `native_provider` and `dependency_inventory` in `Some`; use `None` for absent WASM provenance. Replace `ModelHost.openObserved` and `ModelWorker.openObserved` with `open(identity, observations, options)` using the parsed identity.
- Match `Profile::SqlPg` and `Profile::SqlSqlite` even without `sql`. Use `..Default::default()` for `Context`’s new `handoff` and optional `sql` fields. Parse `/1` mappings with `Records::parse(bytes, limits)` instead of `Records` or `Set` literals; pass `/2` bytes in `Context::mapping`.
- Read moved `Destination` values with `.pointer()` and construct them with `.into()`. Use `node.tag.as_deref()` for boxed YAML tags, `junit_implicit_pass: None` for previous `Report` behavior and `html_conversion::PlainValidation` for plain HTML checks. Iterate `REQUIREMENTS_MODES` and `icons::ALL` rather than fixing array sizes.
- Collected CSV and JSON Lines outputs report `Tree`. Stage `csv::convert_stream` and `jsonl::convert_stream` writes if partial output on error is unacceptable. Read `ViewColors` from the compiled palette.
- `Site` holds `products` and `members`; use `site::inspect` for `report`. Call `Generation::mode()`. For records, use `plan_outputs_with` and `render_with` with `Generation::full(&limits)`. Accept `render_to` callbacks only after success.
- Include `files`, `asset_addresses`, `minify` and `images` in `site::Config`. Pass `site::Copies` to copied-output APIs. Read `InstalledCopy::binding()`, call `CopyStage::verify_all()?` before reuse and pass mutable receipts to `witness_inventory` in installed then generated order. Handle `InstallPoint::BeforeNewRename`.

## 2.0.0

- Install `regen-cli` with Cargo or cargo-binstall. Full archives cover Linux x86_64, Windows x64 and Apple silicon; the `linux/amd64` container includes the Linux executable.
- Convert JSON, YAML, TOML and JSON Lines, check declared inverses and inspect coverage, losses and element traces. Optional features add CSV, markup, requirements formats and [report mappings](docs/report-mapping.md).
- Build sites, reports, Markdown guides and offline diagrams. The default MCP server includes ten tools, including `regen_source_index`.
- Initial 2.0.0 release; see [Qualification and testing](docs/qualification.md) for the current verification scope.
