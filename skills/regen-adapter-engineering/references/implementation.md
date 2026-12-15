# Implementing a compiled provider

Use this path when ReGen must run a trusted operation inside the host process. Measuring a supplied output does not require compiling that converter into ReGen.

## Source location and portability

All paths below are **ReGen source-root-relative**, not relative to this installed skill. Locate the caller-selected matching ReGen checkout/source distribution and read its applicable instructions first. Do not assume `../../docs` exists beside an installed/bundled skill. If source examples are absent, obtain the matching public source or report the missing source prerequisite; do not invent an installed command. Commands run from that source root unless an explicit `--root` says otherwise. Select the actual binary and enabled features; never silently build, download, register, or execute a provider.

## Choose the existing seam

Read `docs/agents/operations.md`, sections “Package composition”, “Exact source values” and “Build plans and DAG rules”.
- Compiled: implement `regen_core::OperationProvider::{descriptor, invoke}`. `InvocationContext` supplies the frozen invocation, `ArtifactReader`, and cancellation; write only through the declared `OutputSink`. Follow `crates/regen-build/tests/compiled.rs` for a no-JSON, non-UTF-8 two-provider composition, or `crates/regen-build/examples/offline.rs` for the public JSON API.
- Executable: explicitly select `regen-build/executable` or `regen-cli/executable` and read `docs/agents/adapters.md` before implementing transport. It is the same registry/evaluator, not a separate execution model. `executable::RawInvocation` is for compiled extensions calling a fixed native worker; it is not the framed provider protocol.
- Keep optional format parsers/features explicit. Control/report JSON does not require data payloads or configurations to become JSON.

## Bind the exact implementation and plan

Reuse `ProviderRegistry::register(node_scope, provider, execution_identity, &limits)` or `register_executable`, then `bind_node(node_id, evaluation_policy, &limits)` for every node, and ordinary `regen_build::evaluate`. See the declarations in `crates/regen-build/src/lib.rs` and `crates/regen-core/src/lib.rs`.
- Observe package bytes with `PackageIdentity::from_bytes` or `from_reader`, not a caller-asserted hash. Bind separately the exact `descriptor_json` bytes and runtime-closure bytes in `ExecutionIdentity`.
- Retain original source/configuration/declaration/schema/profile/resource bytes, lengths, SHA-256, artifact IDs and roles. Never hash a reparsed/reserialized replacement as the original. Preserve distinct occurrences even when their bytes or physical source are equal.
- Freeze the node's exact `OperationBinding`, profile, config, ordered inputs, resource set, output declarations/cardinalities and effective limits. Include exactly one `evaluation-policy` resource and the matching typed policy. Bind real Parse operations for source and output media/profiles; heterogeneous operands require their own unambiguous parser bindings. Reports instead require the selected exact result schema and its explicit offline dependency closure. A schema ID is not permission to fetch.

## Implement finite, honest execution

Admit capacities and replacement-buffer peaks before allocation; check cancellation and checked arithmetic at read, traversal, expansion, output and report boundaries. Reuse bounded buffers; do not copy entire packages or streams merely to hash/frame them. Propagate reader, sink, cancellation, limit and schema failures without replacing them with success, repaired data or an empty output. End even zero-byte outputs; meet every declared required output and cardinality. A failed sink poisons acceptance even if the provider returns completed. Providers do not choose destination filesystem paths.
- Keep missing, null, false, zero, empty, duplicate occurrences, exact numbers, Unicode scalars and line endings distinct unless the explicitly selected policy authorizes a change.
- Declare conversion/normalization loss with the exact selected loss/configuration resources and affected occurrences. Unsupported types reject with source-bound diagnosis rather than stringification or invented encodings. A selected loss artifact is not independently checked per-unit loss authorization.
- Preserve typed invalid-input, unsupported, dependency-incomplete, limit-exceeded, cancellation and host/protocol failures. Read current CLI exit mapping in `docs/agents/cli.md`, “Exit codes”; do not treat any nonzero exit as the intended negative case.

## Expose provenance without inventing proof

Bind actual invocation bytes (including effective limits), operation, source/output artifact identities, and occurrence/universe/version/span ownership. Validate UTF-8 and CRLF boundaries. Retain unknown locations explicitly; a nullable unit's full-artifact comparison context is not a precise editor navigation span. Provider mappings/diagnostics and host byte/process observations are separate facts. Ordinary evaluation establishes its selected format-validity checks, not independent source coverage or semantic equivalence. Use the existing assurance APIs and the transformation-verification skill's workflow for those separate experiments; a forward provider must not select its own oracle.
