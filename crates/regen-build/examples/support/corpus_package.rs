// SPDX-License-Identifier: Apache-2.0
use super::transport::{self, Observer, Request};
use regen_build::{self as build, assurance::*, executable::*, host::HostRoot, *};
use regen_core::{contracts::*, *};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path as FsPath, PathBuf},
};

pub fn common_profile() -> Result<BindingStorage> {
    BindingStorage::new(
        "urn:regen:contract:common:1",
        "1.0.0",
        build::COMMON_SCHEMA_SHA256,
    )
}
pub fn private_profile() -> Result<BindingStorage> {
    // This private format is defined by these exact consumer source bytes, not by the shared schema.
    static SHA: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| sha256(include_bytes!("corpus_package.rs")));
    BindingStorage::new(
        "urn:regen:example:corpus-transport:1",
        "1.0.0",
        SHA.as_str(),
    )
}
fn io(e: std::io::Error) -> Error {
    Error::invalid("consumer_io", e.to_string())
}
fn encoding(e: serde_json::Error) -> Error {
    Error::invalid("consumer_json", e.to_string())
}
fn new_file(path: &FsPath) -> Result<File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(io)
}
fn retained_json(
    file: &mut File,
    value: &impl Serialize,
    lease: &mut ByteLease,
    maximum: u64,
) -> Result<()> {
    let mut bytes = BoundedBytes::new(maximum);
    serde_json::to_writer(&mut bytes, value).map_err(encoding)?;
    let bytes = bytes.into_bytes();
    lease.grow(bytes.len() as u64 + 1)?;
    file.write_all(&bytes).map_err(io)?;
    file.write_all(b"\n").map_err(io)?;
    file.flush().map_err(io)
}
fn relative(value: &str) -> Result<&str> {
    if value.is_empty()
        || !FsPath::new(value)
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
    {
        return Err(Error::invalid(
            "consumer_path",
            "expected confined relative path",
        ));
    }
    Ok(value)
}
fn child(base: &str, leaf: &str) -> Result<String> {
    Ok(format!("{}/{}", relative(base)?, relative(leaf)?))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    artifact: ArtifactStorage,
    path: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    case_id: String,
    case_sha256: String,
    specification: ArtifactStorage,
    activity_ids: Vec<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Package {
    format: String,
    limits: Limits,
    cases: ArtifactStorage,
    observer: ArtifactStorage,
    selections: Vec<Selection>,
    entries: Vec<Entry>,
    review_scope: String,
}
struct Writer {
    directory: PathBuf,
    entries: Vec<Entry>,
    bytes: u64,
    limits: Limits,
}
impl Writer {
    fn add(
        &mut self,
        id: &str,
        role: &str,
        media: &str,
        profile: BindingStorage,
        bytes: &[u8],
    ) -> Result<ArtifactStorage> {
        let a = ArtifactStorage::capture(id, role, media, profile, bytes)?;
        self.add_exact(a, bytes)
    }
    fn add_exact(&mut self, a: ArtifactStorage, bytes: &[u8]) -> Result<ArtifactStorage> {
        a.verify(bytes)?;
        if let Some(old) = self.entries.iter().find(|e| e.artifact.id() == a.id()) {
            if !a.with_view(|a| old.artifact.matches(a)) {
                return Err(Error::invalid(
                    "consumer_identity",
                    "duplicate artifact ID has different identity",
                ));
            }
            return Ok(a);
        }
        if self.entries.len() as u64 >= self.limits.artifacts {
            return Err(Error::limit("consumer package artifacts"));
        }
        self.bytes = self
            .bytes
            .checked_add(a.len())
            .filter(|n| *n <= self.limits.spool_bytes)
            .ok_or_else(|| Error::limit("consumer package bytes"))?;
        let path = format!("artifact-{:04}.bin", self.entries.len());
        new_file(&self.directory.join(&path))?
            .write_all(bytes)
            .map_err(io)?;
        self.entries.push(Entry {
            artifact: a.clone(),
            path,
        });
        Ok(a)
    }
    fn capture(
        &mut self,
        root: &HostRoot,
        path: &str,
        id: &str,
        role: &str,
        maximum: u64,
    ) -> Result<ArtifactStorage> {
        self.add(
            id,
            role,
            "application/octet-stream",
            private_profile()?,
            &root.capture(path, maximum.min(self.limits.memory_bytes / 8))?,
        )
    }
}
#[derive(Deserialize)]
struct RawManifest {
    cases: Vec<Box<serde_json::value::RawValue>>,
}

// Preparation performs registration/hash admission and pure plan construction only.
// It does not call a provider, start a worker, build, test, or approve its own package.
pub fn prepare(args: &[String]) -> Result<()> {
    let root_path = fs::canonicalize(&args[0]).map_err(io)?;
    let root = HostRoot::authorize(&root_path)?;
    let named = relative(&args[1])?;
    let fixture = relative(&args[2])?;
    let source = relative(&args[3])?;
    let limits_bytes = root.capture(relative(&args[5])?, Limits::bounded().control_bytes)?;
    let limits: Limits = serde_json::from_slice(&limits_bytes).map_err(encoding)?;
    limits.validate()?;
    // The public finite-octet scenario intentionally uses the existing selected bounds, not larger envelopes.
    if limits.frame_bytes != 65_536 || limits.credit_bytes != 131_072 {
        return Err(Error::invalid(
            "consumer_limits",
            "select frame=65536 credit=131072; invocation wall/grace bounds are independently reduced",
        ));
    }
    let invocation_limits = transport::invocation_limits(limits)?;
    let destination = root_path.join(relative(&args[7])?);
    let _directory_custody = root.payload_store(relative(&args[7])?, &limits)?;
    let mut writer = Writer {
        directory: destination.clone(),
        entries: Vec::new(),
        bytes: 0,
        limits,
    };
    let observer_path = relative(&args[6])?;
    let observer = writer.capture(
        &root,
        observer_path,
        "consumer-binary",
        "native-observer-implementation",
        limits.stream_bytes,
    )?;
    let package_identity = verify_running_binary(&observer, &limits)?;
    writer.add(
        "selected-limits",
        "selected-limits",
        "application/json",
        private_profile()?,
        &limits_bytes,
    )?;
    let source_list_bytes = root.capture(relative(&args[4])?, limits.control_bytes)?;
    let sources: Vec<String> = serde_json::from_slice(&source_list_bytes).map_err(encoding)?;
    if sources.len() as u64 > limits.artifacts {
        return Err(Error::limit("consumer source inventory"));
    }
    for required in [
        "crates/regen-build/examples/corpus_consumer.rs",
        "crates/regen-build/examples/support/corpus_package.rs",
        "crates/regen-build/examples/support/corpus_transport.rs",
        "crates/regen-build/src/executable.rs",
        "crates/regen-build/src/executable/transport.rs",
        "crates/regen-build/src/executable/measurement.rs",
        "crates/regen-build/src/assurance/population.rs",
        "crates/regen-build/src/assurance/population/activities.rs",
        "crates/regen-build/src/assurance/population/native.rs",
        "crates/regen-core/contracts/common.schema.json",
        "crates/regen-build/tests/executable/adapter.py",
        "crates/regen-build/tests/executable/prepare.py",
    ] {
        if !sources.iter().any(|p| p == required) {
            return Err(Error::invalid(
                "consumer_source",
                "required owning source absent from explicit inventory",
            ));
        }
    }
    let source_list = writer.add(
        "source-paths",
        "source-selection",
        "application/json",
        private_profile()?,
        &source_list_bytes,
    )?;
    let mut subjects = vec![observer.clone(), source_list];
    for (i, path) in sources.iter().enumerate() {
        subjects.push(writer.capture(
            &root,
            &child(source, path)?,
            &format!("source-{i}"),
            "implementation-source",
            limits.input_resource_bytes,
        )?);
    }
    // Reject stale/copied consumer source: the actual binary's embedded source is exact pre-execution evidence.
    for (path, expected) in [
        (
            "crates/regen-build/examples/corpus_consumer.rs",
            include_bytes!("../corpus_consumer.rs").as_slice(),
        ),
        (
            "crates/regen-build/examples/support/corpus_package.rs",
            include_bytes!("corpus_package.rs").as_slice(),
        ),
        (
            "crates/regen-build/examples/support/corpus_transport.rs",
            include_bytes!("corpus_transport.rs").as_slice(),
        ),
    ] {
        if root.capture(&child(source, path)?, limits.input_resource_bytes)? != expected {
            return Err(Error::invalid(
                "consumer_source",
                "source differs from compiled consumer",
            ));
        }
    }
    for name in [
        "canonical35-source-index-r1.json",
        "canonical35-clause-activity-ledger-r1.json",
        "canonical35-authoring-inventory-r1.json",
        "sources/common.schema.json",
        "sources/corpus-binding-contract-r1.json",
        "sources/acceptance-manifest-r2.json",
        "sources/recovered-requirements.md",
        "sources/format-matrix.json",
        "sources/transformation-assurance.md",
        "sources/adapters.md",
    ] {
        let index = subjects.len();
        subjects.push(writer.capture(
            &root,
            &child(named, name)?,
            &format!("requirement-{index}"),
            "original-corpus-requirements",
            limits.input_resource_bytes,
        )?);
    }
    writer.add(
        "activities-schema",
        "host-activity-schema",
        "application/json",
        case_activities_profile()?,
        CASE_ACTIVITIES_SCHEMA_BYTES,
    )?;
    writer.add(
        "transport-schema",
        "native-transport-schema",
        "application/json",
        private_profile()?,
        TRANSPORT_OBSERVATION_SCHEMA_BYTES,
    )?;
    let case_bytes = root.capture(
        &child(named, "canonical35-cases-r1.json")?,
        limits.control_bytes,
    )?;
    let cases = writer.add(
        "canonical35",
        "case-manifest",
        "application/json",
        common_profile()?,
        &case_bytes,
    )?;
    let raw: RawManifest = serde_json::from_slice(&case_bytes).map_err(encoding)?;
    let ids: Vec<String> = raw
        .cases
        .iter()
        .map(|raw| {
            serde_json::from_str::<Value>(raw.get())
                .map_err(encoding)
                .and_then(|v| {
                    v["id"]
                        .as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| Error::invalid("consumer_cases", "missing ID"))
                })
        })
        .collect::<Result<_>>()?;
    let original: Vec<String> = (1..=11)
        .map(|n| format!("AD{n:02}"))
        .chain((1..=24).map(|n| format!("TA{n:02}")))
        .collect();
    if ids != original {
        return Err(Error::invalid(
            "consumer_cases",
            "requires unchanged ordered original35 population",
        ));
    }
    let raw_input = [0, 255, 10, 34, 92];
    let input = writer.add(
        "input",
        "input",
        "application/octet-stream",
        BindingStorage::new("opaque-conformance", "1.0.0", sha256(transport::PROFILE))?,
        &raw_input,
    )?;
    let oracle = writer.add(
        "raw-byte-oracle",
        "independent-literal-oracle",
        "application/octet-stream",
        BindingStorage::new("opaque-conformance", "1.0.0", sha256(transport::PROFILE))?,
        &[0, 255, 10, 34, 92],
    )?;
    // The oracle is literal authored bytes, fixed before any subject execution, never candidate output.
    let mut selections = Vec::new();
    let mut coverage = Vec::new();
    let mut runtime_members = BTreeMap::<String, ArtifactStorage>::new();
    for case_id in ["AD02", "AD04", "AD10"] {
        let index = ids
            .iter()
            .position(|id| id == case_id)
            .ok_or_else(|| Error::invalid("consumer_cases", "missing named case"))?;
        let case_sha256 = sha256(raw.cases[index].get().as_bytes());
        let selected: &[(&str, &str, &str)] = match case_id {
            "AD02" => &[
                ("AD02/d01/v001", "AD02/d01/v001", "major"),
                ("AD02/d02/v001", "AD02/d02/v001", "raw-feature"),
                ("AD02/d03/v001", "AD02/d03/v001", "feature"),
                ("AD02/d04/v001", "AD02/d04/v001", "nonce"),
                ("AD02/d04/v002", "AD02/d04/v002", "minimum"),
                ("AD02/d04/v003", "AD02/d04/v003", "reject"),
            ],
            "AD04" => &[
                ("AD04/d01/v001", "AD04/d01/v001", "duplicate-offset"),
                ("AD04/d02/v001", "AD04/d02/v001", "gap-offset"),
                ("AD04/d05/v001", "AD04/d05/v001", "oversize-metadata"),
                ("AD04/d05/v001/data", "AD04/d05/v001", "oversize-data"),
            ],
            _ => &[("AD10/d01/v001", "AD10/d01/v001", "identity")],
        };
        let mut activities = Vec::new();
        let mut activity_ids = Vec::new();
        for &(id, ledger_id, mode) in selected {
            let registration_bytes = root.capture(
                &child(fixture, &format!("{mode}.registration.json"))?,
                limits.control_bytes,
            )?;
            let descriptor_bytes = root.capture(
                &child(fixture, &format!("{mode}.descriptor.json"))?,
                limits.control_bytes,
            )?;
            let registration = writer.add(
                &format!("{mode}-registration"),
                "local-executable-registration",
                "application/json",
                private_profile()?,
                &registration_bytes,
            )?;
            let descriptor = writer.add(
                &format!("{mode}-descriptor"),
                "adapter-descriptor",
                "application/json",
                common_profile()?,
                &descriptor_bytes,
            )?;
            let registered = Registration::from_json(&registration_bytes, &limits)?;
            let mut activity_subjects = subjects.clone();
            activity_subjects.extend([registration.clone(), descriptor.clone()]);
            let descriptor_storage =
                DescriptorStorage::from_json(&descriptor_bytes, &invocation_limits)?;
            let (runtime, plan, plan_artifacts, transmitted_bytes) =
                descriptor_storage.with_view(|d| {
                    // Existing native custody admission precedes every snapshot read,
                    // including registered system members outside the corpus root.
                    let executable = ExecutableProvider::new(
                        d,
                        &registration_bytes,
                        &descriptor_bytes,
                        &invocation_limits,
                    )?;
                    for member in &registered.members {
                        let artifact = if let Some(a) = runtime_members.get(&member.path) {
                            if a.len() != member.bytes || a.digest() != member.sha256 {
                                return Err(Error::invalid(
                                    "consumer_runtime",
                                    "shared runtime path has conflicting registrations",
                                ));
                            }
                            a.clone()
                        } else {
                            let path = FsPath::new(&member.path);
                            let parent = path.parent().ok_or_else(|| {
                                Error::invalid("consumer_runtime", "runtime member has no parent")
                            })?;
                            let name =
                                path.file_name().and_then(|n| n.to_str()).ok_or_else(|| {
                                    Error::invalid("consumer_runtime", "non-UTF8 runtime path")
                                })?;
                            let member_root = HostRoot::authorize(parent)?;
                            let member_bytes = member_root
                                .capture(name, limits.stream_bytes.min(limits.memory_bytes / 8))?;
                            if member_bytes.len() as u64 != member.bytes
                                || sha256(&member_bytes) != member.sha256
                            {
                                return Err(Error::invalid(
                                    "consumer_runtime",
                                    "registered runtime changed",
                                ));
                            }
                            let a = writer.add(
                                &format!("runtime-member-{}", runtime_members.len()),
                                "registered-runtime-member",
                                "application/octet-stream",
                                private_profile()?,
                                &member_bytes,
                            )?;
                            runtime_members.insert(member.path.clone(), a.clone());
                            a
                        };
                        activity_subjects.push(artifact);
                    }
                    let identity = executable.identity();
                    let runtime = writer.add(
                        &format!("{mode}-runtime"),
                        "execution-runtime-closure",
                        "application/json",
                        private_profile()?,
                        identity.runtime_closure,
                    )?;
                    let (plan, artifacts, transmitted) = transport::with_plan(
                        &executable,
                        &identity,
                        &raw_input,
                        &invocation_limits,
                        &package_identity,
                        |plan, metadata, data, _, _| {
                            let forward = plan.nodes.first().ok_or_else(|| {
                                Error::invalid("consumer_plan", "missing forward node")
                            })?;
                            let mut ids = BTreeSet::new();
                            let transmitted = plan
                                .inputs
                                .iter()
                                .copied()
                                .chain(std::iter::once(forward.operation.config.artifact))
                                .chain(forward.resources.resources.iter().map(|r| r.artifact))
                                .try_fold(0u64, |total, a| {
                                    if ids.insert(a.id.0) {
                                        total.checked_add(a.bytes).ok_or_else(|| {
                                            Error::limit("consumer transmitted input inventory")
                                        })
                                    } else {
                                        Ok(total)
                                    }
                                })?;
                            let plan = writer.add(
                                &format!("{mode}-plan"),
                                "native-build-plan",
                                "application/json",
                                common_profile()?,
                                &serde_json::to_vec(plan).map_err(encoding)?,
                            )?;
                            let mut artifacts = Vec::new();
                            for (a, b) in metadata.iter().zip(data) {
                                artifacts.push(writer.add_exact(a.clone(), b)?);
                            }
                            Ok((plan, artifacts, transmitted))
                        },
                    )?;
                    Ok::<_, Error>((runtime, plan, artifacts, transmitted))
                })?;
            activity_subjects.extend([runtime.clone(), plan.clone()]);
            activity_subjects.extend(
                plan_artifacts
                    .iter()
                    .filter(|&a| a.id() != input.id())
                    .cloned(),
            );
            let request_id = format!("corpus-{mode}");
            let request = Request {
                activity_id: id.into(),
                ledger_activity_id: ledger_id.into(),
                mode: mode.into(),
                request_id: request_id.clone(),
                registration,
                descriptor,
                runtime,
                observer: observer.clone(),
                plan,
                plan_artifacts,
                input: input.clone(),
                limits: invocation_limits,
            };
            let request = writer.add(
                &format!("{mode}-request"),
                "native-transport-request",
                "application/json",
                private_profile()?,
                &serde_json::to_vec(&request).map_err(encoding)?,
            )?;
            let negotiation = case_id == "AD02";
            let before_invocation =
                mode == "oversize-metadata" || (negotiation && mode != "reject");
            let mut assertions = vec![
                eq_bool("root-reaped", true),
                eq_bool("transport-registration-joins-process", true),
                eq_bool("transport-registration-joins-request", true),
                eq_bool("transport-descriptor-joins-request", true),
                eq_bool("transport-invocation-joins-process", true),
                eq_bool("rejection-present", !matches!(mode, "identity" | "reject")),
                range("effective-frame-bytes", 65536, 65536),
                range("effective-credit-bytes", 131072, 131072),
            ];
            let expected_input_bytes = if mode == "oversize-metadata" || negotiation {
                0
            } else {
                transmitted_bytes
            };
            assertions.extend([
                eq_bool("opened-members-join-registration", true),
                eq_bool("transport-executable-joins-registration", true),
                eq_bool("transport-executable-joins-opened", true),
                eq_bool("invocation-written", !before_invocation),
                range(
                    "input-bytes-sent",
                    expected_input_bytes,
                    expected_input_bytes,
                ),
            ]);
            let (disposition, phase) = if mode == "identity" {
                assertions.push(json!({"kind":"bytes_equal","fact":"raw-output","oracle":oracle}));
                assertions.push(range("accepted-output-count", 1, 1));
                assertions.push(eq_bool("transport-request-joins-request", true));
                ("completed", Value::Null)
            } else if negotiation {
                assertions.extend([
                    range("accepted-output-count", 0, 0),
                    eq_bool("transport-request-joins-request", true),
                ]);
                if mode == "reject" {
                    assertions.extend([
                        range("exit-code", 0, 0),
                        eq_bool("stdout-eof", true),
                        eq_bool("host-failure-recorded", false),
                    ]);
                    ("dependency_incomplete", json!("operation"))
                } else {
                    assertions.extend([
                        range("prefix-kind", 2, 2),
                        eq_text("rejection-stage", "control_metadata_dispatch"),
                        eq_text("rejection-check", "control_metadata"),
                        range(
                            "metadata-bytes-consumed",
                            1,
                            invocation_limits.control_bytes,
                        ),
                        eq_bool("metadata-completely-consumed", true),
                        range("payload-length", 0, 0),
                        range("payload-bytes-consumed", 0, 0),
                        eq_bool("host-failure-recorded", true),
                    ]);
                    ("protocol_error", json!("operation"))
                }
            } else {
                assertions.extend([
                    range("accepted-output-count", 0, 0),
                    range("payload-bytes-consumed", 0, 0),
                ]);
                if mode.starts_with("oversize-") {
                    assertions.push(eq_text("rejection-stage", "before_metadata_resize"));
                    assertions.push(eq_bool("metadata-capacity-unchanged", true));
                    assertions.push(range("metadata-bytes-consumed", 0, 0));
                    if mode == "oversize-metadata" {
                        assertions.extend([
                            eq_text("rejection-check", "metadata_bound"),
                            range("metadata-length", u32::MAX as u64, u32::MAX as u64),
                            range("payload-length", 0, 0),
                        ]);
                    } else {
                        assertions.extend([
                            eq_text("rejection-check", "data_frame_length"),
                            range("metadata-length", 16, 16),
                            range("payload-length", 65537, 65537),
                            eq_bool("transport-request-joins-request", true),
                        ]);
                    }
                } else {
                    assertions.extend([
                        eq_text("rejection-stage", "before_data_payload"),
                        eq_text("rejection-check", "data_admission"),
                        range("metadata-bytes-consumed", 16, 16),
                        range(
                            "offset",
                            if mode == "gap-offset" { 1 } else { 0 },
                            if mode == "gap-offset" { 1 } else { 0 },
                        ),
                        range(
                            "expected-offset",
                            if mode == "gap-offset" { 0 } else { 2 },
                            if mode == "gap-offset" { 0 } else { 2 },
                        ),
                        eq_bool("transport-request-joins-request", true),
                    ]);
                }
                (
                    if mode.starts_with("oversize-") {
                        "limit_exceeded"
                    } else {
                        "protocol_error"
                    },
                    json!("operation"),
                )
            };
            activities.push(json!({"id":id,"execution":{"kind":"native","request":request},"request_id":request_id,"observer":observer,"subjects":activity_subjects,"inputs":[input],"oracles":if mode=="identity" {vec![oracle.clone()]}else{vec![]},"subject_applicability":"applicable","expected_disposition":disposition,"expected_phase":phase,"expected_validation_stage":null,"expected_dimensions":[],"native_assertions":assertions}));
            activity_ids.push(id.to_owned());
            coverage.push(json!({"case_id":case_id,"activity_id":id,"ledger_activity_id":ledger_id,"mode":mode,"source":"tests/executable/adapter.py; existing direct framed protocol adversarial fixture","state":"authored_not_run","full_case_expansion":false}));
        }
        let spec=writer.add(&format!("{case_id}-spec"),"case-activities-specification","application/json",case_activities_profile()?,&serde_json::to_vec(&json!({"format":"regen.case-activities/2","case_manifest":cases,"case_sha256":case_sha256,"activities":activities})).map_err(encoding)?)?;
        selections.push(Selection {
            case_id: case_id.into(),
            case_sha256,
            specification: spec,
            activity_ids,
        });
    }
    let package=Package {format:"regen.example.transport-package/1".into(),limits,cases,observer,selections,entries:writer.entries,review_scope:"All six AD02 negotiation stimuli plus partial AD04/AD10 expansion. Complete clause evidence, including forbidden-effect observations, remains incomplete. No ActivityAdmission is supplied even after increment review; all named matches stay held/Unknown. Original35 unchanged. No qualification, Domain Acceptance, authenticated review, authority, RSS/loaded-byte/descendant/effect-absence claim.".into()};
    let package_bytes = serde_json::to_vec_pretty(&package).map_err(encoding)?;
    if package_bytes.len() as u64 > limits.control_bytes {
        return Err(Error::limit("consumer package metadata"));
    }
    new_file(&destination.join("package.json"))?
        .write_all(&package_bytes)
        .map_err(io)?;
    new_file(&destination.join("review-package.json"))?.write_all(&serde_json::to_vec_pretty(&json!({"format":"regen.example.transport-review-package/1","package":{"path":"package.json","bytes":package_bytes.len(),"sha256":sha256(&package_bytes)},"scope":package.review_scope,"coverage":coverage,"unselected_ad02_ledger_ids":[],"unobserved_ad02_clauses":["complete native forbidden-effect observation"],"unselected_ad04_ledger_ids":["AD04/d03/v001","AD04/d04/v001","AD04/d04/v002","AD04/d06/v001","AD04/d07/v001","AD04/d08/v001","AD04/d08/v002"],"unselected_ad10_ledger_ids":["AD10/d02/v001","AD10/d02/v002","AD10/d03/v001","AD10/d04/v001","AD10/d05/v001"],"extra_occurrence":"AD04/d05/v001/data is the second native occurrence under the unchanged oversized-frame activity; it does not replace another ledger activity.","review_state":"not_reviewed","required_independent_review":"Parent-selected separate reviewer must inspect exact package/spec/oracle/source/runtime/registration and assertion mappings before execution. Retain its actual unsigned or authenticated native review bytes separately; this preparer creates no review or signature.","correlation":"Opaque parser and observer are compiled into the same consumer binary; finite-octet format validity is not independent parser or semantic qualification.","unknowns":["complete AD02 clause evidence","full AD04/AD10 expansion","other32 named cases","all grammar occurrences","actual complete loaded bytes","RSS/allocator overhead","descendant termination","complete forbidden effect trace","review authenticity/independence"]})).map_err(encoding)?).map_err(io)?;
    Ok(())
}
fn eq_bool(fact: &str, value: bool) -> Value {
    json!({"kind":"value_equals","fact":fact,"expected":{"type":"boolean","value":value}})
}
fn eq_text(fact: &str, value: &str) -> Value {
    json!({"kind":"value_equals","fact":fact,"expected":{"type":"text","value":value}})
}
fn range(fact: &str, minimum: u64, maximum: u64) -> Value {
    json!({"kind":"integer_range","fact":fact,"minimum":{"type":"unsigned","value":minimum},"maximum":{"type":"unsigned","value":maximum}})
}
fn verify_running_binary(observer: &ArtifactStorage, limits: &Limits) -> Result<PackageIdentity> {
    let package = host::observe_running_package(limits.stream_bytes)?;
    if package.sha256() != observer.digest() || package.len() != observer.len() {
        return Err(Error::invalid(
            "consumer_binary",
            "running consumer differs from prebound observer",
        ));
    }
    Ok(package)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReviewRecord {
    package_sha256: String,
    reviewer: String,
    decision: String,
    limitations: String,
}

pub fn run(args: &[String]) -> Result<()> {
    let root_path = fs::canonicalize(&args[0]).map_err(io)?;
    let root = HostRoot::authorize(&root_path)?;
    let package_path = relative(&args[1])?;
    let package_bytes = root.capture(
        &child(package_path, "package.json")?,
        Limits::bounded().control_bytes,
    )?;
    let package: Package = serde_json::from_slice(&package_bytes).map_err(encoding)?;
    if package.format != "regen.example.transport-package/1" {
        return Err(Error::invalid("consumer_package", "unknown package format"));
    }
    let limits = &package.limits;
    limits.validate()?;
    let observer_package = verify_running_binary(&package.observer, limits)?;
    let review_bytes = root.capture(relative(&args[2])?, limits.control_bytes)?;
    let review_record: ReviewRecord = serde_json::from_slice(&review_bytes).map_err(encoding)?;
    if review_record.package_sha256 != sha256(&package_bytes)
        || review_record.reviewer.is_empty()
        || review_record.limitations.trim().is_empty()
        || review_record.decision != "proceed_with_held_observations"
    {
        return Err(Error::invalid(
            "consumer_review",
            "external review does not bind this exact held-observation package",
        ));
    }
    let review = ArtifactStorage::capture(
        "supplied-review-record",
        "external-review-record",
        "application/json",
        private_profile()?,
        &review_bytes,
    )?;
    let package_binding = ArtifactStorage::capture(
        "prepared-package",
        "preexecution-package",
        "application/json",
        private_profile()?,
        &package_bytes,
    )?;
    let destination = root_path.join(relative(&args[3])?);
    let store = root.payload_store(relative(&args[3])?, limits)?;
    if package.entries.len() as u64 > limits.artifacts {
        return Err(Error::limit("consumer package artifacts"));
    }
    let mut paths = BTreeMap::new();
    for entry in &package.entries {
        if paths
            .insert(
                entry.artifact.id().to_owned(),
                child(package_path, &entry.path)?,
            )
            .is_some()
        {
            return Err(Error::invalid(
                "consumer_package",
                "duplicate package artifact",
            ));
        }
    }
    let references: Vec<_> = package.entries.iter().map(|e| &e.artifact).collect();
    with_artifact_views(&references, |artifacts| {
        let opened = root.open_artifacts(&artifacts.iter().collect::<Vec<_>>(), &paths, limits)?;
        let observer = Observer {
            observer: &package.observer,
            package: &observer_package,
            store: &store,
            limits,
        };
        let mut evidence_file = new_file(&destination.join("evidence.jsonl"))?;
        let mut observation_file = new_file(&destination.join("cases.jsonl"))?;
        let mut observation_custody = store.custody().reserve(0)?;
        let mut terminal_custody = store.custody().reserve(0)?;
        let mut occurrence = 0u64;
        let mut output_leases = Vec::new();
        let mut save = |case_id: &str, artifact: AcceptedArtifact| -> Result<()> {
            if output_leases.len() as u64 >= limits.memory_bytes / 4096 {
                return Err(Error::limit("consumer output custody metadata"));
            }
            output_leases.push(store.custody().reserve(artifact.metadata.len())?);
            artifact.verify(&NeverCancel)?;
            let file_name = format!("payload-{occurrence:06}.bin");
            occurrence = occurrence
                .checked_add(1)
                .ok_or_else(|| Error::limit("consumer retained occurrences"))?;
            let mut file = new_file(&destination.join(&file_name))?;
            let mut offset = 0;
            let mut buffer = [0; 65536];
            while offset < artifact.metadata.len() {
                let count = artifact
                    .read_at(offset, &mut buffer)
                    .map_err(|e| Error::invalid("consumer_payload", format!("{e:?}")))?;
                if count == 0 {
                    return Err(Error::invalid("consumer_payload", "short evidence payload"));
                }
                file.write_all(&buffer[..count]).map_err(io)?;
                offset += count as u64;
            }
            let mut row = BoundedBytes::new(limits.control_bytes);
            serde_json::to_writer(&mut row,&json!({"case_id":case_id,"occurrence":occurrence-1,"artifact":artifact.metadata,"path":file_name})).map_err(encoding)?;
            let row = row.into_bytes();
            output_leases
                .last_mut()
                .ok_or_else(|| Error::invalid("consumer_custody", "missing destination lease"))?
                .grow(row.len() as u64 + 1)?;
            evidence_file.write_all(&row).map_err(io)?;
            evidence_file.write_all(b"\n").map_err(io)?;
            evidence_file.flush().map_err(io)
        };
        // Exact declared package bytes, external review and every supplied source/member are
        // captured to the same file-backed custody before the first native/provider invocation.
        let mut preexecution = Vec::new();
        for (a, bytes) in [
            (&review, review_bytes.as_slice()),
            (&package_binding, package_bytes.as_slice()),
        ] {
            let mut reader = BorrowedReader::default();
            reader.insert(a, bytes)?;
            preexecution.push(NativeEvidence::capture(
                "preexecution",
                a.id(),
                a.clone(),
                &reader,
                &store,
                limits,
                &NeverCancel,
            )?);
        }
        for entry in &package.entries {
            preexecution.push(NativeEvidence::capture(
                "preexecution",
                entry.artifact.id(),
                entry.artifact.clone(),
                &opened,
                &store,
                limits,
                &NeverCancel,
            )?);
        }
        // Destination callbacks remain behind the population owner's complete admission pass.
        let mut pending = Some(preexecution);
        let mut retain = |case_id: &str, artifact: AcceptedArtifact| -> Result<()> {
            if let Some(pending) = pending.take() {
                for e in pending {
                    save("preexecution", e.artifact)?;
                }
            }
            save(case_id, artifact)
        };
        let specs: Vec<_> = package
            .selections
            .iter()
            .map(|s| &s.specification)
            .collect();
        with_artifact_views(&specs, |specs| {
            package.observer.with_view(|observer_binding| {
            let native:Vec<Vec<_>>=package.selections.iter().map(|s|s.activity_ids.iter().map(|id|NativeActivitySelection {activity_id:id,observer:observer_binding,observe:&observer as &dyn NativeObserver}).collect()).collect();
            let selections:Vec<_>=package.selections.iter().enumerate().map(|(i,s)|CaseActivities {case_id:&s.case_id,specification:&specs[i],reader:&opened,admission:None,experiments:&[],native:&native[i]}).collect();
            let execution=package.cases.with_view(|cases|execute_case_manifest_with_activities(cases,&opened,&[],&selections,limits,&NeverCancel,CaseOutput {store:&store,evidence:&mut retain,observe:&mut |row| {
                retained_json(&mut observation_file,&row,&mut observation_custody,limits.control_bytes)
            }}));
            match execution {
                Ok(execution) => retained_json(&mut new_file(&destination.join("summary.json"))?,&execution.summary,&mut terminal_custody,limits.control_bytes),
                Err(error) => {
                    let persisted=(||retained_json(&mut new_file(&destination.join("failure.json"))?,
                        &json!({"disposition":error.disposition,"code":error.code,"message":error.message,"original_required":35,"scope":"retained actual prefix only; no successful execution digest or narrowed denominator"}),
                        &mut terminal_custody,limits.control_bytes))();
                    if let Err(secondary)=persisted {eprintln!("failure record not retained: {:?}/{}",secondary.disposition,secondary.code);}
                    Err(error)
                }
            }
        })
        })
    })
}
