// SPDX-License-Identifier: Apache-2.0
//! Closed, inventory-only review of the synthetic stack profile.

use crate::json::{Document, Kind, Node};
use regen_core::{
    Error, Result,
    contracts::{Disposition, Limits},
};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Maximum size of a stack inventory in bytes.
pub const MAX_INPUT: usize = 32_768;
const LIMITS: Limits = Limits {
    stream_bytes: MAX_INPUT as u64,
    input_resource_bytes: MAX_INPUT as u64,
    memory_bytes: 2_097_152,
    units: 1024,
    depth: 16,
    ..Limits::bounded()
};
const MAX_REVISION: i32 = 1_000_000;
const MAX_PORT: i32 = 65_535;
const WORKLOAD_PROFILE: &str = "critx.public-workload/1";
const SHARED: [&str; 4] = ["logical", "image", "argv", "env"];
const MANDATORY: [(&str, &str); 8] = [
    ("configBinding", "key-update-and-delivery"),
    ("credentials", "binding-and-authorization"),
    ("launchPolicy", "controller-reconciliation"),
    ("placement", "host-spread"),
    ("readiness", "probe-history"),
    ("replicas", "controller-count"),
    ("rollout", "surge-and-availability"),
    ("service", "routing-and-membership"),
];
const EXTRA_CLAIMS: [&str; 3] = ["host", "storage", "isolation"];
const TARGETS: [&str; 2] = ["nixos", "quadlet"];

fn shape() -> Error {
    Error::invalid(
        "closed_shape",
        "expected the closed stack inventory profile",
    )
}

fn require(ok: bool, code: &'static str, message: &'static str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(Error::invalid(code, message))
    }
}

fn json_error(error: Error) -> Error {
    let sanitized = match (error.code, error.disposition) {
        ("duplicate_key", _) => {
            Error::invalid("duplicate_json_key", "repeated decoded stack JSON member")
        }
        (_, Disposition::LimitExceeded) => {
            Error::limit("stack JSON parser budget exceeded").with_code("json_budget")
        }
        _ => Error::invalid("invalid_json", "expected one valid stack JSON document"),
    };
    if let Some(offset) = error.offset.and_then(|offset| usize::try_from(offset).ok()) {
        sanitized.at(offset)
    } else {
        sanitized
    }
}

fn object<'a>(node: &'a Node<'_>) -> Result<&'a [crate::json::Member<'a>]> {
    match &node.kind {
        Kind::Object(values) => Ok(values),
        _ => Err(shape()),
    }
}

fn fields<'a, const N: usize>(node: &'a Node<'_>, names: [&str; N]) -> Result<[&'a Node<'a>; N]> {
    let members = object(node)?;
    if members.len() != N {
        return Err(shape());
    }
    let mut values = [node; N];
    for (name, value) in names.into_iter().zip(&mut values) {
        *value = members
            .iter()
            .find(|member| member.key == name)
            .map(|member| &member.value)
            .ok_or_else(shape)?;
    }
    Ok(values)
}

fn array<'a>(node: &'a Node<'_>, min: usize, max: usize) -> Result<&'a [Node<'a>]> {
    match &node.kind {
        Kind::Array(values) if (min..=max).contains(&values.len()) => Ok(values),
        _ => Err(shape()),
    }
}

fn text<'a>(node: &'a Node<'_>) -> Result<&'a str> {
    match &node.kind {
        Kind::String(value) => Ok(value),
        _ => Err(shape()),
    }
}

fn literal(node: &Node<'_>, expected: &str) -> Result<()> {
    if text(node)? == expected {
        Ok(())
    } else {
        Err(shape())
    }
}

fn label<'a>(
    node: &'a Node<'_>,
    prefix: &str,
    punctuation: &[u8],
    maximum: usize,
) -> Result<&'a str> {
    let value = text(node)?;
    let (first, rest) = value
        .strip_prefix(prefix)
        .and_then(|value| value.as_bytes().split_first())
        .ok_or_else(shape)?;
    if first.is_ascii_lowercase()
        && rest.len() < maximum
        && rest.iter().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || punctuation.contains(byte)
        })
    {
        Ok(value)
    } else {
        Err(shape())
    }
}

fn name<'a>(node: &'a Node<'_>) -> Result<&'a str> {
    label(node, "", b"-", 31)
}

fn key_name<'a>(node: &'a Node<'_>) -> Result<&'a str> {
    label(node, "", b".-", 31)
}

