# Import a tool report

Trace a diagnostic, measurement or runtime decision to the bytes that reported it. To check a diagnostic against the code, supply the file the tool analyzed as well as the report.

Use `regen map --format FORMAT` for a built-in reader or `--mapping FILE` for a TOML mapping. Both read existing reports offline and write `regen.mapped-report/1` to standard output. The exit code tells you whether the import succeeded. Read the rows and any completion or omission fields to assess the run.

```regen-showcase
{"producer":"mapped-findings","layout":"stack"}
```

Choose **Explore** to follow a Clippy finding into the report. The reported source location refers to a separate file, not supplied here. Byte ranges in both files use zero-based offsets and exclude the end byte.

## Map measurements and runtime decisions

Use the same report format to compare readings from an embedded target, a hardware test bench and a simulation. Match samples by the producer’s sequence number or timestamp. For instrumented runs, match decisions and outputs by stimulus ID.

```regen-diagram
{
  "format":"regen.diagram/1", "id":"report-origins", "root":"findings",
  "title":"From report bytes to findings",
  "description":"Each invocation reads one report with the selected reader.",
  "views":[{
    "id":"findings", "title":"Select a reader with regen map --format", "size":"fit",
    "description":"Follow a result back to its original record. A reported file location has a separate source binding.",
    "layout":{"kind":"data_flow",
      "lanes":[{"id":"build","label":"Build tools"},{"id":"bench","label":"Test bench"},{"id":"probe","label":"Runtime probes"},{"id":"regen","label":"ReGen"}],
      "steps":[{"id":"capture","label":"Capture"},{"id":"read","label":"Read"},{"id":"map","label":"Map"},{"id":"locate","label":"Locate"}]},
    "nodes":[
      {"id":"tools","group":"build","stage":"capture","label":"Tool reports","technical":"GCC, Cppcheck, LCOV, CBMC","data":{"kind":"component","role":"input"},"description":"Select the reader for the compiler, analyzer, coverage tool or prover that produced the file."},
      {"id":"tool-row","group":"build","stage":"read","label":"Reported finding","description":"A diagnostic can also name a line in a separate source file. Bind that file to check the location."},
      {"id":"samples","group":"bench","stage":"capture","label":"Channel readings","technical":"telemetry-csv","data":{"kind":"component","role":"input"},"description":"A quoted cell may span several physical lines."},
      {"id":"sample","group":"bench","stage":"read","label":"One sample per record","description":"Column names identify the original text values. The status sets the severity."},
      {"id":"trace","group":"probe","stage":"capture","label":"Execution trace","technical":"instrumentation-jsonl","data":{"kind":"component","role":"input"},"description":"Each stimulus ID selects one recorded decision and its outputs."},
      {"id":"decision","group":"probe","stage":"read","label":"One decision per stimulus","description":"A latched fault or nonzero exit code raises a warning."},
      {"id":"row","group":"regen","stage":"map","label":"Located findings","technical":"regen.mapped-report/1","focal":true,"description":"Read the rule, severity and message alongside the selected values."},
      {"id":"span","group":"regen","stage":"locate","label":"Original report bytes","technical":"[start, end)","data":{"kind":"component","role":"store"},"description":"Slice the original bytes at the row or field range before decoding text."}
    ],
    "edges":[
      {"id":"tool-input","from":"tools","to":"tool-row","label":"Report"},
      {"id":"bench-input","from":"samples","to":"sample","label":"CSV"},
      {"id":"probe-input","from":"trace","to":"decision","label":"JSON Lines"},
      {"id":"tool-output","from":"tool-row","to":"row","label":"Rule"},
      {"id":"bench-output","from":"sample","to":"row","label":"Values"},
      {"id":"probe-output","from":"decision","to":"row","label":"Outputs"},
      {"id":"origin","from":"row","to":"span","label":"Byte range","relation":"read"}
    ]
  }]
}
```

| `--format` | Required input | Severity |
| --- | --- | --- |
| `telemetry-csv` | At least two distinct, nonblank ASCII column names and one or more records of that width. Quoted cells can contain commas, doubled quotes and line breaks. | A `status` of `fault`, `fail` or `error` gives `error`. Both `warn` and `degraded` give `warning`. |
| `instrumentation-jsonl` | One JSON object per nonblank line with a unique `stimulus_id` and a `decision`, both nonblank strings. | A true `fault_latched` or a nonzero `exit_code` gives `warning`. |

Both readers default to `info` in `fields.severity.value`, which corresponds to SARIF level `note`. Read `result.message.text` for a summary and `fields.data.value` for the complete record. The `report` entry in `sources` identifies the input by length and SHA-256. A malformed record prevents the entire import.

### Locate a sample and its recorded decision

Save these bench readings as `bench.csv`. The first sample records the measured speed before the drive stops.

```csv
seq,subsystem,channel,value,unit,status
007,drive,speed,1500,rpm,ok
008,drive,speed,0,rpm,fault
```

Save the corresponding probe record as `run.jsonl`. Here the bench and probe both use the same sequence identifier.

