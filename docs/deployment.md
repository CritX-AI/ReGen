<!-- SPDX-License-Identifier: Apache-2.0 -->
# Compare deployment inputs

Can you move a launch declaration from a Kubernetes Pod to Podman without changing the arguments the process receives? ReGen 2.2 compares the workload name, pinned image reference, ordered arguments and public environment. It can write an inert proposal for review. A stack with a controller, credentials or traffic policy needs a separate decision.

## From requirements to a routing check

Before a release, the platform team needs to check the ledger service's routing without switching traffic. Does the proposed Podman job check the same port and revision as the Kubernetes job? Start with the [five requirements](../examples/documentation/showcase/requirements.md). Their **Acceptance** cells supply exact values. Each ID selects a design field. The reader does not guess values from the prose.

```regen-showcase
{"producer":"deployment-review","layout":"stack"}
```

1. Open [Design](#doc-showcase-1~level-design). `REQ-DEP-2` supplies `service.port`. The [Pod template](../examples/documentation/showcase/launch-pod.json.tera) places `--port=8443` in the second argument. This does not publish a network port. The [launch settings](../examples/documentation/showcase/launch-settings.json) must match the image digest in `REQ-DEP-5`.
2. Compare the [NixOS options](#doc-showcase-1~level-nixos-options) with the [Quadlet](#doc-showcase-1~level-podman-quadlet). [Trace](#doc-showcase-1~level-trace) reads the three files back and checks the argument positions, public region, name and image against the table.
3. Choose [Render](#doc-showcase-1~level-render) to inspect the report check. Download **Design report** and open it offline. Each row shows the requirement, its design field and what the target readers found. The inventory identifies the exact inputs by byte count and SHA-256.

To reproduce the example in a disposable 2.2 checkout, use the default CLI and `jq` 1.7 or newer. The first command refreshes both recorded guide examples. Extract the generated artifacts without adding a newline. Run in a fresh directory at the checkout root with no previous `review-report` output.

```sh
regen documentation --record-showcase .
case_file=examples/documentation/showcase/deployment-review.json
jq -j '.model.artifacts[] | select(.id=="launch-pod").content' "$case_file" > ledger.pod.json
jq -j '.model.artifacts[] | select(.id=="field-trace").content' "$case_file" > field-trace.json
regen render --input field-trace.json --template examples/documentation/showcase/deployment-report.html --output review-report
```

Open `review-report/index.html`. Change **only** the acceptance value for `REQ-DEP-2` to `9443` and repeat in a fresh copy. The design field, Pod argument, NixOS `cmd`, Quadlet `Exec` and report must change together. Remove the region requirement instead and recording stops before replacing the review. The [template](../examples/documentation/showcase/deployment-report.html) formats the recorded result. Rendering an edited trace by itself does not repeat the comparison.

## Compare a launch

Use the 2.2 checkout. Build the optional reader and run it from the repository root. The [example Pod](../examples/deployment/source.pod.json) contains public test data and an intentionally unresolvable registry name. No image download is needed.

```sh
cargo build --locked --release -p regen-cli --features workload
export PATH="$PWD/target/release:$PATH"
regen workload --from pod --to quadlet \
  --input examples/deployment/source.pod.json \
  --public-data --ack-projection-only --json
```

Read `decision` first. `projection-only-review` means the target reader recovered the four fields and the inverse recovered the exact source bytes. `applied` is false. The receipt includes input literals, so use the two acknowledgements only after checking every input for private values.

The public example carries these values through all six directions:

| Field | Observation |
| --- | --- |
| Logical name | `reviewer` |
| Image | `registry.example.invalid/critx/reviewer` with its full SHA-256 reference |
| Arguments | `inspect`, `--mode=offline`, `--limit=2`, in that order |
| Environment | `PUBLIC_LEVEL=info`, `PUBLIC_REGION=eu-test` |

Choose two different formats. Download the [Pod JSON](../examples/deployment/source.pod.json), the [selected NixOS options](../examples/deployment/source.nixos.json) or the [passive Quadlet example](../examples/deployment/source.container.review). Preserve the final line feed and the JSON field order.

| Target | Candidate | What the comparison leaves open |
| --- | --- | --- |
| `pod` | Single Pod with one `main` container and `restartPolicy: Never` | Namespace, admission defaults, scheduling and service account |
| `nixos` | Selected OCI options as JSON and an unevaluated `candidate.nix` | Module merges, host configuration, restart policy and effective service |
| `quadlet` | `candidate.container.review` with a literal argument vector | Unit filename, manager scope, generated dependencies and overrides |

## From release JSON to a routing check

The [conversion example](convert.md#doc-showcase-1~level-convert) starts with a release manifest instead. Its reconstructed JSON feeds the [same site configuration](../examples/documentation/showcase/launch-site.json). Only the service name, port, revision and first region enter the check. The template supplies `--no-activate` regardless of `enabled`. Ownership, route definitions and other regions stay in the document.

Use the `ledger.pod.json` extracted above to export both review candidates with the workload-enabled CLI. The output directories must be new.

```sh
regen workload --from pod --to nixos --input ledger.pod.json --output nixos --public-data --ack-projection-only --json
regen workload --from pod --to quadlet --input ledger.pod.json --output quadlet --public-data --ack-projection-only --json
```

Compare `nixos/candidate.nixos.json` and the unevaluated `nixos/candidate.nix` with `quadlet/candidate.container.review`. In the NixOS fragment the relevant options are:

```nix
autoStart = false;
entrypoint = null;
cmd = [ "check-release-routing" "--port=8443" "--revision=9007199254740993" "--no-activate" ];
environment = {
  "PUBLIC_REGION" = "eu-west";
};
```

The corresponding Quadlet lines are:

```ini
Exec=check-release-routing --port=8443 --revision=9007199254740993 --no-activate
Environment=PUBLIC_REGION=eu-west
```

Both `receipt.json` files must identify the same source digest. Verify that every digit of `9007199254740993` survives. The readers check the selected options and the passive Quadlet, not the result of Nix evaluation or systemd activation.

## Review an exported candidate

Choose a new directory outside service-manager search paths and synchronization folders. The first command exports the passive files and `receipt.json`. The second recomputes the expected inventory. It must match every filename and byte.

```sh
regen workload --from pod --to nixos \
  --input examples/deployment/source.pod.json --output launch-review \
  --public-data --ack-projection-only --json
regen workload --from pod --to nixos \
  --input examples/deployment/source.pod.json --verify launch-review \
  --public-data --ack-projection-only --json
```

To compare a separately supplied declaration without writing files, replace `--verify launch-review` with `--candidate examples/deployment/source.nixos.json`. Swap the last two arguments in a copy of that candidate. ReGen reports `args/1` and `args/2`, changes the decision to `blocked` and exits with 4. A malformed declaration is a different failure: the reader refuses it before comparison.

## Review a stack

The [detached stack inventory](../proofs/lean/stack.json) asks only about the image. Its Deployment still requires two keys, a rollout policy and a readiness check before the Service can route traffic. The arrows describe provider-to-consumer obligations, not object creation order.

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

```sh
regen workload --input proofs/lean/stack.json \
  --launch examples/deployment/source.pod.json \
  --public-data --ack-projection-only --json
```

Expect exit **4** and `BLOCKED` on both routes. Each has a null candidate and eight unresolved needs: configuration binding, credentials, controller reconciliation, placement, readiness, replica count, rollout and service routing. Narrowing the request does not remove a feature from the source. Reading a secret handle never retrieves a credential.

For scheduling questions, [plan startup waves](orchestration.md) from an explicitly supplied dependency graph. The [CLI contract](agents/cli.md#workload-review) defines the byte grammar and limits. [Lean agreement](agents/qualification.md#lean-agreement) covers the six example projections and the blocked stack.
