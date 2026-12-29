# Formats, conversions and options

ReGen includes the narrower `binder` and `add-bundle` readers and the `yaml-frontmatter` and `toml-frontmatter` profiles. Check the installed build with `regen capabilities --select formats --select conversions` or `regen_capabilities` with `select`.

## Formats and their features

| Name | Feature | In the default build |
| --- | --- | --- |
| `json` | none | Yes |
| `inventory`, `packet`, `binder`, `plan`, `add-bundle`, `record`, `policy`, `test-discovery`, `assurance-case`, `examination` | `foundation` | Yes |
| `csv`, `tsv` | `csv` | Yes |
| `yaml` | `yaml` | Yes |
| `toml` | `toml` | Yes |
| `jsonl` | `jsonl` | Yes |
| `commonmark`, `asciidoc` | `markdown` | Yes |
| `rst` | `rst` | Yes |
| `html` | `html-convert` | Yes |
| `yaml-frontmatter`, `toml-frontmatter` | `frontmatter` | Yes |
| `xml` | `xml` | Yes |
| `sql-pg`, `sql-sqlite` | `sql` | Yes |
| `xhtml` | `xhtml` | Yes |
| `reqif` | `reqif` | Yes |
| `rst-needs`, `needs-json` | `rst` | Yes |
| `sysml` | `sysml` | Yes |
| `sysml-json` | `sysml-json` | Yes |
| `compose`, `quadlet`, `k8s`, `pod`, `nixos`, `ansible`, `terraform`, `puppet`, `chef`, `salt` | `workload` | Yes |

`frontmatter` selects Markdown and both metadata parsers; the default build already selects those parsers. Normalize, index, or convert a Markdown document with a `---` YAML header (`yaml-frontmatter`) or `+++` TOML header (`toml-frontmatter`): both profiles convert bidirectionally with each other and with `json`, and chain via `json` to `yaml`, `toml`, and `xml`. `xhtml` selects `xml`.

A known name this build lacks is refused with `format_feature`, exit 3, `next: {"action": "needs_feature", "feature": NAME}`. A filename never selects a format.

## Conversions

- Where `conversions[]` lists `same-profile`, use `--from` equal to `--to` or `regen normalize --format`. HTML normalization checks the serialized body against the input tree.
- In the default build, all listed formats are available. JSON/YAML, JSON/TOML, YAML/TOML, and JSON/JSON Lines each convert both ways (`FROM-to-TO-checked`, with `jsonl` for JSON Lines; the JSON side of a JSON Lines conversion is one array, not one object).
- `csv` normalizes tables and converts bidirectionally with `jsonl`, `json` (`csv-to-jsonl-checked` / `jsonl-to-csv-checked` and `csv-to-json-checked` / `json-to-csv-checked`), single-table `html` fragments (`csv-to-html-checked` / `html-to-csv-checked`), `compose` service rows (`compose-to-csv-checked` / `csv-to-compose-checked`), and `rst-needs` requirement rows (`rst-needs-to-csv-checked` / `csv-to-rst-needs-checked`). For `jsonl` or `json` to `csv`, supply ordered objects with identical names and only string values.
- Plain `rst` converts both ways with `commonmark` and `asciidoc` under `markdown` and with `html` under `html-convert`. Its JSON bridge uses the document view. Use `rst-needs` for Sphinx-Needs.
- `tsv` uses tabs between fields and keeps commas inside fields. It exchanges string records directly with `csv`, `json` and `jsonl`. Use `--via auto` for routes through CSV. Select `tsv-table-to-requirements` with `--mapping` to project TSV rows into the JSON requirements view.
- CSV, TSV and JSON Lines exchange a nonempty TOML `[[records]]` array. Use CSV for one SQL table of non-null text columns in input order. The dump reader refuses multiple tables, NULL and binary cells on the CSV route.
- `markdown` and `html-convert` convert CommonMark and AsciiDoc (`asciidoc`) bidirectionally with each other and with HTML body fragments. Raw HTML and link destinations pass through unsanitized.
- `html-convert` and `xhtml` together exchange an HTML body fragment and an XHTML document. HTML via XHTML checks `document-values`; the reverse conversion has no declared inverse. For CommonMark, AsciiDoc or RST to XML, use `--via html,xhtml`. Reverse the order on return. XML exchanges its ordered tree with JSON. XML and XHTML convert directly for an XHTML root. The XML tree is available to other writers through the JSON intermediate.
- `sql` exchanges SQL dumps in typed form (`sql-to-json-typed` / `json-typed-to-sql` and `sql-to-toml-typed` / `toml-to-sql-typed`) with JSON and TOML. Select `sql-to-json-rows` for table arrays. Convert the dump to TOML (`sql-to-toml-mapping`, the default mode to TOML) for a starter mapping, then select `json-rows-to-sql` with `--mapping` (`mapping` in MCP) to convert the plain rows to SQL. `--strict` (`strict: true`) refuses omitted dump statements.
- `reqif`, `rst`, `sysml`, and `sysml-json` convert among `reqif`, `rst-needs`, `needs-json`, `sysml`, `sysml-json`, and `json`; each row of `conversions[]` states its inverse and whether it has a rule table.
- `workload` converts all ten deployment and CM formats (`compose`, `quadlet`, `k8s`, `pod`, `nixos`, `ansible`, `terraform`, `puppet`, `chef`, `salt`) bidirectionally with one another, with `json`, `yaml`, and `toml` (`critx.workload-spec/2`), with `csv`, `jsonl`, `html`, `xhtml`, and `xml` service tables, and forward into Foundation `inventory`, `packet`, and `record`, plus deterministic `policy` (`critx-cert-policy/1`).
- The four CritX CERT profiles under `foundation` exchange with `json`, `yaml`, `toml` and `record`. Select `policy` for policy rules and `test-discovery` for suites. Both exchange flat records with CSV. Project `examination` obligations to `csv`, `rst-needs` or `inventory`. Derive `policy` from `assurance-case`, `plan`, a supported requirements profile or a deployment profile. The CLI and MCP accept `cert-policy` and `critx-cert-policy` as aliases for `policy`. Use `packet` for disclosure binders and `record` for ADD handoffs. When projecting GSN citations to `inventory` or `packet`, supply a matching inventory with `--mapping`.
- `--conversion MODE` (`conversion` on the tools) names a conversion that the two formats do not select alone, for example a requirements conversion from `json` to `json`. A mode the build does not declare between the two formats is `conversion_profile`, exit 3.
- Without `--via`, a missing direct pair returns `conversion_profile` (exit 3). Check `chains` in the capability record or measure a supplied candidate (skill `regen-adapter-engineering`).

