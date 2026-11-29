<!-- SPDX-License-Identifier: Apache-2.0 -->
# Trace a result to its source

Which output value came from which input bytes? The routing example includes a [trace](glossary.md#trace) so you can follow one value through the conversion.

```regen-showcase
{"producer":"document-engine","layout":"stack"}
```

Use **Enter full screen** to read the files and their paths with more room. Escape returns to the article without clearing the selection.

Open [Reconstruct](#doc-showcase-1~level-reconstruct) to follow the route back from TOML to JSON. In **Explore coverage**, choose **Element trace**. Use **Find an element** to search for `title` and select the string in Original JSON. Its path runs through the formatted file, TOML and rebuilt JSON to the byte ranges in the report. Each line names its rule. A step head gives the verdict on that step; the key explains the links. In a narrow frame, choose **Details** for the selected value to read its path below the board. Select a node to follow its path, or start from a container to include its members. If a path meets a counted group, it stops there: select the group to follow its members together. **Up** returns to the preceding view. **Text view** lists the drawing in reading order; **Chain overview** opens on the whole chain.

Choose **Rules fired** to see which kinds a rule reads and what it writes. The number on the rule is its recorded application count; the numbers at either end count units on listed links. Open a rule for its condition and site, or open the folded rules to see which had no applications.

**Find an element** searches the recorded name, address, text or identifier. Results are grouped by artifact. A group listed only as a count has no individual names to search.

To open a separate explorer for your own file:

```sh
regen measure --from json --to toml --input input.json --output explored \
  --inverse --trace --explore
```

```text
Convert: … 9 of 16 rules exercised. Installed explored/regen-metrics.json and regen-trace.json and explore.html.
```

## See every element

Open `explored/explore.html` in a browser. It is one file and loads nothing else.

Choose **Chain overview**. Each panel is a file: **Input**, **Output**, **Reconstruction**. Press a joint to compare a step, or open a file and enter its containers. Choose Up for the parent. Select an enclosing frame or a name in the path to return directly to that level. Enclosing levels lists any names folded into the path. Below a large container, the index shows outcomes across the listed members and marks the current window. Press it, use `[` and `]`, or use comma and period to move the window. The step row gives each verdict and count, such as `Convert 8/8`. The last rows gather punctuation and spacing outside the elements.

A tile shows its kind and name, with a short value when it fits. A container also shows how many members it holds. Its band and its tick in the index show the outcomes of its listed links and its members’ links at the compared step, or the next step when browsing a file. A plain tick means no link at this step. A ribbon connects an entry to its counterpart or to the outcome where it ends.

## Follow one element

Open the container holding `number` and select the number. Its counterparts turn towards you on the neighbouring files. Choose **Details** to read the hops:

```text
Input: number (number), starts here
Output: number (integer), carried by number → integer (Convert), unchanged: value, class, address, lexeme
Reconstruction: number (number), carried by integer → number (Reconstruct), unchanged: value, class, address, lexeme
```

The number went out as a TOML integer and came back as a JSON number, the same digits at the same place each time. Shift with left or right follows the selected value; **Copy path** takes the list with you.

## Change the view

| Control | Does |
| --- | --- |
| **Rule names** | Shows rule names on a selected path, or a rule count to open at a step |
| **Measures** | Shows the recorded headline measures |
| **Enter** | Opens the file or focused entry |
| Backspace in the drawing | Steps back to the parent, then to the overview |
| Outcome in the key | Highlights links with that outcome; press again to clear |
| Step below the board | Filters the ledger, matrix, rules, differences and overview; marks that step on an element's path |

A one-step chain opens on its comparison. A longer chain opens unfolded, with a cover for each file. The band divides what its next step measured, which can be a different unit: Rebuilt JSON contains typed values, but Render measures scalar values. Below its name and total, a cover shows the first branching level as tiles, or just their marks when space is short. Point to the cover or visit it with the stage arrow keys for the measured breakdown and the entries with their units. The joint shows the step’s share. The line below the toolbar names the entry under the stage cursor. In a large frame, the front page uses the room for more members, then larger tiles.

Press the drawing to use the wheel or pinch to enter and leave. Drag along the chain to turn. Move the pointer out, or tap outside the drawing on a touch screen, to scroll the article again. With the drawing focused, arrows visit entries, Enter opens one, and Escape or Backspace steps out. Shift with left or right follows a value; where it splits, choose a branch. A value carried into the last file stays lit there, with no forward control or end plate. Where the record says a value ended at a step, a plate names the outcome, step and recorded rule or reason. If another branch continues, you can still follow it. Home returns to the opening view; a longer chain also has **Unfold chain**. **Close** returns to the lineage in the same frame.

Copy the address to return to the file, open container, selected value or step you are reading. Reloading or coming back to that address restores the same place. A value selected in the overview reopens there with its counterparts or ending; a value selected in **Element trace** reopens on its trace.

The [trace data flow](architecture.md#doc-diagram-1-view-trace) shows which crates produce the record and the page.

## Find its bytes

The trace knows where each element sits in its file:

```sh
jq -c '.layers[0].elements[5] | {address, text, span}' explored/regen-trace.json
```

```text
{"address":"/number","text":"9007199254740993","span":{"start":28,"end":44}}
```

Records name their files by SHA-256: `sha256sum input.json` prints the `.inputs[0].sha256` of `regen-metrics.json`. A digest belongs to one exact file.

To work back from the output instead, look up its byte range in `format-provenance.json`. The entry points to the source range and names the operation that wrote those bytes.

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
        {"id":"step","label":"The step that wrote it","technical":"serialize, regen-formats-toml11 2.0.0","description":"Operation, adapter and version, each with a digest.","data":{"kind":"component","role":"store"}},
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
| Which output bytes came from which input bytes? | `format-provenance.json` |
| Which parts of the input reached the output? | `format-dispositions.json` |
| Did the round trip hold, and what did formatting change? | `regen-roundtrip.json` |

`regen graph` draws a lineage graph another tool produced, in a build with `--features graph`: [Graph](agents/cli.md#graph).

## Next

[Import a tool report](report-mapping.md): give a captured diagnostic a source file and byte range.

What each record establishes, field by field, is in [evidence and authority](agents/evidence.md) in the agent track.
