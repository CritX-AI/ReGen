<!-- SPDX-License-Identifier: Apache-2.0 -->
# Documentation producer

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Getting started: installing ReGen](../start.md).

To build this manual from Markdown, choose a [generation profile](#generation), check the [prerequisites](#prerequisites) and select the [pages](#page-selection). Use the [development service](#development-service) to follow edits or the [inspection service](#inspection-service) to read a fixed inventory.

## Scope

This profile assembles the source-selected ReGen manual. Readers need no local installation. For a Markdown guide in your own project, start with [Write a guide in Markdown](../documentation.md).

### Observations and boundaries

Use the [inventories](#inventories) to distinguish the Markdown adapter's source bindings, the native site's products and the assembled files. For the scope of showcase checks, `render-coverage`, `LINKS.json`, `regen inspect` and site reports, see [Evidence and authority](evidence.md).

## Static artifact component

`regen_render::showcase::render_fragment(source, scope, limits, cancel)` accepts closed `regen.static-showcase/1` input ([schema](../../crates/regen-render/contracts/static-showcase.schema.json)) from a downstream producer.

- Root: `title`, `summary`, `notes`, `artifacts` (at most 32 retained records), `relations` (at most twelve).
- Artifact: `id`, `label`, `media_type`, `sha256`; `role` (`input`, `output`, `configuration`, `trace`, `evidence`, `reconstruction` or `source`); `content` (exact UTF-8 bytes, inline; native rendering checks them against `sha256`); optional `href` (host-admitted relative download link).
- The optional artifact `kind` selects a chip icon when the media type is ambiguous. Use `data`, `deployment`, `document`, `requirements` or `template`. The evidence role and refusal outcome take precedence.
- External form (presentation manifest): `bytes` (byte count) and a local `href` replace `content`. The component neither reads external content nor verifies the host's capture.
- Relation: `from`, `to`, verb `label`, optional `check` (one typed check the producer computed). Relations sharing a target and a label are one transformation with several inputs and at most one check; without `check` it is stated as not checked.
- A check records `outcome` (`held`, `refused`, `failed` or `unchecked`), `title` and `summary`. Optional fields include `evidence`, `facts`, `measure` (`covered`, `total`, `unit`), `reversible` and `parts` (`carried` or `omitted`, each with a `detail`).
- For a conversion, `reversible` indicates recovery of the original bytes (`bytes`), recovery of values (`values`) or a one-way transformation (`none`). Use `manual` for an authored contribution and `compare` for a comparison. Neither declares a round-trip result.

The component writes one result line per checked transformation, with the claim, outcome, measure and step mode in words. One native figure shows all related artifacts. Other records remain inspectable. Exceeding the selected native control or output bounds stops rendering without dropping records.

### Fit the figure to its host

The figure has up to three arrangements. Layers run from left to right or from top to bottom, and narrow frames use one indented column. The frame selects the widest arrangement whose names and verbs render at 11.5 pixels or more. Orthogonal runs have at most two bends. Each shows the verb, outcome, `covered/total` and step mark just before the target, with Carbon icons from `regen_render::icons`.

- `showcase/component.css`, `showcase/component.js` (public constants `COMPONENT_CSS`, `COMPONENT_JS`): capture once per page, after the diagram stylesheet supplying the shared `--rgd-*` colors.
- Controller: matches its own native presentation ids and resolves their captured artifact-id bindings; event payloads are never selectors, URLs or commands.
- Layout: the default `auto` pairs the heading and results at a showcase width of 46rem or more. In a narrower box, the tally stays with the heading and the rows follow the drawing. Set `data-rgs-layout="stack"` on the host to keep that reading order at every width. Layout belongs to the host, not the retained manifest.
- Within `.rgs-layout`, a host stylesheet can target `[data-rgs-part]` by name: `header`, `results`, `drawing`, `key`, `tools`, `levels`. Parts without content can be absent. Style the parts rather than reordering them: document order is reading and keyboard order. The drawing slot holds the lineage or its selected detail; the key and controls follow outside it.

### Inspect the retained records

**Trace raw bytes** lists all retained artifacts. Select one to read its facts, every part and detail, evidence and exact content. For HTML outputs, the inert HTML renderer also produces a text-only reading projection with its own source binding, provenance and complete loss records. Downloads keep the original generated HTML.

**Enter full screen** expands the reader with its current selection and controls. The key stays with the drawing. Escape or **Exit full screen** returns focus to the control. Diagrams, explorations and coverage explorers offer the same action inside their frames. Without JavaScript, the stack reads as a static article with all levels and retained records.

To offer **Explore**, add the optional root member `explore`. Its `trace` and `metrics` name retained inline artifacts: a `regen.element-trace/1` or `/2` trace and a `regen.transformation-metrics/1` or `/2` record or set. The [coverage explorer](../../crates/regen-render/README.md#coverage-explorer) opens on those records. **Coverage records** follows the figure with a statement of the listing, totals for each transformation and closed disclosures for the paths and each transformation's metrics. Omit `explore` to omit both features.

### Read a chain or follow a value

**Chain overview** places artifacts by rank and lane. Left and Right follow connected steps. Up and Down change lanes. Press Enter on a file to browse its elements or on a joint to compare adjacent representations. The inspector shows the selected step’s metrics and rules. Left and Right on a selected element follow its counterparts. Choose a branch with Up or Down and Enter.

**Element trace** follows recorded links across files. **Find…** matches names, addresses, text and identifiers. **Coverage & exclusions** groups measured units and declared ends by step. **Differences** compares paired values and classes and lists structural additions and endings. Escape or Backspace leaves one level. Home returns to the graph.

## Hosting the explorer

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

### Address a selection

A part is stable within its scene. Store it as an opaque string and pass it back unchanged to restore the selection. To open a specific place, use these forms:

- `step:<id>` opens a comparison. `step:<id>:<rule index>` opens its rule in the inspector.
- `file:<id>` opens a file. `element:<id>` selects an element there. A bare element ID opens its trace. The prefix `view ` distinguishes a place that matches a bare ID.
- `question:trace`, `question:account` and `question:difference` open the other three views. `question:omitted` opens the accounting view with **Exclusions and omissions** selected. The earlier keys `find` and `rules` lead to the trace and step inspector.
- `filter:<step id>|question:<key>` limits the accounting or difference view to a step.

A part that names nothing in the scene opens the overview. The last `rgx-change` always reports the part shown.

### Mount, route and close the explorer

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
- Leave Escape to the explorer. A viewport-sized explorer contains focus and makes its surroundings inert.
- `open('')` returns to the overview. `root.rgxExplorer.camera.homed` records whether the drawing is fitted to the frame.

Use this interface rather than inspecting, observing or styling the dialog or its contents.

## Closed producer

- A `regen-showcase` fence selects `deployment-review`, `document-engine`, `value-trace`, `supplier-export`, `specification-to-model`, `csv-round-trip`, `xml-round-trip`, `markdown-round-trip`, `mapped-findings` or `specification-import` by its `producer` member and may set `"layout":"auto"` or `"layout":"stack"`. Markdown cannot choose executables, native commands, extra paths or roots.
- The Clippy import joins mapped fields to the source index by exact report byte range. Its share counts indexed report elements that supply a field, including the completion marker. The specification import counts declared and undeclared fields without assigning source positions. Neither import declares an inverse.
- The five conversion chains read retained records: the [requirements projects](../../examples/transformations/inputs/requirements/projects/produce.py), the [CSV table](../../examples/transformations/showcases/csv/showcase.json), the [XML tree](../../examples/transformations/showcases/xml/showcase.json) and the [HTML fragment](../../examples/transformations/showcases/html/showcase.json). Each share counts carried typed values. A held row requires a reconciled source inventory, a named policy for every trace end, no undeclared kind pairs and no failed inverse check. The inverse mark reports the measured grade, or one-way for a conversion without an inverse. Each download must match the byte count and digest in `showcase.json`. The host supplies `showcase-trace.json` separately to `render_fragment_with_trace`; the component checks its binding and embeds the complete explorer without repeating the raw trace in the page.

- The [catalog producer](../../examples/transformations/showcases/value_trace.py) joins the two conversion steps to a table rendered from the intermediate JSON. Each cell binds one executed template lookup to its output span. The render step counts scalar values.

### Record the ten showcase cases

The guide retains the producer version with each case. The 2.2 reader accepts measurements from 2.1.0, 2.1.1 and its own build version, with the original input and capture digests. A guide that still targets the 2.1.0 reader requires 2.1.0 records.

```sh
python3 scripts/record_guide_cases.py --binary "$REGEN_BIN"
```

The recorder replays the eight project figures in temporary directories, writes `examples/documentation/showcase/projects.json` only when every selected download matches, and runs the standalone job below. If a transformation differs, update its library records and measurement packet together before recording the guide.

### Refresh the two native records

- Job: `regen documentation --record-showcase SOURCE_ROOT` measures both cases before writing either one. For each case, the recorder renames new captures into place, replaces the case record and then removes obsolete captures. Under `examples/documentation/showcase/` it writes `deployment-review.json` and `document-engine.json` (`regen.documentation-showcase-case/1`). Each binds the producing version, its own inputs and captured records by length and SHA-256. Captures live in the directory named after the case. The command returns the document record binding and the deployment binding under `deployment`.
- Build: a guide build and `docs-dev` read the selected records and run no conversion. A missing record, unsupported producer version, changed input or changed capture stops the build and identifies the job to run.
- The record binds the measurement and display code by version. Editing those sources alone does not stop a guide build.

The job captures the maintained files under `examples/documentation/showcase/` and the null example under `examples/transformations/inputs/` through the adapter's authorized source root. It runs `format_cli`'s provider and evaluator path and the `regen roundtrip` comparison. To produce the report, it calls `regen_render::template::render` with the explicit template, includes and policies and retains the source observations.

The three stage reports retain the exact build plan, configuration and control artifacts, generated inventory, loss dispositions and provenance. Each references one retained `shared-schemas` record by digest and JSON pointer. Inspect `content_utf8` for the original bytes. For the frozen profile catalog, follow `source_path` in the source archive and compare the file with the recorded digest.

A per-generation cache shares the static case across pages. After editing an input, measure the case again with the job above.

## Stage checks

The landing page and the deployment and report chapters use [deployment-review](../deployment.md#from-local-storage-to-postgresql). The recorder reads `local-pod.json`, `local-schema.sqlite.sql`, `service-guide.md` and `regulated.rst`.

- The SQL codecs read both dumps and the SQLite return. The recorder compares the typed rows and schema on return and connects native types by column address.
- `workload_spec::project_spec` projects the local Pod to Compose. The recorder replaces the SQLite mount with a PostgreSQL connection and binds the converted schema digest. It projects Compose to Kubernetes and Quadlet, then reconstructs Compose from each manifest. Both targets and both reconstructions must match the regulated settings and schema digest. `deployment.txt` records the settings and manifest digests.
- For each shared block, the recorder converts CommonMark to HTML and reStructuredText, then reconstructs CommonMark from each output. Converting the returned blocks again must reproduce the corresponding HTML and RST bytes. The standalone pipe table passes through HTML in both directions on the RST route.
- The recorder appends the Sphinx-Needs specification and exports its six requirements to ReqIF and CERT policy. It compares the returned appendix with its input and checks every policy pointer against the manifest observations.
- The input to the RST-to-HTML converter includes the six requirement bodies. The recorder compares the emitted HTML blocks byte for byte with the standard edition. `html-comparison.txt` lists both sets of offsets and the additions. **Explore** reads the links in `element-trace.txt` and the bound metrics.

The conversion, verification, trace and getting-started chapters retain `document-engine` to teach a different question: what survives a JSON-to-TOML round trip? Its two branches consume the same reconstructed bytes.

- Format: the input is first written by the JSON format's own writer (the opt-in `regen roundtrip --preformat native` step); original bytes stay retained as `input`.
- The document branch has a metrics set and an element trace ([transformation metrics](metrics.md)). Each measured row counts scalar values from its record: Normalize, Convert and Reconstruct `12 of 12 values`, Render `11 of 12`.
- Prepare Pod: `launch-site.json` binds the reconstructed `deployment.json` as shared data. Render `launch-pod.json.tera` using `launch-settings.json`, then compare the four admitted launch fields against the selected source values and image pin. All three inputs are digest-bound alongside the document inputs.
- NixOS and Quadlet: read the actual Pod bytes, project the launch with `critx.public-workload/1` and check each target’s reverse Pod digest. Retain the NixOS options, unevaluated module fragment and passive Quadlet. No document coverage count or execution result applies to these projections.
- Format, Convert, Reconstruct: carried values come from each step's own dispositions; value, place and spelling are recomputed from the artifacts. Coverage cannot decide reversibility; Compare does. Convert restates the Compare grade.
- Reconstruct: conversions into JSON use the same writer, so equal values give the formatted input's bytes. Graded by converting its output again and comparing the TOML bytes.
- Compare, against the formatted input: byte identity, then the selected JSON relation. `reversible`: `bytes` (identity holds), `values` (the relation holds) or `none`. The same two results against the original bytes are kept as facts.
- Render: coverage from template observations; a scalar value is carried when an output expression that read it wrote report bytes.

`render-coverage` record, format `regen.documentation-render-coverage/1`:

- Every scalar value by JSON pointer with source span, report byte ranges and the writing template occurrence, or an absence reason: `not_referenced`, `read_not_written`, `container_only`.
- Each range is read back as HTML text and compared with the value; the report counts as reversible only when every value passes.
- The example input has one value the templates do not read: exactly one omission, shown beside the null refusal.

### Producer artifacts

Planned under `guide/assets/showcase/document-engine/`, in the native site inventory, which binds the retained asset bytes.

- `manifest.json` (`regen.static-showcase/1`): the component input, bound before page-relative download routing; inline `content`, or external `bytes` with a local `href`. Links resolve beside it; one native routing helper derives guide, nested-page and root links.
- `adapter.json`: manifest digest and closed producer selection.
- Inline: small inputs, converted and reconstructed representations, checks, the generated report, launch products and `metrics` (`regen.transformation-metrics-set/1`). The explorer reads the digest-bound `element-trace.txt` at build time. It does not need another copy of the raw trace in each page.
- Captured assets: complete trace records and the shared schema bundle. Panels show exact digests, byte counts and download links; no shortened text stands in for an original; nothing is fetched in the background.

### Mount guide products on the landing page

The assembly's root `index.html` is a native site product built from the same case and a maintained landing template. Its static inventory declares the actual guide products. Production keeps source, archive and available API links. `docs-dev` uses the same producer without linking absent API archives.

The host gives each `guide/<destination>` serving occurrence its own mounted artifact identity. The root inventory uses those identities so the guide's unmounted `index.html`, report and sitemap identities cannot collide with root outputs. Mounting neither transforms nor copies the native product.

With `--evidence complete`, `native-inputs/landing/` holds the reports and exact inputs. `native-inputs/landing/guide-mounts.json` retains both bindings for each mount: the serving identity and the original native guide identity, with unchanged bytes, digest, media type and profile.

## Component fences

- `regen-diagram`: a complete `regen.diagram/1` diagram ([contract](diagrams.md)).
- `regen-mermaid` and `regen-plantuml`: one [portable text diagram](diagrams.md#portable-source-notation), parsed as data and rendered in the same diagram viewer. An unsupported statement stops the build. Use `mermaid` or `plantuml` without the prefix to display code.
- `regen-exploration`: a `regen.exploration/1` document ([contract](exploration.md#documentation-fence)).
- `regen-showcase`: the [closed producer](#closed-producer) and its optional layout.
- `regen-matrix`: a [support matrix](#support-matrices) with two labeled axes and a status for every pair.

Other fences display escaped code. The syntax highlighter recognizes `powershell`, `pwsh` and `ps1` as PowerShell. It classifies tokens without executing the example. Copying a block preserves the source text, including backticks at line ends.

A page can include up to 32 fragments. The page and its fragments share one limit of 32 diagrams, explorations, showcases and matrices in total. Components receive distinct IDs in reading order. An invalid component or an exceeded limit stops generation.

### Component sources, resources and links

ReGen generates the renderer's SVG and semantic HTML before native site planning. The enclosing original Markdown bytes remain the source. Authored raw HTML is not trusted markup.

For a standalone local SVG image, the guide emits static vector elements and selectable text. It scopes identifiers and internal references to the figure, omits embedded scripts and styles, and retains the original attachment separately. Linking the image to itself leaves the reader on the page. A view box wider than 780 units offers **Expand**.

The guide selects theme variants from `#gh-light-mode-only` and `#gh-dark-mode-only` suffixes or a standalone `<picture>` block. Give each `<source>` a `media` value of `(prefers-color-scheme: dark)` or `(prefers-color-scheme: light)` and one relative local path in `srcset`. End with an `<img>` whose `src` matches either variant and whose `alt` is at most 2,048 UTF-8 bytes. You can omit the light source if the image supplies the light path. Quote attribute values and use ASCII digits for optional `width` and `height`. The only wrappers are `<p align="center">` and an `<a>` whose `href` matches either path.

The shell captures one viewport resource pair and each component's stylesheet and controller once, alongside the CritX.AI 2026 tokens, local IBM Plex Sans, shared token palette `regen-syntax.css` and `regen-fonts.css`. The last loads the Terminess subset (`regen_render::fonts`) from `assets/fonts/<sha256>/` or, with `--font-base-url`, a caller-selected content-addressed HTTPS directory. The library's `SHARED_BASE` is an `example.org` value, not a deployed default.

Links in a fence, such as exploration `technical` departures, follow the source-relative policy of ordinary Markdown links. A selected `guide.md` becomes its actual relative HTML route. ReGen captures retained attachments as exact originals and refuses unregistered or unavailable root-relative targets.

## Support matrices

Use `regen-matrix` to compare support across two sets of items. Declare both axes in display order. In `cells`, give each row one string with one legend mark per column, left to right. The order of the row keys in `cells` does not affect the result.

To group consecutive items, add `groups` to either axis or both. Each pair gives a name and a positive integer count. For example, `"groups": [["Reports", 2], ["Sources", 3]]` labels the first two items **Reports** and the next three **Sources**. The counts must cover the axis exactly. Groups do not change item names, order or cell keys.

To set identifiers such as format names in monospace, add `"code": true` to `rows`, `columns` or both. The item names still serve as keys. In hints, enclose commands, parameters and literal values in paired backticks, as in ``Use `--via json` ``. Empty or unmatched backticks stay visible. The same notation appears in the tooltip and the printed notes.

Add `rows.hints` or `columns.hints` to explain a condition shared by supported pairs. Each maps an item name on that axis to plain text. Use top-level `hints` for details about one pair, keyed first by row name and then by column name. All three maps are optional.

A cell gives the legend meaning, then the row, column and pair hints in that order. Identical hints appear once. Use `-` for an unavailable pair: it omits both axis hints but keeps any pair hint explaining the omission.

For example, both report editions include the summary. Only the archive contains source files, so only that pair carries the file format.

````markdown
```regen-matrix
{
  "title": "Report contents",
  "rows": {"label": "Edition", "items": ["Brief", "Archive"],
           "hints": {"Archive": "Download the ZIP file."}},
  "columns": {"label": "Content", "items": ["Summary", "Source files"],
              "hints": {"Source files": "UTF-8 Markdown"}},
  "legend": [["Y", "Included"], ["-", "Omitted"]],
  "symbols": {"Y": "right", "-": "dash"},
  "cells": {"Brief": "Y-", "Archive": "YY"},
  "hints": {"Brief": {"Source files": "The brief links to the archive."}}
}
```
````

Omit `symbols` to display the legend marks. To draw icons, assign a different symbol to every mark and no other keys. The supported conversions table uses `right` (blue outline) for direct conversions, `right-filled` (orange) for chains, `align-middle` for normalization and `dash` for unavailable pairs. The component also accepts `box-arrow` (an outlined box with an arrow). Give each symbol a meaning in the legend. Put feature requirements in the axis or pair hints.

### Matrix limits and diagnostics

The fence takes one JSON object with the fields described here. Limits are inclusive:

- The fence body fits in 49,152 UTF-8 bytes, including line endings. Each axis has 1 to 40 distinct item names. The title, axis labels, item names and legend descriptions each take 1 to 64 UTF-8 bytes, without control characters or leading or trailing whitespace.
- If present, `groups` takes 1 to 32 pairs. Group names follow the same text limits as item names and must be distinct within the axis. Omit `groups` for an ungrouped axis.
- The legend has 1 to 8 distinct marks and distinct descriptions. Each mark is one ASCII letter, digit or hyphen. Case matters. An empty cell is not a status.
- Each axis hint takes 1 to 160 UTF-8 bytes and each pair hint takes 1 to 240. Use declared item names only. Control characters and leading or trailing whitespace are invalid.
- Supply each declared row exactly once. An unknown row, missing or extra mark, undeclared mark or invalid field stops the build (`docs_matrix`). Malformed JSON and duplicate members use the JSON reader’s diagnostics. For `limit_exceeded`, shorten labels or divide the matrix into smaller fences.

### Read a matrix on screen or in print

Hover over a mark or tap it to see both coordinates and the details. Tab into the table once, then use the arrow keys to move between cells. Home and End go to the ends of the row; hold Ctrl to reach the first or last cell of the table. Escape dismisses the details. Enter shows them again.

Without interactive details, the table is followed by a list of columns by status for each row, including unsupported pairs. Row groups precede row names and column groups appear within each status. Numbers in brackets refer to the notes below the rows. Print uses this list and its notes. A custom shell can load `assets['regen-matrix.css']` and defer `assets['regen-matrix.js']` when present. The separate project text template still controls `agents/all.txt`.

For a directional example, see [Supported conversions](../convert.md#supported-conversions).

## Glossary and term help

A guide may name one `regen.glossary/1` glossary and the selected page it fills: `--glossary PATH --glossary-page PAGE_ID`, or the `glossary` member of `docs/guide-pages.json`. Contract: [Glossaries and term help](glossary.md).

- Prose (paragraphs, list items, table body cells, block quotes) carries inert `<span class="regen-term" data-term="ID">` marks; never headings, links, image text, table heads, code or component sources.
- `[[ID|text]]`, `[text](term:ID)` and links to `glossary.md#ID` become term references; an unknown id refuses the build, and so does an explicit reference in a heading, link or table head. Brackets that start no reference (`[[` not followed by an id and `|`) are text.
- A form two applicable entries claim is left unmarked and listed under `glossary.diagnostics` in `adapter.json`, with the glossary's digest, counts and the annotations of every page.
- The glossary page keeps its Markdown as the introduction; the entries follow, grouped by domain, each with its id as anchor.
- `regen-terms.js` offers off (default), hints and links under **Reading options**; `?terms=hints` selects a mode for one view.

## Generation

From the checkout root, `regen run --root . --capacity large` builds the [guide project](../../regen.project.json) in `public/`. Its [reader library](../../libraries/regen-docs/library.json) declares the shell, styles, scripts, artwork and licenses. The [navigation resource](../guide-navigation.json) orders the text edition and the 2.2 reader. The published 2.1.0 project reader shows a flat contents list. For the landing page and grouped navigation on both versions, use the assembler below.

The assurance diagram comes from the root `assurance-case.json`. The assembler runs `regen gsn` with [the case set](../assurance-set.json) and checks that the result matches the [diagram data](../data/diagram-data.json) used by the guide. The assembler checks each solution’s `evidence` and each context’s `cites` against the source archive and the copies linked from the guide. After editing a case, update its byte count and SHA-256 in the set. Run `regen gsn --input docs/assurance-set.json --source regen=assurance-case.json --output target/argument` and use the resulting `diagram-data.json` in `docs/data/`.

Choose `--profile guide` for the manual and exact public sources. The default, `full`, also builds the API reference and collects dependency notices. Both require a new output directory; see [prerequisites](#prerequisites).

Guide and exact public sources:

```sh
python3 scripts/documentation.py --profile guide --output /tmp/regen-guide
```

Use `--regen-binary PATH` to select a published executable. Otherwise the script checks `REGEN_BIN`, the workspace debug and release builds and then `PATH`. The guide profile runs without Cargo when you supply the executable.

Complete API assembly, external output:

```sh
python3 scripts/documentation.py --profile full --case-sensitive-output \
  --output /tmp/regen-documentation
```

Complete API assembly, in-checkout development output:

```sh
python3 scripts/documentation.py --case-sensitive-output --output target/regen-documentation
```

Open `index.html` in the output directory or mount the complete directory. For example, at `/regen/` the manual starts at `/regen/guide/index.html`. Links and assets are relative. The generator neither starts a server nor deploys files.

Both `--profile` selections produce the native guide under `guide/`, package README guides, exact Markdown downloads, a source archive and native provenance. The assembler leaves rendered guide HTML unchanged.

- `full` calls `cargo doc`, requests all-feature metadata and runs the full dependency-notice collector. By default it includes every workspace product and helper package API except the test package, private implementation items and dependency APIs.
- `guide` skips those steps and names the omitted API population explicitly. It supplies neither placeholder APIs nor a full license audit.

### Reuse a guide or API build

Set `--cache DIR` to keep a persistent cache. In a checkout, put it below `target/` and always outside the output. `guide/` holds the native guide memo. `api/` holds rustdoc trees.

Cargo uses a fresh target directory and keeps intermediates in `api/cargo-build`. On a hit, the assembler verifies each file and reads it back after copying. The summary gains `incremental`, one outcome per node; `ASSEMBLY.json` stays unchanged.

The `regen.documentation-api-key/2` key binds the following inputs:

- The Cargo command, `rustc`/`cargo`/`rustdoc -vV`, Cargo configuration files and files named by `RUSTDOCFLAGS`.
- The environment Cargo and rustdoc read: `RUSTDOCFLAGS`, `RUSTFLAGS`, `CARGO_*`, `RUSTC*`, `RUSTDOC*`, `RUSTUP_*`, `PATH`, `HOME`, `LANG`, `LC_ALL` and build variables. This includes `CARGO_BUILD_BUILD_DIR`, which rustdoc writes into source links for build-script-generated code. The key excludes `*_TOKEN` credentials and variables outside the list. `RECORD.json` and `last-key.json` retain variable names and SHA-256 digests of values and paths, never the values.
- The root manifests, every file under `crates/`, `vendor/`, `extensions/` and `providers/`, and outside files named by a literal include, `#[path]` or pest grammar. A computed include disables the cache if its literal path might escape those trees: an absolute path, a path escaping the crate after `CARGO_MANIFEST_DIR`, or one based on another `env!`.

To compare a cold, stored and reused build with real Cargo, run `python3 scripts/check_documentation_api_cache.py target/api-cache-check` under the validation guard. The comparison uses the cache's build directory for all three trees and checks byte identity. A build without `--cache` uses a different directory. Paths in API source pages and the search index for generated code (for example `web_atoms`, `libsqlite3_sys`, `serde`) then differ from the cached tree.

### Resolve links in the public API

In the public scope (`--api-scope public`, `--no-deps`), rustdoc links to an item another workspace crate defines or re-exports only if that crate's directory exists when rustdoc starts. Cargo clears each crate's directory as its job starts. Parallel jobs therefore made the links depend on timing.

The producer runs `cargo check` with the same selection, creates every documented crate's directory, then runs `cargo doc -j 1`. Each crate sees the others as documented (`rustdoc_one_at_a_time`). The deploy assembly uses the same sequence for its public tree and private-items archive.

In the public scope the assembler removes rustdoc Source anchors for source pages it did not write. It records the count under `api_postprocess` in `ASSEMBLY.json` and refuses any source-page reference left in a page or script.

### Prerequisites

- Both profiles: Python 3.11 or newer; this checkout's scripts and a ReGen 2.2 executable; exclusive source and output-parent custody, since path checks and the final rename are no sandbox ([host limits](installation.md#host-authorization-and-durability-limits)); sufficient caller-owned temporary build space.
- `full` only: Rust 1.100.1, the locked offline Cargo dependencies, a native linker and rustdoc; `rust-docs` for original Rust notices; a case-sensitive output filesystem.
- `--output`: a new directory. Existing output is refused. An output that contains an input, source, configuration, declaration or control file is refused with `input_output_overlap`; nothing is replaced. In-checkout development output is allowed only below `target/`.
- The normal CLI includes the `regen-cli/documentation` feature (existing native site renderer, pinned `pulldown-cmark`); minimal builds omit it unless explicitly selected.

Build the CLI with the documentation feature, then run the `regen-dev` service and CLI documentation tests:

```sh
cargo +1.100.1 build --locked --offline -p regen-cli --features documentation --bin regen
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
- Uses the selected documentation capacity (`large` by default).
- The default is pages without records. Use `--evidence none` to override `REGEN_EVIDENCE`, or `--evidence complete` to require complete records in the assembly stage.
- Run large builds and render jobs under a caller-owned memory and concurrency guard.

## Producer composition

1. Both profiles: retain the explicit public source closure as exact `source.tar.gz` bytes with original member names and a `SOURCE.json` inventory; read back the actual tar and reconcile every member's length and SHA-256. Not input roots: private context, credentials, build caches, runtime state, a local `.regen-upstream/` materialization of pinned upstream suites. Brand artwork: the seven exact approved filenames, never a recursive export of `assets/brand`; adjacent studies and private artwork stay out.
2. `full`: run `cargo doc` (below) in a fresh build directory, including dependency documentation.
3. Both: run `regen documentation` with explicit source, prepared-input and stage roots. The Markdown adapter (`crates/regen-cli/src/documentation.rs`) produces exact page JSON and resources, invokes `site::plan_outputs` and `site::render`, transfers the complete declared products through `StagingSink`, and installs the native `guide/` tree with the existing `HostRoot` staged installer and exact completion cleanup.
4. `full`: copy the complete actual rustdoc tree and the original third-party and Rust notices with exact readback bindings. Both: copy the authored root entrypoint unchanged; it composes independently produced trees.
5. Both: inspect the complete assembled HTML, SVG and CSS reference population.
6. Both: freeze the combined output inventory; expose the new assembly only after all stages complete. On failure the owned temporary work directory, with any uncertain native recovery state, is retained for explicit inspection: no automatic retry or adoption.

```sh
cargo +1.100.1 doc --locked --offline --workspace --all-features --document-private-items
```

### API generation and link checks

In step 2, the default full build includes private implementation items as architecture reference, not supported consumer APIs.

- Dependency documentation gives rustdoc the metadata for inherited external-trait links and retains real native implementation resources; no missing lookup file is synthesized.
- Set `--default-theme dark`; inherit no ambient rustdoc flags.
- Check each member's actual entry: the `regen-cli` executable crate produces `regen/index.html`, not an invented library `regen_cli`.

In step 5, separate link findings from checks that require a browser:

- Release gate: first-party guide and API navigation, assets and source inspection. Outside it: dependency API references (explicitly generated upstream pages remain reference material); search, controls, page readiness, CSS semantics and browser conformance, which need actual browser checks.
- Missing references and remote media remain explicit findings; none silently becomes a pass.
- Native rustdoc aliases resolve locally through a bounded, cycle-checked redirect chain.
- Conditional per-trait augmentation that was not emitted is recorded unavailable; no script or implementation count is invented.
- Script navigation controls remain unexecuted observations, never filesystem links or general rendering-resource permission.

### Case-sensitive API filenames

- Cause: the pinned `rustix` documentation emits both `_exit` and `_Exit`; neither page may be dropped, renamed or overwrite the other.
- `--case-sensitive-output` explicitly selects exact-case output admission, after exercising the actual output filesystem with two distinct names. Without it: portable case-fold collision refusal.
- `ASSEMBLY.json` records `filesystem_requirement: "case_sensitive"`; recipients must preserve it. Case-insensitive extraction is not qualified.
- All workspace package APIs, dependency APIs and original generated bytes remain present.
- Reopen the transfer profile when upstream rustdoc can produce a collision-free complete tree; omitting dependency generation leaves inherited trait links unresolved.
- Full rustdoc assemblies needing case-sensitive aliases are ineligible for the portable `regen inspect` profile; no page is omitted or renamed to fit.

## Inspection service

Synopsis: [CLI contract](cli.md#documentation-commands).

```sh
regen inspect --root /tmp/regen-guide --inventory ASSEMBLY.json \
  --layout regen-guide --session guide-reading
```

Shared by `regen inspect` and `regen docs-dev`:

- Ready: one `regen.service-ready/1` JSON line with the actual loopback URL, status URL, entrypoints, session identity and private editor catalog path (null without source inspection).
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
- Showcase downloads keep their inventory-bound bytes. CSV uses `text/csv` and TSV uses `text/tab-separated-values`. JSON Lines keeps the producer's `application/jsonl` or `application/x-ndjson`. The separate element trace is served as `application/json`.
- Open the printed URL to follow saved changes. The preview keeps your page and scroll position across rebuilds. A failed edit leaves the last successful page visible with the diagnostic. Correct the source and save again. The live preview opens source files and external links in separate tabs.
- Installation or publication uncertainty: stops instead of retrying.
- **Open snapshot** opens a fixed `/g/GENERATION/` URL. The server keeps the current and previous generations. Navigating to a retained older HTML page in the browser returns to the live preview. Expired pages return 404 with a link back to the preview.
- Idle discovery: exact byte hashes and the selected Markdown file set, once per second; unchanged documents are not renormalized.
- `--inputs-root DIR`: explicit `pages.json` and prepared controls. `--resource-root DIR`: renderer resource root. `--source-routing FILE`: routing file, relative to the input root. `--http IP:PORT`: listener, default `127.0.0.1:0`.

### Source catalog

The default session keeps each generation's pages without records. The ready line's catalog path is null. For source inspection, select `--evidence complete`. Each generation then keeps its index, page reports, adapter record and native inputs in a private directory. `editor-session.json` names the generation and describes its bound sources. The service never exposes these files over HTTP.

If the selected capacity refuses the records or catalog, the service prints the quantities and serves the generation without a catalog. No earlier catalog stays current. ReGen refuses `--mode` and names its replacement.

Authored templates have precise source locations. Live guide catalogs can identify the Markdown range for a bound element. A document-only binding opens the file without selecting a range. See the [editor catalog](cli.md#private-editor-catalog).

The landing page and guide have separate reports. For a live landing page, the editor matches the private landing catalog to the current session, generation and `landing.html` source. `native-inputs/landing/showcase-sources.json` binds the catalog digest to the captured inputs, record and checkout implementation files used for navigation. It identifies contributors to the figure, not exact byte origins for individual drawing elements.

## Page selection

`docs/guide-pages.json`, format `regen.guide-selection/1`; unknown fields refuse with `docs_selection`:

- `pages[]` in the [selection schema](../../crates/regen-cli/contracts/guide-selection.schema.json): `source` (root-relative Markdown), `title`, `slug` (`""` is the entry page), `id`, optional `description` and optional `features` (an ordered array of build feature names used by the page and its examples). The page template receives `page.data.features`, empty when omitted. Every product package needs a row with `source` `MEMBER/README.md` and `id` `crate-NAME`, or the assembler refuses.
- `groups[]` optionally orders page IDs under named headings in ReGen 2.2. See [the shell context](component-libraries.md#use-a-library-shell-and-its-assets). Projects targeting 2.1.0 keep navigation in a separate resource.
- `supplementary_roots`: at most 8 directories. Every other `.md` below them becomes a page with `id` and `slug` `source-PATH` (path without `.md`, `/` as `-`, lowercase) and title `PARENT: first heading`. Symlinks refuse.
- `excluded_components`: at most 128 lowercase names. A directory or file with that name, or one starting with `.env`, is skipped below the supplementary roots and cannot be named by a retained showcase artifact. `supplementary_exclusions` skips names only during page discovery.
- `missing_links`: `"refuse"` (default) or `"placeholder"`. Supply a string, never an object or `null`.
- `glossary`: optional `{source, page}`: the glossary file and the id of the page it fills ([Glossary and term help](#glossary-and-term-help)).
- `title`: optional site title, one line of 1 to 200 characters; absent: `Source documentation` (`ReGen` for ReGen's own guide). It is `project.title` in the page shell and the prefix of each page description.
- `includes`: optional, at most 256: `{NAME: {"source": PATH}}` for a Markdown fragment, or `{NAME: {"template": PATH, "data": PATH, "format"?: "json"|"toml"|"yaml"}}` for a Tera template rendered in the plain-text context (no autoescape) with the data, read by ReGen's readers, as `data`. Both forms accept an optional `defines` declaration. Names are IDs; paths are portable and relative to the source root. See [Includes](#includes).

### Resolve missing links and prepared settings

With `"placeholder"`, a genuinely absent local Markdown link or image target appears as text, never a broken hyperlink or synthetic file. A linked but unselected Markdown file is present: the guide retains it as exact source text (`.md.txt`) without rendering it. The publication link check refuses placeholders.

`regen run --json` returns `missing_links`, `unresolved_references`, `unresolved_targets` and `warnings` in the `guide` object. Each warning names the `source`, one-based `line`, original `url`, `kind` (`image` or `attachment`) and resolved `target_source`. Repeated uses have separate entries. Prepared builds list the same occurrences in `adapter.json` under each page's `rewrites`.

`docs-dev` prepares `title` and `includes` as `guide-settings.json` (`regen.guide-settings/1`: `format`, `title`, `includes`). `regen documentation` reads it from `PREPARED_INPUT_ROOT` when present. `scripts/documentation.py` writes it when the selection has either member. Invalid settings yield `docs_settings`.

### Budget for discovered pages

The repository documentation assembly selects at most 96 pages. This guide also discovers Markdown under `crates`, `examples` and `extensions`. Each extra page counts toward the editor catalog budget when using [`docs-dev --evidence complete`](../edit-from-browser.md#prepare-a-live-guide). Guide projects apply [the project limits](component-libraries.md#set-rendering-limits) after supplementary discovery.

| Editor catalog bound (observed) | Value |
| --- | --- |
| Admitted by `docs-dev` | The index `regen-site.json` and all `regen-site-pages/*.json` files share 256 MiB under the default `large` or 16 MiB under `--capacity bounded`. |
| Warning | The diagnostic names the budget that prevents source inspection for this generation. Pages remain available without a catalog. Check [Tuning size limits](workload-size.md) before rebuilding. |
| Cost with the maintained shell | About 171 KB per page plus 3.75 KB per page for every page in the guide, before body text |
| Earlier measurements | The reports occupied 15,614,973 bytes for 39 pages and 21,926,820 bytes for 51 pages. Both fit `large`. Only the smaller set fits `bounded`. |

## Includes

Put one include name in a fenced block with the info string `regen-include`. The fragment replaces the fence. ReGen parses it as Markdown of the including page, resolves links from that page, applies glossary annotation and marks rewrites with `included: NAME`.

- Closed reads: only the files an include declares, captured through the source root (watched by `docs-dev`). A `defines` declaration requires the include. Other includes are read only where embedded. Ceilings: a Markdown source and a rendered fragment at most the Markdown source ceiling; a template and its data at most the attachment ceiling.
- Refusals (`docs_include`): an undeclared name; a `regen-include` fence inside an included fragment (no nesting); a fragment that is not UTF-8; a template error (named with its template). Data errors keep the reader's code (`toml_syntax`, `duplicate_key`, …).
- Included heading anchors are distinct from the page's and from earlier includes' (`-1`, `-2`, as for repeated headings). Included headings join `contents` after the page heading they follow, with `generated: true` and `included: NAME` and no source byte range.
- Record: `adapter.json` `pages[].includes[]`: `name`, then `source`, `sha256`, `bytes`, or `template`, `template_sha256`, `data`, `format`, `data_sha256`, `data_bytes`; and `output_sha256`, `output_bytes` of the Markdown that was parsed. `adapter.json` `settings` repeats the prepared settings.

### Identifier links

An include can declare `"defines":{"page":"PAGE_ID","kind":"first-cell"}`. ReGen indexes its rendered Markdown before resolving references. Embed each such include exactly once on the named selected page. No other guide, companion root or text edition supplies targets. Without `defines`, the guide has no identifier index.

| `kind` | Definition sites |
| --- | --- |
| `first-cell` | Leading ID in the first cell of each table body row, optionally followed by a space and a description |
| `list-item` | Leading ID of each list item, for example `- **A-1.** Statement` |
| `cell-codes` | Each complete inline code span outside links and images in the first cell of a body row. A group can have none. |

Leading IDs can be plain, emphasized or a single code span. A final period after a plain ID is punctuation. Use 2 to 128 ASCII bytes: start with a letter, use letters, digits, `_` or `-`, and include a digit or hyphen. The fragment is `#ID-` followed by the exact spelling. The uppercase prefix separates definitions from heading and glossary anchors.

- Exact, case-sensitive matches in prose and entire inline code spans link to the selected page and fragment. Word characters, hyphens, path separators, `@` and `#` join tokens. Dotted names and `::` qualifications stay intact. Unknown tokens stay plain. `[label](id:ID)` requires a definition.
- Existing links, image labels, headings, table heads, raw HTML events, code blocks and embedded components do not acquire links. Explicit glossary references retain their targets. Identifier links do not count as glossary references.
- `docs_identifier`: correct an invalid or duplicate ID, an empty definition include, a missing or repeated placement, the wrong page or an unresolved required reference. `missing_links` does not relax these checks.
- At most 16,384 IDs or the Markdown event limit, whichever is smaller. Definition Markdown together fits the product budget. Each page charges the relative path length plus twice the ID length plus 40 bytes per reference against `normalized_bytes`. The complete page still has to fit its normal limits.

## Markdown adapter profile

`regen-docs-markdown/1` pins pulldown-cmark 0.13.6 with tables, strikethrough, task lists, math and GitHub alerts. A labeled alert keeps its links and inline markup. The summary skips block quotes, including alerts. The adapter preserves fenced code and headings and assigns deterministic IDs that distinguish duplicate headings.

This profile is separate from `commonmark0312`. Its records do not establish generic CommonMark conformance or supply original field spans.

### Math expressions

The guide renders `$...$` inline and `$$...$$` as a horizontally scrollable block. Use braced arguments for fractions, roots, accents, text, named operators and grouped scripts. The subset includes Greek letters, set and logic symbols, large operators with limits, paired `\left` and `\right` delimiters, and the `aligned` and `cases` environments. No macro definitions or external resources are evaluated.

Each expression admits up to 8,192 UTF-8 bytes, 1,024 tokens and 32 nested groups, fences or environments. Identifiers, numbers and commands each count as one token. On `docs_math`, correct the indicated token or missing argument, or split an oversized expression. The diagnostic includes the file, the Markdown byte range and the offset within the expression.

Search and page descriptions retain the TeX source. The guide project's plain-text template still supplies `agents/all.txt`.

### Render a skill page

Select a file named `SKILL.md` at the root or in a subdirectory. A leading YAML block delimited by `---` supplies `page.data.skill`. The reader uses `skill.html` when the shell exports it and the regular page template otherwise. The skill summary sits above the article. Its description also supplies the HTML description unless the page selection specifies one. Heading ranges and editor links count UTF-8 bytes from the start of the original file, including the frontmatter.

Use a nonempty `name` and optional `description`, `license` and `metadata.version`. Indent `version` under `metadata`. Display fields accept plain text, single or double quotes, and indented literal (`|`) or folded (`>`) blocks. The reader ignores other keys.

For `docs_skill`, correct the named scalar or remove a duplicate field. The fixed limits are 16,384 UTF-8 bytes for the fenced block and 4,096 bytes per decoded field, both inclusive. Shorten the block or field if it exceeds its limit.

### Route links and retain attachments

- Known relative document links are rewritten to native offline routes. Other regular-file references become exact retained source attachments.
- Media attachments `.svg`, `.png`, `.jpg`, `.jpeg`, `.gif`, `.webp`, `.webm`, `.mp4`, `.vtt`, `.json` and `.pdf` keep their file name and media type, selected by exact lowercase extension and copied byte for byte.
- Bare mailbox reference targets resolve locally first. Missing names with a listed media extension, `.md` or `.txt` are missing links; other bare mailboxes become `mailto:` links. `./` requires a local target; `mailto:` always selects mail.
- Every other attachment gains `.txt` and is served as `text/plain`: a linked source HTML template is read as source, not executed as a page.
- Directory links: a directory with an included README links that rendered page; other directories link the complete retained source listing.
- Fragments on non-page attachments are disclosed as normalization losses, not imaginary HTML anchors.

### Present prose and tables

- Task-list checkbox: named by its item text, or `Completed task` / `Open task` when the item has no text; stays disabled.
- Table scroll region: named by the nearest preceding heading (`Reference table: Credentials`), else by its ordinal on the page; a repeated name gains a counter, so region names are unique per page. No table caption syntax.
- To make a disclosure, start a block with `<details>` followed by `<summary>Plain text</summary>`. Leave a blank line before and after the Markdown body and close with `</details>` in the same page or included fragment. Both tags must be free of attributes. The adapter escapes summary text, omits comments, converts [theme pairs](#component-sources-resources-and-links) and displays other raw HTML as text.
- For inline SVG images the site renderer accepts percent-encoded `data:image/svg+xml,` URLs; the presentation controller accepts only base64 SVG data URLs. Use a local SVG file when both must read it.
- With a glossary: term marks and term references ([Glossary and term help](#glossary-and-term-help)). Without one, `[[…]]` stays text and a `term:` link refuses.
- The README uses light- and dark-background motion marks. The guide suppresses duplicate body marks in favor of its header.

## Guide shell

These controls, source disclosures, artwork and animation belong to the reference documentation shell. A `kind: guide` project uses a system-font shell without marks and ships only the components it selects.

- Brand: Cobalt and Oxide on the Mineral tokens, with the R1 mark from `examples/documentation/newbrand/`. The reading and code faces, IBM Plex Sans and Terminess, come from `crates/regen-render/src/fonts/`; capture provenance and font licenses travel with the output.
- Cobalt marks actions, links and keyboard focus; Oxide is the secondary accent. The lineage view shows held checks in green for complete coverage and cobalt blue for partial coverage. Warning orange marks refused transformations, and crimson red marks failed checks. Read the outcome label as well as the color. An outline selects an item without changing its recorded outcome.
- Artwork: the seven separately licensed ReGen marks are captured as native assets under `guide/assets/brand/`, bound in `adapter.json` and the native resource and output inventories, and retained in the source archive. Rights: "ReGen artwork" in [Licenses](../license.md).
- **Reading options**: dark by default, or choose light; more text spacing; hidden guide navigation; reset. Stored in `sessionStorage` for this tab only. With a glossary also term help (mode, experience, known topics, first use), stored in `localStorage`. These are presentation controls only.
- Without JavaScript: dark appearance, ordinary links, native contents links, native disclosures.
- The link beside the header wordmark opens the ReGen repository on GitHub.
- Navigation: eight groups in [reading order](../../README.md#read-the-guide-in-order), current page marked; disclosures **For coding agents and integrators** and **Packages and source notes**; page outline beside the article on wide screens.
- Order: within each language, unnumbered pages follow declaration order. Numbered pages come first, lowest `order` first, with ties by `id`. A shell can also select explicit ids to form groups.
- **On this page** lists section headings below the page title. Each deeper heading level moves one step inward. A page with only its title has no outline. The source path still lists the title and its original byte range.
- [Search the guide](../documentation.md#search-the-guide) finds passages in the rendered articles, including code and table cells. Opening a result reveals and highlights the match.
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
- With `--evidence complete` only (`scripts/documentation.py --evidence complete`, which passes it on): `native-inputs/`, `adapter.json`: exact native config, plaintext template captures, normalized JSON and explicit retained-path lineage; `guide/regen-site.json`, `guide/regen-site-pages/`: native guide resources, products, reports and source navigation; the complete planning and rendering inventory, of the guide only. The default assembly (`--evidence none`) holds the guide's pages and downloads and none of these; the pages are the same at both levels apart from the source binding comment a record-keeping build appends.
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

Declared admission and capacity ceilings: not an eager allocation, an OS memory guard, or whole-machine CPU or RSS guarantees. Exceeding one fails the complete build; no smaller page or API population is silently labeled complete.

| Scope | Limits |
| --- | --- |
| `SiteCapacity::DOCUMENTATION` (`LargeV2`, `regen.site-capacity.large/2`) | Default for `documentation`, `docs-dev` and `editor-session`. A build admits 16 GiB of accounted working memory, 262,144 generated outputs, 1,048,576 sources and 1,048,576 copies. Control records allow 1 MiB each. Encoded reports share 256 MiB. See [CLI contract](cli.md#documentation-commands) |
| `bounded` (`regen.site-capacity.bounded/2`) | Accounted working memory 1 GiB; generated outputs 16,384; sources and copies 65,536 each; aggregate encoded reports 16 MiB |
| Evidence and products | The evidence budget uses a base of 256 MiB for `bounded` and 4 GiB for `large`. In-memory products share one eighth of that base (32 MiB or 512 MiB), excluding streamed copies. ReGen allows one quarter (64 MiB or 1 GiB) for page provenance before report encoding. |
| WASM model | Capacity unchanged |
| Markdown adapter | Each Markdown source and each attachment may use 1/32 of the product budget. Each normalized body and its JSON record may use 1/16. The limits are 1 MiB and 2 MiB under `bounded`, 16 MiB and 32 MiB under `large`. A refusal names the ceiling, the input's size where known and the capacity that admits it. The repository assembly selects up to 96 pages. For a guide project, set `limits.max_pages`. Each page may contain 32 includes and up to 32 rendered components across the page and its includes |
| Static artifact component | Artifacts 32; relations 12 |
| Glossary | The Markdown source ceiling applies to the file. ReGen admits 2,048 entries under `bounded` or 32,768 under `large`. See [Glossaries and term help](glossary.md#limits). |
| Complete assembly | Files 65,536; per file 64 MiB, including the compressed source and observation archives; uncompressed source bytes 256 MiB; total 1 GiB |
| Link observations | Per record 64 KiB; uncompressed log 2 GiB; streamed, no whole observation graph in memory |
| Cargo subprocess | Deadline 1800 seconds |
| Service documentation profile (`regen inspect`, `regen docs-dev`) | Originals 4,096; captured input 64 MiB; output files 100,000; aggregate output 8 GiB; per resource 64 MiB; inventory metadata 16 MiB; HTTP connections 16, the native limit; process ceiling 2 GiB. HTTP bodies are file-backed, not preloaded |
| Ordinary project preview | 256 generated routes; at most 8 MiB held in memory. Site products beyond that share and copied assets use private disk snapshots. |

## Website composition

- Copy the complete generated directory unchanged into the website's selected mount. The website owner owns the enclosing link and access-control checks.
- Not required: dashboard WASM, a hosted shell or an alternate manual renderer.
- Authored Markdown, HTML templates, assets and exact source attachments stay in source control. Generated manuals are never committed, edited after generation or bundled into source releases or future release payloads. Immutable prior archives are not rewritten.

### Distribute the static files

1. Run the focused source regressions and the browser inspection recipe: [Qualification and testing](qualification.md#check-recipes).
2. Give the website owner the reviewed tree and its destination filesystem requirements. Preparation does not rebuild the tree.
