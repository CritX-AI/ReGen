<!-- SPDX-License-Identifier: Apache-2.0 -->
# Draw a diagram from JSON

Explain a system without placing boxes by hand: describe boxes and arrows in JSON. ReGen places them, routes the arrows and writes one HTML file that readers click through, offline.

```sh
regen diagram --input orders.json --output orders
```

## Write a book

Assistive technology reads the book’s `description`; it is not printed above the figure.

Save this as `orders.json`:

```json
{
  "format": "regen.diagram/1",
  "id": "orders",
  "title": "Order flow",
  "description": "How an order moves from cart to delivery.",
  "root": "main",
  "views": [
    {
      "id": "main",
      "title": "From cart to delivery",
      "description": "Three steps and one decision.",
      "layout": {"kind": "flowchart", "direction": "right"},
      "size": "fit",
      "nodes": [
        {"id": "cart", "label": "Cart", "data": {"kind": "start"}},
        {"id": "paid", "label": "Paid?", "data": {"kind": "decision"}},
        {"id": "ship", "label": "Ship", "data": {"kind": "step"}},
        {"id": "done", "label": "Delivered", "data": {"kind": "end"}},
        {"id": "retry", "label": "Ask again", "data": {"kind": "end"}}
      ],
      "edges": [
        {"id": "checkout", "from": "cart", "to": "paid"},
        {"id": "yes", "from": "paid", "to": "ship", "label": "YES"},
        {"id": "no", "from": "paid", "to": "retry", "label": "NO"},
        {"id": "deliver", "from": "ship", "to": "done"}
      ]
    }
  ]
}
```

```sh
regen diagram --input orders.json --output orders
```

```text
Installed orders/index.html
```

Open `orders/index.html`. You wrote no coordinates: ReGen chose the positions and will choose the same ones every time.

```text
orders/
  index.html           the diagram, with fonts inside
  diagram-data.json    your input, unchanged
  regen-diagram.json   a record of what was drawn, with digests
```

A typo is reported with its place, and nothing is written:

```text
… "message":"unknown field `colour`, expected one of `id`, `title`, `description`, `size`, `layout`, `nodes`, `edges`, `notes` at line 13 column 29"
```