fn integer(node: &Node<'_>, min: i32, max: i32) -> Result<i32> {
    let Kind::Number(token) = node.kind else {
        return Err(shape());
    };
    require(
        token.len() <= 8 && !token.contains(['.', 'e', 'E']),
        "number_syntax",
        "stack quantities require bounded integer tokens",
    )?;
    token
        .parse::<i32>()
        .ok()
        .filter(|value| (min..=max).contains(value))
        .ok_or_else(shape)
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ResourceKind {
    ConfigMap,
    Deployment,
    Secret,
    Service,
}

impl ResourceKind {
    fn parse(node: &Node<'_>) -> Result<Self> {
        match text(node)? {
            "ConfigMap" => Ok(Self::ConfigMap),
            "Deployment" => Ok(Self::Deployment),
            "Secret" => Ok(Self::Secret),
            "Service" => Ok(Self::Service),
            _ => Err(shape()),
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::ConfigMap => "ConfigMap",
            Self::Deployment => "Deployment",
            Self::Secret => "Secret",
            Self::Service => "Service",
        }
    }
}

#[derive(Serialize)]
struct Scope<'a> {
    authority: &'a str,
    namespace: &'a str,
    snapshot: i32,
}

impl<'a> Scope<'a> {
    fn parse(node: &'a Node<'_>) -> Result<Self> {
        let [authority, namespace, snapshot] =
            fields(node, ["authority", "namespace", "snapshot"])?;
        Ok(Self {
            authority: name(authority)?,
            namespace: name(namespace)?,
            snapshot: integer(snapshot, 1, MAX_REVISION)?,
        })
    }

    fn identity(&self, stamp: Stamp<'a>) -> Identity<'a> {
        Identity(
            self.authority,
            self.snapshot,
            stamp.namespace,
            stamp.kind.name(),
            stamp.name,
            stamp.revision,
        )
    }
}

#[derive(Clone, Copy)]
struct Stamp<'a> {
    kind: ResourceKind,
    namespace: &'a str,
    name: &'a str,
    revision: i32,
}

impl<'a> Stamp<'a> {
    fn new(
        kind: ResourceKind,
        namespace: &'a Node<'_>,
        id: &'a Node<'_>,
        revision: &Node<'_>,
    ) -> Result<Self> {
        Ok(Self {
            kind,
            namespace: name(namespace)?,
            // The supplied Pod validates the full logical ID (up to 32 bytes).
            name: if kind == ResourceKind::Deployment {
                label(id, "", b"-", 32)?
            } else {
                name(id)?
            },
            revision: integer(revision, 1, MAX_REVISION)?,
        })
    }

    fn reference(node: &'a Node<'_>) -> Result<Self> {
        let [kind, namespace, id, revision] =
            fields(node, ["kind", "namespace", "name", "revision"])?;
        let kind = ResourceKind::parse(kind)?;
        if kind == ResourceKind::Service {
            return Err(shape());
        }
        Self::new(kind, namespace, id, revision)
    }
}

#[derive(Serialize)]
struct Identity<'a>(&'a str, i32, &'a str, &'static str, &'a str, i32);

struct Binding<'a> {
    serial: i32,
    target: Stamp<'a>,
    key: &'a str,
}

impl<'a> Binding<'a> {
    fn parse(node: &'a Node<'_>) -> Result<Self> {
        let [serial, target, key, required] =
            fields(node, ["serial", "target", "key", "required"])?;
        if !matches!(required.kind, Kind::Bool(true)) {
            return Err(shape());
        }
        Ok(Self {
            serial: integer(serial, 1, MAX_REVISION)?,
            target: Stamp::reference(target)?,
            key: key_name(key)?,
        })
    }
}

struct Deployment<'a> {
    launch: &'a str,
    template_app: &'a str,
    replicas: i32,
    container_port: i32,
    readiness_port: i32,
    surge: i32,
    unavailable: i32,
    bindings: [Binding<'a>; 2],
}

struct Service<'a> {
    selector_app: &'a str,
    target_port: i32,
    serial: i32,
    backend: Stamp<'a>,
}

