# Read-only graph projections

Use `regen-core::graph` to find a shortest path and inspect the other inputs it
requires. For example, a path from A to C can be one edge long even when C also
needs B and A depends on an unavailable seed. Filtering the graph keeps those
dependencies visible.

Validation, bounded path selection and projection need no browser. Enable
`graph` in `regen-render` for HTML and SVG. It uses the existing native HTML
parser without adding a dependency on Tera, site routing, URL/IDNA, Graphviz,
a browser runtime, networking, a scheduler or a store.

## Identity and meaning

A `Graph` declares exactly one layer: capability, planned artifact DAG, observed lineage, domain state or engine-owned observations. Node subjects must match that layer. Engine observations retain their owner binding, exact observation artifact and native ID; ReGen does not turn them into effects or grants. Domain/capability/engine cycles are bounded data, not scheduling instructions. Artifact derivation/dependency cycles reject. Explicit reference relations may cycle, but cannot carry conversion evidence or prerequisites and are excluded from conversion-path traversal and DAG ordering.

Assign explicit `Node.id`, `Transformation.id`, `Edge.id`, input/output port IDs
and evidence IDs. These identify occurrences, not content. Two occurrences can
share every artifact metadata field without merging.

Participating port edges identify their transformation. Reuse its ID only for
the same operation, profile, ordered resources, loss declarations and capability
constraints. The ID cannot collide with a subject occurrence. Count both
subjects and distinct transformations against the selected node cap.

### Interpret supplied findings

Relations distinguish derivation, configuration, template, model, policy and reference edges. The graph layer supplies the planned/observed distinction; changing the display filter never changes it. Capability constraints for inverse, comparator and qualification each retain available/unavailable/unknown/unsupported status, an explicitly nullable exact binding and an explanation. Available constraints require a binding, but even that is a declaration, not an independent qualification result.

Evidence binds an exact transformation occurrence, edge ID, source/destination ports, operation, profile, ordered resource inventory and every input/output artifact occurrence with exact metadata. Evidence cannot substitute an equal-content occurrence, another operation/execution/profile/resource, port role or output. `supported` and `failed` performed-conversion findings are admitted only in the observed artifact lane. A finding remains **supplied evidence**, not verification performed by the graph renderer. Each missing coverage or round-trip dimension is rendered as unknown; absence of loss declarations never means lossless. No path is labeled reversible, admissible or complete merely because it can be drawn.

Graph metadata refers to artifact bytes; validation checks identities and applicability, not the truth or custody of every referenced artifact. A caller that needs those bytes must separately supply and observe them. The example preserves its actual source, result, policy, comparison-record and inverse-counterexample bytes in a separate explicit observation inventory. Its upstream `seed` remains unavailable.

## Bounds, paths and filters

`Bounds::selected(&limits)` derives positive population, total-text and work bounds from existing caller-selected `Limits`. Validation checks cancellation before indexing, unique occurrence/edge/evidence identities, endpoint/prerequisite closure, exact bindings, text limits and artifact DAG acyclicity. Traversals are iterative. Indexes and queues are bounded; there is no recursive or exponential all-path enumeration. Ordered indexes introduce logarithmic lookup/sort costs, not hidden all-pairs scans. Work exhaustion or cancellation is an error, never a seemingly complete result.

`Validated::path(from, to, max_hops, cancellation)` selects one shortest
directed derivation or dependency path, breaking ties by stable edge ID.
Read the separate inventories in `selected` according to the question:

| Question | Inventory |
| --- | --- |
| Which edges connect the endpoints? | `chain_edges` in traversal order |
| What does that chain require? | `required_edges` and `required_occurrences` in stable ID order, not execution order |
| Which extra prerequisites were declared? | `prerequisites` by edge, occurrence and target |

There is no combined `edges` path field.

### Determine which prerequisites count

For planned/observed artifact lanes, `closure_scope: artifact_ancestors` includes every non-reference incoming edge and explicit prerequisite of every chain/required occurrence, recursively including off-chain prerequisites and their upstream ancestors. Thus a shortest chain A→C does not hide B→C or an unavailable seed→A. The required occurrence inventory includes available as well as unknown/unavailable/unsupported occurrences; `unavailable` and capability-constraint gaps are separate summaries over that same required population. Artifact cycles reject before any selected path is returned.

