// SPDX-License-Identifier: Apache-2.0
//! Explicit package preparation, external review gate, and bounded streamed custody.
use super::{adversary, cases, plan};
use regen_build::{self as build, assurance::*, host::HostRoot, *};
use regen_core::{contracts::*, *};
use regen_formats::{
    Profile,
    provider::{self, FormatProvider},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

pub fn io(e: std::io::Error) -> Error {
    Error::invalid("format_consumer_io", e.to_string())
}
pub fn encoding(e: serde_json::Error) -> Error {
    Error::invalid("format_consumer_json", e.to_string())
}
pub fn encode(value: &impl Serialize, maximum: u64) -> Result<Vec<u8>> {
    let mut out = BoundedBytes::new(maximum);
    serde_json::to_writer(&mut out, value).map_err(encoding)?;
    Ok(out.into_bytes())
}
pub fn private_profile() -> Result<BindingStorage> {
    static HASH: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| sha256(include_bytes!("format_package.rs")));
    BindingStorage::new("urn:regen:example:format-corpus:1", "1.0.0", HASH.as_str())
}
fn relative(s: &str) -> Result<&str> {
    if s.is_empty()
        || !Path::new(s)
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
    {
        return Err(Error::invalid(
            "format_consumer_path",
            "expected confined root-relative path",
        ));
    }
    Ok(s)
}
fn child(base: &str, leaf: &str) -> Result<String> {
    Ok(format!("{}/{}", relative(base)?, relative(leaf)?))
}
fn new_file(path: &Path) -> Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path).map_err(io)
}
pub fn bytes(
    reader: &dyn ArtifactReader,
    a: &ArtifactStorage,
    maximum: u64,
    cancel: &dyn Cancellation,
) -> Result<Vec<u8>> {
    if a.len() > maximum {
        return Err(Error::limit("format captured metadata"));
    }
    let mut out =
        vec![0; usize::try_from(a.len()).map_err(|_| Error::limit("format platform length"))?];
    let mut offset = 0;
    while offset < out.len() {
        regen_formats::source::check_cancel(cancel)?;
        let n = a
            .with_view(|a| reader.read_at(a, offset as u64, &mut out[offset..]))
            .map_err(|e| Error::invalid("format_consumer_read", format!("{e:?}")))?;
        if n == 0 {
            return Err(Error::missing("short format package artifact"));
        }
        offset += n;
    }
    a.verify(&out)?;
    Ok(out)
}
fn decode<T: for<'de> Deserialize<'de>>(data: &[u8], limits: &Limits) -> Result<T> {
    // Strict duplicate-name/token admission, before serde decodes control metadata.
    let _document = regen_formats::json::Document::parse(data, limits)?;
    serde_json::from_slice(data).map_err(encoding)
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    artifact: ArtifactStorage,
    path: String,
}
pub struct Writer {
    directory: PathBuf,
    pub limits: Limits,
    entries: Vec<Entry>,
    lease: ByteLease,
}
impl Writer {
    pub fn add(
        &mut self,
        id: &str,
        role: &str,
        media: &str,
        profile: BindingStorage,
        data: &[u8],
    ) -> Result<ArtifactStorage> {
        let a = ArtifactStorage::capture(id, role, media, profile, data)?;
        if let Some(old) = self.entries.iter().find(|e| e.artifact.id() == id) {
            if !a.with_view(|a| old.artifact.matches(a)) {
                return Err(Error::invalid(
                    "format_package_identity",
                    "artifact ID rebound",
                ));
            }
            return Ok(old.artifact.clone());
        }
        self.admit_entry()?;
        self.lease.grow(a.len())?;
        let path = format!("artifact-{:04}.bin", self.entries.len());
        new_file(&self.directory.join(&path))?
            .write_all(data)
            .map_err(io)?;
        self.entries.push(Entry {
            artifact: a.clone(),
            path,
        });
        Ok(a)
    }
    fn admit_entry(&self) -> Result<()> {
        if self.entries.len() as u64 >= self.limits.artifacts
            || (self.entries.len() as u64 + 1).saturating_mul(4096) > self.limits.memory_bytes / 8
        {
            return Err(Error::limit("format package entries"));
        }
        Ok(())
    }
    fn capture(
        &mut self,
        root: &HostRoot,
        path: &str,
        id: &str,
        role: &str,
    ) -> Result<ArtifactStorage> {
        let observed =
            root.observe_package(relative(path)?, self.limits.stream_bytes, &NeverCancel)?;
        let profile = private_profile()?;
        let a = profile.with_view(|p| {
            ArtifactStorage::from_view(&ArtifactRef {
                id: &Id(id),
                role: &Id(role),
                media_type: "application/octet-stream",
                profile: p,
                bytes: observed.len(),
                sha256: &Digest(observed.sha256()),
                display_name: None,
            })
        })?;
        if let Some(old) = self.entries.iter().find(|e| e.artifact.id() == id) {
            if !a.with_view(|a| old.artifact.matches(a)) {
                return Err(Error::invalid(
                    "format_package_identity",
                    "captured artifact ID rebound",
                ));
            }
            return Ok(a);
        }
        self.admit_entry()?;
        let paths = BTreeMap::from([(id.to_owned(), path.to_owned())]);
        let file_name = format!("artifact-{:04}.bin", self.entries.len());
        a.with_view(|view| {
            let opened = root.open_artifacts(&[view], &paths, &self.limits)?;
            self.lease.grow(a.len())?;
            copy(
                &opened,
                &a,
                &mut new_file(&self.directory.join(&file_name))?,
                &NeverCancel,
            )
        })?;
        self.entries.push(Entry {
            artifact: a.clone(),
            path: file_name,
        });
        Ok(a)
    }
    fn control(&mut self, name: &str, value: &impl Serialize) -> Result<Vec<u8>> {
        let data = encode(value, self.limits.control_bytes)?;
        self.lease.grow(data.len() as u64)?;
        new_file(&self.directory.join(name))?
            .write_all(&data)
            .map_err(io)?;
        Ok(data)
    }
}
fn copy(
    reader: &dyn ArtifactReader,
    a: &ArtifactStorage,
    file: &mut File,
    cancel: &dyn Cancellation,
) -> Result<()> {
    let mut buffer = [0; 65536];
    let mut offset = 0;
    let mut hash = StreamHasher::default();
    while offset < a.len() {
        regen_formats::source::check_cancel(cancel)?;
        let count = (a.len() - offset).min(buffer.len() as u64) as usize;
        let n = a
            .with_view(|a| reader.read_at(a, offset, &mut buffer[..count]))
            .map_err(|e| Error::invalid("format_consumer_read", format!("{e:?}")))?;
        if n == 0 || n > count {
            return Err(Error::invalid(
                "format_consumer_read",
                "short/overlong payload",
            ));
        }
        file.write_all(&buffer[..n]).map_err(io)?;
        hash.update(&buffer[..n]);
        offset += n as u64;
    }
    if hash.finish() != a.digest() {
        return Err(Error::invalid(
            "format_consumer_digest",
            "streamed payload differs",
        ));
    }
    file.flush().map_err(io)
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct Member {
    path: String,
    sha256: String,
    bytes: u64,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Toolchain {
    id: String,
    version: String,
    member: Member,
    observation: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct NativeBindings {
    format: String,
    os: String,
    architecture: String,
    target: String,
    toolchain: Toolchain,
    platform_observation: String,
    environment_observation: String,
    environment_keys: Vec<String>,
    runtime_members: Vec<Member>,
    limitations: String,
}
fn observed_environment(keys: &[String]) -> Result<Value> {
    let mut seen = BTreeSet::new();
    let mut selected = Vec::new();
    if keys.is_empty() {
        return Err(Error::invalid(
            "format_environment",
            "explicit nonempty environment-key selection required",
        ));
    }
    for key in keys {
        if !["LANG", "LC_ALL", "LC_CTYPE", "TZ"].contains(&key.as_str()) || !seen.insert(key) {
            return Err(Error::invalid(
                "format_environment",
                "select distinct non-secret locale/timezone keys only; no PATH or credential discovery",
            ));
        }
        let value = std::env::var_os(key)
            .map(|s| {
                s.into_string().map_err(|_| {
                    Error::invalid(
                        "format_environment",
                        "selected environment value is not UTF-8",
                    )
                })
            })
            .transpose()?;
        selected.push(json!({"name":key,"value":value}));
    }
    Ok(
        json!({"format":"regen.example.format-environment/1","selected":selected,"scope":"explicit selected locale/timezone variables only; other ambient state not measured"}),
    )
}
fn observe_member(member: &Member, limits: &Limits) -> Result<(HostRoot, String)> {
    let path = Path::new(&member.path);
    if !path.is_absolute() || !valid_digest(&member.sha256) {
        return Err(Error::invalid(
            "format_runtime",
            "runtime members require explicit absolute paths and exact SHA-256",
        ));
    }
    let root = HostRoot::authorize(
        path.parent()
            .ok_or_else(|| Error::missing("runtime parent"))?,
    )?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| Error::invalid("format_runtime", "non-UTF8 runtime name"))?
        .to_owned();
    let observed = root.observe_package(&name, limits.stream_bytes, &NeverCancel)?;
    if observed.len() != member.bytes || observed.sha256() != member.sha256 {
        return Err(Error::invalid(
            "format_runtime",
            "explicit registered native member changed",
        ));
    }
    Ok((root, name))
}
fn verify_running(a: &ArtifactStorage, limits: &Limits) -> Result<PackageIdentity> {
    let identity = host::observe_running_package(limits.stream_bytes)?;
    if identity.len() != a.len() || identity.sha256() != a.digest() {
        return Err(Error::invalid(
            "format_consumer_binary",
            "running consumer differs from exact prepared package",
        ));
    }
    Ok(identity)
}
#[derive(Deserialize)]
struct RawManifest {
    cases: Vec<Box<serde_json::value::RawValue>>,
}
#[derive(Deserialize)]
struct Fixture {
    path: String,
    sha256: String,
    bytes: u64,
}
#[derive(Deserialize)]
struct ClauseBinding {
    source: Fixture,
    start_utf8: usize,
    end_utf8: usize,
    bytes: u64,
    sha256: String,
}
#[derive(Deserialize)]
struct Clause {
    id: String,
    binding: ClauseBinding,
}
#[derive(Deserialize)]
struct LedgerActivity {
    id: String,
    design_variant_label: String,
    required_clause_ids: Vec<String>,
    global_requirement_ids: Vec<String>,
}
#[derive(Deserialize)]
struct CanonicalObject {
    sha256: String,
}
#[derive(Deserialize)]
struct LedgerCase {
    case_id: String,
    complete_clauses: Vec<Clause>,
    subordinate_activities: Vec<LedgerActivity>,
    canonical_object: CanonicalObject,
}
#[derive(Deserialize)]
struct Ledger {
    canonical_manifest: Fixture,
    ordered_named_cases: Vec<String>,
    named_case_count: u64,
    subordinate_activity_count: u64,
    global_requirements: Vec<Clause>,
    cases: Vec<LedgerCase>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    case_id: String,
    case_sha256: String,
    specification: ArtifactStorage,
    experiments: Vec<plan::Experiment>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Package {
    format: String,
    limits: Limits,
    cases: ArtifactStorage,
    consumer: ArtifactStorage,
    first_party_descriptor: ArtifactStorage,
    challenge_descriptor: ArtifactStorage,
    runtime: ArtifactStorage,
    platform: ArtifactStorage,
    native_bindings: ArtifactStorage,
    subjects: ArtifactStorage,
    selections: Vec<Selection>,
    entries: Vec<Entry>,
    boundary: String,
}
const BOUNDARY: &str = "Complete 26-activity TA01/TA02/TA03 finite expansion; unchanged original35/384 denominator. Successful F/I/C/extraction use actual first-party JSON FormatProvider. Explicit source-bound adversarial F implements only frozen deletion, rounding, lexical-normalization and root-omission challenges; no mock verdict/report, oracle-from-output or original-fed inverse. Identity roots are exact-byte fixed points of the real serializer; parse/serialize uses the same strict first-party parser/serializer path. All pure stages share the running consumer and parser: correlated, trusted-in-process, API-only input separation, not OS isolation. Explicit member hashes observe files, not every loaded byte or compiler provenance. Native forbidden-effect absence is not measured or fabricated. No self-review/admission, qualification, Domain Acceptance or authority.";

pub fn prepare(args: &[String]) -> Result<()> {
    let root_path = fs::canonicalize(&args[0]).map_err(io)?;
    let root = HostRoot::authorize(&root_path)?;
    let named = relative(&args[1])?;
    let source = relative(&args[2])?;
    let limit_bytes = root.capture(relative(&args[4])?, Limits::bounded().control_bytes)?;
    let limits: Limits = decode(&limit_bytes, &Limits::bounded())?;
    limits.validate()?;
    let native_bytes = root.capture(relative(&args[5])?, limits.control_bytes)?;
    let native: NativeBindings = decode(&native_bytes, &limits)?;
    if native.format != "regen.example.format-native-bindings/1"
        || native.os != std::env::consts::OS
        || native.architecture != std::env::consts::ARCH
        || native.limitations.trim().is_empty()
        || native.runtime_members.is_empty()
    {
        return Err(Error::invalid(
            "format_platform",
            "explicit native observations/runtime members required; OS/architecture must match the consumer",
        ));
    }
    let source_list_bytes = root.capture(relative(&args[3])?, limits.control_bytes)?;
    let source_paths: Vec<String> = decode(&source_list_bytes, &limits)?;
    let required = [
        "Cargo.lock",
        "Cargo.toml",
        "crates/regen-build/Cargo.toml",
        "crates/regen-build/examples/format_corpus_consumer.rs",
        "crates/regen-build/examples/support/format_package.rs",
        "crates/regen-build/examples/support/format_cases.rs",
        "crates/regen-build/examples/support/format_plan.rs",
        "crates/regen-build/examples/support/format_adversary.rs",
        "crates/regen-build/tests/assurance_policy.rs",
        "crates/regen-build/src/assurance.rs",
        "crates/regen-build/src/assurance/population.rs",
        "crates/regen-build/src/assurance/population/activities.rs",
        "crates/regen-build/src/assurance/population/case-activities.schema.json",
        "crates/regen-build/src/assurance/mapping.rs",
        "crates/regen-build/src/snapshot.rs",
        "crates/regen-build/src/payload.rs",
        "crates/regen-build/src/host.rs",
        "crates/regen-build/src/binding.rs",
        "crates/regen-build/src/wire.rs",
        "crates/regen-core/src/contracts.rs",
        "crates/regen-core/src/unit_identity.rs",
        "crates/regen-core/contracts/common.schema.json",
        "crates/regen-formats/src/lib.rs",
        "crates/regen-formats/src/json.rs",
        "crates/regen-formats/src/json_support.rs",
        "crates/regen-formats/src/provider.rs",
        "crates/regen-formats/src/provider/mapping.rs",
        "crates/regen-formats/src/provider/mapping_carriers.rs",
        "crates/regen-formats/src/provider/policy.rs",
        "crates/regen-formats/src/provider/units.rs",
        "crates/regen-formats/src/semantic.rs",
        "crates/regen-formats/src/source.rs",
        "crates/regen-formats/contracts/config.schema.json",
        "crates/regen-formats/contracts/results.schema.json",
        "crates/regen-formats/contracts/conversion.schema.json",
        "crates/regen-formats/contracts/loss.schema.json",
    ];
    if source_paths.len() as u64 > limits.artifacts
        || source_paths.iter().collect::<BTreeSet<_>>().len() != source_paths.len()
        || required
            .iter()
            .any(|p| !source_paths.iter().any(|s| s == p))
    {
        return Err(Error::invalid(
            "format_sources",
            "explicit distinct owning source inventory is incomplete",
        ));
    }
    for (p, compiled) in [
        (
            "crates/regen-build/examples/format_corpus_consumer.rs",
            include_bytes!("../format_corpus_consumer.rs").as_slice(),
        ),
        (
            "crates/regen-build/examples/support/format_package.rs",
            include_bytes!("format_package.rs").as_slice(),
        ),
        (
            "crates/regen-build/examples/support/format_cases.rs",
            include_bytes!("format_cases.rs").as_slice(),
        ),
        (
            "crates/regen-build/examples/support/format_plan.rs",
            include_bytes!("format_plan.rs").as_slice(),
        ),
        (
            "crates/regen-build/examples/support/format_adversary.rs",
            include_bytes!("format_adversary.rs").as_slice(),
        ),
    ] {
        if root.capture(
            &child(source, p)?,
            limits.input_resource_bytes.min(limits.memory_bytes / 8),
        )? != compiled
        {
            return Err(Error::invalid(
                "format_sources",
                "consumer source differs from compiled bytes",
            ));
        }
    }
    let case_bytes = root.capture(
        &child(named, "canonical35-cases-r1.json")?,
        limits.control_bytes,
    )?;
    let ledger_bytes = root.capture(
        &child(named, "canonical35-clause-activity-ledger-r1.json")?,
        limits.input_resource_bytes.min(limits.memory_bytes / 8),
    )?;
    let ledger: Ledger = decode(&ledger_bytes, &limits)?;
    let raw: RawManifest = decode(&case_bytes, &limits)?;
    let ordered: Vec<_> = (1..=11)
        .map(|n| format!("AD{n:02}"))
        .chain((1..=24).map(|n| format!("TA{n:02}")))
        .collect();
    let actual_ids: Vec<String> = raw
        .cases
        .iter()
        .map(|r| {
            serde_json::from_str::<Value>(r.get())
                .map_err(encoding)
                .and_then(|v| {
                    v["id"]
                        .as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| Error::missing("canonical35 case ID"))
                })
        })
        .collect::<Result<_>>()?;
    if actual_ids != ordered
        || ledger.ordered_named_cases != ordered
        || ledger.named_case_count != 35
        || ledger.subordinate_activity_count != 384
        || ledger.cases.len() != 35
        || ledger.canonical_manifest.path != "canonical35-cases-r1.json"
        || ledger.canonical_manifest.bytes != case_bytes.len() as u64
        || ledger.canonical_manifest.sha256 != sha256(&case_bytes)
    {
        return Err(Error::invalid(
            "format_population",
            "original35/384 manifest/ledger binding differs",
        ));
    }
    for (row, case) in raw.cases.iter().zip(&ledger.cases) {
        let value: Value = serde_json::from_str(row.get()).map_err(encoding)?;
        if value["id"] != case.case_id
            || sha256(row.get().as_bytes()) != case.canonical_object.sha256
        {
            return Err(Error::invalid(
                "format_population",
                "raw canonical case SHA differs from frozen ledger",
            ));
        }
    }
    let catalog = cases::selected();
    for id in ["TA01", "TA02", "TA03"] {
        let original = ledger
            .cases
            .iter()
            .find(|c| c.case_id == id)
            .ok_or_else(|| Error::missing("ledger named case"))?;
        let selected: Vec<_> = catalog.iter().filter(|c| c.named == id).collect();
        if selected.len() != original.subordinate_activities.len()
            || selected
                .iter()
                .zip(&original.subordinate_activities)
                .any(|(a, b)| {
                    a.id != b.id
                        || a.label != b.design_variant_label
                        || b.required_clause_ids
                            .iter()
                            .any(|id| !original.complete_clauses.iter().any(|c| c.id == *id))
                        || b.global_requirement_ids
                            .iter()
                            .any(|id| !ledger.global_requirements.iter().any(|c| c.id == *id))
                })
        {
            return Err(Error::invalid(
                "format_activity_population",
                "selected activities/clauses differ from complete frozen ledger",
            ));
        }
    }
    let destination = root_path.join(relative(&args[7])?);
    let ledger_quota = ByteLedger::new(limits.spool_bytes);
    let directory =
        root.payload_store_shared(relative(&args[7])?, &limits, ledger_quota.clone())?;
    let mut w = Writer {
        directory: destination,
        limits,
        entries: Vec::new(),
        lease: ledger_quota.reserve(0)?,
    };
    let consumer = w.capture(
        &root,
        relative(&args[6])?,
        "consumer-binary",
        "native-consumer-implementation",
    )?;
    let observed = verify_running(&consumer, &limits)?;
    let mut source_artifacts = Vec::new();
    for (i, path) in source_paths.iter().enumerate() {
        source_artifacts.push(w.capture(
            &root,
            &child(source, path)?,
            &format!("implementation-source-{i}"),
            "implementation-source",
        )?);
    }
    let source_list = w.add(
        "source-selection",
        "source-selection",
        "application/json",
        private_profile()?,
        &source_list_bytes,
    )?;
    let named_cases = w.add(
        "canonical35",
        "case-manifest",
        "application/json",
        plan::common()?,
        &case_bytes,
    )?;
    let ledger_artifact = w.add(
        "original-clause-activity-ledger",
        "original-corpus-requirements",
        "application/json",
        private_profile()?,
        &ledger_bytes,
    )?;
    let mut requirements = Vec::new();
    let clauses: Vec<_> = ledger
        .global_requirements
        .iter()
        .chain(
            ledger
                .cases
                .iter()
                .filter(|c| ["TA01", "TA02", "TA03"].contains(&c.case_id.as_str()))
                .flat_map(|c| &c.complete_clauses),
        )
        .collect();
    let mut original_sources = BTreeMap::<String, (&Fixture, Vec<&ClauseBinding>)>::new();
    for clause in &clauses {
        let binding = &clause.binding;
        let entry = original_sources
            .entry(binding.source.path.clone())
            .or_insert((&binding.source, Vec::new()));
        if entry.0.sha256 != binding.source.sha256 || entry.0.bytes != binding.source.bytes {
            return Err(Error::invalid(
                "format_source_clause",
                "conflicting original source identity",
            ));
        }
        entry.1.push(binding);
    }
    for (i, (path, (fixture, bindings))) in original_sources.iter().enumerate() {
        let data = root.capture(
            &child(named, path)?,
            limits.input_resource_bytes.min(limits.memory_bytes / 8),
        )?;
        if data.len() as u64 != fixture.bytes || sha256(&data) != fixture.sha256 {
            return Err(Error::invalid(
                "format_source_clause",
                "original clause source differs",
            ));
        }
        for b in bindings {
            let slice = data.get(b.start_utf8..b.end_utf8).ok_or_else(|| {
                Error::invalid(
                    "format_source_clause",
                    "original source interval out of bounds",
                )
            })?;
            if slice.len() as u64 != b.bytes || sha256(slice) != b.sha256 {
                return Err(Error::invalid(
                    "format_source_clause",
                    "complete original clause bytes differ",
                ));
            }
        }
        requirements.push(w.add(
            &format!("original-source-{i}"),
            "original-corpus-requirements",
            "application/octet-stream",
            private_profile()?,
            &data,
        )?);
    }
    for (i, name) in [
        "canonical35-source-index-r1.json",
        "canonical35-authoring-inventory-r1.json",
    ]
    .into_iter()
    .enumerate()
    {
        requirements.push(w.capture(
            &root,
            &child(named, name)?,
            &format!("original-index-{i}"),
            "original-corpus-requirements",
        )?);
    }
    let limits_artifact = w.add(
        "selected-limits",
        "selected-limits",
        "application/json",
        private_profile()?,
        &limit_bytes,
    )?;
    let native_binding = w.add(
        "native-bindings",
        "native-observation-selection",
        "application/json",
        private_profile()?,
        &native_bytes,
    )?;
    let platform_observation = w.capture(
        &root,
        relative(&native.platform_observation)?,
        "platform-observation",
        "native-platform-observation",
    )?;
    let environment = w.capture(
        &root,
        relative(&native.environment_observation)?,
        "environment-observation",
        "native-environment-observation",
    )?;
    let environment_bytes = root.capture(
        relative(&native.environment_observation)?,
        limits.control_bytes,
    )?;
    if decode::<Value>(&environment_bytes, &limits)?
        != observed_environment(&native.environment_keys)?
    {
        return Err(Error::invalid(
            "format_environment",
            "actual selected preparation environment differs from parent observation",
        ));
    }
    let toolchain_observation_bytes = root.capture(
        relative(&native.toolchain.observation)?,
        limits.control_bytes,
    )?;
    let toolchain_text = std::str::from_utf8(&toolchain_observation_bytes)
        .map_err(|e| Error::invalid("format_toolchain", e.to_string()))?;
    if !toolchain_text
        .lines()
        .any(|line| line == format!("release: {}", native.toolchain.version))
        || !toolchain_text
            .lines()
            .any(|line| line == format!("host: {}", native.target))
    {
        return Err(Error::invalid(
            "format_toolchain",
            "supplied rustc -vV observation must bind exact release and host target",
        ));
    }
    let toolchain_observation = w.add(
        "toolchain-observation",
        "native-toolchain-observation",
        "text/plain",
        private_profile()?,
        &toolchain_observation_bytes,
    )?;
    let mut members = Vec::new();
    let mut seen = BTreeSet::new();
    for (i, member) in std::iter::once(&native.toolchain.member)
        .chain(&native.runtime_members)
        .enumerate()
    {
        if !seen.insert(&member.path) {
            return Err(Error::invalid(
                "format_runtime",
                "runtime member paths must be distinct, including toolchain",
            ));
        }
        let (member_root, name) = observe_member(member, &limits)?;
        let artifact = w.capture(
            &member_root,
            &name,
            &format!("registered-runtime-{i}"),
            "registered-native-member",
        )?;
        members.push(json!({"registration":member,"artifact":artifact}));
    }
    let runtime_bytes = encode(
        &json!({"format":"regen.example.format-runtime/1","consumer":consumer,"registered_members":members,"platform_observation":platform_observation,"toolchain_observation":toolchain_observation,"environment_observation":environment,"native_bindings":native_binding,"isolation":"trusted_in_process","actual":"input_isolation_not_enforced","limitations":native.limitations,"capture_limitation":build::host::CAPTURE_LIMITATION,"loaded_byte_custody":"not_independently_qualified"}),
        limits.control_bytes,
    )?;
    let runtime = w.add(
        "execution-runtime",
        "execution-runtime-closure",
        "application/json",
        private_profile()?,
        &runtime_bytes,
    )?;
    let toolchain = BindingStorage::new(
        &native.toolchain.id,
        &native.toolchain.version,
        &native.toolchain.member.sha256,
    )?;
    let platform=w.add("platform","platform","application/json",plan::common()?,&encode(&json!({"os":native.os,"architecture":native.architecture,"target":native.target,"toolchain":toolchain,"runtime_closure":{"sha256":sha256(&runtime_bytes),"bytes":runtime_bytes.len()},"environment_sha256":environment.digest(),"isolation":{"requested":"trusted_in_process","actual":"input_isolation_not_enforced","controls":[],"ambient_capabilities":["filesystem","environment","network","process"],"limitations":[BOUNDARY,native.limitations]}}),limits.control_bytes)?)?;
    let config = plan::binding(
        "urn:regen:formats:config:1",
        regen_formats::CONFIG_SCHEMA_BYTES,
    )?;
    let results = plan::binding(
        "urn:regen:formats:results:1",
        regen_formats::RESULT_SCHEMA_BYTES,
    )?;
    let (first_party_descriptor,challenge_descriptor,selections)=config.with_view(|config|results.with_view(|results|provider::with_descriptor(Profile::Json,observed.sha256(),config,results,&[],&[],|descriptor|->Result<_> {
        let first_bytes=build::descriptor_json(descriptor,limits.control_bytes)?;
        let challenge_bytes=adversary::descriptor_bytes(&first_bytes,&limits)?;
        let first=w.add("format-provider-descriptor","adapter-descriptor","application/json",plan::common()?,&first_bytes)?;
        let challenge=w.add("challenge-descriptor","adapter-descriptor","application/json",plan::common()?,&challenge_bytes)?;
        let first_impl=json!({"adapter_id":descriptor.id.0,"version":descriptor.version.0,"package_sha256":observed.sha256(),"descriptor_sha256":sha256(&first_bytes),"runtime_closure":{"sha256":sha256(&runtime_bytes),"bytes":runtime_bytes.len()}});
        let mut challenge_impl=first_impl.clone();challenge_impl["adapter_id"]=json!("regen-example-format-loss-challenge");challenge_impl["descriptor_sha256"]=json!(sha256(&challenge_bytes));
        let subjects=w.add("exact-subject-inventory","preexecution-subject-inventory","application/json",private_profile()?,&encode(&json!({"consumer":consumer,"source_selection":source_list,"implementation_sources":source_artifacts,"original_manifest":named_cases,"original_ledger":ledger_artifact,"original_sources":requirements,"selected_limits":limits_artifact,"native_bindings":native_binding,"runtime":runtime,"platform":platform,"first_party":first,"deliberate_challenge":challenge,"activities_schema_sha256":sha256(CASE_ACTIVITIES_SCHEMA_BYTES),"boundary":BOUNDARY}),limits.control_bytes)?)?;
        w.add("activities-schema","host-activity-schema","application/json",case_activities_profile()?,CASE_ACTIVITIES_SCHEMA_BYTES)?;
        let identities=plan::Identities{first_party:&first_impl,challenge:&challenge_impl,platform:&platform,subjects:&subjects};
        let mut selections=Vec::new();
        for id in ["TA01","TA02","TA03"] {
            let original=ledger.cases.iter().find(|c|c.case_id==id).ok_or_else(||Error::missing("ledger case"))?;
            let mut activities=Vec::new();let mut experiments=Vec::new();
            for case in catalog.iter().filter(|c|c.named==id) {let (experiment,activity)=plan::make(&mut w,case,&identities)?;experiments.push(experiment);activities.push(activity);}
            let specification=w.add(&format!("{id}-spec"),"case-activities-specification","application/json",case_activities_profile()?,&encode(&json!({"format":"regen.case-activities/2","case_manifest":named_cases,"case_sha256":original.canonical_object.sha256,"activities":activities}),limits.control_bytes)?)?;
            selections.push(Selection{case_id:id.into(),case_sha256:original.canonical_object.sha256.clone(),specification,experiments});
        }
        Ok((first,challenge,(subjects,selections)))
    })?))?;
    let (subjects, selections) = selections;
    let package = Package {
        format: "regen.example.format-package/1".into(),
        limits,
        cases: named_cases,
        consumer,
        first_party_descriptor,
        challenge_descriptor,
        runtime,
        platform,
        native_bindings: native_binding,
        subjects,
        selections,
        entries: std::mem::take(&mut w.entries),
        boundary: BOUNDARY.into(),
    };
    let package_bytes = w.control("package.json", &package)?;
    w.control("review-package.json",&json!({"format":"regen.example.format-review-package/1","package":{"path":"package.json","bytes":package_bytes.len(),"sha256":sha256(&package_bytes)},"review_state":"not_reviewed","provider_calls":0,"original_named_cases":35,"original_subordinate_activities":384,"selected_subordinate_activities":26,"selected":[{"case_id":"TA01","required":22},{"case_id":"TA02","required":2},{"case_id":"TA03","required":2}],"unselected_required_subordinate_activities":358,"unselected_named_cases":32,"boundary":BOUNDARY,"omission_boundary":"Actual empty primary bytes, not null, false, zero, [] or {}. Strict output validation rejects; semantic/byte round-trip are not fabricated after rejection.","TA03_fixture_boundary":"The JSON serializer intentionally preserves number spelling. The frozen 1.0 to 1 challenge therefore uses the disclosed deliberate normalization F, not a falsely claimed built-in numeric normalizer; I and both exact relations are real first-party operations.","required_review":"Parent independently reviews exact manifest, original whole clauses, all activity IDs/expectations/inventories/literal oracles, explicit native bindings/source/toolchain/runtime identities and every payload before provider execution. No review or admission is authored here."}))?;
    drop(directory);
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AdmissionRecord {
    case_id: String,
    case_sha256: String,
    specification_sha256: String,
    activity_ids: Vec<String>,
    review_path: String,
    review_sha256: String,
    review_bytes: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ParentReview {
    package_sha256: String,
    reviewer: String,
    decision: String,
    limitations: String,
    admissions: Vec<AdmissionRecord>,
}
struct RetainedReview {
    case_id: String,
    artifact: ArtifactStorage,
    data: Vec<u8>,
}
struct OutputReader<'a>(&'a AcceptedArtifact);
impl ArtifactReader for OutputReader<'_> {
    fn read_at(
        &self,
        a: &ArtifactRef<'_>,
        offset: u64,
        buffer: &mut [u8],
    ) -> std::result::Result<usize, ReadError> {
        if self.0.metadata.matches(a) {
            self.0.read_at(offset, buffer)
        } else {
            Err(ReadError::UnknownHandle)
        }
    }
}
/// Only small control/input/report payloads enter the shared in-memory capture owner.
/// Large unchanged sources/binaries are opened once and streamed once on first delivery.
/// Output creation is lazy: the owning population API finishes its FULL admission
/// prepass before either destination callback can create an output directory.
struct Destination<'a> {
    root: &'a HostRoot,
    path: PathBuf,
    relative: &'a str,
    limits: &'a Limits,
    ledger: ByteLedger,
    lease: ByteLease,
    directory: Option<PayloadStore>,
    evidence: Option<File>,
    rows: Option<File>,
    payloads: BTreeMap<(String, u64), String>,
}
impl Destination<'_> {
    fn initialize(&mut self) -> Result<()> {
        if self.directory.is_some() {
            return Ok(());
        }
        self.directory = Some(self.root.payload_store_shared(
            self.relative,
            self.limits,
            self.ledger.clone(),
        )?);
        self.evidence = Some(new_file(&self.path.join("evidence.jsonl"))?);
        self.rows = Some(new_file(&self.path.join("cases.jsonl"))?);
        Ok(())
    }
    fn save(&mut self, case: &str, a: &ArtifactStorage, reader: &dyn ArtifactReader) -> Result<()> {
        self.initialize()?;
        let key = (a.digest().to_owned(), a.len());
        let path = if let Some(path) = self.payloads.get(&key) {
            path.clone()
        } else {
            if (self.payloads.len() as u64 + 1).saturating_mul(4096) > self.limits.memory_bytes / 8
            {
                return Err(Error::limit("format destination payload index"));
            }
            self.lease.grow(a.len())?;
            let path = format!("payload-{:06}.bin", self.payloads.len());
            copy(
                reader,
                a,
                &mut new_file(&self.path.join(&path))?,
                &NeverCancel,
            )?;
            self.payloads.insert(key, path.clone());
            path
        };
        let data = encode(
            &json!({"case_id":case,"artifact":a,"path":path}),
            self.limits.control_bytes,
        )?;
        self.lease.grow(data.len() as u64 + 1)?;
        let file = self
            .evidence
            .as_mut()
            .ok_or_else(|| Error::missing("evidence destination"))?;
        file.write_all(&data).map_err(io)?;
        file.write_all(b"\n").map_err(io)?;
        file.flush().map_err(io)
    }
    fn row(&mut self, row: &CaseObservation) -> Result<()> {
        self.initialize()?;
        let data = encode(row, self.limits.control_bytes)?;
        self.lease.grow(data.len() as u64 + 1)?;
        let file = self
            .rows
            .as_mut()
            .ok_or_else(|| Error::missing("case destination"))?;
        file.write_all(&data).map_err(io)?;
        file.write_all(b"\n").map_err(io)?;
        file.flush().map_err(io)
    }
    fn terminal(&mut self, name: &str, value: &impl Serialize) -> Result<()> {
        let data = encode(value, self.limits.control_bytes)?;
        self.lease.grow(data.len() as u64 + 1)?;
        let mut file = new_file(&self.path.join(name))?;
        file.write_all(&data).map_err(io)?;
        file.write_all(b"\n").map_err(io)?;
        file.flush().map_err(io)
    }
}
// Keep borrowed wire plans alive on this bounded stack, without leaking, cloning
// source payloads, self-referential storage, or a second plan decoder/evaluator.
fn with_plans<T>(
    documents: &[regen_formats::json::Document<'_>],
    earlier: &[&BuildPlan<'_>],
    callback: &mut dyn FnMut(&[&BuildPlan<'_>]) -> Result<T>,
) -> Result<T> {
    if documents.is_empty() {
        return callback(earlier);
    }
    build::wire::with_plan(&documents[0], |plan| {
        let mut selected = Vec::with_capacity(earlier.len() + 1);
        selected.extend_from_slice(earlier);
        selected.push(plan);
        with_plans(&documents[1..], &selected, callback)
    })
}

pub fn run(args: &[String]) -> Result<()> {
    let root_path = fs::canonicalize(&args[0]).map_err(io)?;
    let root = HostRoot::authorize(&root_path)?;
    let package_path = relative(&args[1])?;
    let package_bytes = root.capture(
        &child(package_path, "package.json")?,
        Limits::bounded().control_bytes,
    )?;
    let package: Package = decode(&package_bytes, &Limits::bounded())?;
    let limits = &package.limits;
    limits.validate()?;
    if package.format != "regen.example.format-package/1"
        || package.boundary != BOUNDARY
        || package.entries.len() as u64 > limits.artifacts
    {
        return Err(Error::invalid(
            "format_package",
            "unknown/oversized package",
        ));
    }
    let observed = verify_running(&package.consumer, limits)?;
    let review_bytes = root.capture(relative(&args[2])?, limits.control_bytes)?;
    let review: ParentReview = decode(&review_bytes, limits)?;
    if review.package_sha256 != sha256(&package_bytes)
        || review.reviewer.trim().is_empty()
        || review.limitations.trim().is_empty()
        || ![
            "proceed_with_held_observations",
            "proceed_with_reviewed_expansions",
        ]
        .contains(&review.decision.as_str())
        || (review.decision == "proceed_with_held_observations" && !review.admissions.is_empty())
        || (review.decision == "proceed_with_reviewed_expansions" && review.admissions.is_empty())
    {
        return Err(Error::invalid(
            "format_review",
            "parent review does not bind this exact package and explicit admission decision",
        ));
    }
    let mut paths = BTreeMap::new();
    let mut locators = BTreeSet::new();
    let mut total = 0u64;
    for entry in &package.entries {
        entry.artifact.validate()?;
        if paths
            .insert(
                entry.artifact.id().to_owned(),
                child(package_path, &entry.path)?,
            )
            .is_some()
            || !locators.insert(&entry.path)
        {
            return Err(Error::invalid(
                "format_package",
                "duplicate package artifact/locator",
            ));
        }
        total = total
            .checked_add(entry.artifact.len())
            .filter(|n| *n <= limits.spool_bytes)
            .ok_or_else(|| Error::limit("format package bytes"))?;
    }
    let refs: Vec<_> = package.entries.iter().map(|e| &e.artifact).collect();
    with_artifact_views(&refs, |refs| {
        // Held, verified ingress before any output creation or candidate invocation.
        let opened = root.open_artifacts(&refs.iter().collect::<Vec<_>>(), &paths, limits)?;
        let native_data = bytes(
            &opened,
            &package.native_bindings,
            limits.control_bytes,
            &NeverCancel,
        )?;
        let native: NativeBindings = decode(&native_data, limits)?;
        if native.os != std::env::consts::OS || native.architecture != std::env::consts::ARCH {
            return Err(Error::invalid(
                "format_platform",
                "current native platform differs",
            ));
        }
        for member in std::iter::once(&native.toolchain.member).chain(&native.runtime_members) {
            observe_member(member, limits)?;
        }
        let runtime_bytes = bytes(
            &opened,
            &package.runtime,
            limits.control_bytes,
            &NeverCancel,
        )?;
        let platform_bytes = bytes(
            &opened,
            &package.platform,
            limits.control_bytes,
            &NeverCancel,
        )?;
        let platform_value: Value = decode(&platform_bytes, limits)?;
        let toolchain = BindingStorage::new(
            &native.toolchain.id,
            &native.toolchain.version,
            &native.toolchain.member.sha256,
        )?;
        if platform_value["runtime_closure"]
            != json!({"sha256":sha256(&runtime_bytes),"bytes":runtime_bytes.len()})
            || platform_value["toolchain"] != json!(toolchain)
            || platform_value["os"] != native.os
            || platform_value["architecture"] != native.architecture
            || platform_value["target"] != native.target
        {
            return Err(Error::invalid(
                "format_platform",
                "prebound platform/runtime/toolchain differ",
            ));
        }
        let environment = platform_value["environment_sha256"]
            .as_str()
            .ok_or_else(|| Error::missing("environment observation digest"))?;
        let environment_entry = package
            .entries
            .iter()
            .find(|e| e.artifact.id() == "environment-observation")
            .ok_or_else(|| Error::missing("selected environment observation"))?;
        if environment != environment_entry.artifact.digest()
            || decode::<Value>(
                &bytes(
                    &opened,
                    &environment_entry.artifact,
                    limits.control_bytes,
                    &NeverCancel,
                )?,
                limits,
            )? != observed_environment(&native.environment_keys)?
        {
            return Err(Error::invalid(
                "format_environment",
                "actual selected execution environment differs from prepared observation",
            ));
        }
        let first_bytes = bytes(
            &opened,
            &package.first_party_descriptor,
            limits.control_bytes,
            &NeverCancel,
        )?;
        let challenge_bytes = bytes(
            &opened,
            &package.challenge_descriptor,
            limits.control_bytes,
            &NeverCancel,
        )?;
        let challenge_descriptor =
            build::executable::DescriptorStorage::from_json(&challenge_bytes, limits)?;
        let mut admission_ids = BTreeSet::new();
        let mut retained_reviews = Vec::new();
        for admitted in &review.admissions {
            if !admission_ids.insert(admitted.case_id.as_str()) {
                return Err(Error::invalid(
                    "format_review",
                    "duplicate reviewed named case",
                ));
            }
            let selection = package
                .selections
                .iter()
                .find(|s| s.case_id == admitted.case_id)
                .ok_or_else(|| {
                    Error::invalid("format_review", "review names an unselected expansion")
                })?;
            let activity_ids: Vec<_> = selection
                .experiments
                .iter()
                .map(|e| e.activity_id.clone())
                .collect();
            if admitted.case_sha256 != selection.case_sha256
                || admitted.specification_sha256 != selection.specification.digest()
                || admitted.activity_ids != activity_ids
            {
                return Err(Error::invalid(
                    "format_review",
                    "parent full-expansion admission rebinds original case/spec/ordered activity IDs",
                ));
            }
            let data = root.capture(relative(&admitted.review_path)?, limits.control_bytes)?;
            if data.len() as u64 != admitted.review_bytes || sha256(&data) != admitted.review_sha256
            {
                return Err(Error::invalid(
                    "format_review",
                    "independent exact review bytes differ",
                ));
            }
            retained_reviews.push(RetainedReview {
                case_id: admitted.case_id.clone(),
                artifact: ArtifactStorage::capture(
                    &format!("{}-independent-review", admitted.case_id),
                    "external-expansion-review",
                    "application/json",
                    private_profile()?,
                    &data,
                )?,
                data,
            });
        }
        let selected_cases: Vec<_> = package
            .selections
            .iter()
            .map(|s| s.case_id.as_str())
            .collect();
        let selected_ids: Vec<_> = package
            .selections
            .iter()
            .flat_map(|s| s.experiments.iter().map(|e| e.activity_id.as_str()))
            .collect();
        let catalog = cases::selected();
        let expected_ids: Vec<_> = catalog.iter().map(|c| c.id.as_str()).collect();
        if selected_cases != ["TA01", "TA02", "TA03"] || selected_ids != expected_ids {
            return Err(Error::invalid(
                "format_population",
                "package drops/reorders mandatory selected activities",
            ));
        }
        let experiments: Vec<_> = package
            .selections
            .iter()
            .flat_map(|s| &s.experiments)
            .collect();
        let mut manifests = Vec::with_capacity(experiments.len());
        let mut manifest_storage = 0u64;
        for e in &experiments {
            manifest_storage = manifest_storage
                .checked_add(e.plan.len().saturating_mul(16).saturating_add(4096))
                .filter(|n| *n <= limits.memory_bytes / 8)
                .ok_or_else(|| Error::limit("format retained wire plans and decoded metadata"))?;
            manifests.push(bytes(&opened, &e.plan, limits.control_bytes, &NeverCancel)?);
        }
        let documents: Vec<_> = manifests
            .iter()
            .map(|m| regen_formats::json::Document::parse(m, limits))
            .collect::<Result<_>>()?;
        let config = plan::binding(
            "urn:regen:formats:config:1",
            regen_formats::CONFIG_SCHEMA_BYTES,
        )?;
        let results = plan::binding(
            "urn:regen:formats:results:1",
            regen_formats::RESULT_SCHEMA_BYTES,
        )?;
        config.with_view(|config|results.with_view(|results|provider::with_descriptor(Profile::Json,observed.sha256(),config,results,&[],&[],|descriptor|->Result<()> {
            if build::descriptor_json(descriptor,limits.control_bytes)?!=first_bytes||adversary::descriptor_bytes(&first_bytes,limits)?!=challenge_bytes {return Err(Error::invalid("format_provider_identity","prepared descriptor differs from actual compiled composition"));}
            let first_party=FormatProvider::new(descriptor,Profile::Json)?;
            let first_identity=build::ExecutionIdentity {adapter_id:descriptor.id.0,version:descriptor.version.0,package:&observed,descriptor:&first_bytes,runtime_closure:&runtime_bytes};
            challenge_descriptor.with_view(|challenge_descriptor| {
                let challenge=adversary::Producer{descriptor:challenge_descriptor};
                let challenge_identity=build::ExecutionIdentity {adapter_id:challenge_descriptor.id.0,version:challenge_descriptor.version.0,package:&observed,descriptor:&challenge_bytes,runtime_closure:&runtime_bytes};
                let ledger=ByteLedger::new(limits.spool_bytes);
                let store=PayloadStore::memory_shared(limits,ledger.clone());
                let mut registries=Vec::with_capacity(experiments.len());
                for e in &experiments {
                    let mut registry=ProviderRegistry::default();registry.set_payload_store(store.clone());
                    registry.register(None,&first_party,&first_identity,limits)?;
                    registry.register(None,&challenge,&challenge_identity,limits)?;
                    registry.bind_policy_bytes("forward",&bytes(&opened,&e.policy,limits.control_bytes,&NeverCancel)?,limits)?;
                    registries.push(registry);
                }
                let package_binding=ArtifactStorage::capture("prepared-package","preexecution-package","application/json",private_profile()?,&package_bytes)?;
                let review_binding=ArtifactStorage::capture("parent-review-record","external-review-record","application/json",private_profile()?,&review_bytes)?;
                let mut external_reader=BorrowedReader::default();
                external_reader.insert(&package_binding,&package_bytes)?;external_reader.insert(&review_binding,&review_bytes)?;
                for r in &retained_reviews {external_reader.insert(&r.artifact,&r.data)?;}
                let output_path=relative(&args[3])?;
                let destination=RefCell::new(Destination{root:&root,path:root_path.join(output_path),relative:output_path,limits,ledger:ledger.clone(),lease:ledger.reserve(0)?,directory:None,evidence:None,rows:None,payloads:BTreeMap::new()});
                let mut preexecution_done=false;
                let mut preexecution=||->Result<()> {
                    if preexecution_done {return Ok(());}
                    let mut destination=destination.borrow_mut();
                    destination.save("preexecution",&package_binding,&external_reader)?;
                    destination.save("preexecution",&review_binding,&external_reader)?;
                    for r in &retained_reviews {destination.save("preexecution",&r.artifact,&external_reader)?;}
                    for entry in &package.entries {destination.save("preexecution",&entry.artifact,&opened)?;}
                    preexecution_done=true;Ok(())
                };
                // Both delivery channels drain pre-execution custody first, including
                // original35 rows preceding the first selected named case.
                let preexecution=RefCell::new(&mut preexecution);
                let mut evidence=|id:&str,a:AcceptedArtifact|->Result<()> {
                    (*preexecution.borrow_mut())()?;
                    a.verify(&NeverCancel)?;
                    destination.borrow_mut().save(id,&a.metadata,&OutputReader(&a))
                };
                let mut observe=|row:CaseObservation|->Result<()> {
                    (*preexecution.borrow_mut())()?;
                    destination.borrow_mut().row(&row)
                };
                toolchain.with_view(|toolchain| {
                    let digest=sha256(&runtime_bytes);
                    let closure=ByteBinding{sha256:&Digest(&digest),bytes:runtime_bytes.len() as u64};
                    let platform=ExperimentPlatform{os:&native.os,architecture:&native.architecture,target:&native.target,toolchain,runtime_closure:&closure,environment_sha256:environment};
                    let specifications:Vec<_>=package.selections.iter().map(|s|&s.specification).collect();
                    let review_refs:Vec<_>=retained_reviews.iter().map(|r|&r.artifact).collect();
                    with_artifact_views(&specifications,|specifications|with_artifact_views(&review_refs,|review_views|package.cases.with_view(|cases| {
                        with_plans(&documents,&[],&mut |plans| {
                            let mut offset=0;
                            let grouped:Vec<Vec<_>>=package.selections.iter().map(|selection| {
                                selection.experiments.iter().map(|e| {
                                    let index=offset;offset+=1;
                                    CaseExperiment{case_id:&e.activity_id,plan:plans[index],manifest_bytes:&manifests[index],request_id:&e.request_id,reader:&opened,registry:&registries[index],platform:&platform}
                                }).collect()
                            }).collect();
                            let admissions:Vec<_>=package.selections.iter().enumerate().map(|(i,s)|retained_reviews.iter().position(|r|r.case_id==s.case_id).map(|r|ActivityAdmission {case_manifest:cases,case_sha256:&s.case_sha256,specification:&specifications[i],review:&review_views[r]})).collect();
                            // Review is a separately held input, never a plan resource or inverse input.
                            struct Readers<'a> {package:&'a dyn ArtifactReader,reviews:&'a dyn ArtifactReader}
                            impl ArtifactReader for Readers<'_> {
                                fn read_at(&self,a:&ArtifactRef<'_>,o:u64,b:&mut [u8])->std::result::Result<usize,ReadError> {
                                    match self.package.read_at(a,o,b) {Err(ReadError::UnknownHandle)=>self.reviews.read_at(a,o,b),value=>value}
                                }
                            }
                            let reader=Readers{package:&opened,reviews:&external_reader};
                            let selections:Vec<_>=package.selections.iter().enumerate().map(|(i,s)|CaseActivities{case_id:&s.case_id,specification:&specifications[i],reader:&reader,admission:admissions[i].as_ref(),experiments:&grouped[i],native:&[]}).collect();
                            let result=execute_case_manifest_with_activities(cases,&opened,&[],&selections,limits,&NeverCancel,CaseOutput{store:&store,evidence:&mut evidence,observe:&mut observe});
                            match result {
                                Ok(execution)=>destination.borrow_mut().terminal("summary.json",&execution.summary),
                                Err(error)=>{
                                    if destination.borrow().directory.is_some() {
                                        let secondary=destination.borrow_mut().terminal("failure.json",&json!({"disposition":error.disposition,"phase":error.phase,"code":error.code,"message":error.message,"original_required":35,"original_subordinate_required":384,"selected_required":26,"scope":"actual retained prefix only; no completed execution digest or narrowed denominator"}));
                                        if let Err(secondary)=secondary {eprintln!("secondary diagnostic persistence failed: {:?}/{}",secondary.disposition,secondary.code);}
                                    }
                                    Err(error)
                                }
                            }
                        })
                    })))
                })
            })
        })?))
    })
}
