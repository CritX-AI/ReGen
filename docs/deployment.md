<!-- SPDX-License-Identifier: Apache-2.0 -->
# Transform and rebuild deployments

Platform teams frequently inherit container definitions scattered across legacy Ansible playbooks, Puppet manifests, Terraform HCL, or hand-edited Compose stacks. ReGen transforms, chains, edits, and reconstructs those manifests offline across ten deployment and configuration-management profiles without contacting a registry or mutating a host.

Use `regen convert`, `regen normalize`, `regen roundtrip`, `regen edit`, `regen trace`, and `regen measure` directly on any of the ten deployment profiles, or exchange the underlying `critx.workload-spec/2` model bidirectionally with JSON, YAML, TOML, and CSV service tables. When you need four-tier field disposition ledgers, launch or stack obligation checks, or deterministic CritX CERT policy derivation, continue to [Compare projections and derive policies](deployment-audit.md); for dependency DAGs and readiness reconciliation, see [Plan startup waves](orchestration.md).

## Convert, chain, and reconstruct across ten profiles

Convert directly between any two of the ten deployment formats, chain multi-hop migrations with `--via`, or check value restoration with `regen roundtrip`:

```sh
regen convert --from compose --to k8s --input examples/deployment/source.compose.yaml --output k8s-out
regen convert --from compose --to quadlet --input examples/deployment/source.compose.yaml --output quadlet-out
regen convert --from compose --via k8s --to nixos --input examples/deployment/source.compose.yaml --output nixos-via-k8s --evidence none
regen roundtrip --from compose --via quadlet --input examples/deployment/source.compose.yaml --output compose-quadlet-rt
regen trace --from compose --to quadlet --input examples/deployment/source.compose.yaml > compose-quadlet-trace.json
```

Multi-service stacks targeting `pod` stop with `workload_pod_multi_service` before ReGen creates an output directory. Mutable image tags such as `:latest` stop with `sha256_pin_required`.

Use one container per Pod or Deployment template, including Terraform Kubernetes resources. ReGen refuses sidecars, init containers, and ephemeral containers rather than checking only the first image. Supply Kubernetes `command` and `args` as string arrays.

A host binding such as `127.0.0.1:55432:5432/tcp` stays on the Pod as `hostIP` and `hostPort`. ReGen does not invent a Kubernetes Service for it. If the source also declares a Service on that port, it remains a separate listener. Check both listeners before deployment.

In JSON, YAML, and TOML, `services` can be a mapping keyed by service ID or an array of objects with unique `id` fields. The canonical model sorts services by ID. Use `depends_on` for startup order. In NixOS, `dependsOn` orders startup; an `io.critx.depends-on` label retains health and completion requirements for review. The label does not make systemd enforce them.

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

> [!NOTE]
> Use `regen convert` for direct format translation. It writes canonical target files such as `result.k8s.yaml` for GitOps repositories and `critx-workflow infra setup`.
>
> Use `regen workload` for [deployment review](deployment-audit.md). It writes candidate files alongside a four-tier field disposition ledger (`critx.workload-review/2`). Stack checks produce verdicts (`critx.stack-verdict/1`), and policy derivation produces CritX CERT policies (`critx-cert-policy/1`).

### Check the generated fixtures

The [validator test](../crates/regen-formats/tests/workload_external_validators.rs) checks values on 19 projections, including two returns to Compose. It also runs the installed validator bundle. To require the external checks, run this command on a network-isolated host with the pinned tools, schemas, and provider cache:

```sh
REGEN_EXTERNAL_VALIDATORS_BIN="$HOME/.local/share/critx/test-envs/bin" \
  cargo test --locked --offline -p regen-formats --features workload --test workload_external_validators
```

An explicit directory must exist and supply every required wrapper. With no override, the test looks in the same default directory and checks only the projected values if the directory is absent. The wrappers check different properties: for example, `nixfmt` parses the unevaluated module, and the Chef wrapper evaluates the generated fixture in a Ruby resource recorder. Run them only on these trusted fixtures. A pass does not establish runtime equivalence.

## From local storage to PostgreSQL

ReGen can carry a database schema and a workload through separate conversions and join them at a deployment manifest. A schema digest identifies the exact migration each service expects. Reading the generated manifests back checks the settings that survive each projection. A separate comparison checks what each edition of the service guide includes.

The station collector writes readings to SQLite on a mounted volume. The local inputs are the [Podman Pod](../examples/documentation/showcase/local-pod.json), [SQLite dump](../examples/documentation/showcase/local-schema.sqlite.sql) and [CommonMark guide](../examples/documentation/showcase/service-guide.md). The [regulated specification](../examples/documentation/showcase/regulated.rst) adds the PostgreSQL integration requirements.

```regen-showcase
{"producer":"deployment-review","layout":"auto"}
```

