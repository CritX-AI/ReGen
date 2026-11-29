<!-- SPDX-License-Identifier: Apache-2.0 -->
# Diagram contract

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Install ReGen and convert a file](../start.md).

**Use this page to:** author a `regen.diagram/1` book, render or embed it; look up layouts, budgets, controls, events and the receipt.

## Scope

- Input: one small typed JSON book, `regen.diagram/1`, describing architecture, decisions, states, dependencies or physical assemblies.
- Output, read-only: an offline HTML document (`regen diagram`) or a documentation component (`regen-diagram` fence, Rust API).
- Closed data model and bounded layout are checked before native output installation: invalid input never becomes a partial diagram.
- Same source, same drawing.

## Book structure

Closed schema: [`diagram.schema.json`](../../crates/regen-render/contracts/diagram.schema.json). Members of the live example on [Draw a diagram](../diagrams.md) follow; each layout kind adds typed data, so start from its example file.

- Book: `format` (`regen.diagram/1`), `id`, `title`, `description`, `root` (opening view id), optional `palette`, `views`. Assistive technology reads the book’s `description`; it is not printed above the figure.
- View: `id`, `title`, `description`, `layout` (`{"kind": …, "direction": …}`, for example `"direction":"right"`), `size` (`doc_inline`, `doc_wide` or `fit`), `nodes`, `edges`.
- Node: `id`; `label` (concise); `description` (longer text, shown in inspector and full record); `focal` (`true` gives emphasis); `child` (id of the view its **Explore …** link opens); `data` (typed: `{"kind":"component","role":"input"}`, `{"kind":"start"}`, `{"kind":"step"}`, `{"kind":"end"}`).
- Edge: `id`, `from`, `to`, optional `label`.
- States, changes and blocked work also carry text labels: color is never the only signal.

## Layout kinds

Each `layout.kind` is its own data contract, not a variant of a generic box layout. Links: example books, teaching data only.

