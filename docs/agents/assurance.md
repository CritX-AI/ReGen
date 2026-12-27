<!-- SPDX-License-Identifier: Apache-2.0 -->
# Assurance experiments

> **Agent track.** Exact contracts for coding agents and integrators. To get ReGen running, read [Getting started: installing ReGen](../start.md).

A round trip can restore the original bytes even when the forward operation changed a value incorrectly. To check the forward result, specify its expected relation independently. Fix the population, expected outcomes and bytes each checker needs before execution.

Here F denotes the forward operation, I the inverse and C the comparator. F produces primary output P and any support output S. I produces the reconstruction Xprime.

## Scope of the assurance case

[ReGen’s assurance case](../qualification.md#read-the-assurance-case) links the supported goals to their fixtures and checks. The guide builder compares every solution's source path and SHA-256 with the retained file. A test file describes a check. A run record identifies what ran and how it ended.

Compare the fixtures with your intended population ([RG-AoU-6](../assumptions.md#ID-RG-AoU-6)). A successful experiment covers its stated relation, not the receiving application's interpretation ([RG-AoU-1](../assumptions.md#ID-RG-AoU-1)).

### When an experiment is needed

For a forward conversion, inspect the target bytes against the chosen profile. For a round trip, compare the reconstructed file under the selected relation. For a one-way render, inspect the installed page, its links and downloads or the exported figure. An evidence level controls retention; a ZIP alone supplies no independent comparison.

For an independent inverse, semantic comparator or domain oracle, call [`regen_build::assurance::evaluate_bound`](../../crates/regen-build/src/assurance.rs). Supply the precommitted plan, bound resources, registered providers, extractors and the expected relation. Compare mapped spans in their original artifacts, where their enclosing grammar is available. See [Choosing the comparison](evidence.md#choosing-the-comparison).

### Numeric decision evidence

A passing round trip establishes the selected relation. A threshold decision also depends on the receiver's number parser and arithmetic.

1. Record the expression, units, comparison operator, threshold, numeric spellings and rounding rules with the bound input bytes.
2. Recompute the operands from the originating data independently. Use an exact integer or `Decimal` parser with enough precision for the expression. Python's default `tomllib` float reader can round a nonzero decimal to zero, and a binary64 reader can turn `9007199254740993` into `9007199254740992`.
3. Compare the receiver's parsed operands and decision with the independent result. Retain the receiver version, parser settings, input bindings and both results. Block the decision on any disagreement. If `receiver_hazards.binary64_inexact > 0` or `receiver_hazards.unchecked_numbers > 0`, require verified exact parsing in the deployed receiver even when the verdicts agree.

See [TOML projection into JSON](cli.md#check-a-toml-projection-into-json) for the readback commands and offsets.

## Entry points

`regen_build::assurance::evaluate_bound(plan, exact_manifest_bytes, request_id, reader, registry, cancellation)` uses the exact frozen `BuildPlan` as its experiment manifest. It reads the common `Platform` artifact (role `platform`) from F's resource set, so files and CLI use one selection.

| Task | Entry point |
| --- | --- |
| Supply `ExperimentPlatform` explicitly | `evaluate` |
| Retain [failed-stage evidence](#failed-stage-evidence) | `evaluate_observed`, `evaluate_bound_observed` |
| Run [cases](#case-manifests-and-bounded-populations) or [activities](#activity-specifications) | `execute_case_manifest`, `execute_case_manifest_with_activities` |
| Enumerate and reconcile [witnesses](#witness-populations) | `witness_population`, `reconcile_witness_population` |
| Select providers on the [CLI](#supplied-provider-cli) | `regen executable-assure` |

`AssuranceEvaluation` exposes `forward`, optional `reconstruction`, `dimensions`, `measurements`, `byte_observations`, `coverage`, retained byte-bound `evidence`, and exact frozen `AssuranceReport` bytes (`report_json()`). Extra host details go in evidence artifacts, not invented shared report fields.

- One ordinary `ProviderRegistry`, artifact reader, `OperationProvider`, declarations and bounded sinks: no second registry, generic data IR, model-specific callback, installation destination, implicit provider discovery or producer-selected comparator.
- Needs neither `json` nor `executable` feature; JSON here is closed control/report metadata, not a data parser.
- Every attempt, successful or rejected, carries native `provider_diagnostics` companion ([Provider diagnostics](operations.md#provider-diagnostics)).

## Experiment plan and stages

Each stage is an adapter node with exact operation/profile/configuration, resource closure, input-port inventory, output declarations and finite limits. Before F, the host captures all externally supplied bytes and admits the selected bindings. Manifest, auxiliary contexts and inventory choices stay in evidence.

- `forward`: F; owns `evaluation-policy` and `platform` resources; declares P/S and its reports.
- `extractor`: independent original-source Index operation.
- `output-extractor`, `reconstruction-extractor`: independent source-unit extraction of P/S and of reconstruction.
- `inverse`: I over only declared codec P or P+S and its own pinned closure.
- `comparator`: independently selected C; original/reconstructed semantics under bound equivalence policy.
- `oracle`: independently selected forward/domain relation checker.
- `mapping-comparator`: contextual Compare operation for proposed per-unit mappings/policy obligations.
- `extractor-N`, `output-extractor-N`, `reconstruction-extractor-N` (N canonical decimal above zero): extra single-artifact contexts whose ports select exact artifact before execution. `span:null` units require one: multi-artifact unscoped nullable ledger gets no ownership from opaque ID or path.

### Admit the plan before execution

Bind exact frozen configuration shapes, schemas, output declarations and format validators. The bounded schema interpreter admits closed offline extension schemas by their bytes, without a first-party ID allowlist. It does not resolve general Draft 2020-12 schemas over the network.

Select the result schema or definition explicitly for an untagged `DimensionResult`. The common dispatcher uses format discriminators and never guesses from shape.

The host admits static inverse codec port IDs, roles and declared cardinality before F. It separately checks the actual output inventory and cardinality after F.

## Report roles and fields

Use the stage to identify who made a statement. F reports its dispositions; extractors supply the populations against which to check them.

- `output-inventory` (`forward`): frozen `OutputInventory`; `entries` covers primary/support only. Payload disclosures may name any accepted output, reports included; no report inventories itself.
- `dispositions` (`forward`): frozen `DispositionRecord[]` or [compact carrier](#compact-carriers).
- `provenance` (`forward`): F provenance, including `Copy` edges.
- `source-units` (`extractor`; the other extraction stages): frozen `UnitRef[]` or schema-bound compact carrier.
- `empty-inventories` (Index): required for a genuinely empty selected `domain_obligations` or `program_branches` universe. The `format:"regen.empty-source-inventories/1"` object binds the exact input `artifact`, extraction `configuration` and `universes` rows of `universe` and `universe_version`. An empty list is valid when no selected universe was empty. The provider's bound result schema must admit the same object as `regen_core::EMPTY_INVENTORIES_SCHEMA_BYTES` (`urn:regen:source:empty-inventories:1`). This evidence accompanies the unchanged `UnitRef[]`; never invent a branch or root.

### Comparison reports and host receipts

- `comparison`, `checked-mappings` (`mapping-comparator`): predeclared.
- `checked-policy-dispositions` (`mapping-comparator`): optional; if present, exactly one required report; closed array of unchanged frozen `DispositionRecord` objects.
- `host-validation-failure` (host): existing `ValidationFailure` shape; binds checking stage, phase, subject and stage invocation SHA-256.
- `regen.invocation-report-evidence/1` (host receipt): binds exact invocation, disposition and admitted report identities.
- `case-activity-observations` (host): complete JSON array with observed length and SHA-256.

### Compact carriers

Select a compact-capable operation explicitly. Compact carriers preserve the populations, unknowns, original report bytes and logical `UnitRef`/`DispositionRecord` shapes. Aggregate counts cannot replace lexical leaves.

- Source units: report `["regen.source-units.compact/2", artifact, universe_version, ...rows]`, row `[universe_code, occurrence, [start,end] or null, path]`. Bind `urn:regen:compact-source-units:2` on descriptor/declaration result; supply actual `regen_core::COMPACT_SOURCE_UNITS_SCHEMA_BYTES` plus common schema as explicit Schema resources. Complete exact single-artifact input supplies shared span ownership.
- Dispositions: report `["regen.dispositions.compact/2", universe_version, source_artifacts, output_artifacts, reasons, ...rows]`, row `[source_reference, disposition, output_references, policy or null, reason_index]`. Selected result schema must admit `urn:regen:compact-dispositions:2`; exact `regen_core::COMPACT_DISPOSITIONS_SCHEMA_BYTES` plus common schema go in resource closure. Each dictionary keeps complete `ArtifactRef` metadata and resolves only against independently admitted source/output owners.
- Universe codes `0..5`: `0` source bytes, `1` lexical/trivia, `2` syntax, `3` typed values, `4` domain obligations, `5` program branches.
- Unit identity: `regen_core::unit_identity` reconstructs unchanged full `regen.unit/1` SHA-256 ID from every original identity field: no hash shortened, no logical occurrence merged. Expanded units count against existing unit/memory limits.
- Disposition reference: canonical decimal string `owner/universe_code/occurrence`. Owner `0..1023` selects its source or output artifact dictionary; occurrence keeps full safe-integer domain. Dictionary reference, not a path or fetch authority.
- Host storage: ledger, index, disposition, copy-origin and flag storage are charged together; per-report and per-buffer limits remain. No allocator isolation for arbitrary compiled code, no whole-process RSS guarantee.

## Dimensions and verdict values

Frozen `DimensionResult` and `AssuranceReport` shapes: [common schema](../../crates/regen-core/contracts/common.schema.json). Each result is its own record:

- **Format validity** (validation stages `original_format_validity`, `forward_output_format_validity`, `reconstruction_format_validity`): artifact was checked by its byte-bound validator.
- **Host byte comparison** (dimension `host_byte_round_trip`; `byte_observations`): the host compares corresponding original and reconstructed bytes directly and reports unmatched inventories and safe first-difference offset. Silent on mechanism: carried source can return bytes.
- **Semantic comparison** (C): original and reconstruction agree under the bound equivalence policy.
- **Forward-domain relation** (oracle): F's output satisfies the full selected expected relation. Inverse success neither replaces nor establishes it.
- **Contextual mapping comparison** (reports `comparison`, `checked-mappings`): evidence about the compared input pairs, for the actual occurrence and target. Not that C generated P or made F provenance true; no loss authorization; no precise unit-owned navigation location.
- **Structural reconciliation and preservation** (`accounted`, `complete_for_policy`, `full_preservation`, per-universe `measurements`; recorded separately): original occurrences accounted against independent denominator; host-verified source-byte and lexical-trivia passthrough. Syntax, typed-value, branch, reference, render-event and domain-obligation preservation need independently selected contextual mapping evidence for actual occurrence and target: equal interval bytes prove none of them, even under the same profile. Consumption, exclusion and empty-set accounting are not preservation.
- **Source-carrying disclosure** (payload disclosures of forward inventory): declared full/partial/unknown raw, encoded or lexical support, bound to emitted source/output locations, encoding, schema and purpose. Unknown support claims no mechanism and does not falsify observed byte comparison. Separate from inverse mode; derived semantic output is not automatically a source copy.

### Distinguish verdicts from case status

| Result | Interpretation |
| --- | --- |
| `pass`, `fail` | The selected check held or failed. Contradictory observed facts fail. |
| `unknown`, `unsupported`, `not_run` | A missing or unsupported check never passes. Missing rows, selections, facts or events, incomplete traces, unsupported correspondence and unknown disclosure stay `unknown`. |
| `not_applicable` | Independently established measured zero, an all-zero aggregate or an explicitly inapplicable native subject |
| held / Unknown | Named case without an `ActivityAdmission` |
| missing | Case or activity not selected or executed |

Keep missing and held cases and absent required observer or experiment selections in the original denominator, even if the consumer stores no rows in memory. An expected rejection can match the case expectation without establishing the rejected property.

## Reconciliation

- Independent original denominator is fixed before F, including individually selected static source resources.
- Each occurrence has exactly one primary disposition: mapped, consumed, passthrough, excluded, failed or unknown.
- Container overlap never inflates lexical denominator; lexical leaves partition original bytes exactly once.
- Empty artifacts keep their root obligations: source-byte/lexical leaves and syntax/typed roots stay mandatory. Unavailable or empty inventory is not invented 100-percent preservation.
- Empty universes: host checks exact input/configuration identity, unique selected universe names, and agreement of `empty-inventories` report with unit report. Universe version comes from extractor's explicit zero evidence, never a profile version or another universe.
- Measured zero keeps its denominator and source/configuration/invocation evidence, reports `not_applicable` and never sets `full_preservation`. Aggregate preservation verdict considers only applicable nonzero measurements: independently established zero hides neither checked positive nor unknown nonzero result; all-zero aggregate stays `not_applicable`.
- Whole-artifact `Copy` provenance: exact whole-artifact `Copy` edge need not repeat edge per lexical occurrence. After checking every per-unit passthrough claim's ranges, host joins span-only Copy edges by source/target occurrence. Required: equal parent widths, exact owner IDs/digests, containment and corresponding relative offsets; interval containment alone, unknown origins and equal-content foreign occurrences do not qualify. Join accounts for origins only, never contextual syntax/typed/domain/branch preservation.

### Comparison and inverse context

- I gets newly constructed context: predeclared codec aliases and only its own exact precommitted configuration/resources; never original handles, display names, forward staging/cache or forward policy/resources.
- Originals reach C only after Xprime is fixed.
- Byte comparison is reported separately from semantic C, contextual mapping C and forward/domain results; missing C does not erase independently observed byte comparison.
- Host projects each auxiliary invocation to its own comparison dimension. Only domain-oracle stage receives full selected expected relation; semantic and mapping comparisons do not inherit it; inverse invocations keep their source-neutral restricted context.

### Isolation and budgets

- Isolation is claimed in the `platform` resource; the result names the backend that the selected registration observations report. A claim is not enforcement.
- Trusted Rust providers: API separation, not security isolation.
- This experiment requires trusted providers and reports input isolation as unsupported. It rejects `confined_process` before execution. See the [adapter platform cells](adapters.md#platform-support-cells) for the separate transport policies.
- Wall and cancellation are whole-experiment; cumulative invocation, stream, read-work, output/report/evidence/count budgets include auxiliary comparisons.
- CPU admission observes self plus reaped children under sequential owned execution: unrelated work can conservatively consume it; orphan descendants are not covered; no aggregate hostile-descendant CPU/RSS enforcement.

## Contextual mappings

`mapping-comparator` uses existing CompareConfig. Input groups, in order: `mapping-original`, `mapping-output`, `mapping-source-units`, `mapping-output-units`, `mapping-dispositions`, `mapping-provenance`, `mapping-manifest`.

- Original and F-output data ports keep their artifact IDs; transport report aliases stay numbered.
- Manifest fixes per-artifact ledger ownership and all selected comparison/configuration/schema/resource identities.
- Format-specific conversion/loss checking: explicitly prebind the original F configuration as logical resource `mapping-forward-config`, keeping its artifact metadata, with its schema and the original selected conversion/loss artifacts and schemas. Never silently transplant forward closure into I. Maintained format checker: [formats](formats.md).
- Native contextual provenance is admitted only for Compare plus predeclared `checked-mappings` role. Endpoints must be bound C source/target inputs, match independently supplied ledgers in every frozen unit field, and have exact digest/ranges.
- A nullable unit may use its real complete-artifact selector as comparison context; its UnitRef span stays null. Such coarse context is no precise unit-owned content or template navigation location: later editor stays unavailable/gray absent separate precise F provenance. Unsupported correspondence stays unknown.
- `Selector.json_pointer` is required and nullable (Rust facade `Option<&str>`): `null` asserts no structured pointer; `""` is the JSON document root; `"/"` is an empty-string member, never a root alias. Arbitrary-format spans need no invented JSON pointer. Pointer syntax proves neither resolution nor preservation: artifact/digest/range checks stay mandatory.

## Loss selection and authorization

An allowed ID and the exact bound loss artifact select a policy. A mapping dimension `pass` covers only the checked mappings, even when the invocation binds an empty map.

Only `checked-policy-dispositions` authorizes loss, and only for the checked rows it contains. An omitted report or `[]` authorizes nothing; authorization and completeness remain unknown. An unrelated domain oracle, an unsupported result or the provider's overall pass cannot fill the gap.

Apply these rules to the policy report:

- Only selected independent checker may emit rows, after checking its maintained contextual policy logic. No universal loss-policy language.
- Checker must bind report's exact artifact in `DimensionResult.evidence`; ordinary result schema, report stream hash, checker invocation and complete output/report inventories still apply.
- Host matches every row to exact independent original ledger and F disposition, including consumed/excluded kind, selected policy ID/version/digest and relevant F output units.
- Reasons are explanatory, not authoritative booleans.
- Maintained format checker emits only bounded normalization exclusions it proves, never arbitrary typed/domain/branch/consumption losses.

## Expected relations and oracles

- `assurance::metadata::RelationStorage`: public owning backing for unchanged borrowed `ExpectedRelation`. Supplied providers use `RelationStorage::from_view(relation, limits)` / `with_view`, or `DimensionStorage::with_expected_relation(relation, limits)`, to emit domain-comparison result without naming private type. These validate metadata/bindings; they neither compute nor establish relation.
- Implementation-oracle configuration stays provider/schema-specific, pinned in exact selected `Oracle.operation`. Borrowed invocation and result bind independently selected full relation; repeating it inside its own oracle configuration is not required (recursive config-artifact SHA-256 dependency).
- Ordinary semantic/mapping CompareConfig policy checks stay mandatory.
- Machine fixture matching against frozen oracle file needs expected artifacts (`Oracle::V1`): the relation must select exactly that one file, the selected domain oracle, not merely present resource.
- Arbitrary implementation oracle (`Oracle::V0`) is not promotable by this matcher: no frozen field proves which configuration/resource file it semantically used as expected answer; reading or presenting matching resource proves nothing. Use expected-artifact route or keep additional independently defined consumption binding held. Its domain comparisons without that matching obligation stay allowed.

## Supplied-provider CLI

Requires explicitly enabled `executable` CLI feature. Caller-selected files, same evaluator:

```sh
"$REGEN" executable-assure --root "$ROOT" --plan "$PLAN" --request "$REQUEST" \
  --registration "$ADAPTER=$REGISTRATION" \
  --adapter-descriptor "$ADAPTER=$DESCRIPTOR" \
  --source "$ORIGINAL_ID=$ORIGINAL_FILE" \
  --source "$CONFIG_ID=$CONFIG_FILE" --json
```

| Flag | Rule |
| --- | --- |
| `--root DIR` | Authorized root; registrations and descriptors are explicit root-authorized files |
| `--plan FILE` | Exact plan (experiment manifest) |
| `--request ID` | Request ID |
| `--registration ADAPTER=FILE`, `--adapter-descriptor ADAPTER=FILE` | Repeat pair per selected adapter |
| `--source ID=FILE` | Repeat per external original, configuration, schema, resource and declaration artifact in plan, by exact ID; the two shown illustrate syntax only. Generated P/S, reconstructions and report aliases are not caller source files |
| `--payload-spool NEW_RELATIVE_DIRECTORY` | Optional; listed by `regen --help-expert` (*observed*); [payload custody](installation.md#payload-custody) |
| `--json` | Exact assurance report and hash, byte comparisons, reconciliation, retained evidence, `provider_diagnostics`; on rejection, retained failed invocation/process evidence. `qualification` stays `not_claimed` |

No output installation, inferred qualification, catalog execution or shell/PATH discovery.

## Case manifests and bounded populations

`execute_case_manifest` makes two fixed passes over the manifest:

1. Admit the entire immutable manifest, exact case identities and expectations, supplied case-input and profile bindings, and every selected activity specification, review and experiment manifest. No provider or destination callback runs before admission completes. The host retains captured activity bytes until the case executes and never reopens the caller's specification or review.
2. Stream one decoded case at a time against the bounded index of IDs and digests for the whole population. Match the bound expectations against actual `CaseExperiment` executions.

Metadata admission leaves native runtime and resource observations and independent review authenticity to separate checks. The host identifies parser failures by stage, phase, artifact and invocation digest. Only original validation can satisfy an invalid-original fixture. A provider diagnostic cannot relabel a forward-output or reconstruction failure.

### Stream case observations and evidence

- Both capture-bearing case entry points end with `limits`, cancellation and a `CaseOutput { store, observe, evidence }`; byte-only manifest visitors that freeze no artifacts have no store argument.
- `store`: explicit. Small callers select `PayloadStore::memory()`, large qualification callers a caller-owned `HostRoot::payload_store`. Temporary storage is never discovered.
- `observe`: owns each complete `CaseObservation`, delivered once, in original manifest order, only after that case's required evidence deliveries succeed. Write to caller-owned storage or keep deliberately bounded selection; no corpus-sized observation vector is accumulated.
- `evidence`: receives exact borrowed case ID and ownership of each `AcceptedArtifact`, in deterministic execution order: native rejection, plan/review/specification artifacts, ordinary assurance reports, every accepted forward/reconstruction output, including primary and inverse-support payloads. Report reference does not replace bytes it names. Drain to explicitly bounded caller-owned destination; never retain corpus of payloads or silently deduplicate identical-origin records.
- `CaseExecution` retains only full `CorpusSummary` and its private ordered observation digest.
- Consumer, case-execution and destination errors keep their disposition, code, phase and offset across the streaming decoder and stop later work with no successful summary; the caller owns any already-delivered prefix. Failure to retain primary or reconstructed output propagates the destination's original typed error; it cannot match expected provider failure.

Populations: 35 named cases (11 adapter and 24 transformation cases); 384 mandatory activities in the original ledger; 57,132 outer witness cells, not full grammar qualification; eleven required profiles. Retained decoded metadata, captured input handles and payload custody stay bounded by the selected existing limits; no sharding or larger limits are implied.

## Failed-stage evidence

Retained by `evaluate_observed`, `evaluate_bound_observed` and `executable-assure --json`:

- **A stage fails.** Kept: completed, declared Report streams, each independently checked against that operation's bound result schema, under aggregate evidence limits; host `regen.invocation-report-evidence/1` receipt with failed disposition. Dropped: incomplete or schema-invalid reports; every staged primary/support output. Report-admission rejection is recorded without converting operation to success.
- **A provider completes but host rejects** its extractor ownership/empty-inventory binding, forward inventory or payload disclosure, or structural provenance/reconciliation. Kept: schema-admitted Report bodies, their exact invocations and process observations, moved (not copied) into existing aggregate evidence sink; host-selected `host-validation-failure` artifact; receipt recording `disposition:"completed"` for provider completion and host's rejection code separately. Dropped: primary and inverse-support generations. Completion is not host acceptance or assurance property pass.
- **A later process-evidence rejection** (lookup, encoding, confinement check or aggregate charge of process observations; all follow Report schema admission and aggregate charging). Kept: exact already-admitted Report and invocation buffers. Dropped: oversized or uncharged process bytes (no budget bypass).

Rules:

- Report decoding uses invocation's selected limits, including provider's narrower value-count/depth/storage ceilings.
- Malformed or over-complex provider metadata is a protocol error, not a caller-input error; caller-supplied configuration admission stays separate.
- Zero-output format validators may emit declared reports into evidence sink only for media/profile capabilities their parser advertises. Report schema is held before invocation, so timeout evidence admission reopens no expired source reader. No primary/support results; failure phase unchanged.
- Reportless compiled parsers keep their implementation-owned non-JSON configuration/result contracts: no data IR or JSON schema parsing is imposed.
- Host rejection phases: original extractor checks, Input; output/reconstruction extractor and forward-inventory checks, Output; reconciliation, Comparison. None is an `original_format_validity` failure or satisfies original-negative fixture, even with disposition `invalid_input`.
- Completed-stage postvalidation that meets cancellation or deadline only moves already-admitted evidence: no new receipt, source read, format-parser/provider call or native execution.
- The failure-only provider-return path may finalize completed Report metadata and its receipt after the execution deadline, using the preloaded schema and finite evidence limits. That is not successful execution, renewed deadline or permission to resume source access or transformation work.

## Activity specifications

A frozen null disposition never matches an arbitrary outcome. Pass `execute_case_manifest_with_activities` a `CaseActivities` value with exact specification bytes and a finite, nonempty population of tagged activities.

- Admission (pass 1 above) also covers every complete original specification/review/request, exact supplied assurance plan population and its captured input/resource/config/schema/oracle bindings, before any provider, native observer or evidence-destination callback.
- Captured owners survive through execution; later source changes are not reread as candidate inputs.
- Each selected platform is schema-validated and exactly joined to its captured platform resource, including target/toolchain/runtime/environment identities; equal-plan/registry caching never skips this check.

Host-only closed specification `regen.case-activities/2` (no legacy-format alias or fallback): [`case-activities.schema.json`](../../crates/regen-build/src/assurance/population/case-activities.schema.json) plus owning Rust decoder and relational admission.

- Schema bytes: `CASE_ACTIVITIES_SCHEMA_BYTES`, exact source bytes.
- Profile: `case_activities_profile()`, SHA-bound `urn:regen:host:case-activities:2`, version `2.0.0`; specification ArtifactRef must carry exactly it.
- Host admission adds selected finite limits, strict integer tokens, byte identity and cross-record joins; generic JSON Schema integer check does not establish them.

```json
{
  "format": "regen.case-activities/2",
  "case_manifest": {"...": "complete exact frozen manifest ArtifactRef"},
  "case_sha256": "SHA256 of the exact case object bytes within that manifest",
  "activities": [{
    "id": "required-activity-id",
    "execution": {
      "kind": "assurance",
      "experiment_manifest": {"...": "complete exact BuildPlan ArtifactRef"}
    },
    "request_id": "exact-host-request",
    "observer": null,
    "subjects": [{"...": "exact declared subject ArtifactRef"}],
    "inputs": [{"...": "exact original input ArtifactRef"}],
    "oracles": [],
    "subject_applicability": "applicable",
    "expected_disposition": "completed",
    "expected_phase": null,
    "expected_validation_stage": null,
    "expected_dimensions": [{"dimension": "host_byte_round_trip", "verdict": "pass"}],
    "native_assertions": []
  }]
}
```

### Bind expectations and admit the review

- All keys shown are required; ellipses stand for complete ArtifactRefs, not accepted literal objects.
- `id`: `CaseExperiment.case_id` is exact activity ID.
- `request_id`: must match prebound request.
- `inputs` (assurance): must equal complete ordered BuildPlan original-input inventory.
- `expected_disposition`, `expected_phase`: completed expectations cannot name error phase or stage; negative dispositions must name actual phase.
- `expected_validation_stage`: one of the three validation stages; must match host validation provenance.
- `execution` (assurance): runs through `evaluate_observed`, with its existing dimension, phase and validation-stage semantics.
- Observations stream: the final `case-activity-observations` artifact is delivered only after closing delimiter and successful finalization; partial array is no completed report. Per-invocation evaluation/report admission, per-case report bounds, live memory/spool/shared byte-ledger limits and absolute deadlines stay in force; quotas, expectations and unknown/held semantics do not change.

`ActivityAdmission` separately binds exact manifest, case-object SHA, specification and independently reviewed review ArtifactRef. Without it the named case stays held/Unknown, even if supplied activities match. It shows only that review bytes are the bound bytes: review authenticity, independence, completeness, prose coverage and authority stay external obligations. Likewise, observer binding/coherence shows the bound implementation/source, not intrinsic host truth.

Not supplied by these interfaces or their local regression fixtures: reviewed expansions for the 35 cases, native consumer execution, full grammar alternative/context/transition coverage, native source review, consumer qualification. Unsupported inverse/comparator, incomplete containment/effect traces, runtime load-race limitations and browser-versus-structural semantics stay explicit gaps.

## Native activities

For a native activity, `execution` is `{"kind":"native","request":{"...":"complete exact native request ArtifactRef"}}`, `observer` a nonnull exact implementation/source binding, `native_assertions` nonempty and `expected_dimensions` empty. Caller explicitly supplies:

```rust,ignore
NativeActivitySelection {
    activity_id: "required-activity-id",
    observer: exact_observer_source,
    observe: &selected_host_observer,
}
// NativeObserver::observe(&self, NativeRequest<'_>,
//     Option<&AssuranceAttempt>, &dyn Cancellation) -> Result<NativeAttempt>
```

- `CaseActivities.native` holds the selections. The same-thread borrowed observer needs no `Send`. The framework never resolves metadata, a URL or PATH into executable code.
- `NativeRequest`: exact captured request and request ID, subjects, inputs and reader restricted to those bytes. Oracles and expected answers are no observer inputs.
- An assurance activity may also declare source-bound observer and native assertions. That observer receives the same `AssuranceAttempt`, before its evidence is consumed. Its disposition/phase cannot replace the assurance outcome; it is no second engine and derives no native truth from provider's claimed pass.
- `NativeAttempt`: actual request and request ID, observer, subjects, runtime, optional subject disposition/phase, typed facts and complete owned evidence. No expectation-match, qualification, Domain Acceptance or independently-reviewed flag.
- `NativeEvidence::capture` verifies metadata/bytes into selected `PayloadStore`; every returned evidence payload is verified, including unasserted payloads and runtime identity.
- Each fact cites a `NativeEvidenceRef`, with artifact and stage/occurrence. Equal digests do not erase roles, inventory order or occurrences.
- Retained native record binds raw case SHA, specification, activity, actual request/observer/runtime and these joins. Host-only profile `urn:regen:host:native-activity-observation:1`, from the same owning schema.
- Transfer order: schema bytes, all inputs/resources/oracles, P/S/reconstruction outputs, native facts and complete evidence payloads precede the final case row.
- Equal plans, and declared subjects/inputs/oracles exactly referencing their artifacts, share one captured input owner; each activity still retains and transfers its complete evidence occurrences.

### Native assertions and integer comparisons

`NativeAssertion` accepts only these variants. It evaluates no arbitrary JSON path, expression or shell command:

- `value_equals`: exact typed Boolean/text/integer value; no string/Boolean coercion.
- `integer_range`: inclusive exact minimum/maximum.
- `artifact_equals`, `inventory_equals`: complete ArtifactRef identity, including role/profile/length/digest, and exact ordered inventory/multiplicity.
- `bytes_equal`: direct streamed payload versus independently captured, prebound oracle bytes; no digest-only substitution.
- `event_order`: named events in complete, monotonic, same-clock trace; required order and inclusive `maximum_elapsed` in that clock's declared ticks.
- `forbidden_effects`: no listed forbidden effect in complete retained trace; observed contradiction fails even if trace is incomplete.

Native integers use a closed tagged type: `{"type":"signed","value":-1}` (full `i64`) or `{"type":"unsigned","value":18446744073709551615}` (full `u64`).

- `NativeValue::Integer.value` and `integer_range.minimum`/`maximum` use it; `NativeScalar::Integer` nests it under scalar's integer value.
- Equality and ordering compare through exact `i128`, including mixed signed/unsigned bounds: no `f64`, clamp or wrapping conversion. Event ticks and deadlines stay `u64`.
- Decoding is bounded exact-number, not the frozen safe-53 metadata decoder, so these values are admitted. Duplicate/NUL keys, depth/unit/storage bounds and strict typed integer tokens still apply; shared ArtifactRef and wire-contract bounds are unchanged.
- Only explicitly `not_applicable` native subject may expect null disposition; its attempt still needs facts and no phase. Parent-case null disposition never grants that.

### Observer errors and subject rejections

An expected subject rejection must arrive as a successfully captured `NativeAttempt` with the typed negative disposition and its evidence. An observer infrastructure `Err` instead stops the corpus and propagates unchanged, even when the subject was expected to fail.

Before returning the error, the host transfers custody of already captured assurance P/S, reconstruction, reports and inputs without emitting a case row. Native identity, coherence, fact-admission and record-serialization failures use the same deferred drain. A destination rejection during the drain takes precedence and stops further delivery with its original error.

## Witness populations

- `witness_population` enumerates required identities.
- `reconcile_witness_population(specification, binding, execution, limits, observations)` consumes fallible iterator over complete original `CaseObservation` stream. Its count and canonical length-framed digest must match executor: filtering, reordering or changing occurrences cannot hide failure.
- Join keeps only aggregate verdict per cell and derives observed/missing/mismatched/incomplete cells without dropping denominator.
- `RepeatedWitness`, `SplicedWitness`, `limit_boundaries`, `sensitive_chunk_cuts` and `token_mutations` supply bounded streaming construction and deterministic cuts/mutations, not a grammar oracle. Unclassified mutation stays a gap, not inferred invalid syntax.
- Universe, class-recipe and operation-recipe identities must be unique even when their descriptive text differs. Explicit not-applicable cells stay in unique population.

## JSON value and spelling consumer

[`format_corpus_consumer`](../../crates/regen-build/examples/format_corpus_consumer.rs) is an explicitly selected example, separate from executable-transport consumer. `prepare` builds all 26 frozen subordinate activities, invokes no provider and stops for independent exact-package review; it is not review, admission or execution.

Denominator: unchanged supplied original canonical35 manifest and clause/activity ledger. Selected: 3 cases, 26 activities; the other 32 cases and 358 activities stay missing, not passed.

| Check | Exact selection |
| --- | --- |
| Root identity and serialization | In order, identity then parse/serialize for each original `false`, `null`, `0`, `""`, `[]`, `{}` root |
| Object identity | Original `{"f":false,"n":null,"s":"","a":[],"o":{}}` unchanged |
| Missing member | Independently delete `f`, `n`, `s`, `a`, `o`, in that order, from that same original |
| Zero-valued member | Combined original with explicit final `"z":0`, then delete only `z` |
| Empty container | Omit original `[]` / `{}` root: actual empty primary bytes, not null or another JSON value |
| Integer precision | Original `{"n":9007199254740993}` unchanged / deliberately changed to `{"n":9007199254740992}` |
| Number spelling | The unchanged original bytes ` {"a":1.0}\r\n` → `{"a":1}`, under exact numeric-value / exact number-spelling relations |

### Expected results and checker selection

| Case | Expected outcome |
| --- | --- |
| Controls | Complete; semantic and host-byte comparisons pass |
| Deletion and rounding | Complete; semantic and host-byte comparisons fail |
| Spelling loss | Value comparison passes and spelling comparison fails. Host bytes and structural preservation fail under either relation. |
| Empty-root omission | Strict forward-output format rejection; no subsequent semantic or byte verdict |

- Successful F and every I, strict validator, extractor, semantic C and mapping C use the first-party `FormatProvider` and ordinary assurance registry. Identity-root controls are exact-byte fixed points of its real parser/serializer, not a fixture identity.
- Deletion, rounding, lexical-loss and omission challenges only: source-bound adversary F in [`support/format_adversary.rs`](../../crates/regen-build/examples/support/format_adversary.rs), needed for the spelling challenge because the native serializer keeps number spelling (never `1.0` to `1`). It parses the original and emits changed bytes with complete original dispositions and truthful coarse provenance; it supplies no comparator answers, fabricated report or cached originals to I.
- No value goes through `f64` or generic JSON data value. The spelling inventory retains original space, number-token interval and CRLF.
- The independent literal forward-output relation checks the exact challenge output; its pass does not mean the challenge preserved the input.

### Preparation commands

Use an exclusively controlled work area with `checkout/` (selected source checkout), `named/` (unchanged original named corpus, ledger, indices and `sources/` closure) and `observations/`; locations below are generic. No original or prepared package is overwritten; consumer discovers no compiler, runtime member, provider or PATH.

```sh
ROOT=/explicitly/selected/work-area
RUSTC=/explicitly/selected/toolchain/bin/rustc
# Select the real compiler used by this build, not a shim or a test declaration.
CARGO_INCREMENTAL=0 RUSTC="$RUSTC" cargo +1.100.1 build --locked --offline --release \
  --manifest-path "$ROOT/checkout/Cargo.toml" --target-dir "$ROOT/build" \
  -p regen-build --no-default-features --features json,executable \
  --example format_corpus_consumer
"$RUSTC" -vV > "$ROOT/observations/rustc-vV.txt"
```

Supply `observations/runtime-paths.json`: the complete explicit native member selection, an array of absolute, real, non-symlink regular file paths of the selected runtime/loader/libraries, without the separately declared compiler. Never guess or omit a member to fit an envelope; report an unavailable or oversized real prerequisite.

Artifact authoring hashes explicit selections; it neither runs ReGen nor derives an oracle from it:

```sh
python3 - "$ROOT" "$RUSTC" <<'PY'
import hashlib, json, os, pathlib, sys
root, compiler = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
def save(name, value):
    with (root/name).open("x", encoding="utf-8") as f:
        json.dump(value, f, separators=(",", ":"), sort_keys=True)
def member(path):
    path = pathlib.Path(path)
    if not path.is_absolute() or path.resolve() != path:
        raise ValueError("explicit absolute non-symlink member required")
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(65536), b""): h.update(chunk)
    return dict(path=str(path), sha256=h.hexdigest(), bytes=path.stat().st_size)
sources = {"Cargo.toml", "Cargo.lock"}
for name in ("regen-core", "regen-build", "regen-formats"):
    base = root/"checkout"/"crates"/name
    sources.add(f"crates/{name}/Cargo.toml")
    for part in ("src", "contracts"):
        sources.update(str(p.relative_to(root/"checkout"))
                       for p in (base/part).rglob("*") if p.is_file())
sources.update("crates/regen-build/"+p for p in (
    "examples/format_corpus_consumer.rs", "examples/support/format_cases.rs",
    "examples/support/format_adversary.rs", "examples/support/format_plan.rs",
    "examples/support/format_package.rs", "tests/assurance_policy.rs"))
save("source-paths.json", sorted(sources))
save("limits.json", dict(control_bytes=1048576, frame_bytes=1048576,
    stream_bytes=1073741824, input_resource_bytes=1073741824,
    output_bytes=1073741824, report_bytes=16777216, stderr_bytes=65536,
    spool_bytes=2147483648, memory_bytes=268435456, artifacts=1024,
    resources=1024, outputs=1024, streams=2048, open_streams=16,
    frames=1048576, units=1000000, diagnostics=1024, depth=64,
    dag_nodes=4096, dag_edges=16384, wall_ms=300000, cpu_ms=300000,
    cancel_grace_ms=5000, kill_grace_ms=2000, handshake_ms=5000,
    credit_bytes=4194304, queue_bytes=8388608, expansion_nodes=1000000,
    alias_depth=32))
vv = (root/"observations/rustc-vV.txt").read_text()
fields = dict(line.split(": ", 1) for line in vv.splitlines() if ": " in line)
keys = ["LANG", "LC_ALL", "LC_CTYPE", "TZ"]
save("observations/environment.json", {
    "format":"regen.example.format-environment/1",
    "selected":[{"name":k, "value":os.environ.get(k)} for k in keys],
    "scope":"explicit selected locale/timezone variables only; other ambient state not measured"})
uname = os.uname()
save("observations/platform.json", dict(zip(
    ("sysname","nodename","release","version","machine"), uname)))
runtime = json.loads((root/"observations/runtime-paths.json").read_bytes())
save("native-bindings.json", {
    "format":"regen.example.format-native-bindings/1",
    "os":sys.platform, "architecture":uname.machine, "target":fields["host"],
    "toolchain":{"id":"rustc","version":fields["release"],
        "member":member(compiler),"observation":"observations/rustc-vV.txt"},
    "platform_observation":"observations/platform.json",
    "environment_observation":"observations/environment.json",
    "environment_keys":keys, "runtime_members":[member(p) for p in runtime],
    "limitations":"Explicit native file and selected environment observations only; not all-loaded-byte custody, compiler provenance, independent parser ownership, effect-absence tracing or OS isolation."})
PY

"$ROOT/build/release/examples/format_corpus_consumer" prepare "$ROOT" \
  named checkout source-paths.json limits.json native-bindings.json \
  build/release/examples/format_corpus_consumer format-package
```

- Linux/x86-64 native observation spellings are checked against running consumer's OS/architecture; another platform needs its own, not copied declarations.
- Run authoring, preparation and execution under the same explicitly selected `LANG`, `LC_ALL`, `LC_CTYPE`, `TZ`; absent and empty values differ. Consumer re-observes them and every declared native member before provider execution.

### Review and execution commands

Stop after `prepare`. Give the independent reviewer the exact `format-package/package.json`, `review-package.json` and every listed payload. Keep the independent review record separately.

Supply `review.json` (the consumer neither authors it, authenticates a reviewer nor asserts independence):

- `package_sha256`: actual package-file digest.
- `reviewer`, `limitations`: nonempty.
- `decision`: `"proceed_with_held_observations"` or `"proceed_with_reviewed_expansions"`.
- `admissions`: `[]` for held observations; otherwise one entry per reviewed expansion, naming exact `case_id`, `case_sha256`, `specification_sha256`, complete ordered `activity_ids`, and root-relative `review_path` with its actual `review_sha256` / `review_bytes`.

```sh
"$ROOT/build/release/examples/format_corpus_consumer" run "$ROOT" \
  format-package review.json format-observations
```

- `proceed_with_held_observations`: all three named cases stay held/Unknown, matching activities or not.
- `proceed_with_reviewed_expansions`: only supplied exact reviews become `ActivityAdmission`. Only for genuinely complete independently reviewed expansion, never one whose original whole clauses, including native forbidden-effect obligations, remain unsupported.

### Retained consumer output

Choose a new destination. After complete manifest and control admission, `CaseOutput` streams the exact package, review, sources, native members, inputs, literal oracles, inventories, plans, configurations and schemas before any provider call or case row. Unchanged large sources share one input owner and one content-deduplicated destination copy. One bounded ledger accounts for capture, destination payloads and record bytes.

`evidence.jsonl` binds payload paths; `cases.jsonl` holds all original35 rows on completion. `summary.json` records the corpus result. On failure, keep the delivered prefix and original error. Failure to persist the secondary `failure.json` never replaces that error.

## Refusals

A refusal yields no passed property and no successful summary. Corpus-stopping errors: [case manifests](#case-manifests-and-bounded-populations), [native activities](#native-activities).

- **CLI feature**: `regen executable-assure` in build without `executable` feature: diagnostic `executable_unavailable`, disposition `unsupported`, phase `admission`, exit 3 (*observed*).
- **Stage plan**: destinations, ordinary DAG dependencies, unknown stage IDs.
- **Inverse manifest**: impossible precommitted inverse manifest, before F; post-F checks cannot excuse it.
- **Schemas**: duplicate keys, unknown/unsupported constructs, unavailable references.
- **Compact source units**: original artifact occurrence mismatch; matching digest alone is insufficient.
- **Compact dispositions**: references with leading zeroes, signs, exponents, omitted/extra components or out-of-range values; unknown occurrences, rebound owners, mixed versions, invalid reason indexes.
- **Reconciliation**: unknown, missing, duplicate, rebound or out-of-range units/targets reject or remain explicit gaps.
- **Empty inventories**: missing evidence, replayed bindings, contradictory zeros; before F.
- **Selector**: omitted `json_pointer` field (owning decoders).
- **Policy report**: unknown, duplicate or rebound rows; nonloss rows.

### Population admission failures

- **Case manifest**: late duplicate IDs, unknown selections, malformed root fields, invalid later activity specifications; none can expose executed prefix.
- **Activity specification**: unknown or missing key; specification ArtifactRef without exact profile; legacy format; violated disposition/phase rule; `integer_range` with inverted bounds (rejects admission).
- **Witness catalogs**: ambiguous universe, class-recipe or operation-recipe identities; they cannot inflate required-cell count or replace missing universe.

## Regression source and commands

Test files under `crates/regen-build/tests/`:

- `assurance_proof_regressions.rs` with shared `support/assurance.rs`: existing evaluator APIs, to compare evaluator behavior across revisions.
- `assurance_repairs.rs`: stage/oracle/named-activity behavior; ordinary-host regressions for wrong source/output/reconstruction owners, omitted/replayed/rebound/duplicated zero evidence, completed F inventory/resource/provenance/disposition mismatches (including valid bound structural-source disclosure that must reach reconciliation), case matching, invalid-Report nonpromotion, native-parser process retention after later host rejection, and completed native Index evidence custody when its process observation alone crosses aggregate report budget.
- `assurance_policy.rs`: first-party F/extraction/C normalization rows.
- `assurance_relation_api.rs`: passing/failing domain comparisons through public borrowed-relation API.
- Supplied-provider tests use ordinary providers, independently extracted occurrence inventories, supported schemas and consumer counterexamples, no test-only evaluator.
- Native Index custody fixture emits schema-valid 64 KiB Report and bounded stderr, checks real exit/EOF/reaping and exact transmitted invocation bytes, and requires admitted Report/invocation retained and uncharged process body excluded.
- Native modes also compare literal received parser invocation bytes/negotiated limits with retained evidence and challenge forged diagnostic phases and empty-mapping loss authorization.

**Check it.** From the repository root, run the evaluator and relation tests serially:

```sh
cargo +1.100.1 check --locked --offline -p regen-build --no-default-features
cargo +1.100.1 test --locked --offline -p regen-build --no-default-features --features json --test assurance --test assurance_proof_regressions --test assurance_repairs --test assurance_policy --test assurance_relation_api -- --test-threads=1
cargo +1.100.1 test --release --locked --offline -p regen-build --no-default-features --features json --test assurance_repairs -- --test-threads=1
```

Native-process regression; caller-selected absolute `$PYTHON`, `$ENV_LAUNCHER` and fresh, nonexistent disposable `$CASES` paths as in [Conformance commands](adapters.md#conformance-commands), which holds the remaining commands:

```sh
"$PYTHON" crates/regen-build/tests/executable/prepare.py "$CASES" "$ENV_LAUNCHER"
REGEN_EXECUTABLE_CASES="$CASES" cargo +1.100.1 test --locked --offline -p regen-build --no-default-features --features json,executable --test assurance_repairs -- --include-ignored --test-threads=1 --nocapture
```