1. Open [Migrate](#doc-showcase-1~level-migrate). ReGen converts SQLite to PostgreSQL, then converts the result back. It compares two tables, five columns, three key constraints and ten seed values. The twenty-first link connects the two dump digests. In **Explore**, choose **Differences** and select **Migrate** to compare declared types.
2. Open [Configure](#doc-showcase-1~level-configure). The Compose projection replaces the SQLite mount and file setting with an internal PostgreSQL service. The collector requests a verified TLS connection and names the migration by SHA-256. Compare the [Kubernetes](#doc-showcase-1~level-kubernetes) and [Quadlet](#doc-showcase-1~level-quadlet) readbacks. Both keep the digest pins, nonzero user IDs and read-only root filesystems. PostgreSQL exposes no host port.
3. Compare [standard HTML](#doc-showcase-1~level-publish) with the [reStructuredText source](#doc-showcase-1~level-prepare). [Enrich](#doc-showcase-1~level-enrich) appends six Sphinx-Needs directives. [Export](#doc-showcase-1~level-export) sends the six requirements to ReqIF. The reverse conversion recovers the requirements appendix byte for byte. The shared prose and table stay outside the exchange.
4. Open [Derive](#doc-showcase-1~level-derive). The six `critx-cert-policy/1` criteria test the observed fields in `deployment.txt`. In order, `REQ-01` through `REQ-06` cover PostgreSQL TLS, database isolation, image digests, process isolation, migration integrity and 90-day audit retention.
5. Open [Render](#doc-showcase-1~level-render), then [Compare](#doc-showcase-1~level-html-diff). Both HTML editions contain the same six headings, paragraphs and table blocks byte for byte. The regulated edition adds one integration heading and six requirement blocks. Select **Compare** in **Chain overview** to inspect both ranges of each shared block.

The image digests are illustrative. These checks cover files and declared settings. They do not start a database, establish a TLS connection or observe retention over time.

## Separation of roles across the CritX suite

CritX keeps static transformation, live host provisioning, and post-execution examination distinct so no single tool silently blurs configuration authoring with production authority:

- **ReGen** (`regen convert`, `regen edit`, `regen trace`, `regen diagram`, and `regen workload`) transforms deployment stacks offline, generates multi-depth architecture and byte-span trace diagrams, and derives deterministic `critx-cert-policy/1` and `critx.inventory/1` artifacts.
- **CritX Workflow** (`critx-workflow infra` and `critx-workflow delegate`) consumes ReGen's deterministic deployment manifests to stage runner cells, coordinate multi-agent work, and execute verification checks.
- **CritX CERT** (`critx-cert audit` and `critx-cert assess`) examines the resulting original bytes and inventories offline against the derived policy without re-running producers.

## Brownfield modernization and multi-tier handoffs

### Migrate legacy configuration management to immutable units

Regulated test benches, industrial edge nodes, and DMZ gateways often carry container tasks authored years ago in Puppet, Chef, Ansible, or SaltStack. Rewriting those definitions by hand risks dropping read-only mounts, Linux capability restrictions, or health-probe timings while letting imperative shell hooks slip past review.

Ingest the legacy manifest offline; ReGen screens out imperative host commands and mutable tags automatically, writes canonical `compose`, `quadlet`, `nixos`, or `k8s` files, and attaches byte-span element traces for change review:

```sh
regen convert --from puppet --to quadlet --input examples/deployment/source.pp --output modern-quadlet
regen trace --from puppet --to quadlet --input examples/deployment/source.pp > modern-quadlet-trace.json
```

### Bridge Day-0, Day-1, and Day-2 ownership boundaries

Organizations frequently split infrastructure across Day-0 Terraform HCL, Day-1 Ansible or SaltStack provisioning, and Day-2 Kubernetes, NixOS, or Podman Quadlet operations. Converting across those profiles with `regen convert` and verifying round trips with `regen roundtrip` keeps container invariants, port boundaries, and startup dependencies aligned across teams:

```sh
regen convert --from terraform --to ansible --input examples/deployment/source.tf --output day1-ansible
regen convert --from ansible --to k8s --input day1-ansible/result.ansible.yaml --output day2-k8s
```

## From release JSON to a routing check

The [JSON-to-TOML conversion showcase](convert.md#doc-showcase-1~level-convert) also projects a rebuilt release manifest into a passive single-container routing-check Pod (`--no-activate`, `restartPolicy: Never`). Extract `launch-pod` from `examples/documentation/showcase/document-engine.json` and transform it to both NixOS OCI options and Podman Quadlet:

```sh
jq -j '.model.artifacts[] | select(.id=="launch-pod").content' \
  examples/documentation/showcase/document-engine.json > ledger.pod.json
regen convert --from pod --to nixos --input ledger.pod.json --output nixos-check
regen convert --from pod --to quadlet --input ledger.pod.json --output quadlet-check
```

Both outputs preserve every digit of revision `9007199254740993` and keep activation disabled. To compare launch receipts, inspect four-tier field dispositions, or derive `critx-cert-policy/1` rules from your stack, continue to [Compare projections and derive policies](deployment-audit.md).
