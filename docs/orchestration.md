<!-- SPDX-License-Identifier: Apache-2.0 -->
# Plan startup waves

A startup order can put the database ahead of its clients without establishing when those clients can reach it. ReGen computes the earliest legal startup waves across ten deployment formats and checks independent readiness observations at each consumer’s wave.

The default build checks host ports, writable mounts and replacement capacity offline without scheduling jobs or starting services. Supported dependency declarations include Compose `depends_on`, systemd `After=` and `Requires=`, Puppet ordering arrows, Chef notifications and Ansible handlers.

CritX Workflow uses deployment transformations to provision runner cells and coordinate verification through `critx-workflow infra` and `critx-workflow delegate`. CritX CERT audits the resulting inventories and derived policies offline; see [Transform and rebuild deployments](deployment.md) and [Compare projections and derive policies](deployment-audit.md).

## Analyze a multi-service manifest directly

Supply a manifest in any of the ten supported deployment formats to `--rollout` with `--from`:

```sh
regen workload --rollout examples/deployment/source.compose.yaml --from compose --public-data --ack-projection-only --json
regen workload --rollout examples/deployment/source.tf --from terraform --public-data --ack-projection-only --json
```

This lets teams audit Day-0 Terraform dependency graphs, Day-1 Puppet, Chef, Salt, and Ansible ordering rules, and Day-2 Compose, Kubernetes, NixOS, and Quadlet startup waves with one deterministic engine.

ReGen extracts the service dependency graph and returns a `critx.rollout-review/1` report with:

- `key_dictionary` and `condition_dictionary`: mappings from deterministic job keys and condition codes (`service_started`, `service_healthy`, `service_completed_successfully`, `required_key`) back to service names.
- `slots`, `strict_dependencies`, and `obligations`: earliest legal startup waves and the readiness observations each consumer requires.
- `port_conflicts` and `mount_conflicts`: duplicate published host `ip:port/protocol` bindings and conflicting writable host bind or volume targets across concurrent services.
- `rollout_availability`: per-service replacement availability bounds derived from the formal `OrchestratorRollout` model (`desired`, `surge`, `floor`, `feasible`, `single_slot_gap`, and `deadlocked`).

If services form a strict dependency cycle, ReGen refuses with `rollout_strict_cycle` (exit `2`) and reports the exact cycle path using service names (for example, `api -> worker -> api`).

## Propose the earliest waves from a typed plan

When comparing an abstract cross-orchestrator startup transaction, supply a frozen `plan.json` directly. The [sample plan](../examples/deployment/plan.json) selects two jobs in generation `9`; in Quadlet realm `8`, job key `["quadlet",8,1,1]` is the store, `["quadlet",8,1,2]` is the web service, and `["quadlet",8,2,1]` is an external mount in the catalog outside the transaction.

```sh
regen workload --plan examples/deployment/plan.json \
  --public-data --ack-projection-only --json
```

Expect exit `0` and `status: proposal`. The store receives wave `0`, the web service receives wave `1`, and `outstanding` lists occurrences `2` and `1` in consumer wave order. On exit `2`, inspect the diagnostic to break a strict cycle or reduce the plan below the 262,144-byte ceiling.

```regen-diagram
{
  "format":"regen.diagram/1", "id":"startup-plan", "root":"startup",
  "title":"Startup order and independent checks",
  "description":"The external mount must be available to the store in wave zero. The web service depends on store readiness at wave one.",
  "views":[{
    "id":"startup", "title":"Generation 9: store before web", "size":"fit",
    "description":"The mount is external. Only store and web occupy slots. The required edge selects the store, while its readiness edge orders the jobs.",
    "layout":{"kind":"architecture","direction":"right"},
    "nodes":[
      {"id":"mount","label":"External mount","technical":"No startup slot","description":"Condition 3 must hold at the store boundary. The plan does not start this provider."},
      {"id":"store","label":"Store","technical":"Wave 0","description":"A resource observation is required at wave 0. Starting the process does not establish service readiness.","focal":true},
      {"id":"web","label":"Web service","technical":"Wave 1","description":"The store is a required job. Its readiness condition 41 must hold at the wave 1 boundary."}
    ],
    "edges":[
      {"id":"mount-check","from":"mount","to":"store","label":"Resource 3"},
      {"id":"store-check","from":"store","to":"web","label":"Ready 41"}
    ]
  }]
}
```

