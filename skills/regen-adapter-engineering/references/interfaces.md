# Additional commands and tools

| Operation | Command | Tool |
| --- | --- | --- |
| Model | `regen model --check MODEL.json --elements LIST.json --input FILE` | `regen_model` with `candidate`, `elements`, `source` |
| Rules | `regen rules --check TABLE.json --source-model FILE` | `regen_rules` with `candidate` |
| Measure | `regen measure --from A --to B --cases CASES.json --output DIR` | `regen_measure_set` |
| Trace one case | `regen trace --from A --to B --input FILE --candidate FILE` | `regen_trace` |
| Compiled-descriptor | `regen compiled-descriptor --root DIR --package FILE` | None: local files |
| Executable-identity | `regen executable-identity --root DIR --registration FILE --adapter-descriptor FILE` | None: local files |

## Select the working model

Match `mode`, `from` and `to` in `conversions[]`. Inspect `representation.model` and `representation.plain` before adding a path. The latter describes file output without evidence. It does not describe inline memory use or imply an inverse. Diagram notations belong to `regen.diagram` under `operations`, not to `conversions[]`.

Write down what the next operation must distinguish. Test two inputs differing in just one of those properties. If both would map to the same intermediate value, keep the missing distinction in the model or in a source-bound record, use a direct reader and writer, or refuse the input. Stream only if all decisions need bounded state. References between arbitrary rows can require a complete domain model or a bounded external sort.
