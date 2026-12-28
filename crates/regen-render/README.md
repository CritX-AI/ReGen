<!-- SPDX-License-Identifier: Apache-2.0 -->
# Source-observed individual documents

> [!NOTE]
> This package is the rendering library in the ReGen suite. For the `regen` command, install [`regen-cli`](../regen-cli/README.md) with `cargo install --locked regen-cli`. See the [installation guide](https://regen.critx.ai/guide/start/#install).

Render a report from a template and data, assemble a site or draw a diagram
from a structured description. To start from a checkout, [build a bilingual
site or a single document](#try-a-document-or-site). Select `site` for page
assembly, `scss` for Sass compilation or `diagram` for standalone HTML and
editable TikZ or CeTZ figures.

If you already have outputs and check records, use the [static artifact
viewer](#static-artifact-inspection) to inspect them or the [coverage
explorer](#coverage-explorer) to follow elements across steps. These views
display supplied findings. To trace a site's rendered pages back to source,
request complete site records.

Original ReGen code is Apache-2.0. Upstream sources and their instrumentation retain the licenses recorded in `source-provenance/manifest.json` and their vendor directories. The icons in `src/icons.rs` are unchanged Carbon Design System geometry (Copyright IBM Corp. 2016, 2023, Apache-2.0); `src/icons.provenance.json` records their upstream paths, commit and digests, and the workspace `NOTICE` carries the attribution.

## Static artifact inspection

`showcase::render_fragment` renders the closed
[`regen.static-showcase/1`](contracts/static-showcase.schema.json) model over
previously computed artifacts. `FORMAT`, `SCHEMA_ID` and `SCHEMA` expose the
maintained contract. Hosts register the shared viewport, diagram and showcase
CSS/JS once; rendering does not execute transformations.

Each artifact has an ID, label, role, media type and SHA-256. Its body is exactly
one of:

- Inline `content`: exact UTF-8 bytes, digest-checked by the renderer, with an
  optional local `href` for downloading the same artifact.
- External `bytes` and local `href`: host-captured byte count and download
  location, with no `content` field or invented preview. Panels show the digest
  and byte count, download-only links and the external-content boundary.

The producing host owns source admission, complete capture and inventory binding
for external assets. The component neither fetches nor verifies their bytes.
It validates the declared body shape and metadata, local href syntax, identities
and relation endpoints. A digest does not establish semantic qualification.
Large provenance/control records can remain inspectable without embedding
megabytes into every page. Small inputs, outputs and checks can stay inline.

Keep one showcase to 1–32 artifacts, at most 12 relations and at most 32 notes.
Relation labels are verbs of 1–14 characters, and related artifact labels stay
within 80 characters. The caller's byte/memory limits remain additional bounds.

### Group inputs and display the producer's checks

Relations with the same target and label describe one transformation with
several inputs. The figure gives that group one verb, one result line and one
place in the tally. The renderer refuses two different checks for the same
group. A relation without a check appears as not checked.

Supply at most one producer-computed `check`: an `outcome` (`held`, `refused`,
`failed` or `unchecked`), a `title` naming the claim in two or three words,
a one-sentence `summary`, an optional `evidence` artifact ID and up to six
`facts`. The renderer neither computes the check nor treats it as acceptance.

Three optional assessments describe what the transformation carried:

| Field | Meaning |
| --- | --- |
| `measure` | Input units carried (`covered`) out of `total`, with a `unit` |
| `reversible` | `bytes`, `values` or `none` |
| `parts` | Up to 64 entries, each `carried` or `omitted` with a `detail` |

The heading describes the figure. One row per checked transformation shows
its outcome icon, claim, `covered/total` and a mark for
assessed reversibility. The outcome word, the measure and the reversibility in
words are part of the row's name, out of sight on screen and printed in place
of the compact cells; no tip shows them. A `failed` outcome reads "Not held".
One quiet line names the unchecked transformations. A tally with a meter
counts each outcome.

### Fit the lineage to its frame

Within `.rgs-layout`, style the named `data-rgs-part` regions:
`header`, `results`, `drawing`, `key`, `tools` and `levels`. A part
with no content may be absent. The drawing holds the lineage or its selected
detail; the key and tools stay with it in full screen.

The default `auto` layout puts the header beside the results when the showcase
is at least 46rem wide. The tally follows the results, and the drawing spans
both columns. At smaller widths the tally stays with the header, and the
drawing, key and tools precede the results. Set `data-rgs-layout="stack"` on
the host to keep this order at every width. Without script the reader gets
the stack with static levels. Layout is not part of the retained manifest.
Preserve document order: it is also the reading and keyboard order.

Every related artifact is a name chip. Every
transformation is an orthogonal run that carries its verb, outcome icon,
`covered/total` and reversibility mark at one place, just before its target.
The figure is placed natively in up to three arrangements, and the frame width
picks one without script:

| Arrangement | Shows | Placement |
| --- | --- | --- |
| `wide` | while names and verbs render at 11.5 pixels or more | ranks left to right, lanes top to bottom |
| `mid` | when `wide` would fall below that | ranks top down, siblings side by side; connected parts that do not fit within 600 pixels beside the first move below it |
| `tall` | when `mid` would fall below that | one indented column |

An arrangement is written only when it is clearly narrower than the one before
it. The one shown grows with its frame until names reach 15.6 pixels. The
narrowest never shrinks below 11.5 pixels; it scrolls inside its frame instead.

In the layered arrangements a chip sits in line with what first feeds it, so a
chain reads as one straight line. A run is straight where source and target
align and otherwise has at most two bends. Several inputs of one transformation
merge into one run just before the target. A run that reaches back over other
ranks takes a lane of its own instead of a rail around the figure. Runs leave
and enter a chip at distinct ports, ordered so they do not cross. A name wider
than about fourteen characters takes two lines in a chip of the common height.
Where the chips of one figure differ in kind, each carries a kind icon: data,
document, template, evidence or refusal record.

### Inspect a step or its original bytes

Select a result or a verb to replace the lineage with its step: breadcrumb,
recorded sentence, and omitted parts. A step whose check names a `view`
shows the source and destination models joined by rules. Open its adapter
to see the adapter's rules. The level scrolls within the same viewport.

Opening, changing level and closing leave the document height unchanged.
Focus moves to the breadcrumb and returns to the row or verb
it came from; Escape goes back one level and then closes; a press elsewhere
closes it. A link to `#<scope>~level-<view>` opens that level.
Without script every sentence is in its transformation's record and every
level follows the lineage as a figure of its own; print keeps both.

By default, selecting a chip highlights related items in place. Turn on
**Trace raw bytes** to list all retained artifacts, reading notes and the
meaning of each mark. Selecting a chip now opens its record inside the frame
without scrolling or reflowing the page. Use the arrow keys to follow the flow
from a focused chip and Escape to return focus.

Print retains the result lines, figure, transformation records, every level
and an artifact index with SHA-256 digests.

### Bind marks and records to the host page

Outcome colors come from `--rgs-held`, `--rgs-refused`, `--rgs-failed` and
`--rgs-unchecked`. Each outcome also has its own icon and word, so color is
never the only cue. Reversibility and kind marks stay in ink.

`regen_render::icons` holds the marks: twenty-one unchanged Carbon Design System
icons, ten of them for the diagram reader's controls, with `Icon::svg` for inline markup and `Icon::placed` for use inside
another SVG. `icons::PROVENANCE` records the upstream path, commit and SHA-256
of each icon.

Artifact IDs retain Core's full 128-byte grammar. Each record binds
`data-rgs-record="artifact:<SHA-256 of the ID>"` to its unchanged
`data-showcase-artifact`; browser selection uses that mapping. Reordering
artifacts does not change these IDs. Identifier hashes are not payload digests.
`render_fragment_with_palette` validates a supplied diagram palette; the flow
stays neutral and paints outcomes only.

Without JavaScript, both flows, every transformation with its outcome word and
every record remain in the page. Inline HTML uses the native
text-only projection; exact originals are download-only. A separately generated
active application requires its owning host's explicit admission.

## Full screen

Choose **Enter full screen** to enlarge a figure without losing your place.
A diagram keeps its current view and inspector; a showcase or coverage
explorer keeps its selection. An exploration shows the scene beside the
current moment, or above it on narrow screens. The moments list and transcript
remain available.

Press Escape or **Exit full screen** to return to the same place in the
article. If browser full screen is unavailable, the figure fills the viewport.

## Coverage explorer

`regen_render::explorer` (feature `diagram`) opens on **Chain overview**.
Choose **Step coverage** for counts and outcomes at each step, or **Element
trace** to follow recorded links across artifacts. The trace groups elements by
container, including its members, and shows rules on the links. Read step
verdicts at the step heads, not in the link key. **Text view** lists the drawing.

An article shows up to 16 individual elements and 12 link bundles before
folding. [Full screen](#full-screen) shows up to 32 of each, with at most six
bundles per step. Select a fold to follow the remaining links. **Details**
opens the selected path below a narrow board.

### Build a scene from trace and metrics records

The explorer presents a closed [`regen.coverage-scene/1`](contracts/coverage-scene.schema.json)
`Scene` without computing new findings about the run. `FORMAT`, `SCHEMA_ID`,
`SCHEMA`, `COMPONENT_CSS` and `COMPONENT_JS` expose the contract and component.

`explorer::from_records(trace, metrics, checks)` fills a scene from records a
measuring host computed: a `regen.element-trace/1` or `/2`, a
`regen.transformation-metrics/1` or `/2` record or `-set/1` or `-set/2`, or both
([transformation metrics](../../docs/agents/metrics.md)). With a trace the scene
holds one cell per listed element and one per group or run of units the trace
totals without listing. An end marked `outside_elements: true` counts units
outside the measured source elements; its source cell's kind names the unit.
With metrics alone it shows files and step accounting; no element can be followed. Every count shown comes
from a record; a count of what the reader selected is worded as a selection.

A showcase offers the explorer when it names its records under the optional
`explore` member (`trace`, `metrics`: artifact IDs with inline content). The
lineage then carries one entry, **Explore** (`explorer::ENTRY`), that
opens a fitted **Chain overview** in the figure's place. `#<showcase>~explore~<element>`
opens that element's trace. A showcase without `explore` carries no explorer byte.
`Scene::embedded` writes the scene and its icons for the component.
`Scene::tables` writes the coverage records as static content: a statement of
the listing, the totals of each transformation, and closed disclosures holding
paths of up to 48 listed source elements and every metric with its value,
basis, scope and checker. A page without script keeps these records and
never shows the entry.

### Read a metric and trace an element

Read the three evidence symbols from left to right: what the metric uses,
what it covers and who checked it. **Metric key** lists the symbols.
Hover, tap or focus a group for the explanation; use Up and Down to move
between rows and Escape to dismiss it. **Producer only** identifies a result
the host did not recheck. **Declared** identifies supplied data.

Choose a step below the board to filter the views. The trace keeps the path
and marks that step. Select **All** or press the step again to clear the filter.
Press an outcome in the key to highlight it. **More tools** holds controls
that do not fit beside the tabs. In a short frame it also holds the step row,
key and selection; pressed icons in the bar clear each active choice.

Select an item for its card and **Details** for the recorded path, conditions
or measures. Open a joint to compare the step on facing pages or a file to
browse its containers. The scene identifies sampled or grouped listings. In
a large container the index shows the current window among its direct members.

| To navigate | Action |
| --- | --- |
| Page through members | Brackets [ and ], or comma and period |
| Visit and open entries | Up and Down, then Enter |
| Follow recorded links | Left and Right, select a highlighted counterpart or choose a branch |
| Return to a parent | **Up**, Escape or Backspace |
| Return to a specific level | Select its frame or path name; **Enclosing levels** lists folded names and Escape closes that list first |
| Return to the opening overview | Home |

Press the overview before using the wheel or a pinch to enter and leave.
An element carried into the last file stays there without a forward control
or end plate. If the record says an element ended at a step, a plate gives
the outcome, step and recorded rule or reason. Other branches remain available.

### Hosting the explorer

Give the root a unique `id` and `data-regen-showcase`. Put `Scene::embedded`
and the **Explore** entry (`explorer::ENTRY`) there. The component
mounts roots present when its script runs. For an inserted or reinserted
root, call `window.regenExplorer.mount(root)`; other roots are untouched.

```html
<figure style="height: 26rem">
  <div id="chain" class="regen-showcase" style="height: 100%; margin: 0" data-regen-showcase
       data-rgx-return="Back to the chain" data-rgx-address="host">
    <!-- Render Scene::embedded and explorer::ENTRY here. -->
  </div>
</figure>
```

`data-rgx-return` supplies both the visible label and the accessible name
at every frame width. Omit it for the close icon. Set the attributes before
mounting. `root.rgxExplorer.open(part)` opens the explorer or shows a new
part in the open figure. Omit `part` to resume.
`close()` returns focus to the opener. `unmount()` closes, releases the route
and hides the entry; removing the root also unmounts it.

### Restore a reader's place

A part is stable within its scene. Store it as an opaque string and pass it
back unchanged. `''` opens the unfiltered overview. An unknown part also
shows the overview. The last `rgx-change` reports the part actually shown.

- `step:<id>` selects a step, `step:<id>:<rule index>` its rule, and
  `step:<id>:outcome:<section>:<state>` a spine outcome with Details open.
- `file:<id>` opens a file and `container:<id>` opens a container.
  `element:<id>` selects a member there with its recorded ending, if any.
  A bare element ID opens its trace instead; `view ` distinguishes a place
  that matches a bare ID.
- `question:<key>` opens `account`, `omitted`, `difference`, `rules`, `trace`
  or `find`. Trace and find require element records. Append `|<place>` to
  restore a recorded selection. An inspection without its own address reopens
  the question, including the element on a trace.
- `card:<selection>|<page>` keeps a page open with another card or no card.
- `filter:<id>` restores a step filter. Append `|` and the place within it
  to restore both. An empty filter ID means all steps.

Listen on the root for three bubbling events. Each carries `{part}` in
`event.detail`, in the same form `open` accepts. `rgx-open` fires after
opening, then `rgx-change` for the initial part and each different addressed
part. `rgx-close` carries the last part after the return. For example:

```js
const root = document.getElementById('chain');
root.addEventListener('rgx-change', e => showChainAddress(e.detail.part));
root.addEventListener('rgx-close', () => showChainAddress(null));
```

### Coordinate routing and keyboard focus

By default the component replaces the fragment with
`#<root id>~explore[~<encoded part>]`. A mounted root follows that address on
arrival, Back, Forward and reload, and closes when the page moves to another fragment. On a page where the host routes any explorer, give every root `data-rgx-address="host"`. With `data-rgx-address="host"` it neither
reads nor writes the address: the host calls `open(part)` or `close()` from
its own route. Escape exits full screen first, then steps out of the current
tool, container, pose or question drill-down; at the top it closes. Do not
capture Escape. An unused Escape bubbles to the page.

When the frame covers the viewport the explorer contains focus and makes
the surroundings inert until it returns. Size the root, not the dialog.
**Explore** opens the comparison for a single step, or resumes the reader’s place in a longer chain. The top level reports `part: ''` in either case. Opening a part or returning home keeps the reader’s choice of Text view.
Apart from the documented entry, do not query, style or observe controls inside the root.
`root.rgxExplorer.camera.homed` remains available to read: it is false during
a held look-around and true again when the view recentres.

### Inspect a generated scene

The `coverage_scene` example prints the scene of supplied records; a dash
stands for no trace:

```sh
cargo run --locked --offline -p regen-render --features diagram \
  --example coverage_scene -- TRACE.json [METRICS.json]
```

`regen measure --explore` writes a self-contained page with this component.
`tests/coverage.browser.mjs` checks it in a real browser and is run by hand:
[qualification](../../docs/agents/qualification.md#native-diagrams-and-static-showcases).

To inspect a template render, `regen_render::template_measure` (features `html`
and `tera`) produces the same metrics record and trace step from the engine's
observations. A scalar context value counts as carried when an output expression
read it and wrote report bytes. The measurement reads each recorded range back
and compares it with the value's text. It excludes member names, containers and
the document.

## Add reading and review tools

### Authored stories and illustrations

Open a scene and its story together in [Full screen](#full-screen).

The optional `exploration` feature exports
`regen_render::exploration::{render_fragment, render_fragment_with_context, COMPONENT_CSS, COMPONENT_JS, DATA_SCHEMA}`.
It supports ordered moments, passive byte-bound SVG scenes, phase/anchor records,
bounded cyclic investigations and complete teaching feedback, without execution
or approval semantics. Native `regen-exploration` documentation fences use the
same API. See [the exploration guide](../../docs/agents/exploration.md) for the closed
schema, exact local commands, safety limits and no-JavaScript/print transcript.
The explicit exploration context call also takes a `heading_level` from 1–4
after the viewport context; the native writer derives successive child headings.
The convenience fragment call retains level 3.

### Glossaries and term help

The optional `terms` feature exports `regen_render::terms`: the closed
`regen.glossary/1` format (`Glossary::decode`, `SCHEMA`), a deterministic matcher
of every written form (`Glossary::page`, `Page::scan`), annotation of one run of
prose into escaped HTML with inert term marks and explicit references
(`Page::annotate`), the glossary page (`Glossary::render_page`), and the browser
term component (`COMPONENT_JS`, `COMPONENT_CSS`, `Glossary::data_script`) with
its off, hints and links modes. It selects no dependency. The format, the
recognition rules, the guide option and the component are in
[Glossaries and term help](../../docs/agents/glossary.md).

### Review pages

Enable `regen-render`’s `review` feature to render an offline page with `review::render(&Page, cancel)`. Supply the draft Markdown, its provenance, and the attributed notes with their resolved byte ranges. Notes without a location retain the reason the caller supplied. Rendering does not judge the draft, resolve a quote, or save a session.

The studio host can serve `review::STUDIO_HTML`, `review::STUDIO_CSS` and `review::STUDIO_FONTS` alongside its own controller. Review records, comments and changes to a session belong to the host, not to ReGen’s CLI or MCP server.

To fill the shell’s `#blocks`, call `review::render_blocks(markdown, cancel, |block| { … })`. The callback receives each block’s ID, kind, half-open byte range, inclusive line numbers, section number (if any), and rendered HTML. The HTML uses the offline page’s policy: raw HTML is escaped, images are not fetched and unsupported destinations are not links. A successful call returns the counts of those substitutions; discard any partial blocks on error.

## Try a document or site

Build the German and English reading site in [`examples/site/`](../../examples/site/)
from `regen.site-config/1`, one HTML template and one local CSS asset. It needs
no includes, imports, scripts, remote fonts or private assets. The separate
`site_consumer` example checks the API against the CLI.

From the repository root, build the CLI with just `site`. The default CLI
build also includes this feature:

```sh
cargo +1.100.1 build --locked --offline -p regen-cli --no-default-features \
  --features site --bin regen
./target/debug/regen site --config examples/site/site.json --output target/site-example
```

Open `target/site-example/index.html` directly in a browser. The default language
is German; the English home is `target/site-example/en/index.html`. Each locale
has a home page and an editing guide. Page links stay within the current language;
language links select the matching translation. Offline mode points to real
relative HTML files, including from nested pages. `https://example.invalid/` is
placeholder canonical metadata, not a service to contact or a deployment claim.

### Change the example

| Source, relative to `examples/site/` | What to edit |
| --- | --- |
| `site.json` | Languages, translation IDs, localized routes and declared resources |
| `de/home.json`, `en/home.json` | Home-page titles, descriptions and body text |
| `de/edit.json`, `en/edit.json` | The editing guide in each language |
| `de/site.json`, `en/site.json` | Navigation, skip-link and footer labels |
| `shared.json` | Shared source-directory label value |
| `page.html` | The complete page structure, navigation and language links |
| `site.css` | Local screen and print styling, copied to `assets/site.css` |

Change a source file, rerun the command, then reload the browser. Do not edit the
generated HTML: each successful installation replaces the **entire output
directory**. Keep unrelated files outside that directory. Configuration resource
names resolve relative to the config file's parent, within the authorized host
root (the working directory unless `--root` is supplied). Explicit
`--source NAME=FILE` overrides use root-relative file paths. If you later add
template includes/imports, declare those resources with `--source`; the engine
does not scan directories or load an undeclared template.

The selected page JSON is the existing `page` context object, unchanged.
`page.title` and `page.description` are required strings. This example authors
a `data` member containing `heading` and `sections`, read as `page.data.heading`
and `page.data.sections`; `data` is not a new wire format or an engine-added
wrapper. Locale JSON is `site`, shared JSON is `shared`, and generated
`navigation`, `alternates` and `assets` provide links for the current output
location. Interpolation remains escaped; the example needs no raw-HTML trust.

### Render only one document

The independent [`examples/document/`](../../examples/document/) contains only
authored `data.json` and a self-contained `page.html`. Using the CLI built above:

```sh
./target/debug/regen render --input examples/document/data.json \
  --template examples/document/page.html --output target/document-example
```

Open `target/document-example/index.html` locally. This is one document, not a
one-page site: no site config, routes, locale resources or generated site metadata
are needed. Its HTML template owns the language, browser title and inline screen
and print styles. There are no scripts, network requests or external assets.

The JSON object is the direct template context: `{{ name }}` reads the authored
root `name` field, and `{% for section in sections %}` reads the root list.
`data.json` deliberately has no `title`, `description` or `page` member. These are
not required by `render`; choose your own fields and reference them directly.
The site namespaces described above are specific to `site`, not added by
`render`. For example, `{"name":"Ada"}` works with a document template containing
`{{ name }}` without any other input fields.

Edit `data.json` for content or `page.html` for structure and styling, rerun the
command, then reload the generated document. The **entire output directory** is
replaced. Text interpolation remains escaped; this example needs no raw-HTML
trust. If you add includes or imports, supply each prerequisite by its exact
logical name with `--source NAME=FILE`; files are not discovered automatically.
Both commands require the `site` feature, included in the default CLI build.
The explicit `site-build` command and library APIs remain available.

### Reuse a report composition

[`examples/build-report/`](../../examples/build-report/) composes a styled
three-step diagram and table from a reusable Tera macro, a shared
stylesheet and direct JSON context. The same template shows the routes of a
bilingual site or the review decisions in the report starter.
The page works offline without JavaScript and retains native render observations
separately. Quoted SVG `x`/`y` interpolation is admitted for `text`/`tspan` only;
unquoted values, event attributes and script/style interpolation stay refused.

### Optional traceability inspection

For a site, `--json` lists the installed paths, media types, byte lengths,
digests and logical asset names. For the source-rich site index, build with
`--evidence complete` and read `regen-site.json` from the private run record
under `.regen/runs/OUTPUT/regen-evidence.zip`. Its `regen-site-pages/` members
contain the per-page traces. For `render`, the primary is `index.html` and the
native template observations are in `regen-render.json`.
Reports retain source/renderer observations without adding inspection controls
to the document.
Generated controls are not authored original sources or independent proof. See
the [baseline guide](../../docs/agents/cli.md) for controls, bounds and recovery,
and [site capability](#optional-multilingual-site-capability) below for the
detailed site contracts. Reports and rendered pages do not establish
qualification or acceptance.

## Reusable interactive diagrams

Use [Full screen](#full-screen) to inspect a view without leaving the diagram.

Enable `regen-render/diagram` for the separate authored `regen.diagram/1` model.
Fifteen layout kinds cover architecture, decisions, states, trees, high-level
platforms, data flow, Kanban, deployment, dependencies, UML, database schemas,
architecture deltas, loops, exploded physical assemblies and assurance cases.

`diagram::render_fragment` produces a bounded SVG/semantic-HTML component from
captured bytes. Use `diagram::render_fragment_at` with the enclosing heading level to
place a view title inside an article without skipping a heading. The host supplies shared `viewport::COMPONENT_CSS/JS` before the
diagram resources and local fonts once. `diagram::render` and `diagram::provider` provide the native complete-output
path: self-contained HTML, an exact input copy and a bound rendering receipt.
The ordinary CLI entrypoint is `regen diagram`.

Use `diagram::publication::render_images` for standalone SVG or PNG (`diagram-png`).
`diagram::Config.background` defaults to `diagram::Background::Transparent` when
omitted in JSON. Choose `diagram::Background::Paper` for an opaque canvas.
`system` and `light` select colors for a light page; `dark` selects colors for
a dark page. The SVG from `diagram::render_view_preview` uses the same background
setting with the appearance from the preview context.

### Follow a linked assurance case

For a set of assurance cases, `diagram::gsn::transform` accepts the descriptor
and captured originals and returns a standalone diagram and source trace.
`regen gsn` installs both. The page opens the whole argument in **Map**. Choose
a box heading to examine one case, then **Up** to return to the previous map
position. Child headings follow the links from the case you opened. Select
a node or relation and choose **Inspect** for its focused diagram, or switch to
**Outline** for the text. See the [linked case contract](../../docs/agents/diagrams.md#linked-case-input).

A diagram with only assurance-case views opens as an outline. Open a claim to
read its support, or use **Open all** or **Close all** in its first row. **Case key** counts
distinct elements by type and status; choose an entry to highlight its rows,
or choose it again to clear. **Diagram** draws the selected element at reading
size; **Outline** returns to its row. The full outline prints, including every
evidence path and SHA-256. An embedded source-link note names a retained copy
under `../assets/source/` and counts toward its view’s eight notes. Standalone
pages show the citation without a link.

### Navigate views and inspect components

Child links form a bounded acyclic navigation graph. All views and full records
remain available without JavaScript. Choose the top-bar title to see the views
and, from the third level, the path. The left arrow labeled **Up to** followed
by the parent's title returns one level. Navigation leaves the source unchanged.
This presentation does not replace `regen.graph/1`, create evidence bindings
or establish execution, reversibility or acceptance.

The shared viewport fits its container while retaining native world and export
dimensions, local scrolling, pan and zoom, a relationship and selection minimap
and contextual source access. `render_fragment_with_context` accepts closed
`viewport::Context` defaults and per-view overrides. Reader options are
independent of authored bytes and native palette frames. Exploration uses the
same camera and keeps supplied SVG inside its isolated image boundary.

Other diagrams print every drawing and its records and open fitted to the frame. Graph fragments carry up to three
arrangements; the column chooses the widest that fits. The bottom bar holds icon
controls in fixed places: **Zoom out**, **Zoom in**, **Fit the whole drawing**,
**Back to the opening view**, the minimap and, at the right, **Text and settings**.
A control that cannot act is dimmed and stays focusable. The minimap shows only
while the drawing is cropped. Structured and spatial layouts open at their top left.
Magnify to inspect small print, drag to pan and choose **Fit the whole drawing** to return. A swipe scrolls
the page; tap first to pan and pinch the drawing.

Select a component to read its name, kind, description, neighbours and
authored child link inside the same frame. The drawing and detail share
columns from a frame width of 880 px, or rows in a narrower frame, between the
top and bottom bars. Drag the divider to resize the details; Escape clears the
selection. **Key**, the information icon, opens the line key. **Text and settings**
holds **Color key**, display options and, in a diagram with a top bar, the notes.
Otherwise the notes appear below the drawing. The complete
component and relationship source replaces the drawing, until **Return to canvas**.
See [authoring, examples and limits](../../docs/diagrams.md).

## Bounded upstream conformance regressions

Run the first-party APIs offline against independent upstream expectations.
Every listed case is required. An unselected case contributes no passing result.

The html5lib and CommonMark material is pinned, not carried: the repository
keeps the source revision, archive URL and SHA-256, license, attribution and
the SHA-256 of every file used, and no upstream file.
`python3 scripts/materialize_upstream.py` downloads the pinned archives,
verifies them and writes the files into the git-ignored `.regen-upstream/`
directory. Until then `tests/upstream_html.rs` and the corpus test of
`tests/upstream_commonmark.rs` are ignored tests, reported as not run with
that command as the reason, never as passed. `tests/upstream_pins.rs` always
runs and checks the pins.

| Suite | Pin and license | Required selection and API |
| --- | --- | --- |
| [html5lib-tests](https://github.com/html5lib/html5lib-tests/tree/9329e64694e7835d0dcff9811e22856ef6ad16f9/tree-construction) | `9329e64694e7835d0dcff9811e22856ef6ad16f9`, MIT | All 1,796 cases in all 60 tree-construction files and 3,553 scripting-mode runs, in document or stated fragment context, through `html::parse` |
| [Tera 1.20.1](https://github.com/Keats/tera/tree/4e5145e2231c7b7b5939b1aa4bc85789a8a75fcd) | `4e5145e2231c7b7b5939b1aa4bc85789a8a75fcd`, MIT | 32 original input/expected tuples through `template::render`: 24 plain-text expressions and 8 untrusted HTML-text cases |
| [CommonMark 0.31.2](https://github.com/commonmark/commonmark-spec/tree/9103e341a973013013bb1a80e13567007c5cef6f) | `9103e341a973013013bb1a80e13567007c5cef6f`, CC-BY-SA-4.0 | All 652 official examples, original and normalized Markdown rendering, through `regen_formats::render_markdown` and the independent HTML parser/tree comparator |

### Compare HTML trees and account for known differences

The HTML corpus inventory and exact known-divergence list live in
[`tests/upstream/html5lib/`](tests/upstream/html5lib/); the pin is in
[`tests/upstream/sources.json`](tests/upstream/sources.json) and its
[`NOTICE`](tests/upstream/NOTICE) states the license and attribution.
Materialization copies `LICENSE` and every `.dat` file under
`tree-construction/` byte-for-byte. Each materialized file's size and SHA-256,
and each file's case count, are checked before the cases run. The pin predates
the tree-construction suite's migration to WPT: current html5lib-tests no
longer includes these files.

The HTML profile uses declared recovery and each case's document or fragment
form. A stated scripting flag selects that mode; a case with neither flag runs
in both scripting modes. It covers HTML, SVG and MathML contexts, attributes,
template contents, tables, adoption-agency formatting, doctypes, entities and
script-data parsing. The test formats the real normalized DOM into upstream
tree notation and compares every tree, while also checking original-byte
preservation. The test requires 3,549 matching trees and [four differences](tests/upstream/html5lib/divergences.json)
by file, one-based case and scripting mode. Two expected trees depend on scripts
changing attributes; two depend on `document.write`. The parser executes none
of them. Any run entering or leaving the list fails the test. The comparison
does not cover diagnostic wording or coordinates, layout or browser behavior.

`tests_innerHTML_1.dat` case 76 checks an ignored `input` start tag in a
`select` fragment. The token stays in the source ledger. The in-body correction
leaves table, template and foreign dispatch to the pinned builder. In
`webkit02.dat` cases 45–48, the sink clones the selected option's children
on implied closure or end of input. The builder does not notify the sink of
[every stack truncation](https://github.com/servo/html5ever/issues/712);
these cases do not establish all malformed-tree or live form behavior.

### Check Tera expressions and CommonMark output

Tera's [`selection manifest`](tests/upstream/tera-selection.json) names exact
one-based tuple lines in the already vendored
[`basic.rs`](../../vendor/regen-render/tera/src/renderer/tests/basic.rs);
the runner reads those independent expected strings directly, without a
duplicate fixture copy. This test needs no materialization and always runs.
The existing [`Tera MIT notice`](../../vendor/regen-render/tera/LICENSE) and the
registry archive pinned in `source-provenance/manifest.json` remain the
source/license custody. Selected cases cover
literal/scalar/array expressions, finite arithmetic and precedence, booleans,
identifier/filter rendering and HTML escaping. The explicit selection does
not cover NaN, custom host functions, trusted `safe`, optional disabled builtins,
or upstream inheritance/include/macro cases. Existing authored regressions for
those first-party contracts remain separate.

The complete CommonMark corpus is pinned in its one existing location,
[`regen-formats/tests/upstream/commonmark`](../regen-formats/tests/upstream/commonmark):
John MacFarlane's original specification attribution, the CC-BY-SA-4.0 notice,
the pinned source provenance and the byte count and digest of every original
Markdown and expected-HTML file. The files themselves are materialized, not
carried; this crate does not duplicate or modify the oracle. Once materialized,
`tests/upstream_commonmark.rs` requires all **652/652**, no
exclusions, and verifies every input/oracle binding before exercising original
and `serialize`-normalized Markdown. Each rendered HTML is compared against the
independent original expected HTML through the existing html5ever-based
`html::parse`/`html::compare`, not pulldown-cmark's own event equality.

The exact comparison profile uses declared recovery, whole-document parsing,
scripting disabled, `comments=true`, `whitespace=true`,
`attribute_order=false`: decoded text, whitespace, comments, element/namespace
structure, attribute names/values and template content remain significant;
equivalent entity spellings and attribute ordering do not. An explicit
regression challenges wrong text, attributes, structure, whitespace and removed
comments while admitting literal text quotes versus `&quot;`. No string
replacement or Python normalization hides differences. All case mismatches
are accumulated before failure. This is normalized HTML tree conformance,
not exact HTML output bytes, source-coordinate proof or browser/layout
equivalence. The Markdown feature is enabled only for this crate's tests,
not added to its default product dependency surface.


### Run the selected upstream cases

From the repository root, use the pinned toolchain and dependencies. Only the
first command needs the network, and only for the initial download. It verifies
an existing materialization offline:

```sh
python3 scripts/materialize_upstream.py --suite html5lib --suite commonmark
cargo +1.100.1 test --locked --offline -p regen-render --no-default-features \
  --features html,tera --test upstream_html --test upstream_commonmark -- --ignored
cargo +1.100.1 test --locked --offline -p regen-render --no-default-features \
  --features html,tera --test upstream_tera --test upstream_pins
```

These regression tests cover selected parser cases. They exclude browser layout and runtime behavior. See the list of suites in [format profiles](../../docs/agents/formats.md).

## Scope and selected implementations

The crate exposes individual-document APIs and `regen_core::OperationProvider`
implementations. It enables no features by default. Standalone typed encoders
need neither grammar, and the base crate requires no site, router, store, HTTP,
SQL or CritX dependency and performs no ambient resource discovery.

| Feature | Selects |
| --- | --- |
| `html` | Complete html5ever 0.40.1 tokenizer and tree builder |
| `tera` | Tera 1.20.1 grammar and renderer with default features disabled and `preserve_order`; add `html` for HTML-context rendering |
| `site` | Locale and route assembly with URL handling |
| `graph` | [Read-only graph renderer and ordinary consumer](GRAPH.md) with HTML but without site routing |

The Cargo packages are `regen-vendor-tera` 1.20.1-regen.5, `regen-vendor-html5ever` 0.40.1-regen.2, `regen-vendor-markup5ever` 0.40.0-regen.2, and the coherent `regen-vendor-pest` runtime/derive/generator/meta closure 2.9.4-regen.2. Rust dependency aliases remain unchanged. These are not stock upstream bytes. Exact source deltas and reconstruction recipes are retained under `source-provenance/`, with each unmodified registry archive pinned by download URL, size and SHA-256; the archives themselves are not in the repository (`python3 scripts/materialize_upstream.py --suite crates` fetches and verifies them). The native Tera grammar also accepts negated groups, integer test subjects and decimal exponents. The enabled builtin registry remains intact; there is no Tera2 lowering, substitute evaluator, minify-html or Oxc fallback.

## Direct APIs

Call `template::render(resources, entry, ContextInput { bytes, artifact }, policy, policy_source, limits, cancellation)`
for output bytes, explicit dependency bindings and observer events. Supply
context bytes with their source artifact and each template, include, import
or partial by logical name in `Resource`. Duplicate or nonportable names and
undeclared entry points cause rejection.

Supply at least one member of every required static include group, even in
unselected bodies. Dependencies record ordered fallback candidates and
`ignore_missing`; the native evaluator chooses among them. It rejects import
and inheritance cycles, bounds runtime include and macro recursion, limits
range allocation and rejects a zero step.

`get_env` reads only `Policy.environment` plus an explicit native default.
`policy_source: Some(Resource)` binds environment values to the matching
policy resource and exact JSON spans. `None` reports an unknown external
environment origin.

Use `template::source_units` for the static inventory of native Pest occurrences
and lexical and trivia leaves, including comments, trimmed whitespace,
unselected branches and unused macros. Syntax and typed-value roots span the
full original source; an empty source also has a zero-width lexical leaf.
Presence in the inventory does not imply execution. `validate_source` also
builds the native AST under the same local parse guard.

### Parse, compare and encode documents

- `html::parse(bytes, artifact_id, ParsePolicy, limits, cancellation)` returns the held original source, native source token/attribute/state-transition inventory, diagnostics, quirks and normalized DOM. Document and explicit namespace/local-name fragment contexts carry attributes, scripting and form-ancestor context. `Recovery::Strict` rejects native diagnostics; `DeclaredRecovery` retains them. `source_units` inventories original leaves independently of normalized values and synthetic/implied nodes.
- `HtmlDocument::serialize()` is the actual source-preserving byte view, not DOM serialization. `html::minify` edits only explicitly selected comment, selected optional-end-tag and interelement-whitespace intervals, records bound losses/copies, and reparses/challenges its permitted structural relation. Preformatted/raw ranges remain exact, including comments in preformatted source. Inline CSS/JS is untouched. The optional-tag policy is deliberately conservative: it need not remove every legally omissible tag.
- `html::compare` compares actual normalized trees under independent comment/whitespace/attribute-order settings, preserving raw/pre text significance. It is not a browser/layout/script/accessibility relation. Same-parser comparison is correlated evidence even when selection is independent.
- `encode::encode` consumes exact unique-key JSON with explicit `Conversion::{StringOnly,ExactJson}` and `Context::{HtmlText,JsonDocument,CssString,JsString,JsModule,PlainText}`. JSON number lexemes remain exact. CSS/JS string contexts require strings. CSS rejects unrepresentable NUL. JS module conversion rejects decimal values not exactly representable as binary64 and JSON `__proto__` object-literal ambiguity. The standalone module is `export default <JSON>;` plus LF. `embedded_html=true` rejects; standalone encoders do not authorize insertion into script/style HTML.

### Choose where HTML interpolation is allowed

Normal HTML interpolation escapes literal and concatenated strings as well as
rendered array values. The renderer checks each scalar and filter insertion,
not just context lookups. Unfiltered macros stream their original body nodes
so static markup and nested value insertions keep distinct sites. Plain text,
JSON, CSS and JavaScript do not receive HTML entity escaping.

Set `Policy.attributes` to `Deny` or select `SafeQuotedSite` for the following
quoted values:

- `class`, `id`, `title`, `alt`, `role`, `lang`, `dir`, `hreflang` and named
  `aria-*`/`data-*` values;
- `datetime` on `time`/`ins`/`del` and descriptive `meta` content with
  `name`/`property` and no `http-equiv`;
- inert SVG `viewBox` on `svg`/`symbol`, path `d` and image, video or SVG
  dimensions;
- `href` on `a`/`area`/`link` and SVG `image`, `src` on
  `img`/`source`/`video`/`audio`/`track`, video `poster` and `srcset` on
  `img`/`source`.

Quoted `script src` and SVG `use href` also require a trusted-safe grant over
all template resources and values. Use this only for source-owned, versioned
active resources. The site operation separately requires the final resource
in its declared local inventory. A trust grant neither sanitizes values nor
encodes them for a particular context.

The policy checks the complete native-decoded attribute, including static
fragments and adjacent interpolations. It checks every responsive URL under
the site resource checker's descriptor grammar. Relative paths, query and
fragment references and `http:`/`https:` are allowed. Only navigation hrefs
allow `mailto:`/`tel:`; SVG resources do not. Whitespace, control characters,
backslashes, protocol-relative URLs and other schemes cause rejection.
The check does not normalize URLs or grant raw markup trust.

The renderer rejects untrusted `safe`, dynamic tag and attribute names and
unquoted insertions. Even trusted values cannot enter script or style bodies
or event handlers. Dynamic style, unselected executable attributes, `srcdoc`,
refresh metadata and SVG animation target selection remain unavailable.
Check application code that later interprets `data-*`, metadata, geometry or
authored scripts separately.

### Derived text-only inert preview

With feature `html`, call
`html::inert::render(&document, &html::inert::Policy::TextOnlyV1, &limits, cancellation)`
on a genuine `html::parse` result. It returns a privately constructed
`inert::Rendered` with `bytes()`, `source()`, `losses()`, `provenance()`,
`native_diagnostic_count()`, `policy_binding()`, `policy_bytes()` and
`media_type()` accessors. It does not deserialize caller assertions into an
admitted result, perform I/O, fetch resources, decode raster images, or reuse
source-preserving `serialize()` as a sanitizer.

Native custody is the one existing parser-produced normalized snapshot, not a
second retained native DOM or a reparse. `HtmlDocument::tree()` now exposes that
snapshot read-only. `into_tree()` consumes the document and transfers the tree
without cloning for detached edits; clone `tree()` explicitly only when the
original parsed document must remain live. A detached `DomNode` is not an input
to the inert renderer. Public diagnostic/token metadata cannot relabel the
private source binding, original diagnostic count or original parse mode.
The serialized observation still has its existing `tree` field; ordinary
parse, source-preserving serialization and native normalization are unchanged.

The exact profile identifier is `regen.html-inert/text-only-v1`; exact UTF-8
`inert::POLICY_BYTES` declares the selected parser, whole-document mode,
namespace, complete element/attribute allowlist and policy ceilings. The result
returns those same bytes without reserializing policy JSON. An embedding owner
can bind those exact bytes and the actual implementation alongside the derived
artifact. No freely asserted label, MIME or digest grants launcher/control
trust; the source/implementation and launcher's provenance still need their
own admission. Artifact MIME is parameter-free `text/html`; an HTTP charset
belongs to the HTTP header, not artifact identity.

#### Identify retained content and explicit losses

Only HTML text, `br`, paragraphs, headings, ordered/unordered/definition lists,
blockquote, pre/code, emphasis/text formatting, div/span and table structure
are emitted as elements. Native html/head/body wrappers are removed. Retained
attributes are unnamespaced `title`/`alt` of at most 512 UTF-8 bytes and table
`colspan`/`rowspan` on td/th or `span` on col/colgroup: one to four ASCII digits
with numeric value 1 through 1000. Rejected attribute values are lost explicitly,
not truncated. URLs, events, style, classes, IDs, data/ARIA attributes and every
other attribute are removed. No author CSS, images, links or ambient resource
references are emitted.

Every other element, including script/style/form/input/object/embed/frame,
base/meta/link, template, SVG/MathML and foreignObject, becomes a labelled,
escaped normalized-text explanation of its entire native subtree. Even HTML
integration-point descendants and template contents remain escaped; none of
their elements or attributes are passed through as markup. URLs/data URLs in
those explanations are text only. Ordinary comments, doctypes and processing
instructions are omitted; comments inside an explanation are escaped text.
This intentionally is not full-fidelity rendering or exact original source
inspection. Leading native preformatted newlines are preserved across the
derived HTML parse using a renderer-owned initial LF.

Only whole-document parses with scripting disabled are admitted. Fragment
contexts and scripting-enabled parses fail with `inert_parse_mode`; strict and
declared-recovery whole-document parsing are both supported. Recovery and
native normalization remain explicit losses. The source is the native parse's
original artifact ID/digest/full byte interval, borrowed without hashing or
matching equal strings. Each provenance entry has a preorder traversal ordinal
(not a source origin ID), native origin label and enclosing output range that
may overlap descendants. `NativeToken` coordinates are only the native recorded
token/checkpoint, never an asserted exact DOM-subtree span. Normalized text and
implied/reconstructed nodes truthfully use `WholeDocument`. Attribute losses
identify native normalized attribute ordinals, not invented lexical spans.

#### Bound output and isolate the preview

Two bounded walks count complete escaped output, losses and provenance before
fallible exact reservations. `Limits.units` bounds aggregate node/attribute
work; `diagnostics` bounds retained losses, with no silent truncation;
`report_bytes` bounds typed loss/provenance storage (not serialized report
JSON); `output_bytes` bounds escaped bytes. `memory_bytes` admits the sum of
those requested allocations plus conservative per-depth traversal storage.
Allocator overhead/RSS is not measured. Caller-owned parsed-document storage is
already subject to parse admission and is not charged a second time.
`Limits.validate()` preserves the selected positive ceilings, including
depth <=64. Cancellation is checked in both traversals, during long text/output
processing and before each reservation. Failure returns no partial artifact.

**Embedding remains independently mandatory:** use an iframe with exactly
`sandbox=""` (no allow tokens), fixed trusted title and
`referrerpolicy="no-referrer"`. Supply only admitted derived bytes via srcdoc,
with a fixed, independent CSP preceding every derived byte, for example
`default-src 'none'; script-src 'none'; connect-src 'none'; object-src 'none'; frame-src 'none'; font-src 'none'; img-src 'none'; style-src 'none'; base-uri 'none'; form-action 'none'`.
The text-only profile needs no style or image exception. Never use protected
HTML/control/native URLs as the frame src, reuse a same-origin trusted-CSS
probe exception, allow forms/popups/downloads/top-navigation, or install an
authority-bearing frame-message bridge. Sanitized bytes alone are not browser
security qualification.

Authored regressions in `tests/html_inert.rs` cover malicious active/network and
foreign/template trees, mutation-XSS shapes, native source custody, exact
attribute/output/metadata boundaries, parse modes, native preformatted text
and cancellation.

**Check it.** Run `cargo test -p regen-render --features html --test html_inert`,
`cargo test -p regen-render --features html --test html --test html_fragments`,
`cargo test -p regen-render --features site,graph --tests`, and
`cargo check -p regen-render --features site --example site_consumer`, then
independently exercise the exact CSP/sandbox embedding in real browsers.

### Lean static fragment indexing

`html::fragment_identifiers(bytes, artifact_id, &ParsePolicy, &Limits,
cancellation)` is the pure, explicit static-fragment API. It uses the same
selected HTML5ever tokenizer, tree builder, namespace/fragment policy and host
DOM sink as `html::parse`; it performs no I/O or ambient discovery. Its
serializable `FragmentIdentifiers` binds the whole input with `source:
SourceSpan` and returns `implementation`, sorted unique nonempty `identifiers`,
`quirks`, `recovered_input` and every admitted native `diagnostics` entry.
It is not an `HtmlDocument`, source-unit inventory, complete source trace,
script execution, browser fragment navigation or layout verdict.

Names come from the final connected native tree: unnamespaced `id` attributes
on elements in any namespace, plus unnamespaced `name` attributes on HTML `a`
elements only. Native duplicate-attribute selection, entity decoding, malformed
tree recovery, ignored/detached elements and foreign-content integration remain
authoritative. HTML template contents are a separate inert document fragment
and are not traversed; the template element's own ID is still visible. SVG
elements merely named `template` are not HTML template content. Names remain
case-sensitive; empty names are omitted because the empty fragment addresses
the document itself. Explicit parsing contexts retain the normal fragment
policy and do not invent an identifier for the context element.

#### Account for parser storage and cancellation

Only this lean entry bypasses the full source-observation admission envelope.
Before native entry it reserves independent source-grounded payload domains:
held input and its input tendril, normalized tokenizer buffers/interned names,
an adjacent-native-character coalescing buffer and pending tree text. The
normalization bound allows three UTF-8 bytes per input byte; geometric growth
includes old and new capacities. Coalescing adjacent native character tokens
keeps a large table-text run from accumulating a vector entry per input token;
it does not scan source markup or replace native tokenization/tree construction.
Actual attribute callbacks reserve native attribute-array/formatting-copy
slots before growth; typed node/handle layouts, strings, child/attribute
vectors, selected-content copies, diagnostic spans and returned names are
separately admitted. Owned `Vec`/`String` growth uses fallible reservation.
Pre-admitted native tendril buffers retain their upstream allocator-failure
behavior; allocation exhaustion is not universally converted to a typed error.
These are conservative requested-layout reservations, not measured RSS or
an allocator/scheduler confinement claim. No source content is pruned.

Input bytes, memory, population, depth, diagnostics and cancellation stay
bounded by the caller's unchanged selected limits. Native-step cancellation
does not allocate a transition inventory. Exceeding a selected bound returns
typed failure, never a partial identifier result; `Strict` still rejects native
recovery. Diagnostic intervals bind the actual native callback checkpoint,
not an invented precise source token interval. Full `html::parse`,
`html::source_units`, Tera behavior and their existing quotas are unchanged.
`tests/html_fragments.rs` authors full-native-DOM comparisons for malformed,
duplicate, inert and foreign-namespace cases, plus large text/attributes/table
runs, deep nesting and failure/cancellation boundaries. Check actual documentation fixtures separately.

## Actual provenance, not equal-text matching

Two context values can contain identical text. To find which one produced an
output range, use the observed value identity and typed JSON span. The native
AST retains expression intervals through whitespace handling. Observations
cover evaluation, lookups, call stacks, frames, loop iterations, indexes and
keys, assignments, macro arguments and defaults, inherited blocks, includes
and safe filters.

Assignment declarations, selected literals and defaults, bound environment
values and derived contributor edges keep their origins. An argument points
to the supplied or selected default expression rather than the enclosing
macro body. A missing precise origin never defaults to the whole input root.
Generated and unknown origins have no guessed content coordinates. The
renderer caches each artifact's source digest once.

The consumption ledger uses containment of executed expression and text spans.
An enclosing conditional, loop, filter or macro cannot mark an unselected unit
as consumed, nor can an overlapping selected descendant. For example, a false
condition can be consumed while its body stays unexecuted. Static source units
and generated output units remain separate.

The host independently extracts and reconciles each original ledger artifact
and validates the source and output comparators and policy authorizations.
The forward provider's own consumption and exclusion assertions are not
independent evidence.

### Interpret evaluation events and argument order

`Evaluate` now requires `executed: bool` in both the Rust observation variant and closed result schema. `false` retains an aggregate expression's source identity for provenance only; it never authorizes consumption of all enclosed units. `true` identifies an actually evaluated atomic value interval. Composite operands have their own native evaluation observations. This distinction includes filtered/conditional macro calls with ignored keyword arguments, arrays/functions containing short-circuit expressions, and ordinary short-circuit conditions. Native macro argument selection is unchanged; ignored operands stay in the full original source denominator. Consumers matching the Rust variant explicitly must accept the new field (or use `..`); descriptor/result-schema resource bindings must use the new `RESULT_SCHEMA` bytes. No shared contract, operation profile, escaping-policy or direct `render` signature changes.

Named function/filter operands and declared macro parameters are evaluated by ascending argument name in the sole native renderer, before their real lookup, callback and binding observations occur. This also applies to filter sections, filtered macro expressions and programmatically constructed ASTs without source intervals. Observation order and occurrence IDs are not repaired afterward. The upstream argument maps still select duplicate-name winners; only declared macro parameters are visited, supplied values still override defaults, and ignored arguments and unselected defaults remain unevaluated. A selected default or supplied expression keeps its original interval and causal contributor edges. This specifies native operand evaluation, not iteration order inside a third-party callback's `HashMap`.

The native `__tera_context` variable remains available with its pretty-JSON string and historical frame merge semantics, including macro isolation and the dump's outer-frame-over-inner-frame precedence. It serializes an admitted borrowed snapshot rather than cloning context values. Only winning visible bindings produce real lookup events; their original content identities and assignment/macro/loop binding chains feed emission provenance. Hidden/overwritten values are not invented contributors, and unavailable origins remain nullable/unknown.

Observation data containing NUL is represented losslessly as `{encoding:"utf8_hex",bytes:"<lowercase hexadecimal UTF-8 bytes>"}` instead of placing NUL in a closed control string. Ordinary strings remain strings; result schemas declare that exact union. A JSON pointer containing NUL becomes null while its actual original span remains bound. This does not broaden the frozen Unicode-scalar JSON input domain: unpaired UTF-16 surrogate escapes remain outside `json-rfc8259-unique-utf8`.


## Compiled bounds and native confinement

Input/closure retention is admitted before parsing. The selected native generated Pest entry takes a borrowed per-invocation `ParseGuard`; it never changes process-global or thread-local state. The ordinary upstream `Parser::parse` entry still delegates to that one generated rule set with no guard. Bounded entries explicitly disable the optional global detailed-attempt setting and global cumulative call-limit inheritance in their own `ParserState`, retaining native automatic stack-headroom checking.

Guard checkpoints occur at native counted combinator entries, primitives, repetition continuations and before token queue growth. They receive the actual byte cursor, cumulative guarded-entry count, actual reserved token bytes (or proposed reservation before allocation), and nested nonsilent native-rule count. Queue growth arithmetic is checked; reservation is fallible and admitted first. Failure is latched across optional/lookahead/backtracking. Cancellation and native allocation/arithmetic/resource exhaustion are retained separately and returned as typed `Cancelled`/`LimitExceeded`, not syntax fallback.

Per-parse admission keeps guarded entries at most `64 * Limits.expansion_nodes` and nonsilent native-rule depth at most `16 * Limits.depth`. Native queue bytes are the actual reserved (or proposed) typed Pest token layout, not a token count multiplied by grammar depth. Native retained-pair count/depth admission still precedes recursive AST construction; the same pair walk also charges actual direct Pratt operators along native ancestry paths, bounding flat boxed-expression chains without reparsing source. These are physical construction bounds, not an assertion that one template level equals one Pest frame or AST node.

### Account for AST construction and inheritance

Tera's invocation-local `StorageGuard` checks each string, vector, map,
located-source Arc or boxed-node allocation before AST construction. The
monotonic construction ledger includes old and proposed reallocation layouts
and temporary buffers even after release. Strings and vectors grow
geometrically with fallible reservations. Map requests use the selected std
hashbrown capacity, load and control-group layout bound.

The AST ownership walk counts actual string and vector capacities, boxes,
typed entries and map capacity bounds. It counts shared occurrence source
names once per template. These figures describe requested payload layouts,
not allocator metadata, RSS or guarantees across std implementations.

Whitespace rewriting first reserves one additional complete owned AST representation for simultaneous replacement vectors/boxes/trimmed strings. Each retained nested block and top-level macro body is separately admitted from the actual native subtree before cloning, including recursive nested bodies. Completed templates retain their owned storage totals, not cumulative construction history. The renderer admits previous templates plus the current source bytes, native queue peak and construction ledger within the unchanged `Limits.memory_bytes / 4` share. There is no source-times-rule-depth or queue-times-rule-depth retention estimate and no new cap selection.

Inheritance uses the same native builder and `StorageGuard`, reserving actual parent-name/vector/map storage and only the block definitions the upstream algorithm actually clones, before allocation. All prior template ownership remains charged; a large unrelated template is not multiplied along inheritance chains. The existing closure, dependency-cycle and ancestor-population boundaries remain independent. Public upstream `Template::new` and `build_inheritance_chains` still select this one implementation with no storage guard; guarded native callers pass the additional storage guard explicitly. Runtime AST observation depth, alias/frame depth, output/report sizes, temporary-value allocation and selected macro recursion depth 32 retain their separate bounds. Syntax error alternatives remain unique in bounded mode and optional detailed backtrace collection remains disabled locally.

### Bound expansion and temporary storage

Runtime checks count rendered join elements and separators, replacement
matches, indentation newlines times the prefix, exact JSON and pretty-JSON
serialization sizes, range cardinality and step, and enabled fixed-factor
Unicode, HTML, XML, URL and container transforms. Joins, concatenation, macro
and filter temporaries and conditional macro rendering use bounded streaming
buffers.

Native wrapping preserves typed causes for temporary, output and allocation
limits. Output and HTML diagnostic paths retain the first limit or cancellation
error. UTF-8 inspection examines only the preceding scalar boundary rather than
rescanning entire prefixes. These are implementation bounds, not measured
native or browser results.

Context dumps pre-admit the exact candidate count times the typed borrowed-entry size before allocating snapshot storage. In-place sorting/duplicate selection preserves the native dump merge; a nonallocating pretty-serialization counting writer admits snapshot storage plus actual pretty bytes and the result value header before the exact-capacity output reservation. This is a source accounting bound, not an allocation/RSS measurement.

Deterministic named-argument traversal needs no ordering allocation for zero/one entries. Larger maps pre-admit `entry_count * size_of::<(&String, &V)>()` through the existing runtime `Observer::budget`, then fallibly reserve exactly that borrowed-entry population and sort in place without additional sorting storage. Checked layout arithmetic and reservation failure retain typed resource-limit causes. Expressions and keys are not cloned for ordering, no AST representation or grammar changes, and the existing temporary limit is unchanged. The renderer regressions compare complete serialized observations across fresh same-input renders, challenge duplicate/default/ignored-argument semantics and exact selected intervals, reject ordering storage before operand evaluation, and compare actual callback/observation causality and order-sensitive payloads through both parsed and unlocated native AST constructors. These are authored checks, not a native qualification result.

Direct `Policy.environment` admission is independent of `policy_source`: population is bounded by `Limits.units`; key/value byte sums count toward `input_resource_bytes`; and retained sorted-vector tuple storage plus those byte sums count toward memory, before clone/registration. Supplied policy-source bytes remain separately counted because they are a separate retained representation. The selected environment return string and value header are checked against the temporary limit before copying. `policy_source: None` still emits `Function { direct: None, origin_unknown: true, ... }` for a selected environment value, not a guessed origin or unaccounted storage.



Supported-std native stack checks remain best-effort on unsupported targets. A callback cannot preempt a single native primitive or arbitrary extension callback: selected input sizes bound primitive work, while enforced wall-clock/process/RSS/native isolation remains the host's separately admitted confinement route. No compiled library callback is represented as a scheduler deadline or security sandbox. Check cancellation and confinement on each selected target.

## Generic provider wiring

Construct `provider::RenderProvider::new(actual_descriptor, Profile::{Html,Tera,Context})`
and register it alongside the other adapters. Bind the descriptor, runtime
and package identities. The descriptor must bind the exact shipped
`CONFIG_SCHEMA` and `RESULT_SCHEMA` bytes.

Operation profiles use the frozen `PROFILES_BYTES` digest, version `1.0.0`,
and IDs `html-pinned-tree-construction` or `tera-pinned-renderer`. `Context`
uses the latter profile without enabling Tera parsing.

The config schema references the admitted frozen closed operation contracts; policies/results under `contracts/` are actual shipped bytes, not permissive guessed config fields. Supply their exact byte-bound schema resources and full schema closure. `RenderConfig` has exactly `format`, `profile`, `context`, `template`, `escaping_policy`, `trusted_safe_inputs`, `domain_schema`. It takes one exact JSON input. `template` is an actual template artifact ID, or null for standalone typed encoding. `escaping_policy` and `domain_schema` are actual resource bindings; the domain schema is exactly `DOMAIN_SCHEMA`. Context strings are `html_text`, `json_document`, `css_string`, `javascript_string`, `javascript_module`, `plain_text`.

The escaping policy is exactly `{format:"regen.escape-policy/1", conversion:"string_only"|"exact_json", embedded_html:false, environment:{...}, attributes:"deny"|"safe_quoted_site"}`, validated with the shipped schema. Standalone typed encoders require `attributes:"deny"` and no template environment/trust grants. HTML parse/comparison additionally requires the exact `html-policy` resource/schema. HTML serialization uses independently bound conversion/loss resources and preserves final-newline state unless an explicit supported transformation changes it.

### Declare outputs and bind independent checks

Predeclare each output with a `ResourceKind::Data` resource whose artifact
role is `output-declaration`. Its closed JSON shape is
`{id,role,media_type,profile:{id,version,sha256},kind,maximum_bytes}`.
Select `primary_required`, `primary_optional`, `inverse_support` or `report`
for the kind. Every declaration requires a product.

Rendering produces `document` and `observations`; extraction produces
`source-units`; comparison produces `comparison`. Declare `provenance` and
`dispositions` as needed and `output-inventory` for the assurance path.
`RESULT_SCHEMA` defines the report schemas.

`OutputInventory.entries` covers actual primary/support artifacts only, with final identity, codec mode and payload disclosure. Reports belong to the host's accepted report inventory and do not recursively digest themselves. Optional `source` support is explicitly source-carrying and disclosed using the shipped raw-source encoding descriptor, exact byte ranges and bound outputs. Ordinary rendering promises no generic inverse. No opaque evidence artifact ID is interpreted as source ownership; source locations use actual span binding and required nullable Selector semantics (`null` span-only, empty pointer actual JSON root, slash actual empty-name member).

For assurance, keep original content in `plan.inputs` and exact template/include/import resources in F's `ResourceSet`; do not duplicate templates into inputs. Precommit a matching independently registered extractor node for every ledger artifact in host order: inputs first, then eligible template/include/import/partial or `structural-source` resources, deduplicated by exact artifact ID. Host source comparator/extractor context supplies ownership for span-null units. Independent expected-artifact oracle selection must precede F; the compare provider reads actual expected artifacts/manifests and challenges exact output bytes, or the selected HTML tree relation for actual source/reconstruction operands. Missing inverse or stronger oracle/isolation support remains explicit, not a fabricated pass.
When environment values contribute to assurance provenance, select the actual escaping-policy artifact as a Data resource with artifact role `structural-source` and independently prebind its JSON extractor. The unchanged host ledger rules then include those real policy values. The renderer fails closed rather than inventing extra source-unit rows outside the host ledger. No shared RenderConfig, UnitRef or Selector shape changes are required.

Select extraction universes deliberately: this consumer requests the four
source/value universes for JSON without an application-domain schema, adds the
actual renderer domain obligations for HTML, and includes static program
branches for Tera. A valid Tera include can have zero branches. Predeclare its
`empty-inventories` report alongside `source-units`; `RESULT_SCHEMA` admits the
closed auxiliary object documented in
[`docs/agents/assurance.md`](../../docs/agents/assurance.md).
The renderer binds explicit empty-universe versions to the actual artifact and
extraction configuration. It neither invents branches nor drops the selected
universe from assurance.

### Runnable ordinary-host consumer

`examples/ordinary_host.rs` and its `ordinary_host/scenario.rs` module are a
first-party consumer of the existing `regen_build::ProviderRegistry`, ordinary
wire `BuildPlan`, staging sink and assurance evaluator. They do not implement a
second registry, evaluator, inverse or mock renderer. The example requires both
grammar features.

**Check it.** From the workspace root, choose a new evidence directory outside the source tree. Its containing directory must exist.

```sh
RUSTC_EXECUTABLE="$(rustup which rustc)"
RUSTC_VERSION="$(rustc --version | cut -d ' ' -f 2)"
cargo run --locked --offline -p regen-render --example ordinary_host \
  --no-default-features --features html,tera -- \
  /tmp/regen-render-ordinary-host-evidence "$RUSTC_EXECUTABLE" "$RUSTC_VERSION"
```

The two toolchain arguments bind the actual compiler executable bytes and its
explicit release version; a rustup proxy is not the compiler executable. The
consumer reads its own actual running executable, serializes its actual four
provider descriptors, and binds the shared frozen profiles and exact shipped
renderer/format config, result, HTML, escaping, domain and consumption schemas.
`runtime.json` records exact embedded source/provenance receipts, package digest
and toolchain binding. It explicitly does **not** assert independently qualified
dynamic-loader/system-runtime custody, process isolation or reproducible-build
correspondence between these receipts and the executable.

The original content is exactly `{"enabled":false,"user":{"name":"Bob"}}`.
The base has an unused `unused` macro and an inherited body block; the child
contains both `if enabled` branches and a real `include.html` dependency.
The selected include interpolates the original `user.name`. The literal oracle
is `<main><p>Bob</p></main>`, not output produced by another call to F.
The environment variant adds a selected `get_env(name="GREETING")` and uses
the independently committed literal `<main><p>Hello Bob</p></main>`.
Only that variant includes the actual escaping-policy Data artifact in the
ledger with role `structural-source` and its independently selected JSON
extractor. Templates/includes remain resources, not duplicate original inputs.
Every ledger member has its own prebound extractor in the host's exact order.

The example registers the real Tera forward provider, a separate real Tera
parser/extractor, an HTML parser/extractor/comparator, and a JSON
parser/extractor/comparator. Parse descriptors select their actual result-schema
report profile, rather than inheriting F's common-profile reports. Zero-output
format validation validates the original grammar without manufacturing an
extraction or observation stream; explicitly selected compatible parser reports
still require complete products. The actual HTML comparator is also invoked
through the ordinary DAG host on actual output and independently held expected
HTML. Its comparison is a common-profile Report, admitted against the selected
comparator result schema rather than passed to a data-language parser.
The tree relation is correlated
same-parser evidence; the assurance host's precommitted exact expected-artifact
byte challenge remains separate and stronger for these literal cases.

#### Compare outcomes and retain the evidence

Check these consumer invariants:

- exact original content/template/include/environment-policy ledger ownership,
  original byte/digest-bound spans, actual Unicode-scalar line/column navigation,
  and a complete nonoverlapping original lexical partition for each owner;
- the unused macro and unselected branch body to remain in the denominator
  without being marked consumed; no blanket disposition enum is assumed;
- original `/enabled` control and selected `/user/name` lookup ownership,
  declared include dependencies, and real `/environment/GREETING` origins when
  environment values contribute;
- nonrecursive primary/support-only output inventory, exact invocation-bound
  provenance, and no invented known source owners outside the host ledger;
- correct literal and environment cases to pass the independent forward-domain
  challenge and actual HTML comparator; changed name, selected branch and
  replayed environment values to fail both while still reaching real parsing,
  extraction, rendering and reconciliation;
- a replayed registered evaluation policy to reject specifically at
  `evaluation_policy_binding`, and malformed template source to reject at
  `original_format_validity` with retained native host evidence. This last
  boundary guards against turning zero-output parsing into an unchecked no-op;
- absent reconstruction, semantic/host-byte round-trip and input isolation to
  remain explicitly unsupported, and consumption/reconciliation never to be
  promoted to full structural preservation.

Evidence layout (written with create-new semantics, including negative cases):

- top level: `package.bin`, exact `*.descriptor.json`, `runtime.json`,
  `toolchain.json`, embedded `*.source` receipts and `consumer-results.json`;
- each case: exact `plan.json`, `registered-policy.json`, `environment.json`,
  `source/inventory.json` and every original/config/schema/resource byte blob;
- completed experiments: `assurance-report.json`, `consumer-invariants.json`
  (including original navigation coordinates), and `forward/` and `evidence/`
  inventories with every returned output/report and host evidence body;
- ordinary comparator: `comparison-plan.json`, `comparison-source/`,
  `comparison-inputs/`, `comparison-evaluation.json`, `comparison-output/`;
- rejection paths: `rejection.json` preserves the actual code/disposition/message,
  and `rejection-evidence/` retains all host-returned rejection evidence.
  Unexpected failures also preserve returned evidence and exit unsuccessfully.

The seven scenarios exercise ordinary-host behavior. They do not qualify a grammar, inverse, target platform, browser, editor or site, or authorize an external action.


## Optional multilingual site capability

The `site` feature is a separate, opt-in composition of the **existing**
instrumented Tera and HTML implementations. `default = []`, individual-document
entry points, and the frozen common `RenderConfig` are unchanged. Site adds only
the optional `url = =2.5.9` dependency (`default-features = false`, `std`), for
absolute HTTP(S) base URL normalization, IDNA, and resolution. It never fetches
a URL, discovers files, reads ambient template environment, serves HTTP, starts
an editor/browser, or runs build hooks/minifiers.

The site operation binds the exact bytes of `contracts/site-v2.schema.json`
(`urn:regen:site:config:2`) and `contracts/site-results-v2.schema.json`
(`urn:regen:site:results:5`). Public interfaces:

- `site::Config::decode(bytes, limits, cancellation)` checks bounded, unique-key
  JSON before the closed typed configuration decoder. Configuration uses
  `site_id`, project `site.{title,base_url,default_language}`, ordered
  `languages[{code,name,direction,data}]`, and
  `pages[{translation_id,language,slug,template,data}]`. Resource fields are
  explicit logical names; `shared` names the shared JSON object; `assets` maps
  resource names to destinations under `assets/`; `mode` is `deployed` or
  `offline`; `adapted_origins` is an explicit array, empty when not needed.
  Unknown `build`, `hooks`, minification, or other options diagnose as
  unsupported configuration rather than being ignored or executed.
- `site::Resource` supplies logical name, `ResourceKind`, complete original
  `ArtifactStorage`, and borrowed bytes. Templates/includes/imports use the
  exact current Tera profile. Selected page/locale/shared data are unique-key
  JSON objects with the exact JSON profile; page objects retain authored string
  `title` and `description`, plus any authored structured fields. A user/format
  adapter can normalize other structured inputs explicitly; no YAML-only
  `PageParser` or compatibility facade is reintroduced.
  `ResourceKind` is the direct API's explicit classification; original artifact
  roles remain caller-owned. Ordinary `SiteProvider` uses its declared role
  convention to derive these kinds. Browser/editor consumers validate the
  emitted kind and exact source binding, not a provider-only role spelling.
- `site::plan_outputs` lists the delivered files, including their media types,
  profiles, mounted paths and path-derived artifact IDs. `site::render` returns
  a checked `Site` with `products` and no evidence `members`. To keep the
  complete records, pass the same `Generation::full(&limits)` to
  `site::plan_outputs_with` and `site::render_with`. Install `products` only;
  retain `members` separately.
- `site::provider::{with_descriptor,SiteProvider}` uses the existing
  `OperationProvider` / `ArtifactReader` / `OutputSink` seam.
  `with_descriptor(observed_package_sha256, asset_media_types, callback)` binds
  the canonical Render operation and a zero-output Parse operation using the
  original render configuration/results contracts. Asset media alternatives
  are a sorted exact set selected from the declared closure, not a fixed MIME
  allowlist. The common descriptor bound still applies.

### Resolve localized routes and template data

The context preserves the original `project`, `site`, `language`, `navigation`,
`page`, `current_path`, `canonical_url`, `alternates`, `asset_base`, and `site_root`
conventions. `navigation` contains the current locale's page IDs, original
titles, canonical `url` and renderable `path`; alternates retain ordered
language metadata, canonical `url` and renderable `path`. `shared`, `assets`,
`languages`, and `translation_id` are explicit additions. Page and locale
objects remain the exact selected source bytes, not lossy `serde_json::Value`
copies or a guessed current-page fallback. `assets[logical_name]` resolves each
declared copy for the actual current output location. Site opts into the existing
quoted-site attribute policy. Raw HTML remains denied unless the configuration
explicitly selects the exact template-and-value trust closure described below.

Every locale must have exactly one empty-slug homepage and the same complete
translation ID set. Routes, localized slugs, default-locale prefix omission,
reserved names, file/directory conflicts, unsafe paths and ASCII casefold
collisions are checked before rendering. Base URL userinfo/query/fragment,
encoded or dot-segment deployment prefixes and nonportable local names reject.
Unicode hostnames normalize through IDNA; default ports normalize through the
selected URL implementation. Pages are ordered deterministically by locale and
translation ID, final products by destination, and original resource metadata
by logical name. Canonical URLs and sitemap entries retain the deployment
prefix. Offline `path`/asset references instead resolve to real relative
`index.html` and asset files, while canonical/alternate metadata stays canonical.
Native HTML structure checks local rendering dependencies against the declared
inventory; undeclared remote rendering dependencies reject, while ordinary
external navigation links are not fetched.

### Follow the site index to a page report

`regen-site.json` is the small `regen.site-report/2` root index: it retains exact
configuration identity, its `generation` record (the named capacity when the
limits are exactly one, the exact limits, the mode and the mode's declared
omissions), resource names/kinds, original hashes/profiles, routes,
languages, copies, static declarations and the nonrecursive payload inventory.
It has required `page_reports`, **not** an inline `pages` array. Each entry is
`{id, translation_id, language, destination, source_ids, report:{destination,artifact}}`;
the outer destination is the HTML path. Report paths are
`<mount>/regen-site-pages/<stable-page-id>.json` (no mount prefix when empty),
with exact artifact ID, profile, byte length and SHA-256. `source_ids` is sorted,
unique, and derived from actual native element origins; it is only a candidate
locator and never authorizes source navigation.

Each complete `regen.site-page-report/3` body is
`{format,site_id,configuration,generation,sources,profiles,spans,origins,strings,page}`.
`generation` is `{mode,omitted}`: a `full` report omits nothing; a `dev` report
declares `page.rendering.observations` omitted and carries `null` there; a
`quick` build writes no page reports. An element's counterpart in its own page
and language is written as that language's `strings` index and restored by the
decoder from the element itself; every other counterpart stays explicit.
Lossless tables share repeated source/profile/span/origin and identity strings;
closed positional tuples retain every renderer observation and DOM navigation
entry, including explicit nulls and unavailable counterparts. References are
acyclic and bounded. `site::page_report::decode` reconstructs the complete logical
`PageRecord`, with expansion charged before copying. That derived projection is
not the original artifact: verify the encoded body's exact length and SHA-256
before decoding, then validate the selected source/DOM/counterpart joins.
Native `Report.pages` retains the unchanged complete graph with `serde(skip)`;
`Report.page_reports`, borrowed `page_report::PageReport<'a>`, and
`page_report_destination(config,id)` expose the partitioned wire bindings
without cloning a second observation graph.

A shared navigation title belongs to its target page. Includes, navbar, hero
and shared-logo values keep their template, shared or locale owners. The
aggregate root context does not create a navigation target at line zero or one.
Match elements across languages by translation ID, observed structure and value
kind, not by text. An unavailable counterpart has no invented ID or location.

Without a native consumer site, a match stays page-local; a pointer alone
cannot establish cross-language correspondence. Adapter-declared root containers
retain their original metadata without becoming navigation targets.

### Distinguish report bindings from delivered files

Both index and page bodies carry the site assembly profile `regen-site-r02`
version `2.0.0`, whose exact digest binds the renewed result-schema bytes.
Configuration bytes remain separately descriptor/invocation-bound. The result
schema admits precisely the index and page variants; there is no old wire alias
or compatibility decoder. The descriptor advertises the actually emitted report
profile, while zero-output payload parsers accept only declared HTML, JSON and
opaque-copy data profiles. Every body is an upfront ordinary Report declaration;
its path shares portable/casefold/file-directory collision checks with the entire
serving inventory. Root `payloads` includes the page reports but excludes itself.
The unchanged report-byte ceiling applies to **all bodies plus the index**;
ordinary output-byte/population/stream ceilings also remain aggregate.
Original bytes remain in caller-owned immutable source custody.

Static copies preserve their bytes and media type, carry the honest opaque-copy
output profile, and retain the original selected profile/identity separately in
the report's explicit `copies` mapping. Copying never asserts a CSS/JS/image
grammar qualification. `offline-packet.json` inventories its real page/asset/
sitemap payloads and locale entrypoints; its resource dependency scope is
explicitly caller-declared, not a browser execution claim. Report/packet
inventories are nonrecursive. The existing ordinary host supplies the **complete
final** inventory including the index, every page report and packet before staged installation;
there is no post-install manifest/provenance patch. SiteProvider starts no
stream until complete rendering and exact output declarations agree. The
existing host owns last-good preservation, synchronization, installation and
explicit recovery/cleanup.

### Authored HTML, explicit root data, and separate static custody

Five optional site configuration fields extend only this auxiliary interface:
`root_context` (logical JSON resource name or null), `trusted_safe_inputs`
(artifact IDs, default `[]`), `static_inventory` (logical metadata resource name
or null), `mount` (normal relative URL segments, default `""`), and
`serving_base_url` (explicit HTTP(S) assembly root, default null). Existing
configuration documents without them keep escaping/trust and route defaults.
Rust struct-literal callers must supply these fields; JSON callers may omit
them. The exact config/result schema bytes and hence the site profile and
descriptor bindings change. The common schema does not change. Rebind affected auxiliary schemas instead of reusing old descriptor or profile hashes.

`root_context` supplies additional **top-level** template keys without rewriting
authored templates. It uses the current unique-key JSON profile, not an ambient
environment or a second context loader. Any collision with `project`, `site`,
`page`, `shared`, `language`, `languages`, `translation_id`, `canonical_url`,
`current_path`, `navigation`, `alternates`, `assets`, `asset_base`, `site_root`,
or Tera's reserved `__tera_context` rejects before rendering.
`ResourceKind::Data` retains exact JSON origins and
supports existing explicit `adapted_origins`. `ResourceKind::GeneratedData`
(ordinary Data resource role `site-generated-data`) is allowed only for this
explicit root object and deliberately creates **no content origins**. Use it
for generated signatures, cache versions and similar derived values: rendering
an SVG string does not assign Ctrl-navigation coordinates to its geometry.
Do not label generated material as authored Data to obtain a navigation target.
Unchanged/static template prefixes retain only their genuine template targets.

`trusted_safe_inputs` reuses `template::Policy::trusted_safe`; it is a trust
grant over **both** templates and supplied values, not sanitization. A nonempty
selection must exactly equal the configuration artifact ID plus every supplied
template artifact ID and every selected locale/page/shared/root-data artifact
ID. All are resolved through, and verified against, the current byte-bound
closure; inherited templates, imports/includes, and every page title used in
navigation are covered. Missing, duplicate, unknown and unselected IDs reject.
Assets/originals/static inventory are not template/value trust grants. Empty
selection keeps safe interpolation/filter sections denied. No per-expression
trust model, sanitizer, global safe default, or original-source equivalence is
invented. Re-capture config/closure/package bindings before a changed generation.

A trusted-safe expansion may contain a complete self-contained raw-text element,
such as an authored SVG with its own `<style>`. The native token bounds must
include the complete opening and closing elements. Inserting even a trusted
value into a surrounding script/style context remains an error; trust is not
context-specific encoding. A missing raw-text closing element also rejects.

#### Declare static files and external navigation

`StaticInventory` has the shipped schema
`contracts/site-static-inventory.schema.json` (`urn:regen:site:static-inventory:1`):

```json
{
  "format": "regen.site-static-inventory/1",
  "entries": [
    {"destination": "media/movie.mp4", "artifact": {"...": "exact ArtifactRef"}},
    {"destination": "docs/index.html", "artifact": {"...": "exact ArtifactRef"},
     "fragments": ["overview"]}
  ]
}
```

The displayed artifact objects abbreviate the existing complete `ArtifactRef`;
they are not admissible replacement values. Supply the complete ID, role,
media/profile, byte length, digest, and nullable display name. Metadata itself
is a verified JSON resource of kind `StaticInventory` (ordinary Data resource
role `site-static-inventory`). Its exact schema must join the ordinary schema
closure even when no external inventory is selected; `tests/site_support`
already does so. `site::STATIC_INVENTORY_SCHEMA` exposes those exact bytes.
No external file handle or asset bytes enter `site::render` through this field.
The manifest must enumerate the **complete** separate stage, not only links
currently observed on one page. There are no wildcard mounts or ambient files.
HTML/SVG fragment IDs are declarations bound to the target artifact, and must
later be checked against that file's actual bytes. Omission declares no IDs.
Explicit dot-prefixed static names such as `.well-known/security.txt` are
ordinary declared URL paths, not ambient discovery. Dot/dotdot traversal,
trailing-dot segments, encoded paths, reserved device names and collisions
remain rejected. This permission does not change localized slug rules.

For a deployed component that links to separately assembled release metadata,
`external_navigation` declares exact final assembly-relative destinations.
These names are part of the byte-bound site configuration, not an output or
resource inventory. Only ordinary anchor/area navigation may use them:
scripts, images, downloads and form actions still require actual resource
closure. The declaration establishes no target availability, fragment, digest,
signature or authority. Names must be portable, unique and disjoint from
rendered/copied/static destinations and reserved reports. Offline mode rejects
this field rather than inventing missing packet files. Supply real bytes through
assets or `StaticInventory` whenever the operation requires a dependency.


#### Resolve mounted paths without changing canonical URLs

Every external destination shares native output collision checks: duplicate,
case-folded, reserved portable segment, file/directory, page, copy, sitemap,
packet and report collisions reject. Generated HTML's local resource/navigation
links admit these destinations, including outside `assets/`. Native page IDs
and actual cross-page fragment references are checked after all pages exist;
copied HTML/SVG is parsed when an actual fragment references it. External
HTML/SVG fragments must occur in their declaration; non-markup media fragments
remain media-specific, not falsely treated as HTML IDs. Existing remote
dependency and offline-relative-link restrictions still apply. The optional
serving `mount`, for example `"study"`, prefixes actual native destinations,
renderable navigation/asset URLs, report and packet paths, but **not canonical
identity or sitemap URLs**. External destinations are final assembly-relative
paths and must explicitly include their desired mount. Generation-marker report
locators remain relative to the mounted native report.

`serving_base_url` separates a component's canonical identity from its explicit
serving assembly. For example, `site.base_url="https://example.org/guide"`,
`serving_base_url="https://example.org/"` and `mount="guide"` retain canonical
`https://example.org/guide/` and emit `guide/index.html`, while a complete
external static inventory can bind `assets/shell.css` at the assembly root.
`project.base_url`, canonical links and sitemap identity remain canonical;
generated navigation and asset paths use the selected serving root. Null or
omission preserves the original base-plus-mount behavior.

Hosted navigation outside the serving prefix, or outside a nonempty selected
mount when the target is not declared, is ordinary external navigation. The
renderer does not verify those pages or fragments. This exception never admits
rendering dependencies: stylesheets, scripts, images and other resources still
require the exact native or declared inventory. Declared targets retain fragment
checks even outside the component mount. Offline local links remain relative
and inventory-bound; absolute links into the canonical component remain invalid.

`Report.static_inventory` retains manifest identity, complete metadata and
`fulfillment:"declared_not_observed"`. It is never placed in `products`,
`copies`, or native `payloads`. Offline packets likewise distinguish
`declared_external_static` from emitted `payloads`; a packet requiring those
resources is not physically complete until external assembly succeeds.
`plan_outputs` declares only actual renderer products. External lengths are
admitted alongside renderer input/output totals, complete destination counts
remain bounded, and no external media buffer or inflated output cap is used.

#### Verify external files before serving the assembly

The embedding host needs the accepted native generation with its final inventory
and report, the exact manifest artifact with every entry binding, and authorized
immutable native handles for those sources. Before exposing a new serving tree,
the host must:

1. Recheck the combined destination collision domain and frozen aggregate
   stream/input/output/spool/count limits, not separate-stage totals alone.
2. Stream-copy each external handle into an unexposed fresh stage using bounded
   chunks (e.g. 65,536 bytes), cancellation checks and `StreamHasher`. Verify
   exact EOF, actual length and digest against the full entry binding; no
   whole-media `Vec`, truncation, generated replacement, or configured-as-emitted
   receipt is valid.
3. Check declared HTML/SVG fragments against native parsing of those exact
   bounded markup bytes; retain actual parser-limit failures. Preserve all
   static resources and generated native bytes, including navigation markers.
4. Verify/read back the final staged tree against a complete inventory with
   distinct `native_renderer` and `verified_static_copy` custody, exact original
   artifact identities, and no undeclared extras. Record manifest/native-report
   bindings and actual copy observations separately; install/serve only after
   all checks succeed. A declaration is not a copy observation or acceptance.

The renderer checks metadata and composes links. The host copies and installs
external files, including large videos and fonts. Check CSS and JavaScript
behavior, external document links and browser execution separately on the
assembled site.

#### Budget site composition and check its limits

Parser memory admission accounts for data shape rather than applying a
256 KiB `memory/1024` aggregate rejection. Selected JSON views use the existing
parser's charged retained storage under a remaining closure budget; owned
origin maps have a separate per-node/pointer reservation. Configuration maps
retain only values actually projected into context, not adapter declaration
trees. Context conversion reserves against actual parsed JSON shape. Tera
retention reserves four source-byte copies plus eight times peak native token
storage, with native grammar-depth reservation for nested block/macro copies.
Actual ancestor-chain representations are additionally reserved before native
inheritance cloning; unrelated templates do not multiply literal source bytes.
The existing per-parse token-plus-64-source-byte, entry, depth, AST-pair and
runtime limits remain enforced; no frozen limit increases. This does not claim
a measured allocator peak. Source buffers, reports and actual renderer outputs
retain their separate ceilings, and provider source reads are capped **before**
whole-buffer capture. Shape/dense-expression/report exhaustion still fails.

**Check it.** Run the site, grammar and feature tests:

```text
cargo test --offline --locked -p regen-render --no-default-features --features site --test site_composition
cargo test --offline --locked -p regen-render --no-default-features --features site --test site --test site_navigation
cargo test --offline --locked -p regen-render --no-default-features --features html,tera --test templates --test contexts --test grammar_families --test html
cargo test --offline --locked -p regen-render --all-features --all-targets
```

The synthetic composition regressions cover exact safe trust, source-byte
mismatch, generated-graphic origin suppression, root collisions, a 64 MiB
metadata-only external media binding, external/native collision domains,
mount/canonical/offline behavior, cross-page Unicode fragments, large literal shapes, reduced-memory rejection, and ordinary provider
evaluation with separate static custody. Measure runtime peaks and check fixture compatibility on the assembled site.



### Optional CLI and real public consumer

The default `regen-cli` build includes `site`. For a smaller build with just this capability, select `--no-default-features --features site`:

```text
regen site-descriptor --root ROOT --package PACKAGE_FILE [--asset-media MEDIA_JSON] --json
regen site-build --root ROOT --plan PLAN --package PACKAGE_FILE --descriptor COMPILED_DESCRIPTOR --runtime-closure RUNTIME --source ID=FILE ... --request ID --output SITE_DIRECTORY --json
```

`MEDIA_JSON` is an explicit JSON string array of every declared `site-asset`
media type in the selected site closure. Omission means no additional copied
asset types. `site-descriptor` returns the exact `descriptor_utf8` and digest,
the parsed descriptor and exact auxiliary/native schema bytes; extracting and
reformatting the object is not a substitute for those byte bindings.
`site-build` derives the same media set from the sealed ordinary plan's explicit
`site-asset` resources, registers `regen-site` alongside existing compiled JSON
providers, binds the declared policies, and reuses ordinary capture/evaluation/
installation. `--descriptor` remains the existing exact compiled JSON descriptor;
site implementation bindings use the additional exact site descriptor.
Template/include/import resources retain their ordinary resource kinds;
copied data resources use role `site-asset`, retained adapter originals use role
`site-original`, and context data inputs/resources remain explicit. No SDK,
second scheduler, template loader, executable hook or auto-registration path is
introduced. Without `site`, both commands diagnose `site_unavailable`.

The source-authored `examples/site_consumer.rs` is an actual ordinary API and
optional CLI consumer, not a result fixture. It authors a public-safe DE/EN field
guide with different localized slugs, shared navbar/logo, an inherited template,
imported hero macro, empty values, Unicode/CRLF originals and offline assets.
The example observes actual executable package bytes, builds and
installs through the API, invokes the explicitly supplied real site-enabled
CLI, compares real payloads, retains exact plans/source/runtime/descriptor/
inventory/evaluation/output/rejection bytes, and challenges changed-source
last-good preservation. It creates a new caller-selected directory and does
not overwrite an existing evidence directory.

**Check it.** Compare the site API with the CLI and check that a failed rebuild preserves the last good site:

```text
cargo test -p regen-render --no-default-features
cargo test -p regen-render --no-default-features --features html,tera
cargo test -p regen-render --no-default-features --features site
cargo test -p regen-cli --no-default-features
cargo test -p regen-cli --no-default-features --features site
cargo build -p regen-cli --no-default-features --features site
cargo run -p regen-render --no-default-features --features site --example site_consumer -- NEW_DIRECTORY ABSOLUTE_SITE_ENABLED_REGEN_BINARY
```

`tests/site.rs` also checks determinism, IDNA, prefixes, locales, collisions,
missing resources, native templates, cancellation, limits, source correspondence,
offline behavior, complete inventories and last-good retention by the ordinary
host. `regen-cli/tests/site.rs` checks feature availability and byte-bound
descriptor output. These tests alone do not qualify the full grammar, runtime,
browser or editor, establish a claim or domain acceptance, or authorize an
external action.

## Workspace dependencies

The workspace includes the `crates/regen-render` member and an optional `regen-render` workspace dependency with default features disabled. The seven patched packages live outside first-party crate directories under the excluded `vendor/regen-render/` tree, with explicit standalone workspace boundaries. This prevents Cargo's nested path-package discovery from enabling upstream test/features as first-party workspace members. The leaf manifest binds exact patched path dependencies.

After vendor edits, `python3 scripts/materialize_upstream.py --suite crates` materializes the pinned registry archives and `python3 crates/regen-render/source-provenance/regenerate.py` regenerates the exact pristine-to-vendor patch and manifest source-byte bindings from them; `regenerate.py --check` compares with the recorded patch and manifest without writing. It performs source-artifact generation only, not patch-reconstruction validation, compilation or qualification.
Reconstruction requires a Git checkout and reads only tracked files under `vendor/regen-render/`; stage new fork files first.


## Check it

Run the renderer and its parser dependencies with the feature sets below. Source, archive and patch hashes identify bytes; they do not test behavior.

```text
cargo test -p regen-render --no-default-features
cargo test -p regen-render --no-default-features --features html
cargo test -p regen-render --no-default-features --features tera
cargo test -p regen-render --no-default-features --features html,tera
cargo test --manifest-path vendor/regen-render/tera/Cargo.toml --no-default-features --features preserve_order
cargo test --manifest-path vendor/regen-render/pest/Cargo.toml
cargo test --manifest-path vendor/regen-render/pest_generator/Cargo.toml
```

Direct tests in `contexts.rs`, `templates.rs`, `grammar_families.rs` and `html.rs`
compare literal outputs, trees and contexts. They challenge wrong values,
branches, text, comments and attributes, and check original leaf partitions,
source identity, preserved bytes, loss reports and confusion between trust
and context encoding.

Resource checks cover deep valid and invalid sources, queue rejection before
allocation, cumulative call exhaustion, cancellation during parsing and
simultaneous independent budgets. The upstream native builtin and parser tests
remain separate. These regressions cover only part of the frozen witness
population.

Run the ordinary-host consumer above to check content, inheritance, unused macros, both branches, includes and environment changes. For inverse experiments, supply exact sources and independent context and tree expectations. Test both an absent inverse and one that returns the transformed source unchanged.

All 29 frozen Tera and 21 frozen HTML family populations, factorized family x operation x universe x case-class witnesses, applicable cases/mutations/negative/unsupported outcomes, full builtin registry and every selected target remain mandatory. Use the admitted `grammar-population.json`, `grammar-productions.json`, `witness-specification.json`, `cases.json`, limits and profile source bindings. Function/enum/source inventories and these regression seeds are not formal productions or complete grammar proof.
