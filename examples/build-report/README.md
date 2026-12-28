# Render a reusable build report

Use one template to explain a review decision and then show how a bilingual site pairs its English and German pages. Only the data file changes.

## Compare the two reports

Run these commands from the repository root. Open `build-report/public/index.html` after each `regen run`, before replacing the first report with the second:

```sh
regen init --kind report --output build-report
regen run --root build-report
cp examples/build-report/data.json build-report/report.json
regen run --root build-report
```

The first report shows the decisions in a [review flowchart](../diagrams/graph/flowchart.json). In the second, select the middle step to see how the [site configuration](../site/site.json) pairs the editing guides despite their different URLs. Each data file records the path and SHA-256 of the source it describes.

Selecting a step opens its record inside the figure. **Close** or Escape returns to the step. Without script, the same links open the text below the table.

## Adapt and share the report

Change `graph.nodes` to edit the labels and explanations. The `x` coordinates center the labels in the three boxes. `graph.headers` and `graph.rows` supply the table.

The starter supplies the [three-step macro](../../crates/regen-cli/starters/shared/components.html), styles that use system fonts and the graph reader. To render without a project, pass the includes as [named sources](../../docs/agents/cli.md).

Share `index.html` for the offline presentation. Include `regen-render.json` if the reader needs the linked rendering observations.
