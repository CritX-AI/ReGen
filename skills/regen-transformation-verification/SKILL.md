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
| Measure | `regen measure --from FORMAT --to FORMAT --input FILE --output DIR` | `regen_measure` |
| Measure | `regen measure --from FORMAT --to FORMAT --cases CASES.json --output DIR` | `regen_measure_set` |
| Trace | `regen trace --from FORMAT --to FORMAT --input FILE` | `regen_trace` |

See [additional commands and tools](references/interfaces.md).

Use the tool when the session offers it and either the server has a root or the bytes are small enough to supply exactly: at most 8 KiB of text a model retypes. Otherwise run the command by the path the workspace selects. Both return the same record. A file that will be bound as evidence is written by a command, never retyped by a model. Expect the command when the output exceeds 64 KiB or the record exceeds `max_result_bytes`.

## Fail closed

Freeze the [claim and oracle](references/claim-and-oracle.md) before running the candidate. Never derive expectations from it. Keep refused, missing and unrun cases in the denominator with their reasons.

Keep originals and expectations outside each dedicated output directory. Bind the executable and enabled features. A build or consumer you cannot run is an unobserved cell, not a pass. A matching inventory does not establish correct values, preserved meaning or release authority.

## Check the delivered run

1. Retain the command, exit, diagnostics, initial and final installation states and delivered bytes. Compare expected values and refusals before reading coverage percentages. Check the prior output after a rejected replacement.
2. Check the [products and relation](references/interfaces.md). Compare each chain layer with the expected digest. For a case set, pin `population.manifest_sha256` with `--expect-population` and inspect each outcome, even on exit 0.
3. For a round trip, state the relation and compare the installed forward product separately. With `--preformat native`, reconstruction uses the formatted input.

For C, C++ or Rust reports, select a reader with `regen map --format` or `regen_map`. Bind sources with `--source URI=FILE` or `sources`. Check test omissions and each property, unwinding assertion and cover result against the original. For CERT, compare `examination` findings with `cert-policy`, `test-discovery` and the cited `assurance-case` revision.

## Compare

Use [cases](references/use-cases.md) and pinned [upstream suites](references/upstream.md) where available. Check both directions separately. For a rendered page, check the delivered artifact and its [consumer](references/consumers.md) instead of demanding an inverse.

Report the relation, [coverage](references/coverage.md), loss, unknowns and first difference. A summary gives counts. For per-element conclusions inspect the original trace or the relevant retained records and [sources](references/sources.md). Distinguish `producer`, `host`, `comparator` and `declared` counts. Do not assign a missing link by inference.

## Related skills

- `regen-convert`: converting, measuring and tracing a transformation before it is verified. https://github.com/CritX-AI/ReGen
- `regen-adapter-engineering`: the candidate under verification, and its measured loop. https://github.com/CritX-AI/ReGen
- `regen-documentation`: guide and site builds, private inspection and editor pairing. https://github.com/CritX-AI/ReGen
