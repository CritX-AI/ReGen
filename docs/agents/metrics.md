<!-- SPDX-License-Identifier: Apache-2.0 -->
# Transformation metrics

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Getting started: installing ReGen](../start.md).

To find what a conversion lost, compare coverage with fidelity. A value can reach the target and still change type, spelling or location. Check the format model and conversion rules before interpreting the counts.

Treat *observed* results as examples for the named inputs. To compare builds, keep the input bytes, selected features and comparison relation fixed. The [run record](run-record.md) identifies the executable and the evidence it retained.

## Reading a metric

Report each metric with its three declarations. For a share, include the denominator; for a verdict or grade, name the relation.

| Member | Values | Says |
| --- | --- | --- |
| `basis` | `observation`, `table`, `specification` | The kind of statement: about the bound inputs; read from the adapter's rule table; read from a declared inventory of one specification revision |
| `scope` | `input`, `set`, `adapter`, `format` | What it speaks about. An observation on samples has scope `input` or `set` |
| `checked_by` | `host`, `comparator`, `producer`, `declared` | Who produced the number: the measuring host recomputed it from bytes; a selected relation was evaluated; the adapter's own disposition records, taken as recorded; a table or inventory |

| `form` | Value members |
| --- | --- |
| `share` | `value`, `of`, `unit`; a zero denominator carries `state: not_applicable` |
| `count` | `value`, `unit` |
| `verdict` | `state`: `pass`, `fail`, `unknown`, `unsupported`, `not_run`, `not_applicable`; `unsupported` carries a `reason` |
| `grade` | `grade`: `bytes`, `values`, `none` |

