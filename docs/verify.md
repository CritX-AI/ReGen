<!-- SPDX-License-Identifier: Apache-2.0 -->
# Check round trip, coverage and reversibility

The routing file makes a [round trip](glossary.md#round-trip) from JSON to TOML and back. Select [Compare](#doc-showcase-1~level-compare): the [reconstruction](glossary.md#reconstruction) matches the formatted JSON byte for byte. Compare it with the original instead and the values match, but the spacing differs.

```regen-showcase
{"producer":"document-engine","layout":"auto"}
```

Compare [coverage](glossary.md#coverage) on the forward step with [reversibility](glossary.md#reversibility) on the way back.

## Measure your file

Measure the `input.json` from [your first conversion](start.md#convert-a-file):

```sh
regen measure --from json --to toml --input input.json --output measured --inverse
```

## Read the result line

Start with what arrived: values, names and containers each have their own total. Then look at the parts that arrived. Did they keep their values, types, positions, order and spelling? A change of punctuation can cost bytes without losing a value.

Choose **Enter full screen** for more room to read the drawing or its selected detail. Press Escape to return.

Select **Convert** for the forward counts, **Reconstruct** for the way back, or **Render** to see which field the report leaves out. The result opens in the drawing's place. **Stage information** gives the recorded summary. **Explore coverage** opens on the whole chain. Press a joint to compare a step on two facing pages. Ribbons join the values it carries and run to the spine for source elements that end there. Separate counts name units outside the source and units written by the step. Select a count to see its entries. Open a file instead to browse its contents. Choose Up for the parent, or select an enclosing frame or a name in the path. Arrow keys move between entries, Enter opens one, and Backspace steps out. Press Home to see the whole chain again. In a short frame, **More tools** opens the steps, key and selection.

**Accounted for** gives each step one row. The bars use a common count scale; each step has its own measured source. The key distinguishes carried units and declared exclusions or omissions from refusals, failures and other ends. Counts outside the measured source and units written by the step sit to the right of the bar. Select a step name for its statement, or a segment for its elements or recorded scope. **Left out** separates the measured source from other units. **What differs?** compares recorded text and kind without treating a change of spelling as a change of value when the record finds the value unchanged. An aggregate comparison does not identify a particular changed value.

In **Left out**, read across a row for the same label. Bars compare counts within one step and one unit. For example, select the syntax count under **Convert** to see the source groups that end there. A dash means there is no matching ended link in the listing, not that the adapter guarantees no loss.

**What differs?** puts each pair side by side. Read the value and kind on both ends, then the rule between them. Other clusters name only properties the record found unchanged. A missing comparison is not a mismatch.

`measured/` holds the TOML, its three records, the way back under `inverse/` and every count in `regen-metrics.json`.

## Restored to the byte

`restored:` grades the way back: `bytes` for the identical file, `values` for the same values in another spelling, `none` when something is gone.

You typed `input.json` with spaces after the colons and the writer has one compact spelling, so it came back as `values`. Start from the writer's spelling and the round trip closes exactly:

```sh
regen normalize --format json --input input.json --output tidy
regen measure --from json --to toml --input tidy/result.json --output exact --inverse
cmp tidy/result.json exact/inverse/result.json
```

If `cmp` prints nothing, the reconstruction and the formatted input are identical.

## Rules exercised

The converter has a rule for each kind of thing a JSON file can hold. Which ones did your file leave untried?

```sh
jq -r '.rules[] | select(.fired == 0) | .label' measured/regen-metrics.json
```

```text
object → inline table
array → array
number → float
refused: json_toml_null
refused: json_toml_integer
refused: json_toml_float
refused: json_toml_root
```

This file has no nested object, no array, no decimal number and nothing TOML refuses. **The line describes this file.** To learn how arrays fare, measure a file that has one.

## Keep a verdict

`regen roundtrip` makes the same trip and writes one verdict file to hand on:

```sh
regen roundtrip --from json --via toml --input input.json --output trip \
  --preformat native --relation bytes
```

`--relation` chooses what "the same" means: source values or `bytes`. The default is the source relation: `json-values`, `yaml-values`, `toml-values`, `jsonl-values` or `csv-values`. `--preformat native` first writes your input in the writer's spelling and compares against that. A failed comparison says so and leaves the earlier output in place.

The checked data routes are JSON via TOML, YAML or JSON Lines; YAML via JSON or TOML; TOML via YAML; JSON Lines via JSON. With `csv` enabled, ReGen also checks CSV via JSON Lines and JSON Lines via CSV. Order, repeated values and numeric lexemes matter; whitespace does not under `json-values`. **Exact number spelling matters.** From YAML via JSON or TOML: Hexadecimal and octal integers, a leading plus or leading zeros, a missing digit before or after the decimal point, and integer-looking explicit floats change spelling. For example, `!!float 1` returns as the integer `1` via JSON and as `1.0` via TOML. Via TOML, integer `-0` becomes `0`, and nonfinite values return as `.inf`, `-.inf` or `.nan`. From TOML via YAML: Hexadecimal, octal and binary integers, underscores in numbers, a leading plus (including +inf and +nan), and integer -0 change spelling. `regen rules --from FORMAT --to FORMAT` states the relation and its exceptions.

If TOML can hold the input, the check reads the TOML it just wrote, converts it back to JSON and compares the two JSON files. If a value cannot be written, there is no reconstruction to compare.

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "round-trip",
  "title": "How a round trip is checked",
  "description": "The way back reads the TOML that the way there wrote.",
  "root": "round-trip",
  "views": [
    {
      "id": "round-trip",
      "title": "How a round trip is checked",
      "description": "The way back reads the TOML that the way there wrote.",
      "layout": {"kind":"flowchart","direction":"down"},
      "size": "fit",
      "nodes": [
        {"id":"source","label":"Your JSON","technical":"input.json","data":{"kind":"start"}},
        {"id":"fits","label":"Can TOML hold every value?","data":{"kind":"decision"}},
        {"id":"forward","label":"Convert to TOML","technical":"forward.toml","data":{"kind":"step"}},
        {"id":"back","label":"Convert back to JSON","technical":"reconstructed.json","data":{"kind":"step"}},
        {"id":"compare","label":"Compare with the input","technical":"--relation json-values | bytes","focal":true,"description":"json-values: same members, order, strings and number spelling. bytes: the identical file. Add --preformat native to compare against the writer's spelling.","data":{"kind":"end"}},
        {"id":"refused","label":"Stop and name the value","technical":"json_toml_null","description":"TOML has no null. The message gives the place. An earlier output stays as it was.","data":{"kind":"end"}}
      ],
      "edges": [
        {"id":"admission","from":"source","to":"fits"},
        {"id":"supported","from":"fits","to":"forward","label":"YES"},
        {"id":"unsupported","from":"fits","to":"refused","label":"NO"},
        {"id":"inverse","from":"forward","to":"back"},
        {"id":"compared","from":"back","to":"compare"}
      ]
    }
  ]
}
```

## Leave values out on purpose

`regen project` copies the fields you name and records the rest as excluded:

```sh
regen project --input examples/baseline/input.json \
  --config examples/baseline/project.json --output target/packet --json \
  | jq -c '.selection | {selected: (.selected_occurrences | length), excluded: (.excluded_occurrences | length)}'
```

```text
{"selected":2,"excluded":9}
```

The 9 excluded entries give the byte range of everything `target/packet/result.json` leaves out, so a reviewer sees it.

For tests that compare measured counts with independently derived counts for the landing example, see Sn4 under [G9 in the assurance case](assurance-case.md#doc-diagram-1-view-argument-G2-node-Sn4). To use a separate inverse or a domain-specific comparator in your application, see [assurance experiments](agents/assurance.md#when-an-experiment-is-needed).

## Hand a conversion to a reviewer

Give the reviewer `input.json`, `measured/result.toml` and `measured/regen-metrics.json` from the same successful run. Share only files the reviewer may see. Ask the reviewer to check first that both files match the record. On Linux or macOS, they print the recorded byte counts and SHA-256 digests (input first, then output), then the counts and digests of the files in the same order:

```sh
jq -r '.inputs[], .output | [.bytes, .sha256] | @tsv' measured/regen-metrics.json
wc -c input.json measured/result.toml
sha256sum input.json measured/result.toml
```

On macOS, use `shasum -a 256` instead of `sha256sum`.

In PowerShell, `$m = Get-Content -Raw measured/regen-metrics.json | ConvertFrom-Json; $m.inputs + $m.output | Select-Object bytes, sha256` shows the recorded pairs. The reviewer compares them with `Get-Item input.json, measured/result.toml | Select-Object Length, Name` and `Get-FileHash input.json, measured/result.toml -Algorithm SHA256`. `Get-FileHash` prints the digest in capitals; the reviewer compares it ignoring case.

If either file differs, they get the matching copy before checking the figures.

Then compare the values, including the integer digit for digit. Keep your judgement with the three files. If you also need to show notes beside the lines they refer to, an application can build an [offline review page](../crates/regen-render/README.md#review-pages) from a draft and attributed notes.

## Next

[Trace a result to its source](trace.md): follow one value from the input to the output and back, on one page.

Every metric with its exact definition is in [transformation metrics](agents/metrics.md) in the agent track, including how `--candidate` measures the output of your own converter, also for a format ReGen does not read.
