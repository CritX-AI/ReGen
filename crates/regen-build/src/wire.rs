// SPDX-License-Identifier: Apache-2.0
//! Decode fixed shared declarations into stack-scoped borrowed views. This is
//! not an open-ended schema interpreter and never resolves a schema over I/O.
use regen_core::{ArtifactStorage, BindingStorage, Error, Result, contracts::*};
use regen_formats::json::{Document, Kind, Node};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn binding(n: &Node<'_>) -> Result<BindingStorage> {
    n.closed(&["id", "version", "sha256"])?;
    BindingStorage::new(
        n.field("id")?.string()?,
        n.field("version")?.string()?,
        n.field("sha256")?.string()?,
    )
}
pub fn artifact(n: &Node<'_>) -> Result<ArtifactStorage> {
    n.closed(&[
        "id",
        "role",
        "media_type",
        "profile",
        "bytes",
        "sha256",
        "display_name",
    ])?;
    let p = n.field("profile")?;
    p.closed(&["id", "version", "sha256"])?;
    let pid = Id(p.field("id")?.string()?);
    let version = Version(p.field("version")?.string()?);
    let pd = Digest(p.field("sha256")?.string()?);
    let profile = Binding {
        id: &pid,
        version: &version,
        sha256: &pd,
    };
    let id = Id(n.field("id")?.string()?);
    let role = Id(n.field("role")?.string()?);
    let sha256 = Digest(n.field("sha256")?.string()?);
    let display_name = match &n.field("display_name")?.kind {
        Kind::Null => None,
        Kind::String(value) => Some(value.as_ref()),
        _ => return Err(Error::invalid("display_name", "expected string or null")),
    };
    ArtifactStorage::from_view(&ArtifactRef {
        id: &id,
        role: &role,
        media_type: n.field("media_type")?.string()?,
        profile: &profile,
        bytes: n.field("bytes")?.integer(1_073_741_824)?,
        sha256: &sha256,
        display_name,
    })
}
fn s<'a>(n: &'a Node<'_>, key: &str) -> Result<&'a str> {
    n.field(key)?.string()
}
fn id(n: &Node<'_>, key: &str) -> Result<()> {
    if !regen_core::valid_id(s(n, key)?) {
        return Err(Error::invalid("id", format!("invalid {key}")));
    }
    Ok(())
}
fn kind(n: &Node<'_>) -> Result<BuildNodeKind> {
    Ok(match s(n, "kind")? {
        "select" => BuildNodeKind::Select,
        "project" => BuildNodeKind::Project,
        "rename" => BuildNodeKind::Rename,
        "collect" => BuildNodeKind::Collect,
        "order" => BuildNodeKind::Order,
        "index" => BuildNodeKind::Index,
        "resolve" => BuildNodeKind::Resolve,
        "adapter" => BuildNodeKind::Adapter,
        _ => return Err(Error::invalid("node_kind", "unknown node kind")),
    })
}
fn operation(n: &Node<'_>) -> Result<Operation> {
    Ok(match n.string()? {
        "parse" => Operation::Parse,
        "serialize" => Operation::Serialize,
        "transform" => Operation::Transform,
        "render" => Operation::Render,
        "index" => Operation::Index,
        "compare" => Operation::Compare,
        _ => return Err(Error::invalid("operation", "unknown operation")),
    })
}
fn output_kind(n: &Node<'_>) -> Result<ExpectedOutputKind> {
    Ok(match n.string()? {
        "primary_required" => ExpectedOutputKind::PrimaryRequired,
        "primary_optional" => ExpectedOutputKind::PrimaryOptional,
        "inverse_support" => ExpectedOutputKind::InverseSupport,
        "report" => ExpectedOutputKind::Report,
        _ => return Err(Error::invalid("output_kind", "unknown output kind")),
    })
}
fn resource_kind(n: &Node<'_>) -> Result<ResourceKind> {
    Ok(match n.string()? {
        "template" => ResourceKind::Template,
        "include" => ResourceKind::Include,
        "import" => ResourceKind::Import,
        "partial" => ResourceKind::Partial,
        "schema" => ResourceKind::Schema,
        "locale" => ResourceKind::Locale,
        "model" => ResourceKind::Model,
        "data" => ResourceKind::Data,
        "seed" => ResourceKind::Seed,
        "time" => ResourceKind::Time,
        _ => return Err(Error::invalid("resource_kind", "unknown resource kind")),
    })
}
fn all_nodes<'a>(n: &'a Node<'a>, out: &mut Vec<&'a Node<'a>>) {
    out.push(n);
    match &n.kind {
        Kind::Array(a) => {
            for n in a {
                all_nodes(n, out);
            }
        }
        Kind::Object(o) => {
            for m in o {
                all_nodes(&m.value, out);
            }
        }
        _ => (),
    }
}
fn has(n: &Node<'_>, fields: &[&str]) -> bool {
    n.object()
        .is_ok_and(|o| o.len() == fields.len() && fields.iter().all(|f| n.get(f).is_some()))
}
fn node_count(n: &Node<'_>) -> Result<u64> {
    let children = match &n.kind {
        Kind::Array(values) => values.iter().try_fold(0u64, |sum, n| {
            sum.checked_add(node_count(n)?)
                .ok_or_else(|| Error::limit("plan decoding count"))
        })?,
        Kind::Object(values) => values.iter().try_fold(0u64, |sum, m| {
            sum.checked_add(node_count(&m.value)?)
                .ok_or_else(|| Error::limit("plan decoding count"))
        })?,
        _ => 0,
    };
    children
        .checked_add(1)
        .ok_or_else(|| Error::limit("plan decoding count"))
}

