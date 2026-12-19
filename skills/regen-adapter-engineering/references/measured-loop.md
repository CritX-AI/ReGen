# The measured loop

Use `docs/agents/metrics.md` and `docs/agents/mcp.md` in the matching ReGen source for the CLI and server contracts. Measure the same inputs and references after each change. These counts describe the supplied bytes, not the converter in general.

## Order

1. **Model.** Declare the format's kinds (`regen.format-model/2`) before code. `regen model --check MODEL.json` reads your model; `--elements LIST.json --input FILE` holds an element list to it.
2. **Table.** Draft the rule table as data (`regen.adapter-rules/2`). `regen rules --check TABLE.json [--source-model FILE] [--target-model FILE]` must report `accepted: true` and no `unaddressed` kind in `table.source_kinds`: every kind is carried, refused with a code, or excluded.
3. **Freeze the cases** before the candidate runs (`regen.measure-cases/2`: inputs, expected outcomes, references with a stated origin). The population digest binds ordered IDs, input and reference digests and supplied source lists. Freeze policies, rules, expectations and oracle implementations separately. Keep the first `population.manifest_sha256` for later rounds.
4. **Measure the supplied output.** Bind each output as its case's `candidate`. Run `regen measure --from A --to B --cases CASES.json --rules TABLE.json --output DIR`. On subsequent rounds add `--expect-population SHA256`. A changed population stops the command. If a case is missing, a measurement fails, or an outcome violates its `expect` predicate, the command installs the records and exits with code 4. Read `regen-metrics-set.json` and the `members/ID.metrics.json` file for each measured case. The `regen_measure_set` tool returns the records with `isError: true`.
5. **Trace one case** with `regen trace` and the pair's options (`--select ended` lists what ended and why), or `regen measure … --trace`, which installs the trace beside the metrics.
6. **Fix and repeat** on the same frozen set.

## Reading a round

Read in this order: `exercise.undeclared` (must be 0); `acceptance.inputs` beside the fidelity shares; `exercise.rules` with its unfired rules; `agreement.elements`, then `agreement.values` and `agreement.bytes`; with `--inverse`, the round-trip and normal-form laws where the table declares an inverse.

## Reach in this build

`--candidate` compares elements at the same semantic address. It does not execute the forward converter, calculate `loss.units` from its dispositions or install the candidate. A moved value can have a new address without changing its value. Compare against an independently authored target and trace the changed occurrence before calling it lost. `--evidence complete` retains a run archive but cannot add a forward stage to a supplied pair.

- With `--candidate`, any two formats the build reads are measured as a pair, and a side it cannot read is measured from that side's element list (`regen.element-list/1`: `--input-elements`, `--candidate-elements`; in a case `input_elements`, `candidate_elements`).
- `--rules` adds your table's metrics; rule exercise for it comes only from the candidate's rule trace (`regen.rule-trace/2`: `--rule-trace`, `rule_trace`), otherwise it is `unsupported`. `--inverse-candidate` supplies the candidate's own reconstruction.
- A supplied list is your declaration. Every number over it is `checked_by: declared`, `accounting.reconciled` stays `unknown`, and the host cannot know that the list is complete: read the unlisted byte runs it reports, state who wrote each list (`supplied_by`), and have lists of held-out cases written by the owner or a second tool. A rule trace is the candidate's own account (`producer`); a claim counts only where it fits the table and the pair. A reference or reconstruction in a format the build cannot read is compared in bytes only.

## Guards

Give each unfired rule an input from the specification or a pinned suite; never delete a rule or a case to raise a share. Never produce or refresh a reference or an expectation with the candidate: state `--reference-origin authored|engine:NAME|suite:NAME`, and report a parser shared with the reference engine as correlated. Refused, held and missing cases stay in the denominator. Restate each number with its `basis`, `scope` and `checked_by`; a count on samples speaks about those samples. No composite score exists, so report the parts. No metric, complete share or passing law is qualification, Domain Acceptance or permission to publish.

## Through the server

`regen mcp` is in the default build. Each step above has a tool beside its command, and both return the same record: `regen_model` (with `candidate`, `elements` and `source` for `--check`), `regen_rules` (with `candidate`), `regen_measure` (one transformation, with `candidate`, `source_elements`, `rules`, `rule_trace`, `source_model`, `reference`), `regen_measure_set` (the cases, each with its artifacts) and `regen_trace`.

- A server started with `regen mcp --root ABS` reads `{"file": PATH}` under that root as the commands read it, so a round costs paths and the record names files as the command does. With supplied bytes the server names each artifact by its role (`input`, `candidate`, `reference`, `cases/ID/input`), so the record matches the command's only for files of those names.
- `regen_model` returns its record whole without `detail` or `select`. The other tools in this loop return the summary (`regen.view/1`) by default; `detail: "full"` returns the record, `select: ["metric:exercise."]` the parts. `--output`, `--explore` and `--time` exist only on the commands; a record bound as evidence comes from the command, which installs it.
- The measurement tools do not register or execute an external candidate. Keep execution and the original candidate files under the owner's control.

## The worked example

`examples/transformations/candidate/ini_to_json.py` converts INI, a format ReGen does not read, to JSON outside the product and writes its own element list and rule trace; `examples/transformations/inputs/ini/` holds its outputs with an authored model, rule table, reference and case manifest. The commands and calls of this skill's `examples/` run on those files. `python3 examples/transformations/run.py --binary "$REGEN" --work-dir "$SCRATCH" --group candidate --group candidate-mcp` measures them too (`$REGEN` the absolute path of the selected binary, `$SCRATCH` an existing disposable directory).

Read there: 14 of 16 elements and 4 of 5 values carried, 10 of 10 the same value, 2 of 10 the same spelling, 10 of 11 rules on one input and 11 of 11 across the set, 14 of 16 elements against the reference, all `checked_by: declared` except the rule exercise (`producer`) and the agreement (`host`, `comparator`).
