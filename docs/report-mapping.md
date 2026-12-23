# Import a tool report

Trace a diagnostic back to the bytes that reported it. To check the code it refers to, supply the source file the tool analyzed as well as the report.

```regen-showcase
{"producer":"mapped-findings","layout":"stack"}
```

Choose **Explore** to follow a Clippy finding into the report. The reported source location refers to a separate file, not supplied here. Byte ranges in both files use zero-based offsets and exclude the end byte.

## Trace a Clippy rule to the report

From a ReGen checkout, map the [example report](../examples/report-mapping/diagnostics.jsonl), index the original JSON Lines and print the rule from each finding:

```sh
regen map --root examples/report-mapping --mapping clippy-jsonl.toml --input diagnostics.jsonl > findings.json
regen source-index --format jsonl < examples/report-mapping/diagnostics.jsonl > source-index.json
jq -r '.rows[].fields.rule.value' findings.json
```

```text
clippy::needless_return
clippy::needless_bool
```

Use the rule field’s span in `findings.json` to locate the corresponding JSON value in `source-index.json`. Both records describe `diagnostics.jsonl`. To locate the finding in the analyzed code, bind that file with `--source` as in the next example.

## Map cppcheck findings

A [SARIF report](../examples/report-mapping/sarif-expected.json) can combine results from several tools. Check the tool, suppression and result kind before treating a row as an open finding.

From the repository root, copy the example to a fresh directory. Capture SARIF with cppcheck 2.18.0, then bind the source it analyzed:

```sh
work=$(mktemp -d)
cp examples/report-mapping/count.c examples/report-mapping/sarif.toml "$work/"
cd "$work"
cppcheck --std=c11 --enable=style --quiet --output-format=sarif --output-file=count.sarif count.c
regen map --root . --mapping sarif.toml --input count.sarif --source count.c=count.c
```

To use the [captured report](../examples/report-mapping/count.sarif) instead, copy it beside `count.c` and run only `regen map`. If `mapping_source_missing` names `count.c`, supply `--source count.c=PATH` with the analyzed file under the root. Repeat `--source` for each referenced URI.

The [mapped output](../examples/report-mapping/count-expected.json) on stdout has three rows, with rule IDs `unreadVariable` and `unusedVariable`, levels, messages and source locations. Equal start and end columns mark a point, not the extent of the variable name.

cppcheck’s SARIF output omits findings without a call stack and maps XML severity `style` to `warning`; see [Evidence and authority](agents/evidence.md) for interpretation boundaries.

## Read a test outcome

For [JUnit](../examples/report-mapping/junit-expected.json) (supported in the default build via `xml`), read `rows[].case.outcome`. Each direct `failure`, `error`, or `skipped` child produces its own row and field span; a case without a reported location keeps no invented range.

A missing outcome alone is not a pass. The [shipped mapping](../examples/report-mapping/junit.toml) sets `junit_implicit_pass = "passed"` and infers a pass only when:

- The only children, if any, are `properties`, `system-out` or `system-err`.
- `status` is absent or `run`, and `result` is absent or `completed`.
- If present, `disabled` and `skipped` are `false` or `0`, and `executed` and `enabled` are `true` or `1`. A missing execution cannot earn credit through an empty case.

For an inferred pass, `case.outcome_basis` names the convention and `row.bytes` covers the case. There is no `fields.outcome` span. If inference fails, `row.ambiguous_outcome_at` identifies the ambiguity. Omit the key to preserve earlier records.

See the [mapping reference](agents/formats.md#mapping-a-tool-report) for source bindings, line numbering, and limits, and [Evidence and authority](agents/evidence.md) for what a mapped report establishes.