- Further members: `id`, `question` (`quality`, `effectivity`, `efficiency`), `relation`, `from` (the records and bytes the number was computed from), `anchor` (`step`, `adapter`, `layers`, `rule`, `kind`, `group`), `reason`, and up to 64 `parts` (`key`, `value`, `of`, `state`, `rule`, `note`). The value above a shortened breakdown stays exact.
- The catalogue has 45 IDs. Each metric answers one question; the records hold no composite score, index or weighted sum.
- Two runs on one input installed byte-identical `regen-metrics.json` files (*observed*). Timing depends on the environment and appears only in `regen-timing.json`, which `--time` installs beside the record.
- For record scope and authority boundaries, see [Evidence and authority](evidence.md) and [what a metric establishes](#what-a-metric-establishes).

In the build with `--features xml`, the [namespaced note](../../examples/transformations/inputs/note.xml) gave these *observed* counts: it carries 27 of 27 typed values to JSON, including the document type, namespace declaration, comment and processing instruction. The reverse carries 24 of 64 JSON units to XML. The other 40 are named exclusions: the exchange tree has wrappers, arrays and keys, and the XML normal form omits the comment and instruction.

## Commands

Use `rules` to inspect conversion decisions, `model` to inspect kinds and `measure` to count outcomes. `regen --help-expert` lists all three. `--detail summary` and `--select PART` print a view of a record. [`regen trace`](cli.md#measure-rules-and-model) prints the element trace without installing it. For the matching tools, see [Commands, MCP tools and skills](interfaces.md).

The ordinary evaluator, registry, installer, [path and replacement rules](cli.md#roots-paths-and-output-replacement) and [exit codes](cli.md#exit-codes) apply. Run the examples from the [example library](../../examples/transformations/README.md): `inputs/…` is `examples/transformations/inputs/…`.

### rules

```text
regen rules [--from FORMAT --to FORMAT]
    [--check TABLE.json [--source-model FILE] [--target-model FILE] [--root DIR]]
```

```sh
regen rules --from json --to toml
regen rules --check table.json --source-model model.json
```

Prints one JSON document, `regen.rule-tables/1`, on stdout and installs nothing; exit 0.

- No option: every rule table this build holds (*observed* in the default build: the `same-profile` tables for JSON, YAML, TOML and JSON Lines and the eight checked data conversions; additional tables depend on the enabled features) and `without_table[]`, the checked conversions that run without one.
- `--from FORMAT --to FORMAT`: one conversion; both or neither (`usage`, exit 2). A conversion without a table: `rule_table_undeclared`, exit 3.
- `--check TABLE.json`: analyses a supplied `regen.adapter-rules/2` document of at most 1,048,576 bytes and adds `checked` and `accepted`. The table names its own `source` and `target`, so `--from` and `--to` are refused (`usage`). `--source-model` and `--target-model` supply `regen.format-model/2` documents; without them the build's declared model for the named profile applies. A table of a format this build cannot parse is analysed the same way (*observed* with a five-kind draft model: `table.source_kinds` 4 of 5, one kind `unaddressed`).

#### Table contents and conflicts

- `tables[]`: `table` (the `regen.adapter-rules/2` document), `sha256` of its canonical bytes, `metrics[]` (the four `table.*` metrics and `spec.constructs_ruled`), `conflicts[]`, `caveats[]`.
- Conflicts (`code`, `rules`, `message`): `duplicate_carried` (two carried rules with one source and target), `duplicate_refusal` (one code declared twice), `duplicate_excluded`, `condition_missing` (rules share a source and one has no `when`). With a conflict the analysis is still printed, `accepted` is `false`, stderr carries `regen: rule_conflict: <code>: <message>` and the exit is 2 (*observed*).
- A table is closed data: 1 to 64 rules; `id`, `source`, `target` of at most 64 characters; universes `typed_values`, `syntax`, `lexical_trivia`, `source_bytes`; type paths of at most 8 parts of 32 characters; `when` of at most 32 characters; at most 4 `held_by` entries. Anything else: `rule_table`, exit 2. A missing file: `host_io`, exit 7.
- A rule: `universe`, `source` (type path, or `null` for every unit of the universe), `when`, `effect` (`{"kind":"mapped","target":[…]}`, `{"kind":"excluded"}`, `{"kind":"refused","code":"…"}`). `round_trip` declares the inverse and the relation expected for preformatted and other input; `held_by` names the tests that hold a compiled table to its conversion. Whether those tests ran is a release receipt, outside the table.

### model

```text
regen model --format FORMAT
regen model --check MODEL.json [--elements LIST.json --input FILE] [--root DIR]
```

`--format` prints `{"model": …, "conversions": […]}` on stdout and installs nothing. `model` is `regen.format-model/2`: `profile` and `kinds[]` (`kind`, `class`, `universe`). `conversions[]` lists the rule tables that read or write the profile: `id`, `reads`, `writes`, `refusals[]`.

- Declared models (*observed*): `json` (8 kinds), `toml` (15 kinds), `yaml` and `jsonl` (9 kinds each). A format not compiled in: `format_feature`, exit 3. An unknown name or any other flag: `usage`, exit 2.
- Classes: `document`, `map`, `sequence`, `name`, `string`, `number`, `boolean`, `null`, `datetime`, `markup`, `other`. A kind is the typed-value type path joined by `/` (`json/number`, `toml/inline-table`); the empty path is `document`.
- A compiled model is held to its extractor by `model::tests::each_declared_model_is_what_the_extractor_emits` (authored; see [qualification](qualification.md)).

Use `--check` to supply a model for a format with no declared model in this build. The command prints `regen.format-model-check/1`: `checked`, `accepted`, `sha256`, the `model` and its `classes[]` (kinds per class).

```sh
regen model --check inputs/ini/ini.model.json --elements inputs/ini/service.elements.json --input inputs/ini/service.ini
```

- `--elements LIST.json --input FILE` (both or neither) holds a [supplied element list](#supplied-elements-and-rule-traces) of that artifact to the model and adds `elements`: `listed`, `supplied_by`, `list_sha256`, `artifact_sha256`, `kinds[]` (elements a kind), `unwitnessed[]` (kinds of the model nothing in the list shows), `undeclared[]` and `class_differs[]`. *Observed* on the INI example: 16 listed, `ini/float` unwitnessed, accepted.
- A list that uses a kind the model does not declare, or declares with another class: the analysis is printed with `accepted: false`, stderr carries `regen: format_model: …`, exit 2. A model that is not closed data: `format_model`, exit 2. `--check` with `--format`: `usage`.

### measure, one transformation

```text
regen measure --from FORMAT --to FORMAT --input FILE --output DIR
    [--candidate FILE] [--inverse] [--reference FILE
    [--reference-origin authored|engine:NAME|suite:NAME]] [--trace
    [--max-elements N]] [--explore] [--time N] [--evidence none|summary|complete]
    [--conversion MODE] [--capacity NAME] [--needs-config FILE] [--mapping FILE]
    [--loss FILE] [--destination FILE] [--root DIR] [--json]
regen measure --from NAME --to NAME --input FILE --candidate FILE --output DIR
    [--input-elements LIST.json] [--candidate-elements LIST.json]
    [--rules TABLE.json [--rule-trace TRACE.json]] [--source-model FILE]
    [--target-model FILE] [--inverse-candidate FILE] [--reference FILE ...] [--trace]
```

```sh
regen measure --from json --to toml --input inputs/toml-compatible.json --output m-inv --inverse
```

```text
Convert: 3 of 3 values, 3 of 3 names, 1 of 1 containers carried; 6 of 6 same value, 8 of 8 same class, 8 of 8 same place, 1 of 1 in order, 6 of 6 same spelling; 71 units not carried; restored: bytes; 9 of 16 rules exercised. Installed m-inv/regen-metrics.json. Evidence none from the default: no record kept.
```

The result line states comparable parts as counts: the three coverage shares, the five fidelity shares, `loss.units`, `roundtrip.grade` and `exercise.rules`, each only where the record holds it.

#### Run a conversion or supply the output

In run mode (default), `--from` and `--to` select a checked conversion. `regen capabilities` lists same-profile operations, pairs among JSON, YAML and TOML, JSON arrays to and from JSON Lines, and pairs added by `csv`, `html-convert`, `xml`, `xhtml` and requirements features. Use `--conversion MODE` for a declared conversion that the two formats alone do not select. Other pairs give `conversion_profile`, exit 3.

Coverage and loss in run mode come from the adapter's dispositions (`checked_by: producer`). The host recomputes fidelity, accounting, exercise and sizes.

With `--candidate FILE` (pair mode), the host measures [a supplied candidate](#measure-a-supplied-candidate) without running a forward conversion. It links elements at the same complete semantic address. For two artifacts the host reads, those shares are `checked_by: host`. There are no forward disposition records. `loss.units` and `size.record_bytes` are absent (*observed*).

#### Retention and inverse stages

Every evidence level installs `regen-metrics.json` (`regen.transformation-metrics/2`). At `none` and `summary` ReGen counts live conversion decisions; at `complete` it retains and reads compact rows. The level does not change the metrics.

- `--evidence summary` adds `regen-summary.json`. `--evidence complete` adds `regen-evidence.zip`. In run mode the ZIP keeps the converted file and five format records under `forward/` (`regen evidence read out/regen-evidence.zip forward/result.toml`). To install the converted file itself, use `regen convert`. A supplied pair binds both sides and has no `forward/` stage.
- `--records` and `--mode` are refused with the level that replaces them. `--capacity bounded|large`, `--needs-config`, `--mapping` and `--loss` work as on [`convert`](cli.md#normalize-and-convert).
- `--inverse` runs the declared inverse on the actual output. Check `conversions[].inverse` in `regen capabilities`. A missing declaration gives `inverse_undeclared`, exit 3 (for example TOML to JSON). In run mode ReGen also converts the reconstruction forward again. A supplied pair stops after the inverse.
- The inverse adds round-trip metrics and `normalize.canonical_output`, not another installed file. A complete record keeps completed stages under `inverse/` and, for the forward conversion of the reconstruction, `layer/1/forward/`.

#### Reference, trace and timing options

- `--reference FILE`: adds the three `agreement.*` metrics and a `reference` member (`kind`, `origin`, `independence`, `cases`). `--reference-origin` states where it came from: `authored`, `engine:NAME` or `suite:NAME` (name of at most 96 characters). An origin of `candidate`, `self`, `output`, or an engine or suite named `candidate`, `self`, `output`, `regen` or `regen-formats`, is refused: `reference_origin`, exit 2. A reference equal to the output with no stated origin adds the caveat `reference_origin_not_stated`. The measuring host never produces a reference. A reference in a format this build cannot read is compared in bytes only: `agreement.values` and `agreement.elements` are `unsupported` with that reason (*observed*).
- `--trace`: also installs `regen-trace.json`. `--max-elements N` (16 to 4096, default 2048) is the listing budget a layer; above it the listing is sampled and the record gains `listing_sampled`. A budget too small for the trace: `limit_exceeded`, exit 5 (*observed* with 16 on a 32-element input).
- `--explore`: also installs `explore.html`, one self-contained page with the [coverage explorer](../trace.md#see-every-element) over the installed records. With `--trace` every listed element can be followed; without it the page shows one ribbon per rule and the metric tables. A build without the `diagram` feature answers `explore_unavailable`, exit 3 (stated in sources).
- `--time N` (1 to 1000): repeats the compiled conversion N times and installs `regen-timing.json` (`regen.timing/1`) beside the record: under `timings` one entry a measured record, by its `id`, with `clock: monotonic`, `span: evaluation`, `repeats`, `nanos_min`, `nanos_median` and `nanos_max`, and for a set the set's own under `set`. The record holds no clock value, so it is the same bytes in every run; from two repeats on it has `determinism.repeat`. A complete record binds the file with the role `timing`. Refused with `--candidate` (`usage`).

#### Inputs and output channels

- `--destination FILE`: the result's name; a portable path other than the five record names and outside `inverse/`.
- `--json`: prints `regen.measure/2`: `transformation`, `conversion`, `mode` (`run` or `pair`), `metrics` and `metrics_sha256`, `trace` (`listing`, `sha256`) when traced, `convenience`, `request_id` (`measure-<sha256>`), `files`, `inventory`, `capture_limitations`, `qualification: not_claimed`, `installation_initial`, `installation`, `evidence` (the level, where it came from and the companion), `run`, `message`.
- Inputs are captured first, each at most 16,777,216 bytes with the current bounded limits. `--output` may not hold an input, candidate or reference (`input_output_overlap`).

### measure, a supplied candidate

With `--candidate` the pair is measured as it stands. Three cases, by what this build can read:

| Pair | Needs | Record |
| --- | --- | --- |
| A checked conversion (for example JSON to TOML) | Nothing more | `conversion` names the mode; rule metrics are read against its table, exercise by kind pair, `checked_by: host` |
| Two formats this build reads, no conversion between them (for example JSON Lines to TOML) | Nothing more | `conversion: null`, `operation: transform`; `exercise.rules` and `exercise.undeclared` are `unsupported` with the reason unless `--rules` supplies a table |
| A side this build cannot read (for example INI to JSON) | That side's element list: `--input-elements` or `--candidate-elements` | `measured.denominators: supplied` when either side is a list (for a pair that stopped: when the source is); each list under `evidence` with `supplied_by`; every metric that rests on one `checked_by: declared`; `accounting.reconciled` stays `unknown`; caveat `supplied_elements` |

```sh
regen measure --from yaml --to toml --input s.yaml --candidate s.toml --output out
```

The host measures the supplied TOML against the YAML source and the declared YAML-to-TOML rule table. It cannot identify the candidate's producer. The record keeps `correlated_parser` for each side read with the format's own parser.

#### Example: measure INI without an INI reader

A format this build cannot read must match `[a-z0-9][a-z0-9-]{0,31}` and requires `--candidate`. The external converter [`candidate/ini_to_json.py`](../../examples/transformations/candidate/ini_to_json.py) writes JSON, an element list and a rule trace under `made/`. Run it in `examples/transformations/`. The retained reference files, model and rule table are under `inputs/ini/`.

```sh
mkdir -p made
python3 candidate/ini_to_json.py inputs/ini/service.ini inputs/ini/ini-to-json.rules.json made/service
regen measure --from ini --to json --input inputs/ini/service.ini --candidate made/service.json \
  --input-elements made/service.elements.json --rules inputs/ini/ini-to-json.rules.json \
  --rule-trace made/service.rule-trace.json --source-model inputs/ini/ini.model.json --output ruled
```

```text
Convert: 4 of 5 values, 6 of 7 names, 3 of 3 containers carried; 10 of 10 same value, 14 of 14 same class, 14 of 14 same place, 3 of 3 in order, 2 of 10 same spelling; 10 of 11 rules exercised; elements as listed by examples/transformations/candidate/ini_to_json.py, not read by this build. Installed ruled/regen-metrics.json. Evidence none from the default: no record kept.
```

*Observed* in that record: `coverage.typed_values` 14 of 16 (the empty `note` and its key have no counterpart), all coverage and fidelity shares `checked_by: declared` with `from: source_elements, output_bytes`; `table.source_kinds` 10 of 10, `table.target_kinds` 6 of 8, `table.kind_collapses` 3; `exercise.rules` 10 of 11 with `checked_by: producer` (`float → number` unfired on this input); `conversion: ini-to-json-candidate`, the supplied table's id. The script's three outputs equal the kept files byte for byte.

#### Bind the candidate's declarations

- `--input-elements LIST.json`, `--candidate-elements LIST.json`: the [element list](#supplied-elements-and-rule-traces) of a side this build cannot read. A named format without its list: `format_unreadable`, exit 3. A list for a format this build reads: `usage`.
- `--rules TABLE.json`: the candidate's own `regen.adapter-rules/2` table. Adds the four `table.*` metrics to the record and makes the table the one rules are read against; its `source` and `target` must be the pair's (`rule_table`), and conflicting rules stop the command (`rule_conflict`).
- `--rule-trace TRACE.json` (needs `--rules`): the candidate's own account of the rule each source element followed. `exercise.rules` is then computed from the claims that fit, with `checked_by: producer` and caveat `producer_asserted_mapping`. Without a trace `exercise.rules` is `unsupported` for a supplied table: the host does not guess which rule an element followed.
- `--source-model FILE`, `--target-model FILE`: `regen.format-model/2` for a side this build declares no model for; a listed side must conform to it (`element_list`). A model for a format this build declares one for: `format_model`.
- `--inverse-candidate FILE`: the candidate's own reconstruction of the input, recorded as input `reconstruction` with role `side_input`. Adds `roundtrip.source_restored` and `roundtrip.grade` with the reason that the host ran no inverse and cannot tell that the reconstruction was computed from the output. For a source this build cannot read the comparison is in bytes: `pass` where equal, `unknown` where they differ (*observed*). Exclusive with `--inverse`.
- These seven options belong to a supplied `--candidate` (`usage` otherwise). A failure of the caller's own material (`element_list`, `rule_trace`, `rule_table`, `rule_conflict`, `format_model`) stops the command with exit 2; it is never counted as an outcome of the pair.
- `--trace` and `--explore` work as for any pair. A listed layer is labelled `Input: elements supplied by …`, and the step's `scope.reason` says no parser of this build read the artifact.

### When a single measurement stops

A single measurement stops on a refused conversion or invalid artifact. The following outcomes were *observed*:

- A refused input (`{"nested":[null]}` to TOML): the provider diagnostic on stderr, exit 3, nothing installed, an earlier output directory unchanged. With `--json` the [failure document](cli.md#output-channels) gains `metrics`, the refusal's record: `disposition: unsupported`, `output: null`, `coverage.typed_values` 0 of 5, `refusal.declared`, `refusal.no_output` and `refusal.located` 1 of 1 each, `refusal.unwritten` 4, `exercise.rules` 1 of 16 anchored on the refusing rule.
- Input its own format rejects: the format's code (`json_syntax`), exit 2; the `--json` record holds `size.source_bytes` alone.
- A candidate its own format rejects: `measure_candidate` with the format's message, exit 2; the `--json` record has `disposition: invalid_input`.

A stopped run has no disposition record. Where the refusal identifies a unit, the metrics record counts it as `failed` and the others as `unknown`. A unit counts as `excluded` only under a recorded policy.

### measure, a set of cases

```text
regen measure --from FORMAT --to FORMAT --cases CASES.json --output DIR
    [--expect-population SHA256] [--reference-origin ORIGIN] [--inverse]
    [--rules TABLE.json] [--source-model FILE] [--target-model FILE]
    [--explore] [--time N] [--root DIR] [--json]
```

```sh
regen measure --from json --to toml --cases cases.json --output m-set --inverse
```

```text
Measured 4 cases with json-to-toml-checked: 2 completed, 1 refused, 0 invalid, 0 failed, 0 held, 1 missing. Installed m-set/regen-metrics-set.json and one record per measured case. Evidence none from the default: no record kept.
```

`CASES.json` is `regen.measure-cases/2` ([schema](../../crates/regen-formats/contracts/measure-cases.schema.json); readers also accept `/1`): `title` (at most 80 characters), optional `reference_origin`, and 1 to 256 `cases`.

| Case member | Meaning |
| --- | --- |
| `id` | `[a-z0-9][a-z0-9-]{0,31}`, unique |
| `input` | Root-relative path. A case whose input cannot be read stays in the population as `missing` |
| `candidate` | A supplied output for this case (pair mode) |
| `input_elements`, `candidate_elements`, `rule_trace`, `inverse_candidate` | For a case with `candidate`: what `--input-elements`, `--candidate-elements`, `--rule-trace` and `--inverse-candidate` supply for one pair |
| `reference` | The expected output of this case |
| `expect` | `{"outcome":"completed"}` or `{"outcome":"refused","code":"…"}`, written before the candidate runs |
| `hold` | A recorded reason; the case runs and its outcome is counted as `held` |
| `label` | At most 14 characters; the first 14 of the id when absent |

#### Freeze the population and count outcomes

Before execution, ReGen computes `population.manifest_sha256` over one line per case. Each line contains the tab-separated `id`, source digest (or `missing`) and reference digest (or `-`), followed by `source_elements:` and the list digest for a supplied source list. Changing the list changes the digest (*observed*).

`--expect-population SHA256` refuses a different population (`population_changed`, exit 2, nothing measured; *observed* after removing one case). Refused, invalid, held, and missing cases stay in the denominator of `acceptance.inputs`; when every case satisfies its `expect` predicate and none is missing or failed to measure, the command exits 0. If any case is missing, fails to measure, or violates its `expect` predicate, the command still installs the set and member records and exits 4 (and `regen_measure_set` returns the records with `isError: true`).

#### Set options and delivered records

The command installs `regen-metrics-set.json` and `members/ID.metrics.json` for each measured case. It does not install the individual conversions' outputs.

- `--rules`, `--source-model` and `--target-model` apply to the set; with `--rules` the set's `adapters[]` entry is the supplied table. A case without `candidate` for a pair this build does not convert: `measure_cases`. *Observed* on `inputs/ini/cases.json` with the table and model of the INI example: `Measured 2 cases with ini-to-json-candidate: 2 completed, …`, `acceptance.inputs` 2 of 2, `exercise.rules` 11 of 11 across the set with `checked_by: producer`, `agreement.elements` 14 of 16 on the one referenced case.
- `--inverse` and `--time` apply to every case. `--explore` adds `explore.html` with one ribbon per rule and the metric tables (*observed*). `--trace`, `--input`, `--candidate`, `--reference`, `--destination`, `--input-elements`, `--candidate-elements`, `--rule-trace` and `--inverse-candidate` are refused with `--cases` (`usage`): the manifest names them, and one case is traced alone.
- A manifest that is not closed data, a duplicate id, a `completed` expectation with a code, or supplied lists, a rule trace or a reconstruction on a case without `candidate`: `measure_cases`, exit 2.
- `--json` prints `regen.measure/2` with `population`, `metrics_set` and `metrics_set_sha256`. With `--detail` or `--select` the command prints the view of `regen.mcp-measure-set/1` as `regen_measure_set` returns it: `--detail full` the set and every measured member's record, a summary or a selection the set's view with `member_records` (`id`, `bytes`, `sha256` of each member's record).

## Catalogue

Declarations are written `basis`, `scope`, `checked_by`. "Run" is run mode, "pair" is pair mode, "set" is `--cases`. Forty-one of the 45 ids are computed; the other four are listed under [unsupported](#unsupported-in-this-build).

A metric based on a supplied element list names it under `from` (`source_elements`, `output_elements`). For those metrics, read `declared` wherever the `checked_by` column says `host`: the host counted the elements the caller listed.

### Coverage and accounting

| Id | Counts | Declared | Present |
| --- | --- | --- | --- |
| `coverage.typed_values` | Typed-value units of the source that are carried, over all of them. Carried: run, a `mapped` or `passthrough` disposition whose output the host located; pair, an element of the candidate at the same address | observation, input, producer (run), host (pair) | Every record; a refused run states 0 of the total |
| `coverage.scalars` | The same over strings, numbers, booleans, nulls and datetimes | as above | Completed records |
| `coverage.names` | The same over member names and keys | as above | Completed records |
| `coverage.containers` | The same over maps and sequences | as above | Completed records |
| `accounting.reconciled` | Run: verdict with three parts: recorded typed-value units found by a second reading of the source; source bytes that lie inside exactly one lexical leaf; syntax units re-extracted. Supplied list: `unknown` with a reason, and as parts what the host could check of the list ([below](#supplied-elements-and-rule-traces)) | observation, input, host | Run; a pair with a supplied list |
| `loss.units` | Units whose disposition is neither `mapped` nor `passthrough`, with parts `spelling: syntax`, `spelling: lexical trivia`, `spelling: source bytes`, `typed values` | observation, input, producer | Run |

The document unit is a typed value and belongs to none of the three part shares, so on one input the parts add up to one less than `coverage.typed_values`.

### Fidelity

Counted over carried units and recomputed by the host from the bytes at both ends of each link.

| Id | Counts | Declared |
| --- | --- | --- |
| `fidelity.value` | Carried names and scalars whose decoded value is equal under `decoded-exact-number`: numbers by exact spelling, negative zero distinct, member order significant. `state: unknown` with a reason where this build has no comparison between the two profiles | observation, input, host |
| `fidelity.type` | Carried typed values whose class is unchanged. One part a kind pair with the rule that covers it and a note: `same`, `refined` (another kind of the same class), `collapsed` (the table writes several source kinds onto this target kind), `class_changed` | observation, input, host |
| `fidelity.structure` | Carried typed values found at the same address with the same role in the target | observation, input, host |
| `fidelity.order` | Carried containers whose members appear in the target in the source's order | observation, input, host |
| `fidelity.lexeme` | Carried names and scalars whose target bytes equal their source bytes | observation, input, host |
| `fidelity.bytes` | Verdict: the whole output equals the whole input. Same-profile steps only | observation, input, host |
| `bytes.source_carried` | Source bytes inside leaves that reappear verbatim, over source bytes | observation, input, host |
| `bytes.target_from_source` | Target bytes of those leaves, over target bytes | observation, input, host |

### Round trip, normal forms and laws

| Id | Counts | Declared | Present |
| --- | --- | --- | --- |
| `roundtrip.source_restored` | Verdict: the inverse applied to the actual output, compared with the input. `relation` names the strongest relation that holds (`bytes`, or the profile's value relation such as `json-values`); parts list each relation tried. `fail` with a reason where the inverse refuses the output. With `--inverse-candidate` the supplied reconstruction is compared instead, and the reason says the host ran no inverse | observation, input, comparator | `--inverse`; `--inverse-candidate`; set: one verdict an inverting adapter |
| `roundtrip.target_restored` | Verdict: the forward conversion applied to the reconstruction, compared with the output in bytes | observation, input, comparator | `--inverse` in run mode; set |
| `roundtrip.grade` | The strongest relation under which the source is restored: `bytes`, `values`, `none`. For a same-profile step: between input and output | observation, input, comparator | `--inverse`; same-profile steps |
| `normalize.idempotent` | Verdict: writing the output again gives the same bytes | observation, input, host | Same-profile steps; set |
| `normalize.canonical_output` | Verdict: the target format's own writer returns the output unchanged | observation, input, host | `--inverse` |
| `congruence.sample` | Value-equal input pairs whose outputs are byte-equal, over value-equal pairs: an input and its own normal form where their bytes differ, and any two inputs of the set with equal values | observation, set, host | Set, for a same-profile adapter with a rule table |
| `injectivity.sample` | Pairs of completed inputs with different values and byte-equal outputs (collisions), over pairs with different values; each collision is a part | observation, set, host | Set, for an adapter with a declared inverse |
| `determinism.repeat` | Verdict: repeated runs on identical bytes wrote identical bytes; `value` is the number of runs | observation, input or set, host | `--time N` from 2. Set with `--inverse`: for cases restored to the byte, the forward run and its rerun on the reconstruction, 2 runs |

### Rule table

Read from a table and, where declared or supplied, the format models. Printed by `regen rules`, repeated in a set's `adapters[]`, and written into a single record measured with `--rules`.

| Id | Counts | Declared |
| --- | --- | --- |
| `table.rules` | Rules, with parts `carried`, `refused`, `excluded`, `with a condition` | table, adapter, declared |
| `table.source_kinds` | Kinds of the source model that a typed-value rule names, over the model's kinds; one part a kind: `carried`, `conditional`, `refused`, `unaddressed`; refusals that name no kind are listed apart. Without a source model: a count with `state: unknown` and caveat `source_model_undeclared` | table, adapter, declared |
| `table.target_kinds` | Kinds of the target model that a carried rule writes, over the model's kinds; parts `carried` or `unreachable`. Without a target model: a count, `unknown`, `target_model_undeclared` | table, adapter, declared |
| `table.kind_collapses` | Target kinds that receive more than one source kind | table, adapter, declared |

*Observed* with `regen rules`: `json-to-toml-checked` has 16 rules (9 carried, 4 refused, 3 excluded; 7 with a condition), names 8 of 8 JSON kinds, writes 9 of 15 TOML kinds and has 0 collapses. `toml-to-json-checked` has 14 rules, names 9 of 15 TOML kinds (6 `unaddressed`; two refusals name no kind), writes 7 of 8 JSON kinds (`json/null` is `unreachable`) and has 2 collapses (`json/object` from table and inline table; `json/number` from integer and finite float).

### Rule exercise

| Id | Counts | Declared |
| --- | --- | --- |
| `exercise.rules` | Rules that at least one unit followed, over the rules of the table. Parts: the share of `carried`, `refused` and `excluded` rules, then every unfired rule by name with note `unfired`. A refused run fires the one rule that declares its code. For a supplied table (`--rules`) the count comes from the rule trace alone, with two more parts: source elements the trace names no rule for, and claims that do not fit | observation, input (record) or set (`adapters[]`), host; producer from a rule trace |
| `exercise.undeclared` | Observed kind pairs, or a refusal code, that no rule of the table covers; each is a part | observation, input, host |

`rules[]` in a record repeats the table in order with `fired`, the number of units that followed each rule; in a set also `inputs`, the number of cases that fired it.

### Acceptance and refusal

| Id | Counts | Declared | Present |
| --- | --- | --- | --- |
| `acceptance.inputs` | Completed transformations over all cases of the population; refused, invalid, held and missing cases stay in the denominator | observation, set, host | Set |
| `refusal.declared` | Refusals whose code the rule table declares | observation, input or set, host | Refused record; set |
| `refusal.no_output` | Refused runs that wrote no primary output | observation, input or set, host | Refused record; set |
| `refusal.located` | Refusals whose byte offset is the start of a source value | observation, input or set, host | Refused record; set |
| `refusal.unwritten` | Typed values of a refused input other than the refused one | observation, input, host | Refused record |
| `refusal.expected` | Cases whose stated expectation was met (completed, or refused with the stated code), over cases with an expectation; a missing case with an expectation counts as unmet, a held case is left out | observation, set, host | Set |

### Agreement with a reference

| Id | Counts | Declared |
| --- | --- | --- |
| `agreement.bytes` | Cases whose output equals the reference in bytes | observation, input or set, host |
| `agreement.values` | Cases equal to the reference under the target profile's value relation | observation, input or set, comparator |
| `agreement.elements` | Reference elements found in the output at the same address with the same kind and value. Each difference is a part: `missing`, `kind differs`, `value differs`, `order differs`, `extra`, with the address | observation, input or set, host |

A set with no referenced case states `agreement.values` as `not_run`. For a target this build cannot read, `agreement.bytes` alone is computed.

### Size and time

| Id | Counts | Declared | Present |
| --- | --- | --- | --- |
| `size.source_bytes`, `size.target_bytes` | Bytes of each artifact | observation, input, host | Every record; target where an output exists |
| `size.record_bytes` | Bytes of the retained records, one part a record: three for per-unit records, five for compact records | observation, input or set, host | `/1` records only: a `/2` record leaves the run out, and a complete record holds the members themselves |
| `size.units` | Source units by universe | observation, input, producer (run), host (pair) | Completed records |

## Supplied elements and rule traces

When the host cannot read a format, supply the artifact's elements. To measure exercise of a supplied rule table, add the candidate's rule trace. Both contracts are closed declarations from the caller.

### Element list checks and gaps

`regen.element-list/1` ([schema](../../crates/regen-formats/contracts/element-list.schema.json), `measure::elements::SCHEMA_BYTES`): the typed values of one artifact.

| Member | Content |
| --- | --- |
| `profile` | The caller's name for the format, the one `--from` or `--to` names |
| `artifact_sha256` | The digest of the artifact the list describes |
| `supplied_by` | Who or what produced the list, at most 96 characters; repeated in the record's evidence and in the result line |
| `elements[]` | 1 to 65,536, in document order: the document first, then the root value, each container before what it holds |
| Element | `address` (JSON Pointer; a member name and its value share one and differ by `role`), `role` (`document`, `value`, `name`), `kind`, `class`, and for a leaf `value` (canonical text: a string's or name's decoded text, the lexeme of a number or datetime, `true`, `false`, `null`) and `span` (`start`, `end`) |

- Checked, else `element_list`, exit 2 (*observed* for the digest, the profile, uniqueness, placement, a number's bytes, shared spans and closed data): `artifact_sha256` is the digest of the supplied bytes; the list's `profile` is the named format; `address` and `role` are unique; every element but the document and the root value sits under a container listed before it; a leaf states a value and a container none; a span lies inside the artifact; the bytes at the span of a number or a datetime are its stated value; no two leaves state spans that share bytes; the document is closed data.
- Reported as parts of `accounting.reconciled`, whose state stays `unknown`: leaves that state a span; numbers and datetimes whose bytes are their stated value; other leaves whose stated value stands verbatim at their span; artifact bytes inside a listed leaf; the runs of bytes outside every listed leaf, each with its offset and text; typed values of the output no source element corresponds to. *Observed* on `service.ini`: 12 of 12, 1 of 1, 11 of 11, 59 of 104 bytes, 9 unlisted runs beginning with `; Service settings [`.
- Outside the host's reach: that a string which is not verbatim decodes to its stated value, that kinds and classes are right, and that no element is left out. Completeness of a list is never established.

### Rule trace claims

`regen.rule-trace/2` ([schema](../../crates/regen-formats/contracts/rule-trace.schema.json), `measure::elements::RULE_TRACE_SCHEMA_BYTES`): the candidate's own account of the rule it applied.

| Member | Content |
| --- | --- |
| `table_sha256` | The digest of the rule table's bytes as supplied, or of its canonical serialization as `regen rules --check` prints it; another digest is `rule_trace`, exit 2 |
| `supplied_by` | As for a list |
| `claims[]` | At most 65,536: `address`, `role`, and `rule`, the position of a rule in the table (`rule_trace` beyond its end) |

- A claim counts only where it fits what the table and the pair show: the rule is a `typed_values` rule whose source kind is the element's kind, and it carries to the kind found at that address in the candidate, or excludes an element that has no counterpart there; one claim an element. A claim that does not fit fires nothing and is counted in the part `claims that do not fit what the table and the pair show` (*observed*: an integer claimed under the string rule lowers `exercise.rules` from 10 to 9 of 11 and that part reads 1, `fail`).
- A claim that fits is still the candidate's statement: `checked_by: producer`, caveat `producer_asserted_mapping`.

## The metrics record

`regen-metrics.json` is `regen.transformation-metrics/2` ([schema](../../crates/regen-core/contracts/transformation-metrics.schema.json), `regen_core::TRANSFORMATION_METRICS_SCHEMA_BYTES`), written as compact JSON in member order; its SHA-256 is taken over those bytes.

| Member | Content |
| --- | --- |
| `id`, `label` | `convert` and `Convert`, or `normalize` and `Normalize` for a same-profile step; in a set, the case id and label |
| `operation`, `disposition`, `conversion` | `serialize`, or `transform` for a supplied pair without a conversion of this build; the terminal disposition (`completed`, `unsupported`, `invalid_input`, …); the conversion mode whose table applies, the id of a table supplied with `--rules`, or `null` |
| `inputs[]`, `output` | Artifact identities: `id`, `label`, `role` (`source`, `reference`, `side_input` for a supplied reconstruction, `output`), `profile`, `media_type`, `bytes`, `sha256`. A format this build cannot read has the caller's name as `profile` and `application/octet-stream`. `output` is `null` where none was written |
| `evidence[]` | What the caller supplied that the numbers were computed from: `role`, `id`, `bytes`, `sha256`, and `supplied_by` for a list or a rule trace: `source_elements`, `output_elements`, `rule_table`, `rule_trace`, `format_model`; empty where nothing was. The format records of a run are the stages of a complete record |
| `measured` | `universe: typed_values`, `unit`, `relation` (set by the laws), `denominators`, `oracle`. `denominators` is `supplied` where the elements of the source, of the candidate output or of both are a supplied list (for a pair that stopped: the source's), and `independent` otherwise (the host's own reading, or the producer's units it located). `oracle` is `correlated` where an adapter of this build wrote the output and the host read the reference with the same format reader, and `none` otherwise: no reference, or one whose independence nothing establishes. These commands never write `independent` |
| `reference` | With `--reference`: `kind` (`authored`, `engine`, `upstream_suite`, `not_stated`), `origin`, `independence`, `cases`. `independence` is `correlated` where an adapter of this build wrote the output and the host read the reference with the same format reader, whatever origin is stated, and `not_stated` where the host does not know the producer (a supplied candidate) |
| `metrics[]` | The catalogue entries of this transformation |
| `kinds[]` | One row a source kind: `class`, `total` and the six disposition counts `mapped`, `passthrough`, `consumed`, `excluded`, `failed`, `unknown`; `status` is the table's treatment of the kind (`carried`, `conditional`, `refused`, `excluded`, `unaddressed`) |
| `rules[]` | The table in order: `index`, `universe`, `source`, `when`, `effect`, `target`, `code`, `label`, `fired`. Empty where no table is declared |
| `caveats[]` | From the closed list below |

### Caveats by source

| Scope | Allowed caveats |
| --- | --- |
| Population and listing | `single_input`, `sample_not_population` (every set), `listing_sampled`, `listing_grouped`, `scalar_universe_only`, `refusal_stops_at_first` |
| Mapping and comparison | `producer_asserted_mapping` (in run mode, the adapter reports links and coverage), `correlated_parser` (the host uses the formats' own parsers), `no_independent_oracle`, `reference_origin_not_stated`, `inverse_carries_source` |
| Models and lists | `source_model_undeclared`, `target_model_undeclared`, `supplied_elements` (a side's elements come from a supplied list) |
| Requirements | `opaque_not_validated`, `unresolved_references:N`, `unexpanded_includes:N`, `pairs_by_address` |

A requirements reader can carry units it does not check (`opaque_not_validated`). ReqIF fragments can name missing elements (`unresolved_references:N`). RST retains `.. include::` directives without reading the included files' needs (`unexpanded_includes:N`). A set sums both counts across its records.

Without conversion records, `pairs_by_address` links elements at the same address. A moved value can appear to end at its old address while its replacement counts as carried. See [requirements records](formats.md#requirements-records).

### Attribute a change to a rule

A disposition's `reason` names the deciding rule as `rule CONVERSION/SOURCE/TARGET#RULE: …` in three cases:

- `Context::exclude_by` identifies an exclusion.
- A rule marked `"value": "rewritten"` maps to a different value at the same address. `fidelity.value` counts it as carried but unequal.
- `Context::moved` maps to a unit at another address. `fidelity.structure` counts it as carried but not in the same place.

The host follows the mapping under that rule, and the trace link names the same rule. A difference under any other rule is `failed`. The ReqIF conversion in [Convert and check requirements](../requirements.md#read-what-the-record-says) shows 25 rewritten values.

### The set record

`regen-metrics-set.json` is `regen.transformation-metrics-set/2`, defined in the same schema.

| Member | Content |
| --- | --- |
| `title` | From the manifest |
| `population` | `cases`, `completed`, `refused`, `invalid`, `failed`, `held`, `missing`, `manifest_sha256` |
| `reference` | Kind, origin, independence and the number of cases with a reference; `independence` is `correlated` only where every referenced member's is |
| `members[]` | One a case in manifest order: `id`, `label`, `adapter`, `disposition`, `record_sha256`, and up to four `headline` metrics (completed: `coverage.scalars`, `fidelity.value`, `roundtrip.grade`, `exercise.rules`; stopped: `coverage.typed_values`, `refusal.declared`, `refusal.no_output`, `exercise.rules`). A missing case has `disposition: dependency_incomplete` and no record |
| `records[]` | The full records of the first 32 measured members, inline; every measured member is also installed as `members/ID.metrics.json` with the digest in `record_sha256` |
| `adapters[]` | One a rule table in use: `id`, `source`, `target`, `table` (`rules`, `sha256`, `round_trip`, `held_by`), `metrics` (the `table.*` metrics, `exercise.rules` with scope `set`, `spec.constructs_ruled`), `rules[]` with `fired` and `inputs` |
| `metrics[]` | The set-level metrics: acceptance, refusal, laws by adapter, agreement, `spec.*` |
| `caveats[]` | The members' caveats and `sample_not_population`; `single_input` is lifted once an adapter completed more than one case |

## The element trace

`regen-trace.json` is `regen.element-trace/2` ([schema](../../crates/regen-core/contracts/element-trace.schema.json), `regen_core::ELEMENT_TRACE_SCHEMA_BYTES`): every artifact as a layer of elements and every transformation as a step. One element is followed by walking links step by step.

| Part | Members |
| --- | --- |
| Trace | `title`, `summary`, `metrics_sha256`, `layers[]`, `steps[]`, `listing` |
| Layer | `id` (`input`, `output`, `rebuilt`), `label` (a listed layer reads `Input: elements supplied by …`), `role` (`source`, `intermediate`, `target`, `side_input`), `rank`, `lane`, `artifact` (`id`, `media_type`, `profile`, `bytes`, `sha256`), `universe`, `unit`, `totals` (`elements`, `listed`), `groups[]`, `elements[]` |
| Element | `address` (a JSON Pointer), `role` (`document`, `value`, `name`), `kind` in a reader's words, `class`, `label`, `text` (at most 48 characters), `group`, `span` |
| Group | A container with everything inside it: `label`, `parent`, `address`, `kind`, `element`, `elements`, `listed` |
| Step | `id` (`convert` or `normalize`; `inverse`), `label`, `disposition`, `sources[]`, `target`, `adapter`, `scope` (`universe`, `measured`, `outside`), `rules[]`, `links[]`, `bundles[]`, `ends[]`, `starts[]`, `totals` (`links`, `carried`, `ended`, `started`), `evidence[]` |
| Rule | `label`, `effect`, `basis` (`table`, or `run` for a kind pair the run produced outside the table), `source_kind`, `target_kind`, `when`, `code`, `count` |
| Link | `from` and `to` as positions in the source and target layers' elements, `rule`, and `same`: which of `value`, `class`, `address`, `lexeme` the host found unchanged |
| End, start | Where a path stops or begins: `element`, `group` or `units` (`universe`, `label`); `state`, `rule`, `count`, `bytes`, `reason`, `policy`, `code` |

*Observed* on `examples/documentation/showcase/deployment.json` with `--inverse --trace`: 3 layers of 32 elements, 2 steps of 32 links; Convert ends 342 units of spelling and starts 370; Reconstruct ends those 370. The value at `/service/port` reads `8443` in all three layers, by `number → integer` and `integer → number`, with `value`, `class`, `address` and `lexeme` unchanged at both links.

### Listing limits and sampling

- Totals are exact and independent of what is listed. Units of spelling are never listed as elements: each universe and lexical class is one end or start with its count.
- Hard limits: 16 layers, 16 steps; a layer lists at most 4,096 elements and 1,024 groups; a step at most 8,192 links, 2,048 bundles, 4,096 ends, 1,024 starts and 64 rules; the document at most 4 MiB.
- Above the listing budget the trace is reduced deterministically: of each group and each rule or end state the first 8 links and ended elements in document order stay listed with the containers that hold them, every other link is counted in a bundle between its groups, and deeper groups fold into their ancestors until the layer fits. `listing` then reads `mode: sampled`, `method: first_per_group_and_rule`, `per_stratum: 8` with listed and total counts (*observed* with `--max-elements 28`: 52 of 64 elements and 26 of 32 links listed).
- The trace joins dispositions, provenance and rules by semantic address. For retained records, read `format-dispositions.json` and `format-provenance.json` with the two unit tables for compact rows. The [complete record](run-record.md#measurement-trace-and-round-trip) binds the stage members by digest; `format-provenance.json` remains the byte-range record.
- The explorer draws a `regen.coverage-scene/1` loaded from these records and computes nothing: [`regen-render`](../../crates/regen-render/README.md#coverage-explorer).

## Unsupported in this build

| What | State | Why |
| --- | --- | --- |
| `spec.constructs_ruled`, `spec.constructs_tested` | `unsupported` with a reason | No specification inventory is declared in this build; the contract carries the ids |
| `spec.suite_cases` | `not_run` in every set | A suite result is a conformance receipt of a separate run ([upstream suites](formats.md#upstream-suites-and-source-inventory)) |
| `loss.bytes` | Not emitted | Byte loss by lexical class is not computed |
| `exercise.rules`, `exercise.undeclared`, `table.*`, `rules[]` | Computed for every named JSON, YAML, TOML and JSON Lines conversion | A pair without a table reports `unsupported` rather than inventing rules. |
| A pair this build does not convert, without `--candidate` | `conversion_profile`, exit 3 | Nothing can run; supply the candidate's output |
| A format this build cannot read, without its element list | `format_unreadable`, exit 3 | The host has no reading of that side: supply `--input-elements` or `--candidate-elements` |
| Completeness of a supplied list | Never established | The host shows the unlisted byte runs; whether they hold elements is the reader's judgement |
| A reference or a reconstruction in a format this build cannot read | Compared in bytes only | `agreement.values`, `agreement.elements` are `unsupported`; `roundtrip.source_restored` is `unknown` where the bytes differ |
| `exercise.rules` for a supplied table without a rule trace | `unsupported` | Which rule an element followed is not recorded, and the host does not guess it |
| `commonmark`, `yaml-frontmatter`, `toml-frontmatter` | `measure_profile` (stated in sources) | These profiles have no typed-value address model, and a supplied list is refused for a format this build reads |
| Peak memory | Not measured | `Limits.memory_bytes` is an admission bound |
| `--trace` with `--cases` | `usage` | A trace follows one transformation |
| A chain, a render step, chain survival (`coverage.scalars` with scope `set` over two layers) | Not available from `regen measure` | The command measures one conversion and its declared inverse. A chain producer measures each step with `regen_formats::measure`, a template render with `regen_render::template_measure` and survival with `measure::chain_survival`, as the documentation example does; `regen_trace` takes a chain of conversions |

The shapes of the records and the two supplied-material contracts may change between releases.

## What a metric establishes

Generic boundary: [evidence and authority](evidence.md#what-each-record-establishes). By family:

| Family | Establishes | Does not establish |
| --- | --- | --- |
| Coverage (`producer`) | What the adapter recorded for each source unit, located by the host | That a carried unit is right; read it with `fidelity.value` |
| Coverage (`host`, pair mode) | An element exists at the same address in the candidate | What became of units without a counterpart: pair mode has no disposition record, so they end as `omitted` or `unknown` |
| Any metric over a supplied list (`declared`) | The count holds over the elements the caller listed, bound to the artifact by digest | That the list is complete or its kinds right; the caller wrote the denominator. Read `accounting.reconciled`'s parts and the unlisted byte runs |
| `accounting.reconciled` | Run: the recorded units equal a second reading with the profile's own extractor | Independence: the extractor shares the adapter's parser (`correlated_parser`). Over a supplied list it stays `unknown` |
| Fidelity | The stated relation holds on these bytes, read by the formats' own parsers | The intended domain transformation. Low `fidelity.lexeme` is normal where a writer respells; restructuring adapters lower `fidelity.structure` by design |
| Round trip, normal form | These inputs were restored under the named relation | The forward conversion's meaning: a wrong but invertible conversion passes. "Restored on these inputs" is the claim; bijective, total or lossless is not |
| `congruence.sample`, `injectivity.sample` | A collision or broken congruence supplies a counterexample | That the law holds on untested inputs when the sample has no counterexample |
| `table.*` | What the table declares, read against the models | That the code follows the table: `held_by` names the tests, and whether they ran is a release receipt |
| `exercise.rules` | Which rules at least one unit of these inputs followed; from a rule trace, which rules the candidate says it applied where table and pair allow it | That a fired rule is correct, or that an unfired rule is wrong; a trace is the candidate's own account (`producer`) |
| `acceptance.inputs`, `refusal.*` | Outcomes over the frozen population | That refusing was right; `refusal.expected` holds only if the expectation was written first |
| Agreement | The output equals the supplied reference under the named relation | The reference's correctness or independence. The record says `independence: correlated` where an adapter of this build wrote the output and the host read the reference with the same format reader, and `not_stated` for a supplied candidate; it never says `independent` |
| Size, `regen-timing.json` | Bytes of the artifacts; wall time of this run on this host | Anything comparable across hosts |

- The numbers on this page come from the named example inputs. State them as "on this input" or "on this set"; a statement about an adapter needs basis `table`, and a statement about a format needs a specification inventory, which this build does not hold.
- Guards against gaming each metric, and the adapter loop that uses them: [MCP server and adapter loop](mcp.md#what-stops-gaming). Independent extraction and oracles: [assurance experiments](assurance.md).

## Authored regression coverage

**Check it.** `cargo test -p regen-formats -p regen-cli --test measure` runs the [format](../../crates/regen-formats/tests/measure.rs) and [CLI](../../crates/regen-cli/tests/measure.rs) measurement tests. The [core contract tests](../../crates/regen-core/tests/measure_contracts.rs) use `crates/regen-core/contracts/fixtures/measure/`. Run the `measure`, `candidate` and `candidate-mcp` groups separately with the [example runner](../../examples/transformations/README.md).
