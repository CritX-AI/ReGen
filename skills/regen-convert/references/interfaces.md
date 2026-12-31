# Additional commands and tools

| Operation | Command | Tool |
| --- | --- | --- |
| Convert through a chain | `regen convert --from yaml --via json --to jsonl --input rows.yaml --output rows --evidence none` | `regen_convert` with `via` |
| Edit and verify bytes | `regen edit verify --trace FILE --edited FILE` | `regen_edit` |
| Select JSON | `regen select --input FILE --pointer /name --output DIR` | None: local files |
| Extract a string | `regen extract-text --input FILE --pointer /name --output DIR` | None: local files |
| Project fields | `regen project --input FILE --config CONFIG --output DIR` | None: local files |
| Evidence | `regen evidence read FILE PATH --expand` | None: local files |
| Rules | `regen rules --from FORMAT --to FORMAT` | `regen_rules` |
| Source-index | `regen source-index --format FORMAT < FILE` | `regen_source_index` |
| Model of a format | `regen model --format FORMAT` | `regen_model` |
| Requirement-set | `regen requirement-set --format markdown --input FILE` | `regen_requirement_set` |
| Read a built-in report format | `regen map --format FORMAT --input REPORT --source URI=FILE` | `regen_map` with `format`, `source` and optional `sources` |
| Apply a TOML mapping | `regen map --mapping MAPPING --input REPORT` | `regen_map` with `mapping` and `source` |
| Trace | `regen trace --steps STEPS.json` | `regen_trace` with `steps` |
| Roundtrip | `regen roundtrip --from json --via toml --input FILE --output DIR` | None: local files |
| Compare a launch | `regen workload --from pod --to nixos --input FILE --public-data --ack-projection-only --json` | `regen_workload` |
| Check startup waves | `regen workload --plan FILE --public-data --ack-projection-only --json` | `regen_workload` with `plan` |
| Measure | `regen measure --from FORMAT --to FORMAT --input FILE --output DIR --explore` | None: local files |
| Time a conversion | `regen measure --from FORMAT --to FORMAT --input FILE --output DIR --time N` | None: local files |