## Options

| Option | Tool member | Commands | Values and effect |
| --- | --- | --- | --- |
| `--evidence` | `evidence` (`regen_convert`, `regen_measure`, `regen_measure_set`, `regen_trace`) | `convert`, `normalize`, `measure`, `roundtrip`, `trace` | `none` (default) delivers the product alone; `summary` adds `regen-summary.json`, counts and digests; `complete` adds `regen-evidence.zip`, the inventory, dispositions and provenance with the parser bindings of every conversion the run completed. Unset, `REGEN_EVIDENCE` chooses; the server reads it once when it starts. `--records` and `--mode` are refused on all of them with the level that replaces them |
| `--capacity` | `capacity` | all five | `bounded` admits 16 MiB a report and 256 MiB of accounted memory, `large` 64 MiB and 1 GiB. A command that names a requirements format starts `large`, every other `bounded` |
| `--conversion` | `conversion` | `convert`, `roundtrip`, `measure`, `trace` | A mode of `conversions[]`; omit for `--via` on `convert` and `--steps` on `trace`. `roundtrip` has no MCP tool. |
| `--needs-config`, `--mapping`, `--loss` | `needs_config`, `mapping`, `loss` | all five | Files a requirements conversion reads beside its input (`resources[]` of the capability record) |

`complete` requires `evidence-zip`, enabled by default. If a companion exceeds the selected capacity, follow `next`. Choose `none` only when the caller needs the artifact alone. A later rerun cannot add evidence to the original run.

`roundtrip` checks the reconstruction under the source value relation or `--relation bytes`. `--preformat native` adds `formatted.EXT` and compares against that normalized file instead of the original. If the relation fails, expect `roundtrip_relation_failed` and no new installation.

## JSON operations

Use `regen select --input input.json --pointer /records/0/number --output picked` on `examples/baseline/input.json`. `picked/result.json` contains `[9007199254740993]`, not a rounded scalar. `regen extract-text --input input.json --pointer /title --output text` writes the decoded string to `text/result.txt`, including the original CRLF. A nonstring refuses. Escape `~` as `~0` and `/` as `~1` in each pointer segment. Use `''` for the whole document.

For a new object, run `regen project --input input.json --config project.json --output packet` with the configuration beside the baseline input. Expect `number` and `enabled` in `packet/result.json`, including `false`. Use `rename`, `collect`, `order`, `index` or `resolve` with their own configurations from `examples/transformations/configs/`. Bind additional documents for `collect` and `resolve` with `--source ID=FILE`. Feed each installed result to the next operation, not a copy of the expected output.

For original half-open byte ranges, run `regen source-index --format json < input.json`. Match the source digest before using an address. The index also accepts YAML, TOML, JSON Lines, CommonMark, the two frontmatter profiles, CSV and TSV with their corresponding features.

## Specifications and tool reports