For capability, domain and engine layers, `closure_scope: path_obligations`
includes only the chosen transitions and their explicit prerequisites. Other
incoming edges represent alternatives. Tracking visited nodes bounds traversal
through cycles. Reference edges never become conversion paths or required
execution edges.

A path from an artifact to itself can have an empty chain and still require
ancestors. Distinguish `unreachable` from `hop_bound`: neither returns a
selected path or partial inventory. Cancellation or work exhaustion rejects
the entire result, even during closure collection. Every selected path reports
`admissibility: not_evaluated`. The inventories establish neither execution nor
reversibility, authority or completeness beyond the declarations.

### Filter without losing prerequisite identities

Required-edge rows in both HTML views retain exact endpoints, source/destination ports, relation type and transformation occurrence, even for an edge hidden from the selected overview. They link to the full ledger without relying on that link for printed prerequisite topology. The validated graph retains its existing edge-identity admission index as an ID→edge lookup, avoiding repeated whole-graph scans or a second renderer index.

`Validated::project(selected_subject_ids, cancellation)` does not mutate the source. Empty selection shows the complete graph. Otherwise every incoming edge and additional prerequisite of the selected subjects stays present: hidden predecessors become exact-ID boundary stubs with hidden incoming counts. Counts separately cover hidden subjects, transformations and edges. A stub is not an assertion that the hidden upstream closure was inspected. Full and selected views use the same explicit IDs; the native All occurrences link expands the source projection.

## Reading the projection

Use the in-page links to move from the overview and projection counts to the
occurrence and relationship ledger or directly to the path and prerequisites.
**All occurrences** expands the filtered projection of the same ledger. The
footer links to the source graph and receipts.

Open the native `<details>` / `<summary>` disclosures for artifact metadata,
model, capability and engine bindings, operation profiles, resources and
evidence applicability. With disclosures closed, you can still read occurrence
labels, IDs, availability and incoming boundary counts. Edges show their IDs,
endpoints, ports, relation types, transformation IDs, extra prerequisites,
declared losses and capability statuses with explanations.

Each evidence summary shows the dimension and finding, including failures,
unknowns and unsupported cases. Missing coverage and round-trip dimensions
remain unknown. An empty loss declaration does not mean lossless.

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

### Match the report to the installed payloads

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

Choose a new directory; the executable refuses an existing one. It observes
its own package bytes, writes the source, schema, configuration and declaration
files, opens them with `HostRoot::open_artifacts` and supplies a caller-named
`payload-spool` via `HostRoot::payload_store`.

The example registers the provider, evaluates the ordinary BuildPlan and
compares every report receipt with `AcceptedArtifact::read_bytes`/`read_at`.
It then installs through the ordinary host and compares the installed bytes.
Inspect `evaluation.json`, `final-inventory.json`, the source and observation
inventories and the negative-case graphs and results.

### Compare the shortest chain with the required inputs

The sample concatenates A and B to produce C. A and B share complete artifact
metadata but have different occurrence IDs and destination input ports.
Selecting C keeps both boundaries and reports the hidden upstream seed edge
and count. Compare `chain_edges: [A-C]` with `required_edges: [A-C, B-C, seed-A]`,
`required_occurrences: [A, B, C, seed]` and the A-C/B-C prerequisite relations.
The seed remains unavailable even in the selected view.

Coverage is unknown. The inverse omits a trailing newline, so its byte
comparison fails. Separate negative graphs preserve an artifact cycle and
an equal-content occurrence substitution. Tests distinguish hop exhaustion
from a missing directed path and cover off-chain ancestors, same-endpoint
paths, domain and engine cycle restrictions, reference exclusion, stable
inventories under source reordering and cancellation during closure collection.

**Check it.** Open the installed `graph/index.html` and `graph/filtered.html`: keyboard-only links/disclosures and skip link; selected/full filter navigation; exact A/B occurrences and boundary counts; failed/unknown evidence; 320px layout and zoom; offline/no-JS navigation; print preview with all disclosure contents. The HTML ledger is complete without SVG, script or network resources. The SVG is hidden at narrow widths and in print, not substituted for the ledger. Labels and arbitrary URI-like strings are escaped inert text; only renderer-owned relative/fragment links are active. No evidence URI is executed, fetched or turned into an editor command.

Retain per-build source, artifact, target and observed consumer results separately. Domain Acceptance and external action authority remain outside this component.
