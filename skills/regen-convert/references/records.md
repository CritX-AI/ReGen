# Records and refusals

## The conversion record (`regen.conversion/1`)

`regen_convert` returns what `regen convert` or `regen normalize` installs, as one record:

- `conversion` (the mode), `from`, `to`;
- `input`: `id`, `profile`, `media_type`, `bytes`, `sha256`;
- `output`: `id` (the file name the command installs, such as `result.toml`), `profile`, `media_type`, `bytes`, `sha256`, and `content` (UTF-8 text) or `content_base64`;
- `records`: `inventory`, `dispositions`, `provenance`, and for a compact run `source_units` and `output_units`, each with `id`, `bytes`, `sha256`. The full record adds each file as `record`; `select` returns one part.

The digests are those of the files the command installs for the same bytes.

## The metrics record (`regen.transformation-metrics/1`)

Installed as `regen-metrics.json`. Members a report needs:

| Member | Holds |
| --- | --- |
| `disposition`, `conversion`, `implementation` | Whether the run completed; the mode; the adapter and its package digest, `null` for a supplied candidate |
| `inputs`, `output`, `evidence` | Each artifact by id, profile, length and digest; `evidence` the format records the numbers were read from |
| `measured` | The universe counted (`typed_values`), whether the denominators are independent or supplied, the oracle (`none` unless a reference was given) |
| `metrics[]` | `id`, `value` and `of` (or `state`, `grade`), `unit`, `basis`, `scope`, `checked_by`; in the full record also `question`, `form`, `from`, `anchor`, `parts` |
| `caveats` | What the record does not establish |

The families: `coverage.*` (what arrived), `accounting.reconciled` (every source unit has one outcome), `loss.units`, `fidelity.*` (`value`, `type`, `structure`, `order`, `lexeme`), `roundtrip.*` and `normalize.canonical_output` (with `--inverse`), `bytes.*`, `exercise.rules` and `exercise.undeclared`, `agreement.*` (with a reference), `size.*`. The catalogue with each definition: `docs/agents/metrics.md` in the ReGen source.

`size.record_bytes` counts the retained records, one part a record: three for a per-unit run, five for a compact run.

## Views

`regen_model`, `regen_requirement_set`, `regen_map` and `regen_source_index` return whole records and take neither `detail` nor `select`. For tools with views:

| Command | Tool | Returns |
| --- | --- | --- |
| default | `detail: "full"` | The record, byte for byte |
| `--detail summary` | default | `regen.view/1`: `cite` (operation, record format, digest and length, inputs by digest, build), `record` without its long parts, `omitted` (what was left out, by count), `more` (the views to ask for) |
| `--select PART` | `select: [PART]` | `regen.view/1` with `selected`: `metric:ID`, `metric:PREFIX.` and `kinds`, `rules`, `evidence` of a metrics record; `address:PREFIX`, `kind:KIND`, `ended`, `layers`, `steps`, `listing` of a trace; `table:ID` of the rule tables; `output` and each record of a conversion |

A summary keeps every number with its denominator, basis, scope and checker, and every caveat.

## Refusals

A refusal is the failure document of `--json`, the same bytes on both frontends:

- `disposition` and the exit code: `invalid_input` 2, `unsupported` 3, `dependency_incomplete` 4, `limit_exceeded` 5, `cancelled` 6, `provider_error` 7;
- `diagnostics[]`: `code`, `severity`, `phase`, `message`, `spans[]` (`artifact_id`, `sha256`, `start`, `end`);
- `provider_diagnostics[]` where an adapter refused: its own diagnostics, such as `json_toml_null` with the span of the `null`;
- `metrics`, for a measurement that stopped: the record of the stop;
- `next.action`: `fix_input`, `supply_artifact` (with `artifact`), `select_less`, `raise_limit` (with `limit`), `use_cli` (with `command`), `needs_feature` (with `feature`), `retry_later` or `report`.
- For `map`, correct the mapping (`fix_mapping`), correct the report (`fix_report`), or raise the budget named in `next.limit` (`raise_limit`).

| Code | Meaning | Next |
| --- | --- | --- |
| `format_feature` | The format's feature is not in this build | `needs_feature` |
| `conversion_profile` | No conversion between the two formats | `supply_artifact`, `candidate` |
| `json_toml_null`, `json_toml_root`, `json_toml_integer`, `json_toml_float`, `toml_json_datetime`, `toml_json_nonfinite`, `yaml_json_nonfinite`, `yaml_toml_root`, `yaml_toml_null`, `yaml_toml_integer`, `yaml_toml_float`, `toml_yaml_datetime`, `toml_yaml_nonfinite`, `json_jsonl_root` | A value the target format cannot hold | `fix_input` |
| `inverse_undeclared` | `--inverse` on a conversion without an inverse | `supply_artifact`, `inverse_candidate` |
| `mode_served`, `inline_limit` | Only the command does this | `use_cli` |
| `result_limit` | The result exceeds `max_result_bytes` | For a result over `max_result_bytes`, follow `next`: `select_less` on tools with views; `raise_limit` on `regen_model`, `regen_map`, `regen_requirement_set` and `regen_source_index`; `use_cli` at the maximum on those four tools. |
| `busy` | One call runs and four wait | `retry_later` |