enum Body<'a> {
    Deployment(Deployment<'a>),
    Service(Service<'a>),
    Handles(Vec<&'a str>),
}

struct Resource<'a> {
    stamp: Stamp<'a>,
    body: Body<'a>,
}

impl<'a> Resource<'a> {
    fn parse(node: &'a Node<'_>) -> Result<Self> {
        let kind = object(node)?
            .iter()
            .find(|member| member.key == "kind")
            .ok_or_else(shape)
            .and_then(|member| ResourceKind::parse(&member.value))?;
        match kind {
            ResourceKind::Deployment => Self::deployment(node),
            ResourceKind::Service => Self::service(node),
            ResourceKind::ConfigMap | ResourceKind::Secret => Self::handles(node, kind),
        }
    }

    fn deployment(node: &'a Node<'_>) -> Result<Self> {
        let [
            _,
            api,
            namespace,
            id,
            revision,
            launch,
            template_app,
            replicas,
            container_port,
            update,
            placement,
            readiness,
            bindings,
        ] = fields(
            node,
            [
                "kind",
                "apiVersion",
                "namespace",
                "name",
                "revision",
                "launch",
                "templateApp",
                "replicas",
                "containerPort",
                "update",
                "placement",
                "readiness",
                "bindings",
            ],
        )?;
        literal(api, "apps/v1")?;
        literal(placement, "distinct-hosts")?;
        let [surge, unavailable] = fields(update, ["maxSurge", "maxUnavailable"])?;
        let [path, readiness_port, threshold] =
            fields(readiness, ["path", "port", "successThreshold"])?;
        label(path, "/", b"/-", 31)?;
        integer(threshold, 1, 10)?;
        let Kind::Array(bindings) = &bindings.kind else {
            return Err(shape());
        };
        let [first, second] = bindings.as_slice() else {
            return Err(shape());
        };
        Ok(Self {
            stamp: Stamp::new(ResourceKind::Deployment, namespace, id, revision)?,
            body: Body::Deployment(Deployment {
                launch: text(launch)?,
                template_app: label(template_app, "", b"-", 32)?,
                replicas: integer(replicas, 1, 100)?,
                container_port: integer(container_port, 1, MAX_PORT)?,
                readiness_port: integer(readiness_port, 1, MAX_PORT)?,
                surge: integer(surge, 0, 100)?,
                unavailable: integer(unavailable, 0, 100)?,
                bindings: [Binding::parse(first)?, Binding::parse(second)?],
            }),
        })
    }

    fn service(node: &'a Node<'_>) -> Result<Self> {
        let [
            _,
            api,
            namespace,
            id,
            revision,
            selector,
            port,
            target_port,
            serial,
            backend,
        ] = fields(
            node,
            [
                "kind",
                "apiVersion",
                "namespace",
                "name",
                "revision",
                "selectorApp",
                "port",
                "targetPort",
                "serial",
                "expectedBackend",
            ],
        )?;
        literal(api, "v1")?;
        integer(port, 1, MAX_PORT)?;
        Ok(Self {
            stamp: Stamp::new(ResourceKind::Service, namespace, id, revision)?,
            body: Body::Service(Service {
                selector_app: label(selector, "", b"-", 32)?,
                target_port: integer(target_port, 1, MAX_PORT)?,
                serial: integer(serial, 1, MAX_REVISION)?,
                backend: Stamp::reference(backend)?,
            }),
        })
    }

    fn handles(node: &'a Node<'_>, kind: ResourceKind) -> Result<Self> {
        let [_, api, namespace, id, revision, keys, material] = fields(
            node,
            [
                "kind",
                "apiVersion",
                "namespace",
                "name",
                "revision",
                "keys",
                "material",
            ],
        )?;
        literal(api, "v1")?;
        literal(material, "handles-only")?;
        let rows = array(keys, 1, 16)?;
        let mut keys = Vec::with_capacity(rows.len());
        for row in rows {
            let key = key_name(row)?;
            require(
                !keys.contains(&key),
                "ambiguous_key",
                "repeated resource key handle",
            )?;
            keys.push(key);
        }
        Ok(Self {
            stamp: Stamp::new(kind, namespace, id, revision)?,
            body: Body::Handles(keys),
        })
    }
}

fn selections<'a>(
    node: &'a Node<'_>,
    maximum: usize,
    allowed: impl Fn(&str) -> bool,
    duplicate: &'static str,
) -> Result<BTreeSet<&'a str>> {
    let mut selected = BTreeSet::new();
    for row in array(node, 1, maximum)? {
        let value = text(row)?;
        if !allowed(value) {
            return Err(shape());
        }
        require(
            selected.insert(value),
            duplicate,
            "repeated stack review selection",
        )?;
    }
    Ok(selected)
}

type Catalog<'a, 'b> = BTreeMap<ResourceKind, &'a Resource<'b>>;

