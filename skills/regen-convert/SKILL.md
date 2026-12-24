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
| Measure one conversion | `regen measure --from FORMAT --to FORMAT --input FILE --output DIR` | `regen_measure` |
| Trace | `regen trace --from FORMAT --to FORMAT --input FILE` | `regen_trace` |

See [additional commands and tools](references/interfaces.md).

Use the tool when the session offers it and either the server has a root or the bytes are small enough to supply exactly: at most 8 KiB of text a model retypes. Otherwise run the command by the path the workspace selects. Both return the same record. A file that will be bound as evidence is written by a command, never retyped by a model. Expect the command when the output exceeds 64 KiB or the record exceeds `max_result_bytes`.

## Fail closed

Check `regen capabilities` first. For `needs_feature`, report `next.feature`; for `conversion_profile`, check `chains` before requesting an external candidate. Keep inputs outside the dedicated output directory. On `recovery_required`, observe with `regen recover --root ROOT --output DIR --action observe --json`.

For the [36 default profiles](references/options.md), check the advertised pairs. Use `record` for Foundation JSON and `regen workload` for deployment reviews. Use `regen edit` or `regen_edit` to splice spans. Tag private changes with `--pii`, keep `--openings` outside public output, and use `regen edit --reverse` for exact bytes.

## Choose the operation

- Match `from`, `to` and `mode` in `conversions[]`. Check normalization support separately. Use `regen-diagrams` for diagram notations.
- For a checked TOML projection, run `roundtrip --from toml --via json --relation toml-values` and use `forward.json`.
- Use [JSON operations](references/options.md) to select, reshape or join values. Use `source-index` to locate bytes.
- Inspect undeclared scope in `requirement-set` before extracting the set. For SARIF, Clippy or JUnit, bind a mapping and exact analyzed sources with `map`. Never open report URIs as paths.

## Reading a result

Use `--via json` (`via: "json"`) for a JSON intermediate or `--via auto` to choose an advertised route. Set `--evidence none` explicitly for these [chains](references/chain.md). A YAML sequence can become JSON Lines, but a mapping cannot take that path. Use `trace --steps` separately for element links.

Use the [format options](references/options.md) for mappings, ReqIF, Sphinx-Needs and SysML v2. Select loss explicitly. Check the installed file before comparing counts. `none` writes the product alone; `summary` adds counts and digests; `complete` retains stage records in `regen-evidence.zip`. A trace prints to stdout.

## Report

Give the paths, selected relation, measured population, exclusions and unknowns. Name the first failing step of a [chain](references/chain.md). See [records](references/records.md) and [examples](examples/worked.md).

## Related skills

- `regen-adapter-engineering`: a conversion this build lacks, written outside ReGen and measured as a candidate. https://github.com/CritX-AI/ReGen
- `regen-transformation-verification`: compare the result against independent expectations. https://github.com/CritX-AI/ReGen
- `regen-diagrams`: import, export and render diagram sources. https://github.com/CritX-AI/ReGen
