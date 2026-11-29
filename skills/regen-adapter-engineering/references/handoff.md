# Consumer path, handoff and completion

## Add one meaningful consumer path and verification handoff

Reuse `examples/transformations/cases.json`, `run.py`, and independently authored expectations for curated CLI use cases; feed each actual intermediate into the next operation. For adapters, reuse the public API fixtures and the native adapter tests mapping/CLI preparation in `docs/agents/adapters.md`, “Conformance commands” and “Regression mapping”. Select only applicable cases plus the actual changed boundary, not a whole-release campaign. Run these checks without asking; return the exact command and an explicit unexecuted status only for a check that is genuinely unavailable.

## Completion rules

Deliver the functioning adapter and all affected declarations/callers/docs within the assigned scope, with no hidden fallback or compatibility shim. Report supported/rejected/unknown capabilities; exact source, package, descriptor, runtime, resource, operation and output bindings; expected loss/error behavior; and observed versus unexecuted checks. Report source coverage, semantics, inversion, intended forward relation, native containment and installation separately. No authored test, passing report, metrics record, inventory hash or adapter catalog declaration establishes qualification, Domain Acceptance, or publication authority.

## Verified-source reference map

These are source references, not claims that checks have run:

- `crates/regen-core/src/lib.rs`: `InvocationContext`, `OperationProvider`, `ArtifactReader`, `OutputSink`, `Limits`.
- `crates/regen-build/src/lib.rs`: `descriptor_json`, `ProviderRegistry::{register, register_executable, bind_node}`.
- `docs/agents/operations.md`: exact-source API, resource/policy/parser/report binding.
- `docs/agents/assurance.md`: independent assurance.
- `docs/agents/cli.md` and `docs/agents/installation.md`: CLI exits, inventory verification and installation/recovery.
- `docs/agents/adapters.md`: registration `/2`, native profiles, framed transport, exact CLI/API composition, preparation commands and native adapter tests.
- `docs/agents/formats.md`: frozen config/report seam, checked conversion/loss, correlated observers and pinned upstream sources.
- `docs/agents/metrics.md`: `regen rules`, `regen model`, `regen measure`, the metric catalogue, the record contracts and what a metric establishes.
- `docs/agents/mcp.md`: optional `regen mcp` server, its tools and limits, the development loop by starting point and what stops gaming.
- `examples/transformations/README.md`, `cases.json`, `run.py`: actual curated CLI, immutable source/intermediate custody, independently authored expectations and precise rejection checks.
