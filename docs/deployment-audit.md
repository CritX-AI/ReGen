<!-- SPDX-License-Identifier: Apache-2.0 -->
# Compare projections and derive policies

Use `regen workload` to check which settings a target can run and which obligations remain blocked. Derive a CERT policy from a pinned deployment to check the service settings in a release inventory.

If you are migrating or rebuilding container definitions across formats first, start with [Transform and rebuild deployments](deployment.md). For startup-wave scheduling, port or mount conflict checks, and replacement availability bounds, see [Plan startup waves](orchestration.md).

## Inspect per-field disposition ledgers

When a change-control gate requires the four-tier disposition receipt (`critx.workload-review/2`) or the unevaluated NixOS `candidate.nix` module supplement, run `regen workload` with `--public-data` and `--ack-projection-only`:

```sh
regen workload --from compose --to k8s --input examples/deployment/source.compose.yaml \
  --output k8s-review --trace k8s-review/element-trace.json --public-data --ack-projection-only --json
```

Expect exit `0`, `"decision": "projection-only-review"`, and `"applied": false`. Passing `--trace FILE` (or `"include_trace": true` on MCP `regen_workload`) writes an element trace linking UTF-8 byte spans in the source manifest to UTF-8 byte spans in the generated candidate.

The receipt classifies every field into four disposition buckets:

- `preserved`: carried directly into a native counterpart in the target format.
- `reconstructed`: expressed through a documented target construct, such as Compose ports split across a Kubernetes Service and container port, NixOS hardening flags placed in `extraOptions`, or service dependencies recorded alongside an `io.critx.depends-on` label.
- `context_only`: contextual metadata retained for review that does not change single-container execution.
- `blocked`: obligations that the target cannot satisfy without loss, such as `replicas > 1` or rolling surge on single-host runtimes, multi-service stacks targeting `pod`, or duplicate host ports.

When `dispositions.blocked` is non-empty, ReGen reports `"decision": "blocked"`, writes no candidate, and exits `4`. Supply `--allow-loss` only for explicit partial review; ReGen records `"decision": "partial-review-with-loss"` and keeps every blocked item visible in `receipt.json`.

### Screen images, secrets, and imperative hooks

ReGen refuses mutable tags such as `:latest` with `sha256_pin_required` before writing output. It also screens service IDs, image references, command arguments, and environment bindings for inline credentials — including PEM blocks, JWTs, cloud access keys, API tokens, credentialed URIs, sensitive variable names paired with literal values, and Kubernetes Secret payloads — stopping with `inline_secret_forbidden` or `sensitive_name` without echoing the secret value. Handle-only secret bindings (`secretKeyRef`, Compose secret handles, and Quadlet `Secret=`) remain allowed.

Across the five configuration-management and IaC profiles, ReGen refuses imperative host escapes and unrendered runtime templates fail-closed:

- `ansible`: refuses `shell`, `raw`, `command`, and `script` tasks (`imperative_shell_forbidden`), Vault or dynamic lookups (`inline_secret_forbidden`), and unrendered Jinja expressions (`unrendered_template_forbidden`).
- `terraform`: refuses `local-exec` and `remote-exec` provisioners (`imperative_provisioner_forbidden`), external data sources (`external_data_source_forbidden`), and unrendered `${...}` interpolations (`unrendered_template_forbidden`).
- `puppet`: refuses `exec` resources and `generate` or `Deferred` calls (`imperative_exec_forbidden`), plus unrendered variable interpolations (`unrendered_template_forbidden`).
- `chef`: refuses shell or Ruby execution blocks (`imperative_exec_forbidden`) and arbitrary host Ruby calls or `#{...}` interpolation (`imperative_ruby_forbidden`).
- `salt`: refuses `cmd.*` execution states (`imperative_cmd_forbidden`), Jinja syntax, and `#!` renderer shebangs (`salt_template_forbidden`).

### Inspect a projection as an interactive diagram

Attach `--diagram NEW_DIR` (with optional `--diagram-depth summary|steps|structure|full`) to any `regen workload` command to write an offline multi-depth HTML book beside the JSON receipt:

```sh
regen workload --from puppet --to k8s --input examples/deployment/source.pp \
  --diagram puppet-k8s-book --diagram-depth full --public-data --ack-projection-only --json
```

