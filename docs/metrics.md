<!-- SPDX-License-Identifier: Apache-2.0 -->
# Metrics: what ReGen counts

`regen measure` converts and counts: how much of the source arrived, whether each value is still the same, whether the way back restores it, and which rules acted. Every number is a count over a named total; there is no overall score. Select a family for what it counts.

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
        {"id":"size","label":"Size and time","technical":"size.*, timing","group":"compared","description":"Bytes of each file and record, units by kind, and with --time the repeated run's times and whether it wrote the same bytes."}
      ],
      "edges": [
      ]
    }
  ]
}
```

```sh
regen measure --from json --to toml --input input.json --output measured --inverse
```

```text
Convert: 3 of 3 values, 3 of 3 names, 1 of 1 containers carried; 6 of 6 same value, 8 of 8 same class, 8 of 8 same place, 1 of 1 in order, 6 of 6 same spelling; 76 units not carried; restored: values; 9 of 16 rules exercised. Installed measured/regen-metrics.json.
```

Inspect the [measured conversion](verify.md) to see why carrying every value and restoring every byte are different results.

Measure your own converter's output with `--candidate`, and a fixed set of cases with `--cases`; add `--explore` for a page that follows every value.

With the `xml` feature, measure the [worked note](../examples/transformations/inputs/note.xml) from XML to JSON with `--trace --explore`. Select `<!--source note-->` to follow its bytes to the JSON string `"source note"`. The inverse writes the XML normal form: the document type and namespace binding return, but the comment and processing instruction do not.

## Next

[Adapters: add a format](adapters.md): add a format of your own and measure it the same way.

All 45 metric ids with their basis, scope and checker, the records and the element trace: [Transformation metrics](agents/metrics.md) in the agent track.
