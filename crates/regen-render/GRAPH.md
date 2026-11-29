# Read-only graph projections

`regen-core::graph` is browser-independent data, validation, bounded structural path selection and prerequisite-preserving projection. `regen-render` adds the optional `graph` feature, selecting the existing native HTML parser but not Tera, site routing, URL/IDNA, Graphviz, a browser runtime, networking, a scheduler or a store. No new crate or dependency is needed.

## Identity and meaning

A `Graph` declares exactly one layer: capability, planned artifact DAG, observed lineage, domain state or engine-owned observations. Node subjects must match that layer. Engine observations retain their owner binding, exact observation artifact and native ID; ReGen does not turn them into effects or grants. Domain/capability/engine cycles are bounded data, not scheduling instructions. Artifact derivation/dependency cycles reject. Explicit reference relations may cycle, but cannot carry conversion evidence or prerequisites and are excluded from conversion-path traversal and DAG ordering.

Subject `Node.id`, `Transformation.id`, `Edge.id`, input/output port IDs and evidence IDs are explicit identities, never content hashes. Artifact metadata can be identical for two distinct occurrence nodes. No digest-based merging occurs. A first-class transformation occurrence is carried by its participating port edges; repeated use of its ID requires exactly the same operation, profile, ordered resources, loss declarations and capability constraints. Its identity cannot collide with a subject occurrence. The selected node cap covers subject plus distinct transformation occurrences.

Relations distinguish derivation, configuration, template, model, policy and reference edges. The graph layer supplies the planned/observed distinction; changing the display filter never changes it. Capability constraints for inverse, comparator and qualification each retain available/unavailable/unknown/unsupported status, an explicitly nullable exact binding and an explanation. Available constraints require a binding, but even that is a declaration, not an independent qualification result.

Evidence binds an exact transformation occurrence, edge ID, source/destination ports, operation, profile, ordered resource inventory and every input/output artifact occurrence with exact metadata. Evidence cannot substitute an equal-content occurrence, another operation/execution/profile/resource, port role or output. `supported` and `failed` performed-conversion findings are admitted only in the observed artifact lane. A finding remains **supplied evidence**, not verification performed by the graph renderer. Each missing coverage or round-trip dimension is rendered as unknown; absence of loss declarations never means lossless. No path is labeled reversible, admissible or complete merely because it can be drawn.

Graph metadata refers to artifact bytes; validation checks identities and applicability, not the truth or custody of every referenced artifact. A caller that needs those bytes must separately supply and observe them. The example preserves its actual source, result, policy, comparison-record and inverse-counterexample bytes in a separate explicit observation inventory. Its upstream `seed` remains unavailable.

## Bounds, paths and filters

`Bounds::selected(&limits)` derives positive population, total-text and work bounds from existing caller-selected `Limits`. Validation checks cancellation before indexing, unique occurrence/edge/evidence identities, endpoint/prerequisite closure, exact bindings, text limits and artifact DAG acyclicity. Traversals are iterative. Indexes and queues are bounded; there is no recursive or exponential all-path enumeration. Ordered indexes introduce logarithmic lookup/sort costs, not hidden all-pairs scans. Work exhaustion or cancellation is an error, never a seemingly complete result.

`Validated::path(from, to, max_hops, cancellation)` selects one shortest directed derivation/dependency path, tie-breaking by stable edge ID. `selected` carries **separate inventories**: `chain_edges` is the shortest chain in traversal order; `required_edges` and `required_occurrences` are the complete declared conjunctive obligation inventory in stable ID order; `prerequisites` lists every additional explicit prerequisite relation by edge, occurrence and target. Required-edge order is not an execution order. There is no ambiguous/deprecated `edges` path field.

For planned/observed artifact lanes, `closure_scope: artifact_ancestors` includes every non-reference incoming edge and explicit prerequisite of every chain/required occurrence, recursively including off-chain prerequisites and their upstream ancestors. Thus a shortest chain A→C does not hide B→C or an unavailable seed→A. The required occurrence inventory includes available as well as unknown/unavailable/unsupported occurrences; `unavailable` and capability-constraint gaps are separate summaries over that same required population. Artifact cycles reject before any selected path is returned.

