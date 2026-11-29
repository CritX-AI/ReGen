---
name: regen-adapter-engineering
description: Implements, extends or reviews a ReGen compiled provider or local executable adapter with exact identity, resource, provenance and failure contracts, and measures the candidate on a frozen set. Use for "write an adapter for this format", "add a provider", "measure my converter".
license: Apache-2.0
---

# ReGen adapter engineering

Engineer one bounded adapter against the existing public ReGen interfaces, then measure what it carries on a frozen set of cases. Introduce no other registry, universal data IR, plugin SDK, discovery service or qualification framework; no CritX product, account or model service is a prerequisite.

## Interfaces

| Operation | Command | Tool |
| --- | --- | --- |
| Formats and conversions this build reads | `regen capabilities` | `regen_capabilities` |
| Model of a format this build declares | `regen model --format FORMAT` | `regen_model` |
| Check a candidate model and an element list | `regen model --check MODEL.json --elements LIST.json --input FILE` | `regen_model` with `candidate`, `elements`, `source` |
| Analyse a candidate rule table | `regen rules --check TABLE.json --source-model FILE` | `regen_rules` with `candidate` |
| Measure one candidate output | `regen measure --from A --to B --input FILE --candidate FILE --output DIR` | `regen_measure` with `candidate` |
| Measure a frozen set of cases | `regen measure --from A --to B --cases CASES.json --output DIR` | `regen_measure_set` |
| Trace one case | `regen trace --from A --to B --input FILE --candidate FILE` | `regen_trace` |
| Observe a compiled package's descriptors | `regen compiled-descriptor --root DIR --package FILE` | None: it reads a package path on the host |
| Encode an executable adapter's closure | `regen executable-identity --root DIR --registration FILE --adapter-descriptor FILE` | None: it binds a local executable the owner supplied, a choice made at planning |

Use the tool when the session offers it and either the server has a root or the bytes are small enough to supply exactly: at most 8 KiB of text a model retypes. Otherwise run the command by the path the workspace selects. Both return the same record. A file that will be bound as evidence is written by a command, never retyped by a model. Expect the command when the output exceeds 64 KiB or the record exceeds `max_result_bytes`.

A server started with `regen mcp --root ABS` reads `{"file": PATH}` under that root, so a round of the loop costs paths. With supplied bytes it names each artifact by its role (`input`, `candidate`, `reference`). Executable adapters need a build with the feature `executable` (`executable_unavailable`, exit 3, otherwise) and are never reached through the server.

## Fail closed

- Stop on a missing, rebound or reparsed original; a caller-asserted hash; an undeclared resource, schema or output; a limit admitted after allocation; a failure replaced by success, repaired data or an empty output.
- Keep missing, null, false, zero, empty, duplicate occurrences, exact numbers, Unicode scalars and line endings distinct unless the selected policy authorizes a change. Unsupported types reject with a source-bound diagnosis, never stringification.
- Never download, register or execute a third-party provider the owner did not supply at planning, and never install a toolchain. Building the selected source and running its checks is routine.
- Never produce or refresh a reference or expectation with the candidate, and never delete a rule or a case to raise a share.
- No test, report, metric, inventory hash or catalog entry is qualification, Domain Acceptance or permission to publish.

## Steps

All paths are relative to the caller-selected ReGen source root, never to this installed skill. Locate that source and read its instructions first; a missing source or feature is a reported prerequisite.

1. **Fix the capability boundary.** Name the operation, input and output media and profile versions, accepted grammar and types, config and result schema, source-unit universes, target platforms, intended forward relation, and finite input, output, resource, memory and time bounds. State supported, rejected and unknown cases. Supporting Parse does not imply Index, Compare, inverse or browser support.
2. **Choose the existing seam**: `regen_core::OperationProvider` for a compiled provider, or the explicitly selected `executable` feature for a local worker. [references/implementation.md](references/implementation.md).
3. **Bind the exact implementation and plan**: observed package bytes, exact descriptor and runtime-closure bytes, one node binding per node, one evaluation policy. Same reference.
4. **Implement finite, honest execution**: admit capacities before allocation, check cancellation and arithmetic at each boundary, propagate every failure. Same reference.
5. **For executables, close the runtime and wire boundary**: registration, framing, admission, platform cells. [references/executable-adapters.md](references/executable-adapters.md).
6. **Expose provenance without inventing proof.** Bind actual invocation bytes and source, output and unit ownership; keep unknown locations explicit. A forward provider never selects its own oracle. [references/implementation.md](references/implementation.md).
7. **Measure the candidate on a frozen set**: model, table, frozen cases, the candidate run outside ReGen, `regen measure --cases`, a trace of one case, read in a fixed order. [references/measured-loop.md](references/measured-loop.md). Worked on the shipped INI candidate: [examples/worked.md](examples/worked.md).
8. **Add one consumer path and hand over** to verification with exact proposed or executed commands. [references/handoff.md](references/handoff.md).

## Reading a measurement

- `exercise.undeclared` first: a kind pair the table does not declare; it must be 0.
- Each number with its checker: `host` recounted it, `producer` is the candidate's own account, `declared` rests on a list you supplied, `comparator` compared two artifacts.
- `accounting.reconciled` stays `unknown` over a supplied list: read the unlisted byte runs it shows.
- `agreement.elements` names each address that differs from the reference: `missing`, `kind differs`, `value differs`, `order differs`, `extra`.

## Report

Supported, rejected and unknown capabilities; the exact source, package, descriptor, runtime, resource, operation and output bindings; expected loss and errors; each measured number with its denominator and checker; observed checks apart from unexecuted ones. Report source coverage, semantics, inversion, the intended forward relation, native containment and installation separately.

## Related skills

- `regen-convert`: conversions this build already checks, measured and traced the same way. https://github.com/CritX-AI/ReGen
- `regen-transformation-verification`: the handoff, with an independent extractor and oracle. https://github.com/CritX-AI/ReGen
