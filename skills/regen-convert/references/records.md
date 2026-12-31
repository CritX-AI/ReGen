# Records and refusals

## The conversion record (`regen.conversion/2`)

`regen_convert` returns what `regen convert` or `regen normalize` installs, as one record:

- `conversion` (the mode), `from`, `to`;
- `input`: `id`, `profile`, `media_type`, `bytes`, `sha256`;
- `output`: `id` (the file name the command installs, such as `result.toml`), `profile`, `media_type`, `bytes`, `sha256`, and `content` (UTF-8 text) or `content_base64`;
- `evidence`: `level` (`none`, `summary` or `complete`), `origin` (`explicit`, `environment` or `default`), and at `summary` or `complete` the `companion` by `id`, `media_type`, `bytes` and `sha256`.

At `summary` and `complete` the companion follows the record as a second content item, an embedded resource: `regen-summary.json` as text, `regen-evidence.zip` as base64. Its bytes are the file the command installs for the same input; `regen evidence read OUT/regen-evidence.zip PATH` prints one part, and with `--expand` a compact one in its per-unit form; `regen evidence list` names the parts. The digests are those of the files the command installs for the same bytes.

## The metrics record (`regen.transformation-metrics/2`)

Installed as `regen-metrics.json`. Members a report needs:

| Member | Holds |
| --- | --- |
| `operation`, `disposition`, `conversion` | The operation, terminal outcome and conversion mode or supplied table ID. A supplied pair without a matching conversion or table has `conversion: null`. |
| `inputs`, `output`, `evidence` | Each artifact by id, profile, length and digest; `evidence` what the caller supplied (element lists, rule tables and traces, models). The format records the numbers were read from are the run's: `--evidence complete` retains them |
| `measured` | Universe (`typed_values`), denominator source and oracle. `independent` under `denominators` does not mean an independent oracle. The oracle is `correlated` or `none`. |
| `metrics[]` | `id`, `value` and `of` (or `state`, `grade`), `unit`, `basis`, `scope`, `checked_by`; in the full record also `question`, `form`, `from`, `anchor`, `parts` |
| `caveats` | What the record does not establish |

The families: `coverage.*` (what arrived), `accounting.reconciled` (every source unit has one outcome), `loss.units`, `fidelity.*` (`value`, `type`, `structure`, `order`, `lexeme`), `roundtrip.*` and `normalize.canonical_output` (with `--inverse`), `bytes.*`, `exercise.rules` and `exercise.undeclared`, `agreement.*` (with a reference), `size.*`. The catalogue with each definition: `docs/agents/metrics.md` in the ReGen source.

The `regen.transformation-metrics/2` record omits `implementation` and `size.record_bytes`. Inspect the original complete evidence for the run's execution bindings. In run mode the producer reports coverage; in pair mode the host compares supplied artifacts by address. Pair mode does not produce forward dispositions or `loss.units`. Distinguish an absent metric from a measured zero.

## Views

`regen_model`, `regen_requirement_set`, `regen_map` and `regen_source_index` return whole records and take neither `detail` nor `select`. For tools with views:

| Command | Tool | Returns |
| --- | --- | --- |
| `--detail full` where supported | `detail: "full"` | The full record. Use identical input names as well as bytes when comparing the two. The command's installation report is separate. |
| `--detail summary` | default | `regen.view/1`: `cite` (operation, record format, digest and length, inputs by digest, build), `record` without its long parts, `omitted` (what was left out, by count), `more` (the views to ask for) |
| `--select PART` | `select: [PART]` | `regen.view/1` with `selected`: `metric:ID`, `metric:PREFIX.` and `kinds`, `rules`, `evidence` of a metrics record; `address:PREFIX`, `kind:KIND`, `ended`, `layers`, `steps`, `listing` of a trace; `table:ID` of the rule tables; `output` and `evidence` of a conversion |

A summary keeps every number with its denominator, basis, scope and checker, and every caveat.

## Refusals

A refusal is the failure document of `--json`, the same bytes on both frontends:

- `disposition` and the exit code: `invalid_input` 2, `unsupported` 3, `dependency_incomplete` 4, `limit_exceeded` 5, `cancelled` 6, `provider_error` 7;
- `diagnostics[]`: `code`, `severity`, `phase`, `message`, `spans[]` (`artifact_id`, `sha256`, `start`, `end`);
- `provider_diagnostics[]` where an adapter refused: its own diagnostics, such as `json_toml_null` with the span of the `null`;
- `metrics`, for a measurement that stopped: the record of the stop;
- `next.action`: `fix_input`, `replace_option` (with `option` and `replacement`), `supply_artifact` (with `artifact`), `select_less`, `raise_limit` (with `limit`), `use_cli` (with `command`), `needs_feature` (with `feature`), `retry_later` or `report`.
- For `map`, correct the mapping (`fix_mapping`), correct the report (`fix_report`), or raise the budget named in `next.limit` (`raise_limit`).

| Code | Meaning | Next |
| --- | --- | --- |
| `format_feature` | The format's feature is not in this build | `needs_feature` |
| `conversion_profile` | No matching direct conversion, selected mode or path | Check `chains[]` and `next.command`. For measurement only, `supply_artifact` can request a `candidate`. |
| `json_toml_null`, `json_toml_root`, `json_toml_integer`, `json_toml_float`, `toml_json_datetime`, `toml_json_nonfinite`, `yaml_json_nonfinite`, `yaml_toml_root`, `yaml_toml_null`, `yaml_toml_integer`, `yaml_toml_float`, `toml_yaml_datetime`, `toml_yaml_nonfinite`, `json_jsonl_root` | A value the target format cannot hold | `fix_input` |
| `inverse_undeclared` | `--inverse` on a conversion without an inverse | `supply_artifact`, `inverse_candidate` |
| `removed_option` | `mode` or `records` on `regen_convert`, `regen_measure`, `regen_measure_set` or `regen_trace`, removed in 2.1 | `replace_option`, with the `evidence` level that replaces it |
| `inline_limit` | Only the command does this | `use_cli` |
| `result_limit` | View and any embedded companion exceed `max_result_bytes` | Follow `next`: `select_less`, `raise_limit` or `use_cli`. A smaller view cannot shrink a ZIP. |
| `busy` | One call runs and four wait | `retry_later` |
