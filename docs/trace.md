<!-- SPDX-License-Identifier: Apache-2.0 -->
# Trace a result to its source

A [trace](glossary.md#trace) answers two different questions. Which requirement explains a value, and which source bytes supplied it?

In the [verification-cell review](deployment.md#from-legacy-ansible-to-multi-target-deployment), open **Explore** and search for `cert-gate.ports`. Follow `services.cert-gate.ports[0]` to `PublishPort=8443:8443/tcp` in Podman Quadlet, into Kubernetes YAML and the CSV service table, and back to **Rebuilt Compose**. The target audit links these values to the `REQ-REL-2` report row; select a report range to inspect its UTF-8 byte offsets.

`regen-mcp` and `cert-gate` each carry a `256M` memory limit. Search by service name to distinguish their source ranges, then follow each value to the budget check in `REQ-REL-5`. The refusal branch locates `cert-gate`'s mutable `:latest` tag in a separate input.

For a byte-level trace, start with the title in the routing example:

```regen-showcase
{"producer":"document-engine","layout":"stack"}
```

1. Open [Reconstruct](#doc-showcase-1~level-reconstruct), then **Explore** and **Element trace**. In **Find an element**, search for `title` and select the string in Original JSON.
2. Follow its path through formatted JSON, TOML and rebuilt JSON to the report’s byte ranges. Lines name rules; step headings give verdicts. In a narrow frame, open **Details** below the board. Escape leaves full screen without clearing the selection.
3. Select a container to include its members. A path stops at a counted group until you select the group. Search covers recorded names, addresses, text and identifiers, not individual members known only by count.

**Rule use** shows how often each rule ran and counts units at both ends of the listed links. Open a rule for its condition and site, or expand folded rules to find unused ones. **Step coverage** compares counts; **Text view** lists the drawing in reading order.

For the deployment branch, follow `service.port` through TOML to **Rebuilt JSON**. Choose [Prepare Pod](#doc-showcase-1~level-prepare-pod) and compare `--port=8443` in the NixOS `cmd` list and Quadlet `Exec` line.

The example’s shared schema record identifies the [frozen profile catalog](../crates/regen-core/contracts/profiles-v1.json) by path and SHA-256 digest.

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

The landing page uses a [multiline input.json](../examples/documentation/input.json). Run the same measurement on that file. In `regen-trace.json`, the value at `/number` occupies bytes 29–45 in the input and 28–44 in the output, with the end offset excluded.

### Change the view

A one-step chain opens on its comparison. Longer chains open unfolded. Hover or use the arrow keys to visit a file cover and read the measured breakdown. Check the unit before comparing counts: in the routing example, Rebuilt JSON contains typed values, but Render measures scalars.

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
