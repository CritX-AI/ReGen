<!-- SPDX-License-Identifier: Apache-2.0 -->
# Compare deployment inputs

Moving a service between deployment formats can change its published ports, restart policy, image pin or access to host resources. ReGen compares those settings across ten deployment and configuration-management profiles so you can review each change before provisioning a host.

Use `regen convert`, `regen normalize`, `regen roundtrip`, `regen trace` and `regen measure` with any of the ten profiles. You can also exchange the workload model (`critx.workload-spec/2`) with JSON, YAML and TOML or chain conversions with `--via`.

Run `regen workload` offline to review field dispositions, plan startup waves or audit outstanding stack obligations without contacting a registry or cluster.

## Separation of concerns: transformation, provisioning, and audit

CritX separates offline transformation from live infrastructure orchestration and post-execution audit:

- ReGen (`regen convert`, `regen trace`, `regen diagram`, and `regen workload --rollout`) performs deterministic offline two-way transformations, multi-hop `--via` chains, byte-span element traces, four-depth diagrams, and static startup-wave modeling without contacting clusters, mutating hosts, or dispatching jobs.
- CritX Workflow (`critx-workflow infra` and `critx-workflow delegate`) consumes ReGen's deterministic deployment outputs to stage and provision runner cells and verification infrastructure, and orchestrates multi-agent delegation and check execution.
- CritX CERT (`critx-cert`) audits the resulting SHA-256 inventories offline against frozen review bindings.

## Convert, chain, and round-trip deployment profiles

Convert directly between any two of the ten deployment formats, chain across intermediates, or exchange structured `critx.workload-spec/2` specifications bidirectionally with JSON, YAML, and TOML:

```sh
regen convert --from compose --to terraform --input examples/deployment/source.compose.yaml --output tf-out --evidence none --json
regen convert --from compose --via k8s --to nixos --input examples/deployment/source.compose.yaml --output nixos-via-k8s --evidence none --json
regen roundtrip --from compose --via terraform --input examples/deployment/source.compose.yaml --output compose-tf-rt
regen trace --from compose --to quadlet --input examples/deployment/source.compose.yaml > compose-quadlet-trace.json
```

`regen convert` writes deterministic output filenames tailored to downstream consumers such as `critx-workflow infra setup` (see the table below). Multi-service stacks targeting single-service `pod` fail closed with `workload_multi_service_pod` before writing any output directory.

## From Compose to multi-target review

A local ReGen 2.2 and CritX CERT verification cell audits release bundles over one HTTPS endpoint. The [Compose stack](../examples/documentation/showcase/compose.yaml) starts `bundle-store` first; `regen-mcp` waits for `pg_isready` before opening its internal MCP HTTP endpoint, and `cert-gate` waits for `regen-mcp` readiness before serving `8443:8443/tcp`.

`bundle-store` and `regen-mcp` expose ports 5432 and 8787 only inside the cell. Compose `ports` entries require an explicit host port because dynamic publication cannot be reconstructed; use `expose` for internal listeners.

The [six verification-cell requirements](../examples/documentation/showcase/requirements.md) (`REQ-REL-1` through `REQ-REL-6`) cover image digest pins, host exposure, persistent bundle storage, read-only profile and policy mounts, container hardening, resource budgets, and health-gated startup waves. `bundle-store` receives 512M and 1.0 CPU, while `regen-mcp` and `cert-gate` each receive 256M and 0.5 CPU, totaling 1 GiB and 2.0 vCPUs.

```regen-showcase
{"producer":"deployment-review","layout":"auto"}
```

