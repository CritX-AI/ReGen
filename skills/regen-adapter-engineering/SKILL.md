---
name: regen-adapter-engineering
description: Implements, extends or reviews a ReGen compiled provider or local executable adapter with exact identity, resource, provenance and failure contracts, and measures the candidate on a frozen set. Use for "write an adapter for this format", "add a provider", "measure my converter".
license: Apache-2.0
---

# ReGen adapter engineering

Start with one input, its expected output and a refusal that matters to the caller. Check the selected build's readers, direct conversions and chains before adding a format or accepting an external candidate.

## Interfaces

| Operation | Command | Tool |
| --- | --- | --- |
| Capabilities | `regen capabilities` | `regen_capabilities` |
| Model | `regen model --format FORMAT` | `regen_model` |
| Model | `regen model --check MODEL.json --elements LIST.json --input FILE` | `regen_model` with `candidate`, `elements`, `source` |
| Rules | `regen rules --check TABLE.json --source-model FILE` | `regen_rules` with `candidate` |
| Measure | `regen measure --from A --to B --input FILE --candidate FILE --output DIR` | `regen_measure` with `candidate` |
| Measure | `regen measure --from A --to B --cases CASES.json --output DIR` | `regen_measure_set` |
| Trace one case | `regen trace --from A --to B --input FILE --candidate FILE` | `regen_trace` |
| Compiled-descriptor | `regen compiled-descriptor --root DIR --package FILE` | None: local files |
| Executable-identity | `regen executable-identity --root DIR --registration FILE --adapter-descriptor FILE` | None: local files |

Use the tool when the session offers it and either the server has a root or the bytes are small enough to supply exactly: at most 8 KiB of text a model retypes. Otherwise run the command by the path the workspace selects. Both return the same record. A file that will be bound as evidence is written by a command, never retyped by a model. Expect the command when the output exceeds 64 KiB or the record exceeds `max_result_bytes`.

## Fail closed

Use only the selected provider and its declared resources. Reject a missing original, a changed binding or an unsupported value at its source location. Bound memory, depth, expansion and writes before spending them. Cancellation and a malformed last record must leave the previous result intact.

## Choose the integration

- **Existing output to assess:** run the candidate separately under the owner's controls. Pass its exact output to `measure --candidate`. For a format ReGen cannot read, supply an element list for that side. This needs no provider registration.
- **New in-process operation:** implement `OperationProvider` in trusted Rust. Bind a descriptor and execution identity, register the provider for the selected nodes and evaluate the plan. `compiled-descriptor` describes the compiled implementation, not an arbitrary plugin.
- **External process:** use the `executable` feature and an explicit registration. `executable-identity` checks the binding without launching the worker. Use the framed protocol for an operation provider. A compiled extension invoking one fixed native worker through `RawInvocation` is a different interface.
- **New built-in format route:** add the reader or writer, its profile and feature, the conversion selection and refusal rules, then expose it to the relevant CLI and MCP consumers. A registration or rule table alone does not extend `regen convert`.

## Select the working model

Match `mode`, `from` and `to` in `conversions[]`. Inspect `representation.model` and `representation.plain` before adding a path. The latter describes file output without evidence. It does not describe inline memory use or imply an inverse. Diagram notations belong to `regen.diagram` under `operations`, not to `conversions[]`.

Write down what the next operation must distinguish. Test two inputs differing in just one of those properties. If both would map to the same intermediate value, keep the missing distinction in the model or in a source-bound record, use a direct reader and writer, or refuse the input. Stream only if all decisions need bounded state. References between arbitrary rows can require a complete domain model or a bounded external sort.

## Build and measure

1. Choose a [compiled provider](references/implementation.md) or an [executable adapter](references/executable-adapters.md). Bind the implementation, formats, limits, resource closure and output declarations. Keep missing, null, false, zero, duplicates and exact numbers distinct.
2. Separate artifact production from optional accounting. Stream rows into a stage. Collect counts for a summary and retain per-unit records only for `complete` or an explicit experiment.
3. Freeze the population, mapping, loss policy and oracle before running the [measurement loop](references/measured-loop.md). Include a boundary case and one input outside the grammar. Compare output independently before examining producer counts.
4. Report accepted and refused cases, unsupported profiles, unknown origins and the first mismatch. Supply exact files for the [verification handoff](references/handoff.md). See the [worked example](examples/worked.md).

## Related skills

- `regen-convert`: built-in conversions, source indexing and report mappings. https://github.com/CritX-AI/ReGen
- `regen-transformation-verification`: the handoff, with an independent extractor and oracle. https://github.com/CritX-AI/ReGen
