<!-- SPDX-License-Identifier: Apache-2.0 -->
# Draw and exchange diagrams

Choose the source you want to edit. A native ReGen diagram links an overview to detail views; `regen diagram` also generates multi-depth transformation, deployment, and repository-overview diagrams directly from element traces, deployment reviews, rollout plans, and repository graphs (`--from repo-graph`). To work in Mermaid or PlantUML, check the [support matrix](#support-matrix) or [exchange a review decision](#exchange-a-review-decision). You can [export an image](#export-a-vector-image-or-bitmap) or [prepare a figure for a paper](#use-a-figure-in-a-paper) from any supported source.

If you already have a `regen.diagram/1` file, run this from its directory with your filename:

```sh
regen diagram --input orders.json --output orders
```

## Write a diagram

For a new diagram, [install ReGen](start.md) and save this as `orders.json` in a working directory. `root` names the opening view. Its nodes describe the steps and its edges connect them by ID.

Download the [order flow](../examples/documentation/checkout.json) or its [SVG rendering](../examples/documentation/checkout.svg).

This example uses a flowchart for the payment decision. To show a different relationship, [choose a layout](diagram-layouts.md#choose-a-layout). For claims and evidence, [argue a case](assurance-cases.md#argue-a-case) in Goal Structuring Notation or [follow a claim into another case](assurance-cases.md#follow-a-claim-into-another-case) with `regen gsn`.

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

Run the command above. Keep your sources outside `orders`; ReGen replaces the entire output directory.

```text
Installed orders/index.html
```

Open `orders/index.html`. ReGen computes the layout from the diagram source.

```text
orders/
  index.html           the diagram, with fonts inside
  diagram-data.json    your input, unchanged
  regen-diagram.json   a record of what was drawn, with digests
```

A typo in a field name stops the build before installation:

```text
… "message":"unknown field `colour`, expected one of `id`, `title`, `description`, `size`, `layout`, `nodes`, `edges`, `notes` at line 13 column 29"
```

## Read a diagram

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "documentation-diagrams",
  "title": "Where to read a diagram",
  "description": "Select Place and draw, then open its steps.",
  "root": "overview",
  "views": [
    {
      "id": "overview",
      "title": "One diagram, two outputs",
      "description": "The same file feeds the command and the guide.",
      "layout": {"kind":"architecture","direction":"right"},
      "size": "fit",
      "nodes": [
        {"id":"source","label":"Write the JSON","technical":"orders.json","description":"Define views, boxes and arrows without coordinates.","data":{"kind":"component","role":"input"}},
        {"id":"renderer","label":"Place and draw","technical":"regen-render","focal":true,"child":"rendering","description":"Checks every view, places the boxes and routes the arrows. The same source gives the same drawing every time."},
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
      "title":"Rendering steps",
      "description":"A mistake stops at the check, with a message that names its place.",
      "layout":{"kind":"flowchart","direction":"right"},
      "size":"fit",
      "nodes":[
        {"id":"start","label":"Read the JSON","data":{"kind":"start"}},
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

Select a box or arrow to read its description. If the panel would cover the selection or a neighbor, choose **Show details**. On a narrow screen, look under **Display options**. Drag the divider to resize the panel. **Close details** clears the selection without resetting the camera.

| To | Use |
| --- | --- |
| Inspect a connection | Select its caption, or Tab to the arrow label in the panel and press Enter. Select the neighbor’s name to follow it instead. |
| Open a detail view | Choose **Open** and the child’s title, press Shift+Enter or double-click the box. On touch screens, tap the same box twice, less than 400 ms apart. A double press on an arrow or a box without a child opens its full record. |
| Return to the parent | Choose **Up to** and the parent’s title. Select the current title for **All views** and, from the third level, your **Path**. Escape dismisses an open menu, panel or selection before going up. |
| Pan and zoom | Press the drawing or tap it on a touch screen. Drag to pan, pinch to zoom, or use the arrow keys and `+` or `-`. |
| See the whole drawing | Choose **Fit the whole drawing** or press `0`. **Back to the opening view** restores the original position and zoom. |
| Read without the drawing | Open **Text and settings** for the text alternative, **Color key**, options and complete records. **Key** explains special lines where used. |

Before you interact, the wheel scrolls the article. After a press, the wheel scrolls the drawing under the pointer while it has room to move. At the top or bottom, scrolling continues on the page. Hold Ctrl, Meta or Alt while turning the wheel to zoom. When the drawing fits, the wheel alone zooms.

Press Escape or click outside the drawing to release it. In full screen, the drawing responds immediately. In a detail dialog, scroll over the map to read the rest of the panel.

Hover or focus an icon to read its name. **Enter full screen** sits in the top bar for diagrams with several views and for all assurance cases. For other diagrams, look in the bottom bar. Use **Exit full screen** to return. See [Read the colors](diagram-styling.md#read-the-colors) for the symbols and palette, and [reading controls](agents/diagrams.md#reading-controls) for keyboard resizing, the minimap and Escape in full screen.

### Add a detail view

Give a node a `child` and add a view with that ID. In [One diagram, two outputs](#doc-diagram-1-view-overview), **Place and draw** uses `"child": "rendering"`. Select that node and choose **Open Rendering steps**. Name the view after what the reader finds there.

To start on a detail view, pass its ID with `--view`. For example, from a ReGen checkout:

```sh
regen diagram --input examples/diagrams/graph/architecture.json \
  --output architecture --view monitor-detail
```

Keep an overview to nine boxes and twelve arrows. Split a larger picture into detail views and check the [limits for your layout](agents/diagrams.md#budgets).

## Generate diagrams from traces and deployments

Reviewers often need to see how a transformation step operates and how source and target artifacts are structured without hand-authoring diagram JSON. `regen diagram` constructs deterministic, bounded multi-view `regen.diagram/1` books from element traces (`--from trace`), workload reviews (`--from workload`), and startup-wave rollout reviews (`--from rollout`), at four selectable depths via `--depth`.

| Depth | Views included | What it explains |
| --- | --- | --- |
| `summary` | Overview only | Source, intermediate, and target artifacts linked through each transformation step or startup wave |
| `steps` | Overview and per-step views | Admission checks, rule dispositions, loss policies, secret screening, and conflict or readback gates |
| `structure` | Overview and per-artifact views | Internal anatomy of each artifact (services, requirements, resources, or top-level path groups) with UTF-8 byte ranges |
| `full` (default) | Three-tier interactive book | Both step views and artifact structure views, plus field-level source-to-target byte-span mapping views |

Generated sources can occupy up to 4 MiB by default or 16 MiB with `--capacity large`. Both limits include the entire JSON file. The view and layout limits stay the same.

Generate a book from a saved trace or review record and render it to HTML, SVG, PNG, TikZ, CeTZ, native JSON, or topology Mermaid and PlantUML:

```sh
regen diagram --from trace --depth full --input trace.json --output trace-book
regen diagram --from workload --depth steps --input receipt.json --to svg --output workload-svg
regen diagram --from rollout --depth summary --input rollout.json --to mermaid --projection topology --output waves
```

You can also install a standalone interactive HTML book directly from `regen workload` or `regen trace` with `--diagram NEW_DIR` and optional `--diagram-depth`:

```sh
regen workload --from compose --to terraform --input examples/deployment/source.compose.yaml --diagram tf-diagram --diagram-depth full --public-data --ack-projection-only --json
regen trace --from json --to toml --input examples/transformations/inputs/toml-compatible.json --diagram json-toml-diagram --diagram-depth structure > trace.json
```

`regen workload ... --diagram` combines the deployment receipt gates and the UTF-8 byte-span element trace into one interactive book; `regen trace ... --diagram` installs the HTML book while keeping standard output as the `regen.element-trace/2` JSON record.

### Generate repository overview books

To maintain an architectural overview that agents update automatically and humans inspect or forge with architectural annotations, supply either a `critx.repo-graph/1` JSON artifact (such as one emitted by `critx-workflow repo-graph` with `.critx/repo-graph.forge.json` overlays) or a `regen.graph/1` lineage graph to `regen diagram --from repo-graph`:

```sh
regen diagram --from repo-graph --depth full --input repo-graph.json --output repo-book
regen diagram --from repo-graph --depth summary --to svg --input repo-graph.json --output repo-svg
```

Each depth produces a bounded `regen.diagram/1` book within nine nodes, twelve edges, and three groups per view: `summary` draws top-level subsystems and packages; `steps` adds build and verification workflow stages alongside forged notes; `structure` adds per-package module and contract views; and `full` links exported symbols, tests, requirement IDs, and GSN assurance nodes. Use `regen graph` when you also want the zero-JavaScript occurrence ledger and conjunctive path obligation check over a `regen.graph/1` file.

## Exchange diagrams

Use `regen diagram` to exchange directed graphs, decision flows, flat state machines and class diagrams. Choose a [supported profile](#support-matrix) and set `--from` explicitly. The default input is a native JSON diagram, regardless of the filename. The default output is interactive HTML. You do not need Java, Node.js or a diagram server.

### Start with a Mermaid graph

Save this as `pipeline.mmd`. The first line sets the direction from left to right. Each edge has a short label.

```mermaid
flowchart LR
    src["Read input"] -->|valid| model["Typed view"]
    model -->|emit| dest["Write output"]
```

```sh
regen diagram --from mermaid --input pipeline.mmd --output page
regen diagram --from mermaid --input pipeline.mmd --to plantuml --output uml
regen diagram --from plantuml --input uml/diagram.puml --to regen --output native
```

Open `page/index.html`. Inspect the connections and labels, then compare `uml/diagram.puml` with `native/diagram-data.json`. Both conversions use the same validated diagram model. Neither uses the rendered drawing as input.

```regen-mermaid
flowchart LR
    src["Read input"] -->|valid| model["Typed view"]
    model -->|emit| dest["Write output"]
```

## Exchange a review decision

Start with [review.mmd](../examples/documentation/exchange/review.mmd). An approved draft goes to **Publish**. The other branch leads to **Revise**. You can edit the same decision in [PlantUML](../examples/documentation/exchange/review.puml) or [ReGen JSON](../examples/documentation/exchange/review.json).

Save the Mermaid file as `review.mmd`. Use a separate output directory for each step:

```sh
regen diagram --from mermaid --input review.mmd --to plantuml --output uml
regen diagram --from plantuml --input uml/diagram.puml --to regen --output native
regen diagram --input native/diagram-data.json --to svg --output vector
```

Open `vector/view-1-diagram/figure.svg` and compare both destinations with the [SVG rendering](../examples/documentation/exchange/review.svg), which uses the [guide palette](diagram-styling.md#reuse-a-palette) on dark paper. The generated JSON spells out defaults that the linked example omits.

To take an edit back to Mermaid, change `Approved?` to `Reviewed?` in `native/diagram-data.json`. Export the edited model and read the PlantUML result back:

```sh
regen diagram --input native/diagram-data.json --to plantuml --output edited
regen diagram --from plantuml --input edited/diagram.puml --to mermaid --output back
```

In `back/diagram.mmd`, look for the new question, the `yes` link to `P` and the `no` link to `R`. The writers can change spacing and declaration order. To update the picture, repeat the SVG command with the edited JSON.

### Start with a PlantUML state machine

Save this as `cycle.puml`. The initial arrow enters `Idle`. The two exits from `Active` describe different events.

```plantuml
@startuml
[*] --> Idle
Idle --> Active : start
Active --> Idle : reset
Active --> [*] : done
@enduml
```

```sh
regen diagram --from plantuml --input cycle.puml --to mermaid --output state
regen diagram --from mermaid --input state/diagram.mmd --output preview
```

```regen-plantuml
@startuml
[*] --> Idle
Idle --> Active : start
Active --> Idle : reset
Active --> [*] : done
@enduml
```

`[*]` denotes the initial state at the source of a transition and the final state at its target. The native diagram uses `ε` for an absent event label. It does not infer a guard or simulate execution.

### Keep decision branches editable

A rectangle-only graph does not identify a decision. A diamond in this Mermaid flowchart does. The incoming and outgoing arrows distinguish the starting point from the two outcomes.

```mermaid
flowchart LR
    S([Start]) --> Q{Ready?}
    Q -->|yes| F([Done])
    Q -->|no| H([Hold])
```

The PlantUML writer uses a labeled hexagon with `<<decision>>` and ellipses with `<<terminator>>`. These shapes describe a branch, not an executable activity. ReGen preserves the role and labeled exits, not the placement of the shapes.

### Preserve ownership between classes

In a class diagram, which end carries the diamond matters. This Mermaid source describes one page owning one or more sections:

```mermaid
classDiagram
class Page
class Section
Page "1" *-- "1..*" Section : owns
```

Save the source as `page.mmd`. Run `regen diagram --from mermaid --input page.mmd --to plantuml --output classes`. In `classes/diagram.puml`, the writer may reverse the statement to put the owner on the right. The filled diamond and `1` still belong to `Page`.

### Keep the connections of a richer view

A dependency graph has more information than boxes and arrows. For example, a dependency can name a package role and mark a return edge in a cycle. To share just the connections, use `--projection topology` explicitly:

```sh
regen diagram --input examples/diagrams/graph/dependency-graph.json \
  --to mermaid --projection topology --output dependencies
```

Open `dependencies/diagram.mmd` to edit the graph. Check `diagram-exchange.json` for renamed node IDs and for what the text omits. A projection of an architecture change includes the before and after links, not a snapshot of either system. Re-importing the text yields a graph, not the original layout. ReGen never chooses this reduction for you.

## Support matrix

**Read** and **write** refer to the subsets of [Mermaid 12.4.1](https://www.npmjs.com/package/mermaid/v/12.4.1) and [PlantUML 1.2026.10](https://github.com/plantuml/plantuml/releases/tag/v1.2026.10) that ReGen supports.

```regen-matrix
{
  "title": "Exchange by diagram type",
  "rows": {"label":"Diagram type","items":["Architecture","Flowchart","State machine","Tree","High-level platform","Data flow","Dependencies","Kanban","Deployment","UML classes","Database schema","Architecture delta","Loop","Exploded assembly","Assurance case"]},
  "columns": {"label":"Format and operation","items":["Mermaid read","Mermaid write","PlantUML read","PlantUML write"],"hints":{"Mermaid read":"Import a `Mermaid` source into ReGen","Mermaid write":"Export one ReGen view to `Mermaid`","PlantUML read":"Import a `PlantUML` source into ReGen","PlantUML write":"Export one ReGen view to `PlantUML`"}},
  "legend": [["E","Editable subset"],["T","Topology export only"],["A","Related notation only"],["-","No exchange"]],
  "cells": {
    "Architecture": "EEEE",
    "Flowchart": "EEEE",
    "State machine": "EEEE",
    "Tree": "ATAT",
    "High-level platform": "ATAT",
    "Data flow": "ATAT",
    "Dependencies": "ATAT",
    "Kanban": "AA--",
    "Deployment": "ATAT",
    "UML classes": "EEEE",
    "Database schema": "ATAT",
    "Architecture delta": "-T-T",
    "Loop": "ATAT",
    "Exploded assembly": "----",
    "Assurance case": "----"
  },
  "hints": {
    "Architecture": {"Mermaid read":"Rectangles in `flowchart LR` or `TB`. No groups or custom roles.","Mermaid write":"Rectangles in `flowchart LR` or `TB`. No groups or custom roles.","PlantUML read":"Rectangles with directed links. No groups or custom roles.","PlantUML write":"Rectangles with directed links. No groups or custom roles."},
    "Flowchart": {"Mermaid read":"Use decisions or terminators. Rectangles alone describe an architecture.","Mermaid write":"Use decisions or terminators. Rectangles alone describe an architecture.","PlantUML read":"Mark the hexagon as a decision and the use cases as terminators.","PlantUML write":"Mark the hexagon as a decision and the use cases as terminators."},
    "State machine": {"Mermaid read":"Flat `stateDiagram-v2` with initial and final `[*]`.","Mermaid write":"Flat `stateDiagram-v2` with initial and final `[*]`.","PlantUML read":"Flat states with initial and final `[*]`.","PlantUML write":"Flat states with initial and final `[*]`."},
    "Tree": {"Mermaid read":"Mind maps can express a hierarchy. No typed import.","Mermaid write":"`--projection topology`. Only nodes and connections survive.","PlantUML read":"Mind maps and WBS can express a hierarchy. No typed import.","PlantUML write":"`--projection topology`. Only nodes and connections survive."},
    "High-level platform": {"Mermaid read":"Architecture and C4 diagrams have boundaries. No typed import.","Mermaid write":"`--projection topology`. Only nodes and connections survive.","PlantUML read":"Component diagrams have boundaries. No typed import.","PlantUML write":"`--projection topology`. Only nodes and connections survive."},
    "Data flow": {"Mermaid read":"Flowcharts and swimlanes can group steps. No typed import.","Mermaid write":"`--projection topology`. Only nodes and connections survive.","PlantUML read":"Activity diagrams can use swimlanes. No typed import.","PlantUML write":"`--projection topology`. Only nodes and connections survive."},
    "Dependencies": {"Mermaid read":"Directed flowcharts can show dependencies. No typed import.","Mermaid write":"`--projection topology`. Only nodes and connections survive.","PlantUML read":"Components can show dependencies. No typed import.","PlantUML write":"`--projection topology`. Only nodes and connections survive."},
    "Kanban": {"Mermaid read":"`Mermaid` has a distinct Kanban syntax. No typed import.","Mermaid write":"`Mermaid` has a distinct Kanban syntax. No typed export."},
    "Deployment": {"Mermaid read":"Architecture diagrams can show services. No typed import.","Mermaid write":"`--projection topology`. Only nodes and connections survive.","PlantUML read":"Deployment diagrams can show nodes and artifacts. No typed import.","PlantUML write":"`--projection topology`. Only nodes and connections survive."},
    "UML classes": {"Mermaid read":"`classDiagram` with fields, operations and typed relationships.","Mermaid write":"`classDiagram` with fields, operations and typed relationships.","PlantUML read":"Classes, interfaces and abstract classes with typed relationships.","PlantUML write":"Classes, interfaces and abstract classes with typed relationships."},
    "Database schema": {"Mermaid read":"Entity relationship diagrams can show tables. No typed import.","Mermaid write":"`--projection topology`. Only nodes and connections survive.","PlantUML read":"Information engineering diagrams can show tables. No typed import.","PlantUML write":"`--projection topology`. Only nodes and connections survive."},
    "Architecture delta": {"Mermaid write":"`--projection topology`. Only nodes and connections survive.","PlantUML write":"`--projection topology`. Only nodes and connections survive."},
    "Loop": {"Mermaid read":"A graph can show a cycle. No typed import.","Mermaid write":"`--projection topology`. Only nodes and connections survive.","PlantUML read":"An activity can show a loop. No typed import.","PlantUML write":"`--projection topology`. Only nodes and connections survive."}
  }
}
```

The [layout gallery](diagram-layouts.md) shows all 15 native ReGen layouts. **Read** imports a text source into the named layout. **Write** exports one native view; use `--view ID` to select it.

**Editable subset** requires a view that fits the [portable profile](agents/diagrams.md#portable-source-notation). Keep the native source for roles, notes, styling and other views.

**Topology export** uses `--projection topology`. ReGen writes a directed graph, not the original diagram type. Importing that graph gives an architecture. You can also request this reduction for a linked view with an editable subset.

**Related notation** means the language has a similar construct, but ReGen does not convert it. For example, [Mermaid ER diagrams](https://mermaid.js.org/syntax/entityRelationshipDiagram.html) and [PlantUML information engineering diagrams](https://plantuml.com/ie-diagram) describe relationships. They do not specify how to recover a native schema’s column constraints or delete actions.

**Rendering** is one-way for every row. HTML retains interactive views. SVG and PNG are images. The [TikZ and CeTZ figures](#use-a-figure-in-a-paper) remain editable in the typesetter. ReGen does not read them back as models.

## Export a vector image or bitmap

Choose **SVG** for an illustration that must stay sharp as the reader zooms. Choose **PNG** for software that accepts bitmaps but not SVG. Both use the same laid-out view. Keep the diagram source for editing.

```sh
regen diagram --input orders.json --to svg --output vector
regen diagram --input orders.json --to png --output bitmap
```

The default build includes both SVG and PNG (`diagram` and `diagram-png`). Each `view-N-ID` directory contains `figure.svg` or `figure.png`; pass `--view ID` to export one view.

Both images have transparent backgrounds. Use `appearance` to [match the label colors to the page](diagram-styling.md#set-the-appearance-and-colors). For an opaque canvas, [set `background` to `paper`](diagram-styling.md#print-or-export-a-view).

### Put it in a guide

Use `regen-diagram` for native JSON, `regen-mermaid` for Mermaid or `regen-plantuml` for PlantUML. Plain `mermaid` and `plantuml` fences show source code. See [Write a guide in Markdown](documentation.md) or the Rust [embedding API](agents/diagrams.md#embedding-api).

## Use a figure in a paper

Start with the [review flowchart](diagram-layouts.md#flowchart). Export it for the typesetter you use:

```sh
regen diagram --input examples/diagrams/graph/flowchart.json --to tikz --output latex
regen diagram --input examples/diagrams/graph/flowchart.json --to cetz --output typst
```

![Compiled review flowchart: a draft is reviewed, revised, rendered or withheld.](../examples/diagrams/publication/review.png)

TikZ and CeTZ use the light print palette regardless of this guide’s on-screen appearance. The next export replaces the whole output directory, including hand edits. Copy the figure into your paper and adapt the copy:

```sh
cp latex/view-1-review/figure.tex paper/review.tex
cp typst/view-1-review/figure.typ paper/review.typ
```

**LaTeX:** [TikZ source](../examples/diagrams/publication/figure.tex) and [compiled PDF](../examples/diagrams/publication/tikz.pdf). The examples were compiled with Tectonic 0.15.0 (XeTeX). Try `tectonic preview.tex` inside `latex/view-1-review`. The preview uses the `standalone` class and `fontspec`, so it needs Tectonic, XeLaTeX or LuaLaTeX.

The figure alone needs only `tikz` and `\usetikzlibrary{calc,arrows.meta}`. Load those in the paper and use `\input{review.tex}` inside a `figure`. Choose a font that covers your labels. pdfLaTeX has not been tested.

**Typst:** [CeTZ source](../examples/diagrams/publication/figure.typ) and [compiled PDF](../examples/diagrams/publication/cetz.pdf). The examples were compiled with Typst 0.15.1 and CeTZ 0.4.2. Try `typst compile preview.typ` inside `typst/view-1-review`. The preview sets the page size; only the figure and its imported CeTZ package are needed in the paper. Use `#figure(include "review.typ", caption: [Review a draft])`.

Node names start at 9 pt. The first comment gives the natural layout width. For a smaller print, change `\rgUnit` from `.75pt` in TikZ or `unit` from `0.75pt` in CeTZ. For example, `0.6pt` prints at 80% and reduces node names to 7.2 pt.

For a wide view, span both columns or turn the page first. A much wider view, such as the 38.1 cm assurance argument in this guide, will not fit at a legible size. Draw part of it as a detail view and export just that view with `--view ID`.

To widen a node, edit `\rgFrame` (TikZ) or `width-…` (CeTZ). Titles wrap and frames grow equally up and down. Detail rows and ports follow the frame; neighboring frames and zones stay put. Move a neighbor by changing its center. Bends and labels use offsets from the endpoints’ midpoint.

Each figure keeps the widest arrangement, light palette, full titles, visible rows, zones, dashed outlines and directed relationships. A challenge to a relationship keeps its intersection. Status symbols and projected corners are approximate. Fonts affect spacing and wrapping.

Exports omit browser controls, links, inspector descriptions, kind icons and crossing bridges. ReGen neither compiles figures nor imports edits. Keep the [native diagram](agents/diagrams.md) for later changes.
