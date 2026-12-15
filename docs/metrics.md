<!-- SPDX-License-Identifier: Apache-2.0 -->
# Metrics: what ReGen counts

A conversion can carry every value without restoring the original bytes. Use `regen measure` to check what arrived, what changed and which rules ran. For a pair with a declared inverse, check the return path separately.

## Read a measurement

Use `input.json` from [your first conversion](start.md#convert-a-file). The command replaces `measured/`:

```sh
regen measure --from json --to toml --input input.json --output measured --inverse
```

```text
Convert: 3 of 3 values, 3 of 3 names, 1 of 1 containers carried; 6 of 6 same value, 8 of 8 same class, 8 of 8 same place, 1 of 1 in order, 6 of 6 same spelling; 76 units not carried; restored: values; 9 of 16 rules exercised. Installed measured/regen-metrics.json. Evidence none from the default: no record kept.
```

Read each count against its own total. All three values and all three names reached the TOML file. The 76 units not carried therefore cannot mean 76 missing values. The return comparison reports `restored: values`, while the rule count says that this input exercised nine of the 16 rules. Inspect the [measured conversion](verify.md) to see what changed.

## Choose a metric

Select a family to see its population and denominator. [Transformation metrics](agents/metrics.md) lists all 45 metric IDs with their basis, scope and checker.

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "metric-families",
  "title": "Transformation metrics",
  "description": "Select a family for what it counts.",
  "root": "families",
  "views": [
    {
      "id": "families",
      "title": "What a metric counts",
      "description": "Every metric is a count over a named total; select a family for what it counts.",
      "layout": {"kind":"architecture","direction":"down","groups":[{"id":"arrived","label":"What arrived"},{"id":"rules","label":"Which rules acted"},{"id":"compared","label":"Compared and sized"}]},
      "size": "fit",
      "nodes": [
        {"id":"coverage","label":"Coverage","technical":"coverage.*, loss.units","group":"arrived","focal":true,"description":"Values, names and containers of the source that reached the output, over all of them; the units left out, by kind. 3 of 3 values carried."},
        {"id":"fidelity","label":"Fidelity","technical":"fidelity.*, bytes.*","group":"arrived","description":"Of what arrived: the same value, the same type, the same place, the same order, the same spelling. Recomputed from the bytes at both ends."},
        {"id":"roundtrip","label":"Round trip","technical":"roundtrip.*, normalize.*","group":"arrived","description":"Whether the way back restores the source, and under which relation: bytes, values or none. With --inverse."},
        {"id":"table","label":"Rule table","technical":"table.*","group":"rules","description":"What the conversion's rule table declares: rules carried, refused or excluded, and which kinds of the source and target it reaches. Read with regen rules."},
        {"id":"exercise","label":"Rules exercised","technical":"exercise.*","group":"rules","description":"Rules at least one value followed, over the rules of the table, and kinds no rule covers. 9 of 16 rules exercised."},
        {"id":"refusal","label":"Acceptance and refusal","technical":"acceptance.*, refusal.*","group":"rules","description":"For a stopped run: whether the code was declared, nothing was written and the position points at the value. For a set: completed cases over all cases."},
        {"id":"agreement","label":"Agreement","technical":"agreement.*","group":"compared","description":"Against a reference you supply: equal bytes, equal values, and element by element what is missing, different or extra."},
        {"id":"size","label":"Size and time","technical":"size.*, timing","group":"compared","description":"File sizes and units by kind. With --time, regen-timing.json records the repeated run's times and whether it wrote the same bytes."}
      ],
      "edges": [
      ]
    }
  ]
}
```

## Follow an element through a conversion

Measure your converter’s output with `--candidate` or a fixed set with `--cases`. Use `--explore` to compare aggregate results. To follow individual elements, measure one case with `--trace --explore`. A sampled or grouped trace does not list every element. `--cases` does not accept `--trace`.

With the `xml` feature, measure the [worked note](../examples/transformations/inputs/note.xml) from XML to JSON with `--trace --explore`. Select `<!--source note-->` to follow its bytes to the JSON string `"source note"`. The inverse writes the XML normal form: the document type and namespace binding return, but the comment and processing instruction do not.
