---
name: regen-diagrams
description: Draws and renders native ReGen diagrams, exchanges Mermaid and PlantUML subsets, traces linked GSN assurance cases and edits palettes in Diagram Studio. Use for "draw a flowchart", "convert Mermaid to PlantUML", "export SVG or TikZ", "trace a GSN goal", "open Diagram Studio".
license: Apache-2.0
---

# ReGen diagrams

Use `regen diagram` to draw a model or exchange source. Use `regen gsn` when the originals are linked case records. For an editable diagram, keep the native JSON separately from the rendered output.

## Interfaces

| Operation | Command | Tool |
| --- | --- | --- |
| Check the build | `regen capabilities --select operations` | `regen_capabilities` with `select` |
| Render or exchange | `regen diagram --input FILE --output DIR [--from regen\|mermaid\|plantuml] [--to html\|tikz\|cetz\|svg\|png\|regen\|mermaid\|plantuml]` | None: local files |
| Trace linked cases | `regen gsn --input SET --source KEY=FILE [--source KEY=FILE ...] --output DIR` | None: local files |
| Assemble Diagram Studio | `node examples/diagram-studio/build.mjs --model-bundle DIR --output NEW_DIR` | None: local files |
| Serve Diagram Studio | `regen inspect --root DIR --inventory inventory.json --layout byte-inventory --entry index.html --session studio` | None: local service |

Use the tool when the session offers it and either the server has a root or the bytes are small enough to supply exactly: at most 8 KiB of text a model retypes. Otherwise run the command by the path the workspace selects. Both return the same record. A file that will be bound as evidence is written by a command, never retyped by a model. Expect the command when the output exceeds 64 KiB or the record exceeds `max_result_bytes`.

## Fail closed

Check `operations` for `regen.diagram` and its `sources` and `targets`, or for `regen.gsn`. Both need `diagram` (default); PNG also needs `diagram-png`. These are CLI operations, not `regen convert` pairs or MCP drawing tools. Select the reader explicitly; filenames never select it. Do not execute directives, fetch includes or fall back to another renderer.

Use separate, dedicated output directories: installation replaces the whole directory. Name files and outputs relative to `--root` (default the current directory). Add `--json` to inspect the outcome. On exit 2, fix the model or layout (`diagram_render`) or the syntax or view choice (`diagram_exchange`). On exit 3, distinguish a missing feature from `diagram_exchange_unsupported`. Keep the original and report the unsupported construct. Never silently flatten a model. On exit 5, split a large view or file; `--capacity large` can raise caller budgets but not fixed layout limits.

## Choose the source and product

1. For a new diagram, start with the [native example](examples/worked.md) or choose a [layout](references/native.md). Give nodes stable IDs, short labels and enough detail in `description` to explain the relationships. Use `child` to open a detail view rather than squeezing it into the overview.
2. For [Mermaid or PlantUML](references/exchange.md), check the exact subset before editing. `regen diagram --from mermaid --input review.mmd --to regen --output native` imports one view. `--to plantuml` writes that view as text. Inspect `diagram-exchange.json` and compare the emitted roles, labels and endpoints. Request `--projection topology` only for an intentional reduction from native JSON.
3. For an assurance case, distinguish a [native argument from linked originals](references/gsn.md). Keep open challenges and unsupported goals visible. Use the trace to find the original claim; the drawing does not verify its evidence.
4. For offline reading, run `regen diagram --input review.json --output page` and open `page/index.html`. For print or reuse, choose [SVG, PNG, TikZ or CeTZ](references/native.md). Select a view with `--view ID` or set `view` in `--config FILE`, never both. Use [Diagram Studio](references/studio.md) to edit the diagram and export a reusable palette or a recoverable study.

## Embed and report

In a Markdown guide, use a `regen-diagram` fence with the whole JSON, or `regen-mermaid` or `regen-plantuml` for supported text. Plain `mermaid` and `plantuml` fences show source. Check both the figure and the reading order. Follow at least one branch or child view in the installed page and check the intended screen width or print layout.

Report the source notation, selected view, projection, installed paths and checks actually performed. Name any aliases, omissions, unresolved claims and untested consumers. A rendered figure is a presentation, not a reconstruction or an acceptance decision.

## Related skills

- `regen-documentation`: embedding a figure in a guide and previewing the page. https://github.com/CritX-AI/ReGen
- `regen-transformation-verification`: checking delivered files and consumer behavior against independent expectations. https://github.com/CritX-AI/ReGen
