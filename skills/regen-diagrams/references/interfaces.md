# Additional commands and tools

| Operation | Command | Tool |
| --- | --- | --- |
| Render, generate, or exchange | `regen diagram --input FILE --output DIR [--from regen\|mermaid\|plantuml\|trace\|workload\|rollout\|repo-graph\|requirements\|metrics\|measurement] [--depth summary\|steps\|structure\|full] [--to html\|tikz\|cetz\|svg\|png\|regen\|mermaid\|plantuml]` | None: local files |

## Sources, depths and targets

1. For a new diagram, start with the [native example](../examples/worked.md) or choose a [layout](native.md). Give nodes stable IDs, short labels and enough detail in `description` to explain the relationships. Use `child` to open a detail view rather than squeezing it into the overview.
2. For [Mermaid or PlantUML](exchange.md), check the exact subset before editing. `regen diagram --from mermaid --input review.mmd --to regen --output native` imports one view. `--to plantuml` writes that view as text. Inspect `diagram-exchange.json` and compare the emitted roles, labels and endpoints. Request `--projection topology` only for an intentional reduction to a directed graph.
3. For an assurance case, distinguish a [native argument from linked originals](gsn.md). Keep open challenges and unsupported goals visible. Use the trace to find the original claim; the drawing does not verify its evidence.
4. For a [generated book](#generate-a-book), set `--depth summary|steps|structure|full` (default `full`). Use `summary` for the overview, `steps` for operations and checks, `structure` for decomposition, and `full` for both plus available field mappings. You can also attach `--diagram NEW_DIR [--diagram-depth DEPTH]` directly to `regen workload` or `regen trace`.
5. For offline reading, run `regen diagram --input review.json --output page` and open `page/index.html`. For print or reuse, choose [SVG, PNG, TikZ or CeTZ](native.md). Select a view with `--view ID` or set `view` in `--config FILE`, never both.

## Generate a book

| `--from` | Input and view |
| --- | --- |
| `trace` | `regen.element-trace/1` or `/2` for conversion steps, structure and byte spans |
| `workload` | `critx.workload-review/2`, `critx.public-workload/1` or `critx.stack-verdict/1` for services, targets and obligations |
| `rollout` | `critx.rollout-review/1` for startup waves. At `steps` or `full`, open the DAG check for `startup-schedule`. Zero total float identifies critical services. A common readiness gate can join independent branches. Larger graphs group waves after computing service float. |
| `repo-graph` | `critx.repo-graph/2` with optional architectural overlay, `critx.repo-graph/1` or `regen.graph/1` for packages and bindings |
| `requirements` | `regen.requirement-set/1` for paged trace rows. Use `critx.add-bundle/2` or `critx.add-bundle/1` for aggregate counts and bindings. At `structure` or `full`, open domain or binding trees. |
| `metrics` | `regen.metrics/1`, `regen.measure-set/1` or `regen.transformation-metrics` and `regen.transformation-metrics-set` versions 1 and 2. Inspect source counts by disposition. Mixed units and missing records use case counts. At `steps` or `full`, open member details for up to 25 cases. Use `summary` for up to 256 cases. |
| `measurement` | `critx.target-measurement/1` for channel minima in samples or `critx.instrumentation-equivalence/1` with `timing_budget` for deadline and overhead in microseconds. Report these as declarations. |

The default capture budget for generated JSON is 4 MiB. `--capacity large` raises it to 64 MiB. Source format limits still apply. Select one view for text when a book has several. To exchange an overview with its quantities, use `regen diagram --from metrics --input regen-metrics-set.json --view overview --to mermaid --output flows`.
