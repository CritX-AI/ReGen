---
name: regen-convert
description: Converts and normalizes documents, reshapes JSON, imports requirements, maps tool reports and traces values across ReGen conversions. Use for "convert JSON to TOML", "measure what changed", "trace a requirement", "map this SARIF report", "extract this field".
license: Apache-2.0
---

# ReGen convert

Convert one file with `regen convert`. Use `normalize` for the same format, `measure` for counts and `trace` to follow a value.

## Interfaces

| Operation | Command | Tool |
| --- | --- | --- |
| Capabilities | `regen capabilities` | `regen_capabilities` |
| Convert a document | `regen convert --from FORMAT --to FORMAT --input FILE --output DIR` | `regen_convert` |
| Normalize a document | `regen normalize --format FORMAT --input FILE --output DIR` | `regen_convert` with `to` equal to `from` |
| Convert through a chain | `regen convert --from yaml --via json --to jsonl --input rows.yaml --output rows --evidence none` | `regen_convert` with `via` |
| Select JSON | `regen select --input FILE --pointer /name --output DIR` | None: local files |
| Extract a string | `regen extract-text --input FILE --pointer /name --output DIR` | None: local files |
| Project fields | `regen project --input FILE --config CONFIG --output DIR` | None: local files |
| Evidence | `regen evidence read FILE PATH --expand` | None: local files |
| Rules | `regen rules --from FORMAT --to FORMAT` | `regen_rules` |
| Source-index | `regen source-index --format FORMAT < FILE` | `regen_source_index` |
| Model of a format | `regen model --format FORMAT` | `regen_model` |
| Measure one conversion | `regen measure --from FORMAT --to FORMAT --input FILE --output DIR` | `regen_measure` |
| Trace | `regen trace --from FORMAT --to FORMAT --input FILE` | `regen_trace` |
| Requirement-set | `regen requirement-set --format markdown --input FILE` | `regen_requirement_set` |
| Map | `regen map --mapping MAPPING --input REPORT` | `regen_map` |
| Trace | `regen trace --steps STEPS.json` | `regen_trace` with `steps` |
| Roundtrip | `regen roundtrip --from json --via toml --input FILE --output DIR` | None: local files |
| Measure | `regen measure --from FORMAT --to FORMAT --input FILE --output DIR --explore` | None: local files |
| Time a conversion | `regen measure --from FORMAT --to FORMAT --input FILE --output DIR --time N` | None: local files |

Use the tool when the session offers it and either the server has a root or the bytes are small enough to supply exactly: at most 8 KiB of text a model retypes. Otherwise run the command by the path the workspace selects. Both return the same record. A file that will be bound as evidence is written by a command, never retyped by a model. Expect the command when the output exceeds 64 KiB or the record exceeds `max_result_bytes`.

## Fail closed

Check `regen capabilities` first. For `needs_feature`, report `next.feature`; for `conversion_profile`, check `chains` before requesting an external candidate. Keep inputs outside the dedicated output directory. On `recovery_required`, observe with `regen recover --root ROOT --output DIR --action observe --json`.

## Choose the operation

- To change format, match `from`, `to` and `mode` in `conversions[]`. For a same-format rewrite, check that the profile has a normalizer. For Mermaid, PlantUML, GSN or a native figure, use `regen-diagrams`, not `convert`.
- To install JSON checked against its TOML source, run `roundtrip --from toml --via json --relation toml-values` and use `forward.json`. This checks one projection and does not declare a general inverse.
- To keep JSON but select, reshape or join values, use the [JSON operations](references/options.md). To locate original bytes, use `source-index`. An address is not a byte offset.
- To import a specification, inspect the `requirement-set` report's undeclared scope before requesting just the set. For SARIF, Clippy or JUnit, bind a mapping and the exact analyzed sources with `map`. Never open a report URI as a path.

## Reading a result

Use `--via json` (`via: "json"`) for a JSON intermediate or `--via auto` to choose an advertised route. Set `--evidence none` explicitly for these [chains](references/chain.md). A YAML sequence can become JSON Lines, but a mapping cannot take that path. Use `trace --steps` separately for element links.

Use the [format options](references/options.md) for mappings, ReqIF, Sphinx-Needs and SysML v2. Select loss explicitly. Check the installed file before comparing counts. `none` writes the product alone; `summary` adds counts and digests; `complete` retains stage records in `regen-evidence.zip`. A trace prints to stdout.

## Report

Give the paths, selected relation, measured population, exclusions and unknowns. Name the first failing step of a [chain](references/chain.md). See [records](references/records.md) and [examples](examples/worked.md).

## Related skills

- `regen-adapter-engineering`: a conversion this build lacks, written outside ReGen and measured as a candidate. https://github.com/CritX-AI/ReGen
- `regen-transformation-verification`: compare the result against independent expectations. https://github.com/CritX-AI/ReGen
- `regen-diagrams`: import, export and render diagram sources. https://github.com/CritX-AI/ReGen
