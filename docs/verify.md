<!-- SPDX-License-Identifier: Apache-2.0 -->
# Check round trip, coverage and reversibility

Measure [coverage](glossary.md#coverage) on the forward conversion to see which values reached TOML, and check [reversibility](glossary.md#reversibility) on the return step to confirm whether the original values or bytes come back intact.

```regen-showcase
{"producer":"document-engine","layout":"auto"}
```

Select [Compare](#doc-showcase-1~level-compare) after the [round trip](glossary.md#round-trip) through TOML. The [reconstruction](glossary.md#reconstruction) matches the formatted JSON byte for byte. The original has the same values with different spacing.

> [!IMPORTANT]
> Check the result in the receiving application too ([RG-AoU-1](assumptions.md#ID-RG-AoU-1)).

## Measure your file

Use `input.json` and keep `out/result.toml` from [your first conversion](start.md#convert-a-file). Give the measurement a separate output directory:

```sh
regen measure --from json --to toml --input input.json --output measured --inverse
```

`measured/regen-metrics.json` holds the counts and the input and output digests. `measure` does not install the converted file. To keep both conversions inside a [run record](agents/run-record.md#measurement-trace-and-round-trip), add `--evidence complete`.

### Read the result line

For `input.json`, all three values, three names and one container reached TOML. The 76 units not carried are punctuation and spacing. Read the counts for each kind of unit separately, then check value, type, position, order and spelling among the parts carried.

In the larger example above, select **Convert** for forward counts, **Reconstruct** for the return path or **Render** for the omitted field. **Stage information** gives the summary. Choose **Explore** to inspect the counts:

| View | What to check |
| --- | --- |
| **Measures** | Hover, tap or focus the three symbols for basis, scope and checker. **Producer only** means the measuring host did not recheck the result. |
| **Step coverage** | Each row measures its own source on a common count scale. Select a segment for elements or scope. Counts to the right cover units outside the source and units the step wrote. |
| **Exclusions and omissions** | Compare bars only within one step and unit. A dash means no matching end in the listing, not a guarantee of no loss. |
| **Differences** | Compare text and kind at both ends of a rule. A changed spelling can preserve the value. A missing comparison is not a mismatch; a total cannot identify which value changed. |

Use [Element trace or Chain overview](trace.md) to follow one value. In a short frame, **More tools** opens the steps, key and selection.

### Restored to the byte

Read `restored:` against the file you measured. `bytes` means the reconstruction is identical, `values` means the same values came back in another spelling and `none` means the values did not all come back intact.

`input.json` has spaces after the colons. The JSON writer removes them, so the measurement reports `values`. Normalize the input first to check whether the writer’s compact spelling survives:

```sh
regen normalize --format json --input input.json --output tidy
regen measure --from json --to toml --input tidy/result.json --output exact --inverse --evidence complete
regen evidence read exact/regen-evidence.zip inverse/result.json > back.json
cmp tidy/result.json back.json
```

A successful `cmp` prints nothing: the reconstruction and the formatted input are identical.

### Rules exercised

The conversion exercised 9 of 16 rules. List the rules that never fired for `input.json`:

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

This file has no nested object, array, decimal number or value TOML refuses. To check a rule you depend on, measure a file that exercises it. Select [Refuse null](#doc-showcase-1~level-refuse-null) in the showcase to inspect the separate input that triggers `json_toml_null`. TOML has no null value, so [the conversion stops](convert.md#read-a-refusal) before the comparison.

## Keep a verdict

Use `regen roundtrip` to check a specific comparison and keep the verdict in `regen-roundtrip.json`. To require the same bytes after formatting, run:

```sh
regen roundtrip --from json --via toml --input input.json --output trip \
  --preformat native --relation bytes
```

`--relation bytes` requires identical files. `--preformat native` compares against the writer’s spelling of the source. Without `--relation`, the source profile sets the comparison. For example, `json-values` ignores whitespace but checks member order, repeated values and exact number spelling.

ReGen reads the TOML it just wrote to reconstruct the JSON. An unrepresentable value stops conversion before comparison. A failed comparison leaves the previous output intact.

Check the [round-trip routes and relations](agents/cli.md#roundtrip) and use `regen rules --from FORMAT --to FORMAT` for exceptions. A byte comparison can fail on numeric spelling alone:

- From YAML through JSON or TOML, `!!float 1` returns as `1` or `1.0`, respectively. Hexadecimal, octal, leading signs or zeros and incomplete decimal spellings can also change. Through TOML, integer `-0` becomes `0` and nonfinite values return as `.inf`, `-.inf` or `.nan`.
- From TOML through YAML, watch for hexadecimal, octal and binary integers, digit separators, a leading plus (including `+inf` and `+nan`) and integer `-0`.

```regen-diagram
{
  "format": "regen.diagram/1",
  "interactive": false,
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

The [diagram source](../examples/documentation/round-trip.json) names the forward and inverse formats.

## Leave values out on purpose

From a ReGen checkout with an existing `target/` directory, use `regen project` to copy selected fields and record the rest as excluded:

```sh
regen project --input examples/baseline/input.json \
  --config examples/baseline/project.json --output target/packet --json \
  | jq -c '.selection | {selected: (.selected_occurrences | length), excluded: (.excluded_occurrences | length)}'
```

```text
{"selected":2,"excluded":9}
```

The two selected occurrences reach `target/packet/result.json`. The nine excluded entries give their source byte ranges so a reviewer can check each omission against `examples/baseline/project.json`.

## Hand a conversion to a reviewer

Share `input.json`, `out/result.toml` and `measured/regen-metrics.json` only with an authorized reviewer. Compare the recorded lengths and SHA-256 digests with the actual files, input first:

```sh
jq -r '.inputs[], .output | [.bytes, .sha256] | @tsv' measured/regen-metrics.json
wc -c input.json out/result.toml
sha256sum input.json out/result.toml
```

On macOS, use `shasum -a 256` instead of `sha256sum`.

In PowerShell, `$m = Get-Content -Raw measured/regen-metrics.json | ConvertFrom-Json; $m.inputs + $m.output | Select-Object bytes, sha256` shows the recorded pairs. Compare with `Get-Item input.json, out/result.toml | Select-Object Length, Name` and `Get-FileHash input.json, out/result.toml -Algorithm SHA256`, ignoring case in the digests.

Resolve any file mismatch before checking the [metrics](agents/metrics.md). Compare values, including the integer digit for digit. Keep the judgment with the files. An [offline review page](../crates/regen-render/README.md#review-pages) can show notes beside the lines they address.

Compare the [expected JSON-to-TOML counts](../examples/transformations/expected/measure-json-to-toml.json) with your measurement of the same input. For a separate inverse or a domain-specific comparator, see [assurance experiments](agents/assurance.md#when-an-experiment-is-needed).