- [`architecture`](../../examples/diagrams/graph/architecture.json): connections inside a boundary
- [`flowchart`](../../examples/diagrams/graph/flowchart.json): branches after a decision
- [`state_machine`](../../examples/diagrams/graph/state-machine.json): states, waits, terminal outcomes
- [`tree`](../../examples/diagrams/graph/tree.json): decomposition into children
- [`high_level`](../../examples/diagrams/graph/high-level.json): phases, orchestration, cross-cutting services
- [`data_flow`](../../examples/diagrams/graph/data-flow.json): who handles each payload, at which step
- [`kanban`](../../examples/diagrams/structured/kanban.json): queued, active, blocked and done, with limits on active items
- [`deployment`](../../examples/diagrams/structured/deployment.json): where versioned artifacts run
- [`dependency_graph`](../../examples/diagrams/graph/dependency-graph.json): requirements, fan-in, feedback
- [`uml_class`](../../examples/diagrams/structured/uml-class.json): class relationships, member contracts
- [`database_schema`](../../examples/diagrams/structured/database-schema.json): foreign keys attached to column rows
- [`architecture_delta`](../../examples/diagrams/spatial/architecture-delta.json): ledger computed from two supplied typed snapshots
- [`loop`](../../examples/diagrams/spatial/loop.json): recurring stages feeding an accumulated state
- [`exploded_axonometric`](../../examples/diagrams/spatial/exploded-axonometric.json): physical parts of a layered assembly
- [`assurance_case`](../../examples/diagrams/graph/assurance-case.json): a GSN argument, its Goals, Strategies and the Solutions citing evidence ([Assurance case](#assurance-case))

## Assurance case

`layout: {"kind":"assurance_case"}` draws an argument in Goal Structuring Notation (GSN Community Standard v3): the core notation (section 1:2), Away Goal and Module of the modular extension (1:4) and the dialectic extension (1:6) and the Assurance Claim Points of the confidence argument extension (1:5). It is authored presentation: ReGen checks the structure below, never the truth of a statement or the bytes a Solution cites.

A book made entirely of assurance-case views opens as an outline. Open a goal or strategy to read its support. Context, assumptions and justifications sit under the element they qualify. A challenge names its target, including when that target is a relationship. Equal case records with the same identifier share a row across views; a second parent links to it. **Diagram** shows the selection in GSN, and **Outline** returns to the argument. Other books open in their drawing.

**Case key** counts distinct elements rather than drawings. **Status** describes the element itself; **Challenges** counts open and defeated challenges to other elements or relations. A challenged element has an exclamation mark; an open challenge has a flag. A challenging goal still counts as a goal under **Element types**. Choose an entry to highlight its members; choose it again to clear. Each type has a glyph, and its key entry shows a swatch when all its rows share a colour. On a tall canvas the drawing uses wrapped ranks where the route budget permits, and starts at reading size near the selection and its direct support.

The outline gives each solution's evidence path, kind and expandable SHA-256. To link the retained copy from a guide page, use a whole view note such as `"[records/check.json](../assets/source/records/check.json)"`. Keep the exact evidence path after `../assets/source/`, adding `.txt` only for a retained text copy. The guide checks the linked bytes against the citation. One note serves every citation of that path in the book and counts toward its view’s eight notes. A standalone `regen diagram` page shows the path without linking it: the page carries the citation, not the file.

Elements (`node.data.kind`, closed objects):

| Kind | Outline | Members (required **bold**) |
| --- | --- | --- |
| `goal` | rectangle | **`statement`**, `status`, `undeveloped`, `uninstantiated`, `defeated` |
| `strategy` | parallelogram | **`statement`**, `status`, `undeveloped`, `uninstantiated`, `defeated` |
| `solution` | circle | **`statement`**, `status`, `evidence`, `uninstantiated`, `defeated`, `claim_point` |
| `context` | rounded rectangle | **`statement`**, `status`, `uninstantiated`, `defeated`, `claim_point` |
| `assumption` | ellipse marked A | **`statement`**, `status`, `uninstantiated`, `defeated` |
| `justification` | ellipse marked J | **`statement`**, `status`, `uninstantiated`, `defeated` |
| `away_goal` | rectangle bisected in its lower half, with a shaded module symbol and the module | **`statement`**, **`module`**, `goal`, `status`, `uninstantiated`, `defeated` |
| `module` | rectangle with a tab at its top left | **`statement`**, `status`, `uninstantiated`, `defeated` |

- `label` (≤ 80) is drawn on the element under its identifier (the `id`; for an Away Goal its `goal`, the goal's identifier in its module, when given); a status mark beside the identifier gives its name on hover or focus. `statement` (1..4096) is the full GSN statement, shown in the inspector.
- `status`: `planned`, `in_progress`, `supported`, `challenged`, `unknown` or `not_run`. It is the element's `state` for the palette: **Color by** state colours by status. `metadata.state`, when given, must equal it.
- `undeveloped` (goal, strategy): hollow diamond under the element; such an element has no outgoing `supported_by`. `uninstantiated`: hollow triangle under it.
- `evidence` (solution): `{"path","sha256","kind","class"}`. `path` 1..1024, relative, `/` separators, no `..` segment; `sha256` 64 lowercase hex digits; `kind` 1..40 (for example `test`, `proof`, `qualification`, `check`); `class` (optional) 1..40, the evidence class shown in the inspector (for example `technical_check`, `human_review`, `design_record`).
- `module` (away_goal): 1..80, the module that develops the goal. `goal` (away_goal): that goal's identifier, 1..64 of `A-Z a-z 0-9 _ -`.
- `defeated` (every kind): the Defeated decorator, a cross over the element.
- `claim_point` (solution, context): a claim point (GSN 1:5.2.2), the identifier of the confidence argument for the referenced artefact, 1..80 (for example `CP1`, or `CP1[Confidence]` for one in another module); drawn as a solid square with the identifier beside it under the element.
- `group` and `stage` are refused.

Relations (`edge.relation`):

- `supported_by`, filled arrowhead: goal → goal, strategy, solution, away_goal or module; strategy → goal or away_goal (Table 1:2-2 and 1:4.2; nothing else).
- `in_context_of`, hollow arrowhead: goal or strategy → context, assumption, justification, away_goal or module.
- `challenges`, dashed line with an open arrowhead: goal, away_goal or solution → any other element, or any other relation of the view named by its edge `id` (a challenge to a relationship, including to another challenge). A challenge to one `supported_by` of a goal or strategy with several supporting goals is refused: challenge the strategy that states the inference (1:6.3.12). Element and edge ids of an assurance-case view differ.
- `defeated` (every relation of an assurance case): a cross over the relation.
- `claim_point` (`supported_by`, `in_context_of`): a claim point (GSN 1:5.2.1) with its identifier, 1..80, drawn as a solid square on the relation before its mark. One on a `supported_by` leaving a strategy is refused: place it on the relation from the goal to the strategy (1:5.3.3). Several `supported_by` relations leaving one element with the same `claim_point` are one claim point over that support (1:5.3.5): it is drawn once, on the trunk the relations share (Figure 1:5-3).
- From the supported or qualified element to its supporter or qualifier. No `label`, not `optional`; prose goes in `description`. One relation per ordered pair; the supported-by graph is acyclic.
- Every context, assumption and justification has at least one incoming `in_context_of`. The author records which challenges defeat a claim; rendering the diagram does not check the supporting evidence.

Drawing:

- Supported-by ranks downward by longest path, so a Solution supporting two Goals is drawn once, below both. Arrangements keep the downward direction; narrow columns wrap a level.
- A contextual element stands in its element's row, beside the first element that names it: first to the right, second to the left, alternating; other `in_context_of` relations to it are routed. A challenging element without support of its own stands beside what it challenges; for a relationship, beside the element the relationship leaves, and its line ends square on the middle of the relationship's longest segment, where a defeated relationship carries its cross.
- Relations are orthogonal and end on the drawn outline (circle, ellipse, slant, tab), not on the box around it.
- Accessible name of an element: kind, identifier, label, then module, status and marks (`Defeated` among them) (`Solution Sn1: Layout test record. Status: Supported`).
- Inspector: kind with status and marks, statement, description and evidence (path, SHA-256, kind). Under **Leads to** and **Comes from**, select a neighbour by its identifier and statement. The relation is named beside it. The page detail carries the same as `data-rgd-statement`, `data-rgd-case-marks` (`data-rgd-status`) and `data-rgd-evidence`.
- A larger argument: give a `module` or `away_goal` a `child` naming another `assurance_case` view. Follow the child in the frame; **Up** returns to the parent you came from.
- The line-style note under the figure explains the arrowheads, the challenge line, the cross and the marks a view uses. A relationship's detail carries `data-rgd-case-marks` naming what it challenges and whether it is defeated.

Embed with the `regen-diagram` fence like every book; ReGen renders the book with `render_fragment`.

Examples: [`assurance-case.json`](../../examples/diagrams/graph/assurance-case.json) has two claims sharing one solution. [`assurance-case-complete.json`](../../examples/diagrams/graph/assurance-case-complete.json) shows all eight GSN kinds and a module with its own view. The signing module illustrates navigation, not a ReGen capability.

## Command and products

Flags, path rules, refusal codes, exits: [CLI contract](cli.md#diagram). Generated HTML is not a source or release-bundle member ([Qualification and testing](qualification.md#check-recipes)). Build the ordinary CLI with its default features, or select `diagram` explicitly:

```sh
cargo build --locked -p regen-cli --features diagram
./target/debug/regen diagram \
  --input examples/diagrams/graph/architecture.json \
  --output diagram-inspection
```

- Outside the checkout: copy the input to a separate work directory and pass that as `--root`.
- No WASM to render; no network or browser extension to open `index.html` locally.

Exactly three files are planned and installed:

- `index.html`: self-contained diagram, local fonts, read-only exploration
- `diagram-data.json`: exact input bytes, unchanged
- `regen-diagram.json`: the [Receipt](#receipt)

## Configuration

`--config FILE` supplies an exact configuration ([`diagram-config.schema.json`](../../crates/regen-render/contracts/diagram-config.schema.json)):

```json
{"format":"regen.diagram-config/1","theme":"critx-ai-2026","appearance":"system","view":null}
```

- `appearance`: `system`, `light` or `dark`. `view`: a view id, or `null`.
- No `--config` (observed): the values above.
- `--config` with `--view`: refused (`usage`); captured configuration bytes are never silently modified.

Render with an exported palette configuration:

```sh
regen diagram --root /path/to/work \
  --input diagram.json --config exported.palette.json --output inspection
```

## View size and arrangements

- `doc_inline` (960 × 600), `doc_wide` (1280 × 720): default fixed presets; refuse unreadable geometry rather than shrinking type or dropping relationships.
- `fit`: derived canvas hugging the drawing with a 16-pixel margin.
- Narrower columns still get the fitted arrangements.
- Opening: the complete drawing fits the frame when its names and labels remain readable. Otherwise the camera starts at the entry component at native scale; pan inside the canvas or use Fit for an overview. A graph fragment can carry up to three arrangements (reading widths 728, 596 and 340 pixels); the column selects the widest that fits.
- The embedded frame has a responsive height before script runs. Zoom is available where it can reveal more detail.
- Card: as wide as its text; a name wraps onto at most three lines before the card widens; a one-line card is 48 pixels tall.
- Fragment: every arrangement of a graph view as its own drawing, plus a few scoped container-query rules that show one. Needs no script; holds in print. Give the figure its column's full width.
- Standalone `regen diagram` document, static preview: the widest arrangement only.

## Graph planner

`architecture`, `flowchart`, `state_machine`, `tree`, `data_flow`, `dependency_graph` and `assurance_case` views share one planner.

- Placement: ranks, groups or state bands with equal gaps. Inside a rank, the order crossing the fewest relationships wins; authored order settles ties. A component moves into line with a related one wherever its rank has room, making that relationship straight.
- Routing: straight when ends align; otherwise right-angle turns with rounded corners, normally two at most. Routes keep clear of every card, group title and label. Crossings hop. A relationship returning against the flow, or skipping cards in a single column, runs as a bracket outside them.
- Attachment: relationships leave and enter on facing sides. Several on one side get their own points, at least 8 pixels apart, ordered by where they lead. A decision branches from its tips.
- Arrangements: authored direction first, then the other direction, tighter text and wrapped bands, down to a single column; the cleanest drawing fitting each reading width is kept. A data-flow view shows roles as bands and names the step on each card.
- Never refused for layout: content with no clean route in any arrangement is still drawn, with open spacing and every relationship and label kept.
- Refusal stays with the model: unknown fields, unsafe structure, and the node, edge and text budgets.

## Budgets

- Input: 1 MiB and the caller's native limits; stricter limits win.
- Book: 32 views; child depth 6; no child cycles; shared child views allowed.
- Overview: 9 nodes, 12 edges.
- `assurance_case`: 12 elements, 16 relations, 6 levels of support, 6 elements per level (counting the contextual elements beside them).
- Emphasis: at most 2 focal elements.
- `deployment`: 6 hosts, 8 paths, 9 artifacts.
- `uml_class`: 7 classes, 8 relationships, 5 visible members per compartment; full records remain available.
- `database_schema`: 5 tables, 6 foreign keys, 8 visible columns; every foreign-key row must stay visible.
- `architecture_delta`: 8 components, 10 relationships, 8 computed changes.
- `loop`: 5 or 6 stations plus one hub; clockwise and write-back relations are explicit.
- `exploded_axonometric`: 2 to 5 physical parts across at most 5 levels; no process arrows.
- Native HTML parser: the format validator checks the standalone page with the validity parse, which reserves 30 bytes per HTML byte (fonts included) and charges the tree it builds, within the selected capacity's `memory_bytes`: 256 MiB under the default `bounded`, 1 GiB under `--capacity large` ([HTML admission](cli.md#render-and-site)). A page whose reservation exceeds it is refused before any product, naming the capacity that admits it.
- Over budget (observed): split into child views; nothing is silently truncated.
- The view ceiling does not promise that every maximum-sized book fits the parser budget: large standalone books refuse before delivering products. Select `--capacity large`, split into smaller documents, or put components on separate documentation pages, where the shell shares fonts and runtime assets. Parser limits are never bypassed.

## Reading controls

Pan, zoom, keys, wheel, touch and minimap come from the viewport shared with [exploration](exploration.md).

- Select (click or Enter): read the name, kind, description and **Leads to** / **Comes from** links in the same frame. The inspector shares space with the drawing: beside it in a wide column, below it in a narrow one.
- Selecting from the canvas or inspector keeps the article in place. Child and source navigation stay separate actions.
- Arrow keys, component focused: follow a relationship in that direction.
- Drag the divider to size the inspector; its arrow keys adjust the size, Home closes it and End takes the maximum. Press Enter on the divider or double-click it to restore the default size. Escape, **Close details** or a press on empty canvas clears the selection.
- Zoom controls keep their places below the drawing. Unavailable buttons are dimmed. Choose **Fit** for the whole drawing or **Reset** for the opening view.
- Pan by dragging the magnified background. Cancellation or lost pointer capture ends a gesture.
- Canvas focus: arrows pan, `+`/`-` zoom, `0` fits.
- Press the drawing to zoom with the wheel and pan with the middle button. Moving the pointer out, moving focus out or pressing Escape releases an inline drawing. In full screen the drawing keeps these gestures.
- A swipe scrolls the article. Tap first to pan with one finger or zoom with two. Tap outside an inline drawing to scroll the article again.
- **Explore …**, or double-click, double-tap or Shift+Enter on a component with a child: open the child in the same frame. The bar above the drawing names the current view. Choose the name for the path you followed and the index of all views. **Up** returns one layer; Escape closes an open path or detail first, then goes up. Browser Back restores the path, selection and per-view camera. A direct link starts its own path.
- **More detail**, or the same gestures on a leaf: opens the full record. **Return to canvas**, or Escape from the source section, restores the selected element and reading position.
- **About this diagram** shows the special line styles in use. **Diagram text and settings** holds the view description, notes, **Color key**, settings and complete records.
- The minimap shows every component and the selection. A rectangle marks the visible area only when the drawing extends beyond the frame. Turn off **Show minimap** to hide the map. Click a component to select it, or empty space to reposition the camera. With focus: canvas keys; Enter selects the component under the camera center.
- Print: an all-assurance-case book prints its full outline, including statements, statuses, evidence paths and full SHA-256 digests. Other books print every drawing and its complete records.
- Motion: a brief, interruptible outline cue marks the newly selected part or view; native geometry does not move. Reduced motion, or Studio's **Navigation motion** off, retains selection and path without animation. No autoplay.
- Zoom preserves native world coordinates. Context descriptions remain selectable HTML.
- Technical text: disclosed platform monospace fallback. Headings and prose: packaged CritX.AI faces.

## Palette mapping

`regen diagram` and Diagram Studio use the same Triadic default. Choose **Color by** in the Studio and export a reusable configuration for `--config`. The browser runs the same Rust palette engine through WASM.

Mapping sources:

- Type: typed component kind or relationship
- State: typed state, card or delta; or explicit metadata where no typed state owns it
- Assignment: authored assignments and a Kanban card's owner
- Cluster: explicit metadata, then authored group, then computed connected component
- Layer: explicit metadata, then authored stage, then computed graph rank
- Selection: the reader's selected component or relationship
- Vicinity: shortest undirected distance from that selection
- Relation: declared relationship; components use their incident relationships

Rules:

- Precedence: automatic mapping, then first matching custom rule, then manual element override.
- Rule operators: equality, membership, existence, integer comparison and Boolean composition over the documented fields, including `custom.name`. Data only: no JavaScript, regexes or URLs.
- View-specific and exact-kind overrides take priority over broader matches. Unused overrides remain visible in the report.
- Color sources: literal RGB, six harmonies (analogous, complementary, split complementary, triadic, tetradic and monochrome) and deterministic seeded variation. Pin individual tones when automatic derivation is not enough.
- The `brand` design is the palette of this guide’s own figures, not for a user’s diagrams.
- ReGen derives readable fills, strokes and labels for both appearances; the exact selected RGB remains in the configuration.
- An explicit configuration palette wins over the book's optional palette.
- A reusable export sets `view` to `null`: no accidental reading position.
- The **Color key** explains the deciding category, rule or override.
- Selection and Vicinity change the view, never the authored palette.
- Computed clusters and layers are layout interpretations, not deployment evidence.

Contracts: [`diagram-palette.schema.json`](../../crates/regen-render/contracts/diagram-palette.schema.json); [`diagram-palette.default.json`](../../crates/regen-render/contracts/diagram-palette.default.json); [`diagram-palette.numeric.json`](../../crates/regen-render/contracts/diagram-palette.numeric.json) (numeric policy: pins derivation, hashing, contrast and bounds); example [`palette-mappings.json`](../../examples/diagrams/palette-mappings.json) (metadata, all predicate families, precedence).

## Studio

**Diagram Studio** runs the same Rust renderer in the browser. Local assembly: [Studio guide](../../examples/diagram-studio/README.md).

Downloads:

- Diagram source: exact admitted JSON for every view; reusable with `regen diagram`
- Selected-view SVG: native image, with the current appearance and reading presentation
- Selected-view static HTML: native document with complete source records
- Palette config: native reusable configuration
- Recoverable study: complete diagram and palette together, for explicit reimport

Actions:

- **Browse diagrams**: native light and dark preview cards for all fourteen diagram families and a palette-mapping example. **Open** a card to work with its source.
- Replacing a changed book requires explicit confirmation; export first.
- **Edit current view and selection**: the selected component's or relationship's text, the view size or a supported direction.
- **Edit full diagram JSON**: topology, nested views, table columns, class members and other typed data.
- **Apply** sends the complete source to Rust; refused input keeps the draft and last valid preview. **Restore** recovers the admitted source.
- Pending source, field, rule or color drafts block exports until applied or restored.
- Downloads never save back to the original file. Imports and edits stay in page memory until an explicit download; leaving or reloading can discard them.
- Preview navigation and palette mappings are separate from source edits.
- The workbench requires JavaScript and WebAssembly; card gallery, source downloads and prepared native preview stay readable without them.

## Embedding API

- Markdown fence: in ReGen Markdown, an exact `regen-diagram` code fence contains a complete `regen.diagram/1` book. Adapter rules: [Component fences](documentation.md#component-fences).
- Rust fragment: enable `regen-render/diagram`, call `render_fragment`.
- `render` provider: the complete provider, when native output planning, exact source custody and installation are required.

```rust,ignore
let fragment = regen_render::diagram::render_fragment(
    captured_json, "unique-page-scope", None, &limits, &cancel,
)?;
```

- Shell: load `regen_render::viewport::{COMPONENT_CSS, COMPONENT_JS}` once, alongside the diagram resources and local brand fonts, viewport controller before diagram controller. Never repeat embedded fonts per figure. Give each fragment a unique scope.
- Shared camera `focus(bounds)`: fits the selected bounds.
- `focus(bounds, {nativeScale: true})`: one CSS pixel per supplied world unit, within the existing fit and zoom bounds. Diagram controllers supply native label bounds.
- Neither call resizes the surrounding canvas or changes source geometry, palette rules or authored content.
- Editing an embedded diagram: change the JSON or Markdown source and use the [development service](documentation.md#development-service).

## Display options

`render_fragment_with_context(source, scope, initial, &context, limits, cancel)` accepts a closed `regen_render::viewport::Context`, schema `viewport::CONTEXT_SCHEMA` ([`viewport-context.schema.json`](../../crates/regen-render/contracts/viewport-context.schema.json)).

```json
{
  "defaults": {"labels":"compact","relations":true,"minimap":true,"inspector":true},
  "views": {"rendering":{"labels":"full","framing":"focus","expanded":true}}
}
```

- `labels`: `full` (native default) or `compact`, which hides secondary canvas prose and technical text; exact source records remain accessible.
- `framing`: `focus` (native default) follows selection. An explicitly chosen `overview` reveals a selection only when it would otherwise be outside the camera.
- `relations`, `minimap`, `inspector`: Booleans, enabled by default: relation emphasis, minimap and inspector visibility.
- `expanded`: an application host's canvas-height preference. Embedded readers retain their page footprint.
- Resolution: native defaults, caller `defaults`, then caller `views[view_id]`. Omitted or null properties inherit. Unknown view ids are refused.
- The initial unselected view still fits the container.
- Reader controls override the resolved presentation for their view, independently of authored input and native color inspection. Reading never changes authored source, palette, revision, the captured context, Studio-authored state, exported source bytes, semantic metadata or native palette frames.
- Each fragment keeps the supplied context in an inert `data-rgv-context` template and the resolved options on each view.
- Calling the explicit API: capture the context bytes in the owning adapter's configuration and resource identity.

## Events

All three bubble.

- `regen:diagram-select`, detail `{view, node: string|null, edge: string|null}`: after a selection or a clear. Not cancelable.
- `regen:diagram-view`, detail `{view}`: on a view change. Not cancelable.
- `regen:diagram-detail`, same selection payload: on a deliberate full-record request. Cancelable: a host may handle its retained record and prevent the default source disclosure.
- Selection consumers update local reading content without scrolling or moving focus away from the canvas.
- Host adapters must match their own exact ids.
- Events carry no navigation URL, arbitrary selector, execution result or permission.

## Receipt

`regen-diagram.json` binds the captured source and configuration to the generated payloads by digest and records the geometry the renderer produced. General boundary: [Evidence and authority](evidence.md).

- Path parameters: renderer-specific descriptive geometry, not control conditions.
- An `architecture_delta` view compares the supplied snapshots; it does not execute or approve the change.
- Explicitly bound evidence relationships: use the existing `regen.graph/1` mechanism. Diagram presentation does not replace it, infer source spans or manufacture evidence.
- Node rectangles: exact integer `hundredth_px`; divide by 100 for canvas pixels.
- View dimensions: whole pixels. For a graph view they describe the widest arrangement; narrower arrangements are further drawings of the same view inside the bound HTML payload.

Observed members (one render of `examples/diagrams/graph/architecture.json`):

- `format`: `regen.diagram-results/1`
- `source`, `configuration`: `id`, `role`, `media_type`, `profile`, `bytes`, `sha256`
- `selected_view`: the opening view id
- `views[]`: `id`, `kind`, `geometry` with `width`, `height`, `nodes[]` (`id`, `bounds` with `unit`, `x`, `y`, `width`, `height`) and `paths[]`
- `palette`: palette source and compiled colors
- `payloads[]`: `index.html` and `diagram-data.json`, each with `bytes` and `sha256`
- `assets[]`: `id`, `sha256`, `byte_length` per embedded resource
- `evidence_status`: `presentation-not-evidence`

## Qualification targets

Targets, separate qualification work and recipes: [Qualification and testing](qualification.md#check-recipes).
