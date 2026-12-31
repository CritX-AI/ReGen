<!-- SPDX-License-Identifier: Apache-2.0 -->
# Adapters: add a format

ReGen supports custom formats without modifying the shipped binary. Measure an external converter's input and output directly, or register a compiled or local executable operation in a host you control; neither path alters the built-in `regen convert` matrix.

## Choose the boundary

Try two inputs that differ in one way the consumer must observe: an absent field versus `null`, reversed rows or different events between the same states. If both produce the same model, preserve the distinction separately or refuse the conversion.

[Design decisions and trade-offs](decisions.md#compare-two-conversions-of-the-same-table) compares two operations on the same CSV table: writing independent rows and resolving links across the table. Use the [adapter decision rules](agents/adapters.md#choose-an-intermediate-representation) to choose a model, then check the [measured losses](metrics.md) against the distinctions your consumer needs.

```regen-diagram
{
  "format": "regen.diagram/1",
  "id": "adapter-loop",
  "title": "Add a format",
  "description": "Select a step for what it does and the command that runs it.",
  "root": "loop",
  "views": [
    {
      "id": "loop",
      "title": "Describe, measure, register",
      "description": "Repeat the measuring step until the counts say what you intend; then register the converter one of two ways.",
      "layout": {"kind":"architecture","direction":"right","groups":[{"id":"describe","label":"Describe"},{"id":"measure","label":"Measure"},{"id":"register","label":"Register"}]},
      "size": "fit",
      "nodes": [
        {"id":"model","label":"Format model","technical":"regen model --check","group":"describe","description":"The kinds of thing your format holds, as regen.format-model/2. Checked against an element list of a real file before any code exists.","data":{"kind":"component","role":"input"}},
        {"id":"rules","label":"Rule table","technical":"regen rules --check","group":"describe","description":"What each kind becomes in the target: carried, refused with a code, or excluded, as regen.adapter-rules/2. Conflicting rules and kinds without a rule are reported first.","data":{"kind":"component","role":"input"}},
        {"id":"candidate","label":"Measure one output","technical":"regen measure --candidate","group":"measure","focal":true,"description":"Your converter runs outside ReGen; its output is measured with the counts of a built-in conversion. A number taken from your own element list is marked declared, one ReGen read itself host.","data":{"kind":"component","role":"backend"}},
        {"id":"cases","label":"Measure a frozen set","technical":"regen measure --cases","group":"measure","description":"Up to 256 cases with expectations, measured together; a refused or missing case stays in the total.","data":{"kind":"component","role":"backend"}},
        {"id":"mcp","label":"The same loop for agents","technical":"regen_measure, regen_measure_set","group":"measure","description":"regen mcp returns the same records to an agent host, so an agent can run the loop on supplied bytes.","data":{"kind":"component","role":"optional"}},
        {"id":"compiled","label":"Compiled provider","technical":"OperationProvider","group":"register","description":"Rust code in your build that implements regen-core's OperationProvider and registers in the ProviderRegistry by name.","data":{"kind":"component","role":"boundary"}},
        {"id":"executable","label":"Executable adapter","technical":"regen.local-executable/2","group":"register","description":"A local program you register with its exact path, arguments and runtime files; ReGen runs it over framed pipes with the executable feature and searches for nothing.","data":{"kind":"component","role":"boundary"}}
      ],
      "edges": [
        {"id":"model-candidate","from":"model","to":"candidate","label":"KINDS"},
        {"id":"rules-candidate","from":"rules","to":"candidate","label":"RULES"},
        {"id":"candidate-cases","from":"candidate","to":"cases","label":"ONE CASE"},
        {"id":"cases-compiled","from":"cases","to":"compiled","label":"READY"},
        {"id":"cases-executable","from":"cases","to":"executable","label":"READY"}
      ]
    }
  ]
}
```

## Measure a candidate

From `examples/transformations/`, run the INI converter yourself. Give ReGen the resulting JSON, the converter’s list of INI elements and the rules it followed:

```sh
mkdir -p made
python3 candidate/ini_to_json.py inputs/ini/service.ini inputs/ini/ini-to-json.rules.json made/service
regen measure --from ini --to json --input inputs/ini/service.ini --candidate made/service.json \
  --input-elements made/service.elements.json --rules inputs/ini/ini-to-json.rules.json \
  --rule-trace made/service.rule-trace.json --source-model inputs/ini/ini.model.json --output ruled
```

```text
Convert: 4 of 5 values, 6 of 7 names, 3 of 3 containers carried; 10 of 10 same value, 14 of 14 same class, 14 of 14 same place, 3 of 3 in order, 2 of 10 same spelling; 10 of 11 rules exercised; elements as listed by examples/transformations/candidate/ini_to_json.py, not read by this build. Installed ruled/regen-metrics.json. Evidence none from the default: no record kept.
```

The ten matching values and names are the four values and six names that arrived. One value and one name did not arrive. Check those omissions against your rules. The converter supplied the INI element list, so check that list against the source too.

### Adapt this example to your own files

The [INI reader](../examples/transformations/candidate/ini_to_json.py) accepts UTF-8 sections and `key=value` lines up to 1 MiB per file. It refuses duplicate keys, including empty ones. Its omission of empty values is a choice in the [rule table](../examples/transformations/inputs/ini/ini-to-json.rules.json), not a general INI convention.

1. Copy the example and choose a profile name such as `bench-v1`. Use the same name in the model, table, element list and `--from`. Keep the target’s exact profile ID in the table.
2. Replace `convert` with your reader and writer. Return the product, the ordered source elements and the rule used for each occurrence. Escape `~` and `/` in addresses as `~0` and `~1`. Count offsets in the original UTF-8 bytes, including line endings, with an exclusive end. Omit an unknown span.
3. Check `regen model --check` against the original and its list, then `regen rules --check` against the two models. Resolve every unaddressed kind; an accepted table can still be incomplete. For an unreadable target, supply its list with `--candidate-elements`.
4. Have someone else specify the expected output. Try changing a field, removing a row and swapping two links. Keep refusals, skipped inputs and unexpected successes in the results. A supplied list is a declaration; the converter can omit the same value from both its list and its output.

The [worked measurement](../skills/regen-adapter-engineering/examples/worked.md) gives the two-case population digest, reference comparison and MCP calls. For binary records, start with the compiled example below rather than inventing text locations.

## Run a compiled binary reader

From the ReGen source root, run the [temperature example](../crates/regen-build/examples/temperature.rs) with the pinned Rust toolchain and cached dependencies:

```sh
cargo run --locked --offline -p regen-build --example temperature
cargo test --locked --offline -p regen-build --example temperature
```

The example decodes `54 83 ff`: the tag `T`, then a signed little-endian integer. It prints `-125` followed by a newline, in hundredths of a degree Celsius. Add `-- --stdin` to the run command to supply exactly one packet. A wrong tag, short record or fourth byte must fail without a reading.

Replace `PROFILE`, `decode`, the writer and `validate_line` together. The host observes the running package, binds the descriptor and resources, and evaluates the input and output validators. Those checks establish format validity; the independent expected bytes in `exact_readings` check the signed value and byte order. The example runs trusted code in process and installs nothing.

## Decide when to register

Use `regen measure --cases` to repeat the comparison on a fixed set with explicit expectations. A refused or missing case stays in the total. The [`regen-adapter-engineering` skill](../skills/regen-adapter-engineering/SKILL.md) follows the same [MCP measurement loop](agents/mcp.md).

Once the results match the intended behavior, register a compiled provider through `OperationProvider` or a local executable with its exact path, arguments and runtime files. See [Executable adapters](agents/adapters.md) for registration, framing and conformance, and [Integrate ReGen into third-party tooling](integration.md) to embed multi-format import, export and proprietary format migration workflows inside your own application.

## Extend a family of formats

Build one reader and one writer per profile **when the profiles share a sufficient model**. With ten such formats, that means twenty boundaries instead of ninety directed converters. There are still ninety distinct forward claims to check. Use a direct conversion or refuse the route if two inputs that matter to a consumer collapse to the same intermediate value.

| Family | What must survive | A case that exposes a bad bridge |
| --- | --- | --- |
| Records | Types, order, repeated rows and units | A missing reading and a zero reading |
| Documents | Ordered content, names, attributes and references | Text before and after the same inline element |
| Requirements | Stable identity and directed links | Two tests with exchanged targets and an unchanged link count |
| Device packets | Signedness, byte order, scale and version | The same two bytes read as signed and unsigned |

For a larger catalog, keep these as separate decisions:

- **Grammar and version pin:** Pin the grammar, version, implementation, dependencies and limits. [DFDL](https://daffodil.apache.org/docs/dfdl) describes physical representations; [Kaitai Struct 0.11](https://kaitai.io/news/2025/09/07/kaitai-struct-v0.11-released.html) illustrates why generated readers and writers need separate language and version checks. Neither is a bundled ReGen engine.
- **Profile compatibility:** Match the exact input and output profiles of adjacent operations, including shape, loss policy and resource requirements. A matching file extension, shared JSON syntax or two successful parsers is insufficient. Prefer a small index of admitted edges over enumerating all paths. Require an explicit selection when several routes have different losses.
- **Execution isolation:** Keep catalog inspection separate from registration and execution. [WIT worlds](https://component-model.bytecodealliance.org/design/worlds.html) illustrate how to state imports and exports. They do not prove behavior or grant access. ReGen uses its existing compiled or explicitly registered executable provider, not a component runtime.
- **Consumer verification:** Check each new edge against a pinned independent reader and representative files. Recheck affected chains after a profile change, including the first rejected case, cancellation and retention of the last good output. Publish separate results for reading, writing, conversion and recovery.

## Related tools

| Tool | When to use it | What ReGen does differently |
| --- | --- | --- |
| [Apache Daffodil](https://daffodil.apache.org/infoset) | A DFDL schema describes how to parse and unparse a text or binary format. | ReGen selects a registered format and mode. Its typed model describes the values an adapter preserves, not a physical grammar. |
| [Eclipse Epsilon](https://eclipse.dev/epsilon/doc/etl/) | Rules transform elements between models and can look up the targets of earlier transformations. | ReGen records where a source occurrence went. For diagrams, match the source and output spans by kind and ID, not by label. |
| [Augeas](https://augeas.net/docs/lenses.html) | A lens maps configuration text to a tree and writes edits back while retaining surrounding syntax. | ReGen normally writes a new representation. Keep the original and its locations when comments or spelling matter. Normalization is not an in-place edit. |

Other useful comparisons: [Pandoc’s document tree](https://pandoc.org/filters.html) separates readers and writers as ReGen’s diagram model does; [yq](https://mikefarah.gitbook.io/yq/operators/comment-operators) represents comments explicitly; [jq](https://jqlang.org/manual/) distinguishes streams from arrays. ReGen can stream rows into one staged JSON array.