Use `regen requirement-set --format FORMAT --input FILE` with `markdown`, `reqif`, `rst-needs`, `sysml` or `sysml-json`. Supply `--mapping`, `--needs-config` and `--property` when the input needs them; `--emit report` includes undeclared scope, `--emit set` returns just the set. On `regen_requirement_set`, pass the files as `mapping`, `needs_config` and `property` artifacts and choose `emit: "set"` or `"report"` (default).

### Select a report reader

Choose one built-in reader with `regen map --format FORMAT --input REPORT` or pass `format` and a report artifact as `source` to `regen_map`. Check `regen.map` in the capability record for the readers enabled in this build.

| Report | Built-in readers |
| --- | --- |
| C, C++ and Rust verification | `ctest-xml`, `cppcheck-xml`, `clang-tidy`, `cbmc-json`, `kani-json` |
| Coverage | `lcov`, `cobertura`, `llvm-cov` |
| Compiler diagnostics, test events and component inventories | `gcc-json`, `otr`, `cyclonedx@1.6` |
| Target or simulation samples and instrumented execution traces | `telemetry-csv`, `instrumentation-jsonl` |

For CTest, check omissions as well as outcomes. For CBMC and Kani, inspect each obligation and its status. A successful import can contain failed checks.

For telemetry, match the producer’s sequence or timestamp across captures. For instrumentation, match the unique `stimulus_id` across runs. Compare `fields.data.value` and locate each original value with `fields.data.member_bytes`. A trace can report a latched fault even when the exit code is zero.

Bind analyzed files with `--source URI=FILE` or `sources: [{"uri": URI, "artifact": ARTIFACT}]`. ReGen matches diagnostic URIs literally and never opens a reported path. Without a binding, verification diagnostics retain reported coordinates. Only bound source bytes can establish source offsets. The report's `bytes` spans always refer to the report.

For Clippy JSON Lines, SARIF 2.1.0 or JUnit XML, supply a TOML mapping with `regen map --mapping MAPPING --input REPORT` or `mapping` on `regen_map`. Bind every located source, including byte-only SARIF locations, to avoid `mapping_source_missing`. For JUnit, bind the test files or set `junit_line_base = "none"` to omit positions.

For `raise_limit`, follow `next.limit` and adjust `--mapping-bytes`, `--report-bytes`, `--output-bytes`, `--rows`, `--steps` or `--work`. MCP uses underscores under `limits`, for example `limits.report_bytes`.

## Installed files

`regen convert` and `regen normalize` install, under `--output` (a directory they replace whole):

- `result.json`, `result.yaml`, `result.toml`, `result.jsonl`, `result.csv`, `result.tsv`, `result.sql`, `result.md`, `result.adoc`, `result.html`, `result.xml`, `result.xhtml`, `result.reqif`, `result.rst`, `needs.json`, `result.sysml`, `result.sysml.json`, `result.compose.yaml`, `result.container`, `result.k8s.yaml`, `result.pod.json`, `result.nixos.json`, `result.ansible.yaml`, `result.tf`, `result.pp`, `result.rb`, or `result.sls`, by the target format; `--destination FILE` names it otherwise.
- with `--evidence summary`, `regen-summary.json`; with `--evidence complete`, `regen-evidence.zip`. These two names and the five format record names (`format-inventory.json`, `format-dispositions.json`, `format-provenance.json`, `format-source-units.json`, `format-output-units.json`) are reserved at every level, in any case, as `--destination` itself and as its first directory (`usage`); a deeper directory of such a name is an ordinary path.

`regen measure` installs `regen-metrics.json` at every level; `--trace` adds `regen-trace.json`, `--explore` adds `explore.html`, and `--cases` installs `regen-metrics-set.json` with `members/ID.metrics.json`. The converted file and the format records are not installed: `regen convert` installs the file, and `--evidence complete` retains both in `regen-evidence.zip` (`regen evidence read out/regen-evidence.zip forward/result.toml`). `regen roundtrip` installs `forward.EXT`, `reconstructed.EXT` and `regen-roundtrip.json`. Both commands replace the whole output directory, including unrelated files. Argument, transformation, view and ownership refusals precede the first rename. A failure between renames is journalled: on `recovery_required`, observe with `regen recover --root ROOT --output DIR --action observe --json` before choosing a recovery action. `trace` replaces only its own companion.

## Limits of the server

The server accepts up to 256 artifacts per call, 4 MiB decoded per artifact, 8 MiB per request or result, and 64 KiB inline output. `max_result_bytes` defaults to 32 KiB, or 8 MiB for a result with `regen-evidence.zip`. An explicit smaller budget still applies to the view and encoded companion together. For `result_limit`, follow `next`: select fewer parts, raise the limit where allowed or use the CLI. `inline_limit` needs the CLI. One call runs and four can wait; `busy` means the queue is full.