pub fn with_plan<T>(
    document: &Document<'_>,
    use_plan: impl FnOnce(&BuildPlan<'_>) -> Result<T>,
) -> Result<T> {
    let root = document.root();
    root.closed(&["format", "inputs", "nodes", "destinations", "limits"])?;
    root.field("format")?.constant("regen.build-plan/1")?;
    let limits_node = root.field("limits")?;
    macro_rules! read_limits {($($field:ident),+)=>{{limits_node.closed(&[$(stringify!($field)),+])?;Limits {$($field:limits_node.field(stringify!($field))?.integer(u64::MAX)?),+}}};}
    let limits = read_limits!(
        control_bytes,
        frame_bytes,
        stream_bytes,
        input_resource_bytes,
        output_bytes,
        report_bytes,
        stderr_bytes,
        spool_bytes,
        memory_bytes,
        artifacts,
        resources,
        outputs,
        streams,
        open_streams,
        frames,
        units,
        diagnostics,
        depth,
        dag_nodes,
        dag_edges,
        wall_ms,
        cpu_ms,
        cancel_grace_ms,
        kill_grace_ms,
        handshake_ms,
        credit_bytes,
        queue_bytes,
        expansion_nodes,
        alias_depth
    );
    limits.validate()?;
    let plan_bytes = regen_core::site_accounting::plan_bytes(&limits);
    if document.source().len() as u64 > plan_bytes {
        return Err(Error::limit(format!(
            "build plan: observed {} bytes, allowed {plan_bytes}; split the plan",
            document.source().len()
        )));
    }
    let nodes = root.field("nodes")?.array()?;
    let inputs = root.field("inputs")?.array()?;
    let destinations = root.field("destinations")?.array()?;
    let count_bound = |what, observed: usize, allowed: u64| -> Result<()> {
        if observed as u64 > allowed {
            return Err(Error::limit(format!(
                "{what}: observed {observed}, allowed {allowed}; split the plan"
            )));
        }
        Ok(())
    };
    count_bound("plan nodes", nodes.len(), limits.dag_nodes)?;
    count_bound("plan inputs", inputs.len(), limits.artifacts)?;
    count_bound("plan destinations", destinations.len(), limits.outputs)?;
    // One syntax slot retains a node pointer and at most one interned string
    // record (key plus four borrowed views). The remaining envelope covers the
    // typed view tables, B-tree slack, reference vectors and construction peaks.
    let count = node_count(root)?;
    let peak = count
        .checked_mul(512)
        .and_then(|n| n.checked_add(document.storage_bytes()))
        .ok_or_else(|| Error::limit("plan decoding storage"))?;
    if peak > limits.memory_bytes {
        return Err(Error::limit("plan decoding storage"));
    }
    let capacity = usize::try_from(count).map_err(|_| Error::limit("plan platform count"))?;
    let mut all = Vec::with_capacity(capacity);
    all_nodes(root, &mut all);
    let mut strings: Vec<_> = all.iter().filter_map(|n| n.string().ok()).collect();
    strings.sort_unstable();
    strings.dedup();
    let symbols: BTreeMap<_, _> = strings
        .into_iter()
        .map(|s| (s, (Id(s), Version(s), Digest(s), Path(s))))
        .collect();
    let mut bindings = BTreeMap::new();
    for n in &all {
        if has(n, &["id", "version", "sha256"]) {
            binding(n)?;
            bindings.insert(
                n.span.start,
                Binding {
                    id: &symbols[s(n, "id")?].0,
                    version: &symbols[s(n, "version")?].1,
                    sha256: &symbols[s(n, "sha256")?].2,
                },
            );
        }
    }
    let mut artifacts = BTreeMap::new();
    for n in &all {
        if has(
            n,
            &[
                "id",
                "role",
                "media_type",
                "profile",
                "bytes",
                "sha256",
                "display_name",
            ],
        ) {
            let display_name = match &n.field("display_name")?.kind {
                Kind::Null => None,
                Kind::String(s) => Some(s.as_ref()),
                _ => {
                    return Err(Error::invalid(
                        "display_name",
                        "expected explicit null or string",
                    ));
                }
            };
            artifacts.insert(
                n.span.start,
                ArtifactRef {
                    id: &symbols[s(n, "id")?].0,
                    role: &symbols[s(n, "role")?].0,
                    media_type: s(n, "media_type")?,
                    profile: bindings
                        .get(&n.field("profile")?.span.start)
                        .ok_or_else(|| Error::invalid("binding", "invalid artifact profile"))?,
                    bytes: n.field("bytes")?.integer(1_073_741_824)?,
                    sha256: &symbols[s(n, "sha256")?].2,
                    display_name,
                },
            );
            regen_core::validate_artifact(&artifacts[&n.span.start])?;
        }
    }
    drop(all);
    let get_artifact = |n: &Node<'_>| {
        artifacts
            .get(&n.span.start)
            .ok_or_else(|| Error::invalid("artifact", "expected exact ArtifactRef"))
    };
    let get_binding = |n: &Node<'_>| {
        bindings
            .get(&n.span.start)
            .ok_or_else(|| Error::invalid("binding", "expected exact Binding"))
    };
    let mut closures = BTreeMap::new();
    let mut operations = BTreeMap::new();
    for n in nodes {
        n.closed(&[
            "id",
            "kind",
            "operation",
            "inputs",
            "resources",
            "outputs",
            "depends_on",
        ])?;
        id(n, "id")?;
        kind(n)?;
        let op = n.field("operation")?;
        op.closed(&["implementation", "operation", "profile", "config"])?;
        operations.insert(n.span.start, operation(op.field("operation")?)?);
        let implementation = op.field("implementation")?;
        implementation.closed(&[
            "adapter_id",
            "version",
            "package_sha256",
            "descriptor_sha256",
            "runtime_closure",
        ])?;
        id(implementation, "adapter_id")?;
        if !regen_core::valid_version(s(implementation, "version")?) {
            return Err(Error::invalid("version", "invalid implementation version"));
        }
        for key in ["package_sha256", "descriptor_sha256"] {
            if !regen_core::valid_digest(s(implementation, key)?) {
                return Err(Error::invalid("digest", "invalid implementation digest"));
            }
        }
        let runtime = implementation.field("runtime_closure")?;
        runtime.closed(&["sha256", "bytes"])?;
        if !regen_core::valid_digest(s(runtime, "sha256")?) {
            return Err(Error::invalid("digest", "invalid runtime closure digest"));
        }
        closures.insert(
            n.span.start,
            ByteBinding {
                sha256: &symbols[s(runtime, "sha256")?].2,
                bytes: runtime.field("bytes")?.integer(1_073_741_824)?,
            },
        );
    }
    let mut implementations = BTreeMap::new();
    let mut configs = BTreeMap::new();
    for n in nodes {
        let op = n.field("operation")?;
        let i = op.field("implementation")?;
        implementations.insert(
            n.span.start,
            Implementation {
                adapter_id: &symbols[s(i, "adapter_id")?].0,
                version: &symbols[s(i, "version")?].1,
                package_sha256: &symbols[s(i, "package_sha256")?].2,
                descriptor_sha256: &symbols[s(i, "descriptor_sha256")?].2,
                runtime_closure: &closures[&n.span.start],
            },
        );
        let c = op.field("config")?;
        c.closed(&["artifact", "schema"])?;
        configs.insert(
            n.span.start,
            BoundDocument {
                artifact: get_artifact(c.field("artifact")?)?,
                schema: get_binding(c.field("schema")?)?,
            },
        );
    }
    let mut operation_bindings = BTreeMap::new();
    let mut resource_views = BTreeMap::new();
    let mut media_views = BTreeMap::new();
    let mut port_views = BTreeMap::new();
    for n in nodes {
        let op = n.field("operation")?;
        operation_bindings.insert(
            n.span.start,
            OperationBinding {
                implementation: &implementations[&n.span.start],
                operation: &operations[&n.span.start],
                profile: get_binding(op.field("profile")?)?,
                config: &configs[&n.span.start],
            },
        );
        let resources = n.field("resources")?;
        resources.closed(&["format", "resolution", "resources", "closure_sha256"])?;
        resources.field("format")?.constant("regen.resources/1")?;
        resources
            .field("resolution")?
            .constant("portable-relative-exact/1")?;
        if !regen_core::valid_digest(s(resources, "closure_sha256")?) {
            return Err(Error::invalid(
                "closure_digest",
                "invalid resources closure digest",
            ));
        }
        let list = resources.field("resources")?.array()?;
        count_bound("resources of one node", list.len(), limits.resources)?;
        for r in list {
            r.closed(&["logical_id", "artifact", "kind", "base"])?;
            let logical = s(r, "logical_id")?;
            if !regen_core::portable_path(logical) {
                return Err(Error::invalid(
                    "resource_path",
                    "invalid portable logical ID",
                ));
            }
            let base = match &r.field("base")?.kind {
                Kind::Null => None,
                Kind::String(s) if regen_core::portable_path(s) => Some(&symbols[s.as_ref()].3),
                _ => {
                    return Err(Error::invalid(
                        "resource_base",
                        "invalid explicit resource base",
                    ));
                }
            };
            resource_views.insert(
                r.span.start,
                Resource {
                    logical_id: &symbols[logical].3,
                    artifact: get_artifact(r.field("artifact")?)?,
                    kind: resource_kind(r.field("kind")?)?,
                    base,
                },
            );
        }
        let ports = n.field("inputs")?.array()?;
        count_bound("input ports of one node", ports.len(), limits.artifacts)?;
        for p in ports {
            p.closed(&["artifact_id", "role"])?;
            id(p, "artifact_id")?;
            id(p, "role")?;
            port_views.insert(
                p.span.start,
                ArtifactPort {
                    artifact_id: &symbols[s(p, "artifact_id")?].0,
                    role: &symbols[s(p, "role")?].0,
                },
            );
        }
        let expected = n.field("outputs")?.array()?;
        count_bound(
            "expected output roles of one node",
            expected.len(),
            limits.outputs,
        )?;
        if expected.is_empty() {
            return Err(Error::invalid(
                "expected_outputs",
                "node has no expected output roles; declare at least one",
            ));
        }
        for e in expected {
            e.closed(&["role", "kind", "minimum", "maximum", "media_profiles"])?;
            id(e, "role")?;
            output_kind(e.field("kind")?)?;
            let media = e.field("media_profiles")?.array()?;
            if media.is_empty() || media.len() > 32 {
                return Err(Error::limit("media profile count"));
            }
            let mut alternatives = BTreeSet::new();
            for m in media {
                m.closed(&["media_type", "profile"])?;
                let media_type = s(m, "media_type")?;
                let profile = get_binding(m.field("profile")?)?;
                if media_type.is_empty()
                    || media_type.chars().count() > 128
                    || !alternatives.insert((
                        media_type,
                        profile.id.0,
                        profile.version.0,
                        profile.sha256.0,
                    ))
                {
                    return Err(Error::invalid(
                        "media_profiles",
                        "invalid or duplicate media alternative",
                    ));
                }
                media_views.insert(
                    m.span.start,
                    MediaProfile {
                        media_type,
                        profile,
                    },
                );
            }
        }
    }
    let mut resource_refs = BTreeMap::new();
    let mut expected_media_refs = BTreeMap::new();
    let mut input_refs = BTreeMap::new();
    let mut dependencies = BTreeMap::new();
    for n in nodes {
        resource_refs.insert(
            n.span.start,
            n.field("resources")?
                .field("resources")?
                .array()?
                .iter()
                .map(|r| &resource_views[&r.span.start])
                .collect::<Vec<_>>(),
        );
        input_refs.insert(
            n.span.start,
            n.field("inputs")?
                .array()?
                .iter()
                .map(|p| &port_views[&p.span.start])
                .collect::<Vec<_>>(),
        );
        let deps = n.field("depends_on")?.array()?;
        count_bound("dependencies of one node", deps.len(), limits.dag_nodes)?;
        let mut refs = Vec::with_capacity(deps.len());
        for d in deps {
            if !regen_core::valid_id(d.string()?) {
                return Err(Error::invalid("dependency_id", "invalid dependency ID"));
            }
            refs.push(&symbols[d.string()?].0);
        }
        dependencies.insert(n.span.start, refs);
        for e in n.field("outputs")?.array()? {
            expected_media_refs.insert(
                e.span.start,
                e.field("media_profiles")?
                    .array()?
                    .iter()
                    .map(|m| &media_views[&m.span.start])
                    .collect::<Vec<_>>(),
            );
        }
    }
    let mut resource_sets = BTreeMap::new();
    let mut expected_views = BTreeMap::new();
    for n in nodes {
        resource_sets.insert(
            n.span.start,
            ResourceSet {
                format: ResourceSetFormat,
                resolution: ResourceSetResolution,
                resources: &resource_refs[&n.span.start],
                closure_sha256: &symbols[s(n.field("resources")?, "closure_sha256")?].2,
            },
        );
        for e in n.field("outputs")?.array()? {
            let minimum = e.field("minimum")?.integer(limits.outputs)?;
            let maximum = e.field("maximum")?.integer(limits.outputs)?;
            if minimum > maximum {
                return Err(Error::invalid(
                    "output_cardinality",
                    "minimum exceeds maximum",
                ));
            }
            expected_views.insert(
                e.span.start,
                ExpectedOutput {
                    role: &symbols[s(e, "role")?].0,
                    kind: output_kind(e.field("kind")?)?,
                    minimum,
                    maximum,
                    media_profiles: &expected_media_refs[&e.span.start],
                },
            );
        }
    }
    let mut expected_refs = BTreeMap::new();
    for n in nodes {
        expected_refs.insert(
            n.span.start,
            n.field("outputs")?
                .array()?
                .iter()
                .map(|e| &expected_views[&e.span.start])
                .collect::<Vec<_>>(),
        );
    }
    let mut node_views = Vec::with_capacity(nodes.len());
    for n in nodes {
        node_views.push(BuildNode {
            id: &symbols[s(n, "id")?].0,
            kind: kind(n)?,
            operation: &operation_bindings[&n.span.start],
            inputs: &input_refs[&n.span.start],
            resources: &resource_sets[&n.span.start],
            outputs: &expected_refs[&n.span.start],
            depends_on: &dependencies[&n.span.start],
        });
    }
    let mut destination_views = Vec::with_capacity(destinations.len());
    for d in destinations {
        d.closed(&["artifact_id", "relative_path"])?;
        id(d, "artifact_id")?;
        let p = s(d, "relative_path")?;
        if !regen_core::portable_path(p) {
            return Err(Error::invalid(
                "destination",
                "invalid portable destination",
            ));
        }
        destination_views.push(InstallDestination {
            artifact_id: &symbols[s(d, "artifact_id")?].0,
            relative_path: &symbols[p].3,
        });
    }
    let input_views = inputs
        .iter()
        .map(get_artifact)
        .collect::<Result<Vec<_>>>()?;
    let node_refs: Vec<_> = node_views.iter().collect();
    let destination_refs: Vec<_> = destination_views.iter().collect();
    use_plan(&BuildPlan {
        format: BuildPlanFormat,
        inputs: &input_views,
        nodes: &node_refs,
        destinations: &destination_refs,
        limits: &limits,
    })
}

