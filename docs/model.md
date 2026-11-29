<!-- SPDX-License-Identifier: Apache-2.0 -->
# Turn a specification into a model

```regen-showcase
{"producer":"specification-to-model","layout":"stack"}
```

Take a Sphinx-Needs specification to ReqIF and on to a SysML v2 model, measure each conversion, then follow one requirement from the specification into the model.

The exchange file can restore the specification byte for byte. The model carries a smaller share of the exchange file’s typed values and has no declared inverse. Open its step record to see what each loss policy leaves out.

Install the requirements formats with the dependency versions tested for this release: `cargo install --locked regen-cli --features reqif,rst,sysml-json` ([Install](start.md#install)). The example files are in the repository; run the commands below from a ReGen checkout.

The [release notes](release.md#included-without-full-qualification) say what 2.0.0 tests for these formats and what it does not.

## Take the example

```sh
cp -r examples/transformations/inputs/requirements/projects/medical gate
cd gate
```

`software-requirements.rst` is the specification of an acquisition quality gate: 13 requirements, 13 verification cases and one recorded run. The files beside it are the two the chain produces and three that say what the formats cannot work out alone:

| File | Holds |
| --- | --- |
| `delivery.reqif` | The exchange file for the supplier, made from the specification |
| `acquisition-gate.sysml` | The system model, made from the exchange file |
| `ubproject.toml` | The Sphinx-Needs configuration: needs, fields, link types, the identifier pattern |
| `mapping.json` | What ReqIF needs and the specification lacks (header, timestamp), and which SysML element each type becomes |
| `loss.json` | What a conversion may leave behind |

## Export the specification

```sh
regen measure --from rst-needs --to reqif --input software-requirements.rst --output exchange \
  --inverse --needs-config ubproject.toml --mapping mapping.json --loss loss.json
cmp exchange/result.reqif delivery.reqif
cmp exchange/inverse/result.rst software-requirements.rst
```

```text
Convert: 117 of 117 values, 213 of 213 names, 153 of 153 containers carried; 317 of 330 same value, 484 of 484 same class, 484 of 484 same place, 153 of 153 in order, 111 of 330 same spelling; 7 units not carried; restored: bytes; … rules exercised. Installed exchange/regen-metrics.json.
```

Every value, name and container of the specification reached the exchange file, each at the same place. 13 values were rewritten by a rule that says so: the words of each requirement are wrapped in ReqIF's XHTML `div`. The 7 units not carried are spelling. `restored: bytes`, and both `cmp` print nothing: the exchange file is the one the project keeps, and converting it back gives the specification byte for byte.

## Build the model

```sh
regen measure --from reqif --to sysml --input delivery.reqif --output model \
  --mapping mapping.json --loss loss.json
cmp model/result.sysml acquisition-gate.sysml
```

```text
Convert: 110 of 392 values, 195 of 605 names, 141 of 287 containers carried; 266 of 305 same value, 447 of 447 same class, 447 of 447 same place, 141 of 141 in order, 13 of 305 same spelling; 848 units not carried; … rules exercised. Installed model/regen-metrics.json.
```

| The line says | For this model |
| --- | --- |
| `110 of 392 values … carried` | The requirements, their text and attributes and the verification links reached the model; the rest is ReqIF's own bookkeeping and the recorded run |
| `266 of 305 same value` | 39 values were rewritten by a named rule: `ot.req` reads `requirement`, `ot.test` reads `verification`, and the XHTML markup of each text is rewritten for SysML |
| `447 of 447 same place` | Every carried value sits at the same address: `/items/RT-SW-001/text` in all three files |
| `848 units not carried` | Each one left out under a named policy |

Count them by policy:

```sh
grep -o '"policy":{"id":"[a-z-]*"' model/format-dispositions.json | sort | uniq -c
```

```text
801 "policy":{"id":"format-residue-loss"
37 "policy":{"id":"mapping-exclusion"
10 "policy":{"id":"normalization-loss"
```

801 values only ReqIF has, 37 of the recorded run and its `passed` links, which `mapping.json` leaves out, and 10 units of spelling.

## Follow the chain

Name both steps in one file and ask for the trace of the chain:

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

The first three lines are the three files: 484 typed values in the specification, 1,285 in the exchange file, 447 in the model. The last two are the steps: the export carried all 484, the model step carried 447 and ended 848, the same counts the two measures gave. The second step reads the first step's output, and `chain_broken` stops the trace where a stated input differs from it.

## Follow one requirement

Select the elements of one requirement in every file of the chain:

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

The requirement is a `req` in the specification, an `ot.req` in the exchange file and a `requirement` in the model, and its words arrive unchanged at the same address in each. `RT-SW-001.json` also holds every link between them with the rule that made it and what stayed the same. Add `--trace --explore` to either `measure` command and open `explore.html` to follow it in a browser: [Trace a result to its source](trace.md#see-every-element).

**The lines describe these files.** A different specification, mapping or loss selection gives other counts; measure your own to learn what reaches your model. A count says what ReGen carried and left out, not whether the model is right for your system.

## Write the API elements

With `sysml-json` enabled, generate elements from the requirements view:

```shell
regen convert --from sysml --to sysml-json --input acquisition-gate.sysml --output api-model
```

The element array is `api-model/result.sysml.json`. `--to json` instead writes the requirements view.

A generated array is ReGen's element form of a requirements view. ReGen reads it back; no SysML v2 tool is established to read it as the same model.

For ReqIF and RST needs, give each item and top-level package an identifier; see the [element-array profile and its limits](agents/formats.md#sysml-v2-element-arrays).

## Next

[Build a site from JSON and a template](site.md): the same engine, now turning your data into pages.

Each requirements format, its resources, limits and measured evidence: [Convert and check requirements](requirements.md) and [format profiles](agents/formats.md#requirements-formats) in the agent track.
