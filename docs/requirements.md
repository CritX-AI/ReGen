<!-- SPDX-License-Identifier: Apache-2.0 -->

# Convert and check requirements

```regen-showcase
{"producer":"supplier-export","layout":"stack"}
```

Each share counts typed values carried from that step’s input. ReGen’s reader, run again on the source, finds every recorded unit. Each unit not carried names its loss policy. Select a step for the breakdown or open **Explore coverage** to follow a value. Read the [ReqIF to Sphinx-Needs record](../examples/transformations/inputs/requirements/projects/satellite/measure/document/regen-metrics.json).

Your requirements arrive as a ReqIF export from DOORS, Enterprise Architect or ReqIF Studio. Your team documents them with Sphinx-Needs and models them in SysML v2. Can one export feed both, and can you see what each file kept? Convert the ReqIF file twice, then read the record.

Install `regen` with the requirements formats and their tested dependency versions: `cargo install --locked regen-cli --features reqif,rst,sysml-json` ([Install](start.md#install)). The example files are in the repository; run the commands below from a ReGen checkout.

The [release notes](release.md#included-without-full-qualification) say what 2.0.0 tests for these formats and what it does not.

If your export is a `.reqifz` archive, unpack it and convert the `.reqif` file. ReGen 2.0.0 does not read the archive. The `.reqif` reader carries attachment references without opening the files they name.

## Take the example

```sh
cp -r examples/transformations/inputs/requirements/projects/satellite satellite
cd satellite
```

`satellite.reqif` holds three specifications: nine requirements, seven verification cases and one recorded run. Three small files beside it say what the formats cannot work out alone:

| File | Says |
| --- | --- |
| `ubproject.toml` | The Sphinx-Needs configuration: which directives are needs, their fields and link types, the identifier pattern. Sphinx-Needs reads the same file |
| `mapping.json` | What a target needs and the source lacks: the ReqIF header and timestamp, and which SysML element each type becomes |
| `loss.json` | What a conversion may leave behind |

## Write the Sphinx-Needs document

```sh
regen convert --from reqif --to rst-needs --input satellite.reqif --output document \
  --needs-config ubproject.toml --mapping mapping.json --loss loss.json
head -n 11 document/result.rst
```

```text
Installed document/result.rst
.. _REQ-SRS:

Software requirements
=====================

.. req::
   :id: REQ-R01
   :scope: isolated host demonstrator
   :status: host-tested; target qualification open

   Reject repeated or backward acquisition sequences despite a valid packet CRC.
```

Each specification became a section, each requirement a `req` directive with its identifier as written. A verification case keeps its links:

```sh
grep -B 1 -A 2 ':id: test_replay_failover_recovery' document/result.rst
```

```text
.. test::
   :id: test_replay_failover_recovery
   :verifies: REQ-R01; REQ-R03
   :passed: run-00001
```

## Build the SysML v2 model

```sh
regen convert --from reqif --to sysml --input satellite.reqif --output model \
  --mapping mapping.json --loss loss.json
grep -A 5 "verification <'test_replay_failover_recovery'>" model/result.sysml
```

```text
Installed model/result.sysml
    verification <'test_replay_failover_recovery'> {
        objective {
            verify 'REQ-SRS'::'REQ-R01';
            verify 'REQ-SRS'::'REQ-R03';
        }
    }
```

The mapping made each `req` a `requirement` and each `test` a `verification`, and left the recorded run out: the model holds what is required and how it is verified.

## Choose what may be dropped

A ReqIF file carries more than any other format can hold: datatype definitions, identifiers for every definition, timestamps, the tool's header. Leave `--loss` out and ReGen stops at the first such value and tells you what to write:

```sh
regen convert --from reqif --to sysml --input satellite.reqif --output strict \
  --mapping mapping.json
```

```text
regen: … "code":"req_loss_unselected", … converting drops it under the policy format-residue-loss, which a run selects by stating residue: exclude in its loss selection; …
…
```

Nothing is written. `loss.json` makes the three choices a conversion between requirements formats can need:

```sh
cat loss.json
```

```text
{
 "format": "regen.requirements-loss/1",
 "residue": "exclude",
 "text": "refuse",
 "computed": "refuse"
}
```

| Member | To allow it | The conversion then | Recorded as |
| --- | --- | --- | --- |
| `residue` | `exclude` | Leaves out what only the source format has | `format-residue-loss` |
| `text` | `reduce` | Keeps the words of rich text the target cannot spell and drops the markup | `rich-text-reduction` |
| `computed` | `authored-only` | Converts the values the file states where a Sphinx-Needs build or a ReqIF default would compute others | `authored-values-only` |

`refuse` stops at the first such value instead.

## Read what the record says

Measure the model conversion:

```sh
regen measure --from reqif --to sysml --input satellite.reqif --output measured \
  --mapping mapping.json --loss loss.json
```

```text
Convert: 74 of 319 values, 133 of 486 names, 97 of 224 containers carried; 182 of 207 same value, 305 of 305 same class, 305 of 305 same place, 97 of 97 in order, 9 of 207 same spelling; 735 units not carried; … rules exercised. Installed measured/regen-metrics.json.
```

| The line says | For this file |
| --- | --- |
| `74 of 319 values … carried` | The requirements, their text, attributes and verifications reached the model; most of the rest is ReqIF's own bookkeeping |
| `182 of 207 same value` | 25 values were rewritten by a rule that says so: `ot.req` reads `requirement`, `ot.test` reads `verification`, and a ReqIF paragraph became a SysML one |
| `305 of 305 same place` | Every carried value sits at the same path: `/items/REQ-R01/text` in both files |
| `735 units not carried` | Each one left out under a named policy |

Count them by policy:

```sh
grep -o '"policy":{"id":"[a-z-]*"' measured/format-dispositions.json | sort | uniq -c
```

```text
676 "policy":{"id":"format-residue-loss"
49 "policy":{"id":"mapping-exclusion"
10 "policy":{"id":"normalization-loss"
```

676 values only ReqIF has, 49 of the recorded run and its `passed` links, which your mapping left out, and 10 units of spelling. The rewritten ones say which rule rewrote them:

```sh
grep -o 'rewrites the value' measured/format-dispositions.json | wc -l
```

```text
25
```

Add `--trace --explore` and open `explore.html` to follow `REQ-R01` from the export into the model: [Trace a result to its source](trace.md#see-every-element).

## Go there and back

The Sphinx-Needs document converts back into ReqIF. Ask for the way back:

```sh
regen measure --from reqif --to rst-needs --input satellite.reqif --output document-back \
  --inverse --needs-config ubproject.toml --mapping mapping.json --loss loss.json
cmp satellite.reqif document-back/inverse/result.reqif
```

```text
Convert: 81 of 319 values, 157 of 486 names, 115 of 224 containers carried; 229 of 238 same value, 354 of 354 same class, 354 of 354 same place, 115 of 115 in order, 85 of 238 same spelling; 686 units not carried; restored: bytes; … rules exercised. Installed document-back/regen-metrics.json.
```

`restored: bytes`, and `cmp` prints nothing: the export came back byte for byte. ReGen derives the identifiers, definitions and timestamps it writes from the document and the mapping, and this file follows that derivation. **The line describes this file.** Measure your own export to learn what returns for it.

## Reproduce the example chain

`chain.json` keeps each step of the example with the command that made it. Run the model step and compare with the file the project keeps:

```sh
mkdir -p out/measure
regen measure --from reqif --to sysml --input satellite.reqif --output out/measure/model \
  --destination satellite.sysml --trace --mapping mapping.json --loss loss.json
cmp out/measure/model/satellite.sysml satellite.sysml
```

```text
Convert: … 735 units not carried; … rules exercised. Installed out/measure/model/regen-metrics.json and regen-trace.json.
```

Measure the conversion from the team document back to ReqIF:

```sh
regen measure --from rst-needs --to reqif --input requirements.rst --output rebuilt \
  --destination satellite.reqif --trace --inverse --needs-config ubproject.toml --mapping mapping.json --loss loss.json
cmp rebuilt/satellite.reqif satellite.reqif
```

```text
Convert: 81 of 81 values, 157 of 157 names, 115 of 115 containers carried; 229 of 238 same value, 354 of 354 same class, 354 of 354 same place, 115 of 115 in order, 85 of 238 same spelling; 7 units not carried; restored: bytes; 33 of 59 rules exercised. Installed rebuilt/regen-metrics.json and regen-trace.json.
```

The rebuilt export is byte for byte the supplier export, so the model step can read either.

To write the [Systems Modeling API element array](agents/formats.md#sysml-v2-element-arrays) instead of the JSON requirements view, run:

```sh
regen convert --from sysml --to sysml-json --input satellite.sysml --output api-model
```

```text
Installed api-model/result.sysml.json
```

## Next

[Turn a specification into a model](model.md): a Sphinx-Needs specification through ReqIF into SysML v2, measured step by step and traced through both.

What each format accepts and refuses, the limits and the measured evidence are in [format profiles](agents/formats.md#requirements-formats) in the agent track.
