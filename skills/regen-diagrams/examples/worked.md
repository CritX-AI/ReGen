# Draw a review decision and exchange its source

Use a new directory. The ReGen checkout has `review.mmd`, `review.json` and `review.puml` under `examples/documentation/exchange/`. Without a checkout, start from this `review.mmd`:

```mermaid
flowchart TB
    D([Draft]) --> Q{Approved?}
    Q -->|yes| P([Publish])
    Q -->|no| R([Revise])
```

1. Run `regen diagram --from mermaid --input review.mmd --to regen --output native`. Keep `native/diagram-exchange.json`. Copy `native/diagram-data.json` to `review.json` outside the output. To author the same decision directly, use this native model:

```json
{
  "format":"regen.diagram/1", "id":"exchange", "title":"Flowchart",
  "description":"Nodes and directed edges from the supplied diagram.", "root":"diagram",
  "views":[{
    "id":"diagram", "title":"Flowchart", "description":"Nodes and directed edges from the supplied diagram.",
    "size":"fit", "layout":{"kind":"flowchart","direction":"down"},
    "nodes":[
      {"id":"D","label":"Draft","data":{"kind":"start"}},
      {"id":"Q","label":"Approved?","data":{"kind":"decision"}},
      {"id":"P","label":"Publish","data":{"kind":"end"}},
      {"id":"R","label":"Revise","data":{"kind":"end"}}
    ],
    "edges":[
      {"id":"edge-1","from":"D","to":"Q"},
      {"id":"edge-2","from":"Q","to":"P","label":"yes"},
      {"id":"edge-3","from":"Q","to":"R","label":"no"}
    ], "notes":[]
  }]
}
```

2. Run `regen diagram --input review.json --output page --json`. Open `page/index.html`. Select **Approved?** and follow both outcomes. If the layout is refused, check the start and end types and the two outgoing labels before changing the canvas size.
3. Run `regen diagram --input native/diagram-data.json --view diagram --to plantuml --output uml --json`. In `uml/diagram.puml`, look for `hexagon "Approved?" as Q <<decision>>`, `Q --> P : yes` and `Q --> R : no`.
4. Run `regen diagram --from plantuml --input uml/diagram.puml --to mermaid --output back --json`. Compare `back/diagram.mmd` with the original by ID, role, direction and label. Expect projection `flowchart` in the sidecar. Different quoting or separate declarations can express the same branches.
5. Copy [paper.json](paper.json) beside `review.json`. Run `regen diagram --input review.json --config paper.json --to svg --output vector --json`. Inspect `vector/view-1-diagram/figure.svg` on an opaque light surface. Use `--to tikz` or `--to cetz` with a new destination for an editable figure.

## When the original is richer

Copy `examples/diagrams/graph/publication-ids.json` as `api.json`. The native ID `api.v2` is outside the text grammar. `regen diagram --input api.json --to mermaid --output graph --json` refuses strict export (exit 3). If the requested product is only the graph, add `--projection topology`. Find `api.v2` in `graph/diagram-exchange.json` under `aliases` and use the emitted name to locate its rectangle. Keep the native original for future edits.

For assurance records use the [linked case example](../references/gsn.md) instead. A topology reduction cannot preserve support and challenge relations.