```json
{"stimulus_id":"008","decision":"stop","outputs":{"speed":0},"final_state":"safe","fault_latched":true,"exit_code":0,"elapsed_us":42,"probe_events":3}
```

```sh
regen map --format telemetry-csv --input bench.csv > samples.json
regen map --format instrumentation-jsonl --input run.jsonl > decisions.json
jq '.rows[] | select(.fields.data.value.seq == "008") | .fields.data.member_bytes["/value"]' samples.json
jq '.rows[] | select(.result.ruleId == "008") | .fields.data.value' decisions.json
```

The sample has rule `drive:speed` and a one-based `fields.row_index.value` of `2`. The producer’s `seq` remains the string `008`. The trace warns about the latched fault even though the program exited successfully. Compare the recorded outputs and final states across runs before concluding that the implementations agree.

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

## Import C, C++ and Rust verification results

Choose the reader for the report your build already produces. The default build includes all five readers. Use `regen map --help` to list the format names and `regen capabilities` to check availability under `regen.map` in a custom build.

| `--format` | Input | What to inspect |
| --- | --- | --- |
| `ctest-xml` | CTest dashboard `Test.xml` | Each JUnit `case` gives the name and outcome. `notrun` maps to `skipped`. The original status stays in `fields.ctest_status`. |
| `cppcheck-xml` | Cppcheck XML v2 | Each error yields one SARIF result with the rule ID, message and reported locations. `fields.severity` retains the Cppcheck severity. |
| `clang-tidy` | Exported YAML fixes or `file:line:column: warning: message [check-name]` diagnostics | The check name becomes the rule ID. The location carries the reported byte offset or line and column. ReGen leaves fixes unapplied. |
| `cbmc-json` | CBMC JSON object or event array | Inspect the properties in `result` or `properties` and the overall `cProverStatus`. A failed prover adds an error row. |
| `kani-json` | Kani JSON harness results or terse text summaries | Inspect each harness, property, cover check and verification verdict. An unreachable cover target produces an error row. |

For CTest, `completed_subjects` includes tests that ran and failed. Skipped tests and entries in `TestList` without a result appear in `omissions`. A run with omissions or no executed tests has `completion.value` set to false.

For CBMC and Kani, read `fields.obligation.value` alongside `fields.status.value`; a failed `unwinding-assertion` identifies an insufficient loop bound, while an unmet `cover` check identifies a target the run did not reach. Failures produce errors and unknown results produce warnings; both withhold completion even if the producer reports success, and a missing CBMC prover status also leaves completion false.

### Bind the source file

The diagnostic readers retain the reported coordinates even without source bytes. Supply `--source URI=FILE` to resolve those coordinates against a specific file. ReGen matches the URI literally, checks the range and records the file length and SHA-256. A Cppcheck location with a `sha256` attribute must match the supplied bytes.

```sh
regen map --format cppcheck-xml --input cppcheck.xml --source count.c=count.c
regen map --format clang-tidy --input fixes.yaml --source src/main.cpp=src/main.cpp
regen map --format cbmc-json --input cbmc.json > checks.json
jq '.rows[] | select(.fields.obligation.value == "unwinding-assertion")' checks.json
```

In [MCP](agents/mcp.md), pass `format` and a `source` artifact to `regen_map`. Use `sources` for the analyzed files. ReGen only reads the bytes you supply or explicitly bind.

## Built-in coverage, compiler, test-event, and SBOM readers

| `--format` | Input and result |
| --- | --- |
| `lcov`, `cobertura`, `llvm-cov` | Read LCOV `.info`, Cobertura XML or `llvm-cov export` JSON. Add `--output-format critx.coverage-report/1` for a digest-bound summary that CritX CERT can examine offline. |
| `gcc-json` | Read compiler messages, options and reported coordinates. Bind the source file to resolve byte ranges. |
| `otr` | Check Open Test Reporting event IDs, parent relationships and event closure. Aborted and skipped tests retain separate outcomes. |
| `cyclonedx@1.6` | Read CycloneDX 1.5 or 1.6 JSON, including nested components, dependency references and composition claims. |

```sh
regen map --root . --format lcov --input coverage.info \
  --source src/lib.rs=src/lib.rs --output-format critx.coverage-report/1
```

For GCC diagnostics, bind the original file with `--source URI=FILE`. ReGen uses `byte-column` when present. Display columns can differ after a tab or a multibyte character. An invalid `finish` refuses the import. Without the file, the coordinates remain unbound and cannot establish a source byte range.

For CycloneDX, ReGen validates component hashes against the declared algorithm's digest length and hexadecimal syntax, checks package URL (PURL) syntax and follows nested `components`. A valid hash field alone cannot establish that the component bytes match. If `compositions` is absent, completeness is unknown. Require an explicit aggregate claim before treating an inventory as complete.

For SARIF 2.1.0 (`--mapping sarif.toml`), ReGen also checks `invocations[].executionSuccessful == false` and emits an explicit `sarif.invocation.failed` error row so an aborted analyzer run cannot appear clean.

See the [mapping reference](agents/formats.md#mapping-a-tool-report) for source bindings, line numbering, and limits, and [Evidence and authority](agents/evidence.md) for what a mapped report establishes.
