// SPDX-License-Identifier: Apache-2.0
//! A node with many outputs: what its format checks read and prepare, and the
//! first refusal for each way its output declarations can be wrong.
use super::*;
use regen_core::{BorrowedReader, InvocationContext, NeverCancel, OperationProvider};
use serde_json::{Value, json};
use std::cell::RefCell;

type Outcome<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Default)]
struct Counts {
    reads: BTreeMap<String, u64>,
    schemas: u64,
    parses: u64,
}
thread_local!(static COUNTS: RefCell<Counts> = RefCell::default());
thread_local!(static ORIGINAL_TABLE_READS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) });
struct Original<'a>(BorrowedReader<'a>);
impl ArtifactReader for Original<'_> {
    fn read_at(
        &self,
        artifact: &ArtifactRef<'_>,
        offset: u64,
        buffer: &mut [u8],
    ) -> std::result::Result<usize, regen_core::ReadError> {
        if artifact.role.0 == OUTPUT_DECLARATION_TABLE_ROLE {
            ORIGINAL_TABLE_READS.set(ORIGINAL_TABLE_READS.get() + 1);
        }
        self.0.read_at(artifact, offset, buffer)
    }
}
pub(crate) fn count_read(id: &str) {
    COUNTS.with_borrow_mut(|counts| *counts.reads.entry(id.to_owned()).or_default() += 1);
}
pub(crate) fn count_schemas() {
    COUNTS.with_borrow_mut(|counts| counts.schemas += 1);
}
pub(crate) fn count_parse() {
    COUNTS.with_borrow_mut(|counts| counts.parses += 1);
}

fn binding_storage(id: &str, digest: &str) -> Outcome<BindingStorage> {
    Ok(BindingStorage::new(id, "1.0.0", digest)?)
}
fn json_profile() -> Outcome<BindingStorage> {
    binding_storage("json-rfc8259-unique-utf8", PROFILES_SHA256)
}
fn common_schema() -> Outcome<BindingStorage> {
    binding_storage("urn:regen:contract:common:1", COMMON_SCHEMA_SHA256)
}
/// The value at `pointer`, which the fixture's plan always has.
fn at<'a>(value: &'a mut Value, pointer: &str) -> Outcome<&'a mut Value> {
    Ok(value.pointer_mut(pointer).ok_or("plan member")?)
}

