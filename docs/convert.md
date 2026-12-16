<!-- SPDX-License-Identifier: Apache-2.0 -->
# Convert between formats

To convert the JSON configuration from [your first conversion](start.md#convert-a-file) to TOML, name both formats and a dedicated output directory. ReGen replaces that directory on success:

```sh
regen convert --from json --to toml --input input.json --output out
```

Open `out/result.toml` to check the file. For another pair, look up the [supported conversions](#supported-conversions). In the larger example below, select [Convert](#doc-showcase-1~level-convert) to inspect the result or **Refuse null** to locate a value TOML cannot represent.

```regen-showcase
{"producer":"document-engine","layout":"stack"}
```

Keep `input.json` and `out/result.toml` for the examples below. A ReGen round trip tests its own tools. Before exchanging a file, check the result in the receiving application ([RG-AoU-1](assumptions.md#ID-RG-AoU-1)).

## Supported conversions

Find the source row and target column. Hover over a cell, tap it or move to it with the arrow keys to see the required features and any intermediate formats.

For [Mermaid and PlantUML](diagrams.md#support-matrix), use `regen diagram`. For Markdown headers, see [front matter](#markdown-with-front-matter).

```regen-matrix
{
  "title": "ReGen format support",
  "rows": {"label":"Source","code":true,"items":["json","yaml","toml","jsonl","csv","commonmark","html","xhtml","xml","sql-pg","sql-sqlite","reqif","rst","rst-needs","needs-json","sysml","sysml-json"],"groups":[["General data",3],["Records",2],["Markup",4],["SQL dumps",2],["Requirements",6]],"hints":{"json":"`JSON`: built in","yaml":"Default feature: `yaml`","toml":"Default feature: `toml`","jsonl":"Default feature: `jsonl`","csv":"Enable `csv`","commonmark":"Default build or `markdown`","html":"Enable `html-convert`","xhtml":"Enable `xhtml` (includes `xml`)","xml":"Feature: `xml` (included in `xhtml`)","sql-pg":"Enable `sql`","sql-sqlite":"Enable `sql`","reqif":"Enable `reqif`","rst":"Enable `rst`","rst-needs":"Enable `rst`","needs-json":"Enable `rst`","sysml":"Enable `sysml`","sysml-json":"Enable `sysml-json` (includes `sysml`)"}},
  "columns": {"label":"Target","code":true,"items":["json","yaml","toml","jsonl","csv","commonmark","html","xhtml","xml","sql-pg","sql-sqlite","reqif","rst","rst-needs","needs-json","sysml","sysml-json"],"groups":[["General data",3],["Records",2],["Markup",4],["SQL dumps",2],["Requirements",6]],"hints":{"json":"`JSON`: built in","yaml":"Default feature: `yaml`","toml":"Default feature: `toml`","jsonl":"Default feature: `jsonl`","csv":"Enable `csv`","commonmark":"Default build or `markdown`","html":"Enable `html-convert`","xhtml":"Enable `xhtml` (includes `xml`)","xml":"Feature: `xml` (included in `xhtml`)","sql-pg":"Enable `sql`","sql-sqlite":"Enable `sql`","reqif":"Enable `reqif`","rst":"Enable `rst`","rst-needs":"Enable `rst`","needs-json":"Enable `rst`","sysml":"Enable `sysml`","sysml-json":"Enable `sysml-json` (includes `sysml`)"}},
  "legend": [["D","Direct"],["C","Chain"],["N","Normalize"],["-","No listed route"]],
  "symbols": {"D":"right","C":"right-filled","N":"align-middle","-":"dash"},
  "cells": {
    "json": "NDDDCCCCDDDDDDCDD",
    "yaml": "DNDCCCCCCCCCCCCCC",
    "toml": "DDN--CCCC--CCCCCC",
    "jsonl": "DC-ND------------",
    "csv": "DC-DN------------",
    "commonmark": "CCC--NDCC--------",
    "html": "CCC--D-DC--------",
    "xhtml": "CCC--CDND--------",
    "xml": "DCC--CCDN--------",
    "sql-pg": "DCD------ND------",
    "sql-sqlite": "DCD------DN------",
    "reqif": "DCD--------N-DCDD",
    "rst": "DCC---------N----",
    "rst-needs": "DCC--------D-NDDD",
    "needs-json": "CCC----------DNCC",
    "sysml": "DCC--------D-DCND",
    "sysml-json": "DCC--------D-DCDN"
  },
  "hints": {
    "json": {"jsonl":"One array preserves the order of the records","csv":"`--via jsonl`. Ordered records with matching keys and string cells","commonmark":"`--via xml,xhtml,html`. Enable `html-convert` and `xhtml`. Ordered `XML` tree of an `XHTML` document. Only Markdown-compatible elements and attributes","html":"`--via xml,xhtml`. Enable `xhtml`. Ordered `XML` tree of an `XHTML` document","xhtml":"`--via xml`. Ordered `XML` tree with an `XHTML` root","xml":"Ordered `XML` tree with namespaces","sql-pg":"Typed dump, not an array of rows","sql-sqlite":"Typed dump, not an array of rows","reqif":"Use the `JSON` requirements view","rst":"Use the `JSON` requirements view","rst-needs":"Use the `JSON` requirements view","needs-json":"`--via rst-needs`. Use the `JSON` requirements view. Check `--needs-config`","sysml":"Use the `JSON` requirements view","sysml-json":"Use the `JSON` requirements view"},
    "yaml": {"jsonl":"`--via json`. One array preserves the order of the records","csv":"`--via json,jsonl`. Ordered records with matching keys and string cells","commonmark":"`--via json,xml,xhtml,html`. Enable `html-convert` and `xhtml`. Ordered `XML` tree of an `XHTML` document. Only Markdown-compatible elements and attributes","html":"`--via json,xml,xhtml`. Enable `xhtml`. Ordered `XML` tree of an `XHTML` document","xhtml":"`--via json,xml`. Ordered `XML` tree with an `XHTML` root","xml":"`--via json`. Ordered `XML` tree with namespaces","sql-pg":"`--via json`. Typed dump, not an array of rows","sql-sqlite":"`--via json`. Typed dump, not an array of rows","reqif":"`--via json`. Use the `JSON` requirements view","rst":"`--via json`. Use the `JSON` requirements view","rst-needs":"`--via json`. Use the `JSON` requirements view","needs-json":"`--via json,rst-needs`. Use the `JSON` requirements view. Check `--needs-config`","sysml":"`--via json`. Use the `JSON` requirements view","sysml-json":"`--via json`. Use the `JSON` requirements view"},
    "toml": {"commonmark":"`--via json,xml,xhtml,html`. Enable `html-convert` and `xhtml`. Ordered `XML` tree of an `XHTML` document. Only Markdown-compatible elements and attributes","html":"`--via json,xml,xhtml`. Enable `xhtml`. Ordered `XML` tree of an `XHTML` document","xhtml":"`--via json,xml`. Ordered `XML` tree with an `XHTML` root","xml":"`--via json`. Ordered `XML` tree with namespaces","reqif":"`--via json`. Use the `JSON` requirements view","rst":"`--via json`. Use the `JSON` requirements view","rst-needs":"`--via json`. Use the `JSON` requirements view","needs-json":"`--via json,rst-needs`. Use the `JSON` requirements view. Check `--needs-config`","sysml":"`--via json`. Use the `JSON` requirements view","sysml-json":"`--via json`. Use the `JSON` requirements view"},
    "jsonl": {"json":"One array preserves the order of the records","yaml":"`--via json`. One array preserves the order of the records","csv":"Ordered records with matching keys and string cells"},
    "csv": {"json":"One array preserves the order of the records","yaml":"`--via json`. One array preserves the order of the records"},
    "commonmark": {"json":"`--via html,xhtml,xml`. Enable `html-convert` and `xhtml`. Writes the ordered `XML` tree, including the `XHTML` wrapper","yaml":"`--via html,xhtml,xml,json`. Enable `html-convert` and `xhtml`. Writes the ordered `XML` tree, including the `XHTML` wrapper","toml":"`--via html,xhtml,xml,json`. Enable `html-convert` and `xhtml`. Writes the ordered `XML` tree, including the `XHTML` wrapper","xhtml":"`--via html`. Enable `html-convert`. Wraps the fragment in an `XHTML` document","xml":"`--via html,xhtml`. Enable `html-convert` and `xhtml`. Wraps the fragment in an `XHTML` document"},
    "html": {"json":"`--via xhtml,xml`. Enable `xhtml`. Writes the ordered `XML` tree, including the `XHTML` wrapper","yaml":"`--via xhtml,xml,json`. Enable `xhtml`. Writes the ordered `XML` tree, including the `XHTML` wrapper","toml":"`--via xhtml,xml,json`. Enable `xhtml`. Writes the ordered `XML` tree, including the `XHTML` wrapper","xhtml":"Wraps the fragment in an `XHTML` document","xml":"`--via xhtml`. Enable `xhtml`. Wraps the fragment in an `XHTML` document"},
    "xhtml": {"json":"`--via xml`. Ordered `XML` tree with namespaces","yaml":"`--via xml,json`. Ordered `XML` tree with namespaces","toml":"`--via xml,json`. Ordered `XML` tree with namespaces","commonmark":"`--via html`. Enable `html-convert`. Only the body can carry content. Only Markdown-compatible elements and attributes","html":"Only the body can carry content"},
    "xml": {"json":"Ordered `XML` tree with namespaces","yaml":"`--via json`. Ordered `XML` tree with namespaces","toml":"`--via json`. Ordered `XML` tree with namespaces","commonmark":"`--via xhtml,html`. Enable `html-convert` and `xhtml`. Requires an `XHTML` root and a representable body. Only Markdown-compatible elements and attributes","html":"`--via xhtml`. Enable `xhtml`. Requires an `XHTML` root and a representable body","xhtml":"Requires an `XHTML` root"},
    "sql-pg": {"yaml":"`--via json`","toml":"Table mapping only"},
    "sql-sqlite": {"yaml":"`--via json`","toml":"Table mapping only"},
    "reqif": {"json":"Use the `JSON` requirements view","yaml":"`--via json`. Use the `JSON` requirements view","toml":"Also enable `rst`. `--conversion reqif-to-needs-config` writes configuration only","needs-json":"`--via rst-needs`. Check `--needs-config`"},
    "rst": {"json":"Use the `JSON` requirements view","yaml":"`--via json`. Use the `JSON` requirements view","toml":"`--via json`. Use the `JSON` requirements view"},
    "rst-needs": {"json":"Use the `JSON` requirements view","yaml":"`--via json`. Use the `JSON` requirements view","toml":"`--via json`. Use the `JSON` requirements view","needs-json":"Check `--needs-config`"},
    "needs-json": {"json":"`--via rst-needs`. Use the `JSON` requirements view. Check `--needs-config`","yaml":"`--via rst-needs,json`. Use the `JSON` requirements view. Check `--needs-config`","toml":"`--via rst-needs,json`. Use the `JSON` requirements view. Check `--needs-config`","rst-needs":"Check `--needs-config`","sysml":"`--via rst-needs`. Check `--needs-config`","sysml-json":"`--via rst-needs`. Check `--needs-config`"},
    "sysml": {"json":"Use the `JSON` requirements view","yaml":"`--via json`. Use the `JSON` requirements view","toml":"`--via json`. Use the `JSON` requirements view","needs-json":"`--via rst-needs`. Check `--needs-config`"},
    "sysml-json": {"json":"Use the `JSON` requirements view","yaml":"`--via json`. Use the `JSON` requirements view","toml":"`--via json`. Use the `JSON` requirements view","needs-json":"`--via rst-needs`. Check `--needs-config`"}
  }
}
```

Check which routes your build offers with `regen capabilities --select conversions --select chains`. Choose the command for the cell:

- Direct: `regen convert --from SOURCE --to TARGET --input FILE --output DIR`.
- Chain: add `--via auto` or the [listed intermediates](#convert-through-an-intermediate-format).
- Normalize: `regen normalize --format FORMAT --input FILE --output DIR`. HTML has no normalizer.

A listed route can still refuse values the target cannot represent. See the [format profiles](agents/formats.md) for exact rules.

### Markdown with front matter

Choose `yaml-frontmatter` for metadata between `---` lines or `toml-frontmatter` for `+++` lines. The first delimiter must start at byte zero. Plain `commonmark` treats those lines as Markdown.

```sh
regen normalize --format yaml-frontmatter --input post.md --output tidy
regen source-index --format yaml-frontmatter < post.md
```

`normalize` checks the metadata and rewrites both header and body. `source-index` reports original byte ranges for delimiters, metadata and Markdown elements. Both profiles ship by default. Neither converts to other formats. See [framing and encodings](agents/formats.md#yaml-and-toml-frontmatter).

### Features and named conversions

Enable the [CLI features](agents/features.md#the-regen-executable) for the entire route. For example, `sysml-json` includes textual SysML support, but `sysml` alone cannot read Systems Modeling API arrays. The [markup routes](#convert-markup-through-xhtml) can require both `html-convert` and `xhtml` even when the source and target work in the default build.

Some pairs have several modes. Add `--conversion MODE` to select one:

- SQL dumps and JSON use typed data by default. For plain rows, use `sql-to-json-rows` or `json-rows-to-sql` with `--mapping tables.toml` on the way back. A dump converted to TOML supplies the mapping.
- With `reqif` and `rst`, `--from reqif --to toml --conversion reqif-to-needs-config` writes the Sphinx-Needs configuration. Check the [requirements resources](agents/formats.md#resources) for configurations, mappings and loss selections.
- With `reqif`, `rst` or `sysml`, JSON to JSON also supports `json-records-to-requirements`, `json-table-to-requirements` and `requirements-to-json-records`. These are named conversions, not normalization. For CSV or JSON Lines to JSON, `csv-table-to-requirements` or `jsonl-table-to-requirements` selects the requirements mapping instead of the ordinary array.

## Convert through an intermediate format

Use `--via` to pass one writer’s output to another reader. List the intermediate formats in order, separated by commas, or use `--via auto` to select an [advertised chain](intermediate-representations.md). Without `--via`, `convert` uses only a direct operation. It never retries a refused value through another format.

ReGen installs only the final product. Chains require `--evidence none`. Specify it explicitly if `REGEN_EVIDENCE` selects `summary` or `complete`, or ReGen stops with `chain_evidence`.

For example, a JSON array carries the ordered records from JSON Lines to YAML:

```sh
regen convert --from jsonl --via json --to yaml --input rows.jsonl --output rows
regen convert --from yaml --via json --to jsonl --input rows/result.yaml --output lines
```

The return trip requires a YAML sequence at the root. A mapping cannot become JSON Lines by this route. TOML requires a root table, so the array cannot carry JSON Lines to TOML.

For SysML v2, the same intermediate format must carry a different structure. Enable `sysml` alongside the default features. Start with [lock.sysml](../examples/transformations/inputs/requirements/lock.sysml) and run:

```sh
regen convert --from sysml --via json --to yaml --input lock.sysml --output model
regen convert --from yaml --via json --to sysml --input model/result.yaml --output restored
```

Here JSON carries a [requirements view](agents/formats.md#the-requirements-view). Edit its items, typed links and document outlines in YAML. A mapping such as `status: draft` lacks the requirements and package structure the SysML writer needs. For a table of records, [supply a mapping](agents/formats.md#resources).

### Trace a chain

To follow the records in `rows.jsonl` through both steps, save this as `steps.json` beside the input:

```json
{
  "format": "regen.trace-steps/1",
  "steps": [
    {"from": "jsonl", "to": "json", "input": "rows.jsonl"},
    {"from": "json", "to": "yaml"}
  ]
}
```

```sh
regen trace --steps steps.json --evidence none > trace.json
```

The second step reads the first step’s output. Inspect [the trace](trace.md#find-the-record-for-your-question) for the recorded links, rules and stops.

### Convert markup through XHTML

With `html-convert` and `xhtml` enabled, a Markdown note can become an XML document. Save this as `note.md`:

```markdown
# Clock

Read *time*.
```

```sh
regen convert --from commonmark --via html,xhtml --to xml --input note.md --output page
regen convert --from xml --via auto --to commonmark --input page/result.xml --output restored
```

ReGen puts the HTML fragment in an XHTML body and keeps the namespace in XML. The return path needs that document structure and a body the [Markdown writer](formats.md#html-fragments) can express. The emphasis can survive even if the Markdown spelling changes.

For HTML to XML, use `--via xhtml`. For HTML to XHTML, omit `--via`. Supply a [body fragment](agents/formats.md#html-fragments-and-xhtml-documents), not a complete page. Close each element explicitly except `<br>`, `<hr>` and `<img>`, which must be empty. The reverse route refuses an XHTML title or other head metadata rather than dropping it.

JSON, YAML and TOML carry an [ordered XML tree](agents/formats.md#xml-and-xhtml), including namespaces and the document wrapper. Neither `title: Clock` nor `<clock unit="ms">1</clock>` describes an XHTML page. Use a [template](site.md) to choose how to present the data.

CommonMark passes raw HTML and link destinations through without sanitizing them. Review untrusted markup before opening the page ([RG-AoU-2](assumptions.md#ID-RG-AoU-2)). With `html-convert`, try `regen measure --from commonmark --to html --input examples/transformations/inputs/article.md --output measured --inverse --trace --explore`. Select the heading, link or fenced code block to see the Markdown bytes and the HTML tag. The inverse refuses content the Markdown writer cannot restore.

## Check the result

First compare the values. The YAML and TOML writers use compact output with quoted keys. For example, the same nested value takes one line in each file:

```yaml
{"route": {"enabled": true}}
```

```toml
"route" = {"enabled" = true}
```

For a [byte comparison](verify.md#keep-a-verdict), decide which spelling matters. `--preformat native` compares the reconstruction with ReGen’s normal form:

- With `--features csv`, `regen roundtrip --from csv --via jsonl --preformat native --relation bytes --input tests.csv --output checked` compares the reconstructed table with normalized CSV. Original quote choices, the BOM and record endings are not reconstructed.
- For [`note.xml`](../examples/transformations/inputs/note.xml), `regen roundtrip --from xml --via json --preformat native --relation bytes --input note.xml --output trip` compares ReGen’s XML normal form, neither the original spelling nor W3C Canonical XML. The [JSON tree model](agents/formats.md#xml-and-xhtml) specifies the names, attributes and children.

ReGen keeps external document type declarations without reading them. A processor that loads the DTD may add attributes or interpret their values differently.

### Keep the conversion record

Add `--evidence complete` to the opening command to write `regen-evidence.zip` beside `result.toml`. Its three records show what the writer installed, what it carried over and where the output bytes came from.

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "conversion",
  "title": "What a conversion writes",
  "description": "The output directory holds the result and, if requested, its evidence archive.",
  "root": "conversion",
  "views": [
    {
      "id": "conversion",
      "title": "What a conversion writes",
      "description": "The output directory holds the result and, if requested, its evidence archive.",
      "layout": {"kind":"architecture","direction":"right"},
      "size": "fit",
      "nodes": [
        {"id":"input","label":"Your document","technical":"input.json","description":"A JSON, JSON Lines, YAML or TOML file in the source format you select.","data":{"kind":"component","role":"input"}},
        {"id":"convert","label":"Convert","technical":"regen convert --from json --to toml","focal":true,"description":"Replaces the whole output directory. Stops before writing when a value has no counterpart."},
        {"id":"result","label":"The converted document","technical":"result.toml","description":"Numbers arrive digit for digit. The same input gives the same bytes.","data":{"kind":"component","role":"store"}},
        {"id":"record","label":"The run record","technical":"regen-evidence.zip","description":"Complete evidence records output digests, mapped and excluded inputs, and the input ranges behind each output range.","data":{"kind":"component","role":"store"}}
      ],
      "edges": [
        {"id":"read","from":"input","to":"convert"},
        {"id":"write","from":"convert","to":"result"},
        {"id":"keep","from":"convert","to":"record"}
      ]
    }
  ]
}
```

### Check a packed ReqIF exchange

`--from` and `--to` select formats. For ReqIF, the `.reqifz` extension selects a packed exchange. With `reqif`, converting `project.reqifz` to JSON installs the converted document and its bundled files together. A plain `.reqif` carries references only. ReGen does not search for or copy neighboring files.

Normalization writes `result.reqifz`; set `--destination result.reqif` for unpacked XML and attachments. See the [packed exchange commands](agents/formats.md#reqif).

If the XML is nested and references files above its own directory, keep enough directories in `--destination` for those relative paths to stay inside `--output`. For example, `spec/main.reqif` and `manual.pdf` can become `spec/result.reqif` and `manual.pdf`. The default unpacked destination keeps the depth needed by the bundled files; `--json` lists the installed paths.

`measure` and `trace` read the same XML member. Evidence describes the converted document; the `convert` or `normalize` JSON report separately binds the installed bytes and the opaque attachments. A packed input containing several `.reqif` documents is ambiguous: extract the one you want.

For a comparison of the Sphinx-Needs document and SysML v2 model from one ReqIF export, see [Convert and check requirements](requirements.md).

## Know what the writer keeps

The configuration’s `9007199254740993` keeps every digit on the way to TOML and back. The same holds for `-0.0` and `1.0000000000000000001`. Convert the opening example back to JSON and check the digits in the compact output:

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
Installed back/result.json. Evidence none from the default: no record kept.
{"name":"Delta","number":9007199254740993,"enabled":false}
```

### Check YAML types and aliases

JSON to YAML quotes strings and member names, so `"false"` stays a string. YAML to TOML needs a mapping root, integers must fit signed 64-bit and null has no counterpart.

TOML to YAML quotes keys (including dotted names), preserves arrays, tables and finite decimal values, and stops at typed dates and times. Both formats carry explicit infinities and unsigned NaN. Negative TOML NaN has no signed YAML counterpart.

YAML aliases expand where they are used. In this example `more` gets a copy of the sequence in `tags`:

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
Installed from-yaml/result.json. Evidence none from the default: no record kept.
{"name":"Delta","tags":["a","b"],"more":["a","b"]}
```

### Preserve record order

JSON Lines to JSON collects the records in order. In the other direction each element of the root array becomes one compact line, even when the element is itself an array or object. Repeated records stay repeated; `[]` becomes an empty file. A non-array stops with `json_jsonl_root`.

With `--output` and no evidence record, CSV and JSON Lines inputs stream to CSV, JSON Lines or a JSON array. The command keeps the current record and any header in memory and writes to a private file on the output filesystem. A malformed final row or a full disk leaves the previous result untouched. Named conversions from a table to requirements still need the table in memory.

If a file exceeds a size, nesting or record limit, see [Tuning size limits](workload-size.md) to identify the bound and decide whether to raise it or split the input.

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
regen: conversion: json_toml_null: JSON null has no native TOML value (byte 8)
regen: provider_operation: compiled provider did not complete
```

ReGen leaves the earlier `out/` untouched. A TOML date going to JSON (`toml_json_datetime`) has the same effect. Change the source or choose a format that can represent the value. See [Design decisions and trade-offs](decisions.md#what-regen-does-with-it).

## Take one value

If you need just one field from `input.json`, choose `select` for a JSON result or `extract-text` for the contents of a string:

```sh
regen select --input input.json --pointer /number --output picked
regen extract-text --input input.json --pointer /name --output name
```

`picked/result.json` is `[9007199254740993]`, a one-element list. `name/result.txt` is `Delta`, the string without quotes. Pointers are [JSON Pointers](https://www.rfc-editor.org/rfc/rfc6901): `/records/0/id` is the `id` of the first record. To copy, rename, sort or group fields, see [Reshape JSON](reference.md#reshape-json).

The [conversion data flow](architecture.md#doc-diagram-1-view-convert) follows the file from the command-line arguments to the crate that installs the result.
