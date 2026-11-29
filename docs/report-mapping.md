# Import a tool report

Turn Clippy, SARIF or JUnit output into findings you can compare, with each mapped field tied to its report.

```regen-showcase
{"producer":"mapped-findings","layout":"stack"}
```

**Explore coverage** joins the Clippy findings to the report's source index by byte range. Select a field to see where it came from, or a report element to see whether the mapping takes it. The reported source locations point into a separate file, not supplied here. Both kinds of range start at zero and exclude the end byte.

Map the [example report](../examples/report-mapping/diagnostics.jsonl) and print the rule from each finding:

```sh
regen map --root examples/report-mapping --mapping clippy-jsonl.toml --input diagnostics.jsonl > findings.json
regen source-index --format jsonl < examples/report-mapping/diagnostics.jsonl > source-index.json
jq -r '.rows[].fields.rule.value' findings.json
```

```text
clippy::needless_return
clippy::needless_bool
```

The [SARIF example](../examples/report-mapping/sarif-expected.json) puts results from two tools in one record. Check suppression and result kind before treating a row as an open finding. For [JUnit](../examples/report-mapping/junit-expected.json), enable `xml`; a case without a reported location gets no invented range. The [mapping reference](agents/formats.md#mapping-a-tool-report) covers source files, line numbering, limits and what a report cannot establish.

## Next

[Import a specification](requirement-set.md): bind a requirement and its acceptance condition to the specification.
