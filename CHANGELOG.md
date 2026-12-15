# Changelog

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
- Plain CSV and JSON Lines conversions to CSV, JSON Lines or JSON stream rows to a stage. A bad final row preserves the previous output. JSON Lines allows 4,096 top-level fields per record. See [Tuning size limits](docs/workload-size.md) for parser, site and record budgets.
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
- See the [archived release notes](docs/release.md) and [2.0.0 scope and exclusions](docs/release.md#included-without-full-qualification).
