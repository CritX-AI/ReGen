<!-- SPDX-License-Identifier: Apache-2.0 -->

# Convert and check requirements

ReGen maps ReqIF objects and relations to Sphinx-Needs directives and SysML v2 elements. Check both endpoints of each verification link before comparing the reconstructed export with the original.

The synthetic conformance fixtures `set-a` through `set-d` exercise different structural mappings, round trips and loss policies. In `set-d`, one verification case links to two requirements and a recorded run.

```regen-showcase
{"producer":"supplier-export","layout":"stack"}
```

Select a step for its counts or choose **Explore**, then **Element trace**, to follow a value. Compare the [ReqIF to Sphinx-Needs record](../examples/transformations/inputs/requirements/projects/set-d/measure/document/regen-metrics.json) with the model measurement below.

## Take the example

[Install `regen-cli`](start.md#install); the 2.2 default build includes `reqif`, `rst`, `sysml`, and `sysml-json`. Start in a ReGen checkout without an existing `set-d/` directory:

```sh
cp -r examples/transformations/inputs/requirements/projects/set-d set-d
cd set-d
```

`set-d.reqif` holds three specifications: nine requirements, seven verification cases and one recorded run. For `.reqifz`, ReGen installs [bundled attachments](agents/formats.md#reqif) alongside the result. Plain ReqIF keeps references as text without opening sibling files.

Three files control the conversions:

| File | What to check |
| --- | --- |
| `ubproject.toml` | Which directives define needs, their fields and link types, and the identifier pattern. Sphinx-Needs reads the same file |
| `mapping.json` | The header and timestamp to supply when writing ReqIF, the SysML element for each type and which items to omit |
| `loss.json` | Which losses the conversion may accept |

## Compare the verification links

Follow `test_replay_failover_recovery` in both outputs. Check its links to the requirements separately from its link to the test run.

### Write the Sphinx-Needs document

Convert the export with the project’s configuration, mapping and loss policy. Check the first requirement’s identifier and scope:

```sh
regen convert --from reqif --to rst-needs --input set-d.reqif --output document \
  --needs-config ubproject.toml --mapping mapping.json --loss loss.json
head -n 11 document/result.rst
```

```text
Installed document/result.rst. Evidence none from the default: no record kept.
.. _REQ-SRS:

Software requirements
=====================

.. req::
   :id: REQ-R01
   :scope: isolated host demonstrator
   :status: host-tested; target qualification open

   Reject repeated or backward acquisition sequences despite a valid packet CRC.
```

Each specification becomes a section and each requirement a `req` directive with its original identifier. Find the verification case that refers to `REQ-R01` and `REQ-R03`:

```sh
grep -B 1 -A 2 ':id: test_replay_failover_recovery' document/result.rst
```

```text
.. test::
   :id: test_replay_failover_recovery
   :verifies: REQ-R01; REQ-R03
   :passed: run-00001
```

### Build the SysML v2 model

The Sphinx-Needs `test` directive names both requirements under `:verifies:` and the run under `:passed:`. Look up the same case in the model:

```sh
regen convert --from reqif --to sysml --input set-d.reqif --output model \
  --mapping mapping.json --loss loss.json
grep -A 5 "verification <'test_replay_failover_recovery'>" model/result.sysml
```

```text
Installed model/result.sysml. Evidence none from the default: no record kept.
    verification <'test_replay_failover_recovery'> {
        objective {
            verify 'REQ-SRS'::'REQ-R01';
            verify 'REQ-SRS'::'REQ-R03';
        }
    }
```

The mapping turns each `req` into a `requirement` and each `test` into a `verification`. Both `verify` links survive. The mapping excludes the recorded run and its `passed` links, so the model tells you what to verify but not whether the test passed.

## Choose what may be dropped

The model has no place for parts of the ReqIF header, timestamps and datatype definitions. Omit `--loss` to see the first refusal:

```sh
regen convert --from reqif --to sysml --input set-d.reqif --output strict \
  --mapping mapping.json
```

```text
regen: conversion: req_loss_unselected: the target has no place for the header, the definitions and the identifiers of a ReqIF document: … to convert with that loss, write … to a file and pass it with --loss FILE (byte 0)
regen: provider_operation: compiled provider did not complete
```

ReGen writes nothing. Check which losses `loss.json` permits before using it on your own export:

```sh
cat loss.json
```

```text
{
 "format": "regen.requirements-loss/2",
 "residue": "exclude",
 "text": "refuse",
 "computed": "refuse"
}
```

This policy permits only `residue` loss. For each member, `refuse` stops at the first affected value. The alternatives are:

| Member | Setting | Effect | Recorded as |
| --- | --- | --- | --- |
| `residue` | `exclude` | Omits structures specific to the source format | `format-residue-loss` |
| `text` | `reduce` | Keeps the words but drops markup the target cannot express | `rich-text-reduction` |
| `computed` | `authored-only` | Uses explicitly stated values where a Sphinx-Needs build or a ReqIF default would compute others | `authored-values-only` |

## Read what the record says

Measure the model conversion with `--evidence complete` to keep the record for each omission and rewrite:

```sh
regen measure --from reqif --to sysml --input set-d.reqif --output measured \
  --mapping mapping.json --loss loss.json --evidence complete
```

```text
Convert: 74 of 319 values, 133 of 486 names, 97 of 224 containers carried; 182 of 207 same value, 305 of 305 same class, 305 of 305 same place, 97 of 97 in order, 9 of 207 same spelling; 735 units not carried; … rules exercised. Installed measured/regen-metrics.json. Evidence complete from --evidence: measured/regen-evidence.zip (… bytes, SHA-256 …).
```

| The line says | For this file |
| --- | --- |
| `74 of 319 values … carried` | The model keeps requirements, their text and attributes, and verifications. Much of the export describes ReqIF itself |
| `182 of 207 same value` | Of the 74 values and 133 names carried, 25 changed. For example, `ot.req` becomes `requirement`, `ot.test` becomes `verification` and ReqIF paragraphs become SysML text |
| `305 of 305 same place` | Carried elements keep their addresses. For example, the requirement text is at `/items/REQ-R01/text` in both files |
| `735 units not carried` | Each omission has a named policy |

### Distinguish omissions from rewrites

`regen evidence read --expand` writes one row per unit. Count the omissions by policy:

```sh
regen evidence read measured/regen-evidence.zip forward/format-dispositions.json --expand \
  | grep -o '"policy":{"id":"[a-z-]*"' | sort | uniq -c
```

```text
676 "policy":{"id":"format-residue-loss"
49 "policy":{"id":"mapping-exclusion"
10 "policy":{"id":"normalization-loss"
```

Of the 735 omissions, 676 concern ReqIF-specific structures, 49 concern the recorded run and its `passed` links, and 10 concern spelling. To retain the run, review the mapping rather than changing `residue` in the loss policy.

The 25 rewrites are separate: each affected element reached the model under a rule that changed its value. Count those entries:

```sh
regen evidence read measured/regen-evidence.zip forward/format-dispositions.json --expand \
  | grep -o 'rewrites the value' | wc -l
```

```text
25
```

Add `--trace --explore` and open `explore.html` to follow `REQ-R01` from the export into the model: [Trace a result to its source](trace.md#see-every-element).

## Go there and back

Can the Sphinx-Needs document and the mapping reconstruct this export even though the forward conversion omitted ReqIF-specific structures? Request the inverse and compare the files:

```sh
regen measure --from reqif --to rst-needs --input set-d.reqif --output document-back \
  --inverse --needs-config ubproject.toml --mapping mapping.json --loss loss.json --evidence complete
regen evidence read document-back/regen-evidence.zip inverse/result.reqif > back.reqif
cmp set-d.reqif back.reqif
```

```text
Convert: 81 of 319 values, 157 of 486 names, 115 of 224 containers carried; 229 of 238 same value, 354 of 354 same class, 354 of 354 same place, 115 of 115 in order, 85 of 238 same spelling; 686 units not carried; restored: bytes; … rules exercised. Installed document-back/regen-metrics.json. Evidence complete from --evidence: document-back/regen-evidence.zip (… bytes, SHA-256 …).
```

`restored: bytes` and a successful `cmp` show that `inverse/result.reqif` matches this export exactly. ReGen can reconstruct its identifiers, definitions and timestamps from the document and mapping. That explains how 686 units could be absent from the document and still return on the inverse. Measure your own export and check it in the receiving tool ([RG-AoU-1](assumptions.md#ID-RG-AoU-1)).

## Reproduce the example chain

`chain.json` lists the command for each step. First compare the model from the supplier export with the project’s `set-d.sysml`:

```sh
mkdir -p out/measure
regen measure --from reqif --to sysml --input set-d.reqif --output out/measure/model \
  --destination set-d.sysml --trace --mapping mapping.json --loss loss.json --evidence complete
regen evidence read out/measure/model/regen-evidence.zip forward/set-d.sysml > out/model.sysml
cmp out/model.sysml set-d.sysml
```

```text
Convert: … 735 units not carried; … rules exercised. Installed out/measure/model/regen-metrics.json and regen-trace.json. Evidence complete from --evidence: out/measure/model/regen-evidence.zip (… bytes, SHA-256 …).
```

Measure the conversion from the team document back to ReqIF:

```sh
regen measure --from rst-needs --to reqif --input requirements.rst --output rebuilt \
  --destination set-d.reqif --trace --inverse --needs-config ubproject.toml --mapping mapping.json --loss loss.json \
  --evidence complete
regen evidence read rebuilt/regen-evidence.zip forward/set-d.reqif > rebuilt.reqif
cmp rebuilt.reqif set-d.reqif
```

```text
Convert: 81 of 81 values, 157 of 157 names, 115 of 115 containers carried; 229 of 238 same value, 354 of 354 same class, 354 of 354 same place, 115 of 115 in order, 85 of 238 same spelling; 7 units not carried; restored: bytes; 33 of 59 rules exercised. Installed rebuilt/regen-metrics.json and regen-trace.json. Evidence complete from --evidence: rebuilt/regen-evidence.zip (… bytes, SHA-256 …).
```

The two comparisons check different files. The first checks the model. The second checks that `requirements.rst` produces the supplier export byte for byte, so the model step can read either export.

To write the [Systems Modeling API element array](agents/formats.md#sysml-v2-element-arrays) instead of the JSON requirements view, run:

```sh
regen convert --from sysml --to sysml-json --input set-d.sysml --output api-model
```

```text
Installed api-model/result.sysml.json. Evidence none from the default: no record kept.
```

### Compare verification targets

Run the [measurement check](../examples/transformations/README.md#measurement-verification) from the repository root to reproduce the project measurements in scratch. For your own exchange, match the input, mapping and loss rules before comparing each verification case with its target requirement. A changed mapping can redirect a link without changing the count.

See [requirements profiles](agents/formats.md#requirements-formats) for accepted inputs and limits, and [qualification limits](qualification.md#scope-and-assumptions) before relying on an exchange.
