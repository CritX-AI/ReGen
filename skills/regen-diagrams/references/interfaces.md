# Additional commands and tools

| Operation | Command | Tool |
| --- | --- | --- |
| Render, generate, or exchange | `regen diagram --input FILE --output DIR [--from regen\|mermaid\|plantuml\|trace\|workload\|rollout\|repo-graph] [--depth summary\|steps\|structure\|full] [--to html\|tikz\|cetz\|svg\|png\|regen\|mermaid\|plantuml]` | None: local files |

## Sources, depths and targets

1. For a new diagram, start with the [native example](../examples/worked.md) or choose a [layout](native.md). Give nodes stable IDs, short labels and enough detail in `description` to explain the relationships. Use `child` to open a detail view rather than squeezing it into the overview.
2. For [Mermaid or PlantUML](exchange.md), check the exact subset before editing. `regen diagram --from mermaid --input review.mmd --to regen --output native` imports one view. `--to plantuml` writes that view as text. Inspect `diagram-exchange.json` and compare the emitted roles, labels and endpoints. Request `--projection topology` only for an intentional reduction from native JSON.
3. For an assurance case, distinguish a [native argument from linked originals](gsn.md). Keep open challenges and unsupported goals visible. Use the trace to find the original claim; the drawing does not verify its evidence.
4. For transformations, deployments, rollouts, and repository overviews, pass `--from trace`, `--from workload`, `--from rollout`, or `--from repo-graph` (accepting `critx.repo-graph/1` with forged overlays or `regen.graph/1`) with `--depth summary|steps|structure|full` (default `full`), or attach `--diagram NEW_DIR [--diagram-depth DEPTH]` directly to `regen workload` or `regen trace`. Use `summary` for a single overview, `steps` for rule, gate, and workflow decompositions, `structure` for artifact or package module anatomy, and `full` for cross-format byte-span mappings or symbol, test, requirement, and GSN bindings.
5. For offline reading, run `regen diagram --input review.json --output page` and open `page/index.html`. For print or reuse, choose [SVG, PNG, TikZ or CeTZ](native.md). Select a view with `--view ID` or set `view` in `--config FILE`, never both.
