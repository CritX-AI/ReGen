<!-- SPDX-License-Identifier: Apache-2.0 -->
# Turn a specification into a model

ReGen uses the project mapping to turn Sphinx-Needs directives into ReqIF objects and then into SysML v2 elements. The loss policy determines which fields the model may omit.

The [synthetic conformance fixtures](requirements.md) `set-a` through `set-d` exercise different mappings, round trips and loss policies. Follow `RT-SW-001` in `set-c`. The exchange file reconstructs the specification byte for byte. The model carries fewer typed values and has no declared inverse.

```regen-showcase
{"producer":"specification-to-model","layout":"stack"}
```

Select a step to inspect its loss policies. Check the [requirements profiles](agents/formats.md#requirements-formats) and [qualification limits](qualification.md#scope-and-assumptions), then verify the interpretation in the receiving tool ([RG-AoU-1](assumptions.md#ID-RG-AoU-1)).

## Take the example

Use the default `regen-cli` build, which includes `reqif`, `rst`, `sysml`, and `sysml-json` ([install ReGen](start.md#install)). Copy the example from a ReGen checkout without an existing `gate/` directory:

```sh
cp -r examples/transformations/inputs/requirements/projects/set-c gate
cd gate
```

`software-requirements.rst` specifies an acquisition quality gate: 13 requirements, 13 verification cases and one recorded run. The project includes both expected outputs and three control files:

| File | Holds |
| --- | --- |
| `delivery.reqif` | The exchange file for the supplier, made from the specification |
| `acquisition-gate.sysml` | The system model, made from the exchange file |
| `ubproject.toml` | The Sphinx-Needs configuration: needs, fields, link types, the identifier pattern |
| `mapping.json` | What ReqIF needs and the specification lacks (header, timestamp), and which SysML element each type becomes |
| `loss.json` | What a conversion may leave behind |

## Export the specification

Check two claims separately: the export matches the expected delivery, and the inverse restores the specification. Use `--evidence complete` to keep both products for comparison:

```sh
regen measure --from rst-needs --to reqif --input software-requirements.rst --output exchange \
  --inverse --needs-config ubproject.toml --mapping mapping.json --loss loss.json --evidence complete
regen evidence read exchange/regen-evidence.zip forward/result.reqif > exchange.reqif
regen evidence read exchange/regen-evidence.zip inverse/result.rst > returned.rst
cmp exchange.reqif delivery.reqif
cmp returned.rst software-requirements.rst
```

```text
Convert: 117 of 117 values, 213 of 213 names, 153 of 153 containers carried; 317 of 330 same value, 484 of 484 same class, 484 of 484 same place, 153 of 153 in order, 111 of 330 same spelling; 7 units not carried; restored: bytes; … rules exercised. Installed exchange/regen-metrics.json. Evidence complete from --evidence: exchange/regen-evidence.zip (… bytes, SHA-256 …).
```

Every value, name and container kept its place. Of the 330 values and names, 317 stayed the same: the writer wrapped 13 requirement texts in XHTML `div` elements. The 7 units not carried concern spelling.

Both `cmp` commands are silent on success. The first compares `exchange.reqif` with `delivery.reqif`; the second compares `returned.rst` with the original specification byte for byte.

## Build the model

Use the checked `delivery.reqif` as the model input. Since this step has no declared inverse, compare the model directly with `acquisition-gate.sysml`:

```sh
regen measure --from reqif --to sysml --input delivery.reqif --output model \
  --mapping mapping.json --loss loss.json --evidence complete
regen evidence read model/regen-evidence.zip forward/result.sysml > model.sysml
cmp model.sysml acquisition-gate.sysml
```

```text
Convert: 110 of 392 values, 195 of 605 names, 141 of 287 containers carried; 266 of 305 same value, 447 of 447 same class, 447 of 447 same place, 141 of 141 in order, 13 of 305 same spelling; 848 units not carried; … rules exercised. Installed model/regen-metrics.json. Evidence complete from --evidence: model/regen-evidence.zip (… bytes, SHA-256 …).
```

The source now includes the structures that ReqIF added to the specification. Read the counts against this larger population:

| The line says | For this model |
| --- | --- |
| `110 of 392 values … carried` | The model keeps requirements, their text and attributes, and the verification links. The other values concern ReqIF itself and the recorded run |
| `266 of 305 same value` | Rules rewrite 39 values and names: `ot.req` becomes `requirement`, `ot.test` becomes `verification` and each text’s XHTML markup changes for SysML |
| `447 of 447 same place` | Carried elements keep their addresses. For example, the requirement text is at `/items/RT-SW-001/text` in all three files |
| `848 units not carried` | Each omission has a named policy |

### Account for the omissions

To check why a value is absent, count the omitted units by policy:

```sh
regen evidence read model/regen-evidence.zip forward/format-dispositions.json --expand \
  | grep -o '"policy":{"id":"[a-z-]*"' | sort | uniq -c
```

```text
801 "policy":{"id":"format-residue-loss"
37 "policy":{"id":"mapping-exclusion"
10 "policy":{"id":"normalization-loss"
```

Of the 848 omitted units, 801 concern ReqIF-specific structures and 10 concern spelling. The remaining 37 belong to the recorded run and its `passed` links. `mapping.json` excludes them, so use the specification or the exchange file if you need the run result.

## Follow the chain

The measurements above used separate input files. To trace the actual output of the first step into the second, name the input only once:

```sh
cat > chain.json <<'EOF'
{"format": "regen.trace-steps/1", "steps": [
  {"from": "rst-needs", "to": "reqif", "input": "software-requirements.rst"},
  {"from": "reqif", "to": "sysml"}
]}
EOF
regen trace --steps chain.json --needs-config ubproject.toml --mapping mapping.json \
  --loss loss.json > chain-trace.json
grep -o '"totals":{[^}]*}' chain-trace.json
```

```text
"totals":{"elements":484,"listed":484}
"totals":{"elements":1285,"listed":1285}
"totals":{"elements":447,"listed":447}
"totals":{"links":484,"carried":484,"ended":7,"started":10}
"totals":{"links":447,"carried":447,"ended":848,"started":13}
```

The specification contains 484 typed values, the exchange file 1,285 and the model 447. The export carries all 484. The model step carries 447, with 848 units ending at this step. The total for ended units includes spelling, so do not subtract it from the count of typed values. If you declare a second input and it differs from the preceding output, the trace stops with `chain_broken`.

### Follow one requirement

Select the same address in all three files to compare the type and text of `RT-SW-001`:

```sh
regen trace --steps chain.json --needs-config ubproject.toml --mapping mapping.json \
  --loss loss.json --select address:/items/RT-SW-001 > RT-SW-001.json
grep -o '"label":"items.RT-SW-001.type","text":"[^"]*"' RT-SW-001.json
grep -o '"label":"items.RT-SW-001.text\[0\].c\[0\]","text":"[^"]*"' RT-SW-001.json
```

```text
"label":"items.RT-SW-001.type","text":"req"
"label":"items.RT-SW-001.type","text":"ot.req"
"label":"items.RT-SW-001.type","text":"requirement"
"label":"items.RT-SW-001.text[0].c[0]","text":"Reject frame age above 2000 microseconds and ti…"
"label":"items.RT-SW-001.text[0].c[0]","text":"Reject frame age above 2000 microseconds and ti…"
"label":"items.RT-SW-001.text[0].c[0]","text":"Reject frame age above 2000 microseconds and ti…"
```

The type changes from `req` to `ot.req` to `requirement`; the text and address stay the same. The excerpt shows only the start of the text. Inspect `RT-SW-001.json` for the links and rules, or add `--trace --explore` to either measurement and open `explore.html` to [follow the requirement](trace.md#see-every-element).

Measure again if you change the specification, mapping or loss policy.

## Write the API elements

If the receiving tool expects a Systems Modeling API element array, convert the checked model with `sysml-json` (included in the default build):

```shell
regen convert --from sysml --to sysml-json --input acquisition-gate.sysml --output api-model
```

ReGen can read its own `api-model/result.sysml.json` array back. Check other tools separately. `--to json` writes the requirements view instead. For ReqIF and RST needs, give each item and top-level package an identifier; see the [element-array profile](agents/formats.md#sysml-v2-element-arrays).