## Read the dependencies

An edge points from provider to consumer, and every consumer must be selected. A wave is an ordering boundary rather than a time estimate; unrelated jobs can share a wave.

| Mode | Selection and order | Observation at the consumer wave |
| --- | --- | --- |
| `order` | Provider must be known; if selected, runs earlier | None |
| `required` | Provider must be selected; membership alone permits the same wave | None |
| `resource` | Provider must be known; a selected provider runs earlier | Named resource is available |
| `ready` | Provider must be known; a selected provider runs earlier | Specified readiness condition holds |
| `soft` | Advisory only; a missing provider remains visible | None |

In the sample plan, occurrence `3` requires the store inside the transaction while occurrence `1` imposes strict precedence and readiness condition `41`. A cycle of strict edges cannot be scheduled; a cycle of membership edges alone can still be feasible.

## Check the observations

Collect observations independently of the planner. Each row identifies the generation, complete edge, consumer wave (`boundary`) and Boolean outcome (`passed`). The input determines how to bind the rows.

- For `--plan`, supply the row array for the unchanged typed plan.
- For `--rollout`, supply a bound observation envelope. Set `manifest_sha256` to the SHA-256 of the original manifest bytes and copy the proposal's complete `key_dictionary` and `generation` alongside the observation rows. A different manifest can assign the same numeric keys to different services. Require `observation_binding_verified: true` and `status: supported` before using the result. A matching envelope alone says nothing about readiness.

The [synthetic observations](../examples/deployment/observations.json) belong to the sample typed plan. Expect exit `0` and `status: supported` for the unchanged pair.

```sh
regen workload --plan examples/deployment/plan.json \
  --observations examples/deployment/observations.json \
  --public-data --ack-projection-only --json
```

| Change to the observation file | Status | Exit |
| --- | --- | --- |
| Supply both original rows in either order | `supported` | `0` |
| Drop the mount row or repeat a row | `unsupported` | `4` |
| Change generation `9` to `8` or the readiness boundary to `0` | `unsupported` | `4` |
| Supply a negative result or an unrelated edge | `unsupported` | `4` |

On exit `4`, inspect `diagnostics` and `outstanding` to pinpoint missing, duplicate, extra, stale, or negative evidence. The report binds plan and observation digests separately; matching rows never establish cryptographic authenticity or live service state. See the [startup plan contract](agents/cli.md#startup-plan-review).

## Distinguish readiness from rollout safety

A [deployment transformation](deployment.md) or [disposition audit](deployment-audit.md) can preserve every container argument while altering availability during replacement. The [Lean rollout model](../proofs/lean/assessment/OrchestratorRollout.lean) proves two fundamental replacement bounds reflected directly in `rollout_availability`:

- **Single-slot availability gap (`mandatory_gap`):** Replacing a single replica with zero surge (`desired = 1, surge = 0`) visits admitted counts `1, 0, 0, 1`, forcing a zero-instance gap even though both endpoints reach the new version. Adding one surge slot (`surge = 1`) visits `1, 1, 2, 1`, preserving `floor = 1` throughout.
- **Zero-surge deadlock (`stalled_is_fair`):** Requiring `floor == desired` with `surge = 0` stalls replacement unless spare capacity exists (`full_overlap_hosts = desired + surge`).

Manifest rollout analysis checks these static capacity bounds alongside startup dependencies; claiming uninterrupted production availability still requires runtime admission policies, sampling boundaries, and live availability observations. See [Lean agreement](agents/qualification.md#lean-agreement) for the correspondence suite.