Open `puppet-k8s-book/index.html` to drill from the overview down to per-service cross-format field mappings and byte spans. Standalone `regen diagram --from workload` and `--from rollout` export saved receipts to SVG, PNG, TikZ, CeTZ, Mermaid, or PlantUML ([Generate diagrams from traces and deployments](diagrams.md#generate-diagrams-from-traces-and-deployments)).

## Derive deterministic CritX CERT policies

ReGen generates schema-validated `critx-cert-policy/1` (`release: "Hephaestus"`) artifacts directly from hardened deployments, requirements, Foundation plans, and GSN `/2` assurance cases without heuristics or natural-language guessing:

- **From any of the ten deployment profiles (`compose`, `k8s`, `quadlet`, ... -> `cert-policy`):** emits `binding_field_equals` criteria against canonical `workload.json` for `/services/<i>/id`, `/services/<i>/image`, `/services/<i>/read_only` (when `true`), and `/services/<i>/ports` (when non-empty). Any unpinned `:latest` or digest-less image fails closed with `cert_policy_unpinned_image`.
- **From requirements (`rst-needs`, `reqif`, `needs-json`, `sysml`, `sysml-json`) and `plan` -> `cert-policy`:** extracts explicit machine-checkable policy attributes (`cert_check`, `cert_path` or `cert_artifact`, `cert_pointer`, `cert_expected`) with source byte-span provenance. Prose-only requirements are excluded under a declared rule by default (or refused when `--loss` sets `residue="refuse"`), and inputs yielding zero machine-checkable criteria always fail closed with `cert_policy_empty`.
- **From `assurance-case` (`critx.assurance-case/2`) -> `cert-policy`:** emits `artifact_valid`, `assurance_case_structure`, `assurance_case_evidence_binding`, and `assurance_case_completeness` criteria on `assurance-case.json`, plus `binding_matches` criteria for every unique solution `evidence.path`.

```sh
regen convert --from compose --to json --input examples/documentation/showcase/compose.yaml --output cell-workload
regen convert --from compose --to cert-policy --input examples/documentation/showcase/compose.yaml --output cell-policy
regen convert --from cert-policy --to csv --input cell-policy/result.json --output cell-policy-table
```

Flat `cert-policy` files exchange bidirectionally with `csv` (`id,check,target_kind,target,pointer,expected`) and chain via CSV to `jsonl`, `html`, `xhtml`, and `xml`; nested `metric` expressions refuse flat CSV projection fail-closed with `cert_policy_csv_metric`. Once `critx-cert assess` evaluates an inventory against your policy, feed the resulting `critx.examination/1` JSON back into ReGen (`--from examination --to csv|rst-needs|inventory`) to publish obligation tables or verification records.

## Compare a launch

For minimal single-container launch declarations using the formal `critx.public-workload/1` four-field profile (`pod`, `nixos`, and `quadlet`), ReGen preserves byte-exact canonical round trips across all six directions checked against the Lean launch correspondence suite:

```sh
regen workload --from pod --to quadlet --input examples/deployment/source.pod.json --public-data --ack-projection-only --json
```

Expect exit `0`, `decision: projection-only-review`, `applied: false`, and `checks.exact_reverse_bytes: true`. The [example Pod](../examples/deployment/source.pod.json), [NixOS options](../examples/deployment/source.nixos.json), and [passive Quadlet unit](../examples/deployment/source.container.review) carry four fields identically in every direction:

| Field | Observation |
| --- | --- |
| Logical name | `reviewer` |
| Image | `registry.example.invalid/critx/reviewer` with its full SHA-256 digest |
| Arguments | `inspect`, `--mode=offline`, `--limit=2`, in order |
| Environment | `PUBLIC_LEVEL=info`, `PUBLIC_REGION=eu-test` |

### Review an exported candidate

Export a candidate directory and `receipt.json` outside live service-manager search paths, then re-verify the directory against the unchanged source:

```sh
regen workload --from pod --to nixos --input examples/deployment/source.pod.json --output launch-review --public-data --ack-projection-only --json
regen workload --from pod --to nixos --input examples/deployment/source.pod.json --verify launch-review --public-data --ack-projection-only --json
```

Expect exit `0` and `inventory_matches: true`; exit `4` reports any missing, extra, or modified file. Replace `--verify launch-review` with `--candidate FILE` to compare an existing file in place without writing an output directory.

## Review a stack

A single-container launch match does not establish that an orchestrated multi-object stack can run. Compare the [detached stack inventory](../proofs/lean/stack.json) with a matching Pod to inspect the unresolved cluster obligations:

```regen-diagram
{
  "format":"regen.diagram/1", "id":"deployment-review", "root":"bindings",
  "title":"Why a launch match cannot move a stack",
  "description":"The workload needs two versioned keys. Traffic depends on the readiness of the selected workload.",
  "views":[{
    "id":"bindings", "title":"Review the three unobserved bindings", "size":"fit",
    "description":"The inventory declares relationships at snapshot 42. It does not report that either key is available or that traffic can flow.",
    "layout":{"kind":"architecture","direction":"right"},
    "nodes":[
      {"id":"terms","label":"ConfigMap","technical":"terms, revision 4","description":"The workload requires the terms.txt key. The inventory includes its name only."},
      {"id":"peer","label":"Secret handle","technical":"peer, revision 7","description":"The peer.pem binding names a required key. Do not include its value."},
      {"id":"workload","label":"Deployment","technical":"reviewer, revision 9","description":"Three replicas, one surge slot, no unavailable replicas and distinct hosts. The launch comparison does not establish those conditions.","focal":true},
      {"id":"traffic","label":"Service","technical":"read, revision 6","description":"The service selects reader and routes port 80 to 8300 only when the backend is ready."}
    ],
    "edges":[
      {"id":"terms-key","from":"terms","to":"workload","label":"terms.txt"},
      {"id":"peer-key","from":"peer","to":"workload","label":"peer.pem"},
      {"id":"ready","from":"workload","to":"traffic","label":"Readiness"}
    ]
  }]
}
```

Supply the stack inventory and the Pod together:

```sh
regen workload --input proofs/lean/stack.json --launch examples/deployment/source.pod.json --public-data --ack-projection-only --json
```

Expect exit `4` and `BLOCKED` on both routes, with a null candidate and all eight unresolved obligations (`configBinding`, `credentials`, `launchPolicy`, `placement`, `readiness`, `replicas`, `rollout`, and `service`). See the [CLI contract](agents/cli.md#workload-review) for schemas and limits, and [Lean agreement](agents/qualification.md#lean-agreement) for the formal correspondence checks.

## Select fields for a release check

Use a [surgical edit](convert.md#edit-and-restore-a-file) to redact private values before sharing a review copy. Keep the original and the undo data private. For a deployment, retain the image digest and replace inline credentials with supported secret handles. A reader that detects a literal secret refuses the input before creating a receipt.

```regen-diagram
{
  "format":"regen.diagram/1", "id":"policy-review", "root":"policy",
  "title":"From redaction to release criteria",
  "description":"Review the target representation before choosing a pinned manifest for policy derivation.",
  "views":[{
    "id":"policy", "title":"Workload dispositions and CERT gates", "size":"fit",
    "description":"The technical label on each disposition names its receipt field. Only a pinned deployment supplies the service criteria.",
    "layout":{"kind":"architecture","direction":"right"},
    "nodes":[
      {"id":"edit","label":"Surgical redaction","technical":"regen edit","description":"Replace the selected private value. Keep the original bytes and private openings outside the review package."},
      {"id":"review","label":"Check the projection","technical":"regen workload","focal":true,"description":"Inspect each field against the selected target and compare the candidate on readback."},
      {"id":"carried","label":"carried","technical":"preserved","description":"The target carries a native counterpart, such as a pinned service image."},
      {"id":"lowered","label":"lowered","technical":"reconstructed","description":"Check the target construct. A port can require both a Service and a container port."},
      {"id":"screened_out","label":"screened_out","technical":"context_only","data":{"kind":"component","role":"optional"},"description":"Exclude review metadata from runtime expectations. The receipt still records it."},
      {"id":"unsupported","label":"unsupported","technical":"blocked","description":"An unmet obligation blocks a complete projection. A partial review leaves the obligation open.","data":{"kind":"component","role":"boundary"}},
      {"id":"manifest","label":"Pinned target manifest","data":{"kind":"component","role":"input"},"description":"Select the reviewed deployment with its service IDs, image digests, ports and read-only settings."},
      {"id":"gates","label":"Derived CERT gates","technical":"critx-cert-policy/1","focal":true,"data":{"kind":"component","role":"store"},"description":"Each binding_field_equals criterion compares a service field in workload.json with its expected value."}
    ],
    "edges":[
      {"id":"public","from":"edit","to":"review","label":"Public input"},
      {"id":"direct","from":"review","to":"carried","label":"Native"},
      {"id":"adapt","from":"review","to":"lowered","label":"Rebuilt"},
      {"id":"context","from":"review","to":"screened_out","label":"Context"},
      {"id":"stop","from":"review","to":"unsupported","label":"Unmet"},
      {"id":"native-value","from":"carried","to":"manifest","label":"Value"},
      {"id":"checked-value","from":"lowered","to":"manifest","label":"Readback"},
      {"id":"derive","from":"manifest","to":"gates","label":"Service fields"}
    ]
  }]
}
```

In this review, `screened_out` means excluded from execution. The receipt retains that information under `context_only`. An unsupported obligation stays open even when a partial projection produces a candidate.

Pass the pinned manifest to `regen convert --to cert-policy`. The [policy generator](../crates/regen-formats/src/cert/policy_gen.rs) derives criteria from the service declarations. Keep the disposition receipt alongside the policy to account for obligations outside those criteria.
