<!-- SPDX-License-Identifier: Apache-2.0 -->
# Documentation producer

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Install ReGen and convert a file](../start.md).

**Use this page to:** generate, inspect or integrate the native documentation assembly; look up its showcase component, adapter profile, services, inventories and ceilings.

## Scope

- The documentation profile produces this source-selected manual; it is not a general Markdown website generator.
- Reading generated pages needs no local installation.
- Shortest commands: [Write a guide in Markdown](../documentation.md).

## Observations and boundaries

Record-specific boundaries sit with the record. General rules (showcase checks, `render-coverage`, `LINKS.json`, `regen inspect`, site reports): [Evidence and authority](evidence.md).

## Static artifact component

`regen_render::showcase::render_fragment(source, scope, limits, cancel)` accepts closed `regen.static-showcase/1` input ([schema](../../crates/regen-render/contracts/static-showcase.schema.json)) from a downstream producer.

- Root: `title`, `summary`, `notes`, `artifacts` (at most 32 retained records), `relations` (at most twelve).
- Artifact: `id`, `label`, `media_type`, `sha256`; `role` (`input`, `output`, `configuration`, `trace`, `evidence`, `reconstruction` or `source`); `content` (exact UTF-8 bytes, inline; native rendering checks them against `sha256`); optional `href` (host-admitted relative download link).
- External form (presentation manifest): `bytes` (byte count) and a local `href` replace `content`. The component neither reads external content nor verifies the host's capture.
- Relation: `from`, `to`, verb `label`, optional `check` (one typed check the producer computed). Relations sharing a target and a label are one transformation with several inputs and at most one check; without `check` it is stated as not checked.
- Check: `outcome` (`held`, `refused` or `failed`), `title`, `summary`; optional `evidence`, `facts`, `measure` (`covered`, `total`, `unit`), `reversible` (`bytes`, `values` or `none`), `parts` (`carried` or `omitted`, each with a `detail`).
- Output: one result line per checked transformation (claim, outcome, measure, reversibility in words) and one native figure of every related artifact; other records stay inspectable.
- A source beyond the selected native control and output bounds refuses; no record is dropped.
- Figure: up to three native arrangements, no camera (layers left to right, layers top down, one indented column); the frame width picks the widest whose names and verbs render at 11.5 pixels or more.
- Runs: orthogonal, at most two bends, each carrying verb, outcome, `covered/total` and reversibility mark just before its target. Marks: Carbon icons from `regen_render::icons`.
- `showcase/component.css`, `showcase/component.js` (public constants `COMPONENT_CSS`, `COMPONENT_JS`): capture once per page, after the diagram stylesheet supplying the shared `--rgd-*` colors.
- Controller: matches its own native presentation ids and resolves their captured artifact-id bindings; event payloads are never selectors, URLs or commands.
- Layout: the default `auto` pairs the heading and results at a showcase width of 46rem or more. In a narrower box, the tally stays with the heading and the rows follow the drawing. Set `data-rgs-layout="stack"` on the host to keep that reading order at every width. Layout belongs to the host, not the retained manifest.
- Within `.rgs-layout`, a host stylesheet can target `[data-rgs-part]` by name: `header`, `results`, `drawing`, `key`, `tools`, `levels`. Parts without content can be absent. Style the parts rather than reordering them: document order is reading and keyboard order. The drawing slot holds the lineage or its selected detail; the key and controls follow outside it.
- **Enter full screen** expands the reader with its current selection and controls. Escape or **Exit full screen** returns focus to that control. Diagram books, explorations and coverage explorers offer the same action inside their frames.
- **Trace raw bytes**: lists all retained artifacts; selecting one opens its record: facts, every part with its detail, evidence, exact content.
- `explore` (optional root member; `trace`, `metrics`: ids of retained artifacts with inline content): names a `regen.element-trace/1` and a `regen.transformation-metrics/1` record or set. **Explore coverage** opens the [coverage explorer](../../crates/regen-render/README.md#coverage-explorer) on those records. “Coverage records” follows the figure with a statement of the listing, the totals of each transformation, and closed disclosures for the paths and for each transformation's metrics. Without `explore` none of this is written.
- Review questions group recorded step outcomes, ended links and their handling rules, bidirectional paths, differences and comparisons, and exercised rules. **Element trace** connects listed cells across artifacts; the find field offers starting points by file. The path runs downward in a narrow frame. Select **Details** to open its path below the board. Declared ends of the measured source and units outside it have separate sections. Bars share a scale only within one step and one unit. Counts of listed links are not rule applications. **Chain overview** opens on the comparison for one step and on the unfolded chain for several. Choose Up for the parent or select an enclosing frame or a name in the path. Enclosing levels lists the folded names in a narrow path. An ending value stays on its last page beside the outcome and its recorded rule or reason. Press a joint for a step comparison, or a file to browse its containers. Arrows visit entries, Enter opens one, Shift with left or right follows it, Backspace steps out, and Home returns to the opening overview; **Text view** keeps the selected groups in reading order.
- The explorer opens on a fitted **Chain overview**; an element address opens its trace. Focus a question icon for its brief answer. **More tools** holds the tools that do not fit beside the questions on any board. Step badges filter the boards, except that a trace keeps its path and marks the selected step. A key entry highlights an outcome without navigating. **Details** opens the long record. In a short frame pressed icons clear the active step, highlight and selection; **More tools** opens their full rows.
- Without JavaScript the stack reads as a static article with all levels and retained records. The key stays with the drawing in full screen.
- HTML outputs also get a native text-only reading projection (existing inert HTML renderer) with own source binding, provenance and complete loss records; downloads keep the original generated HTML.

### Hosting the explorer

Size the scene root to the host figure. Render `Scene::embedded` and the
`explorer::ENTRY` button inside it. A nonempty `data-rgx-return` sets the
return button's visible and accessible name at every width; omit it for the
close icon.

```html
<figure style="height: 26rem">
  <div class="regen-showcase" id="chain" data-regen-showcase style="height: 100%; margin: 0"
       data-rgx-address="host" data-rgx-return="Back to the chain">
    <!-- Scene::embedded and explorer::ENTRY -->
  </div>
</figure>
```

A part is stable for its scene. Hosts can store it as an opaque string and pass it back unchanged.
`''` opens the unfiltered overview. `step:<id>` selects a step, `step:<id>:<rule index>` its rule,
and `step:<id>:outcome:<section>:<state>` selects a spine outcome and opens Details. `file:<id>` opens a file,
`container:<id>` opens a container, and `element:<id>` selects a member there, with its recorded ending if it has one.
A bare element ID opens its trace instead; `view ` distinguishes a place that matches a bare ID.
`question:<key>` opens `account`, `omitted`, `difference`, `rules`, `trace` or `find`. A following `|<place>` restores a recorded selection; a board inspection without its own address reopens the question, including the element on a trace.
Trace and find need element records. `card:<selection>|<page>` keeps a page open with a different card or no card.
`filter:<id>` restores a step filter, optionally followed by `|` and the place within it; an empty filter ID means all steps.
A part that names nothing in the scene shows the overview; the part last reported by `rgx-change` is always the part shown.

- Set the attributes before mounting. Roots present at script startup mount
  automatically. `window.regenExplorer.mount(root)` mounts just that root.
  After removing and reinserting a root, mount it again to restore the entry.
- `root.rgxExplorer.open(part)` opens or navigates. Omit `part` to resume.
  `close()` returns focus; `unmount()` closes, hides the entry and releases
  listeners, observers and the route.
- Listen on the root for `rgx-open`, then `rgx-change` for the initial part.
  Each different addressed part emits `rgx-change`; `rgx-close` reports the
  last part after closing. All three bubble and carry `{part}` in `event.detail`.
- By default, the explorer replaces the fragment with
  `#<root id>~explore[~<encoded part>]`. While mounted, it follows arrivals,
  Back, Forward and reload, and closes when the page moves to another fragment. On a page where the host routes any explorer, give every root `data-rgx-address="host"`. With `data-rgx-address="host"` it never reads or
  writes the address. The host calls `open(part)` or `close()` from its route.
- Leave Escape to the explorer. It exits full screen first, steps out of a
  tool, container, pose or question drill-down, then closes at the top level.
  Only unused Escapes bubble. A viewport-sized explorer supplies modal
  semantics, contains focus and makes its surroundings inert.
- Use this interface rather than inspecting, observing or styling the dialog
  or its contents. **Explore coverage** opens the comparison in a one-step scene and resumes the reader’s place in a longer chain. `open('')` returns either to its opening overview; its part is `''`.
  `root.rgxExplorer.camera.homed` is false during a held look-around and true
  after recentring.

## Closed producer

- A `regen-showcase` fence selects `document-engine`, `supplier-export`, `specification-to-model`, `csv-round-trip`, `xml-round-trip`, `markdown-round-trip`, `mapped-findings` or `specification-import` by its `producer` member and may set `"layout":"auto"` or `"layout":"stack"`. Markdown cannot choose executables, native commands, extra paths or roots.
- The Clippy import joins mapped fields to the source index by exact report byte range. Its share counts indexed report elements that supply a field, including the completion marker. The specification import counts declared and undeclared fields without assigning source positions. Neither import declares an inverse.
- The five conversion chains read retained records: the [requirements projects](../../examples/transformations/inputs/requirements/projects/produce.py), the [CSV table](../../examples/transformations/showcases/csv/showcase.json), the [XML tree](../../examples/transformations/showcases/xml/showcase.json) and the [HTML fragment](../../examples/transformations/showcases/html/showcase.json). Each share counts carried typed values. A held row requires a reconciled source inventory, a named policy for every trace end, no undeclared kind pairs and no failed inverse check. The inverse mark reports the measured grade, or one-way for a conversion without an inverse. Each download must match the byte count and digest in `showcase.json`. The host supplies `showcase-trace.json` separately to `render_fragment_with_trace`; the component checks its binding and embeds the complete explorer without repeating the raw trace in the page.

`document-engine` computes its case during the guide build:

- Inputs: fixed maintained files under `examples/documentation/showcase/` and the null example under `examples/transformations/inputs/`, captured through the adapter's authorized source root.
- Runs `format_cli`'s actual provider and evaluator path and the `regen roundtrip` comparison.
- The three stage reports retain the exact build plan, configuration and control artifacts, generated inventory, loss dispositions and provenance. They reference one retained `shared-schemas` record by digest and JSON pointer; original schema bytes and metadata stay inspectable there.
- Report: `regen_render::template::render` with an explicit template, include and policy closure; source observations retained.
- Producer and renderer sources are inspectable. A per-generation cache reuses the computed case across pages.
- Every artifact is static: editing inputs requires a new native generation.

## Stage checks

The default guide's home page shows the closed producer's case: JSON-to-TOML conversion, actual JSON reconstruction, the selected comparison and a reusable HTML report, with exact downloads and native trace records. Every transformation carries a check computed in that run.

- Format: the input is first written by the JSON format's own writer (the opt-in `regen roundtrip --preformat native` step); original bytes stay retained as `input`.
- The whole case is measured once into a metrics set and an element trace ([transformation metrics](metrics.md)). Each step's `measure` and sentence are read from its record, so the result lines, the lineage and the explorer state the same counts. Rows count scalar values (*observed* in one `docs-dev` generation: Format, Convert and Reconstruct `12 of 12 values`, Render `11 of 12`).
- Format, Convert, Reconstruct: carried values come from each step's own dispositions; value, place and spelling are recomputed from the artifacts. Coverage cannot decide reversibility; Compare does. Convert restates the Compare grade.
- Reconstruct: conversions into JSON use the same writer, so equal values give the formatted input's bytes. Graded by converting its output again and comparing the TOML bytes.
- Compare, against the formatted input: byte identity, then the selected JSON relation. `reversible`: `bytes` (identity holds), `values` (the relation holds) or `none`. The same two results against the original bytes are kept as facts.
- Render: coverage from template observations; a scalar value is carried when an output expression that read it wrote report bytes.

`render-coverage` record, format `regen.documentation-render-coverage/1`:

- Every scalar value by JSON pointer with source span, report byte ranges and the writing template occurrence, or an absence reason: `not_referenced`, `read_not_written`, `container_only`.
- Each range is read back as HTML text and compared with the value; the report counts as reversible only when every value passes.
- The example input has one value the templates do not read: exactly one omission, shown beside the null refusal.

## Producer artifacts

Planned under `guide/assets/showcase/document-engine/`, in the native site inventory, which binds the retained asset bytes.

- `manifest.json` (`regen.static-showcase/1`): the component input, bound before page-relative download routing; inline `content`, or external `bytes` with a local `href`. Links resolve beside it; one native routing helper derives guide, nested-page and root links.
- `adapter.json`: manifest digest and closed producer selection.
- Inline: small inputs, converted and reconstructed representations, checks, the generated report, and the two measurement records as evidence artifacts: `metrics` (`regen.transformation-metrics-set/1`) and `element-trace` (`regen.element-trace/1`), named by the manifest's `explore` member.
- Captured assets: complete trace records and the shared schema bundle. Panels show exact digests, byte counts and download links; no shortened text stands in for an original; nothing is fetched in the background.
- Assembly root `index.html`: a native site product over the same computed case and a maintained landing template; its static-inventory declaration is bound to the actual guide products. Its reports and exact inputs: `native-inputs/landing/`.
- Production keeps source, archive and available API links; `docs-dev` uses the same landing producer without claiming absent API archives.
- Mounts: the host gives each `guide/<destination>` serving occurrence a mounted artifact identity; `native-inputs/landing/guide-mounts.json` retains that binding and the original native guide binding (unchanged bytes, digest, media type, profile). A host mounting relation, not another transformation or a native copy.
- The root static inventory uses mounted identities, so unmounted `index.html`, report and sitemap identities cannot collide with root outputs.

## Component fences

- `regen-diagram`: a complete `regen.diagram/1` book ([contract](diagrams.md)).
- `regen-exploration`: a `regen.exploration/1` document ([contract](exploration.md#documentation-fence)).
- `regen-showcase`: the [closed producer](#closed-producer) and its optional layout.
- Other fence languages remain ordinary escaped code.
- Budget: at most sixteen diagram and exploration fences per page in total. A malformed or over-budget component fails generation; no fallback to a code sample.
- Components (renderer-owned SVG and semantic HTML) are generated before native site planning; the enclosing original Markdown bytes stay the source. Authored raw HTML is not trusted markup.
- Shell resources, captured once: one viewport resource pair plus each component's stylesheet and controller, beside the shell's CritX.AI 2026 tokens, local IBM Plex Sans, the shared token palette `regen-syntax.css` and `regen-fonts.css`, which loads the Terminess subset (`regen_render::fonts`) from `assets/fonts/<sha256>/` or, with `--font-base-url`, from a caller-selected content-addressed HTTPS directory. The library's `SHARED_BASE` is an `example.org` value, not a deployed default.
- Link policy: links inside a fence (exploration `technical` departures) follow the source-relative policy of ordinary Markdown links. A selected `guide.md` becomes its actual relative HTML route; retained attachments are captured as exact originals; unregistered or root-relative unavailable targets fail explicitly, never bypassing offline routing or silently losing a link.

## Glossary and term help

A guide may name one `regen.glossary/1` glossary and the selected page it fills: `--glossary PATH --glossary-page PAGE_ID`, or the `glossary` member of `docs/guide-pages.json`. Contract: [Glossaries and term help](glossary.md).

- Prose (paragraphs, list items, table body cells, block quotes) carries inert `<span class="regen-term" data-term="ID">` marks; never headings, links, image text, table heads, code or component sources.
- `[[ID|text]]`, `[text](term:ID)` and links to `glossary.md#ID` become term references; an unknown id refuses the build, and so does an explicit reference in a heading, link or table head. Brackets that start no reference (`[[` not followed by an id and `|`) are text.
- A form two applicable entries claim is left unmarked and listed under `glossary.diagnostics` in `adapter.json`, with the glossary's digest, counts and the annotations of every page.
- The glossary page keeps its Markdown as the introduction; the entries follow, grouped by domain, each with its id as anchor.
- `regen-terms.js` offers off (default), hints and links under **Reading options**; `?terms=hints` selects a mode for one view.

## Generation

Guide and exact public sources:

```sh
python3 scripts/documentation.py --profile guide --output /tmp/regen-guide
```

Guide with the working Diagram Studio:

```sh
python3 scripts/documentation.py --profile guide \
  --diagram-model-bundle /absolute/path/to/prepared-diagram-model \
  --output /tmp/regen-guide-with-studio
```

Complete API assembly, external output:

```sh
python3 scripts/documentation.py --profile full --case-sensitive-output \
  --output /tmp/regen-documentation
```

Complete API assembly, in-checkout development output:

```sh
python3 scripts/documentation.py --case-sensitive-output --output target/regen-documentation
```

- `--profile`: `guide` or `full`; omitted selects `full`.
- `--cache DIR`: explicit persistent cache (in a checkout only below `target/`, never inside the output). `api/`: rustdoc trees keyed `regen.documentation-api-key/2` on the Cargo command, `rustc`/`cargo`/`rustdoc -vV`, the allow-listed environment Cargo and rustdoc read (`RUSTDOCFLAGS`, `RUSTFLAGS`, `CARGO_*`, `RUSTC*`, `RUSTDOC*`, `RUSTUP_*`, `PATH`, `HOME`, `LANG`, `LC_ALL`, build variables; the cache's build directory `CARGO_BUILD_BUILD_DIR` included, since rustdoc writes it into source links of build-script-generated code; `*_TOKEN` credentials excluded; other variables are not inputs), Cargo configuration files, files `RUSTDOCFLAGS` names, every file under `crates/`, `vendor/`, `extensions/`, the root manifests, and files a literal include, `#[path]` or pest grammar names outside them; a computed include whose literal path may leave those trees (absolute, escaping the crate after `CARGO_MANIFEST_DIR`, or based on another `env!`) disables the cache. `RECORD.json` and `last-key.json` hold variable names and SHA-256 digests of values and paths, never a value. Real-Cargo comparison: `python3 scripts/check_documentation_api_cache.py target/api-cache-check` under the validation guard (cold build in the build directory the cache uses, then a stored and a reused build; trees byte-identical). A build without `--cache` uses another build directory, so the API source pages and search index of build-script-generated code (for example `web_atoms`, `libsqlite3_sys`, `serde`) name a different path and differ from a cached tree. In the public scope (`--api-scope public`, `--no-deps`) rustdoc links an item another workspace crate defines or re-exports to that crate's pages only when that crate's directory exists as rustdoc starts, and Cargo clears a crate's directory as its own rustdoc job starts; run in parallel, the links depended on timing. The producer therefore runs `cargo check` with the same selection first, creates every documented crate's directory and runs `cargo doc -j 1`, so every crate sees every other one as documented in every run (`rustdoc_one_at_a_time`; the deploy assembly does the same for its public tree and private-items archive). In that scope the assembly also removes rustdoc Source anchors whose source page it did not write, records their number under `api_postprocess` in `ASSEMBLY.json`, and refuses any source-page reference that remains, in a page or a script. Cargo writes into a fresh target directory with intermediates in `api/cargo-build`; a hit is verified per file and copied with readback. `guide/`: the native guide memo. The summary line gains `incremental`, one outcome record per node; `ASSEMBLY.json` is unchanged.
- Both: native guide under `guide/`, package README guides, exact Markdown downloads, source archive, native provenance.
- `full` adds every owned package API (all ten product packages, excluding the test package), private implementation items and dependency APIs; it calls `cargo doc`, all-feature metadata and the full dependency-notice collector.
- `guide` calls none of those and names the omitted API population explicitly: no placeholder APIs, no full license audit.
- Entry: `index.html` in the output directory, or mount the complete directory (for example at `/regen/`; the manual then starts at `/regen/guide/index.html`). Links and assets are relative.
- No stage rewrites or post-processes rendered HTML. The generator starts no server and deploys nothing.

`--diagram-model-bundle`: an explicitly prepared diagram model bundle ("Build the optional local application" in the [Studio guide](../../examples/diagram-studio/README.md)).

- Landing page and guide navigation link to `guide/studio/index.html`, the [Studio](diagrams.md#studio) gallery with exact local sources and explicit Open actions. Without the bundle: no link, ordinary native prerequisites.
- Runs the observed Rust/WASM model locally: no backend, browser extension or remote resource.
- Assembly checks the model's observed artifacts and packages the maintained workbench.
- The browser enables edits only after initial native/WASM result equality.
- `ASSEMBLY.json` binds the Studio manifest and inventory; its complete source and link gate covers the companion application. Native guide reports cover the guide, not the Studio application's model execution.
- Interactive WASM needs the complete assembly served over HTTP, not a directly opened HTML file.

## Prerequisites

- Both profiles: Python 3.11 or newer; this checkout's source-owned scripts; installed Rust **1.100.0**, a native linker and the locked Cargo dependency cache (producers use `--locked --offline`; missing dependencies are not fetched); exclusive source and output-parent custody, since path checks and the final rename are no sandbox ([host limits](installation.md#host-authorization-and-durability-limits)); sufficient caller-owned temporary build space.
- `full` only: Cargo and rustdoc; `rust-docs` for original Rust notices; a case-sensitive output filesystem.
- `--output`: a new directory. Existing output is refused. An output that contains an input, source, configuration, declaration or control file is refused with `input_output_overlap`; nothing is replaced. In-checkout development output is allowed only below `target/`.
- The normal CLI includes the `regen-cli/documentation` feature (existing native site renderer, pinned `pulldown-cmark`); minimal builds omit it unless explicitly selected.
- **Check it.** Build the CLI with the documentation feature, then run the `regen-dev` service and CLI documentation tests:

```sh
cargo +1.100.0 build --locked --offline -p regen-cli --features documentation --bin regen
```

## Adapter command

The assembler and `docs-dev` invoke the same native adapter:

```sh
regen documentation [--glossary PATH --glossary-page PAGE_ID] SOURCE_ROOT PREPARED_INPUT_ROOT NEW_ASSEMBLY_STAGE [RENDERER_RESOURCE_ROOT [SOURCE_ROUTING_JSON]]
```

- `SOURCE_ROOT`: authorized source root; original page and link attachments stay confined to it.
- `PREPARED_INPUT_ROOT`: prepared control files, written by `docs-dev` or the Python assembler, not by hand.
- `NEW_ASSEMBLY_STAGE`: must already exist; a new `guide/` is installed inside it.
- `RENDERER_RESOURCE_ROOT`, `SOURCE_ROUTING_JSON`: optional; [Generic reference consumers](#generic-reference-consumers).
- `--glossary PATH --glossary-page PAGE_ID`: optional, together: [Glossary and term help](#glossary-and-term-help).
- Stage missing (observed): `docs_output`, "the stage must be an existing directory, and guide/ inside it must be new", naming the path; exit 2.
- `guide/` already in the stage (observed): `docs_output: guide output must be new`; exit 2.
- Explicitly selects `Limits::native_documentation()` ([Limits](#limits)); the exact effective limits are captured before native planning.
- Complete provenance is retained, or generation refuses before installation.
- Run large builds and render jobs under a caller-owned memory and concurrency guard.

## Producer composition

1. Both profiles: retain the explicit public source closure as exact `source.tar.gz` bytes with original member names and a `SOURCE.json` inventory; read back the actual tar and reconcile every member's length and SHA-256. Not input roots: private context, credentials, build caches, runtime state, a local `.regen-upstream/` materialization of pinned upstream suites. Brand artwork: the seven exact approved filenames, never a recursive export of `assets/brand`; adjacent studies and private artwork stay out.
2. `full`: run `cargo doc` (below) in a fresh build directory, including dependency documentation.
3. Both: run `regen documentation` with explicit source, prepared-input and stage roots. The Markdown adapter (`crates/regen-cli/src/documentation.rs`) produces exact page JSON and resources, invokes `site::plan_outputs` and `site::render`, transfers the complete declared products through `StagingSink`, and installs the native `guide/` tree with the existing `HostRoot` staged installer and exact completion cleanup.
4. `full`: copy the complete actual rustdoc tree and the original third-party and Rust notices with exact readback bindings. Both: copy the authored root entrypoint unchanged; it composes independently produced trees.
5. Both: inspect the complete assembled HTML, SVG and CSS reference population.
6. Both: freeze the combined output inventory; expose the new assembly only after all stages complete. On failure the owned temporary work directory, with any uncertain native recovery state, is retained for explicit inspection: no automatic retry or adoption.

```sh
cargo +1.100.0 doc --locked --offline --workspace --all-features --document-private-items
```

Step 2:

- Private implementation items are architecture reference, not supported consumer APIs.
- Dependency documentation gives rustdoc the metadata for inherited external-trait links and retains real native implementation resources; no missing lookup file is synthesized.
- Set `--default-theme dark`; inherit no ambient rustdoc flags.
- Check each member's actual entry: the `regen-cli` executable crate produces `regen/index.html`, not an invented library `regen_cli`.

Step 5:

- Release gate: first-party guide and API navigation, assets and source inspection. Outside it: dependency API references (explicitly generated upstream pages remain reference material); search, controls, page readiness, CSS semantics and browser conformance, which need actual browser checks.
- Missing references and remote media remain explicit findings; none silently becomes a pass.
- Native rustdoc aliases resolve locally through a bounded, cycle-checked redirect chain.
- Conditional per-trait augmentation that was not emitted is recorded unavailable; no script or implementation count is invented.
- Script navigation controls remain unexecuted observations, never filesystem links or general rendering-resource permission.

## Case-sensitive API filenames

- Cause: the pinned `rustix` documentation emits both `_exit` and `_Exit`; neither page may be dropped, renamed or overwrite the other.
- `--case-sensitive-output` explicitly selects exact-case output admission, after exercising the actual output filesystem with two distinct names. Without it: portable case-fold collision refusal.
- `ASSEMBLY.json` records `filesystem_requirement: "case_sensitive"`; recipients must preserve it. Case-insensitive extraction is not qualified.
- All ten owned APIs, dependency APIs and original generated bytes remain present.
- Reopen the transfer profile when upstream rustdoc can produce a collision-free complete tree; omitting dependency generation leaves inherited trait links unresolved.
- Full rustdoc assemblies needing case-sensitive aliases are ineligible for the portable `regen inspect` profile; no page is omitted or renamed to fit.

## Inspection service

Synopsis: [CLI contract](cli.md#documentation-commands).

```sh
regen inspect --root /tmp/regen-guide --inventory ASSEMBLY.json \
  --layout regen-guide --session guide-reading
```

Shared by `regen inspect` and `regen docs-dev`:

- Ready: one `regen.service-ready/1` JSON line with the actual loopback URL, status URL, entrypoints, session identity and private editor catalog path (or null).
- Stop: a newline (cooperative). EOF is not a stop request.
- No supervision, restart, deployment or installation.
- Media: `video/webm`, `video/mp4` and `text/vtt` from the closed media selection.
- Exact file URLs, no query aliases.

`--layout`:

- `byte-inventory`: a `files` object of `{bytes,sha256}` bindings and an explicit `entrypoints` object or array, which gives the default entry.
- `artifact-inventory`: a complete `files` array of closed `{destination,artifact}` records; `artifact` uses the owning core `ArtifactStorage` schema and validation, including the actual byte binding and MIME selection. Default entry `index.html`.
- `regen-guide`: the guide assembly inventory (`ASSEMBLY.json`). Default entry `guide/index.html`.

Rules:

- `--entry FILE`: explicit entrypoint override.
- Admission: the complete selected flat byte inventory, including the exact inventory file itself; both inventory layouts include the exact manifest. Other outer metadata stays uninterpreted.
- Destinations are relative to `--root`, not the manifest's parent directory.
- No directory contents are discovered or served; a directory URL resolves only an inventory-bound `index.html`.
- Refused: missing files, changed bytes, symlinks, private paths, case aliases, unsupported MIME selections, exceeded finite bounds.

## Development service

Synopsis: [CLI contract](cli.md#documentation-commands). Service contract: [Inspection service](#inspection-service).

```sh
regen docs-dev --source-root /path/to/ReGen \
  --output /tmp/regen-guide-development --session guide-editing
```

- Selection: [`docs/guide-pages.json`](../guide-pages.json), the source-owned selection the release assembler also consumes.
- Watches original Markdown, authored shell resources, attachments, and selection and control data; not generated JSON. Rebuilds no APIs, archives or release notices.
- Pipeline: [Producer composition](#producer-composition) step 3, with native completion. No arbitrary builder command.
- Showcase downloads keep their inventory-bound bytes. CSV is served as `text/csv`; JSON Lines keeps the producer's `application/jsonl` or `application/x-ndjson`. The separate element trace is served as `application/json`.
- Bad edit: a labelled last-good generation stays in the existing preview chrome; obsolete captures are not published.
- Installation or publication uncertainty: stops instead of retrying.
- Retention: two successful generations; ordinary failed and obsolete private attempts are removed.
- Original source and report storage remain separate.
- Idle discovery: exact byte hashes and the selected Markdown file set, once per second; unchanged documents are not renormalized.
- `--inputs-root DIR`: explicit `pages.json` and prepared controls. `--resource-root DIR`: renderer resource root. `--source-routing FILE`: routing file, relative to the input root. `--http IP:PORT`: listener, default `127.0.0.1:0`.

### Page selection

`docs/guide-pages.json`, format `regen.guide-selection/1`; unknown fields refuse with `docs_selection`:

- `pages[]` in the [selection schema](../../crates/regen-cli/contracts/guide-selection.schema.json): `source` (root-relative Markdown), `title`, `slug` (`""` is the entry page), `id`, optional `description` and optional `features` (an ordered array of build feature names used by the page and its examples). The page template receives `page.data.features`, empty when omitted. Every workspace member needs a row with `source` `MEMBER/README.md` and `id` `crate-NAME`, or the assembler refuses.
- `supplementary_roots`: at most 8 directories. Every other `.md` below them becomes a page with `id` and `slug` `source-PATH` (path without `.md`, `/` as `-`, lowercase) and title `PARENT: first heading`. Symlinks refuse.
- `excluded_components`: at most 128 lowercase names. A directory or file with that name, or one starting with `.env`, is skipped below the supplementary roots and cannot be named by a retained showcase artifact. `supplementary_exclusions` skips names only during page discovery.
- `glossary`: optional `{source, page}`: the glossary file and the id of the page it fills ([Glossary and term help](#glossary-and-term-help)).
- `title`: optional site title, one line of 1 to 200 characters; absent: `Source documentation` (`ReGen 2.0` for ReGen's own guide). It is `project.title` in the page shell and the prefix of each page description.
- `includes`: optional, at most 256: `{NAME: {"source": PATH}}` for a Markdown fragment, or `{NAME: {"template": PATH, "data": PATH, "format"?: "json"|"toml"|"yaml"}}` for a Tera template rendered in the plain-text context (no autoescape) with the data, read by ReGen's readers, as `data`. Names are IDs; paths are portable and relative to the source root. See [Includes](#includes).
- `docs-dev` prepares `title` and `includes` as the control `guide-settings.json` (`regen.guide-settings/1`: `format`, `title`, `includes`); `regen documentation` reads it from `PREPARED_INPUT_ROOT` when present, and `scripts/documentation.py` writes it when the selection has either member. Invalid settings refuse with `docs_settings`.
- Population: at most 96 pages after supplementary discovery.
- A Markdown file linked but not selected is retained as exact source text (`.md.txt`), not rendered.
- This guide lists its pages explicitly with `supplementary_roots` `[]`, because of the editor catalog bound:

| Editor catalog bound (observed) | Value |
| --- | --- |
| Admitted by `docs-dev` | `regen-site.json` plus every `regen-site-pages/*.json`, within the selected capacity's report limit: 64 MiB under the default `large`, 16 MiB under `--capacity bounded` |
| Refusal | `limit_exceeded: editor aggregate report bytes`; at start: `service_initial_build`, exit 2 |
| Cost with the maintained shell | About 171 KB per page plus 3.75 KB per page for every page in the guide, before body text |
| Measured | 39 pages: 15,614,973 bytes. 51 pages: 21,926,820 bytes, refused. `regen documentation` itself admits 64 MiB and generated both. |

## Source catalog

`editor-session.json` describes bound sources and is private: it is never part of the public HTTP inventory. Authored templates have precise source locations. Markdown originals are whole documents, not inferred DOM-to-Markdown spans.

## Includes

- A fenced block with info string `regen-include` holds one include name. The fragment replaces the fence and is parsed as Markdown of the including page: links resolve from that page, glossary annotation applies, rewrites it records carry `included: NAME`.
- Closed reads: only the files an include declares, captured through the source root (watched by `docs-dev`), and only when a page uses the include. Ceilings: a Markdown source and a rendered fragment at most the Markdown source ceiling; a template and its data at most the attachment ceiling.
- Refusals (`docs_include`): an undeclared name; a `regen-include` fence inside an included fragment (no nesting); a fragment that is not UTF-8; a template error (named with its template). Data errors keep the reader's code (`toml_syntax`, `duplicate_key`, …).
- Included heading anchors are distinct from the page's and from earlier includes' (`-1`, `-2`, as for repeated headings). Included headings join `contents` after the page heading they follow, with `generated: true` and `included: NAME` and no source byte range.
- Record: `adapter.json` `pages[].includes[]`: `name`, then `source`, `sha256`, `bytes`, or `template`, `template_sha256`, `data`, `format`, `data_sha256`, `data_bytes`; and `output_sha256`, `output_bytes` of the Markdown that was parsed. `adapter.json` `settings` repeats the prepared settings.

## Markdown adapter profile

- Profile `regen-docs-markdown/1`: pinned pulldown-cmark 0.13.6 with tables, strikethrough and task lists.
- Not claimed: the generic `commonmark0312` conformance profile, generic CommonMark qualification, original field spans.
- Fenced code and headings are preserved. Heading ids are deterministic and duplicate-aware.
- Known relative document links are rewritten to native offline routes. Other regular-file references become exact retained source attachments.
- Media attachments `.svg`, `.png`, `.jpg`, `.jpeg`, `.gif`, `.webp`, `.webm`, `.mp4`, `.vtt`, `.json` and `.pdf` keep their file name and media type, selected by exact lowercase extension and copied byte for byte.
- Bare mailbox reference targets resolve locally first. Missing names with a listed media extension, `.md` or `.txt` are missing links; other bare mailboxes become `mailto:` links. `./` requires a local target; `mailto:` always selects mail.
- Every other attachment gains `.txt` and is served as `text/plain`: a linked source HTML template is read as source, not executed as a page.
- Directory links: a directory with an included README links that rendered page; other directories link the complete retained source listing.
- Fragments on non-page attachments are disclosed as normalization losses, not imaginary HTML anchors.
- Task-list checkbox: named by its item text, or `Completed task` / `Open task` when the item has no text; stays disabled.
- Table scroll region: named by the nearest preceding heading (`Reference table: Credentials`), else by its ordinal on the page; a repeated name gains a counter, so region names are unique per page. No table caption syntax.
- Markdown comments are omitted from the visible body. Raw HTML is escaped. For inline SVG images the site renderer accepts percent-encoded `data:image/svg+xml,` URLs; the presentation controller accepts only base64 SVG data URLs. Use a local SVG file when both must read it.
- With a glossary: term marks and term references ([Glossary and term help](#glossary-and-term-help)). Without one, `[[…]]` stays text and a `term:` link refuses.
- The README uses light- and dark-background motion marks. The guide suppresses duplicate body marks in favor of its header.

## Guide shell

These controls, source disclosures, artwork and animation belong to the reference documentation shell. A `kind: guide` project uses a system-font shell without marks and ships only the components it selects.

- Brand: Cobalt and Oxide on the Mineral tokens, with the R1 mark from `examples/documentation/newbrand/`. The reading and code faces, IBM Plex Sans and Terminess, come from `crates/regen-render/src/fonts/`; capture provenance and font licenses travel with the output.
- Cobalt marks actions, links and keyboard focus; Oxide is the secondary accent. The lineage view reserves teal for held, amber for refused and purple for failed. Read the outcome label as well as the colour. An outline selects an item without changing its recorded outcome.
- Artwork: the seven separately licensed ReGen marks are captured as native assets under `guide/assets/brand/`, bound in `adapter.json` and the native resource and output inventories, and retained in the source archive. Rights: "ReGen artwork" in [Licenses](../license.md).
- **Reading options**: dark by default, or choose light; more text spacing; hidden guide navigation; reset. Stored in `sessionStorage` for this tab only. With a glossary also term help (mode, experience, known topics, first use), stored in `localStorage`. Reader controls, not evidence of clinical or AuDHD usability benefit.
- Without JavaScript: dark appearance, ordinary links, native contents links, native disclosures.
- The link beside the header wordmark opens the ReGen repository on GitHub.
- Navigation: groups **Transform**, **Check and trace**, **Requirements**, **Build and share**, **Inside ReGen** and **Look up** in story order, current page marked; disclosures **For coding agents and integrators** and **Packages and source notes**; page outline beside the article on wide screens; previous and next links at the end.
- Order: templates receive `navigation` sorted by `id` within each language, whatever the row order in `pages.json`; previous and next links follow it. Encode reading order in page ids (`p01-begin`), or select pages by explicit id in a template, as the maintained shell's groups do.
- Filter: optional, local; matches guide titles and current-page contents labels, not all document bodies or products.
- Source disclosure: downloads the page's exact Markdown; normalized HTML and heading ids are derived views.
- **Explore this page’s source path**, on every reference guide page: native disclosures with the actual original digest and byte length, parser-derived heading byte ranges, normalized resource name and native destination. **Show all stages** and **Collapse stages** change inspection only.
- API reference (`full`): `api/index.html`; select a package, then the owning module or item and its rustdoc source reader. Rustdoc search covers that API collection, not authored guides or the CritX product family.

## Generic reference consumers

- The optional fourth argument to `regen documentation`, `RENDERER_RESOURCE_ROOT`, supplies the maintained reference templates, styles and mark; the executable supplies the reading fonts. A `kind: guide` project takes no renderer resource root.
- Only when canonical source and renderer roots match does the shell also select ReGen identity and the seven Rendezvous originals. A separate root uses the shared CritX reading shell without ReGen subject artwork.
- The adapter records root roles, subject branding, exact captured resources and its compiled source digest.
- A generic reference invocation implies no whole-source archive.
- A consumer's manual keeps its own license and notices when rendered with these templates.
- Fifth argument `SOURCE_ROUTING_JSON`: registers companion source roots and exact generated destinations.
- A routed collection uses the native deployed mode at its declared `guide_prefix`, with a reserved `https://example.invalid/` serving base for URL resolution only, and emits no standalone offline-packet claim. Without explicit routing the native ReGen collection keeps strict offline closure.
- A standalone offline guide cannot link to a sibling product’s inventory outside its own tree. For cross-product links, build a routed collection and check links in the complete deployment; the local inventory still checks rendering resources.

Streaming link checker for such assemblies:

- `api_roots`: explicit, portable, disjoint, assembly-relative roots, each with a separate upstream target-name set. Default `("api/",)` with the original upstream set behavior.
- Scoped roots apply the same source-range, redirect, rustdoc-control and conditional-augmentation checks.
- Same-named crates in different workspaces cannot waive each other's first-party population.
- One checker, not a looser aggregate gate.

## Inventories

- `SOURCE.json`, `source.tar.gz`: explicit public source roots, original member bytes and exact bindings. The pinned upstream conformance suites are present as pins only ([Materialization](formats.md#materialization)).
- `native-inputs/`, `adapter.json`: exact native config, plaintext template captures, normalized JSON and explicit retained-path lineage.
- `guide/regen-site.json`, `guide/regen-site-pages/`: native guide resources, products, reports and source navigation; the complete planning and rendering inventory, of the guide only.
- `licenses/inventory.json`, `THIRD-PARTY-NOTICES.txt`: conservative locked dependency and original Rust and third-party notice closure; any notice-source gap is disclosed in the inventory.
- `LINKS.json`: first-party gate, complete per-source counts and a bounded finding preview. `LINK-OBSERVATIONS.jsonl.gz`: every original reference occurrence and its outcome, as a byte-bound gzip JSONL stream.
- `ASSEMBLY.json`: all other final regular files, including rustdoc, retained sources and notices; source inventory binding; actual package and API population; toolchain and command profile; scope boundaries between independently produced trees. Externally copied trees are not natively rendered.

Rules:

- `ASSEMBLY.json` excludes only itself; the generator prints its exact length and SHA-256. Pages preparation independently inventories every file, including that manifest.
- No output is rewritten after the final assembly inventory is frozen.
- `adapter.json` binds the adapter implementation source, exact original and normalized resource artifacts, parser and options, actual heading event ranges (end-exclusive original UTF-8 byte coordinates) and link rewrites; document-level lineage.
- Native `adapted_origins` is deliberately empty: field origins stay on actual normalized JSON, not invented spans in a whole original Markdown root.
- Original Markdown is retained under the guide's `assets/source/` and in the full exact source archive.
- `data:` references retain an occurrence ordinal, the exact source-file binding, and the UTF-8 reference text's length and SHA-256; `url` is `null`; the payload is neither duplicated, decoded nor interpreted. Replay the same source parser against the bound original to recover the URI.
- CSS references: literal `url()` and `@import`; comments and quoted content examples are excluded.

## Limits

Declared admission and capacity ceilings: not an eager allocation, an OS memory guard, or whole-machine CPU or RSS guarantees. Exceeding one fails the complete build; no smaller page or API population is silently labelled complete.

| Scope | Limits |
| --- | --- |
| `Limits::native_documentation()`, selected as capacity `large` | Control 1 MiB; aggregate encoded reports 64 MiB; selected memory accounting 1 GiB; resources and outputs 1024; remaining bounded limits unchanged. Default for `documentation` and `docs-dev`; see [CLI contract](cli.md#documentation-commands) |
| `Limits::bounded()` | Memory 256 MiB; reports 16 MiB |
| WASM model | Capacity unchanged |
| Markdown adapter | Each Markdown source and each attachment 1/32, each normalized body and its JSON record 1/16 of the capacity's product bytes (`memory_bytes / 8`): 1 MiB and 2 MiB under `bounded`, 4 MiB and 8 MiB under `large`, the default. A refusal names the ceiling, the input's size where known and the capacity that admits it. Selected pages 96; diagram and exploration fences per page 16 |
| Static artifact component | Artifacts 32; relations 12 |
| Glossary | The file at the Markdown source ceiling; entries 2,048 under `bounded`, 8,192 under `large`; the other ceilings in [Glossaries and term help](glossary.md#limits) |
| Complete assembly | Files 65,536; per file 64 MiB, including the compressed source and observation archives; uncompressed source bytes 256 MiB; total 1 GiB |
| Link observations | Per record 64 KiB; uncompressed log 1 GiB; streamed, no whole observation graph in memory |
| Cargo subprocess | Deadline 1800 seconds |
| Service documentation profile (`regen inspect`, `regen docs-dev`) | Originals 4,096; captured input 64 MiB; output files 100,000; aggregate output 8 GiB; per resource 64 MiB; inventory metadata 16 MiB; HTTP connections 16, the native limit; process ceiling 2 GiB. HTTP bodies are file-backed, not preloaded |
| Ordinary project preview | 256 files; 8 MiB |

## Website composition

- Copy the complete generated directory unchanged into the website's selected mount. The website owner owns the enclosing link and access-control checks.
- Not required: dashboard WASM, a hosted shell or an alternate manual renderer.
- Authored Markdown, HTML templates, assets and exact source attachments stay in source control. Generated manuals are never committed, edited after generation or bundled into source releases or future release payloads. Immutable prior archives are not rewritten.

## Distribute the static files

1. Run the focused source regressions and the browser inspection recipe: [Qualification and testing](qualification.md#check-recipes).
2. Give the website owner the reviewed tree and its destination filesystem requirements. Preparation does not rebuild the tree.
