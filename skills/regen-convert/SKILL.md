---
name: regen-convert
description: Converts and normalizes documents, reshapes JSON, imports requirements, maps tool reports and traces values across ReGen conversions. Use for "convert JSON to TOML", "measure what changed", "trace a requirement", "map this SARIF report", "extract this field".
license: Apache-2.0
---

# ReGen convert

Use `convert` across formats, `normalize` within one, `measure` for counts and `trace` to follow a value.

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

Check `regen capabilities` for the [40 default profiles](references/options.md) and their pairs. For `needs_feature`, report `next.feature`. For `conversion_profile`, check `chains` before requesting a candidate. Keep inputs outside the output directory. On `recovery_required`, run `regen recover --root ROOT --output DIR --action observe --json`.

## Choose the operation

- Match `from`, `to` and `mode` in `conversions[]`. Check normalization separately. For a checked TOML projection, use `roundtrip --from toml --via json --relation toml-values` and read `forward.json`.
- Use [JSON operations](references/options.md) to reshape values and `source-index` to locate bytes. Check undeclared scope in `requirement-set` before extraction.
- Use `record` for Foundation JSON, `regen workload` for deployment reviews and `cert-policy`, `test-discovery`, `assurance-case` or `examination` for CERT artifacts.
- Splice spans with `regen edit` or `regen_edit`. Mark private edits with `--pii`, keep `--openings` outside public output and restore bytes with `regen edit --reverse`.

## Map a report

Select `regen map --format FORMAT --input REPORT` or pass `format` and `source` to `regen_map`. Verification readers include `ctest-xml`, `cppcheck-xml`, `clang-tidy`, `cbmc-json` and `kani-json`. Other readers include `lcov`, `cobertura`, `llvm-cov`, `gcc-json`, `otr`, `cyclonedx@1.6`, `telemetry-csv` and `instrumentation-jsonl`. Use `--mapping` for Clippy, SARIF or JUnit.

Diagnostic coordinates resolve only against files bound with `--source URI=FILE` or `sources`. Never open report URIs as paths.

## Read the result

For [chains](references/chain.md), set `--evidence none` and choose `--via json` or `--via auto`. A YAML sequence can reach JSON Lines via JSON. A mapping cannot. Trace links with `trace --steps`. Check [format options](references/options.md) and select loss explicitly.

Check the installed file. `none` writes the product alone, `summary` adds counts and digests, and `complete` retains stage records in `regen-evidence.zip`. Report paths, relation, population, exclusions, unknowns and the first failing step. See [records](references/records.md) and [examples](examples/worked.md).

## Related skills

- `regen-adapter-engineering`: measure an external candidate. https://github.com/CritX-AI/ReGen
- `regen-transformation-verification`: check independent expectations. https://github.com/CritX-AI/ReGen
- `regen-diagrams`: exchange and render diagrams. https://github.com/CritX-AI/ReGen