#[test]
fn authored_plan_refuses_uncounted_units() -> Result<()> {
    let bounded = Limits::bounded();
    let bytes = serde_json::json!({
        "format": "regen.build-plan/1", "inputs": [], "nodes": [], "destinations": [],
        "limits": Limits { units: u64::MAX, ..bounded },
    })
    .to_string();
    let document = Document::parse(bytes.as_bytes(), &bounded)?;
    let error = with_plan(&document, |_| Ok(())).err();
    assert!(error.is_some_and(
        |e| e.message.contains("units outside selected positive bound")
            && e.message.contains(&u64::MAX.to_string())
    ));
    Ok(())
}

#[test]
fn descriptor_registration_refuses_uncounted_units() -> Result<()> {
    let bounded = Limits::bounded();
    let package = crate::PackageIdentity::from_bytes(
        b"test",
        bounded.stream_bytes,
        &regen_core::NeverCancel,
    )?;
    crate::text::with_descriptor(&package, |base| {
        let op = OperationDescriptor {
            limits: &bounded.without_unit_ceiling(),
            ..**base
                .operations
                .first()
                .ok_or_else(|| Error::missing("descriptor operation"))?
        };
        let descriptor = AdapterDescriptor {
            operations: &[&op],
            ..*base
        };
        let bytes = crate::descriptor_json(&descriptor, bounded.control_bytes)?;
        let identity = crate::ExecutionIdentity {
            adapter_id: descriptor.id.0,
            version: descriptor.version.0,
            package: &package,
            descriptor: &bytes,
            runtime_closure: b"",
        };
        let error = crate::ProviderRegistry::default()
            .register(
                None,
                &crate::text::TextProvider::new(&descriptor),
                &identity,
                &bounded,
            )
            .err();
        assert!(error.is_some_and(
            |e| e.message.contains("units outside selected positive bound")
                && e.message.contains(&u64::MAX.to_string())
        ));
        Ok(())
    })
}