For capability/domain/engine lanes, `closure_scope: path_obligations` includes only the chosen transitions and their explicit prerequisites; unrelated incoming alternatives are not conjunctive build requirements. Bounded cycles terminate through visited-node traversal, and reference edges never become conversion paths or required execution edges. A same-source/target path can have an empty chain but still carry artifact ancestor obligations. `unreachable` and `hop_bound` are distinct closed results, not selected paths with fabricated or partial inventories. Cancellation/work exhaustion rejects the entire result, including during closure collection. Every selected path says `admissibility: not_evaluated`; none of these inventories establishes execution, undeclared completeness, reversibility or authority.

Required-edge rows in both HTML views retain exact endpoints, source/destination ports, relation type and transformation occurrence, even for an edge hidden from the selected overview. They link to the full ledger without relying on that link for printed prerequisite topology. The validated graph retains its existing edge-identity admission index as an ID→edge lookup, avoiding repeated whole-graph scans or a second renderer index.

`Validated::project(selected_subject_ids, cancellation)` does not mutate the source. Empty selection shows the complete graph. Otherwise every incoming edge and additional prerequisite of the selected subjects stays present: hidden predecessors become exact-ID boundary stubs with hidden incoming counts. Counts separately cover hidden subjects, transformations and edges. A stub is not an assertion that the hidden upstream closure was inspected. Full and selected views use the same explicit IDs; the native All occurrences link expands the source projection.

## Reading the projection

The screen presents the supplementary occurrence overview and compact projection counts before the exact occurrence/relationship ledger and the full bounded-path inventories. Native in-page links reach the overview, ledger and path/prerequisites directly. The source graph and receipt downloads remain in the footer. There is one ledger, not a second compact dataset; the All occurrences link still expands a filtered projection.

Exact artifact metadata, model/capability/engine bindings, operation/profile/resource bindings and evidence applicability bodies use native `<details>` / `<summary>` disclosures, closed initially. Occurrence labels, IDs, availability and boundary incoming counts stay outside disclosures, as do edge identities, endpoints, ports, relation types, transformation occurrence IDs, additional prerequisite links, declared losses and capability statuses/explanations. Each supplied evidence finding and its dimension remain visible in its disclosure summary, including failed, unknown and unsupported findings; missing coverage and round-trip dimensions remain explicitly unknown. No finding is nested beneath a closed metadata disclosure. Absence of loss declarations does not mean lossless.

The path section is not collapsed. Its shortest chain, unavailable prerequisite closure and capability gaps remain distinct from the complete conjunctive obligation inventory. Required occurrences, exact required edge topology and additional prerequisite relations stay rendered in both full and filtered HTML, independently of the overview. Stable occurrence/edge anchors remain outside closed content, so native links never depend on opening a disclosure.

All disclosed content is already in the offline HTML: no JavaScript, network request or automatic execution reveals it. Native summaries support keyboard operation and visible focus, with touch-sized controls and wrapping metadata at narrow widths. Print CSS exposes every disclosure even when closed on screen, retaining the full artifact/resource/evidence metadata and complete declared prerequisite inventory; only navigation and the supplementary diagram are omitted. This changes presentation order and initial disclosure state, not graph identities, schemas, reports, counts or evidence meaning.

## Ordinary provider and shipped schemas

The graph provider uses `OperationProvider`, exact `ExecutionIdentity`, `PackageIdentity` observation, the ordinary reader/sink seam and the caller's selected offline schema resources. It does not register another evaluator or resolver. Applications compose it with `regen_build::json::CompiledRegistration` and `json::with_registry`.

The new leaf contracts are explicitly versioned, not additions to the frozen common wire schema:

- `urn:regen:graph:data:1`: `graph.schema.json`, `regen.graph/1` graph data.
- `urn:regen:graph:config:1`: `graph-config.schema.json`, closed render or zero-output Parse configuration.
- `urn:regen:graph:results:1`: `graph-results.schema.json`, complete nonrecursive projection/payload report.

Supply the exact common schema, profile inventory and all three graph schemas as schema resources. Their references are only to those supplied resources and local definitions. Schema IDs never authorize fetching. The host owns selected-schema admission and exact closure resolution. Duplicate-key JSON is rejected by the existing source-aware JSON parser before serde decoding.

Render configuration selects `bounds`, `selected` subject IDs and required-nullable `path`. The provider accepts one exact graph-data operand plus an exact config artifact. It checks the complete output declaration set and finishes graph/render validation **before** beginning any stream.

