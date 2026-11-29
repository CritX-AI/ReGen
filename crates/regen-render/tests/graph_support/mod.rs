// SPDX-License-Identifier: Apache-2.0
#![allow(dead_code)]
use regen_core::{
    ArtifactStorage, BindingStorage, BorrowedReader, Error, NeverCancel, Result,
    contracts::Limits,
    graph::{
        Availability, Constraint, Dimension, Edge, Evidence, Finding, Graph, Layer, Node,
        OccurrenceBinding, Relation, Subject, Transformation,
    },
};
use regen_formats::json::Document;
use regen_render::graph::{self, Config, PathQuery};
use serde_json::{Value, json};
pub fn bytes(value: &impl serde::Serialize) -> Result<Vec<u8>> {
    serde_json::to_vec(value).map_err(|e| Error::invalid("graph_fixture", e.to_string()))
}
pub fn binding(id: &str, bytes: &[u8]) -> Result<BindingStorage> {
    BindingStorage::new(id, "1.0.0", regen_core::sha256(bytes))
}
pub struct Sample {
    pub graph: Graph,
    pub payloads: Vec<Blob>,
}
pub fn fixture() -> Result<Graph> {
    Ok(sample()?.graph)
}
pub fn sample() -> Result<Sample> {
    let payload_profile = binding(
        "generic-exact-bytes",
        b"exact bytes; no semantic equivalence asserted",
    )?;
    let repeated = ArtifactStorage::capture(
        "same-content",
        "operand",
        "text/plain",
        payload_profile.clone(),
        b"same artifact bytes\n",
    )?;
    // The example concatenates and compares these bytes locally; graph evidence remains
    // a supplied observation, not an independently qualified assurance run.
    let original: &[u8] = b"same artifact bytes\n";
    let inverse: &[u8] = b"same artifact bytes";
    let joined = [original, original].concat();
    let result = ArtifactStorage::capture(
        "joined",
        "result",
        "text/plain",
        payload_profile.clone(),
        &joined,
    )?;
    let seed = ArtifactStorage::capture(
        "seed",
        "operand",
        "text/plain",
        payload_profile,
        b"unavailable prerequisite observation",
    )?;
    let operation = binding(
        "generic-byte-concatenation",
        b"ordered byte concatenation A then B; inverse example drops final newline",
    )?;
    let resource = ArtifactStorage::capture(
        "concat-policy",
        "policy",
        "text/plain",
        binding("generic-policy", b"policy/1")?,
        b"No independent coverage inventory supplied",
    )?;
    let unknown_constraint = Constraint {
        availability: Availability::Unknown,
        binding: None,
        detail: "No independently qualified capability supplied".into(),
    };
    let transform = Transformation {
        id: "join-A-B-C".into(),
        operation: operation.clone(),
        profile: binding(
            "generic-concat-profile",
            b"concatenate preserving operand order",
        )?,
        resources: vec![resource],
        declared_losses: vec!["Example inverse drops a trailing newline".into()],
        inverse: Constraint {
            availability: Availability::Unsupported,
            binding: None,
            detail: "The example inverse fails exact byte preservation".into(),
        },
        comparator: unknown_constraint.clone(),
        qualification: unknown_constraint,
    };
    let mut seed_transform = transform.clone();
    seed_transform.id = "seed-read".into();
    let unknown_bytes =
        bytes(&json!({"coverage":"unknown","reason":"independent unit inventory not supplied"}))?;
    let failed_bytes = bytes(
        &json!({"comparison":"exact_bytes","original_sha256":regen_core::sha256(original),"inverse_sha256":regen_core::sha256(inverse),"equal":original==inverse}),
    )?;
    let evidence_profile = binding(
        "generic-byte-comparison-record",
        b"explicit exact byte comparison record/1",
    )?;
    let unknown = ArtifactStorage::capture(
        "coverage-record",
        "evidence",
        "application/json",
        evidence_profile.clone(),
        &unknown_bytes,
    )?;
    let failure = ArtifactStorage::capture(
        "roundtrip-counterexample",
        "evidence",
        "application/json",
        evidence_profile,
        &failed_bytes,
    )?;
    let payloads = vec![
        Blob {
            artifact: repeated.clone(),
            bytes: original.to_vec(),
        },
        Blob {
            artifact: result.clone(),
            bytes: joined,
        },
        Blob {
            artifact: unknown.clone(),
            bytes: unknown_bytes,
        },
        Blob {
            artifact: failure.clone(),
            bytes: failed_bytes,
        },
        Blob {
            artifact: transform.resources[0].clone(),
            bytes: b"No independent coverage inventory supplied".to_vec(),
        },
        Blob {
            artifact: ArtifactStorage::capture(
                "inverse-counterexample",
                "counterexample",
                "text/plain",
                repeated.profile().clone(),
                inverse,
            )?,
            bytes: inverse.to_vec(),
        },
    ];
    let operands = vec![
        OccurrenceBinding {
            occurrence: "A".into(),
            artifact: repeated.clone(),
        },
        OccurrenceBinding {
            occurrence: "B".into(),
            artifact: repeated.clone(),
        },
    ];
    let output = vec![OccurrenceBinding {
        occurrence: "C".into(),
        artifact: result.clone(),
    }];
    let evidence =
        |id: &str, edge: &str, to_port: &str, dimension, finding, reference, detail: &str| {
            Evidence {
                id: id.into(),
                transformation: transform.id.clone(),
                edge: edge.into(),
                from_port: "result".into(),
                to_port: to_port.into(),
                dimension,
                finding,
                detail: detail.into(),
                reference,
                operation: transform.operation.clone(),
                profile: transform.profile.clone(),
                resources: transform.resources.clone(),
                inputs: operands.clone(),
                outputs: output.clone(),
            }
        };
    let edges = vec![
        Edge {
            id: "seed-A".into(),
            relation: Relation::Derivation,
            from: "seed".into(),
            from_port: "source".into(),
            to: "A".into(),
            to_port: "input".into(),
            prerequisites: vec![],
            transformation: seed_transform,
            evidence: vec![],
        },
        Edge {
            id: "A-C".into(),
            relation: Relation::Derivation,
            from: "A".into(),
            from_port: "result".into(),
            to: "C".into(),
            to_port: "left".into(),
            prerequisites: vec!["B".into()],
            transformation: transform.clone(),
            evidence: vec![evidence(
                "coverage-unknown",
                "A-C",
                "left",
                Dimension::Coverage,
                Finding::Unknown,
                unknown,
                "Coverage is unknown; no independent source-unit inventory was supplied.",
            )],
        },
        Edge {
            id: "B-C".into(),
            relation: Relation::Derivation,
            from: "B".into(),
            from_port: "result".into(),
            to: "C".into(),
            to_port: "right".into(),
            prerequisites: vec!["A".into()],
            transformation: transform.clone(),
            evidence: vec![evidence(
                "roundtrip-failed",
                "B-C",
                "right",
                Dimension::RoundTripBytes,
                if original == inverse {
                    Finding::Supported
                } else {
                    Finding::Failed
                },
                failure,
                "The actual example exact-byte comparison differs at the trailing newline. No semantic inequality or reversible conversion is claimed.",
            )],
        },
    ];
    Ok(Sample {
        graph: Graph {
            format: "regen.graph/1".into(),
            id: "generic-branching-lineage".into(),
            title: "Transformation lineage: A and B to C".into(),
            layer: Layer::Observed,
            nodes: vec![
                Node {
                    id: "seed".into(),
                    label: "Unavailable upstream prerequisite".into(),
                    availability: Availability::Unavailable,
                    subject: Subject::Artifact { artifact: seed },
                },
                Node {
                    id: "A".into(),
                    label: "A — first exact occurrence".into(),
                    availability: Availability::Available,
                    subject: Subject::Artifact {
                        artifact: repeated.clone(),
                    },
                },
                Node {
                    id: "B".into(),
                    label: "B — identical content, distinct occurrence".into(),
                    availability: Availability::Available,
                    subject: Subject::Artifact { artifact: repeated },
                },
                Node {
                    id: "C".into(),
                    label: "C — joined result".into(),
                    availability: Availability::Available,
                    subject: Subject::Artifact { artifact: result },
                },
            ],
            edges,
        },
        payloads,
    })
}
pub fn config() -> Config {
    Config {
        format: "regen.graph-config/1".into(),
        bounds: regen_core::graph::Bounds::selected(&Limits::bounded()),
        selected: vec!["C".into()],
        path: Some(PathQuery {
            from: "A".into(),
            to: "C".into(),
            max_hops: 4,
        }),
    }
}
pub struct Blob {
    pub artifact: ArtifactStorage,
    pub bytes: Vec<u8>,
}
pub struct Prepared {
    pub blobs: Vec<Blob>,
    pub plan: Vec<u8>,
    pub destinations: Vec<(String, String)>,
}
fn add(
    blobs: &mut Vec<Blob>,
    id: &str,
    role: &str,
    profile: BindingStorage,
    data: Vec<u8>,
) -> Result<Value> {
    let artifact = ArtifactStorage::capture(id, role, "application/json", profile, &data)?;
    let value = serde_json::to_value(&artifact)
        .map_err(|e| Error::invalid("graph_fixture", e.to_string()))?;
    blobs.push(Blob {
        artifact,
        bytes: data,
    });
    Ok(value)
}
fn resource(id: &str, artifact: Value, kind: &str) -> Value {
    json!({"logical_id":id,"artifact":artifact,"kind":kind,"base":null})
}
fn operation(
    implementation: &Value,
    op: &str,
    profile: &BindingStorage,
    artifact: &Value,
    schema: &BindingStorage,
) -> Value {
    json!({"implementation":implementation,"operation":op,"profile":profile,"config":{"artifact":artifact,"schema":schema}})
}
pub fn prepare(graph: &Graph, config: &Config, implementation: &Value) -> Result<Prepared> {
    let limits = Limits::bounded();
    let mut blobs = Vec::new();
    let mut resources = Vec::new();
    let common = binding(
        "urn:regen:contract:common:1",
        regen_core::COMMON_SCHEMA_BYTES,
    )?;
    let config_profile = binding(graph::CONFIG_ID, graph::CONFIG_SCHEMA)?;
    let source = add(
        &mut blobs,
        "graph-source",
        "graph-source",
        graph::data_profile()?,
        bytes(graph)?,
    )?;
    let config = add(
        &mut blobs,
        "graph-config",
        "configuration",
        config_profile.clone(),
        bytes(config)?,
    )?;
    for (index, (id, data)) in [
        (
            "urn:regen:contract:common:1",
            regen_core::COMMON_SCHEMA_BYTES,
        ),
        ("regen.profiles/1", regen_core::PROFILES_BYTES),
        (graph::DATA_ID, graph::DATA_SCHEMA),
        (graph::CONFIG_ID, graph::CONFIG_SCHEMA),
        (graph::RESULT_ID, graph::RESULT_SCHEMA),
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("schema-{index}");
        let artifact = add(
            &mut blobs,
            &name,
            "schema",
            binding(id, data)?,
            data.to_vec(),
        )?;
        resources.push(resource(&name, artifact, "schema"));
    }
    let mut parsers = Vec::new();
    for (index, profile) in [
        graph::data_profile()?,
        graph::html_profile()?,
        graph::svg_profile()?,
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("parse-{index}");
        let parse = json!({"format":"regen.graph-parse/1","profile":profile});
        let artifact = add(
            &mut blobs,
            &name,
            "configuration",
            config_profile.clone(),
            bytes(&parse)?,
        )?;
        resources.push(resource(&name, artifact.clone(), "data"));
        let parser = operation(
            implementation,
            "parse",
            &profile,
            &artifact,
            &config_profile,
        );
        let name = format!("validator-{index}");
        let artifact = add(
            &mut blobs,
            &name,
            "format-validator",
            common.clone(),
            bytes(&parser)?,
        )?;
        resources.push(resource(&name, artifact, "data"));
        parsers.push(parser);
    }
    let policy = bytes(
        &json!({"dimensions":["format_validity"],"equivalence":{"id":{"id":"graph-exact-payload","version":"1.0.0","sha256":regen_core::sha256(graph::DATA_SCHEMA)},
        "object_order":"significant","number":"exact_spelling","negative_zero":"distinct","nan":"unsupported","unicode":"scalar_exact","absence":"distinct_from_null","record_order":"significant","multiplicity":"preserved","trivia":"significant","datetime":"typed_components","allowed_losses":[]},
        "inverse_mode":"primary_output_only","inverse":null,"comparator":null,"extractor":parsers[0],"expected_relation":null,"isolation":"trusted_in_process","payload_disclosure_required":false}),
    )?;
    let policy = add(
        &mut blobs,
        "evaluation-policy",
        "evaluation-policy",
        common.clone(),
        policy,
    )?;
    resources.push(resource("policy.json", policy, "data"));
    let mut expected = Vec::new();
    let mut destinations = Vec::new();
    for output in graph::plan_outputs()? {
        let kind = if output.report {
            "report"
        } else {
            "primary_required"
        };
        let declaration = json!({"id":output.id,"role":output.id,"media_type":output.media_type,"profile":output.profile,"kind":kind,"maximum_bytes":limits.report_bytes});
        let name = format!("declaration-{}", expected.len());
        let artifact = add(
            &mut blobs,
            &name,
            "output-declaration",
            common.clone(),
            bytes(&declaration)?,
        )?;
        resources.push(resource(&name, artifact, "data"));
        expected.push(json!({"role":output.id,"kind":kind,"minimum":1,"maximum":1,"media_profiles":[{"media_type":output.media_type,"profile":output.profile}]}));
        destinations.push((output.id.into(), output.destination.into()));
    }
    let mut plan = json!({"format":"regen.build-plan/1","inputs":[source],"nodes":[{"id":"graph","kind":"adapter","operation":operation(implementation,"render",&graph::profile()?,&config,&config_profile),
        "inputs":[{"role":"graph-source","artifact_id":"graph-source"}],"resources":{"format":"regen.resources/1","resolution":"portable-relative-exact/1","resources":resources,"closure_sha256":"0".repeat(64)},"outputs":expected,"depends_on":[]}],
        "destinations":destinations.iter().map(|(id,path)|json!({"artifact_id":id,"relative_path":path})).collect::<Vec<_>>(),"limits":limits});
    let provisional = bytes(&plan)?;
    let document = Document::parse(&provisional, &limits)?;
    regen_build::wire::with_plan(&document, |typed| {
        plan["nodes"][0]["resources"]["closure_sha256"] = json!(
            regen_build::resource_closure_sha256(typed.nodes[0].resources)?
        );
        Ok(())
    })?;
    Ok(Prepared {
        blobs,
        plan: bytes(&plan)?,
        destinations,
    })
}
impl Prepared {
    pub fn reader(&self) -> Result<BorrowedReader<'_>> {
        let mut reader = BorrowedReader::default();
        for blob in &self.blobs {
            reader.insert(&blob.artifact, &blob.bytes)?;
        }
        Ok(reader)
    }
}
pub fn direct(graph: &Graph, config: &Config) -> Result<graph::Rendered> {
    direct_with(graph, config, &Limits::bounded())
}
pub fn direct_with(graph: &Graph, config: &Config, limits: &Limits) -> Result<graph::Rendered> {
    let source_bytes = bytes(graph)?;
    let config_bytes = bytes(config)?;
    let source = ArtifactStorage::capture(
        "graph-source",
        "graph-source",
        "application/json",
        graph::data_profile()?,
        &source_bytes,
    )?;
    let config = ArtifactStorage::capture(
        "graph-config",
        "configuration",
        "application/json",
        binding(graph::CONFIG_ID, graph::CONFIG_SCHEMA)?,
        &config_bytes,
    )?;
    graph::render(
        &config,
        &config_bytes,
        &source,
        &source_bytes,
        limits,
        &NeverCancel,
    )
}
/// Draws every occurrence, with no path, under `limits`.
pub fn whole(limits: &Limits) -> Config {
    Config {
        format: "regen.graph-config/1".into(),
        bounds: regen_core::graph::Bounds::selected(limits),
        selected: vec![],
        path: None,
    }
}
/// Shaped like a packet lineage: one engine-owned lane of `nodes` occurrences
/// joined by `edges` reference edges of three relation kinds, each label
/// `label` bytes long.
pub fn engine(nodes: usize, edges: usize, label: usize) -> Result<Graph> {
    let profile = binding("example.packet/1", b"packet profile")?;
    let owner = binding("example.packet-owner/1", b"packet owner")?;
    let observation = ArtifactStorage::capture(
        "packet-manifest",
        "packet-manifest",
        "application/json",
        profile.clone(),
        b"{}",
    )?;
    let unknown = Constraint {
        availability: Availability::Unknown,
        binding: None,
        detail: "not declared by the packet".into(),
    };
    let transformation = |kind: &str| -> Result<Transformation> {
        Ok(Transformation {
            id: format!("relation:{kind}"),
            operation: binding(&format!("example.relation/{kind}"), kind.as_bytes())?,
            profile: profile.clone(),
            resources: vec![],
            declared_losses: vec![],
            inverse: unknown.clone(),
            comparator: unknown.clone(),
            qualification: unknown.clone(),
        })
    };
    let ids: Vec<String> = (0..nodes)
        .map(|index| format!("occurrence-{index}"))
        .collect();
    let nodes = ids
        .iter()
        .enumerate()
        .map(|(index, id)| Node {
            id: id.clone(),
            label: format!("{index} {}", "l".repeat(label)),
            availability: Availability::Available,
            subject: Subject::Engine {
                owner: owner.clone(),
                observation: observation.clone(),
                native_id: format!("record/{index}"),
            },
        })
        .collect();
    let edges = (0..edges)
        .map(|index| {
            let kind = ["binds", "cites", "covers"][index % 3];
            Ok(Edge {
                id: format!("{kind}.{index}"),
                relation: Relation::Reference,
                from: ids[index % ids.len()].clone(),
                from_port: "target".into(),
                to: ids[(index % ids.len() + 1 + index / ids.len()) % ids.len()].clone(),
                to_port: "source".into(),
                prerequisites: vec![],
                transformation: transformation(kind)?,
                evidence: vec![],
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Graph {
        format: "regen.graph/1".into(),
        id: "packet-lineage".into(),
        title: "Packet lineage".into(),
        layer: Layer::Engine,
        nodes,
        edges,
    })
}
/// Within the graph format's bounds, the most drawn paths a text byte buys:
/// `edges` edges into the last occurrences, each naming `prerequisites` other
/// occurrences, with the longest edge and transformation identities.
pub fn fan(nodes: usize, edges: usize, prerequisites: usize) -> Result<Graph> {
    let profile = binding("capability", b"capability profile")?;
    let ids: Vec<String> = (0..nodes).map(|index| format!("{index:x}")).collect();
    let unknown = Constraint {
        availability: Availability::Unknown,
        binding: None,
        detail: String::new(),
    };
    let transformation = Transformation {
        id: format!("T{}", "t".repeat(127)),
        operation: binding("o", b"operation")?,
        profile: binding("p", b"profile")?,
        resources: vec![],
        declared_losses: vec![],
        inverse: unknown.clone(),
        comparator: unknown.clone(),
        qualification: unknown,
    };
    let edges = (0..edges)
        .map(|index| Edge {
            id: format!("E{index:x}{}", "e".repeat(120)),
            relation: Relation::Configuration,
            from: ids[0].clone(),
            from_port: "p".into(),
            to: ids[nodes - 1 - index].clone(),
            to_port: "q".into(),
            prerequisites: ids[1..=prerequisites].to_vec(),
            transformation: transformation.clone(),
            evidence: vec![],
        })
        .collect();
    Ok(Graph {
        format: "regen.graph/1".into(),
        id: "fan".into(),
        title: "Prerequisite fan".into(),
        layer: Layer::Capability,
        nodes: ids
            .iter()
            .map(|id| Node {
                id: id.clone(),
                label: String::new(),
                availability: Availability::Available,
                subject: Subject::Capability {
                    profile: profile.clone(),
                },
            })
            .collect(),
        edges,
    })
}