fn catalog<'a, 'b>(resources: &'a [Resource<'b>], scope: &Scope<'_>) -> Result<Catalog<'a, 'b>> {
    let mut catalog: Catalog<'_, '_> = BTreeMap::new();
    for resource in resources {
        let stamp = resource.stamp;
        require(
            stamp.namespace == scope.namespace,
            "scope_mismatch",
            "resource is outside the review scope",
        )?;
        if let Some(previous) = catalog.insert(stamp.kind, resource) {
            return Err(if previous.stamp.name == stamp.name {
                Error::invalid(
                    "identity_collision",
                    "repeated resource identity in the review scope",
                )
            } else {
                Error::invalid(
                    "unsupported_cardinality",
                    "only one resource of each kind is supported",
                )
            });
        }
    }
    Ok(catalog)
}

fn resolve<'a, 'b>(
    catalog: &Catalog<'a, 'b>,
    scope: &Scope<'_>,
    target: Stamp<'_>,
) -> Result<&'a Resource<'b>> {
    require(
        target.namespace == scope.namespace,
        "cross_namespace",
        "reference is outside the review scope",
    )?;
    let provider = catalog
        .get(&target.kind)
        .copied()
        .filter(|resource| resource.stamp.name == target.name)
        .ok_or_else(|| {
            Error::invalid(
                "dangling_reference",
                "reference does not identify a resource in the review",
            )
        })?;
    require(
        target.revision == provider.stamp.revision,
        "stale_reference",
        "reference revision does not match the reviewed resource",
    )?;
    Ok(provider)
}

#[derive(Serialize)]
struct Edge<'a> {
    serial: i32,
    provider: Identity<'a>,
    consumer: Identity<'a>,
    condition: &'static str,
    evidence: &'static str,
}

#[derive(Serialize)]
struct Policy {
    desired: i32,
    extra: i32,
    floor: i32,
    distinct_hosts_at_full_overlap: i32,
}

fn graph<'a>(
    catalog: &Catalog<'_, 'a>,
    scope: &Scope<'a>,
    launch: &[u8],
) -> Result<(Vec<Edge<'a>>, Policy)> {
    let absent = || {
        Error::invalid(
            "missing_root",
            "stack review needs a Deployment and a Service",
        )
    };
    let Some(Resource {
        stamp: app_stamp,
        body: Body::Deployment(app),
    }) = catalog.get(&ResourceKind::Deployment).copied()
    else {
        return Err(absent());
    };
    let Some(Resource {
        stamp: svc_stamp,
        body: Body::Service(svc),
    }) = catalog.get(&ResourceKind::Service).copied()
    else {
        return Err(absent());
    };
    let workload_id = crate::workload::parse("pod", launch)?.workload_id;
    require(
        app_stamp.name == workload_id && app.launch == workload_id,
        "launch_link",
        "Deployment does not bind the supplied standalone workload",
    )?;
    require(
        app.readiness_port == app.container_port,
        "probe_port",
        "readiness and container ports differ",
    )?;
    require(
        app.surge + app.unavailable > 0 && app.unavailable <= app.replicas,
        "rollout_bound",
        "update limits do not fit the replica policy",
    )?;

    let mut edges = Vec::with_capacity(3);
    let (mut config, mut secret) = (false, false);
    for binding in &app.bindings {
        let provider = resolve(catalog, scope, binding.target)?;
        let Body::Handles(keys) = &provider.body else {
            return Err(Error::invalid(
                "wrong_provider_kind",
                "required key must refer to a ConfigMap or Secret",
            ));
        };
        require(
            keys.contains(&binding.key),
            "missing_key",
            "required key handle is absent from the provider",
        )?;
        config |= provider.stamp.kind == ResourceKind::ConfigMap;
        secret |= provider.stamp.kind == ResourceKind::Secret;
        edges.push(Edge {
            serial: binding.serial,
            provider: scope.identity(provider.stamp),
            consumer: scope.identity(*app_stamp),
            condition: "required-key-availability",
            evidence: "unobserved",
        });
    }
    require(
        config && secret,
        "incomplete_bindings",
        "Deployment needs one required ConfigMap and one required Secret binding",
    )?;
    let backend = resolve(catalog, scope, svc.backend)?;
    require(
        backend.stamp.kind == ResourceKind::Deployment,
        "wrong_service_owner",
        "expected Service backend is not the Deployment",
    )?;
    require(
        svc.selector_app == app.template_app,
        "selector_disagreement",
        "Service selector and workload template label differ",
    )?;
    require(
        svc.target_port == app.container_port,
        "service_port",
        "Service target and container ports differ",
    )?;
    edges.push(Edge {
        serial: svc.serial,
        provider: scope.identity(*app_stamp),
        consumer: scope.identity(*svc_stamp),
        condition: "traffic-readiness",
        evidence: "unobserved",
    });
    edges.sort_unstable_by_key(|edge| edge.serial);
    require(
        !edges
            .windows(2)
            .any(|pair| matches!(pair, [left, right] if left.serial == right.serial)),
        "serial_collision",
        "repeated dependency occurrence serial",
    )?;
    let policy = Policy {
        desired: app.replicas,
        extra: app.surge,
        floor: app.replicas - app.unavailable,
        distinct_hosts_at_full_overlap: app.replicas + app.surge,
    };
    Ok((edges, policy))
}

