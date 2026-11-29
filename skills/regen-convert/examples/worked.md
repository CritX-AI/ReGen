# Worked example: JSON to TOML

Run from a new directory holding a copy of `examples/transformations/inputs/toml-compatible.json` as `input.json`:

```json
{"number":9007199254740993,"enabled":false,"name":"Delta"}
```

Every value below is checked by `examples/commands.json` (the `expect` and `prints` members) and every call by `examples/calls.json`, against the built binary.

## 1. Ask the build

`regen capabilities --select conversions` lists `json-to-toml-checked` from `json` to `toml`, with the inverse `toml-to-json-checked` and a rule table.

## 2. Convert

```sh
regen convert --from json --to toml --input input.json --output converted
```

prints `Installed converted/result.toml` and installs the three format records beside it. `result.toml`:

```toml
"number" = 9007199254740993
"enabled" = false
"name" = "Delta"
```

The 17-digit integer keeps every digit. `regen_convert` with `{"from": "json", "to": "toml", "source": {"file": "input.json"}}` returns the same output as `output.content`, and each record by the digest of the installed file.

## 3. Measure

```sh
regen measure --from json --to toml --input input.json --output measured --inverse
```

prints one line of counts:

```text
Convert: 3 of 3 values, 3 of 3 names, 1 of 1 containers carried; 6 of 6 same value, 8 of 8 same class, 8 of 8 same place, 1 of 1 in order, 6 of 6 same spelling; 71 units not carried; restored: bytes; 9 of 16 rules exercised. Installed measured/regen-metrics.json.
```

How to read it, from the record:

- `coverage.scalars` 3 of 3 and `coverage.names` 3 of 3, `checked_by: producer`: the adapter's own dispositions say every value and name arrived.
- `fidelity.value` 6 of 6 and `fidelity.lexeme` 6 of 6, `checked_by: host`: ReGen read both files and found the same values with the same spelling.
- `loss.units` 71: units of syntax, spacing and source bytes, which the table's exclusion rules leave behind.
- `roundtrip.grade` `bytes`, `checked_by: comparator`: the declared inverse wrote the input back byte for byte.
- `exercise.rules` 9 of 16: this input fired 9 of the table's 16 rules; nested tables, arrays, floats and the four refusals need inputs of their own.
- `caveats`: `single_input`, `producer_asserted_mapping`, `correlated_parser`, `no_independent_oracle`.

The sentence for a report: "3 of 3 scalar values arrived (producer) with the same value and spelling (6 of 6, host); the inverse restored the input byte for byte; one input, no independent oracle."

## 4. Where one value went

```sh
regen trace --from json --to toml --input examples/transformations/inputs/toml-compatible.json --select address:/number
```

From the ReGen source root. `/number` is a member name and a number in the input and a key and an integer in the output, linked by `member name → key` and `number → integer` with `value`, `class`, `address` and `lexeme` the same.

## 5. A refusal

A copy of `examples/transformations/inputs/null.json`, `{"nested":[null]}`, as `null.json`:

```sh
regen measure --from json --to toml --input null.json --output refused --json
```

exits 3 and installs nothing. The failure document says `disposition: unsupported`, carries the adapter's `json_toml_null` ("JSON null has no native TOML value") with the span 11 to 12 of the input, the record of the stop under `metrics`, and `next: {"action": "fix_input"}`. `regen_measure` with the same file returns the same document with `isError: true`.
