<!-- SPDX-License-Identifier: Apache-2.0 -->
# Diagram contract

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Getting started: installing ReGen](../start.md).

Keep a diagram in `regen.diagram/1` JSON when readers need its types, descriptions and child views. Use [portable source notation](#portable-source-notation) to exchange a supported view with Mermaid or PlantUML, or [render a figure](#command-and-products) for a guide or paper.

## Scope

The native format covers all 24 [layout kinds](#layout-kinds). Portable input covers directed graphs, flowcharts, state machines, class diagrams, sequences, database schemas and Sankey flows. Check the [exchange matrix](../diagrams.md#exchange-diagrams) separately for each notation and direction. Exporting a reduced topology does not make the original layout readable from the resulting text.

Rendering produces an offline HTML document, an HTML documentation component, editable TikZ or CeTZ figures, SVG or PNG. Source output produces native JSON, Mermaid or PlantUML text. For the same source and settings, the drawing is deterministic. ReGen checks the closed data model and layout bounds before installing native output, so invalid input never installs a partial diagram.

### Diagram structure

Closed schema: [`diagram.schema.json`](../../crates/regen-render/contracts/diagram.schema.json). Members of the live example on [Draw and exchange diagrams](../diagrams.md) follow; each layout kind adds typed data, so start from its example file.

- Diagram: `format` (`regen.diagram/1`), `id`, `title`, `description`, `root` (opening view id), `views` and optional `palette` and `interactive`.
- View: `id`, `title`, `description`, `layout` (`{"kind": …, "direction": …}`, for example `"direction":"right"`), `size` (`doc_inline`, `doc_wide` or `fit`), `nodes`, `edges`.
- Node: `id`; `label` (concise); `description` (longer text, shown in inspector and full record); `focal` (`true` gives emphasis); `child` (id of the view its **Open** action opens); `data` (typed: `{"kind":"component","role":"input"}`, `{"kind":"start"}`, `{"kind":"step"}`, `{"kind":"end"}`).
- Each edge has `id`, `from`, `to` and an optional `label`. Nodes and edges accept a description and up to eight `notes` of 1–1,024 characters each. Text exchange requires you to keep notes in the native source.
- States, changes and blocked work also carry text labels: color is never the only signal.

### Layout kinds

Each `layout.kind` has its own data contract. The [layout selector](../diagram-layouts.md#choose-a-layout) describes when to use each layout.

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
- [`sequence`](../../examples/diagrams/graph/sequence.json) orders messages, activations and guarded regions across lifelines.
- [`steps`](../../examples/diagrams/structured/steps.json) numbers stages in declaration order from `01`.
- [`layer_stack`](../../examples/diagrams/structured/layer-stack.json) orders responsibilities along a shared axis.
- [`packet_structure`](../../examples/diagrams/structured/packet-structure.json) places fields by absolute bit offset and width.
- [`requirement_traceability`](../../examples/diagrams/structured/requirement-traceability.json) links each requirement to its source, design and verification.
- [`schedule_network`](../../examples/diagrams/spatial/schedule-network.json) computes early and late times, total float and critical paths.
- [`sankey`](../../examples/diagrams/spatial/sankey.json) compares positive flow quantities across two to four stages.
- [`timing_diagram`](../../examples/diagrams/spatial/timing-diagram.json) aligns signal, value and execution intervals with markers.
- [`fault_tree`](../../examples/diagrams/graph/fault-tree.json) decomposes a top event through AND, OR and voting gates.

## Assurance case

`layout: {"kind":"assurance_case"}` draws an argument in [Goal Structuring Notation](https://scsc.uk/scsc-141c) (GSN Community Standard v3): core notation (1:2), Away Goal and Module (1:4), Assurance Claim Points (1:5) and the dialectic extension (1:6). [Building assurance cases](../assurance-cases.md#argue-a-case) shows an authored example. `regen diagram` checks structure, not the truth of a statement or the bytes a Solution cites.

A diagram with only assurance-case views opens as an outline. Open a goal or strategy to read its support. Context, assumptions and justifications sit under the element they qualify. A challenge names its target, including when that target is a relationship. Equal case records with the same identifier share a row across views; a second parent links to it. **Diagram** shows the selection in GSN, and **Outline** returns to the argument. Other diagrams open in the drawing view.

Use **Open all** or **Close all** in the first outline row to expand or collapse every branch. On a tall canvas the drawing wraps ranks where the route budget permits. It opens at reading size near the selection and its direct support.

**Case key**, the information icon in the top bar, counts distinct elements rather than drawings. Choose an entry to highlight its members and choose it again to clear.

- **Status** describes the element itself. An exclamation mark identifies a challenged element.
- **Challenges** counts open and defeated challenges to other elements or relations. A flag identifies an open challenge.
- **Element types** still counts a challenging goal as a goal. Each type has a glyph, and its entry shows a swatch when all its rows share a color.

The outline gives each solution's evidence path, kind and expandable SHA-256. To link the retained copy from a guide page, use a whole view note such as `"[records/check.json](../assets/source/records/check.json)"`. Use the full path as the label or end a descriptive label with the filename in parentheses, for example `Test results (check.json)`. Keep the exact evidence path after `../assets/source/`, adding `.txt` only for a retained text copy. The guide checks the linked bytes against the citation. One note serves every citation of that path across the diagram and counts toward its view’s eight notes. A standalone `regen diagram` page shows the path without linking it: the page carries the citation, not the file.

### Elements and evidence

Use `node.data.kind` to select one of these closed objects:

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

- `label` (≤ 80) appears below the element's `id`. An Away Goal displays its `goal` instead when supplied. The inspector shows the full `statement` (1..4096) and names the status mark beside the identifier in its heading.
- `status`: `planned`, `in_progress`, `supported`, `challenged`, `unknown` or `not_run`. **Color by** state uses this status as the element's `state`. If supplied, `metadata.state` must match.
- `undeveloped` (goal, strategy): hollow diamond under the element; such an element has no outgoing `supported_by`. `uninstantiated`: hollow triangle under it.
- `evidence` (solution): `{"path","sha256","kind","class"}`. `path` 1..1024, relative, `/` separators, no `..` segment; `sha256` 64 lowercase hex digits; `kind` 1..40 (for example `test`, `proof`, `qualification`, `check`); `class` (optional) 1..40, the evidence class shown in the inspector (for example `technical_check`, `human_review`, `design_record`).
- `module` (away_goal): 1..80, the module that develops the goal. `goal` (away_goal): that goal's identifier, 1..64 of `A-Z a-z 0-9 _ -`.
- `defeated` (every kind): the Defeated decorator, a cross over the element.
- `claim_point` (solution, context): the identifier of the confidence argument for the referenced artifact (GSN 1:5.2.2), 1..80. Use `CP1` for a local claim point or `CP1[Confidence]` for one in another module. A solid square and the identifier appear below the element.
- `group` and `stage` are refused.

### Support, context and challenges

Set `edge.relation` to describe the direction and meaning of each link:

- `supported_by`, filled arrowhead: goal → goal, strategy, solution, away_goal or module; strategy → goal or away_goal (Table 1:2-2 and 1:4.2; nothing else).
- `in_context_of`, hollow arrowhead: goal or strategy → context, assumption, justification, away_goal or module.
- `challenges`, dashed line with an open arrowhead: goal, away_goal or solution → any other element or relation in the view, including another challenge. Name a relation by its edge `id`. Element and edge IDs must differ.

Draw support and context links from the supported or qualified element to its supporter or qualifier. Omit `label` and `optional`; put prose in `description`. Use one relation per ordered pair. Support must be acyclic. Every context, assumption and justification needs at least one incoming `in_context_of`.

When several goals support a goal or strategy, ReGen refuses a challenge to just one of those `supported_by` links. Challenge the strategy that states the inference (1:6.3.12). The author decides which challenges defeat a claim. `defeated` draws a cross over any relation.

A `claim_point` on `supported_by` or `in_context_of` carries an identifier of length 1..80 (GSN 1:5.2.1). A solid square precedes the relation's mark. ReGen refuses a claim point on a `supported_by` leaving a strategy; place it on the link from the goal to the strategy (1:5.3.3). Several `supported_by` links leaving one element with the same `claim_point` share one claim point (1:5.3.5). It appears once on their common trunk (Figure 1:5-3).

### Drawing and inspection

- Supported-by ranks downward by longest path, so a Solution supporting two Goals is drawn once, below both. Arrangements keep the downward direction; narrow columns wrap a level.
- Contextual elements share a row with the first element that names them, alternating right and left. The planner routes other `in_context_of` links to that row.
- A challenging element without support of its own stands beside its target. If the target is a relation, the challenger stands beside its source element. The challenge line meets the midpoint of the relation's longest segment at a right angle; on a defeated relation, the defeat cross sits 14 px farther along that segment and clamps to the segment endpoint when the segment is at most 28 px long.
- Relations are orthogonal and end on the drawn outline (circle, ellipse, slant, tab), not on the box around it.
- Accessible name of an element: kind, identifier, label, then module, status and marks (`Defeated` among them) (`Solution Sn1: Layout test record. Status: Supported`).
- Inspector: kind with status and marks, statement, description and evidence (path, SHA-256, kind). Under **Leads to** and **Comes from**, select a neighbor by its identifier and statement. The relation is named beside it. The page detail carries the same information in `data-rgd-statement`, `data-rgd-case-marks` (`data-rgd-status`) and `data-rgd-evidence`.
- A larger argument: give a `module` or `away_goal` a `child` naming another `assurance_case` view. Follow the child in the frame; **Up to** followed by the parent's title returns to the parent you came from.
- The line-style note under the figure explains the arrowheads, the challenge line, the cross and the marks a view uses. A relationship's detail carries `data-rgd-case-marks` naming what it challenges and whether it is defeated.

Embed the case in a `regen-diagram` fence. ReGen renders the diagram with `render_fragment`.

Examples: [`assurance-case.json`](../../examples/diagrams/graph/assurance-case.json) has two claims sharing one solution. [`assurance-case-complete.json`](../../examples/diagrams/graph/assurance-case-complete.json) shows all eight GSN kinds and a module with its own view. The signing module illustrates navigation, not a ReGen capability.

## Linked case input

Use [gsn](cli.md#gsn) or `regen_render::diagram::gsn::transform(set_bytes, &sources, limits, cancel)` with captured bytes keyed by logical path. Unlike `diagram`, this route constructs the diagram. [Follow a claim into another case](../assurance-cases.md#follow-a-claim-into-another-case) uses the [set](../../examples/diagrams/gsn/set.json), [system](../../examples/diagrams/gsn/system.json) and [sensor](../../examples/diagrams/gsn/sensor.json) originals.

- The closed JSON descriptor has `format: "critx.assurance-set/1"`, `root` (a selected case ID) and `cases` (1..32 records). Each record has `id`, `key`, `byte_len` (integer) and `sha256` (64 lowercase hexadecimal digits, no prefix). Bind the entire original, including whitespace. Case order sets no precedence.
- IDs match `[A-Za-z][A-Za-z0-9_-]{0,63}` and equal `case.id`. Keys are portable paths relative to the set directory. Use distinct IDs and keys; no absolute paths, drive names, backslashes, empty or dot segments, parent steps, trailing dots, device names, file/directory collisions or case aliases. Supply regular files without symlinks. `KEY` does not select a file to open; `FILE` does.

### Case records and references

Each original is a closed `critx.assurance-case/2` document with `case`, `nodes`, `links` and `authority_boundary` (`domain_acceptance` and `external_authority` both false). The header gives `id`, `title`, `subject`, `root_goal`, `revision` (`number` and `predecessor_sha256`, null only at revision 1) and `modules` (distinct `{id,title}` records). Repeated JSON members are invalid.

- Nodes carry `id`, `kind`, `statement`, `status`, `undeveloped` and `uninstantiated`. Only goals declare `claim_kind` (`design_goal`, `hypothesis`, `observed`, `formal`). Each link has `id`, `kind`, `from`, `to`. Node and link IDs share one local namespace. The [GSN rules](#assurance-case) apply. A claim point is `{id,confidence}`; `confidence` names a nonroot goal or an away goal. A challenge can target a link. A defeated item needs an opposing challenge in force.
- An `away_goal` names `away.module` and `away.goal`; a `module` names only `away.module` and opens that case's root goal. The module must be both declared locally and selected by ID. An explicit node `module` must agree. Each target must be a goal. Shared targets have one destination. All cases must be reachable from `root` without a cycle.
- Solution `evidence` carries `path`, `sha256` (`sha256:` followed by 64 lowercase hexadecimal digits), `kind`, `dimension` and `class`. Only a `technical_check` states a `property`. A solution directly supporting an `observed` or `formal` goal must use the matching evidence `kind` if it declares evidence. Context `cites` lists 1..64 `{path,sha256}` references. Resolve each path (up to 512 bytes) from the case key's parent, including parent steps within the set. A resolved solution path must fit 1024 bytes. ReGen retains these declarations without opening the files.

### Map and view limits

Allow 1 MiB per JSON input and 16 MiB of originals. Each case takes 1..1024 nodes, up to 1024 links and 1024 modules. The set admits 4096 nodes and 4096 links. The [native diagram limits](#budgets) also apply.

ReGen resolves every citation path, even when the displayed context description reaches 4,096 characters. If ReGen shortens the description, `trace.json` records the affected view and node in `losses` and retains the full citation list in `mapping.nodes[].cites`.

A view groups up to four outgoing support or context links within the six-element limit per level. Follow the repeated focal node to the next group. A branch with its own view shows its objections there. A challenge to a relation stays with that relation. If an indivisible group exceeds a view budget, generation fails rather than dropping relations.

The combined map and each isolated case can span up to 16,384 SVG units on each axis, inclusive. ReGen rounds coordinates to at most two decimal places. If the layout exceeds either limit, `limit_exceeded` identifies the GSN map. Split the argument into smaller connected sets.

A singleton keeps local node and link IDs. A linked set qualifies them by case. For a claim point on a relation, follow **Confidence for** and the relation ID in **Outline**. The drawing names the confidence goal in the relation description. Native relations have no **Open** action; rendering `diagram-data.json` separately does not recreate this attachment or the whole map.

## Case trace

`index.html` opens **Map**, a single SVG of the selected cases. **Diagram** opens the focused view for the selection. **Outline** follows the argument in text. `diagram-data.json` holds the focused views as a `regen.diagram/1` diagram and `regen-diagram.json` records its rendering. The map adds no views to that diagram.

In a linked set, `index.html#argument-map-case-ID` opens the case named by `ID`. Only its nodes, relations and confidence connectors appear. Use a child heading to continue and **Up** to retrace the cases you opened. If you opened a case through a direct link, **Up** returns to the combined map. **Diagram** and **Outline** retain all views. Returning to **Map** with a selection outside the isolated case restores the combined map.

In `index.html#argument-map`, append `-node-` and `outputs[].node` or `-edge-` and `output.edge` to address the corresponding map element. For an away reference, append `-join-` and its source `outputs[].node`. For a confidence connector, append `-confidence-` and its source `outputs[].node` or `output.edge`.

Each connector has `data-map-link` (`supported_by`, `in_context_of`, `challenges`, `join` or `confidence`), `data-from` and `data-to`. A challenge to a relation ends on the named edge. A confidence connector starts at the node or edge bearing the claim point. Neither kind of cross-view connector adds a source link. Node labels use the diagram’s short form; selection and the outline retain the original statement.

### Join the trace to the originals

Use the case ID and local ID together to match `trace.json` to an original. A node may appear in several views. The deterministic `regen.gsn-trace/1` record contains:

- `root`, `set: {byte_len,sha256}`, `diagram: {path,byte_len,sha256}`, `cases`, `totals`, `losses`, `evidence: "not_checked"` and `completeness: "not_assessed"`. Digests cover exact bytes. `totals` counts `cases`, `nodes`, `links`, `cross_references`, `views`, `gaps` and `omitted`. Counts use source identities, not repeated drawings. Successful projection omits no elements or relations. Short labels retain their full statements in the diagram.
- `losses` identifies each shortened display field (`reason: "shortened"`): `case` for the diagram title, `view` for a view title, or `view` and `node` for a `label` or `description`. The trace retains the full header and evidence property.
- `cases` starts with the root, then sorts by ID. Each row has `source` (the checked descriptor record), `pointer` into the set, `header`, `authority_boundary`, `root_view` and `mapping`.
- Within `mapping`, `nodes` and `links` follow source order. Each has the local `id`, a JSON `pointer` into the original, `disposition: "rendered"` and the claim point or null. Nodes retain declared status, module, claim and citation fields and list all `outputs: [{view,node}]`. Links identify `output: {view,edge}` and `confidence_view` (null without a claim point).
- `cross_references` lists `id`, `pointer` to the away reference, `outputs`, `disposition: "linked"` and `target: {case,id,view,node}`. `gaps` lists `id`, `pointer` and `reason`: `resolve_status`, `instantiate`, `develop_support`, `review_defeat`, `resolve_challenge`, `check_cited_bytes` or `check_target_support`. These are inspection tasks, not verdicts. A supported parent does not close an open child. The trace cannot distinguish a current citation from a stale one.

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

With native input and `--to html` (the default), the CLI renders the diagram directly, validates the completed HTML and installs three files together:

- `index.html`: self-contained diagram, local fonts, read-only exploration
- `diagram-data.json`: exact input bytes, unchanged
- `regen-diagram.json`: the [Receipt](#receipt)

### Editable figures

With `--to tikz` or `--to cetz`, each view has a `view-N-ID` directory with `figure.tex` and `preview.tex`, or `figure.typ` and `preview.typ`. `N` starts at 1 in source order. `--view ID` or `config.view` exports just that view.

The export uses the widest arrangement in the light palette, never the interactive outline. The figure contains host text and named positions, without the diagram source or inspector records. From Rust, call `diagram::publication::render`. For a documentation fence, save its JSON to a file and use the same command. There is no diagram MCP tool. See [Include a figure in a paper](../diagrams.md#use-a-figure-in-a-paper).

View, node and edge IDs can include `.`, `:` and `/`. Exported names use letters, digits and hyphens; source comments keep the original IDs.

### Static images

`--to svg` writes `view-N-ID/figure.svg` with `image/svg+xml`. `--to png` writes `view-N-ID/figure.png` with `image/png`. SVG uses `diagram`. PNG needs `diagram-png`, which includes `diagram`. Both use `diagram::publication::render_images`, the widest arrangement, the unselected palette and the same drawing primitives. The SVG embeds fonts and local markers. PNG uses the bundled fonts without consulting the operating system. ReGen refuses a missing glyph rather than deleting its label.

The default canvas is transparent. SVG leaves it unpainted; PNG stores straight RGBA. `appearance` selects colors for a light surface (`system`, `light`) or a dark one (`dark`). Set `"background":"paper"` in `--config` to paint the canvas with the corresponding opaque paper color. Shapes, label masks and hollow markers retain their fills in both modes.

Each PNG uses one pixel per CSS pixel, at most 8,192 per axis and 16,777,216 per image. All views share a 67,108,864 pixel ceiling. For both image formats, each view admits at most 1 MiB of scene data; all views together admit 32 MiB. Visible text is limited to 512 Unicode scalar values per line, 16,384 per view and 131,072 overall. The selected memory, output and file limits may bind first. To reduce a large export, choose one view with `--view ID`. Use SVG when you need to scale the figure without rasterizing it.

## Generated transformation and deployment diagrams

Choose the generator with `--from`. Each reads one JSON record and produces a native book. The input file can occupy up to 4 MiB by default or 64 MiB with `--capacity large`. Individual [record limits](formats.md#critx-foundation) still apply.

| Source | Accepted records | View |
| --- | --- | --- |
| `trace` | `regen.element-trace/1` or `/2` | Steps, artifacts and mapped byte ranges |
| `workload` | `critx.workload-review/2`, `critx.public-workload/1`, `critx.stack-verdict/1` | Services, decisions and obligations |
| `repo-graph` | `critx.repo-graph/2` with optional architectural overlay, `critx.repo-graph/1` or `regen.graph/1` | Packages, definitions and bindings |
| `requirements` | `regen.requirement-set/1`, `critx.add-bundle/2` or `critx.add-bundle/1` | Trace rows or aggregate counts without inferred links |
| `metrics` | `regen.metrics/1`, `regen.measure-set/1`, `regen.transformation-metrics` or `regen.transformation-metrics-set` at version 1 or 2 | Sankey flows by disposition |
| `measurement` | `critx.target-measurement/1` or `critx.instrumentation-equivalence/1` | Sample minima or declared timing budget |
| `rollout` | `critx.rollout-review/1` | Startup waves and, at `steps` or `full` depth, critical dependencies and float |

- `--from repo-graph --layout bubble_graph` (alias `bubble`) accepts an observed graph or an object containing `graph` and `overlay`. The renderer checks each contract, resolves references within the workspace and treats a target input as a directed read from the target to its source. See [repository books](../diagrams.md#generate-repository-overview-books) for grouping, freshness, limits and traversal.
- `--depth summary|steps|structure|full` selects the overview, operations, artifact details or the combined book (default `full`). Rows and channels can span views at any depth. Native and text inputs refuse `--depth` with `usage` (exit 2).
- Generated books export to all targets (HTML, SVG, PNG, TikZ, CeTZ, native JSON, and topology Mermaid or PlantUML) and install `diagram-exchange.json` (`regen.diagram-exchange/1`) binding source SHA-256 and contract profile. `regen workload --diagram NEW_DIR` and `regen trace --diagram NEW_DIR` install the standalone HTML book in one step.

## Portable source notation

Use `regen diagram`, not `regen convert`. The [support matrix and examples](../diagrams.md#exchange-diagrams) distinguish reading and writing for each notation. The profiles describe authored diagrams, not an execution trace or an assurance case. ReGen parses the supplied text without invoking Mermaid, PlantUML, Graphviz or a preprocessor.

| Input | Graph | State machine |
| --- | --- | --- |
| `--from mermaid` | `flowchart` or `graph` with `LR`, `TD` or `TB`. A rectangle can appear in the edge, as in `a[Input] -->` followed by its target. A label between vertical bars follows the arrow. | `stateDiagram-v2`. Write one transition per line, for example `Idle --> Active : start`. |
| `--from plantuml` | Between `@startuml` and `@enduml`, declare each endpoint with `rectangle "Input" as a` before `a --> b : send`. | Enclose the transitions in `@startuml` and `@enduml`. Use `[*]` for the initial and final endpoints. |
| `--from regen` | One ungrouped `architecture` view with ordinary components and flow edges. | A flat `state_machine` with an explicit initial and final node. |

The upstream references cover [Mermaid flowcharts](https://mermaid.js.org/syntax/flowchart.html) and [states](https://mermaid.js.org/syntax/stateDiagram), and [PlantUML rectangles](https://plantuml.com/en/deployment-diagram) and [states](https://plantuml.com/state-diagram). ReGen accepts the following subset.

- Write one statement per UTF-8 line, LF or CRLF. The last newline is optional. Only Mermaid graph lines allow a final semicolon. Plain whole-line comments start with `%%` in Mermaid or `'` in PlantUML. Avoid braces, `@`, backslashes, block comment markers and `!` commands even inside comments.
- For graphs, flows and states, use `-->` for each edge. Parallel edges keep their order. Self-loops, chains, branching shorthand, styles, links, directives, includes and nested structures are outside the subset. Declare each node at most once. In Mermaid graphs, separate a bare source `x` or `o` from its arrow. Both `foo-->B` and `x[Box]-->B` are valid. An explicit rectangle may supply the label for an earlier implicit reference.
- To set direction before the first declaration or arrow, use `direction LR` or `direction TB` for Mermaid states, or `left to right direction` or `top to bottom direction` in PlantUML. The default is down. PlantUML requires single spaces inside `left to right` and `top to bottom`. In PlantUML begin a state diagram with a state declaration or a `[*]` transition. A bare pair of names could describe a sequence.
- In either state notation use `state "Label" as ID` before the first reference, or use an ID as its own label. Start with one arrow from `[*]` to a regular state. Every state must be reachable and have a path to the shared final `[*]`. A transition without an event gets the native label `ε` and exports to Mermaid or PlantUML without a label. The drawing preserves the case of event labels and identifiers. ReGen does not interpret guards or execute the machine.

### Portable identifiers and labels

Node IDs match `[A-Za-z][A-Za-z0-9_]{0,63}`. A label can use a reserved word, as in `captionNode[Caption]`.

- Reserved, ignoring case: `graph flowchart subgraph end direction LR RL TD TB BT BR style linkStyle interpolate class classDef default click href accTitle accDescr stateDiagram state rectangle as scale note title caption mainframe hide remove restore skinparam legend header footer newpage namespace constructor prototype toString valueOf hasOwnProperty`.
- Lowercase `v` and `call` are reserved. States also reserve `start root root_start root_end` regardless of case.
- Labels allow Unicode letters and numbers, single internal ASCII spaces and `.,?-_`. Graph arrows also accept `protocol:port`, for example `TCP:443`, within 14 ASCII characters. The protocol starts with a letter and continues with letters or digits. The port is a decimal integer from 1 to 65535. Other labels cannot contain a colon. Do not use `--`, `__`, `..`, the single label `ε` or an embedded `direction TB`, `direction TD`, `direction BT`, `direction LR` or `direction RL` in any case. Quoting does not enable escapes or markup.

Import creates diagram `exchange` and view `diagram`. For graph and state exchange use `backend` components or `phase` states, plain required flow edges and distinct node and edge IDs. The state boundaries must be `start` labeled `Start` and `end` labeled `End`. Use native output to retain palettes, notes, groups, stages, metadata, children, focal flags, technical fields, element descriptions or typed relationships.

### Exchange limits and refusals

Each source or exported text is at most 1 MiB. Inputs have at most 4,096 lines of 4,096 bytes each, excluding line endings. Count at most nine nodes including boundaries, twelve edges and no more transitions than twice the node count. A node label has 1–80 Unicode scalar values and a supplied edge label has 1–14.

Smaller caller budgets take precedence. The Rust API needs at least 65,536 workspace bytes and bounds each text by one thirty-second of `memory_bytes`. See [Tuning size limits](workload-size.md). Malformed text yields `diagram_exchange`, unsupported constructs `diagram_exchange_unsupported`, and exhausted budgets `limit_exceeded`. Native validation retains its own codes.

### Decisions and terminators

Rectangles alone select `architecture`. A decision or terminator selects `flowchart`. Use Mermaid `Q{Ready?}` for a decision, `S([Begin])` for a terminator, and `A[Read]` for a step. The PlantUML profile uses `hexagon "Ready?" as Q <<decision>>`, `usecase "Begin" as S <<terminator>>` and `rectangle "Read" as A`. Unmarked hexagons and ellipses do not imply these roles. The terminator with no incoming edge is the start. Give each decision two or three distinct labeled exits. The subset has no merge symbol.

### UML classes

Start [Mermaid](https://mermaid.js.org/syntax/classDiagram.html) with `classDiagram`. Declare `class ID` or `class ID["Display name"]` before use. In [PlantUML](https://plantuml.com/class-diagram), use `class`, `interface` or `abstract class` between `@startuml` and `@enduml`. Use `"Display name" as ID` to supply a label. Open a body with ` {` after the declaration and close it with `}` on its own line. In Mermaid place `<<interface>>` or `<<abstract>>` first inside the body.

Write one member per line. Prefix it with `+`, `-`, `#` or `~`. Use `name: Type` or `Type name` for a field. In a method signature, give each parameter a name or a name and type. For example, `+render(ctx: Context) Html` in Mermaid corresponds to `+render(ctx: Context): Html` in PlantUML. Fields normalize to `name: Type`. Names and types are ASCII words starting with a letter, then letters, numbers or underscores. No generics, overloaded names or doubled underscores.

| Relation | Marker at the target | Reverse spelling |
| --- | --- | --- |
| Association | `-->` | `<--` |
| Dependency | `..>` | `<..` |
| Inheritance | `--\|>` | `<\|--` |
| Realization | `..\|>` | `<\|..` |
| Aggregation | `--o` | `o--` |
| Composition | `--*` | `*--` |

For association, aggregation and composition, put a quoted multiplicity at both ends. For other relations omit both. Use `*`, a nonnegative integer, `n..m` or `n..*`. A count is at most 12 bytes. Integers must fit in 32 bits unsigned, without leading zeros. Put spaces around arrows and counts. Use ` : label` for optional text. The writer places the marker at the target and keeps each count with its class.

Class IDs also reserve lowercase `o` and, ignoring case, `classDiagram cssClass callback link interface abstract show url`. Class and relationship labels cannot begin with a list marker. Underscores must lie between letters or digits. Allow at most seven classes, eight relationships, 16 fields and 16 operations per class. Each member is at most 160 bytes before and after normalization.

### Sequences, database schemas and Sankey flows

| Native layout | Mermaid | PlantUML | Round-trip constraints |
| --- | --- | --- | --- |
| `sequence` | `sequenceDiagram` | Participants, actors or labeled messages inside `@startuml` | Preserve message order. Calls, returns and asynchronous messages use [different arrows](../diagrams.md#keep-message-order-and-activation). Activations open on the receiver and close on the sender. |
| `database_schema` | `erDiagram` | Entity blocks and crow’s feet | Declare [key columns](../diagrams.md#exchange-tables-and-foreign-keys) explicitly. Each FK must resolve to one PK or UK. Keep the imported cardinalities, `public` schema and `NO ACTION` deletion rule. |
| `sankey` | Read `sankey-beta` or `sankey`, write `sankey-beta` | No quantitative projection | Each [CSV record](../diagrams.md#exchange-quantitative-flows) gives a source label, target label and positive quantity. Labels identify nodes. Native IDs, stage names, units and child links stay in JSON. |

### Reduced topology

`--projection topology` is an explicit export choice for native diagrams. Each node becomes a rectangle. Links keep their direction and occurrence order. The projection omits layout, roles and type-specific details. It is unavailable for assurance cases, views without links, self-loops, unsafe labels and diagrams with a palette. Keep the original JSON for inspection and editing. Re-importing the text yields `architecture`.

Each pair in `aliases` maps an original node ID to an emitted safe name. `origins` retains the source ID. In `architecture_delta`, a link can have two occurrences: before, then after. Match both byte ranges even if the endpoints are identical. The projected graph is a union of links, not a reconstruction of either system. Each occurrence counts toward the edge limit.

### Source and output identity

`--to regen` writes `diagram-data.json`. It retains a native input byte for byte and serializes the validated diagram for text input. `--to mermaid` writes `diagram.mmd`; `--to plantuml` writes `diagram.puml`. The latter two project one view. Select it with `--view ID` if the diagram has several views. Source output rejects `--config`. Text to text passes through the typed diagram model, without generating a drawing first.

Source output and renders from text also install `diagram-exchange.json` (`regen.diagram-exchange/1`). The command's `--json` report binds that file under `exchange`. The sidecar binds the exact input length and SHA-256, selected view, projection, target file lengths and digests. A source `profile` identifies the grammar ReGen targeted, not the version of a producer inferred from the file. Source and target `origins` identify elements by kind and ID with half-open UTF-8 byte ranges in the respective text. `null` means that side has no exchange text coordinates. These ranges are not locations in the native JSON or in a drawing.

A complete diagram copy or import has `projection: "book"` and `view: null`. Text output identifies the selected view and distinguishes `portable-graph`, `flowchart`, `flat-state-machine`, `uml-class` and `topology`. Figures and HTML use `presentation`. For state input, `normalization` explains how ReGen represents the boundaries and unlabeled events.

Match by kind, ID and occurrence. An ID alone does not distinguish both links of a projected change. An edge range covers the trimmed statement. A node range covers its declaration or the introducing token. It can overlap an edge. The first final `[*]` supplies the range for the shared sink.

The native geometry report describes `diagram-data.json`, not the original external text. Strict exchange preserves native node identities, labels, directed connections and the roles in the selected profile. Re-import can assign new edge IDs. The sidecar describes syntax normalization and fields omitted from text. Keep the original for byte recovery. Rendering a diagram and checking an upstream parser do not establish the truth of a claim in it.

## Configuration

`--config FILE` supplies an exact configuration ([`diagram-config.schema.json`](../../crates/regen-render/contracts/diagram-config.schema.json)):

```json
{"format":"regen.diagram-config/1","theme":"critx-ai-2026","appearance":"system","view":null}
```

- `appearance`: `system`, `light` or `dark`. `view`: a view id, or `null`.
- `background` (optional): `transparent` (default) or `paper`. Applies to SVG and PNG exports and the SVG from `diagram::render_view_preview`. For previews, the view context selects the appearance. HTML pages, TikZ and CeTZ keep their own styling.
- No `--config` (observed): the values above.
- `--config` with `--view`: refused (`usage`); captured configuration bytes are never silently modified.

Render with an exported palette configuration:

```sh
regen diagram --root /path/to/work \
  --input diagram.json --config exported.palette.json --output inspection
```

### View size and arrangements

- `doc_inline` (960 × 600), `doc_wide` (1280 × 720): default fixed presets; refuse unreadable geometry rather than shrinking type or dropping relationships.
- `fit`: derived canvas hugging the drawing with a 16-pixel margin.
- Narrower columns still get the fitted arrangements.
- Opening: the complete drawing fits the frame when its names and labels remain readable. Otherwise the camera starts at the entry component at native scale; pan inside the canvas or use Fit for an overview. A graph fragment can carry up to three arrangements (reading widths 728, 596 and 340 pixels); the column selects the widest that fits.
- The embedded frame has a responsive height before script runs. Zoom is available where it can reveal more detail.
- Card: as wide as its text; a name wraps onto at most three lines before the card widens; a one-line card is 48 pixels tall.
- Fragment: every arrangement of a graph view as its own drawing, plus a few scoped container-query rules that show one. Needs no script; holds in print. Give the figure its column's full width.
- Standalone `regen diagram` document, static preview: the widest arrangement only.

### Graph planner

`architecture`, `flowchart`, `state_machine`, `tree`, `data_flow`, `dependency_graph` and `assurance_case` views share one planner.

- Placement: ranks, groups or state bands with equal gaps. Inside a rank, the order crossing the fewest relationships wins; authored order settles ties. A component moves into line with a related one wherever its rank has room, making that relationship straight.
- Routing: straight when ends align; otherwise right-angle turns with rounded corners, normally two at most. Routes keep clear of every card, group title and label. Crossings hop. A relationship returning against the flow, or skipping cards in a single column, runs as a bracket outside them.
- Attachment: relationships leave and enter on facing sides. Several on one side get their own points, at least 8 pixels apart, ordered by where they lead. A decision branches from its tips.
- Arrangements: authored direction first, then the other direction, tighter text and wrapped bands, down to a single column; the cleanest drawing fitting each reading width is kept. A data-flow view shows roles as bands and names the step on each card.
- When no arrangement has a clean route, the planner opens the spacing and keeps every relationship and label. A difficult route alone does not cause a refusal. Unknown fields, unsafe structure and the node, edge and text budgets still apply.

## Budgets

- Input: 1 MiB and the caller's native limits; stricter limits win.
- A native diagram admits 32 views and child depth 6. A book consisting entirely of `assurance_case` views or entirely of `bubble_graph` views admits 256 views and child depth 32. The repository bubble generator emits up to 160 views. Child views can be shared but cannot form a cycle.
- The HTML palette table and each standalone diagram product must fit `min(output_bytes, report_bytes, memory_bytes / 32)`. The limit is 16 MiB under `bounded` and 256 MiB under `large`. The browser reader accepts up to 268,435,456 UTF-16 code units in the palette table.
- Overview: 9 nodes, 12 edges.
- `sequence` accepts 2–6 participants, 1–12 messages and up to two nonoverlapping fragments.
- `steps` and `layer_stack` accept 3–7 nodes. A step sequence uses consecutive two-digit numbers from `01`.
- `packet_structure` accepts 1–16 fields in up to six complete rows of 8, 16, 32 or 64 bits.
- `requirement_traceability` accepts 1–8 rows. Omit the design or verification ID to show a missing link.
- `schedule_network` accepts up to nine tasks and six precedence ranks.
- `sankey` accepts 2–9 bars and 1–12 flows across 2–4 stages.
- `timing_diagram` accepts 1–6 tracks of 1–128 segments each, up to six markers and a duration of 1–1,000,000,000 units.
- `fault_tree` accepts 2–12 events and up to 12 relations. The voting gate’s `of` count must match its number of children.
- `assurance_case`: 12 elements, 16 relations, 6 levels of support, 6 elements per level (counting the contextual elements beside them).
- Emphasis: at most 2 focal elements.
- `deployment`: 6 hosts, 8 paths, 9 artifacts.
- `uml_class`: 7 classes, 8 relationships, 5 visible members per compartment; full records remain available.
- `database_schema`: 5 tables, 6 foreign keys, 8 visible columns; every foreign-key row must stay visible.
- `architecture_delta`: 8 components, 10 relationships, 8 computed changes.
- `loop`: 5 or 6 stations plus one hub; clockwise and write-back relations are explicit.
- `exploded_axonometric`: 2 to 5 physical parts across at most 5 levels; no process arrows.
- Native HTML parser: the format validator reserves 30 bytes per HTML byte (including fonts) and charges the tree it builds against `memory_bytes`. The default `bounded` site capacity admits 1 GiB; `--capacity large` admits 16 GiB. See [HTML admission](cli.md#render-and-site).
- Over budget (observed): split into child views; nothing is silently truncated.
- The view ceiling does not promise that every maximum-sized diagram fits the parser budget. ReGen refuses oversized standalone pages before installation. Select `--capacity large`, split into smaller documents, or put components on separate documentation pages, where the shell shares fonts and runtime assets. Parser limits are never bypassed.

## Reading controls

Embedded diagrams use a static figure when one view shows the complete content. Child views, node or edge descriptions and additional inspector records enable exploration. Set `interactive` to `true` or `false` on the book to override this choice. Standalone HTML retains its viewer and source records.

The viewport shares pan, zoom, keyboard, wheel, touch and minimap controls with [exploration](exploration.md). Focus a component to follow relationships with the arrow keys. Focus the canvas instead to pan.

- Select (click or Enter) to read the name, kind, description and **Leads to** / **Comes from** links. The inspector overlays a corner of the visible pane without resizing the drawing. It avoids the selection and its immediate neighbors. If the panel would obscure them, use **Show details**. Look in **Display options** when neither edge has room for that button. Long content scrolls inside the panel.
- Selecting from the canvas or inspector keeps the article in place. Child and source navigation stay separate actions.
- Drag **Resize details** toward the drawing to enlarge the panel. Dragging 40 px past its minimum closes it. With the grip focused, arrow keys resize in 16 px steps; one step below the minimum closes the panel. Home and End select the minimum and maximum. Enter or a double-click restores the opening size. Escape, **Close details** or a press on empty canvas clears the selection.

### Move around the canvas

The bottom bar holds **Zoom out**, **Zoom in**, **Fit the whole drawing**, **Back to the opening view** and the minimap from the left, and **Text and settings** at the right. Each icon has a fixed position and a label on hover or keyboard focus. A disabled control dims but keeps its place and stays focusable.

- Pan by dragging the magnified background. Cancellation or lost pointer capture ends a gesture.
- Canvas focus: arrows pan, `+`/`-` zoom, `0` fits.
- Press the drawing to engage it. The wheel scrolls a magnified view and returns to the article at the vertical limits. When the drawing fits, the wheel zooms. Hold Ctrl, Meta or Alt to zoom at any scale. Press Escape, click outside or move focus or the pointer away to release an inline drawing. Full screen responds immediately.
- A swipe scrolls the article. Tap first to pan with one finger or zoom with two. Tap outside an inline drawing to scroll the article again.
- Structured and spatial layouts (kanban, deployment, UML class, database schema, architecture delta, loop, exploded axonometric) open at their top left when they do not fit whole.
- The minimap shows every component and the selection. A rectangle marks the visible area only when the drawing extends beyond the frame. Turn off **Show minimap** to hide the map. Click a component to select it, or empty space to reposition the camera. With focus: canvas keys; Enter selects the component under the camera center.

### Open a child view or full record

Select a component that declares a `child`, or focus it and press Enter or Shift+Enter, or double-click or double-tap it. The child view opens in the same frame. Clicking or double-clicking an arrow or a component without a child keeps the reader on the canvas; full authored records stay under **Text and settings** → **Complete component and relationship source** (and remain addressable by their record fragment IDs). For a double tap on a child-bearing component, lift your finger and touch the same box again in less than 400 ms. Another press or a key interrupts the pair.

Choose the current view's title in the top bar for **All views** and, from the third level down, the **Path**. A single-view assurance case shows its title as plain text.

- From a child, choose **Up to** followed by the parent's title at the left of the top bar. Escape closes an open menu, panel or selection before going up.
- From the source section, **Return to canvas** or Escape restores the selected element and reading position.
- Browser Back restores the path, selection and per-view camera. A direct link starts its own path.

### Keys, settings and full screen

**Key**, the information icon, explains special line styles or opens an assurance case's **Case key**. A figure without special lines, such as a board, has no line key. **Text and settings** holds **Color key**, settings and complete records.

| Figure | Control placement | Description and notes |
| --- | --- | --- |
| Several views or any assurance case | **Key** in the top bar, its slot retained when a view hides it. **Enter full screen** at the right end of that bar. | In **Text and settings** |
| Any other single view | No top bar. **Key** when present and **Enter full screen** precede **Text and settings** in the bottom bar. | Description above the drawing, notes below |

Only one menu or panel opens at a time. Pressing outside, selecting another control or moving focus out of the figure closes it without redirecting focus. Escape returns focus to its opener. In full screen, the first Escape closes an open menu or panel and the next exits. Firefox exits native full screen immediately and closes the panel too; in window-filling mode, the first Escape closes the panel.

Controls normally measure 44 px. Below a frame width of 392 px, both bars keep their slots and order with 40 px icon targets, a 44 px title height and a 40 × 32 px minimap. Below 328 px, icon targets measure 36 px and the bottom bar omits the minimap. The same sizes apply to **Outline** and **Diagram** in an assurance case.

### Print and motion

- Print: a diagram with only assurance-case views prints its full outline, including statements, statuses, evidence paths and full SHA-256 digests. Other diagrams print every drawing and its complete records.
- Motion: a brief, interruptible outline cue marks the newly selected part or view; native geometry does not move. Reduced motion retains selection and path without animation. No autoplay.
- Zoom preserves native world coordinates. Context descriptions remain selectable HTML.
- Technical text: disclosed platform monospace fallback. Headings and prose: packaged CritX.AI faces.

## Palette mapping

[Styling diagrams](../diagram-styling.md#set-the-appearance-and-colors) shows how to configure and [inspect a palette](../diagram-styling.md#read-the-colors); `regen diagram` uses the Triadic default and reads an explicit palette from `--config`.

Mapping sources:

- Type: typed component kind or relationship
- State: typed state, card or delta; or explicit metadata where no typed state owns it
- Assignment: authored assignments and a Kanban card's owner
- Cluster: explicit metadata, then authored group, then computed connected component
- Layer: explicit metadata, then authored stage, then computed graph rank
- Selection: the reader's selected component or relationship
- Vicinity: shortest undirected distance from that selection
- Relation: declared relationship; components use their incident relationships

In `bubble_graph`, a nonempty string in `metadata.attributes.bubble_type` supplies the node’s `type` in place of its component kind and role. Automatic type colors use slots 0 through 5 for `rust`, `docs`, `proof`, `test`, `schema` and `tooling`, respectively. Slot numbers wrap modulo the palette length. Other strings use the standard category hash.

Rules:

- Precedence: automatic mapping, then first matching custom rule, then manual element override.
- Rule operators: equality, membership, existence, integer comparison and Boolean composition over the documented fields, including `custom.name`. Data only: no JavaScript, regexes or URLs.
- View-specific and exact-kind overrides take priority over broader matches. Unused overrides remain visible in the report.
- Color sources: literal RGB, six harmonies (analogous, complementary, split complementary, triadic, tetradic and monochrome) and deterministic seeded variation. Pin individual tones when automatic derivation is not enough.
- The `brand` design is the palette of this guide’s own figures, not for a user’s diagrams.
- ReGen derives readable fills, strokes and labels for both appearances; the exact selected RGB remains in the configuration.
- An explicit configuration palette wins over the diagram’s optional palette.
- A reusable export sets `view` to `null`: no accidental reading position.
- The **Color key** explains the deciding category, rule or override.
- Selection and Vicinity change the view, never the authored palette.
- Computed clusters and layers are layout interpretations, not deployment evidence.

Contracts: [`diagram-palette.schema.json`](../../crates/regen-render/contracts/diagram-palette.schema.json); [`diagram-palette.default.json`](../../crates/regen-render/contracts/diagram-palette.default.json); [`diagram-palette.numeric.json`](../../crates/regen-render/contracts/diagram-palette.numeric.json) (numeric policy: pins derivation, hashing, contrast and bounds); example [`palette-mappings.json`](../../examples/diagrams/palette-mappings.json) (metadata, all predicate families, precedence).

## Embedding API

- Markdown fence: `regen-diagram` embeds a complete `regen.diagram/1` diagram. `regen-mermaid` and `regen-plantuml` opt into portable source parsing. Adapter rules: [Component fences](documentation.md#component-fences).
- Rust exchange: `regen_render::diagram::exchange::read` takes a `Notation`, the source bytes, limits and a cancellation handle. Its result exposes the validated `book` and text `origins`. Pass that diagram to `exchange::write` with the target notation and optional view ID, or use `render_book_fragment_at` for an embedded drawing.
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

### Display options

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
- Reader controls override the resolved presentation for their view, independently of authored input and native color inspection. Reading never changes authored source, palette, revision, the captured context, exported source bytes, semantic metadata, or native palette frames.
- Each fragment keeps the supplied context in an inert `data-rgv-context` template and the resolved options on each view.
- Calling the explicit API: capture the context bytes in the owning adapter's configuration and resource identity.

### Events

All three events bubble. Only the full-record request allows a host to replace the default behavior.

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

### Qualification targets

Use the [qualification recipes](qualification.md#check-recipes) to compare installed payloads with the receipt. Exercise camera movement, keyboard navigation and print on the rendered page; the receipt records geometry, not browser behavior.
