<!-- SPDX-License-Identifier: Apache-2.0 -->
# Format profiles: what ReGen reads

ReGen reads a format by a named profile: an exact grammar with exact numbers and source positions, never a guess from a file name. A conversion between two profiles is checked: a value with no counterpart stops it with a code and the position of that value. Select a format for its profile and what stops a conversion.

The prebuilt executable and container include all the formats below. The groups show which ones need an extra Cargo feature.

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "format-profiles",
  "title": "Format profiles",
  "description": "Select a format for its profile and what stops a conversion.",
  "root": "profiles",
  "views": [
    {
      "id": "profiles",
      "title": "Formats and their checked conversions",
      "description": "Arrows connect checked conversions. Open a format family to see its profiles and routes.",
      "layout": {"kind":"architecture","direction":"right","groups":[{"id":"default","label":"In the default build"},{"id":"extra","label":"Outside the default build"},{"id":"families","label":"Open a format family"}]},
      "size": "fit",
      "nodes": [
        {"id":"yaml","label":"YAML","technical":"yaml12-core-single-string-keys","group":"default","data":{"kind":"component","role":"input"},"description":"YAML 1.2.2 core, one document, string keys. Aliases are written as their value; .inf and .nan stop a conversion to JSON (yaml_json_nonfinite)."},
        {"id":"json","label":"JSON","technical":"json-rfc8259-unique-utf8","group":"default","data":{"kind":"component","role":"input"},"focal":true,"description":"RFC 8259 JSON with unique member names and UTF-8. Numbers keep their exact digits: 9007199254740993 arrives as written."},
        {"id":"toml","label":"TOML","technical":"toml11","group":"default","data":{"kind":"component","role":"input"},"description":"TOML 1.1. From JSON, a null, a root that is not an object, an integer outside the signed 64-bit range or a decimal beyond the float range stops the run (json_toml_null, json_toml_root, json_toml_integer, json_toml_float); to JSON, a typed datetime or inf/nan does (toml_json_datetime, toml_json_nonfinite)."},
        {"id":"jsonl","label":"JSON Lines","technical":"jsonl-utf8-any-value","group":"default","data":{"kind":"component","role":"input"},"description":"One JSON value per line. Convert to one ordered JSON array, or write each array element as one record. With csv enabled, objects with the same ordered string fields can be written as CSV."},
        {"id":"csv","label":"CSV","technical":"csv-rfc4180-header-utf8","group":"extra","data":{"kind":"component","role":"input"},"description":"A UTF-8 table with named columns and text fields. Enable csv to read or write it."},
        {"id":"xml-family","label":"XML and XHTML","group":"families","child":"xml-tree","data":{"kind":"component","role":"optional"},"description":"Outside the default build. Exchange an ordered XML tree with JSON or read XHTML with its named entities."},
        {"id":"text-family","label":"Markdown and HTML","group":"families","child":"documents","data":{"kind":"component","role":"optional"},"description":"CommonMark and front matter are in the default build. HTML fragment conversion needs html-convert."},
        {"id":"req","label":"Requirements","group":"families","child":"requirements","data":{"kind":"component","role":"optional"},"description":"Outside the default build. Open the requirements profiles to see which ones exchange a requirements view with JSON."}
      ],
      "edges": [
        {"id":"yaml-json","from":"yaml","to":"json","label":"BOTH WAYS"},
        {"id":"json-toml","from":"json","to":"toml","label":"BOTH WAYS"},
        {"id":"yaml-toml","from":"yaml","to":"toml","label":"BOTH WAYS"},
        {"id":"jsonl-json","from":"jsonl","to":"json","label":"BOTH WAYS"},
        {"id":"csv-jsonl","from":"csv","to":"jsonl","label":"BOTH WAYS"},
        {"id":"csv-json","from":"csv","to":"json"}
      ]
    },
    {
      "id":"xml-tree","title":"XML and XHTML","description":"XML exchanges an ordered tree with JSON. XHTML goes through XML, not directly to JSON.",
      "layout":{"kind":"architecture","direction":"right","groups":[{"id":"extra","label":"Outside the default build"},{"id":"default","label":"In the default build"}]},
      "size":"fit",
      "nodes":[
        {"id":"xhtml","label":"XHTML","technical":"xhtml10-entities-utf8","group":"extra","data":{"kind":"component","role":"input"},"description":"An html root in the XHTML namespace. Recognizes XHTML 1.0 named character entities; conversion to XML loses their spelling."},
        {"id":"xml","label":"XML","technical":"xml10-ns10-utf8","group":"extra","data":{"kind":"component","role":"input"},"description":"UTF-8 XML with namespaces. Conversion to XHTML requires an XHTML html root. Returning from JSON restores ReGen's XML normal form."},
        {"id":"tree","label":"JSON tree","technical":"json-rfc8259-unique-utf8","group":"default","data":{"kind":"component","role":"store"},"description":"Ordered children, qualified names, namespaces and attributes. Only a JSON document in this tree format can be written as XML."}
      ],
      "edges":[{"id":"entities","from":"xhtml","to":"xml","label":"BOTH WAYS"},{"id":"tree-xml","from":"xml","to":"tree","label":"BOTH WAYS"}]
    },
    {
      "id":"documents","title":"Markdown and HTML","description":"CommonMark converts to HTML and representable fragments convert back. Front matter has its own profiles.",
      "layout":{"kind":"architecture","direction":"right","groups":[{"id":"default","label":"In the default build"},{"id":"extra","label":"Outside the default build"}]},
      "size":"fit",
      "nodes":[
        {"id":"commonmark","label":"CommonMark","technical":"commonmark0312","group":"default","data":{"kind":"component","role":"input"},"description":"CommonMark 0.31.2 without GitHub extensions. References are written inline when normalized."},
        {"id":"frontmatter","label":"Front matter","technical":"commonmark0312-frontmatter","group":"default","data":{"kind":"component","role":"input"},"description":"Select yaml-frontmatter or toml-frontmatter for metadata framing a CommonMark body. Neither has a direct conversion to CommonMark."},
        {"id":"html","label":"HTML fragment","technical":"whatwg-html-body-fragment-utf8-noscript","group":"extra","data":{"kind":"component","role":"input"},"description":"A body fragment with scripting disabled. Conversion back to CommonMark refuses content the writer cannot represent. Neither direction sanitizes HTML."}
      ],
      "edges":[{"id":"render","from":"commonmark","to":"html","label":"BOTH WAYS"}]
    },
    {
      "id": "requirements",
      "title": "Requirements formats",
      "description": "Routes to the JSON requirements view. For needs.json, go through Sphinx-Needs. Each arrow works in both directions. ReqIF, Sphinx-Needs, SysML text and SysML elements also convert directly to one another. ReqIF can write a Sphinx-Needs configuration as TOML. Use --conversion to map JSON records to the requirements view.",
      "layout": {"kind":"architecture","direction":"right","groups":[{"id":"files","label":"Outside the default build"},{"id":"view","label":"In the default build"}]},
      "size": "fit",
      "nodes": [
        {"id":"reqif","label":"ReqIF","technical":"reqif12-xsd20110401-utf8","group":"files","data":{"kind":"component","role":"input"},"description":"ReqIF 1.2 with its XHTML text. Written as result.reqif with a media type browsers do not run."},
        {"id":"rst","label":"Sphinx-Needs","technical":"rst-needs","group":"files","data":{"kind":"component","role":"input"},"description":"Use rst-docutils023-blocks for reStructuredText or rst-sphinx-needs92 for Sphinx-Needs directives."},
        {"id":"needs","label":"needs.json","technical":"needs-json-format1","group":"files","data":{"kind":"component","role":"input"},"description":"The Sphinx-Needs exchange file. Convert it to rst-needs before converting to the JSON requirements view."},
        {"id":"sysml","label":"SysML v2","technical":"sysml20-textual-requirements","group":"files","data":{"kind":"component","role":"input"},"description":"Select sysml for textual notation."},
        {"id":"api","label":"SysML elements","technical":"sysml20-api-20250201-elements","group":"files","data":{"kind":"component","role":"input"},"description":"Select sysml-json for Systems Modeling API element arrays."},
        {"id":"view","label":"Requirements view","technical":"json-rfc8259-unique-utf8","group":"view","data":{"kind":"component","role":"store"},"focal":true,"description":"JSON items with type, title, text and attributes, and links as source and target triples."}
      ],
      "edges": [
        {"id":"reqif-view","from":"reqif","to":"view"},
        {"id":"rst-view","from":"rst","to":"view"},
        {"id":"needs-rst","from":"needs","to":"rst"},
        {"id":"sysml-view","from":"sysml","to":"view"},
        {"id":"api-view","from":"api","to":"view"}
      ]
    }
  ]
}
```

```sh
regen capabilities --select formats
```

prints the formats your build reads. A pair without a checked conversion can still be measured, with your converter's output as the candidate: [Metrics: what ReGen counts](metrics.md).

When converting YAML to TOML, use a mapping root (`yaml_toml_root`), omit nulls (`yaml_toml_null`) and keep numbers within TOML’s integer and float ranges (`yaml_toml_integer`, `yaml_toml_float`). From TOML to YAML, a typed date or time (`toml_yaml_datetime`), negative NaN or float overflow (`toml_yaml_nonfinite`) has no counterpart. JSON to JSON Lines needs an array root (`json_jsonl_root`).

## CSV tables

Enable `csv` to convert a requirement or test export to JSON Lines or to a JSON array. The first record names the columns. A field containing `007` stays the string `"007"`. To write CSV from JSON Lines, give each object the same members in the same order, with string values. A mismatch stops the conversion at the offending record. [CSV profile and example](agents/formats.md#csv). The memory budget counts repeated header bytes for each record’s name and value addresses, labels and JSON member names; `--capacity large` raises it on commands that offer the option.

ReGen writes cells beginning with `=`, `+`, `-`, `@`, a tab or a carriage return unchanged. A spreadsheet may evaluate them as formulas. Import them as text or neutralize them in the receiving tool; prefixing them here would change the data.

```regen-showcase
{"producer":"csv-round-trip","layout":"stack"}
```

Follow `007` through JSON Lines and back. Both steps carry all the typed values. Their records count spelling left out under `normalization-loss`; the way back restores the normalized CSV bytes, including the quotes around a cell that contains a comma.

```sh
regen measure --from csv --to jsonl --input examples/transformations/inputs/test-records.csv --output csv-forward \
  --destination test-records.jsonl --inverse --trace