## Read a diagram

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "documentation-diagrams",
  "title": "From one JSON book to two places to read it",
  "description": "Select Place and draw, then open its steps.",
  "root": "overview",
  "views": [
    {
      "id": "overview",
      "title": "One book, two outputs",
      "description": "The same file feeds the command and the guide.",
      "layout": {"kind":"architecture","direction":"right"},
      "size": "fit",
      "nodes": [
        {"id":"source","label":"Write the book","technical":"orders.json","description":"Views, boxes and arrows as JSON. You write no coordinates.","data":{"kind":"component","role":"input"}},
        {"id":"renderer","label":"Place and draw","technical":"regen-render","focal":true,"child":"rendering","description":"Checks the whole book, places the boxes and routes the arrows. The same book gives the same drawing every time."},
        {"id":"standalone","label":"One offline page","technical":"regen diagram","description":"index.html with its fonts inside, beside your input and a record of what was drawn.","data":{"kind":"component","role":"store"}},
        {"id":"docs","label":"A figure in a guide","technical":"regen-diagram fence","description":"Renders in place on a Markdown page, as this figure does.","data":{"kind":"component","role":"store"}}
      ],
      "edges": [
        {"id":"capture","from":"source","to":"renderer"},
        {"id":"offline","from":"renderer","to":"standalone"},
        {"id":"component","from":"renderer","to":"docs"}
      ]
    },
    {
      "id":"rendering",
      "title":"The steps from book to drawing",
      "description":"A mistake stops at the check, with a message that names its place.",
      "layout":{"kind":"flowchart","direction":"right"},
      "size":"fit",
      "nodes":[
        {"id":"start","label":"Read the book","data":{"kind":"start"}},
        {"id":"validate","label":"Check every field","description":"An unknown field, a missing view and an oversized view are refused here.","data":{"kind":"step"}},
        {"id":"draw","label":"Place and route","description":"Boxes get positions; arrows go around them.","data":{"kind":"step"}},
        {"id":"finish","label":"Write the files","description":"The three files appear together.","data":{"kind":"end"}}
      ],
      "edges":[
        {"id":"admit","from":"start","to":"validate"},
        {"id":"geometry","from":"validate","to":"draw"},
        {"id":"products","from":"draw","to":"finish"}
      ]
    }
  ]
}
```

- **Select** a box or an arrow to read its description in the adjoining panel. On a phone the panel opens below the drawing. Drag the divider to size the panel. With the divider focused, Home closes the panel, End takes the maximum and Enter restores the default size. Drag it shut, press Escape or select the empty drawing to clear the selection.
- **Explore …** opens a detail view in the same frame. The bar above the drawing names the current view. Choose its name for the path you followed and the index of all views. **Up** returns one layer. Escape closes an open path or detail first, then goes up.
- **Zoom** with `+`, or press the drawing and use the wheel. Drag with the middle button to pan. On a touch screen, swipe to scroll the article, or tap the drawing first to pan and pinch. Tap outside the drawing, move the pointer out or press Escape to scroll the article again. **Fit** or `0` shows the whole drawing.
- The zoom buttons stay in place. A dimmed button is unavailable. The minimap outlines the visible area when part of the drawing is out of view. Turn off **Show minimap** to hide it.
- **About this diagram** opens a key when the drawing uses a special line style. **Diagram text and settings** holds the text alternative, notes, **Color key** and display options.

The frame keeps its place in the article. Where a diagram supplies several arrangements, the column width chooses which one to show.

## Choose a layout

Pick the `layout.kind` that matches your question and start from its example.

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "layouts",
  "title": "A layout for each question",
  "description": "Pick the branch that matches what you want to show.",
  "root": "layouts",
  "views": [
    {
      "id": "layouts",
      "title": "A layout for each question",
      "description": "Pick the branch that matches what you want to show.",
      "layout": {"kind":"tree","root":"question","direction":"down"},
      "size": "fit",
      "nodes": [
        {"id":"question","label":"What do you want to show?","focal":true,"description":"Each layout has an example file to start from. Choose a branch to find the layout for your question."},
        {"id":"architecture","label":"What connects to what","technical":"architecture"},
        {"id":"flowchart","label":"Which branch follows a decision","technical":"flowchart"},
        {"id":"state-machine","label":"Which states and waits exist","technical":"state_machine"},
        {"id":"tree","label":"What breaks down into what","technical":"tree"},
        {"id":"data-flow","label":"Who hands what to whom","technical":"data_flow"}
      ],
      "edges": [
        {"id":"q-architecture","from":"question","to":"architecture"},
        {"id":"q-flowchart","from":"question","to":"flowchart"},
        {"id":"q-state-machine","from":"question","to":"state-machine"},
        {"id":"q-tree","from":"question","to":"tree"},
        {"id":"q-data-flow","from":"question","to":"data-flow"}
      ]
    }
  ]
}
```

