---
name: regen-transformation-verification
description: Verifies a ReGen transformation, use-case chain, format conformance, coverage, loss, round trip or CLI, API or browser consumer against independent expectations, without overstating the evidence. Use for "verify this conversion", "check the round trip", "is coverage complete".
license: Apache-2.0
---

# ReGen transformation verification

Check a conversion against a fixed population and an independent expected result. Distinguish value preservation from exact byte recovery.

## Interfaces

| Operation | Command | Tool |
| --- | --- | --- |
| Capabilities | `regen capabilities` | `regen_capabilities` |
| Convert | `regen convert --from FORMAT --to FORMAT --input FILE --output DIR` | `regen_convert` |
| Measure | `regen measure --from FORMAT --to FORMAT --input FILE --output DIR` | `regen_measure` |
| Measure | `regen measure --from FORMAT --to FORMAT --cases CASES.json --output DIR` | `regen_measure_set` |
| Trace | `regen trace --from FORMAT --to FORMAT --input FILE` | `regen_trace` |
| Roundtrip | `regen roundtrip --from json --via toml --input FILE --output DIR` | None: local files |
| Verify-inventory | `regen verify-inventory --root DIR --inventory FILE --source ID=FILE` | None: local files |
| Evidence | `regen evidence unpack DIR/regen-evidence.zip --output DIR` | None: local files |
| Executable-assure | `regen executable-assure --root DIR --plan FILE --request ID --registration ADAPTER=FILE --adapter-descriptor ADAPTER=FILE --source ID=FILE` | None: local files |
| Watch | `regen watch --input DATA.json --template PAGE.html --output DIR --http 127.0.0.1:3000` | None: local service |
| Run the curated use cases | `python3 examples/transformations/run.py --binary REGEN --work-dir DIR --group core` | None: local files |
| Fetch the pinned upstream suites | `python3 scripts/materialize_upstream.py` | None: requires network access |
| Run the pinned upstream suites | `python3 scripts/native_ci.py conformance --target TARGET --output DIR` | None: local files |

Use the tool when the session offers it and either the server has a root or the bytes are small enough to supply exactly: at most 8 KiB of text a model retypes. Otherwise run the command by the path the workspace selects. Both return the same record. A file that will be bound as evidence is written by a command, never retyped by a model. Expect the command when the output exceeds 64 KiB or the record exceeds `max_result_bytes`.

## Fail closed

Freeze the [claim and oracle](references/claim-and-oracle.md) before running the candidate. Never derive expectations from it. Keep refused, missing and unrun cases in the denominator with their reasons.

Keep originals and expectations outside each dedicated output directory. Bind the executable and enabled features. A build or consumer you cannot run is an unobserved cell, not a pass. A matching inventory does not establish correct values, preserved meaning or release authority.

## Check the delivered run

1. Retain the command, exit, diagnostics, initial and final installation states and delivered bytes. Compare expected values and refusals before reading coverage percentages. Check the prior output after a rejected replacement.
2. For direct conversion, distinguish the product from `regen-summary.json` and `regen-evidence.zip`. For `convert --via` use `--evidence none`; compare each layer digest and ordered mode from `--json`. A separate `trace --steps` examines a separate run. For a supplied candidate, `measure` compares addresses without executing it.
3. For a set, pin `population.manifest_sha256` with `--expect-population` after freezing the inputs and references. Check expected outcomes separately: a set can contain refusals or held cases even on exit 0; missing cases, measurement failures, or violated `expect` predicates still install the records and exit 4 (`isError: true` in MCP).
4. For `roundtrip`, name the relation. To check a TOML-derived JSON projection, use `--from toml --via json --relation toml-values` and compare the installed `forward.json` to your expected projection. The relation checks exact TOML types, number spellings and order, not source bytes or adapter invertibility. With `--preformat native`, the reconstruction is checked against **formatted** input; compare against the original separately if that is the claim.

## Compare

Use [cases](references/use-cases.md) and pinned [upstream suites](references/upstream.md) where available. Check both directions separately. For a rendered page, check the delivered artifact and its [consumer](references/consumers.md) instead of demanding an inverse.

Report the relation, [coverage](references/coverage.md), loss, unknowns and first difference. A summary gives counts. For per-element conclusions inspect the original trace or the relevant retained records and [sources](references/sources.md). Distinguish `producer`, `host`, `comparator` and `declared` counts. Do not assign a missing link by inference.

## Related skills

- `regen-convert`: converting, measuring and tracing a transformation before it is verified. https://github.com/CritX-AI/ReGen
- `regen-adapter-engineering`: the candidate under verification, and its measured loop. https://github.com/CritX-AI/ReGen
- `regen-documentation`: guide and site builds, private inspection and editor pairing. https://github.com/CritX-AI/ReGen
