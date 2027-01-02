<!-- SPDX-License-Identifier: Apache-2.0 -->
# Draw and exchange diagrams

Use a native diagram to link an overview to detail views. If you already have a trace, a review or a measurement declaration, [generate the book from that record](#generate-diagrams-from-traces-and-deployments). For editable Mermaid or PlantUML, check the [support matrix](#support-matrix) or [exchange a review decision](#exchange-a-review-decision). You can [export an image](#export-a-vector-image-or-bitmap) or [prepare a figure for a paper](#use-a-figure-in-a-paper) from any supported source.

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
| Open a detail view | Select a box that leads to a child view, or focus it and press Enter or Shift+Enter. Boxes and arrows without a child view stay on the canvas when clicked or double-clicked. |
| Return to the parent | Choose **Up to** and the parent’s title. Select the current title for **All views** and, from the third level, your **Path**. Escape dismisses an open menu, panel or selection before going up. |
| Pan and zoom | Press the drawing or tap it on a touch screen. Drag to pan, pinch to zoom, or use the arrow keys and `+` or `-`. |
| See the whole drawing | Choose **Fit the whole drawing** or press `0`. **Back to the opening view** restores the original position and zoom. |
| Read without the drawing | Open **Text and settings** for the text alternative, **Color key**, options and complete records. **Key** explains special lines where used. |

Before you interact, the wheel scrolls the article. After a press, the wheel scrolls the drawing under the pointer while it has room to move. At the top or bottom, scrolling continues on the page. Hold Ctrl, Meta or Alt while turning the wheel to zoom. When the drawing fits, the wheel alone zooms.

Press Escape or click outside the drawing to release it. In full screen, the drawing responds immediately. In a detail dialog, scroll over the map to read the rest of the panel.

Hover or focus an icon to read its name. **Enter full screen** sits in the top bar for diagrams with several views and for all assurance cases. For other diagrams, look in the bottom bar. Use **Exit full screen** to return. See [Read the colors](diagram-styling.md#read-the-colors) for the symbols and palette, and [reading controls](agents/diagrams.md#reading-controls) for keyboard resizing, the minimap and Escape in full screen.

A guide embeds a single view as a static figure when the drawing already shows the available information. Descriptions on nodes or edges, extra records and child views enable the inspector. Set `"interactive": true` or `"interactive": false` on the book to choose explicitly. Standalone HTML keeps the viewer.

### Add a detail view

Give a node a `child` and add a view with that ID. In [One diagram, two outputs](#doc-diagram-1-view-overview), **Place and draw** uses `"child": "rendering"`. Select that node and choose **Open Rendering steps**. Name the view after what the reader finds there.

To start on a detail view, pass its ID with `--view`. For example, from a ReGen checkout:

```sh
regen diagram --input examples/diagrams/graph/architecture.json \
  --output architecture --view monitor-detail
```

Keep an overview to nine boxes and twelve arrows. Split a larger picture into detail views and check the [limits for your layout](agents/diagrams.md#budgets).

## Argue and link assurance cases

The [`assurance_case` layout](diagram-layouts.md#assurance-case) adds dedicated review controls beyond standard diagram views:

- **Multi-mode presentation:** Toggle between a collapsible hierarchical **Outline** and the Goal Structuring Notation **Diagram** in the top bar; for multi-repository or subsystem arguments bound in a `critx.assurance-set/1` file, `regen gsn` adds an interactive cross-case **Map** that isolates individual modules and follows away goals (`AG`) across case boundaries.
- **Case key and dialectical challenges:** Filter elements by GSN kind or verification state (`supported`, `in_progress`, `planned`, `open challenge`, `defeated`) and inspect `challenges` arrows targeting claims or inference links.
- **Byte-verified citations:** Each solution records its finding alongside the relative path, artifact kind, and SHA-256 digest of the inspected bytes in the docked inspector.

Follow the full tutorial in [Building assurance cases](assurance-cases.md), [record and test a defeater](assurance-cases.md#record-a-defeater), or inspect [ReGen’s release assurance case](qualification.md#read-the-assurance-case).

## Generate diagrams from traces and deployments

Choose the record that contains the relationship you want to inspect. ReGen reads one JSON artifact and builds a native diagram. Use `--to regen` to keep that book for editing or omit `--to` for offline HTML.

| `--from` | Input | What to inspect |
| --- | --- | --- |
| `trace` | `regen.element-trace/1` or `/2` | Conversion steps, artifact structure and source-to-target byte ranges |
| `workload` | Workload review, public workload or stack verdict | Services, target decisions and outstanding obligations |
| `rollout` | `critx.rollout-review/1` | Startup waves, strict precedence and service readiness |
| `repo-graph` | `critx.repo-graph/2` with optional architectural overlay, `critx.repo-graph/1` or `regen.graph/1` | Subsystems, packages, definitions and bindings |
| `requirements` | `regen.requirement-set/1`, `critx.add-bundle/2` or `critx.add-bundle/1` | Requirement statements, missing links or aggregate trace counts |
| `metrics` | A transformation metrics record or measure set | How many source units reached each disposition |
| `measurement` | `critx.target-measurement/1` or `critx.instrumentation-equivalence/1` | Channel minima, clock domain or instrumentation budget |

Use `--depth summary` for the overview, `steps` for operations and checks, or `structure` for source and target details. The default `full` combines both and includes field mappings where supplied. Requirement rows and measurement channels can span pages at any depth.

ReGen reads up to 4 MiB of generated source by default or 64 MiB with `--capacity large`. Both limits include the entire JSON file. The source format, view and layout limits still apply.

Use a separate output directory for each product.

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

### Find critical startup services

At `steps` or `full` depth, open **DAG and cycle gate** in the rollout checks. Each selected service takes one wave. An arrow runs from the provider to the consumer. ReGen checks the earliest wave against all strict predecessors, then works backward from the last wave to calculate the latest start. Total float is the difference. A service with zero float lies on a critical path, including every tied branch.

For independent branches, a common readiness gate can add one wave to the displayed finish while preserving each service's float. Larger schedules show consecutive wave ranges. Inspect a range for each service’s float computed before grouping. In a long list, the slot number refers to the position in the input, starting at one.

### Inspect requirements and verification links

A trace page holds up to eight requirements in source order. The overview can span up to 32 pages. Domain trees share that 32-view budget. The source cell cites the bound document or the set of sources. The requirement ID and statement identify the row. The final two cells name the linked design and verification elements. The standard requirement set supplies scope and strength. The diagram reader also accepts explicit `satisfied_by` and `verified_by` fields on a row, each an ID or an object with `id` and `label`. **No linked element** and **No verification** mark missing references. A required strength such as V2 describes the requested check. It cannot establish that the check ran.

At `structure` or `full` depth, open a row to inspect the domain hierarchy. An ADD bundle supplies implementation and verification counts plus bindings to the repository graph and assurance case. Its summary preserves that aggregate scope.

```sh
regen diagram --from requirements --input examples/specification/entries-set.json \
  --depth structure --output requirement-book
```

### Compare transformation outcomes

Use `--from metrics` for `regen.metrics/1`, `regen.measure-set/1`, or the `regen.transformation-metrics` and `regen.transformation-metrics-set` files that ReGen writes in versions 1 and 2. Read the Sankey from source universe through the transformation to the outcomes. Each source unit contributes once. Mapped and passthrough values count as carried. Excluded and failed units retain separate outcomes. A share alone supplies the carried count and its denominator.

A set with different units or missing cases uses case outcomes in its overview. At `steps` or `full` depth, open the transformation to inspect each member in its own units. A book fits 25 member views with their navigation trees. Use `summary` for larger sets of up to 256 cases. To exchange a single view, select it by ID.

```sh
regen diagram --from metrics --input regen-metrics-set.json --depth steps --output outcomes
regen diagram --input outcomes/diagram-data.json --view overview --to mermaid --output flows
```

### Read a declared measurement budget

Use `--from measurement` to inspect the declared environment and compare it with the required environment, if supplied. A target measurement names its clock and specifies minimum sample counts. The axis counts samples. Select a channel to read its bounds, scale and unit. An instrumentation declaration supplies a deadline and maximum overhead in microseconds. If the instrumented run must meet the deadline, the baseline track reserves the overhead within that budget. Otherwise the axis extends by the allowed overhead. These tracks illustrate limits. They contain no runtime observations.

```sh
regen diagram --from measurement --input instrumentation.json --to svg --output budget
```

### Generate repository overview books

Use `regen diagram --from repo-graph` to inspect a repository graph. The default architecture layout shows components and their dependencies. The `bubble_graph` layout sizes each bubble by the bytes it owns. The shorter name `bubble` selects the same layout.

```sh
regen diagram --from repo-graph --depth summary --to svg --input repo-graph.json --output repo-svg
regen diagram --from repo-graph --layout bubble_graph --depth full --input repo-graph.json --output repo-book
```

A `critx.repo-graph/2` record supplies the observations. To include an architectural overlay, pass one JSON object with the graph in `graph` and a `critx.repo-graph-overlay/1` record in `overlay`. The diagram reader also accepts `repo_graph` and `repo_graph_overlay` as field names, or an overlay embedded in the graph. Use complete records with matching workspace IDs. A standalone `record` conversion keeps the two contracts separate.

At full depth, open a subsystem, a package and a module to reach symbols, test links, requirements and GSN evidence. Without subsystems, the book starts at packages and directories. Unassigned items remain accessible. Historical `critx.repo-graph/1` bubbles follow directories. Use `regen graph` for the occurrence ledger and path checks on a `regen.graph/1` evidence graph.

Each source contributes its byte length once. Other occurrences identify the owner. Zero-byte items have a minimum visible area. In views of up to eight bubbles, ReGen enlarges small bubbles when needed to fit names and counts. Use the badges to compare sizes. A leading `~` marks a rounded value.

The default palette colors a group by the artifact type with the largest combined byte count. Each empty file contributes one byte to this comparison. Ties favor the type with more files. If the file counts also match, ReGen gives priority to source code, proofs, tests, schemas, documentation and tooling in that order. Open **Color key** to check the assignment for each bubble.

The inspector shows the original key, line, byte length, digest and incoming and outgoing links where available. For annotations it compares the bound digest with the source digest or the digest of the canonical target row. A missing target or absent binding has its own status.

| Bubble arrow | Meaning |
| --- | --- |
| Solid | Observed dependency, import or read from a build target to an input |
| Dashed | Architectural overlay link, input or annotation |
| Dotted | Requirement implementation, verification or GSN evidence |
| Dash-dot | Stale annotation binding |

Click a parent bubble or press Enter to open it. Shift+Enter inspects the parent in place. Select a leaf or an arrow to read its details below the drawing. Arrow keys move between bubbles. The breadcrumb path appears on the first descent. Escape closes an open panel or clears a selection first, then goes up one level. Backspace and Alt+Up go up directly. Home returns to the root. Zoom in over a parent to enter it, or zoom out past the fitted view to return to the previous framing and focus.

Use `summary`, `steps` or `structure` for the first one, two or three levels. A bubble book allows 160 views with up to 32 nodes and 64 edges each. The architecture layout allows nine nodes and twelve edges per view. Follow a numbered overflow bubble for another page. The view and item details report counts when a limit prevents expansion. Open **Text and settings** for the line key, source records and snapshot digests.

## Exchange diagrams

Set `--from mermaid` or `--from plantuml` to read text. The filename never selects a reader. ReGen parses the supplied bytes locally and validates the resulting view. It refuses directives, includes, markup and scripts. No diagram server or preprocessor runs.

The [support matrix](#support-matrix) distinguishes seven editable projections. A text export writes the projection name in `diagram-exchange.json`. Match each node and edge ID to its half-open UTF-8 byte range in the original or emitted text. An implicit node can share part of its first edge's range.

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

Open `vector/view-1-diagram/figure.svg` and compare both destinations with the [SVG rendering](../examples/documentation/exchange/review.svg), which uses the [guide palette](diagram-styling.md#reuse-a-palette) on a transparent background. The generated JSON spells out defaults that the linked example omits.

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

### Keep message order and activation

A sequence has two to six participants and one to twelve ordered messages. Declare each participant or actor, or let its first message introduce it. An activation starts at the receiver. A deactivation ends at the sender. A standalone `activate` or `deactivate` applies to the preceding message. Up to two nonnested `opt`, `loop` or `alt` blocks can group messages. Each branch needs a guard and at least one message.

```mermaid
sequenceDiagram
actor Client
participant Queue as Work queue
Client->>+Queue: submit
Queue-->>-Client: accepted
opt subscribed
Queue-)Client: notify
end
```

```regen-mermaid
sequenceDiagram
actor Client
participant Queue as Work queue
Client->>+Queue: submit
Queue-->>-Client: accepted
opt subscribed
Queue-)Client: notify
end
```

Mermaid writes calls as `->>`, returns as `-->>` and asynchronous messages as `-)`. PlantUML uses `->`, `-->` and `->>` respectively. The PlantUML suffixes `++` and `--` follow the receiver. Compare the message kinds when moving between the two languages.

### Exchange tables and foreign keys

An [ER diagram](https://mermaid.js.org/syntax/entityRelationshipDiagram.html) or a [PlantUML entity](https://plantuml.com/ie-diagram) names tables at each end of a relationship. ReGen also needs the columns. Mark the referencing column `FK` and its target `PK` or `UK`. Use a name such as `Account_id` to distinguish competing references to `Account.id`. ReGen refuses ambiguous matches.

```mermaid
erDiagram
Account {
    int id PK
}
Invoice {
    int id PK
    int Account_id FK
}
Account ||--o{ Invoice : owns
```

The native edge runs from `Invoice.Account_id` to `Account.id`. The edge description retains both counts and the reading direction of the verb. The importer uses the `public` schema and `NO ACTION` for deletes. Keep other delete actions and indexes in native JSON. A view holds up to five tables and six links. All 1–16 columns per table survive import, with up to eight visible rows including the key endpoints.

### Exchange quantitative flows

Start a Mermaid Sankey with `sankey-beta` or `sankey`. Each CSV record contains a source label, a target label and a positive finite quantity. Enclose commas and line breaks in double quotes and double an embedded quote. Blank lines and whole-line `%%` comments are skipped.

```mermaid
sankey-beta
"Source, typed values",Convert,12
Convert,Carried,10
Convert,Excluded,2
```

```regen-mermaid
sankey-beta
"Source, typed values",Convert,12
Convert,Carried,10
Convert,Excluded,2
```

ReGen assigns stages by longest path from a source. The larger of a node's incoming and outgoing totals determines its throughput. Keep the graph acyclic with two to nine nodes, one to twelve flows and two to four stages. The writer emits `sankey-beta` and preserves each quantity's spelling. CSV uses labels for identity and omits native IDs, stage names, units and child links. PlantUML has no native Sankey projection. Use Mermaid for quantities or request topology for connections alone.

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
  "rows": {"label":"Diagram type","items":["Architecture","Flowchart","State machine","Tree","High-level platform","Data flow","Dependencies","Kanban","Deployment","UML classes","Database schema","Architecture delta","Loop","Exploded assembly","Assurance case","Sequence","Steps","Layer stack","Packet structure","Requirement traceability","Schedule network","Sankey","Timing diagram","Fault tree"]},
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
    "Database schema": "EEEE",
    "Architecture delta": "-T-T",
    "Loop": "ATAT",
    "Exploded assembly": "----",
    "Assurance case": "----",
    "Sequence": "EEEE",
    "Steps": "-T-T",
    "Layer stack": "----",
    "Packet structure": "----",
    "Requirement traceability": "----",
    "Schedule network": "-T-T",
    "Sankey": "EE-T",
    "Timing diagram": "----",
    "Fault tree": "-T-T"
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
    "Database schema": {"Mermaid read":"Use `erDiagram` with explicit keys.","Mermaid write":"Keep recoverable column endpoints and counts.","PlantUML read":"Use entity blocks and crow's feet.","PlantUML write":"Use NO ACTION and the imported cardinalities."},
    "Sequence": {"Mermaid read":"Use sequenceDiagram.","Mermaid write":"Preserve message order and guards.","PlantUML read":"Start with a participant, actor or labeled message.","PlantUML write":"Calls and asynchronous messages use different arrows from Mermaid."},
    "Steps": {"Mermaid write":"Only directed links survive.","PlantUML write":"Only directed links survive."},
    "Schedule network": {"Mermaid write":"Durations and float are omitted.","PlantUML write":"Durations and float are omitted."},
    "Sankey": {"Mermaid read":"Use three CSV fields per flow.","Mermaid write":"Keep labels and quantities.","PlantUML write":"Topology omits quantities."},
    "Fault tree": {"Mermaid write":"Topology omits gates.","PlantUML write":"Topology omits gates."},
    "Architecture delta": {"Mermaid write":"`--projection topology`. Only nodes and connections survive.","PlantUML write":"`--projection topology`. Only nodes and connections survive."},
    "Loop": {"Mermaid read":"A graph can show a cycle. No typed import.","Mermaid write":"`--projection topology`. Only nodes and connections survive.","PlantUML read":"An activity can show a loop. No typed import.","PlantUML write":"`--projection topology`. Only nodes and connections survive."}
  }
}
```

The [layout gallery](diagram-layouts.md) covers all 24 native ReGen layouts. **Read** imports a text source into the named layout. **Write** exports one native view; use `--view ID` to select it.

**Editable subset** covers `portable-graph`, `flowchart`, `flat-state-machine`, `uml-class`, `sequence`, `er-diagram` and `sankey`. Keep the native source for custom roles, notes, styling and other views.

**Topology export** uses `--projection topology`. ReGen writes a directed graph of labeled rectangles. Importing that graph gives an architecture. You can also request this reduction for a linked view with an editable subset.

**Related notation** identifies a similar construct outside the exchange subset. A Mermaid Kanban board, for instance, requires a native book to express the column limits ReGen checks.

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

[![Review flowchart: a draft is reviewed, revised, rendered or withheld.](../examples/diagrams/publication/review.svg)](../examples/diagrams/publication/review.svg)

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
