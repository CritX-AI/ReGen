# Worked loop: an INI candidate

`examples/transformations/candidate/ini_to_json.py` converts INI, which this build cannot read, to JSON outside ReGen and writes the element list of each INI file and the rule each element followed. Its outputs, an authored model, a rule table, a reference and a case manifest are under `examples/transformations/inputs/ini/`. Run the read-only commands from `examples/transformations/`. Use a disposable copy of that directory for commands that install files.

## Model and table

```sh
regen model --check inputs/ini/ini.model.json --elements inputs/ini/service.elements.json --input inputs/ini/service.ini
regen rules --check inputs/ini/ini-to-json.rules.json --source-model inputs/ini/ini.model.json --detail summary
```

Both report `accepted: true`: the list fits the model, and the 11 rules of `ini-to-json-candidate` address every kind of the model.

## One case

```sh
regen measure --from ini --to json --input inputs/ini/service.ini --candidate inputs/ini/service.json \
  --input-elements inputs/ini/service.elements.json --rules inputs/ini/ini-to-json.rules.json \
  --rule-trace inputs/ini/service.rule-trace.json --source-model inputs/ini/ini.model.json \
  --reference inputs/ini/service.reference.json --reference-origin authored --output pair
```

```text
Convert: 4 of 5 values, 6 of 7 names, 3 of 3 containers carried; 10 of 10 same value, 14 of 14 same class, 14 of 14 same place, 3 of 3 in order, 2 of 10 same spelling; 10 of 11 rules exercised; …
```

- `exercise.undeclared` 0: no kind pair outside the table.
- `coverage.typed_values` 14 of 16, `checked_by: declared`: counted over the elements the script listed; the host never read the INI file, and `accounting.reconciled` stays `unknown`.
- `exercise.rules` 10 of 11, `checked_by: producer`: the script's own rule trace, counted where each claim fits the table.
- `agreement.elements` 14 of 16 against the authored reference: the empty `note` and its key, which the table excludes, are the two that differ.
- Caveats: `single_input`, `producer_asserted_mapping`, `correlated_parser`, `no_independent_oracle`, `supplied_elements`.

`regen trace` with the same pair options and `--select ended` lists the two ended elements, each with the excluding rule that ended it.

## The frozen set

In the disposable copy, replace the example runner’s case list with the INI measurement manifest before measuring:

```sh
cp inputs/ini/cases.json cases.json
regen measure --from ini --to json --cases cases.json --rules inputs/ini/ini-to-json.rules.json \
  --source-model inputs/ini/ini.model.json --output set
```

`Measured 2 cases with ini-to-json-candidate: 2 completed, 0 refused, 0 invalid, 0 failed, 0 held, 0 missing.` The population digest is `ef64f144dbc395c3d3bab5239623b8c4cb124ec475d63f3149153bef6ec98362`; every later round passes it as `--expect-population`, and a changed set is refused with `population_changed`, exit 2. Across the set `exercise.rules` reads 11 of 11.

## Through a rooted server

Start `regen mcp --root ABS` on the disposable copy of `examples/transformations/`. Use the artifact bindings in [calls.json](calls.json), including the INI element list. For a full comparison, use `detail: "full"` with a result budget large enough for the record. Compare `regen_measure` with `regen-metrics.json` and `regen_measure_set` with the set and each measured member in case order. The default response is a summary.
