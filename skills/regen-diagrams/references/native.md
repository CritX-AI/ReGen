# Native views and rendered products

Keep `format: "regen.diagram/1"`, `id`, `title`, `description`, `root` and `views` together. `root` names the opening view. Each view has its own `id`, `title`, `description`, `layout`, `size`, `nodes` and `edges`. Set `layout.kind` before writing node `data` and edge `relation`: layouts have different contracts. Use `fit` to size the canvas to the drawing, `doc_inline` for 960 × 600 or `doc_wide` for 1280 × 720.

## Choose a layout

Choose one of 24 layouts in the [layout gallery](https://regen.critx.ai/guide/diagram-layouts/) or copy a matching example from `examples/diagrams/` in a ReGen checkout. The closed schema is `crates/regen-render/contracts/diagram.schema.json`.

| Question | Native kinds | Source or fields |
| --- | --- | --- |
| Which components connect, and which depend on each other? | `architecture`, `high_level`, `dependency_graph` | `graph/` |
| What happens next, which state changes, or where does data go? | `flowchart`, `state_machine`, `data_flow` | `graph/` |
| Which parts or arguments support the whole? | `tree`, `assurance_case` | `graph/` |
| What is blocked or deployed, and how do types or tables relate? | `kanban`, `deployment`, `uml_class`, `database_schema` | `structured/` |
| What changed, repeats, or fits together physically? | `architecture_delta`, `loop`, `exploded_axonometric` | `spatial/` |
| Which calls, returns and notifications cross lifelines? | `sequence` | `participant`, edge `message_kind`, `activate`, `deactivate`, optional `fragments` |
| Which operations follow or block each other? | `steps` | `stage_step.number`, `direction`, `flow` and `blocked` relations |
| Which responsibilities occupy each level? | `layer_stack` | `layer_band.index`, `note`, `axis_label`, `axis_direction` |
| Where does each field start and end? | `packet_structure` | `bits_per_row`, `source`, `bit_field.bit_offset` and `bit_width` |
| Which requirements have design and verification links? | `requirement_traceability` | `trace_row.source_id`, optional `satisfied_by_id`, `verified_by_id` and labels |
| Which tasks have zero float? | `schedule_network` | `unit`, `schedule_task.duration` as a positive decimal string and precedence edges |
| How much reaches each destination? | `sankey` | `stages`, node `stage`, `sankey_node.value_text`, edge `quantity` as a string |
| Which states and deadlines share an axis? | `timing_diagram` | `duration`, `unit`, `markers` and `timing_track.segments` ending at the duration |
| Which events cause a failure? | `fault_tree` | `top_event`, `fault_event.event_kind`, `gate` with `and`, `or` or `voting` |

Name each node with `id` and `label`. An edge's `from` and `to` name endpoints in that view. Use distinct edge IDs. For a graph, set `layout.direction` to `right` or `down` where supported. Add `focal: true` to at most two nodes. A node's `child` names a view; several parents can share it. No child cycles. Use text as well as color to indicate status.

Allow 1 MiB per diagram and normally 32 views at child depth 6. Start with at most nine nodes and twelve edges per overview. Deployment allows six hosts, eight paths and nine artifacts; UML permits seven classes and eight relationships; a database view permits five tables and six foreign keys. A delta compares two snapshots with up to eight components, ten relationships and eight changes. A loop needs five or six stations and a hub. An exploded assembly has two to five parts and no process arrows. See [GSN limits](gsn.md) for all-argument diagrams.

Use up to eight trace rows per view. A requirement node carries the requirement ID and statement. Omit absent design and test IDs. Never infer a test from a strength or a target. For a schedule, the earliest and latest starts determine total float. For timing tracks, use strictly increasing `until` values and `low`, `high`, `value`, `idle`, `executing` or `blocked` states. A voting gate specifies `at_least` and `of`.

## Choose a target

Use the same `--input` with a different `--output` for each product. With native input and no `--to`, the result is HTML.

| `--to` | Installed product | Effect of `--view ID` or configuration `view` |
| --- | --- | --- |
| `html` | Offline `index.html`, `diagram-data.json` and `regen-diagram.json` | Open this view; retain the others |
| `svg`, `png` | `view-N-ID/figure.svg` or `figure.png` | Export only this view, otherwise all |
| `tikz`, `cetz` | `view-N-ID/figure.tex` and `preview.tex`, or `figure.typ` and `preview.typ` | Same filter; light palette, widest arrangement |

`N` starts at 1 in source order. Filtering does not renumber directories. Read `convenience.entry` in the `--json` publication record rather than constructing filenames from IDs. For [source output](exchange.md), omit `--config`. Text inputs and source outputs also install `diagram-exchange.json`.

1. For HTML, compare `diagram-data.json` with the original native bytes or inspect the imported model. `regen-diagram.json` (`regen.diagram-results/1`) binds that model, configuration, geometry and payloads. Its `evidence_status` is `presentation-not-evidence`. With a node selected, use Shift+Enter to open its child or details. Check **Fit**, the inspector and the route back.
2. For images, inspect the background and glyphs on the intended surface. SVG embeds fonts. PNG uses bundled fonts at one pixel per CSS pixel, at most 8,192 per axis, 16,777,216 pixels per image and 67,108,864 per export. Select one view to reduce aggregate cost.
3. For typesetting, compile the preview with the chosen local toolchain before including the figure. Keep edits outside the output directory. ReGen writes editable source, not a PDF, and does not import images or typeset figures as diagrams.

## Configure a render

Save this as `paper.json`:

```json
{"format":"regen.diagram-config/1","theme":"critx-ai-2026","appearance":"light","background":"paper","view":null}
```

Run `regen diagram --input review.json --config paper.json --to svg --output vector`. Use `appearance: "system"` (default), `"light"` or `"dark"`. For static images, `system` uses light colors. `background` applies to SVG and PNG: `transparent` by default, `paper` for an opaque canvas. Use a view ID instead of `null` to select one view. An explicit configuration palette overrides the diagram palette.
