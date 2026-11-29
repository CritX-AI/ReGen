---
name: regen-transformation-verification
description: Verifies a ReGen transformation, use-case chain, format conformance, coverage, loss, round trip or CLI, API or browser consumer against independent expectations, without overstating the evidence. Use for "verify this conversion", "check the round trip", "is coverage complete".
license: Apache-2.0
---

# ReGen transformation verification

Verify the requested behaviour through real consumer surfaces and independently fixed expectations. Prefer the existing public experiments, upstream fixtures and curated examples over a new test framework; no CritX product, account, model service or provider discovery is required.

## Interfaces

| Operation | Command | Tool |
| --- | --- | --- |
| Formats, conversions and features of the selected build | `regen capabilities` | `regen_capabilities` |
| Run the forward conversion under test | `regen convert --from FORMAT --to FORMAT --input FILE --output DIR` | `regen_convert` |
| Measure one transformation as a development signal | `regen measure --from FORMAT --to FORMAT --input FILE --output DIR` | `regen_measure` |
| Measure a frozen set of cases | `regen measure --from FORMAT --to FORMAT --cases CASES.json --output DIR` | `regen_measure_set` |
| Follow every element through a transformation | `regen trace --from FORMAT --to FORMAT --input FILE` | `regen_trace` |
| Install a JSON to TOML to JSON round trip with its relation checked | `regen roundtrip --from json --via toml --input FILE --output DIR` | None: it installs both outputs for a person |
| Check installed bytes against a retained inventory | `regen verify-inventory --root DIR --inventory FILE --source ID=FILE` | None: it reads installed files on the host |
| Run a supplied-provider assurance experiment | `regen executable-assure --root DIR --plan FILE --request ID --registration ADAPTER=FILE --adapter-descriptor ADAPTER=FILE --source ID=FILE` | None: it executes a local adapter the owner supplied, a choice made at planning |
| Serve a consumer page to a browser | `regen watch --input DATA.json --template PAGE.html --output DIR --http 127.0.0.1:3000` | None: it serves a loopback listener for a person |
| Run the curated use cases | `python3 examples/transformations/run.py --binary REGEN --work-dir DIR --group core` | None: it runs a selected binary on the curated chains |
| Fetch the pinned upstream suites | `python3 scripts/materialize_upstream.py` | None: it downloads the pinned archives. Run only where the session permits network access; otherwise report the suites as not run, with this command. |
| Run the pinned upstream suites | `python3 scripts/native_ci.py conformance --target TARGET --output DIR` | None: it compiles and tests with Cargo on the selected system |

Use the tool when the session offers it and either the server has a root or the bytes are small enough to supply exactly: at most 8 KiB of text a model retypes. Otherwise run the command by the path the workspace selects. Both return the same record. A file that will be bound as evidence is written by a command, never retyped by a model. Expect the command when the output exceeds 64 KiB or the record exceeds `max_result_bytes`.

## Fail closed

- Never generate, refresh or accept an expected output by running the candidate, its renderer or its normalizer. A generated intermediate is input for the next step, never its oracle.
- Never redefine the population after seeing failures; refused, held, missing and unavailable cells stay in the denominator with their reasons.
- A missing fixture, native tool or feature is a prerequisite or an unobserved cell, never permission to downgrade, skip or fabricate evidence. Building the selected source is routine. Fetching upstream archives needs network access the session permits; an unpinned download or a toolchain install is not.
- If the source of `html-convert` or `xhtml` output is not yours, inspect the output as text or use an isolated browser profile without network access. Report which you did. Run every relevant local check, build and browser check without asking; mark only a check that is genuinely unavailable **not run**, with its exact command and the reason.
- A success in one dimension never fills another: validity, intended relation, source coverage, inversion and consumer behaviour are reported apart.
- No finite corpus, record, digest or green run is whole-release qualification, Domain Acceptance or permission to publish or deploy.

## Steps

Every path is relative to the caller-selected ReGen source root, never to this installed skill.

1. **Freeze the claim and the population** before the candidate runs: operation and profile versions, intended forward relation, equivalence and loss policy, consumer surface, features, limits and the decision it serves. [references/claim-and-oracle.md](references/claim-and-oracle.md).
2. **Bind original bytes and actual execution**: inputs, configurations, declarations, schemas, package, descriptor, invocation, reports and the accepted inventory, by length and SHA-256. Same reference.
3. **Select an independent oracle** before running the candidate, and record what it shares with the candidate. Same reference.
4. **Exercise the curated use cases first** with an explicitly selected binary: [references/use-cases.md](references/use-cases.md).
5. **Use upstream conformance for its own contract only**: the pinned suites, their counts and their held conflicts. [references/upstream.md](references/upstream.md).
6. **Measure source coverage with an independent denominator.** A `regen measure` record is a development signal of the candidate's own run, never this measurement; use it to choose cases and locate differences. [references/coverage.md](references/coverage.md).
7. **Verify each relevant consumer surface**: API, CLI and installation, browser. [references/consumers.md](references/consumers.md).

## Reading a ReGen record as evidence

- `checked_by` says whose statement a number is: `host` recounted it, `producer` is the adapter's own dispositions, `declared` a supplied list, `comparator` a comparison of two artifacts.
- `correlated_parser`: the host read both artifacts with the format's own parser. `no_independent_oracle`: no reference was given. `reference.independence` is `correlated` where this build wrote the output and read the reference, `not_stated` where the producer is unknown.
- `roundtrip.grade` and the round-trip laws show what the declared inverse restored; an inverse that shares a defect with the forward conversion passes them all the same.
- An installed record is bound by its SHA-256 and length; `regen verify-inventory` hashes installed files against the nested `inventory` of a `--json` result and establishes exact bytes, not who produced them.

## Report

Return the bounded claim; exact source, runtime, operation and policy bindings; selected and total denominators; matched, failed, held and missing counts; oracle provenance and correlations; intended loss and errors; retained evidence by digest. List the checks exercised apart from proposed and unexecuted ones and the cells that remain. Never drop cases, retry into a pass, rebaseline expected output or substitute another implementation. [references/sources.md](references/sources.md) holds the full rules and the source map.

## Related skills

- `regen-convert`: converting, measuring and tracing a transformation before it is verified. https://github.com/CritX-AI/ReGen
- `regen-adapter-engineering`: the candidate under verification, and its measured loop. https://github.com/CritX-AI/ReGen
