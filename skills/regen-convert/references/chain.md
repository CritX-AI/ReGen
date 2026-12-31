# Convert through intermediate formats or trace a chain

Use `regen convert --from yaml --via json --to jsonl --input rows.yaml --output out` for the final file. `regen_convert` uses the same `via` string. `--via auto` selects an advertised chain. Each stage must accept the previous result. Use `regen capabilities --select chains` to inspect `from`, `to` and `via`. An explicit path must have distinct intermediate formats and compose checked adapters at every step. For example, `--via json,jsonl` carries a YAML sequence of ordered string-valued records to CSV. Do not mix `--via` with `--conversion` or packed ReqIF. Use `--evidence none` for the final product and specify the steps separately for an element trace.

Try [rows.yaml](../examples/rows.yaml) in a scratch directory with `regen convert --from yaml --via json --to jsonl --input rows.yaml --output rows --evidence none --json`. Expect two lines in `rows/result.jsonl`: `9007199254740993` remains a number and `"003"` remains a string. Only the final product is installed. `chain.steps` records the two ordered modes and `chain.layers` binds each input and output digest. On an adapter refusal, read `where.step` and interpret offsets against that step's input. A complete layer record does not establish an inverse.

Use `regen convert --from commonmark --via html,xhtml --to xml --input note.md --output page` (both `html-convert` and `xhtml` ship in the default build). For the return path use `--from xml --via xhtml,html --to commonmark`. The source must have an XHTML root, no extra document metadata and a body that fits the Markdown writer. JSON, YAML and TOML on these routes hold the ordered XML tree, not an arbitrary mapping.

For a single table, `--via csv,html` converts a SQL dump to CommonMark. Use `--via html,csv` in reverse. The pipe table must have one header row and a consistent column count. Deployment and requirement readers each check their own expected columns.

## Follow the values

`regen trace --steps STEPS.json` and `regen_trace` with `steps` follow every typed value of one input through 1 to 15 conversions and return one element trace (`regen.element-trace/2`) on standard output at every level. At `--evidence summary` or `complete` the command first installs the companion under `--output DIR` (the current directory by default); the tool returns it as an embedded resource.

## The steps document (`regen.trace-steps/1`)

```json
{"format": "regen.trace-steps/1",
 "steps": [{"from": "json", "to": "json", "input": "examples/transformations/inputs/toml-compatible.json"},
           {"from": "json", "to": "toml"},
           {"from": "toml", "to": "json"}]}
```

- Each step has `from` and `to`, and optionally `input` and `candidate`, each a path under the root (`--root`, default the current directory). The tool takes the same steps with `source` and `candidate` as artifacts.
- The first step needs `input`. A later step reads what the step before it wrote; where it states `input` again, those bytes must equal that output (`chain_broken` otherwise).
- `candidate` measures a supplied output for that step instead of running the conversion.
- `--capacity`, `--evidence`, `--max-elements` and the resources `--needs-config`, `--mapping`, `--loss` apply to every step. `--from`, `--to`, `--input`, `--candidate`, `--inverse` and `--conversion` belong to one transformation and are refused beside `--steps` (`usage` on the command, `invalid_arguments` on the tool).

This file is [steps.json](../examples/steps.json); from the ReGen source root `regen trace --steps skills/regen-convert/examples/steps.json --detail summary` prints its summary.

## Reading the trace

- `layers`: the input (`input`), then `output-1` to `output-N`, each with its artifact (`steps/N/result.EXT`), profile and element totals.
- `steps`: `step-1` to `step-N`, each with its adapter (the conversion mode), its rules with the count each fired, `links` (an element carried, with what stayed the same: `value`, `class`, `address`, `lexeme`), `ends` (an element that ended, with the rule and the reason) and `starts`.
- `--select address:/PATH` returns every layer's elements under that address and the links between them: where one value went, step by step. `--select ended` returns what ended in each step.
- A layer lists at most `--max-elements` elements (default 2048, at most 4096); above it the listing is sampled and `listing` says so. Totals stay exact.

For the file above: four layers of 8 elements; step 1 (`same-profile`) and steps 2 (`json-to-toml-checked`) and 3 (`toml-to-json-checked`) each carry all 8.

## Across requirements formats

Using the default build (which includes `reqif` and `rst`), [requirements-steps.json](../examples/requirements-steps.json) follows a ReqIF document through Sphinx-Needs RST to `needs.json`:

```sh
regen trace --steps skills/regen-convert/examples/requirements-steps.json \
  --loss examples/transformations/inputs/requirements/loss.json \
  --needs-config examples/transformations/inputs/requirements/ubproject.toml --select ended
```

The loss selection and the Sphinx-Needs configuration are files the conversions read; without them the first step is refused with the provider's code. `--select address:PREFIX` then follows one requirement through both steps. The requirements records may still change.
