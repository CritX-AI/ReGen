---
name: regen-diagrams
description: Draws 24 native ReGen layouts, generates books from traces, workloads, rollouts, graphs, requirements and measurements, exchanges Mermaid and PlantUML, and traces GSN cases. Use for "draw a flowchart", "diagram this deployment", "export SVG or TikZ", "trace a GSN goal".
license: Apache-2.0
---

# ReGen diagrams

Use `regen diagram` to draw a model or exchange source, and `regen gsn` for linked case records. Keep native JSON separate from rendered output.

## Interfaces

| Operation | Command | Tool |
| --- | --- | --- |
| Check the build | `regen capabilities --select operations` | `regen_capabilities` with `select` |
| Draw or exchange | `regen diagram --input FILE --output DIR` | None: local files |
| Trace linked cases | `regen gsn --input SET --source KEY=FILE [--source KEY=FILE ...] --output DIR` | None: local files |

See [additional commands and tools](references/interfaces.md).

Use the tool when the session offers it and either the server has a root or the bytes are small enough to supply exactly: at most 8 KiB of text a model retypes. Otherwise run the command by the path the workspace selects. Both return the same record. A file that will be bound as evidence is written by a command, never retyped by a model. Expect the command when the output exceeds 64 KiB or the record exceeds `max_result_bytes`.

## Fail closed

Check `operations` for `regen.diagram` (`sources`, `targets`, `depths`, `exchange_projections`) or `regen.gsn`. Both need `diagram` and PNG needs `diagram-png` (both in the default build). These are CLI operations, not `regen convert` pairs or MCP drawing tools. Select the reader explicitly; filenames never select it. Do not execute directives, fetch includes or fall back to another renderer.

Use dedicated output directories: installation replaces the directory. Name files and outputs relative to `--root` (default `.`), and add `--json` to inspect the outcome.

On exit 2, fix the model or layout (`diagram_render`) or syntax or view (`diagram_exchange`). On exit 3, distinguish a missing feature from `diagram_exchange_unsupported`; keep the original, report the unsupported construct and never flatten a model. On exit 5, split a large view or file; `--capacity large` raises caller budgets, not fixed layout limits.

## Choose the source and product

1. Give [native nodes](references/native.md) stable IDs, short labels and a `child` for detail. Start with the [worked example](examples/worked.md).
2. Check the [exchange subset](references/exchange.md) and compare endpoints, message order, ER columns and Sankey quantities in the result. Use `--projection topology` only for intentional reduction.
3. For [GSN](references/gsn.md), bind each CERT `assurance-case` original by key. Report open challenges and unsupported goals. Keep `examination` findings separate from claims.
4. Choose `--from trace|workload|rollout|repo-graph|requirements|metrics|measurement` and `--depth summary|steps|structure|full` (default `full`). See [sources and exports](references/interfaces.md).

## Embed and report

Prefer native interactive diagrams or `--to svg` for static figures. Use PNG only when requested or required by the consumer.

In a Markdown guide, use a `regen-diagram` fence with the whole JSON, or `regen-mermaid` or `regen-plantuml` for supported text. Plain `mermaid` and `plantuml` fences show source. Check the figure, reading order, at least one branch or child view, and narrow or print widths.
Report the source notation, selected view, projection, installed paths and checks performed. Name aliases, omissions, unresolved claims and untested consumers. A rendered figure is a presentation, not a reconstruction or acceptance decision.

## Related skills

- `regen-documentation`: embedding a figure in a guide and previewing the page. https://github.com/CritX-AI/ReGen
- `regen-transformation-verification`: checking delivered files and consumer behavior against independent expectations. https://github.com/CritX-AI/ReGen