1. Compare [Kubernetes](#doc-showcase-1~level-k8s-manifest), [Terraform](#doc-showcase-1~level-terraform-hcl), [Ansible](#doc-showcase-1~level-ansible-playbook), [NixOS](#doc-showcase-1~level-nixos-options), [Quadlet](#doc-showcase-1~level-podman-quadlet), and [Service CSV](#doc-showcase-1~level-service-table). Kubernetes Services require an external ingress to reach `cert-gate` from outside the cluster, and Deployments restart with `Always`. Ansible task order, Terraform dependencies, and NixOS systemd ordering still require runtime readiness checks.
2. Open [Rebuild](#doc-showcase-1~level-reconstruct), [Redact PII](#doc-showcase-1~level-surgical-edit), and [CERT inventory](#doc-showcase-1~level-release-inventory). ReGen reconstructs Compose from Terraform HCL and from CSV rows, redacts `/operator_contact` in the gate policy with exact byte-for-byte reversal under private openings, and seals all 15 deliverables into a canonical `critx.inventory/1` record for offline `critx-cert audit` verification.
3. Open [Refuse](#doc-showcase-1~level-refuse-unpinned). Replacing the `cert-gate` digest pin with `:latest` fails closed with `sha256_pin_required` at `services.cert-gate.image` and writes zero candidate bytes.
4. Open [Report](#doc-showcase-1~level-render) or **Explore**. Follow the `regen-mcp` memory limit through a projection, the readback audit, and the report's HTML byte ranges.

To reproduce the round trip, CSV exchange, and startup proposal, run these commands from the repository root:

```sh
stack=examples/documentation/showcase/compose.yaml
regen workload --rollout "$stack" --from compose --public-data --ack-projection-only --json
regen roundtrip --from compose --via terraform --input "$stack" --output cell-roundtrip
regen convert --from compose --to csv --input "$stack" --output cell-table
regen documentation --record-showcase .
case_file=examples/documentation/showcase/deployment-review.json
jq -j '.model.artifacts[] | select(.id=="field-trace").content' "$case_file" > field-trace.json
regen render --input field-trace.json --template examples/documentation/showcase/deployment-report.html --output trace-report
```

Open `trace-report/index.html`. The report numbers the three waves from 1, corresponding to slots 0 through 2 in the proposal. Recording stops if a requirement changes without a matching Compose change. The image references are illustrative pins for offline review. Verify registry content, policy files, certificates and live health checks before activation.

## Inspect per-field disposition ledgers with `regen workload`

When a change-control workflow needs the explicit four-tier disposition receipt (`critx.workload-review/2`) alongside the unevaluated NixOS `candidate.nix` module supplement, invoke `regen workload` with `--public-data` and `--ack-projection-only`:

```sh
regen workload --from compose --to terraform --input examples/deployment/source.compose.yaml --output tf-review --trace tf-review/element-trace.json --public-data --ack-projection-only --json
```

Expect exit `0`, `"decision": "projection-only-review"`, and `"applied": false`. Supply `--trace FILE` on any route (or `"include_trace": true` on MCP `regen_workload`) to emit a `regen.element-trace/1` document linking exact UTF-8 byte spans in the source manifest to exact UTF-8 byte spans in the generated candidate across every service and field.

The receipt classifies every field into four disposition buckets:

- `preserved`: carried verbatim into a native counterpart in the target format.
- `reconstructed`: expressed through a documented target construct, such as Compose ports split across a Kubernetes Service and container port, NixOS hardening encoded in `extraOptions`, or service dependencies projected to target ordering clauses alongside an `io.critx.depends-on` label.
- `context_only`: contextual metadata recorded for review that does not alter single-container execution.
- `blocked`: target obligations that cannot be satisfied without silent loss, such as `replicas > 1` or rolling-update surge projected onto single-host targets, multi-service stacks projected onto single-Pod `pod`, or host-port collisions.

When `dispositions.blocked` is non-empty, ReGen sets `"decision": "blocked"`, writes no candidate, and exits `4`. Pass `--allow-loss` only for explicit review-only partial projections; ReGen records `"decision": "partial-review-with-loss"` and retains every blocked item in the receipt.

| Format | Scope | Output (`convert` / `workload`) |
| --- | --- | --- |
| `compose` | Single- or multi-service Compose YAML (services, ports, volumes, healthcheck, deploy, dependencies, handle-only secrets) | `result.compose.yaml` / `candidate.compose.yaml` |
| `k8s` | Multi-document Kubernetes YAML (Deployment, Pod, Service, ConfigMap, handle-only Secret) | `result.k8s.yaml` / `candidate.k8s.yaml` |
| `pod` | Single-container Kubernetes v1 Pod JSON (`critx.public-workload/1` or extended single-service spec) | `result.pod.json` / `candidate.pod.json` |
| `nixos` | NixOS `virtualisation.oci-containers` JSON (plus unevaluated `candidate.nix` fragment under `regen workload`) | `result.nixos.json` / `candidate.nixos.json` |
| `quadlet` | Podman Quadlet `[Unit]`, `[Container]`, `[Service]`, and conditional `[Install]` directives | `result.container` / `candidate.container.review` |
| `ansible` | Ansible playbook YAML (`podman_container`, `docker_container`, handlers, notify) | `result.ansible.yaml` / `candidate.ansible.yaml` |
| `terraform` | `tofu fmt`-exact Terraform/OpenTofu HCL2 (`docker_container`, plus `.tf.json`, Podman, and Kubernetes readers) | `result.tf` / `candidate.tf` |
| `puppet` | Puppet 8 manifest (`podman::container`, `docker::run`, `docker::container`, ordering arrows, and notification edges) | `result.pp` / `candidate.pp` |
| `chef` | Declarative Chef Infra Ruby DSL (`docker_container`, `podman_container`, subscribes, notifies) | `result.rb` / `candidate.rb` |
| `salt` | SaltStack SLS YAML (`docker_container.running`, `podman.running`, `container_resource.running`, requisites) | `result.sls` / `candidate.sls` |

### Fail-closed image, secret, and imperative-escape screening

ReGen rejects unpinned mutable tags (such as `:latest`) with `sha256_pin_required` before writing any output. It screens all service IDs, image strings, command arguments, environment keys, and environment values for embedded credentials — including PEM headers, JWTs, cloud access keys, API tokens, credentialed URIs, sensitive variable names paired with literal values, and Kubernetes Secret payloads — failing closed with `inline_secret_forbidden` or `sensitive_name` without echoing the secret text. Handle-only secret references (`secretKeyRef`, Compose secret handles, and Quadlet `Secret=` handles) remain permitted.

Across the five configuration-management and IaC formats, ReGen also refuses imperative host escapes and unrendered runtime templates before emitting any output:

- `ansible`: refuses imperative shell/raw/command/script tasks (`imperative_shell_forbidden`), Vault or lookup expressions (`inline_secret_forbidden`), and unrendered Jinja syntax (`unrendered_template_forbidden`).
- `terraform`: refuses local-exec and remote-exec provisioners (`imperative_provisioner_forbidden`), external data sources (`external_data_source_forbidden`), and unrendered `${...}` interpolations (`unrendered_template_forbidden`).
- `puppet`: refuses `exec` resources and `generate` or `Deferred` calls (`imperative_exec_forbidden`), plus unrendered variable interpolations (`unrendered_template_forbidden`).
- `chef`: refuses imperative shell/Ruby execution blocks (`imperative_exec_forbidden`) and arbitrary Ruby host calls or `#{...}` interpolation (`imperative_ruby_forbidden`).
- `salt`: refuses `cmd.*` execution states (`imperative_cmd_forbidden`), Jinja templates, and `#!` renderer shebangs (`salt_template_forbidden`).

## Industry-scale engineering workflows

### Brownfield CM-to-immutable fleet modernization

Regulated aerospace test benches, automotive HIL clusters, and banking DMZ edge nodes frequently carry container definitions written in Puppet, Chef, or SaltStack. Migrating those fleets to rootless Podman Quadlet, NixOS OCI containers, or Kubernetes manually risks losing read-only mounts, capability drops, or startup order while letting unpinned tags or shell hooks slip through review.

Platform engineers can ingest legacy CM manifests offline, screen out imperative host hooks and mutable tags automatically, transform directly to `quadlet`, `nixos`, or `k8s` via `regen convert` (or emit a disposition ledger via `regen workload`), and attach byte-bound element traces for change-control boards:

```sh
regen workload --from puppet --to quadlet --input examples/deployment/source.pp --output modern-quadlet --trace modern-quadlet/element-trace.json --public-data --ack-projection-only --json
```

### Multi-tier Day-0, Day-1, and Day-2 infrastructure handoffs

Engineering organizations routinely split ownership across Day-0 Terraform HCL, Day-1 Ansible playbooks or SaltStack states, and Day-2 Podman Quadlet, NixOS, or Kubernetes runtimes. ReGen transforms and audits container invariants and startup DAGs across every boundary in the chain while producing deterministic artifacts, exact byte-span traces, and fail-closed screening against known secret patterns and sensitive keys.

```sh
regen workload --from terraform --to ansible --input examples/deployment/source.tf --output day1-ansible --trace day1-ansible/element-trace.json --public-data --ack-projection-only --json
```

## Compare a launch

For minimal single-container launch declarations using the formal `critx.public-workload/1` four-field profile (`pod`, `nixos`, and `quadlet`), ReGen preserves byte-exact canonical round-tripping across all six directions verified against the Lean launch correspondence suite:

```sh
regen workload --from pod --to quadlet --input examples/deployment/source.pod.json --public-data --ack-projection-only --json
```

Expect exit `0`, `decision: projection-only-review`, `applied: false`, and `checks.exact_reverse_bytes: true`. The [example Pod](../examples/deployment/source.pod.json), [selected NixOS options](../examples/deployment/source.nixos.json), and [passive Quadlet example](../examples/deployment/source.container.review) carry these four values identically in all six directions:

| Field | Observation |
| --- | --- |
| Logical name | `reviewer` |
| Image | `registry.example.invalid/critx/reviewer` with its full SHA-256 reference |
| Arguments | `inspect`, `--mode=offline`, `--limit=2`, in that order |
| Environment | `PUBLIC_LEVEL=info`, `PUBLIC_REGION=eu-test` |

## From release JSON to a routing check

The [conversion example](convert.md#doc-showcase-1~level-convert) starts with a release manifest, round-trips it through TOML, and projects a passive routing-check Pod (`--no-activate`, `restartPolicy: Never`). Extract `launch-pod` from `examples/documentation/showcase/document-engine.json` and export both NixOS and Quadlet candidates into fresh output directories:

```sh
jq -j '.model.artifacts[] | select(.id=="launch-pod").content' \
  examples/documentation/showcase/document-engine.json > ledger.pod.json
regen workload --from pod --to nixos --input ledger.pod.json --output nixos --public-data --ack-projection-only --json
regen workload --from pod --to quadlet --input ledger.pod.json --output quadlet --public-data --ack-projection-only --json
```

Both `receipt.json` files bind the same source digest and confirm that every digit of revision `9007199254740993` survives verbatim.

## Review an exported candidate

1. Choose a new directory outside service-manager search paths and synchronization folders.
2. Export the candidate, `receipt.json`, and optional bundled `element-trace.json`, then verify the directory against the unchanged source:

```sh
regen workload --from pod --to nixos --input examples/deployment/source.pod.json --output launch-review --public-data --ack-projection-only --json
regen workload --from pod --to nixos --input examples/deployment/source.pod.json --verify launch-review --public-data --ack-projection-only --json
```

3. Expect exit `0` and `inventory_matches: true`. Exit `4` signals a missing, additional, or modified file.
4. To compare a separately supplied declaration without writing files, replace `--verify launch-review` with `--candidate FILE`. Swapping two arguments in a copy of `source.nixos.json` reports `args/1` and `args/2`, marks the decision `blocked`, and exits `4`.

## Inspect a projection as an interactive diagram

Attach `--diagram NEW_DIR` (with optional `--diagram-depth summary|steps|structure|full`, defaulting to `full`) to any `regen workload` projection or `--rollout` command to install a standalone multi-depth HTML book alongside the JSON review:

```sh
regen workload --from puppet --to k8s --input examples/deployment/source.pp --diagram puppet-k8s-book --diagram-depth full --public-data --ack-projection-only --json
```

Open `puppet-k8s-book/index.html` to navigate from the end-to-end overview into admission and disposition checks, source and target artifact structures, and per-service cross-format field mappings with exact UTF-8 byte spans. Standalone `regen diagram --from workload` and `--from rollout` also export saved receipts to SVG, PNG, TikZ, CeTZ, or topology Mermaid and PlantUML ([Generate diagrams from traces and deployments](diagrams.md#generate-diagrams-from-traces-and-deployments)).

## Review a stack

1. Check that the Deployment name and launch ID both match the supplied Pod name; keep secret values outside the inventory.
2. Review the references at a single snapshot. The [detached stack inventory](../proofs/lean/stack.json) asks only about the image, while its Deployment still requires two keys, a rollout policy, and a readiness check before the Service can route traffic. Arrows describe provider-to-consumer obligations, not object creation order.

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

3. Supply the inventory and the Pod as separate inputs:

```sh
regen workload --input proofs/lean/stack.json --launch examples/deployment/source.pod.json --public-data --ack-projection-only --json
```

4. Expect exit `4` and `BLOCKED` on both routes, each with a null candidate and all eight unresolved obligations (`configBinding`, `credentials`, `launchPolicy`, `placement`, `readiness`, `replicas`, `rollout`, and `service`).

For startup ordering, conflict detection, and replacement-availability analysis, see [Plan startup waves](orchestration.md). The [CLI contract](agents/cli.md#workload-review) defines exact schemas, refusal codes, and limits; [Lean agreement](agents/qualification.md#lean-agreement) documents the formal correspondence suite.