`plan_outputs()` predeclares these five outputs:

| Artifact ID | Destination | Meaning |
| --- | --- | --- |
| `graph-full` | `index.html` | Full accessible HTML ledger and supplementary SVG |
| `graph-filtered` | `filtered.html` | Selected subjects plus explicit prerequisite boundaries |
| `graph-overview` | `graph.svg` | Supplementary standalone occurrence/transformation diagram |
| `graph-data` | `graph-data.json` | Exact input graph bytes, distinct output identity |
| `graph-report` | `regen-graph.json` | Source/config binding, full/filter projections, path result and exact payload receipts |

The report binds all four payloads by full artifact metadata and destination, excluding itself to avoid a hash cycle. The ordinary host's final inventory includes the report as well. HTML/SVG origins are `generated_graph_projection`; the data copy is `exact_input_copy`. There are no guessed source spans or line numbers. SVG uses the existing opaque-copy profile: it is not advertised as independently XML-grammar-qualified. HTML is admitted through the existing native parser. Receipt binding is not evidence of an unperformed inverse, independent coverage run or browser check.

The report artifact's media profile is `profile()` (`regen-graph-g01`), exactly the Render operation profile registered in the descriptor, following the ordinary site provider convention. Its independently bound **result schema** remains `result_profile()` (`urn:regen:graph:results:1`). These bindings serve different roles and are not interchangeable. Parse validation has exactly three input profiles: graph data, HTML and opaque SVG; report bytes use ordinary selected result-schema admission, not an obsolete Report-as-data Parse alternative. The graph result's document-root reference to the explicitly supplied graph-data schema is resolved only by the shared offline closure; the renderer neither duplicates the data schema nor supplies another resolver.

## Example and verification

Run the ordinary provider example and its behavioral checks:

```sh
cargo test -p regen-core --test graph
cargo test -p regen-render --no-default-features --features graph --test graph
cargo run -p regen-render --no-default-features --features graph --example graph_consumer -- NEW_DIRECTORY
```

These commands produce local evidence for the selected source and feature set; they do not grant release acceptance.

The executable refuses an existing directory, observes its actual executable package bytes, writes explicit physical source/schema/config/declaration files, opens their held handles with `HostRoot::open_artifacts`, and supplies a caller-named `payload-spool` via `HostRoot::payload_store`. It composes the ordinary provider registry, evaluates the ordinary BuildPlan, compares every report receipt against `AcceptedArtifact::read_bytes`/`read_at`, installs with the ordinary host and compares installed bytes. It emits `evaluation.json`, `final-inventory.json`, source and observation inventories and actual negative-case graph bytes/results. There is no implicit assurance temp directory or obsolete capture API.

The sample executes local byte concatenation A and B to C. A and B deliberately share complete artifact metadata but have different occurrence IDs and destination input ports. Selecting C keeps A/B as boundaries and reports the hidden upstream seed edge/count. Its path reports shortest `chain_edges: [A-C]` separately from `required_edges: [A-C, B-C, seed-A]`, `required_occurrences: [A, B, C, seed]` and the A-C/B-C additional prerequisite relations; the seed remains explicitly unavailable even in the selected view. Coverage is explicitly unknown; an actual example byte comparison against an inverse missing a trailing newline is failed. Separate negative graphs preserve an artifact cycle and equal-content occurrence substitution. Hop exhaustion and missing directed paths remain separate results. Tests also cover off-chain prerequisite ancestors, same-endpoint paths, domain/engine cycle restrictions, reference exclusion, stable inventories under source reordering and cancellation during closure collection.

**Check it.** Open the installed `graph/index.html` and `graph/filtered.html`: keyboard-only links/disclosures and skip link; selected/full filter navigation; exact A/B occurrences and boundary counts; failed/unknown evidence; 320px layout and zoom; offline/no-JS navigation; print preview with all disclosure contents. The HTML ledger is complete without SVG, script or network resources. The SVG is hidden at narrow widths and in print, not substituted for the ledger. Labels and arbitrary URI-like strings are escaped inert text; only renderer-owned relative/fragment links are active. No evidence URI is executed, fetched or turned into an editor command.

Retain per-build source, artifact, target and observed consumer results separately. Domain Acceptance and external action authority remain outside this component.