| Question | `layout.kind` | Example |
| --- | --- | --- |
| What connects to what, inside which boundary? | `architecture` | [Architecture](../examples/diagrams/graph/architecture.json) |
| Which branch follows a decision? | `flowchart` | [Flowchart](../examples/diagrams/graph/flowchart.json) |
| Which states, waits and end states exist? | `state_machine` | [State machine](../examples/diagrams/graph/state-machine.json) |
| What breaks down into what? | `tree` | [Tree](../examples/diagrams/graph/tree.json) |
| How do phases and shared services fit together? | `high_level` | [High-level platform](../examples/diagrams/graph/high-level.json) |
| Who handles each payload, at which step? | `data_flow` | [Data flow](../examples/diagrams/graph/data-flow.json) |
| What requires what? | `dependency_graph` | [Dependencies](../examples/diagrams/graph/dependency-graph.json) |
| What is queued, active, blocked or done? | `kanban` | [Kanban](../examples/diagrams/structured/kanban.json) |
| Where does each artifact run? | `deployment` | [Deployment](../examples/diagrams/structured/deployment.json) |
| Which classes relate, with which members? | `uml_class` | [UML classes](../examples/diagrams/structured/uml-class.json) |
| Which columns form a foreign key? | `database_schema` | [Database schema](../examples/diagrams/structured/database-schema.json) |
| What changed between two versions? | `architecture_delta` | [Architecture delta](../examples/diagrams/spatial/architecture-delta.json) |
| Which stages feed a growing whole? | `loop` | [Loop](../examples/diagrams/spatial/loop.json) |
| Which parts stack into an assembly? | `exploded_axonometric` | [Exploded assembly](../examples/diagrams/spatial/exploded-axonometric.json) |
| Which evidence supports which claim? | `assurance_case` | [Assurance case](../examples/diagrams/graph/assurance-case.json) |

```sh
regen diagram --input examples/diagrams/graph/architecture.json --output target/architecture
```

## Argue a case

A book made entirely of assurance cases opens as an outline of its Goal Structuring Notation (GSN) argument. Open a claim to see what supports it. A solution cites a file by path and SHA-256. In this example, reading and writing both rely on Sn1: the first branch gives the solution, and the second links back to it. Choose **Diagram** to see how the two arrows meet at one circle.
The drawing opens at reading size; in a tall frame, press the selected element to read its details and Escape to return to the drawing.

A source-link note counts toward the view’s limit of eight notes. In the guide it links to the retained copy of the cited path; a standalone `regen diagram` page shows the path without a link. A case book prints its complete outline. Other books print every drawing and its records.

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "small-case",
  "title": "A small assurance case",
  "description": "Two claims share one test record.",
  "root": "case",
  "views": [{
    "id": "case",
    "title": "Conversions are trustworthy",
    "description": "Each claim points down to what supports it.",
    "size": "fit",
    "layout": {"kind": "assurance_case"},
    "nodes": [
      {"id": "G1", "label": "Conversions are trustworthy", "data": {"kind": "goal", "statement": "Conversions between the supported formats keep every value.", "status": "in_progress"}},
      {"id": "C1", "label": "JSON, YAML and TOML", "data": {"kind": "context", "statement": "Formats in scope: JSON, YAML and TOML."}},
      {"id": "S1", "label": "Argue per direction", "data": {"kind": "strategy", "statement": "Argument over reading and writing separately."}},
      {"id": "G2", "label": "Reading keeps values", "data": {"kind": "goal", "statement": "Every value read appears in the model.", "status": "supported"}},
      {"id": "G3", "label": "Writing keeps values", "data": {"kind": "goal", "statement": "Every value in the model is written.", "status": "supported"}},
      {"id": "G4", "label": "Comments survive", "data": {"kind": "goal", "statement": "Comments survive a round trip.", "undeveloped": true, "status": "planned"}},
      {"id": "Sn1", "label": "Round-trip tests", "data": {"kind": "solution", "statement": "Round-trip test record.", "status": "supported",
        "evidence": {"path": "records/round-trip.json", "sha256": "4d2c8d36f6a1c2e4b6f0a8d3e5c7b9a1d2e4f6a8c0b2d4e6f8a0c2e4b6d8f0a2", "kind": "test"}}}
    ],
    "edges": [
      {"id": "g1-c1", "from": "G1", "to": "C1", "relation": "in_context_of"},
      {"id": "g1-s1", "from": "G1", "to": "S1", "relation": "supported_by"},
      {"id": "s1-g2", "from": "S1", "to": "G2", "relation": "supported_by"},
      {"id": "s1-g3", "from": "S1", "to": "G3", "relation": "supported_by"},
      {"id": "s1-g4", "from": "S1", "to": "G4", "relation": "supported_by"},
      {"id": "g2-sn1", "from": "G2", "to": "Sn1", "relation": "supported_by"},
      {"id": "g3-sn1", "from": "G3", "to": "Sn1", "relation": "supported_by"}
    ]
  }]
}
```

**Case key** counts elements by status, challenge role and type. Select an entry to highlight its members. An exclamation mark identifies a challenged element; a flag identifies an open challenge to another element or relation. Colour and shape distinguish the types. In the drawing, a hollow diamond marks an undeveloped goal. To develop a large branch separately, give a module a `child` view.

## Add a detail view

Give a node a `child` and add a view with that id. In [One book, two outputs](#doc-diagram-1-view-overview), **Place and draw** uses `"child": "rendering"`. Readers reach it through **Explore …**, which shows the title of that view: name the view after what the reader finds there. To open a book on a detail view, add `--view`:

```sh
regen diagram --input examples/diagrams/graph/architecture.json \
  --output target/architecture --view renderer-detail
