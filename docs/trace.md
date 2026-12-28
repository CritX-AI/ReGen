<!-- SPDX-License-Identifier: Apache-2.0 -->
# Trace a result to its source

A [trace](glossary.md#trace) links each output occurrence to the input occurrences and transformation rule that produced it. Follow the links backward to find a source value, then read its half-open byte range in the exact file identified by the trace.

## Trace a table cell through two conversions

The [catalog](../examples/documentation/showcase/value-trace/catalog.yaml) lists two entries with the same count. ReGen converts the YAML to JSON. One branch writes TOML, and the other renders an HTML table from the same JSON. The [table template](../examples/documentation/showcase/value-trace/summary.html.tera) reads each entry in order.

```regen-showcase
{"producer":"value-trace","layout":"stack"}
```

1. Open [Render](#doc-showcase-1~level-render) and inspect the source line and byte ranges for each cell under **Stage information**. Choose **Explore**, then **Element trace**. In **Find an element**, search for `catalog[1].count`. Select the cell in **Summary table** for entry `B24`.
2. Follow the `{{ item.count }}` lookup back to `/catalog/1/count` in **Catalog JSON**. The integer on line 7 of the YAML supplied this value. The other `12` came from line 4.
3. At the JSON branch, follow the same occurrence into **Catalog TOML**. **Rule use** identifies the conversion from integer to number on input and from number to integer on output.

The [element trace](../examples/documentation/showcase/value-trace/showcase-trace.json) records these UTF-8 byte ranges. Each range starts at zero-based offset `start` and ends just before `end`.

| Occurrence | YAML | JSON | TOML | HTML table |
| --- | --- | --- | --- | --- |
| `A17` label, `Café` | `[34, 39)` | `[34, 41)` | `[40, 47)` | `[171, 176)` |
| `A17` count, `12` | `[51, 53)` | `[50, 52)` | `[59, 61)` | `[185, 187)` |
| `B24` count, `12` | `[95, 97)` | `[91, 93)` | `[109, 111)` | `[231, 233)` |

On line 3, `Café` occupies five bytes because `é` takes two. The JSON and TOML spans include both quotation marks. In the [render observations](../examples/documentation/showcase/value-trace/render.json), the lookup names the JSON pointer and the emission records the bytes written into the cell.

## See every element

For a smaller trace you can inspect offline, use `input.json` from the [first example](start.md#convert-a-file). Request the inverse conversion, the trace and the explorer together:

```sh
regen measure --from json --to toml --input input.json --output explored \
  --inverse --trace --explore
```

```text
Convert: … 9 of 16 rules exercised. Installed explored/regen-metrics.json and regen-trace.json and explore.html. Evidence none from the default: no record kept.
```

Open `explored/explore.html` offline. In **Chain overview**, open **Input**, **Output** or **Reconstruction** to browse the file. Select a joint between files to compare a step. The step row shows `Convert 8/8` and `Reconstruct 8/8`. ReGen checks value coverage and fidelity separately in each direction. To check whether **Reconstruct** is reversible byte for byte, ReGen converts the rebuilt JSON to TOML and compares it with the first TOML output.

With `--candidate --inverse`, ReGen checks the inverse on the supplied output but does not rerun the forward conversion. With `--inverse-candidate`, ReGen compares the supplied reconstruction with the original input. The metrics record that comparison; the trace has no executed inverse step.

A tile identifies an element and shows its value or member count. Ribbons connect counterparts or show where a path ends. Bands and index ticks mark outcomes at the compared step, or the next step when browsing a file. A plain tick means no listed link at this step. The last rows group punctuation and spacing.

For a large container, select a position in the index or move the window with `[` and `]` or comma and period. Choose **Up** for the parent, or select a name in the path. **Enclosing levels** lists folded names.

### Follow one element

Select `number` in its container. **Details** shows each step:

```text
Input: number (number), starts here
Output: number (integer), carried by number → integer (Convert), unchanged: value, class, address, lexeme
Reconstruction: number (number), carried by integer → number (Reconstruct), unchanged: value, class, address, lexeme
```

The JSON number became a TOML integer and returned as a JSON number. At each step, the digits and address stayed the same. Press Right to follow the selected value and Left to return. **Copy path** copies the list.

Run the same measurement on the [multiline input.json](../examples/documentation/input.json). In `regen-trace.json`, the value at `/number` occupies bytes 29–45 in the input and 28–44 in the output, with the end offset excluded.

### Change the view

A one-step chain opens on its comparison. Longer chains open unfolded. Hover or use the arrow keys to visit a file cover and read the measured breakdown. Check the unit before comparing counts. The catalog conversions count typed values, including names and containers. Render measures the six scalar values that supply the table cells.

| Control | Action |
| --- | --- |
| **Rule names** | Shows rule names on a selected path, or a rule count to open at a step |
| **Measures** | Shows the recorded headline measures |
| Wheel over a detail view | Scrolls within the view. Press the board first, then use Alt with the wheel to zoom. |
| **Enter** | Opens the file or focused entry |
| Backspace in the drawing | Steps back to the parent, then to the overview |
| Outcome in the key | Highlights links with that outcome; press again to clear |
| Step below the board | Filters **Step coverage**, **Exclusions and omissions**, **Rule use**, **Differences** and **Chain overview**; marks the selected step on **Element trace** |

In **Chain overview**, press the drawing to zoom with the wheel or pinch. Drag to turn the chain. Up and Down visit entries. Left and Right follow a selected link; at a branch, choose a destination with Up or Down and press Enter. Where a path ends early, read the outcome, step and rule or reason. Other branches can continue.

Home restores the opening view. **Close** returns to the lineage. Copy the address to reopen the same view, file, container, selection or step.

## Find its bytes

Before using a byte range, compare `sha256sum input.json` with `.inputs[0].sha256` in `explored/regen-metrics.json`. The offsets apply to that exact input. Read the address, digits and source range for `number` from the first layer:

```sh
jq -c '.layers[0].elements[5] | {address, text, span}' explored/regen-trace.json
```

```text
{"address":"/number","text":"9007199254740993","span":{"start":28,"end":44}}
```

The first digit starts at byte offset 28. The end offset, 44, is exclusive, so the range covers 16 bytes.

To work back from output bytes, repeat the measurement with `--evidence complete`. Look up the output range in `forward/format-provenance.json` inside `explored/regen-evidence.zip`. Its entry identifies the source range and operation.

```regen-diagram
{
  "format": "regen.diagram/1",
  "interactive": false,
  "id": "provenance",
  "title": "From an output byte back to its source",
  "description": "One record joins the two files and names the step between them.",
  "root": "provenance",
  "views": [
    {
      "id": "provenance",
      "title": "From an output byte back to its source",
      "description": "One record joins the two files and names the step between them.",
      "layout": {"kind":"architecture","direction":"right"},
      "size": "fit",
      "nodes": [
        {"id":"output","label":"A value in the result","technical":"result.toml, bytes 28 to 44","description":"The number 9007199254740993 as TOML wrote it.","data":{"kind":"component","role":"input"}},
        {"id":"record","label":"Look it up","technical":"format-provenance.json","focal":true,"description":"One entry per output range. Each entry lists its source ranges and the operation.","data":{"kind":"component","role":"store"}},
        {"id":"source","label":"The same value in the source","technical":"input.json, bytes 28 to 44","description":"Read the range with head and tail to see the digits.","data":{"kind":"component","role":"store"}},
        {"id":"step","label":"The step that wrote it","technical":"serialize, regen-formats-toml11","description":"Read the operation, adapter and version in the record for this run.","data":{"kind":"component","role":"store"}},
        {"id":"digest","label":"The exact files","technical":"SHA-256","description":"Both files are named by digest. Compare with sha256sum.","data":{"kind":"component","role":"store"}}
      ],
      "edges": [
        {"id":"lookup","from":"output","to":"record"},
        {"id":"came-from","from":"record","to":"source","label":"CAME FROM"},
        {"id":"written-by","from":"record","to":"step","label":"WRITTEN BY"},
        {"id":"identified","from":"record","to":"digest","label":"NAMES"}
      ]
    }
  ]
}
```

## Find the record for your question

| Question | Record |
| --- | --- |
| Which element became which, by which rule? | `regen-trace.json`, shown by `explore.html` |
| How much was carried, and was it the same? | `regen-metrics.json` |
| Which output bytes came from which input bytes? | `format-provenance.json` in `regen-evidence.zip` (`--evidence complete`) |
| Which parts of the input reached the output? | `format-dispositions.json` in `regen-evidence.zip` (`--evidence complete`) |
| Did the round trip hold, and what did formatting change? | `regen-roundtrip.json` |

See [Evidence and authority](agents/evidence.md) for what each record establishes, and the [trace data flow](architecture.md#doc-diagram-1-view-trace) for the crates that produce the record and explorer. For a lineage graph from another tool, use [`regen graph`](agents/cli.md#graph), included in the default build.
