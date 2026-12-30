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
3. At the JSON branch, follow the same occurrence into **Catalog TOML**. The step inspector identifies the conversion from integer to number on input and from number to integer on output.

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

Open `explored/explore.html` offline. In **Chain overview**, open **Input**, **Output** or **Reconstruction** to browse the file. Select a joint between files to compare a step. The joints show `Convert 8/8` and `Reconstruct 8/8`. ReGen checks value coverage and fidelity separately in each direction. To check whether **Reconstruct** is reversible byte for byte, ReGen converts the rebuilt JSON to TOML and compares it with the first TOML output.

With `--candidate --inverse`, ReGen checks the inverse on the supplied output but does not rerun the forward conversion. With `--inverse-candidate`, ReGen compares the supplied reconstruction with the original input. The metrics record that comparison; the trace has no executed inverse step.

Each row shows the element name, kind and recorded text. In a step comparison, lines connect counterparts. Select a rule badge to inspect its applications. Use **Previous** and **Next** to page through large files.

### Follow one element

Enter `/number` in **Find…** and choose the input value. **Element trace** lists both conversions, with the addresses, byte spans and rule on each link. The JSON number becomes a TOML integer and returns as a JSON number. The digits and address stay the same. **Copy path** copies the sequence of linked identifiers.

Run the same measurement on the [multiline input.json](../examples/documentation/input.json). In `regen-trace.json`, the value at `/number` occupies bytes 29–45 in the input and 28–44 in the output, with the end offset excluded.

### Change the view

**Chain overview** places artifacts by stage and branch. Select a joint to see the source and target side by side. The inspector lists step metrics and separates exercised rules from unused rules. Check each metric’s unit before comparing counts.

| Control | Action |
| --- | --- |
| Left and Right | Follow a connection upstream or downstream, including diagonal connections. |
| Up and Down | Change lanes in the overview or move between elements in a file. |
| Enter | Open the selected file or step. On an element, open its trace. |
| Left or Right on an element | Jump to its counterpart. For several matches, choose one with Up or Down and press Enter. |
| Escape or Backspace | Leave the selection, then the comparison or file, then the explorer. |
| Home | Return to the full overview. |

Drag to pan. Use the zoom buttons or pinch to change the scale. **Fit diagram** shows all branches. **Coverage & exclusions** shows the measured source, carried units, declared ends and units outside scope. **Differences** compares paired values and lists additions and endings. Copy the page address to reopen a selection.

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