```

**Keep a view small.** An overview holds up to nine boxes and twelve arrows, an assurance case twelve elements and sixteen arrows; a bigger picture is refused. Split it into an overview and detail views.

## Set the appearance and colors

Diagrams follow the reader's light or dark setting. To fix one, pass a configuration:

```json
{"format":"regen.diagram-config/1","theme":"critx-ai-2026","appearance":"dark","view":null}
```

```sh
regen diagram --input orders.json --config dark.json --output orders
```

Colors come from the default palette, a triadic harmony. The figures in this guide use the guide's own palette. To color by state, owner, group or layer, open **Diagram Studio** in the generated guide, choose **Color by**, and export the palette configuration; pass that file with `--config` in the same way. `--config` and `--view` exclude each other, so set the starting view inside the configuration.

### Read the colors

By default, a box gets its color from its type. In architecture and data-flow figures, the type is the component's role. When a view uses several roles, the key below the drawing names them. Open **Diagram text and settings**, then **Color key: type**, for the color of each box.

| Role | What the box shows | Color in this guide and default outline |
| --- | --- | --- |
| Input (`input`) | Something you supply, such as a document or a rule table. | Oxide brown, solid |
| Work (`backend`) | Work ReGen does, such as measuring a conversion. This is the default. | Cobalt blue, solid |
| Stored (`store`) | Something written and kept, such as a report on disk. | Forest green, rounded |
| Outside (`external`) | Something outside ReGen that takes part, such as an agent host or your own program. | Deep violet, dashed |
| Interface (`boundary`) | Where your code meets ReGen, such as a registered provider or adapter. | Carmine red, dashed |
| Optional (`optional`) | A part you can leave out. | Lilac stone, dashed |

To read a box without relying on its color, match the symbol beside its name to the symbol in the key. For example, a shield marks an interface and four open corners mark an optional part.

For example, this box represents a rule table you supply:

```json
{"id":"rules","label":"Rule table","data":{"kind":"component","role":"input"}}
```

## Edit in the browser

**Diagram Studio**, linked from the generated guide, runs the same renderer in your browser. Browse the example layouts, open one, edit its text or its JSON, and download the source, an SVG or a standalone HTML page. Your edits live in the page until you download them; **export before you leave**.

## Put it in a guide

In a guide written with [`regen docs-dev`](documentation.md), a `regen-diagram` fence with the same JSON renders in place, as on this page. From Rust, call `regen_render::diagram::render_fragment`.

## Next

[Architecture: crates and data flow](architecture.md#doc-diagram-1-view-diagram): from its JSON source to the installed page.


Every field, budget and palette rule is in the [diagram contract](agents/diagrams.md) in the agent track; Studio setup is in the [Diagram Studio guide](../examples/diagram-studio/README.md).
