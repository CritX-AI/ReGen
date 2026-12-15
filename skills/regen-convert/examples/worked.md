# Worked example: JSON to TOML

Run from a new directory holding a copy of `examples/transformations/inputs/toml-compatible.json` as `input.json`:

```json
{"number":9007199254740993,"enabled":false,"name":"Delta"}
```

Leave `REGEN_EVIDENCE` unset for the default examples. The [command examples](commands.json) name expected files and values. The [tool calls](calls.json) use a rooted server for files or supply the same input bytes inline.

## 1. Ask the build

`regen capabilities --select conversions` lists `json-to-toml-checked` from `json` to `toml`, with the inverse `toml-to-json-checked` and a rule table.

## 2. Convert

```sh
regen convert --from json --to toml --input input.json --output converted
```

The default `none` installs only `converted/result.toml`:

```toml
"number" = 9007199254740993
"enabled" = false
"name" = "Delta"
```

The 16-digit integer keeps every digit. With a rooted server, `regen_convert` with `{"from":"json","to":"toml","source":{"file":"input.json"},"detail":"full"}` returns the text in `output.content`. For per-unit records use `regen convert --from json --to toml --input input.json --output recorded --evidence complete --json`, then `regen evidence read recorded/regen-evidence.zip format-dispositions.json --expand`.

## 3. Measure

```sh
regen measure --from json --to toml --input input.json --output measured --inverse
```

prints one line of counts:

```text
Convert: 3 of 3 values, 3 of 3 names, 1 of 1 containers carried; 6 of 6 same value, 8 of 8 same class, 8 of 8 same place, 1 of 1 in order, 6 of 6 same spelling; 71 units not carried; restored: bytes; 9 of 16 rules exercised. Installed measured/regen-metrics.json. Evidence none from the default: no record kept.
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

The command exits 3 and installs nothing. Expect `disposition: unsupported`, `json_toml_null` at byte offset 11, the stopped measurement under `metrics` and `next: {"action":"fix_input"}`. `regen_measure` reports the refusal with `isError: true`. Do not replace null with an empty string.