/// One JSON selection node whose single result is declared `outputs` times,
/// each declaration a resource of its own, as a site declares its pages.
struct Fixture {
    plan: Value,
    artifacts: Vec<(ArtifactStorage, Vec<u8>)>,
    package: PackageIdentity,
    descriptor: Vec<u8>,
    runtime: Vec<u8>,
}
/// The node's captured files: input, configuration, schemas, parser
/// configuration and one output declaration per product.
fn sources(outputs: usize) -> Outcome<Vec<(ArtifactStorage, Vec<u8>)>> {
    let profile = json_profile()?;
    let common = common_schema()?;
    let mut sources = vec![
        ("input".to_owned(), "input", profile.clone(), br#"{"keep":false,"n":9007199254740993}"#.to_vec()),
        ("config".to_owned(), "config", common.clone(), br#"{"format":"regen.select-config/1","paths":[[{"kind":"key","key":"keep"}],[{"kind":"key","key":"n"}]],"missing":"reject"}"#.to_vec()),
        ("common".to_owned(), "schema", common.clone(), regen_core::COMMON_SCHEMA_BYTES.to_vec()),
        ("profiles".to_owned(), "schema", profile.clone(), regen_core::PROFILES_BYTES.to_vec()),
        ("parser-config".to_owned(), "parser-configuration", common.clone(), serde_json::to_vec(&json!({"format":"regen.parse-config/1","profile":profile,"mode":"strict","frontmatter":"none","unicode":"scalar_exact","lossless_source":"not_requested"}))?),
    ];
    for index in 0..outputs {
        sources.push((
            format!("declaration-{index}"),
            "output-declaration",
            common.clone(),
            declaration(index, &json!({}))?,
        ));
    }
    sources
        .into_iter()
        .map(|(id, role, profile, bytes)| {
            Ok((
                ArtifactStorage::capture(&id, role, "application/json", profile, &bytes)?,
                bytes,
            ))
        })
        .collect()
}
impl Fixture {
    fn new(outputs: usize) -> Outcome<Self> {
        let executable = std::env::current_exe()?;
        let directory = executable.parent().ok_or("test executable directory")?;
        let name = executable
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or("test executable name")?;
        let package = host::HostRoot::authorize(directory)?.observe_package(
            name,
            Limits::bounded().stream_bytes,
            &NeverCancel,
        )?;
        let descriptor = json::with_descriptor(&package, |descriptor| {
            descriptor_json(descriptor, Limits::bounded().control_bytes)
        })?;
        let runtime = serde_json::to_vec(
            &json!({"compiled_test_executable_sha256":package.sha256(),"runtime_custody":"not_independently_qualified"}),
        )?;
        let artifacts = sources(outputs)?;
        let mut fixture = Self {
            plan: Value::Null,
            artifacts,
            package,
            descriptor,
            runtime,
        };
        fixture.plan = fixture.plan(outputs)?;
        fixture.bind_policy()?;
        fixture.resource_closure()?;
        Ok(fixture)
    }
    fn metadata(&self, id: &str) -> Outcome<Value> {
        let (metadata, _) = self
            .artifacts
            .iter()
            .find(|(m, _)| m.id() == id)
            .ok_or("artifact")?;
        Ok(serde_json::to_value(metadata)?)
    }
    fn plan(&self, outputs: usize) -> Outcome<Value> {
        let profile = json_profile()?;
        let mut resources = vec![
            json!({"logical_id":"schema/common.json","artifact":self.metadata("common")?,"kind":"schema","base":null}),
            json!({"logical_id":"schema/profiles.json","artifact":self.metadata("profiles")?,"kind":"schema","base":null}),
            json!({"logical_id":"config/parser.json","artifact":self.metadata("parser-config")?,"kind":"data","base":null}),
        ];
        let mut destinations = Vec::new();
        for index in 0..outputs {
            resources.push(json!({"logical_id":format!("outputs/{index}.json"),"artifact":self.metadata(&format!("declaration-{index}"))?,"kind":"data","base":null}));
            destinations.push(json!({"artifact_id":format!("output-{index}"),"relative_path":format!("result-{index}.json")}));
        }
        let implementation = json!({"adapter_id":"regen-build","version":env!("CARGO_PKG_VERSION"),"package_sha256":self.package.sha256(),"descriptor_sha256":sha256(&self.descriptor),"runtime_closure":{"sha256":sha256(&self.runtime),"bytes":self.runtime.len()}});
        Ok(
            json!({"format":"regen.build-plan/1","inputs":[self.metadata("input")?],"nodes":[{"id":"select","kind":"select","operation":{"implementation":implementation,"operation":"transform","profile":profile,"config":{"artifact":self.metadata("config")?,"schema":common_schema()?}},"inputs":[{"artifact_id":"input","role":"input"}],"resources":{"format":"regen.resources/1","resolution":"portable-relative-exact/1","resources":resources,"closure_sha256":"0".repeat(64)},"outputs":[{"role":"primary","kind":"primary_required","minimum":outputs,"maximum":outputs,"media_profiles":[{"media_type":"application/json","profile":profile}]}],"depends_on":[]}],"destinations":destinations,"limits":Limits::bounded()}),
        )
    }
    /// Bind the node's evaluation policy and format validator as resources.
    fn bind_policy(&mut self) -> Outcome<()> {
        let plan_bytes = serde_json::to_vec(&self.plan)?;
        let document = Document::parse(&plan_bytes, &Limits::bounded())?;
        let (policy_bytes, validator_bytes) = wire::with_plan(&document, |plan| {
            let node = plan.nodes.first().ok_or_else(|| Error::missing("node"))?;
            json::with_policy(node, |policy| {
                Ok((
                    policy_json(policy, plan.limits.control_bytes)?,
                    operation_json(policy.extractor, plan.limits.control_bytes)?,
                ))
            })
        })?;
        for (id, role, path, bytes) in [
            (
                "policy",
                "evaluation-policy",
                "evaluation/policy.json",
                policy_bytes,
            ),
            (
                "validator",
                "format-validator",
                "evaluation/validator.json",
                validator_bytes,
            ),
        ] {
            let metadata =
                ArtifactStorage::capture(id, role, "application/json", common_schema()?, &bytes)?;
            self.resources()?
                .push(json!({"logical_id":path,"artifact":metadata,"kind":"data","base":null}));
            self.artifacts.push((metadata, bytes));
        }
        Ok(())
    }
    fn resources(&mut self) -> Outcome<&mut Vec<Value>> {
        Ok(at(&mut self.plan, "/nodes/0/resources/resources")?
            .as_array_mut()
            .ok_or("resources")?)
    }
    /// Declare the outputs in one table instead: `entries` replaces the
    /// declarations, in order.
    fn tabled(&mut self, entries: &[Vec<u8>]) -> Outcome<()> {
        self.artifacts
            .retain(|(m, _)| m.role() != OUTPUT_DECLARATION_ROLE);
        self.resources()?
            .retain(|r| r.pointer("/artifact/role") != Some(&Value::from(OUTPUT_DECLARATION_ROLE)));
        let bytes = entries.join(&b'\n');
        let table = ArtifactStorage::capture(
            "declarations",
            OUTPUT_DECLARATION_TABLE_ROLE,
            OUTPUT_DECLARATION_TABLE_MEDIA,
            common_schema()?,
            &bytes,
        )?;
        self.resources()?.push(json!({"logical_id":"outputs/declarations.jsonl","artifact":table,"kind":"data","base":null}));
        self.artifacts.push((table, bytes));
        self.resource_closure()
    }
    /// Replace the bytes of declaration `index` (and its binding in the plan).
    fn declare(&mut self, index: usize, bytes: Vec<u8>) -> Outcome<()> {
        let id = format!("declaration-{index}");
        let stored = self
            .artifacts
            .iter_mut()
            .find(|(m, _)| m.id() == id)
            .ok_or("declaration")?;
        stored.0 = ArtifactStorage::capture(
            &id,
            stored.0.role(),
            stored.0.media_type(),
            stored.0.profile().clone(),
            &bytes,
        )?;
        stored.1 = bytes;
        let metadata = serde_json::to_value(&stored.0)?;
        for resource in self.resources()? {
            if resource.pointer("/artifact/id") == Some(&Value::from(id.as_str()))
                && let Some(artifact) = resource.get_mut("artifact")
            {
                *artifact = metadata.clone();
            }
        }
        self.resource_closure()
    }
    fn set(&mut self, pointer: &str, value: Value) -> Outcome<()> {
        *at(&mut self.plan, pointer)? = value;
        Ok(())
    }
    fn resource_closure(&mut self) -> Outcome<()> {
        let bytes = serde_json::to_vec(&self.plan)?;
        let document = Document::parse(&bytes, &Limits::bounded())?;
        let hash = wire::with_plan(&document, |plan| {
            resource_closure_sha256(
                plan.nodes
                    .first()
                    .ok_or_else(|| Error::missing("node"))?
                    .resources,
            )
        })?;
        self.set("/nodes/0/resources/closure_sha256", hash.into())
    }
    fn run(&self) -> Result<Evaluation> {
        let bytes = serde_json::to_vec(&self.plan)
            .map_err(|error| Error::invalid("plan", error.to_string()))?;
        let limits = Limits::bounded();
        let document = Document::parse(&bytes, &limits)?;
        let mut reader = BorrowedReader::default();
        for (m, b) in &self.artifacts {
            reader.insert(m, b)?;
        }
        let reader = Original(reader);
        let identity = ExecutionIdentity {
            adapter_id: "regen-build",
            version: env!("CARGO_PKG_VERSION"),
            package: &self.package,
            descriptor: &self.descriptor,
            runtime_closure: &self.runtime,
        };
        wire::with_plan(&document, |plan| {
            json::with_registry(plan, &identity, &reader, &[], |registry, _, _| {
                evaluate(plan, "node-preparation", &reader, registry, &NeverCancel)
            })
        })
    }
}

// Exercise the compiled provider itself, without the host's declaration preflight.
#[test]
fn json_provider_refuses_conflicting_unbound_and_over_budget_declarations() -> Outcome<()> {
    let mut fixture = Fixture::new(2)?;
    let limits = Limits {
        memory_bytes: 128 << 10,
        ..Limits::bounded()
    };
    let mut declarations = Vec::new();
    for i in 0..2 {
        let mut bytes = declaration(i, &json!({}))?;
        declarations.push(DeclarationStorage::from_node(
            Document::parse(&bytes, &limits)?.root(),
        )?);
        bytes.resize(9 << 10, b' ');
        fixture.declare(i, bytes)?;
    }
    for (first, second, expected) in [
        ("table", "single", "output_declaration_table"),
        ("table", "table", "output_declaration_table"),
        ("media", "single", "output_declaration_schema"),
        ("profile", "single", "output_declaration_schema"),
        ("single", "single", "output declaration storage"),
    ] {
        let mut plan = fixture.plan.clone();
        let resources = at(&mut plan, "/nodes/0/resources/resources")?
            .as_array_mut()
            .ok_or("resources")?;
        for (resource, kind) in resources
            .iter_mut()
            .filter(|r| r.pointer("/artifact/role") == Some(&json!(OUTPUT_DECLARATION_ROLE)))
            .zip([first, second])
        {
            match kind {
                "table" => {
                    *at(resource, "/artifact/role")? = json!(OUTPUT_DECLARATION_TABLE_ROLE);
                    *at(resource, "/artifact/media_type")? = json!(OUTPUT_DECLARATION_TABLE_MEDIA);
                }
                "media" => *at(resource, "/artifact/media_type")? = json!("text/plain"),
                "profile" => *at(resource, "/artifact/profile/id")? = json!("wrong"),
                _ => (),
            }
        }
        let bytes = serde_json::to_vec(&plan)?;
        let document = Document::parse(&bytes, &Limits::bounded())?;
        let mut reader = BorrowedReader::default();
        for (m, b) in &fixture.artifacts {
            reader.insert(m, b)?;
        }
        wire::with_plan(&document, |plan| {
            let node = plan
                .nodes
                .first()
                .ok_or_else(|| Error::missing("test node"))?;
            json::with_descriptor(&fixture.package, |descriptor| {
                json::with_policy(node, |evaluation| {
                    let selection = std::cell::Cell::new(0);
                    let provider = json::JsonProvider::new(descriptor, node, &selection);
                    let invocation = Invocation {
                        format: InvocationFormat,
                        contract_major: InvocationContractMajor,
                        contract_minor: InvocationContractMinor,
                        request_id: &Id("json-test"),
                        operation: node.operation,
                        inputs: plan.inputs,
                        resources: node.resources,
                        expected_outputs: node.outputs,
                        evaluation,
                        limits: &limits,
                    };
                    let mut sink = StagingSink::new(&declarations, &limits)?;
                    let status = provider.invoke(
                        &InvocationContext {
                            invocation: &invocation,
                            reader: &reader,
                            cancellation: &NeverCancel,
                        },
                        &mut sink,
                    );
                    assert_ne!(status, Disposition::Completed);
                    let diagnostic = sink
                        .diagnostics()
                        .first()
                        .ok_or_else(|| Error::missing("provider diagnostic"))?
                        .get();
                    assert!(diagnostic.contains(expected), "{diagnostic}");
                    Ok(())
                })
            })
        })?;
    }
    Ok(())
}

/// Declaration `index` with `fields` replaced (a null removes the field).
fn declaration(index: usize, fields: &Value) -> Outcome<Vec<u8>> {
    let mut value = json!({"id":format!("output-{index}"),"role":"primary","media_type":"application/json","profile":json_profile()?,"kind":"primary_required","maximum_bytes":4096});
    if let (Some(value), Some(fields)) = (value.as_object_mut(), fields.as_object()) {
        for (key, field) in fields {
            if field.is_null() {
                value.remove(key);
            } else {
                value.insert(key.clone(), field.clone());
            }
        }
    }
    Ok(serde_json::to_vec(&value)?)
}

/// The first refusal of a node whose declarations are wrong in one way: its
/// disposition, code, message, phase and offset.
fn refusal(case: &str) -> Outcome<String> {
    let mut fixture = Fixture::new(3)?;
    let report = binding_storage("regen-site-r02", &"1".repeat(64))?;
    match case {
        "schema" => fixture.declare(1, declaration(1, &json!({"maximum_bytes": -1}))?)?,
        "unknown_field" => fixture.declare(1, declaration(1, &json!({"extra": true}))?)?,
        "duplicate_id" => fixture.declare(1, declaration(0, &json!({}))?)?,
        "role" => fixture.declare(1, declaration(1, &json!({"role": "other"}))?)?,
        "kind" => fixture.declare(1, declaration(1, &json!({"kind": "primary_optional"}))?)?,
        "media_type" => fixture.declare(1, declaration(1, &json!({"media_type": "text/plain"}))?)?,
        "profile" => fixture.declare(
            1,
            declaration(1, &json!({"profile": binding_storage("html-pinned-tree-construction", PROFILES_SHA256)?}))?,
        )?,
        "cardinality" => {
            fixture.set("/nodes/0/outputs/0/minimum", 1.into())?;
            fixture.set("/nodes/0/outputs/0/maximum", 2.into())?;
            fixture.resource_closure()?;
        }
        "control_bound" => {
            let mut bytes = declaration(1, &json!({}))?;
            bytes.resize(1_048_577, b' ');
            fixture.declare(1, bytes)?;
        }
        "report_without_schema" => {
            if let Some(outputs) = at(&mut fixture.plan, "/nodes/0/outputs")?.as_array_mut() {
                outputs.push(json!({"role":"report","kind":"report","minimum":1,"maximum":1,"media_profiles":[{"media_type":"application/json","profile":report}]}));
            }
            fixture.declare(
                1,
                declaration(1, &json!({"role":"report","kind":"report","profile":report}))?,
            )?;
            fixture.set("/nodes/0/outputs/0/minimum", 2.into())?;
            fixture.set("/nodes/0/outputs/0/maximum", 2.into())?;
            fixture.resource_closure()?;
        }
        _ => return Err(format!("unknown case {case}").into()),
    }
    Ok(match fixture.run() {
        Ok(_) => "accepted".into(),
        Err(error) => format!(
            "{:?} {} {:?} {:?} {:?}",
            error.disposition, error.code, error.message, error.phase, error.offset
        ),
    })
}

/// Each wrong declaration is refused as it was before the node's format checks
/// shared their preparation: the same disposition, code, message, phase and
/// offset. With `--nocapture` the observed values are printed.
#[test]
fn wrong_declarations_keep_their_first_refusal() -> Outcome<()> {
    for (case, expected) in EXPECTED {
        let observed = refusal(case)?;
        println!("REFUSAL\t{case}\t{observed}");
        assert_eq!(observed, expected, "{case}");
    }
    Ok(())
}

/// Taken from this test at the merge base, before the change.
const EXPECTED: [(&str, &str); 10] = [
    (
        "schema",
        r#"InvalidInput output_declaration "invalid type: integer `-1`, expected an unsigned integer token at most 1073741824 at line 1 column 248" Admission None"#,
    ),
    (
        "unknown_field",
        r#"InvalidInput output_declaration "unknown field `extra`, expected one of `id`, `role`, `media_type`, `profile`, `kind`, `maximum_bytes` at line 1 column 258" Admission None"#,
    ),
    (
        "duplicate_id",
        r#"InvalidInput duplicate_output "output ID duplicates input/resource/other output" Admission None"#,
    ),
    (
        "role",
        r#"InvalidInput output_role "output declaration belongs to no expected role on this node" Admission None"#,
    ),
    (
        "kind",
        r#"InvalidInput output_media "declaration kind/media/profile differs from expected output" Admission None"#,
    ),
    (
        "media_type",
        r#"Unsupported output_profile "declaration is outside registered output profiles" Admission None"#,
    ),
    (
        "profile",
        r#"Unsupported output_profile "declaration is outside registered output profiles" Admission None"#,
    ),
    (
        "cardinality",
        r#"InvalidInput output_cardinality "complete per-node output declarations required before evaluation" Admission None"#,
    ),
    (
        "control_bound",
        r#"InvalidInput output_declaration_schema "output declaration must select the supplied common schema and control bound" Admission None"#,
    ),
    (
        "report_without_schema",
        r#"Unsupported output_profile "declaration is outside registered output profiles" Admission None"#,
    ),
];

/// One evaluation of a node with 3 and with 50 outputs reads each output
/// declaration three times (to declare the outputs, by the provider that
/// streams them, and once for all format checks of the node) and builds the
/// schema set the same number of times: neither grows with the products.
#[test]
fn a_node_prepares_its_declarations_once_for_all_its_products() -> Outcome<()> {
    let mut observed = Vec::new();
    for outputs in [3, 50] {
        let fixture = Fixture::new(outputs)?;
        COUNTS.take();
        let evaluation = fixture.run()?;
        let counts = COUNTS.take();
        assert_eq!(evaluation.generation.outputs().len(), outputs);
        let declarations: BTreeSet<u64> = (0..outputs)
            .map(|index| {
                counts
                    .reads
                    .get(&format!("declaration-{index}"))
                    .copied()
                    .unwrap_or_default()
            })
            .collect();
        observed.push((declarations, counts.schemas));
    }
    println!("COUNTS\t{observed:?}");
    assert_eq!(
        observed,
        vec![(BTreeSet::from([3]), 2), (BTreeSet::from([3]), 2)]
    );
    Ok(())
}

#[test]
fn each_product_goes_through_the_registered_parser() -> Outcome<()> {
    let fixture = Fixture::new(3)?;
    COUNTS.take();
    fixture.run()?;
    assert_eq!(COUNTS.take().parses, 4); // One input and three identical outputs.
    Ok(())
}

/// The fixture's declarations as table entries, with `edit` applied.
fn entries(
    outputs: usize,
    edit: impl FnOnce(&mut Vec<Vec<u8>>) -> Outcome<()>,
) -> Outcome<Vec<Vec<u8>>> {
    let mut entries = (0..outputs)
        .map(|index| declaration(index, &json!({})))
        .collect::<Outcome<Vec<_>>>()?;
    edit(&mut entries)?;
    Ok(entries)
}
fn refused(fixture: &Fixture) -> String {
    match fixture.run() {
        Ok(_) => "accepted".into(),
        Err(error) => format!(
            "{:?} {} {:?} {:?} {:?}",
            error.disposition, error.code, error.message, error.phase, error.offset
        ),
    }
}

/// A node may declare its outputs in one table: it builds the same products.
#[test]
fn a_declaration_table_declares_the_same_outputs() -> Outcome<()> {
    let mut fixture = Fixture::new(50)?;
    fixture.tabled(&entries(50, |_| Ok(()))?)?;
    COUNTS.take();
    let evaluation = fixture.run()?;
    let counts = COUNTS.take();
    assert_eq!(evaluation.generation.outputs().len(), 50);
    // Admission and provider delivery read the table. Format checks reuse admission.
    assert_eq!(counts.reads.get("declarations").copied(), Some(2));
    Ok(())
}

/// Each refusal of a single declaration, for an entry of a table: the same
/// code and message, naming the entry by position and identifier.
#[test]
fn a_wrong_table_entry_is_refused_by_name() -> Outcome<()> {
    let report = binding_storage("regen-site-r02", &"1".repeat(64))?;
    let cases: Vec<(&str, Value, &str)> = vec![
        (
            "schema",
            json!({"maximum_bytes": -1}),
            r#"InvalidInput output_declaration "output declaration table entry 2 (output-1): invalid type: integer `-1`, expected an unsigned integer token at most 1073741824 at line 1 column 248" Admission None"#,
        ),
        (
            "unknown_field",
            json!({"extra": true}),
            r#"InvalidInput output_declaration "output declaration table entry 2 (output-1): unknown field `extra`, expected one of `id`, `role`, `media_type`, `profile`, `kind`, `maximum_bytes` at line 1 column 258" Admission None"#,
        ),
        (
            "duplicate_id",
            json!({"id": "output-0"}),
            r#"InvalidInput duplicate_output "output declaration table entry 2 (output-0): output ID duplicates input/resource/other output" Admission None"#,
        ),
        (
            "role",
            json!({"role": "other"}),
            r#"InvalidInput output_role "output declaration table entry 2 (output-1): output declaration belongs to no expected role on this node" Admission None"#,
        ),
        (
            "kind",
            json!({"kind": "primary_optional"}),
            r#"InvalidInput output_media "output declaration table entry 2 (output-1): declaration kind/media/profile differs from expected output" Admission None"#,
        ),
        (
            "media_type",
            json!({"media_type": "text/plain"}),
            r#"Unsupported output_profile "output declaration table entry 2 (output-1): declaration is outside registered output profiles" Admission None"#,
        ),
        (
            "profile",
            json!({"profile": binding_storage("html-pinned-tree-construction", PROFILES_SHA256)?}),
            r#"Unsupported output_profile "output declaration table entry 2 (output-1): declaration is outside registered output profiles" Admission None"#,
        ),
        (
            "report",
            json!({"role":"report","kind":"report","profile":report}),
            r#"Unsupported output_profile "output declaration table entry 2 (output-1): declaration is outside registered output profiles" Admission None"#,
        ),
    ];
    for (case, fields, expected) in cases {
        let mut fixture = Fixture::new(3)?;
        fixture.tabled(&entries(3, |entries| {
            if let Some(entry) = entries.get_mut(1) {
                *entry = declaration(1, &fields)?;
            }
            Ok(())
        })?)?;
        assert_eq!(refused(&fixture), expected, "{case}");
    }
    // The entry bound replaces the control bound of a single declaration.
    let mut fixture = Fixture::new(3)?;
    fixture.tabled(&entries(3, |entries| {
        if let Some(entry) = entries.get_mut(1) {
            entry.resize(2049, b' ');
        }
        Ok(())
    })?)?;
    assert_eq!(
        refused(&fixture),
        r#"InvalidInput output_declaration_table "output declaration table entry 2: 2049 bytes; an entry is one declaration of 1 to 2048 bytes" Admission None"#
    );
    // Cardinality is the node's, as with single declarations.
    let mut fixture = Fixture::new(3)?;
    fixture.set("/nodes/0/outputs/0/minimum", 1.into())?;
    fixture.set("/nodes/0/outputs/0/maximum", 2.into())?;
    fixture.tabled(&entries(3, |_| Ok(()))?)?;
    assert_eq!(
        refused(&fixture),
        r#"InvalidInput output_cardinality "complete per-node output declarations required before evaluation" Admission None"#
    );
    Ok(())
}

/// A node supplies a table or single declarations, never both.
#[test]
fn a_table_and_single_declarations_are_refused_together() -> Outcome<()> {
    let mut fixture = Fixture::new(3)?;
    let singles: Vec<_> = fixture
        .artifacts
        .iter()
        .filter(|(m, _)| m.role() == OUTPUT_DECLARATION_ROLE)
        .cloned()
        .collect();
    let resources: Vec<_> = fixture
        .resources()?
        .iter()
        .filter(|r| r.pointer("/artifact/role") == Some(&Value::from(OUTPUT_DECLARATION_ROLE)))
        .cloned()
        .collect();
    fixture.tabled(&entries(3, |_| Ok(()))?)?;
    fixture.artifacts.extend(singles);
    fixture.resources()?.extend(resources);
    fixture.resource_closure()?;
    assert_eq!(
        refused(&fixture),
        r#"InvalidInput output_declaration_table "a node supplies its output declarations as one output-declaration-table resource or as output-declaration resources, never both" Admission None"#
    );
    Ok(())
}

/// A table beyond the output ceiling is refused before an entry beyond it is
/// decoded or charged, and a table larger than the ceiling's entries can be is
/// refused before it is read.
#[test]
fn a_table_beyond_the_ceilings_is_refused_before_it_is_decoded() -> Outcome<()> {
    let outputs = Limits::bounded().outputs;
    let count = usize::try_from(outputs)? + 1;
    let mut fixture = Fixture::new(3)?;
    fixture.set("/nodes/0/outputs/0/minimum", 1.into())?;
    fixture.set("/nodes/0/outputs/0/maximum", outputs.into())?;
    fixture.tabled(&entries(count, |_| Ok(()))?)?;
    COUNTS.take();
    let refusal = refused(&fixture);
    assert!(
        refusal.contains(&format!(
            "output declaration table entries: observed {count}, allowed {outputs};"
        )),
        "{refusal}"
    );
    assert!(refusal.contains("reduce this quantity"), "{refusal}");
    let mut fixture = Fixture::new(3)?;
    fixture.tabled(&entries(count, |entries| {
        for entry in entries.iter_mut() {
            entry.resize(2048, b' ');
        }
        Ok(())
    })?)?;
    COUNTS.take();
    ORIGINAL_TABLE_READS.set(0);
    let refusal = refused(&fixture);
    assert!(
        refusal.starts_with(&format!(
            r#"LimitExceeded limit_exceeded "output declaration table: {} bytes; the build admits {}"#,
            count * 2049 - 1,
            outputs * 2049
        )),
        "{refusal}"
    );
    // Refused from its recorded length: the table was not read.
    assert_eq!(COUNTS.take().reads.get("declarations"), None);
    assert_eq!(ORIGINAL_TABLE_READS.get(), 0);
    Ok(())
}

#[test]
fn dag_edge_admission_reports_observed_and_unchanged_ceiling() -> Outcome<()> {
    let fixture = Fixture::new(1)?;
    let bytes = serde_json::to_vec(&fixture.plan)?;
    let document = Document::parse(&bytes, &Limits::bounded())?;
    let limits = regen_core::capacity::SiteCapacity::BoundedV2.limits();
    let dependency = Id("another-node");
    let edges = vec![&dependency; usize::try_from(limits.dag_edges)? + 1];
    wire::with_plan(&document, |plan| {
        let node = BuildNode {
            depends_on: &edges,
            ..**plan
                .nodes
                .first()
                .ok_or_else(|| Error::missing("test node"))?
        };
        let plan = BuildPlan {
            nodes: &[&node],
            limits: &limits,
            ..*plan
        };
        let error = evaluate(
            &plan,
            "bounded-dag",
            &BorrowedReader::default(),
            &ProviderRegistry::default(),
            &NeverCancel,
        )
        .err()
        .ok_or_else(|| Error::missing("expected oversized DAG refusal before provider lookup"))?;
        assert!(
            error
                .message
                .contains("DAG edges: observed 16385, allowed 16384"),
            "{error}"
        );
        assert!(
            error.message.contains("no named capacity admits it"),
            "{error}"
        );
        Ok(())
    })?;
    Ok(())
}
