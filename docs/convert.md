<!-- SPDX-License-Identifier: Apache-2.0 -->
# Convert between formats

Follow the routing file into TOML. Select [Convert](#doc-showcase-1~level-convert) to see the output, then **Refuse null** to see where the same writer stops on a different input.

```regen-showcase
{"producer":"document-engine","layout":"stack"}
```

Continue in the directory where you [converted your first file](start.md#convert-a-file). This page uses its `input.json` and `out/result.toml`.

## Choose the pair

| Convert | Command |
| --- | --- |
| JSON to TOML | `regen convert --from json --to toml` |
| YAML to JSON | `regen convert --from yaml --to json` |
| TOML to JSON | `regen convert --from toml --to json` |
| JSON to YAML | `regen convert --from json --to yaml` |
| YAML to TOML | `regen convert --from yaml --to toml` |
| TOML to YAML | `regen convert --from toml --to yaml` |
| JSON Lines to JSON | `regen convert --from jsonl --to json` |
| JSON to JSON Lines | `regen convert --from json --to jsonl` |
| CSV tables | `regen convert --from csv --to jsonl` (or `json`); `regen convert --from jsonl --to csv` |
| JSON Lines and YAML | No direct conversion (`conversion_profile`). Use JSON as the intermediate format, with an array at its root. |
| JSON Lines and TOML | No conversion (`conversion_profile`). TOML needs a table at the root; JSON Lines represents an array. |
| CommonMark to HTML or back (`html-convert`) | `regen convert --from commonmark --to html`, or swap the formats |
| XML to its JSON tree or back (`xml`) | `regen convert --from xml --to json`, or `--from json --to xml` |
| XHTML to XML or back (`xhtml`) | `regen convert --from xhtml --to xml`, or `--from xml --to xhtml` for an XHTML root |
| Any format to its own tidy spelling | `regen normalize --format json` (or `jsonl`, `yaml`, `toml`) |

With `--features csv`, `regen roundtrip --from csv --via jsonl --preformat native --relation bytes --input tests.csv --output checked` compares the reconstructed table with normalized CSV. Original quote choices, the BOM and record endings are not reconstructed.

The writers use compact, quoted keys rather than block-style output. For example, the same nested value is one line in each file:

```yaml
{"route": {"enabled": true}}
```

```toml
"route" = {"enabled" = true}
```

**Name the formats.** A file name decides nothing: `--from` and `--to` do.

For a worked XML pair, use [`note.xml`](../examples/transformations/inputs/note.xml). `regen roundtrip --from xml --via json --preformat native --relation bytes --input note.xml --output trip` compares ReGen's XML normal form, neither the original spelling nor W3C Canonical XML. ReGen keeps external document type declarations without reading them; a processor that loads the DTD may add attributes or interpret their values differently. An ordinary JSON object is not an XML tree: the [tree model](agents/formats.md#xml-and-xhtml) specifies the names, attributes and children.

For JSON to TOML, look in `out/` for `result.toml` and three records: what the writer installed, which input it carried over and where the output bytes came from.

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "conversion",
  "title": "What a conversion writes",
  "description": "One result and three records land in the output directory.",
  "root": "conversion",
  "views": [
    {
      "id": "conversion",
      "title": "What a conversion writes",
      "description": "One result and three records land in the output directory.",
      "layout": {"kind":"architecture","direction":"right"},
      "size": "fit",
      "nodes": [
        {"id":"input","label":"Your document","technical":"input.json","description":"A JSON, JSON Lines, YAML or TOML file. You name the format with --from.","data":{"kind":"component","role":"input"}},
        {"id":"convert","label":"Convert","technical":"regen convert --from json --to toml","focal":true,"description":"Replaces the whole output directory. Stops before writing when a value has no counterpart."},
        {"id":"result","label":"The converted document","technical":"result.toml","description":"Numbers arrive digit for digit. The same input gives the same bytes.","data":{"kind":"component","role":"store"}},
        {"id":"inventory","label":"What was written","technical":"format-inventory.json","description":"The result file with its size and SHA-256.","data":{"kind":"component","role":"store"}},
        {"id":"dispositions","label":"What was carried over","technical":"format-dispositions.json","description":"Every part of the input, marked mapped or excluded.","data":{"kind":"component","role":"store"}},
        {"id":"provenance","label":"Where each byte came from","technical":"format-provenance.json","description":"Output byte ranges joined to input byte ranges.","data":{"kind":"component","role":"store"}}
      ],
      "edges": [
        {"id":"read","from":"input","to":"convert"},
        {"id":"write","from":"convert","to":"result"},
        {"id":"list","from":"convert","to":"inventory"},
        {"id":"count","from":"convert","to":"dispositions"},
        {"id":"join","from":"convert","to":"provenance"}
      ]
    }
  ]
}
```

Requirements in ReqIF, Sphinx-Needs or SysML v2 convert the same way, with a few small files beside them: [Convert and check requirements](requirements.md).

With `html-convert`, try `regen measure --from commonmark --to html --input examples/transformations/inputs/article.md --output measured --inverse --trace --explore`. Select the heading, link or fenced code block to see the Markdown bytes and the HTML tag. CommonMark passes raw HTML and link destinations through without sanitizing them. If the Markdown is not yours, the result is not safe to open as a page. The inverse refuses content the Markdown writer cannot restore.

## Know what the writer keeps

In the routing file’s JSON–TOML round trip, these numbers keep their exact digits: `9007199254740993`, `-0.0` and `1.0000000000000000001` arrive as written. JSON output is compact, one spelling for every command:

```sh
regen convert --from toml --to json --input out/result.toml --output back
cat back/result.json
```

In PowerShell:

```powershell
regen convert --from toml --to json --input out/result.toml --output back
Get-Content back/result.json
```

```text
Installed back/result.json
{"name":"Delta","number":9007199254740993,"enabled":false}
```

JSON to YAML quotes strings and member names, so `"false"` stays a string. YAML to TOML needs a mapping root: aliases expand, integers must fit signed 64-bit and null has no counterpart. TOML to YAML quotes keys (including dotted names), preserves arrays, tables and finite decimal values, and stops at typed dates and times. Both formats carry explicit infinities and unsigned NaN. Negative TOML NaN has no signed YAML counterpart.

JSON Lines to JSON collects the records in order. In the other direction each element of the root array becomes one compact line, even when the element is itself an array or object. Repeated records stay repeated; `[]` becomes an empty file. A non-array stops with `json_jsonl_root`.

YAML aliases are written out where they are used:

```sh
printf 'name: Delta\ntags: &t [a, b]\nmore: *t\n' > input.yaml
cat input.yaml
regen convert --from yaml --to json --input input.yaml --output from-yaml
cat from-yaml/result.json
```

In PowerShell:

```powershell
[IO.File]::WriteAllText((Join-Path $PWD 'input.yaml'), "name: Delta`ntags: &t [a, b]`nmore: *t`n")
Get-Content input.yaml
regen convert --from yaml --to json --input input.yaml --output from-yaml
Get-Content from-yaml/result.json
```

```text
name: Delta
tags: &t [a, b]
more: *t
Installed from-yaml/result.json
{"name":"Delta","tags":["a","b"],"more":["a","b"]}
```

## Read a refusal

TOML has no `null`. Given `{"name":null}`, ReGen stops and names the place:

```sh
printf '%s\n' '{"name":null}' > null.json
regen convert --from json --to toml --input null.json --output out
```

In PowerShell:

```powershell
[IO.File]::WriteAllText((Join-Path $PWD 'null.json'), '{"name":null}')
regen convert --from json --to toml --input null.json --output out
```

```text
regen: … {"code":"json_toml_null","severity":"error","message":"JSON null has no native TOML value", … "start":8,"end":9}
```

Nothing is written, and an earlier `out/` stays as it was. The same happens for a TOML date going to JSON (`toml_json_datetime`). Change the source, or keep the value in a format that has it. What this rule gives you and what it costs: [Design decisions and trade-offs](decisions.md#what-regen-does-with-it).

## Take one value

These commands work in either shell.

```sh
regen select --input input.json --pointer /number --output picked
regen extract-text --input input.json --pointer /name --output name
```

`picked/result.json` is `[9007199254740993]`, a one-element list. `name/result.txt` is `Delta`, the string without quotes. Pointers are [JSON Pointers](https://www.rfc-editor.org/rfc/rfc6901): `/records/0/id` is the `id` of the first record. To copy, rename, sort or group fields, see [Reshape JSON](reference.md#reshape-json).

Follow the file through the [conversion data flow](architecture.md#doc-diagram-1-view-convert): from the command-line arguments to the crate that installs the result.

## Next

[Check round trip, coverage and reversibility](verify.md): convert there and back, and find out whether you got your document again.

Exact rules per format are in [format profiles](agents/formats.md) in the agent track.
