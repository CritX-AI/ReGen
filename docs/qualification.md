<!-- SPDX-License-Identifier: Apache-2.0 -->
# Qualification and testing

A converter can swap two values and undo the swap on the way back. A model can keep all 13 verification links and still point two cases at the wrong requirements. Check the installed result by key, type and value or by both ends of each link before testing reconstruction.

## Supported user paths

The default CLI [smoke test](agents/qualification.md#build-checks) exercises two paths. Use the last column to check what reaches your reader.

| Path | What the smoke test checks | What to check in your application |
| --- | --- | --- |
| [Starter site or report](start.md) | `init` and `run` produce `public/index.html`. A malformed edit leaves the previous output intact. After repair, `preview` installs a new build. | Follow page and asset links. Edit a shared template and check that each affected page updates. |
| [JSON through TOML and back](verify.md) | `roundtrip` reconstructs `9007199254740993` and `false` under `json-values`. A second input containing `null` fails without replacing the result. | Read the TOML integer and Boolean under their original keys. If spelling matters, compare the reconstructed bytes too. |

## Run the checks

Use a checkout with the pinned Rust 1.100.1 toolchain, a native linker, Python 3.11 or newer and the locked dependencies available offline. From the repository root, build the default CLI and run the smoke test.

```sh
cargo build --release --locked --offline -p regen-cli
REGEN="$PWD/target/release/regen"
python3 scripts/native_ci.py smoke --profile default --binary "$REGEN"
```

On Windows, use `target/release/regen.exe`. Build the debug executable for the workspace tests that start child processes. Then exercise the transformation fixtures and verify the measurements with the release executable.

```sh
cargo build --locked --offline -p regen-cli --bin regen
cargo test --locked --offline --workspace
python3 -B examples/transformations/run.py --binary "$REGEN" --group core --group measure --group requirements-projects
python3 -B examples/transformations/measurements.py --binary "$REGEN"
```

The synthetic conformance fixtures `set-a` through `set-d` exercise distinct structural mappings, round trips and loss policies. Compare the [requirements exchange](requirements.md) with the [model projection](model.md) to check which relations each retains.

The example runner prints the scratch path for its outputs and logs. The [measurement check](../examples/transformations/README.md#measurement-verification) creates and removes a separate temporary directory. It verifies all 22 complete records against the executable and compares the 11 figure downloads byte for byte.

For additional formats or another implementation, see [upstream suites](agents/qualification.md#materialize-the-upstream-suites) and [reference engines](agents/qualification.md#prepare-reference-engines). The workspace tests skip suites that require separately downloaded inputs.

## Read the assurance case

ReGen’s [assurance case](../assurance-case.json) marks its design goal **G1** as **supported** for the selected fixtures and profiles. The 2.2 case covers file contents, preservation of prior output on pre-installation refusal, [deployment comparisons and policy derivation](deployment-audit.md) and [startup observations](orchestration.md).

> [!NOTE]
> The cited designs describe what the tests check. Use the results for your build to determine which checks passed.

Follow a goal in the outline to its test source or choose **Diagram** to inspect the support links.

- Compare the [expected JSON-to-TOML counts](#doc-diagram-1-view-regen-v4-node-Sn3) with the [installed values and measured bytes](#doc-diagram-1-view-regen-v4-node-Sn40). For the synthetic requirements mappings, inspect the [verification targets and exclusions](#doc-diagram-1-view-regen-v5-node-Sn8).
- Inspect the [deployment review on the landing page](#doc-diagram-1-view-regen-v8-node-Sn61) and the [neutral starter check](#doc-diagram-1-view-regen-v9-node-Sn62).
- Follow the [stylesheet link after a rebuild](#doc-diagram-1-view-regen-v8-node-Sn30) and check [which nodes ran again](#doc-diagram-1-view-regen-v10-node-Sn11).
- Inspect [diagram notation and routing](#doc-diagram-1-view-regen-v11-node-G5), including the six-bend limit for the tested arrangements.
- Compare CLI and MCP [diagnostics over stdio](#doc-diagram-1-view-regen-v12-node-Sn15) and [records across views](#doc-diagram-1-view-regen-v12-node-Sn42). Check [what survives a malformed last row](#doc-diagram-1-view-regen-v12-node-Sn36).
- Compare [evidence levels and recovery](#doc-diagram-1-view-regen-v13-node-G22). A refusal before installation leaves the old files in place. An interrupted replacement can require [explicit recovery](agents/installation.md#recover-actions).
- Challenge [model agreement](#doc-diagram-1-view-regen-v14-node-G23). A reader can repeat the writer’s arithmetic error. [Compare the executable with Lean predictions](agents/qualification.md#lean-agreement) and check that a changed launch candidate fails.

```regen-include
regen-assurance-case
```

### Check it yourself

The [case set](assurance-set.json) binds the case by length and SHA-256. Generate the views in a new directory, then build the guide to check the projection and verify every solution and context citation against the retained source bytes.

```sh
"$REGEN" gsn --input docs/assurance-set.json --source regen=assurance-case.json --output target/argument
REGEN_BIN="$REGEN" python3 scripts/documentation.py --profile guide --output target/checked-guide
python3 scripts/check_guide_pages.py target/checked-guide --regen "$REGEN"
```

## Scope and assumptions

Check how the receiving application interprets the result ([RG-AoU-1](assumptions.md#ID-RG-AoU-1)). Review the content you open or publish ([RG-AoU-2](assumptions.md#ID-RG-AoU-2)), control the host and working roots ([RG-AoU-3](assumptions.md#ID-RG-AoU-3)) and select the rules and code that run ([RG-AoU-4](assumptions.md#ID-RG-AoU-4)). ReGen bounds untrusted data and leaves those choices to the operator.

For incremental reuse, [A2](#doc-diagram-1-view-regen-v10-node-A2) requires the host to declare everything a compiled provider reads ([RG-AoU-5](assumptions.md#ID-RG-AoU-5)). An undeclared environment value can change without invalidating the stored output.

Compare the cited fixtures and profiles with your workload ([RG-AoU-6](assumptions.md#ID-RG-AoU-6)). Check additional grammar constructs, sizes and boundary conditions on the target build. Test sources specify the checks. Use [CI and native results](agents/qualification.md#current-status) for the commit, features and platform you intend to use.

## Reproduce the vector illustrations

Run `python3 scripts/documentation_figures.py --binary "$REGEN"` to compare the published SVGs with fresh native exports. The README figures use the measured document example and its element trace. The integer trace comes from a fresh JSON-to-TOML measurement of `examples/documentation/input.json`. The print illustration uses the same flowchart model as the TikZ and CeTZ exports. To update the figures after reviewing the inputs, add `--write`.

## Cited files

- The [assumptions table](plates/assumptions.md) gives the checks that bound the claims in context C1.
- The [landing renderer](../crates/regen-cli/src/documentation_landing.rs) mounts the deployment review and its element trace from the same measured case as the guide. The [starter exercise](../ci/starters.py) builds both projects and checks their assets and notices.
- The [JSON input](../examples/transformations/inputs/toml-compatible.json), [expected counts](../examples/transformations/expected/measure-json-to-toml.json) and [evidence-level tests](../crates/regen-cli/tests/evidence_levels.rs) define the forward comparison.
- The [`set-c` exchange](../examples/transformations/inputs/requirements/projects/set-c/delivery.reqif), [mapping](../examples/transformations/inputs/requirements/projects/set-c/mapping.json), [loss rules](../examples/transformations/inputs/requirements/projects/set-c/loss.json) and [model](../examples/transformations/inputs/requirements/projects/set-c/acquisition-gate.sysml) accompany the [ReqIF](../crates/regen-formats/tests/reqif.rs), [SysML](../crates/regen-formats/tests/sysml.rs) and [endpoint tests](../crates/regen-cli/tests/measure.rs).
- [Site copies](../crates/regen-cli/tests/site_copies.rs), [incremental builds](../crates/regen-cli/tests/incremental.rs), [guide and agent-index closure](../scripts/check_guide_pages.py), [memo reuse](../crates/regen-build/tests/memo.rs) and [installation](../crates/regen-build/tests/baseline.rs) cover delivery and documentation parity.
- [Diagram tests](../crates/regen-render/src/diagram/tests.rs), [graph layout](../crates/regen-render/src/diagram/graph_layout.rs) and [routing](../crates/regen-render/src/diagram/routing.rs) cover notation and geometry.
- [Transport parity](../crates/regen-cli/tests/mcp_parity.rs), [tool records](../crates/regen-cli/tests/in_process/mcp_parity.rs) and [streaming refusals](../crates/regen-cli/tests/plain_stream.rs) cover the interfaces.
- The [model](../proofs/lean/Release22.lean) builds on the [assessment manifest](../proofs/lean/assessment.sha256). The [vector generator](../proofs/lean/Observe.lean) and [agreement driver](../proofs/lean/check.py) compare a finite population with a named executable. [CLI checks](../crates/regen-cli/tests/projects.rs) exercise the installed files. The [image-only request](../proofs/lean/stack.json) and [stack checks](../crates/regen-formats/tests/stack.rs) try to waive mandatory obligations.
- The [plan](../examples/deployment/plan.json) and [observations](../examples/deployment/observations.json) supply the startup example. The [orchestration checks](../crates/regen-formats/tests/rollout.rs) distinguish a strict cycle from a membership dependency and challenge the generation and boundary of each observation. The [CLI checks](../crates/regen-cli/tests/rollout.rs) separate a proposal from supported evidence.
- The [Foundation tests](../crates/regen-formats/tests/foundation.rs) cover the [record examples](../crates/regen-formats/tests/fixtures/foundation.jsonl). The [edit checks](../crates/regen-cli/tests/surgical_edit.rs) compare restored bytes and inspect public records for selected private values.
- The [CERT format tests](../crates/regen-formats/tests/cert.rs) check schemas and projections. The [policy generator](../crates/regen-formats/src/cert/policy_gen.rs) addresses services by the keys in the [serialized workload](../crates/regen-formats/src/workload_spec/profile.rs). The [CLI tests](../crates/regen-cli/tests/cert.rs) assess generated policies with the installed CERT executable.
- The [format tests](../crates/regen-cli/tests/formats.rs) and [chain tests](../crates/regen-cli/tests/support/chains.rs) check installed products, round trips and selected intermediate formats.
- The [deployment trace](../crates/regen-formats/src/workload_spec/trace.rs) compares full typed values. The [location index](../crates/regen-formats/src/workload_spec/trace/locations.rs) identifies tokens by service and field. The [workload tests](../crates/regen-formats/tests/workload_spec.rs) check field spans on both sides of each directed conversion.
- The [validator tests](../crates/regen-formats/tests/workload_external_validators.rs) compare Compose projections and selected return paths on every run. Only a run with the pinned offline bundle also checks the artifacts with external tools.
- The [Kani and CBMC mapper](../crates/regen-formats/src/report_map/verification/model.rs) preserves explicit check owners and classes. The [report tests](../crates/regen-formats/tests/report_map_verification.rs) exercise conflicting fields and misleading descriptions.
- The [CLI and report tests](../crates/regen-cli/tests/workload_extended_and_industrial_map.rs) exercise selected traces, rollout inputs and report mappings. The [diagram tests](../crates/regen-cli/tests/transformation_diagrams.rs) check the four depths and navigation through generated repository views.
