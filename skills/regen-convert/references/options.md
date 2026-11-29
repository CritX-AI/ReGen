# Formats, conversions and options

The capability record of the build in use is the list that counts: `regen capabilities --select formats --select conversions`, or `regen_capabilities` with `select`. This page says what the names mean.

## Formats and their features

| Name | Feature | In the default build |
| --- | --- | --- |
| `json` | none | Yes |
| `csv` | `csv` | No |
| `yaml` | `yaml` | Yes |
| `toml` | `toml` | Yes |
| `jsonl` | `jsonl` | Yes |
| `commonmark` | `markdown` | Yes |
| `html` | `html-convert` | No |
| `yaml-frontmatter`, `toml-frontmatter` | `frontmatter` | Yes |
| `xml` | `xml` | No |
| `xhtml` | `xhtml` | No |
| `reqif` | `reqif` | No |
| `rst`, `rst-needs`, `needs-json` | `rst` | No |
| `sysml` | `sysml` | No |
| `sysml-json` | `sysml-json` | No |

`frontmatter` selects Markdown and both metadata parsers; the default build already selects those parsers. `xhtml` selects `xml`.

A known name this build lacks is refused with `format_feature`, exit 3, `next: {"action": "needs_feature", "feature": NAME}`. A filename never selects a format.

## Conversions

- `--from` equal to `--to` (or `regen normalize --format`) is `same-profile`: the format's writer rewrites the document.
- In the default build, JSON/YAML, JSON/TOML, YAML/TOML and JSON/JSON Lines each convert both ways. Modes are `FROM-to-TO-checked`, with `jsonl` for JSON Lines. The JSON side of a JSON Lines conversion is one array, not one object.
- The `csv` feature normalizes tables and converts them to `jsonl` or `json`. For `jsonl` to `csv`, supply ordered objects with identical names and only string values.
- With `html-convert`, convert CommonMark to HTML or a representable HTML body fragment to Markdown. Raw HTML and link destinations pass through unsanitized.
- XML exchanges its ordered tree with JSON. XML and XHTML convert directly for an XHTML root. These pairs have no mapping to Markdown, reStructuredText, TOML or YAML.
- The requirements features add conversions among `reqif`, `rst-needs`, `needs-json`, `sysml`, `sysml-json` and `json`; each row of `conversions[]` says its inverse and whether it has a rule table.
- `--conversion MODE` (`conversion` on the tools) names a conversion that the two formats do not select alone, for example a requirements conversion from `json` to `json`. A mode the build does not declare between the two formats is `conversion_profile`, exit 3.
- Any other pair is `conversion_profile`, exit 3, `next: {"action": "supply_artifact", "artifact": "candidate"}`: measure a candidate written outside ReGen instead (skill `regen-adapter-engineering`).

## Options

| Option | Tool member | Commands | Values and effect |
| --- | --- | --- | --- |
| `--records` | `records` | `convert`, `normalize`, `roundtrip`, `measure`, `trace` | `auto` (default) writes the dispositions and the provenance per unit for a source of at most 131,072 bytes (`records.per_unit_source_bytes`) and in the compact form above it; `compact` writes the compact form at any size and also installs `format-source-units.json` and `format-output-units.json`. CommonMark and the front-matter formats write per unit at any size and refuse `compact` with `compact_records` |
| `--mode` | `mode` (`regen_convert`) | `convert`, `normalize`, `roundtrip` | `full` (default); `quick` writes the output and `format-inventory.json` without per-unit records. The server runs `full` and refuses `quick` with `mode_served` and `next.command` |
| `--capacity` | `capacity` | all five | `bounded` admits 16 MiB a report and 256 MiB of accounted memory, `large` 64 MiB and 1 GiB. A command that names a requirements format starts `large`, every other `bounded` |
| `--conversion` | `conversion` | `convert`, `measure`, `trace` | A mode of `conversions[]`; see above |
| `--needs-config`, `--mapping`, `--loss` | `needs_config`, `mapping`, `loss` | all five | Files a requirements conversion reads beside its input (`resources[]` of the capability record) |

A run whose records exceed its capacity is refused with `limit_exceeded`. Its message names `--records compact` first and `--mode quick` second; `next` names the first that applies, with its command.

## Specifications and tool reports

Use `regen requirement-set --format FORMAT --input FILE` with `markdown`, `reqif`, `rst-needs`, `sysml` or `sysml-json`. Supply `--mapping`, `--needs-config` and `--property` when the input needs them; `--emit report` includes undeclared scope, `--emit set` returns just the set. On `regen_requirement_set`, pass the files as `mapping`, `needs_config` and `property` artifacts and choose `emit: "set"` or `"report"` (default).

Use `regen map --mapping MAPPING --input REPORT` for Clippy JSON Lines or SARIF 2.1.0. Bind each located file with `--source URI=PATH` (`sources: [{"uri": URI, "artifact": ARTIFACT}]` on `regen_map`), including byte-only SARIF locations; a missing binding is `mapping_source_missing`. For JUnit enable `xml` and bind the test files, or set `junit_line_base = "none"` in the mapping to omit positions. A `raise_limit` refusal names the budget in `next.limit`: `--mapping-bytes`, `--report-bytes`, `--output-bytes`, `--rows`, `--steps` or `--work` (`limits` on the tool). Tool limit names use underscores, for example `limits.report_bytes`.

## Installed files

`regen convert` and `regen normalize` install, under `--output` (a directory they replace whole):

- `result.json`, `result.yaml`, `result.toml`, `result.jsonl`, `result.csv`, `result.md`, `result.html`, `result.xml`, `result.xhtml`, `result.reqif`, `result.rst`, `needs.json`, `result.sysml` or `result.sysml.json`, by the target format; `--destination FILE` names it otherwise.
- `format-inventory.json`, `format-dispositions.json`, `format-provenance.json`; with compact records also `format-source-units.json` and `format-output-units.json`. These five names are reserved: `--destination` may not take one (`usage`).

`regen measure` installs the same, and `regen-metrics.json`; `--inverse` adds `inverse/`, `--trace` adds `regen-trace.json`, `--explore` adds `explore.html`. A refusal installs nothing and leaves an earlier output unchanged.

## Limits of the server

From `limits` of the capability record: an artifact at most 4 MiB decoded (`artifact_bytes`), a request and a result at most 8 MiB, 256 artifacts a call, a result at most `max_result_bytes` (default 32 KiB), an output inline at most 64 KiB (`inline_bytes`), one call running and four waiting. Over a limit the refusal says which: `artifact_limit`, `result_limit` (with the size and `next`), `inline_limit`, `busy`. For a result over `max_result_bytes`, follow `next`: `select_less` on tools with views; `raise_limit` on `regen_model`, `regen_map`, `regen_requirement_set` and `regen_source_index`; `use_cli` at the maximum on those four tools.
