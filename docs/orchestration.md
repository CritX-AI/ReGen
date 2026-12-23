<!-- SPDX-License-Identifier: Apache-2.0 -->
# Plan startup waves

A web service needs a store. The store needs an external mount. Which job can start first, and what must someone observe before the next job starts? The ReGen 2.2 orchestration preview answers the ordering question from a frozen plan. It checks the observations in a separate operation.

Use the [workload-enabled build](deployment.md#compare-a-launch) from the root of the 2.2 checkout. This review consumes a typed plan, not a live Kubernetes, NixOS or systemd configuration. It never schedules a job on a host.

## Propose the earliest waves

The [sample plan](../examples/deployment/plan.json) selects two jobs in generation 9. In Quadlet realm 8 the dictionary assigns job keys `["quadlet",8,1,1]` to the store and `["quadlet",8,1,2]` to the web service. The mount `["quadlet",8,2,1]` is in the catalog but outside this startup transaction.

```sh
regen workload --plan examples/deployment/plan.json \
  --public-data --ack-projection-only --json
```

The result is a **proposal**. The store has wave 0 and the web service has wave 1. Neither observation has been supplied. `outstanding` lists occurrences 2 and 1 in the order of the consumer waves.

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

An edge points from provider to consumer. Every consumer must be selected. A wave is an ordering boundary, not a time estimate. Unrelated jobs can share a wave. The planner finds the earliest legal wave for each selected job without modeling a finite worker pool.

| Mode | Selection and order | Observation at the consumer wave |
| --- | --- | --- |
| `order` | The provider must be known. If selected, it runs earlier. | None |
| `required` | The provider must be selected. Membership alone permits the same wave. | None |
| `resource` | The provider must be known. A selected producer runs earlier. | The named resource is available. |
| `ready` | The provider must be known. A selected provider runs earlier. | The specified readiness condition holds. |
| `soft` | Advisory only. A missing provider remains visible. | None |

The example has two store-to-web edges. Occurrence 3 requires the store to be part of the transaction. Occurrence 1 imposes strict precedence and a readiness check. Removing occurrence 1 would allow both jobs in wave 0. A cycle of strict edges cannot be scheduled; a cycle of membership requirements alone can be feasible.

## Check the observations

The [example observations](../examples/deployment/observations.json) are synthetic. Each row binds the generation, complete edge, consumer wave and a positive result. In an operational review, obtain those rows independently. Do not turn the planner's obligation list into observations.

```sh
regen workload --plan examples/deployment/plan.json \
  --observations examples/deployment/observations.json \
  --public-data --ack-projection-only --json
```

| Change to the observation file | Status | Exit |
| --- | --- | --- |
| Supply both original rows in either order | `supported` | 0 |
| Drop the mount row or repeat a row | `unsupported` | 4 |
| Change generation 9 to 8 or the readiness boundary to 0 | `unsupported` | 4 |
| Supply a negative result or an unrelated edge | `unsupported` | 4 |

Read `diagnostics` for the cause. The report binds the plan and the captured evidence separately. A match establishes agreement with the supplied rows, not their authenticity or the current state of a service. See the [complete startup contract](agents/cli.md#startup-plan-review).

## Distinguish readiness from rollout safety

A [launch comparison](deployment.md) can preserve every argument while changing service availability. The [Lean rollout model](../proofs/lean/assessment/OrchestratorRollout.lean) gives two one-instance replacement histories. With one spare slot the admitted counts are `1, 1, 2, 1`. With one total slot they are `1, 0, 0, 1`. Both finish with the new instance admitted. Only the first keeps at least one instance admitted throughout.

The CLI checks startup dependencies, not those replacement histories. A claim about uninterrupted service needs a capacity policy, a sampling boundary and actual availability observations. The [startup model](../proofs/lean/assessment/Rollout.lean) and [agreement check](agents/qualification.md#lean-agreement) separate the proposed waves from those operational claims.