```

```text
Convert: 3 of 3 values, 3 of 3 names, 2 of 2 containers carried; 6 of 6 same value, 9 of 9 same class, 9 of 9 same place, 2 of 2 in order, 1 of 6 same spelling; 58 units not carried; restored: bytes; 12 of 15 rules exercised. Installed csv-forward/regen-metrics.json and regen-trace.json.
```

## XML and XHTML

Enable `xml` to exchange a UTF-8 XML document with its ordered JSON tree. Enable `xhtml` for an `html` root in the XHTML namespace and XHTML 1.0 named entities. Neither reader validates a vocabulary or fetches a DTD. [Profiles and refusals](agents/formats.md#xml-and-xhtml).

```regen-showcase
{"producer":"xml-round-trip","layout":"stack"}
```

The JSON tree keeps the comment and processing instruction. The way back writes ReGen's XML normal form: the attributes are sorted, `<empty></empty>` becomes `<empty/>`, and the comment and instruction are gone. The original spelling does not return.

```sh
regen measure --from xml --to json --input examples/transformations/inputs/note.xml --output xml-forward \
  --destination note-tree.json --inverse --trace
```

```text
Convert: 20 of 20 values, 0 of 0 names, 6 of 6 containers carried; 20 of 20 same value, 27 of 27 same class, 1 of 27 same place, 5 of 6 in order, 0 of 20 same spelling; 188 units not carried; restored: values; 16 of 26 rules exercised. Installed xml-forward/regen-metrics.json and regen-trace.json.
```

## HTML fragments

The `html-convert` feature reads UTF-8 HTML in a body-fragment context, with scripting disabled. Convert CommonMark to HTML or a representable fragment back to CommonMark. CommonMark passes raw HTML and link destinations through without sanitizing them. If the Markdown is not yours, the result is not safe to open as a page. Tables, scripts, styles, foreign elements and unrepresentable attributes are not silently flattened. There is no same-profile HTML normalization.

```regen-showcase
{"producer":"markdown-round-trip","layout":"stack"}
```

The render step carries all 16 content values. The document and its occurrence map have no named loss policy. On the way back those two comparisons fail again and 25 HTML units have no established match. The return mark answers a different question: the link and code block return with the same Markdown values, but the writer uses different escapes and fences. The HTML-to-Markdown conversion declares no inverse of its own.

```sh
regen measure --from commonmark --to html --input examples/transformations/inputs/article.md --output html-forward \
  --destination article.html --inverse --trace
```

```text
Convert: 16 of 16 values, 0 of 0 names, 0 of 1 containers carried; 16 of 16 same value, 16 of 16 same class, 16 of 16 same place, 0 of 0 in order, 5 of 16 same spelling; 118 units not carried; restored: values; 11 of 28 rules exercised. Installed html-forward/regen-metrics.json and regen-trace.json.
```

## Next

[Metrics: what ReGen counts](metrics.md): count what a conversion carried, kept and restored.

Per-format behaviour, writer bytes, the conversion matrix with every refusal, the requirements resources and the upstream suites: [Format profiles and providers](agents/formats.md) in the agent track.

All [requirements conversions](agents/formats.md#requirements-conversions), with their directions and declared inverses.

For a SysML model serialized by the Systems Modeling API, select [`sysml-json`](agents/formats.md#sysml-v2-element-arrays). `sysml` is textual notation; `json` is the requirements view, not an API model.