#[derive(Serialize)]
struct Obligation<'a> {
    need: &'a str,
    basis: &'static str,
}

/// Review the supplied inventory against a separately supplied public standalone Pod.
/// The result has no candidate and carries no execution or deployment authority.
///
/// # Errors
/// Refuses inputs outside the closed stack and Pod profiles or with inconsistent bindings.
pub fn review(input: &[u8], launch: &[u8]) -> Result<Value> {
    if input.len() > MAX_INPUT {
        return Err(Error::limit("stack review input exceeds 32768 bytes").with_code("input_size"));
    }
    let document = Document::parse(input, &LIMITS).map_err(json_error)?;
    let [
        format,
        mode,
        source,
        launch_ref,
        resources,
        requested,
        targets,
    ] = fields(
        document.root(),
        [
            "format",
            "mode",
            "source",
            "launchRef",
            "resources",
            "requested",
            "targets",
        ],
    )?;
    literal(format, "critx.stack-review/1")?;
    literal(mode, "inventory-only")?;
    let scope = Scope::parse(source)?;
    let [profile, fixture] = fields(launch_ref, ["profile", "fixture"])?;
    literal(profile, WORKLOAD_PROFILE)?;
    // The label never selects a file. The caller supplies the Pod bytes separately.
    let fixture = text(fixture)?;
    if !(1..=128).contains(&fixture.len())
        || fixture == "."
        || fixture.contains("..")
        || fixture.contains(['/', '\\'])
        || !fixture.is_ascii()
        || fixture.bytes().any(|b| b.is_ascii_control())
    {
        return Err(shape());
    }
    let resources = array(resources, 1, 12)?
        .iter()
        .map(Resource::parse)
        .collect::<Result<Vec<_>>>()?;
    let requested = selections(
        requested,
        SHARED.len() + MANDATORY.len() + EXTRA_CLAIMS.len(),
        |claim| {
            SHARED.contains(&claim)
                || EXTRA_CLAIMS.contains(&claim)
                || MANDATORY.iter().any(|(need, _)| *need == claim)
        },
        "duplicate_requested",
    )?;
    let targets = selections(
        targets,
        TARGETS.len(),
        |target| TARGETS.contains(&target),
        "duplicate_targets",
    )?;
    let catalog = catalog(&resources, &scope)?;
    let (edges, policy) = graph(&catalog, &scope, launch)?;
    // Each admitted graph has both roots and both providers. ResourceKind order matches the
    // lexical identity order within the one reviewed scope.
    let objects: Vec<_> = catalog
        .values()
        .map(|resource| scope.identity(resource.stamp))
        .collect();
    let mut needs = BTreeMap::from(MANDATORY);
    for &claim in &requested {
        if !SHARED.contains(&claim) {
            needs.entry(claim).or_insert("owner-required");
        }
    }
    let unresolved: Vec<_> = needs
        .into_iter()
        .map(|(need, basis)| Obligation { need, basis })
        .collect();
    let routes: Vec<_> = targets
        .into_iter()
        .map(|target| {
            json!({
                "target": target,
                "status": "BLOCKED",
                "reason": "no-stack-adapter",
                "unresolved": unresolved,
                "candidate": null,
                "applied": false,
            })
        })
        .collect();
    Ok(json!({
        "format": "critx.stack-verdict/1",
        "status": "BLOCKED",
        "input_sha256": document.digest(),
        "launch_fixture_sha256": regen_core::sha256(launch),
        "profile": WORKLOAD_PROFILE,
        "scope": scope,
        "objects": objects,
        "edges": edges,
        "policy": policy,
        "shared_fields": SHARED,
        "requested": requested,
        "routes": routes,
    }))
}
