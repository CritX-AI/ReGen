# A chain of conversions as one trace

`regen trace --steps STEPS.json` and `regen_trace` with `steps` follow every typed value of one input through 1 to 15 conversions and return one element trace (`regen.element-trace/1`). Nothing is installed.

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
- `--capacity`, `--records`, `--max-elements` and the resources `--needs-config`, `--mapping`, `--loss` apply to every step. `--from`, `--to`, `--input`, `--candidate`, `--inverse` and `--conversion` belong to one transformation and are refused beside `--steps` (`usage` on the command, `invalid_arguments` on the tool).

This file is [steps.json](../examples/steps.json); from the ReGen source root `regen trace --steps skills/regen-convert/examples/steps.json --detail summary` prints its summary.

## Reading the trace

- `layers`: the input (`input`), then `output-1` to `output-N`, each with its artifact (`steps/N/result.EXT`), profile and element totals.
- `steps`: `step-1` to `step-N`, each with its adapter (the conversion mode), its rules with the count each fired, `links` (an element carried, with what stayed the same: `value`, `class`, `address`, `lexeme`), `ends` (an element that ended, with the rule and the reason) and `starts`.
- `--select address:/PATH` returns every layer's elements under that address and the links between them: where one value went, step by step. `--select ended` returns what ended in each step.
- A layer lists at most `--max-elements` elements (default 2048, at most 4096); above it the listing is sampled and `listing` says so. Totals stay exact.

For the file above: four layers of 8 elements; step 1 (`same-profile`) and steps 2 (`json-to-toml-checked`) and 3 (`toml-to-json-checked`) each carry all 8.

## Across requirements formats

With the features `reqif` and `rst`, [requirements-steps.json](../examples/requirements-steps.json) follows a ReqIF document through Sphinx-Needs RST to `needs.json`:

```sh
regen trace --steps skills/regen-convert/examples/requirements-steps.json \
  --loss examples/transformations/inputs/requirements/loss.json \
  --needs-config examples/transformations/inputs/requirements/ubproject.toml --select ended
```

The loss selection and the Sphinx-Needs configuration are files the conversions read; without them the first step is refused with the provider's code. `--select address:PREFIX` then follows one requirement through both steps. The requirements records may still change.
