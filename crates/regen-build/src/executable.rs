// SPDX-License-Identifier: Apache-2.0
//! Explicit local trusted executable composition through the ordinary registry.
//! No discovery, installer, shell, PATH lookup, retry, or metadata execution.
#[cfg(feature = "json")]
mod composition;
mod descriptor;
mod diagnostic;
mod mapping;
mod measurement;
pub(crate) use measurement::TRANSPORT_OBSERVATION_V2_SCHEMA_BYTES;
pub use measurement::{
    FrameRejection, FrameRejectionCheck, FrameRejectionStage, TRANSPORT_OBSERVATION_SCHEMA_BYTES,
    TransportObservation,
};
mod worker;
#[cfg(feature = "json")]
pub use composition::with_registry;
pub use worker::{RawCustodyObservation, RawInvocation, RawProcessObservation, RawProcessResult};
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
mod linux;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod macos;
#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
mod windows;
#[cfg(all(
    test,
    any(
        all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        ),
        all(target_os = "macos", target_arch = "aarch64")
    )
))]
#[test]
fn an_empty_worker_pipe_is_nonblocking() -> std::io::Result<()> {
    #[cfg(target_os = "linux")]
    use linux::nonblocking;
    #[cfg(target_os = "macos")]
    use macos::nonblocking;
    use std::io::Read;
    let (mut reader, _writer) = std::io::pipe()?;
    nonblocking(&reader).map_err(|e| std::io::Error::other(e.message))?;
    assert_eq!(
        reader.read(&mut [0]).unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    Ok(())
}
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub const TARGET: &str = "linux-x86_64";
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
pub const TARGET: &str = "linux-aarch64";
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
pub const ISOLATION: &str = "linux-process-group-trusted/1";
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub const TARGET: &str = "macos-arm64";
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub const ISOLATION: &str = "macos-seatbelt/5";
#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
pub const TARGET: &str = "windows-x86_64";
#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
pub const ISOLATION: &str = "windows-job-trusted/1";
#[cfg(not(any(
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    all(target_os = "macos", target_arch = "aarch64"),
    all(target_os = "windows", target_arch = "x86_64")
)))]
pub const TARGET: &str = "unavailable";
#[cfg(not(any(
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    all(target_os = "macos", target_arch = "aarch64"),
    all(target_os = "windows", target_arch = "x86_64")
)))]
pub const ISOLATION: &str = "unavailable";
pub const ISOLATION_ENFORCED: bool = cfg!(all(target_os = "macos", target_arch = "aarch64"));
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
pub const NATIVE_MEMORY_CONTROL: &str = "linux-rlimit-as-and-private-data/1";
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub const NATIVE_MEMORY_CONTROL: &str = "macos-rlimit-as/2";
#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
pub const NATIVE_MEMORY_CONTROL: &str = "windows-job-committed/1";
#[cfg(not(any(
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    all(target_os = "macos", target_arch = "aarch64"),
    all(target_os = "windows", target_arch = "x86_64")
)))]
pub const NATIVE_MEMORY_CONTROL: &str = "unavailable";

/// Exact admitted registration schema; owning decoding additionally checks
/// decimal tokens, byte/storage bounds, physical paths and selected Limits.
pub const REGISTRATION_SCHEMA_BYTES: &[u8] =
    include_bytes!("executable/local-executable.schema.json");
#[cfg(any(
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    all(target_os = "macos", target_arch = "aarch64"),
    all(target_os = "windows", target_arch = "x86_64")
))]
mod transport;
use crate::control::parse;
pub use descriptor::DescriptorStorage;
use regen_core::{
    CommonContract, Error, InvocationContext, OperationProvider, OutputSink, Result, StreamHasher,
    contracts::{
        AdapterDescriptor, Disposition, ExpectedOutput, Invocation, InvocationContractMajor,
        Limits, Operation, OperationDescriptor,
    },
    sha256,
};
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    collections::BTreeSet,
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::Path,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeMember {
    pub path: String,
    pub kind: RuntimeKind,
    pub bytes: u64,
    pub sha256: String,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeKind {
    Executable,
    Interpreter,
    Script,
    Runtime,
    Import,
    Asset,
}
// The macOS 27 arm64 launcher mapped 466.14 GiB, including 385 GiB
// of kernel reservations. The registration bounds all other mappings.
const MACOS_MAX_ADDRESS_SPACE: u64 = 84 << 30;

/// Local authorization record. Runtime identity serializes fixed launch fields
/// and ordered members. Package identity is the actual executable bytes, so a
/// descriptor asset can belong to the closure without a circular package hash.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Registration {
    pub format: String,
    pub adapter_id: String,
    pub executable: String,
    pub argv: Vec<String>,
    pub descriptor_sha256: String,
    pub target: String,
    pub isolation: String,
    /// Address-space budget; excludes only the 385 GiB of fixed kernel
    /// reservations on macOS ARM64. Explicitly null on Windows.
    #[serde(deserialize_with = "required_address_space")]
    pub address_space_bytes: Option<u64>,
    pub members: Vec<RuntimeMember>,
}
// A plain serde Option accepts a missing key. The owning field decoder makes
// the nullable key required, including for direct serde consumers.
fn required_address_space<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<u64>, D::Error> {
    Option::<u64>::deserialize(deserializer)
}
impl Registration {
    pub fn from_json(bytes: &[u8], limits: &Limits) -> Result<Self> {
        let registration = Self::decode(bytes, limits)?;
        registration.validate_memory(limits)?;
        Ok(registration)
    }

    fn decode(bytes: &[u8], limits: &Limits) -> Result<Self> {
        parse(bytes, limits)?;
        let r: Self = serde_json::from_slice(bytes)
            .map_err(|e| Error::invalid("registration", e.to_string()))?;
        r.validate_closure(limits)?;
        Ok(r)
    }
    fn validate(&self, limits: &Limits) -> Result<()> {
        self.validate_closure(limits)?;
        self.validate_memory(limits)
    }

    fn validate_memory(&self, limits: &Limits) -> Result<()> {
        if self
            .address_space_bytes
            .is_some_and(|bytes| bytes < limits.memory_bytes)
        {
            return Err(Self::invalid_memory_envelope());
        }
        Ok(())
    }

    fn invalid_memory_envelope() -> Error {
        Error::invalid(
            "native_memory_envelope",
            "set address_space_bytes to cover selected memory, up to 8 GiB on Linux or 84 GiB on macOS ARM64; Windows requires null",
        )
    }

    fn validate_closure(&self, limits: &Limits) -> Result<()> {
        limits.validate()?;
        let r = self;
        if r.format != "regen.local-executable/2"
            || !regen_core::valid_id(&r.adapter_id)
            || !regen_core::valid_digest(&r.descriptor_sha256)
            || r.argv.len() > 64
            || r.executable.is_empty()
            || r.executable.len() > 4096
            || r.executable.contains('\0')
            || r.members.is_empty()
            || r.members.len() as u64 > limits.resources
            || r.members.len() > 1024
            || r.argv.iter().any(|a| a.len() > 4096 || a.contains('\0'))
        {
            return Err(Error::invalid(
                "registration",
                "invalid explicit local executable registration",
            ));
        }
        if r.target != TARGET || r.isolation != ISOLATION || TARGET == "unavailable" {
            return Err(Error::new(
                Disposition::Unsupported,
                "isolation_unavailable",
                "selected native target/isolation profile is unavailable; no downgrade",
            ));
        }
        if !matches!(
            (r.target.as_str(), r.address_space_bytes),
            ("linux-x86_64" | "linux-aarch64", Some(1..=8_589_934_592))
                | ("macos-arm64", Some(1..=MACOS_MAX_ADDRESS_SPACE))
                | ("windows-x86_64", None)
        ) {
            return Err(Self::invalid_memory_envelope());
        }
        let mut paths = BTreeSet::new();
        for m in &r.members {
            if !Path::new(&m.path).is_absolute()
                || m.path.len() > 4096
                || m.path.contains('\0')
                || !paths.insert(&m.path)
                || !regen_core::valid_digest(&m.sha256)
                || m.bytes > limits.stream_bytes
                || m.bytes > 1_073_741_824
            {
                return Err(Error::invalid(
                    "runtime_closure",
                    "invalid/duplicate absolute runtime member",
                ));
            }
        }
        if !r.members.iter().any(|m| {
            m.path == r.executable
                && matches!(m.kind, RuntimeKind::Executable | RuntimeKind::Interpreter)
        }) {
            return Err(Error::invalid(
                "runtime_closure",
                "execution target is not a registered executable/interpreter member",
            ));
        }
        Ok(())
    }
    pub fn closure_bytes(&self, limits: &Limits) -> Result<Vec<u8>> {
        #[derive(Serialize)]
        struct Closure<'a> {
            format: &'static str,
            executable: &'a str,
            argv: &'a [String],
            target: &'a str,
            isolation: &'a str,
            address_space_bytes: Option<u64>,
            members: &'a [RuntimeMember],
        }
        crate::bounded_json(
            &Closure {
                format: "regen.execution-closure/2",
                executable: &self.executable,
                argv: &self.argv,
                target: &self.target,
                isolation: &self.isolation,
                address_space_bytes: self.address_space_bytes,
                members: &self.members,
            },
            limits.control_bytes,
        )
    }
    fn open_members(&self, limits: &Limits) -> Result<(Vec<File>, Vec<RuntimeMember>)> {
        open_runtime_members(self.members.iter(), limits, || Ok(()))
    }
}
// Same ordinary drive/UNC spellings as regen-dev's editor_path; canonical comes from the supplied path.
#[cfg(any(windows, test))]
fn windows_runtime_spelling(canonical: &str, supplied: &str) -> bool {
    if canonical == supplied {
        return true;
    }
    let Some(rest) = canonical.strip_prefix(r"\\?\") else {
        return false;
    };
    if let Some(share) = rest.strip_prefix(r"UNC\") {
        return supplied.strip_prefix(r"\\") == Some(share);
    }
    matches!(rest.as_bytes(), [drive, b':', b'\\', ..] if drive.is_ascii_alphabetic())
        && supplied == rest
}

#[cfg(test)]
#[test]
fn windows_runtime_spelling_changes_only_the_namespace_prefix() {
    let canonical = r"\\?\C:\Long Name\file";
    for accepted in [canonical, r"C:\Long Name\file"] {
        assert!(windows_runtime_spelling(canonical, accepted));
    }
    for alias in [
        r"C:\LONGNA~1\file",
        r"C:\long name\file",
        r"C:\Long Name\.\file",
        r"C:/Long Name/file",
        r"C:\Long Name\file\",
        r"Long Name\file",
        r"c:\Long Name\file",
        r"\\?\c:\Long Name\file",
        r"\\.\C:\Long Name\file",
    ] {
        assert!(!windows_runtime_spelling(canonical, alias));
    }
    let unc = r"\\?\UNC\server\share\file";
    assert!(windows_runtime_spelling(unc, unc));
    assert!(windows_runtime_spelling(unc, r"\\server\share\file"));
    assert!(!windows_runtime_spelling(unc, r"\\Server\share\file"));
    assert!(!windows_runtime_spelling(
        r"\\?\Volume{a}\file",
        r"Volume{a}\file"
    ));
}

fn open_runtime_members<'a>(
    members: impl Iterator<Item = &'a RuntimeMember>,
    limits: &Limits,
    check: impl Fn() -> Result<()>,
) -> Result<(Vec<File>, Vec<RuntimeMember>)> {
    let mut files = Vec::new();
    let mut actual: Vec<RuntimeMember> = Vec::new();
    let mut seen = std::collections::BTreeMap::new();
    let mut buffer = [0u8; 65_536];
    let mut total = 0u64;
    for m in members {
        check()?;
        if let Some(&index) = seen.get(m.path.as_str()) {
            let previous: &RuntimeMember = &actual[index];
            if previous.kind != m.kind || previous.bytes != m.bytes || previous.sha256 != m.sha256 {
                return Err(Error::invalid(
                    "runtime_closure",
                    "conflicting shared runtime member",
                ));
            }
            continue;
        }
        if actual.len() as u64 >= limits.resources
            || m.bytes > limits.spool_bytes.saturating_sub(total)
        {
            return Err(Error::limit("runtime closure aggregate members/bytes"));
        }
        let path = Path::new(&m.path);
        let canonical = fs::canonicalize(path).map_err(local_io)?;
        #[cfg(windows)]
        let matches = canonical
            .to_str()
            .is_some_and(|name| windows_runtime_spelling(name, &m.path));
        #[cfg(not(windows))]
        let matches = canonical == path;
        if !matches || !fs::symlink_metadata(path).map_err(local_io)?.is_file() {
            return Err(Error::invalid(
                "runtime_closure",
                "use the canonical path of a regular file without links (on Windows, ordinary or extended-length spelling)",
            ));
        }
        let mut file = File::open(path).map_err(local_io)?;
        let before = file.metadata().map_err(local_io)?;
        if !before.is_file() || before.len() != m.bytes {
            return Err(Error::invalid(
                "runtime_changed",
                "runtime member length/kind changed; renew registration",
            ));
        }
        let mut hash = StreamHasher::new();
        let mut bytes = 0u64;
        loop {
            check()?;
            let n = file.read(&mut buffer).map_err(local_io)?;
            if n == 0 {
                break;
            }
            bytes = bytes
                .checked_add(n as u64)
                .ok_or_else(|| Error::limit("runtime member bytes"))?;
            if bytes > m.bytes {
                return Err(Error::invalid("runtime_changed", "runtime member grew"));
            }
            hash.update(&buffer[..n]);
        }
        let digest = hash.finish();
        let after = file.metadata().map_err(local_io)?;
        total = total
            .checked_add(bytes)
            .ok_or_else(|| Error::limit("runtime closure bytes"))?;
        if total > limits.spool_bytes {
            return Err(Error::limit("runtime closure aggregate bytes"));
        }
        if bytes != m.bytes
            || digest != m.sha256
            || before.modified().ok() != after.modified().ok()
            || before.len() != after.len()
        {
            return Err(Error::invalid(
                "runtime_changed",
                "runtime member changed; explicit renewed registration required",
            ));
        }
        check()?;
        seen.insert(m.path.as_str(), actual.len());
        actual.push(RuntimeMember {
            path: m.path.clone(),
            kind: m.kind,
            bytes,
            sha256: digest,
        });
        files.push(file);
    }
    Ok((files, actual))
}
fn local_io(e: std::io::Error) -> Error {
    Error::new(
        Disposition::DependencyIncomplete,
        "local_runtime",
        e.to_string(),
    )
}

#[derive(Debug, Serialize)]
pub struct ProcessObservation {
    pub registered_manifest_sha256: String,
    pub opened_members: Vec<RuntimeMember>,
    pub effective_limits: Limits,
    /// Exact invocation object digest, present only after the complete INVOKE
    /// frame was written. Launch/handshake failure has no actual wire identity.
    pub invocation_sha256: Option<String>,
    /// Selected reservation bound, not observed memory usage.
    pub address_space_bytes: Option<u64>,
    /// Native mechanism installed by a successful launch, not an RSS meter.
    pub native_memory_control: &'static str,
    pub input_bytes_sent: u64,
    pub provider_diagnostics: Vec<serde_json::Value>,
    pub failure_code: Option<&'static str>,
    pub failure_message: Option<String>,
    pub exit_code: Option<i32>,
    pub termination_signal_accepted: bool,
    pub root_reaped: bool,
    pub stdout_eof: bool,
    pub stderr_bytes: u64,
    /// Bounded, untrusted provider stderr, decoded lossily; serializers must
    /// escape it as data, never interpret it as protocol or trusted diagnosis.
    pub stderr_utf8_lossy: String,
    pub cancelled: bool,
    pub termination: String,
    pub isolation: &'static str,
    pub limitations: &'static str,
}
pub const LOAD_LIMITATION: &str = "Registered members are rehashed from opened regular files before launch; registered versus opened identities are separate observations, not proof of complete actual loaded bytes. Concurrent in-place writes and pre-exec/path/load replacement races remain; no hostile writer may access the runtime closure. Runtime directory names/stat metadata can be visible. Linux supervises a trusted process with a cleared environment, a dedicated process group, deadlines and bounded pipes. Filesystem, network and inherited descriptor access are unrestricted. Cleanup covers descendants that remain in the group. Linux uses the exact registered per-process RLIMIT_AS and selected Limits.memory_bytes as RLIMIT_DATA, a private writable data limit, not a total/shared/file-mapping/aggregate RSS bound. macOS ARM64 sets per-process RLIMIT_AS to address_space_bytes plus 385 GiB of fixed GPU and commpage reservations. The dyld shared region and allocator reservations count against the registered budget; no separate private-data cap. Seatbelt executes only registered executables and interpreters, maps those and runtime libraries as code, and permits reads of other registered members. The system loader and shared cache are trusted OS inputs outside the inventory. The loader can open the root directory itself, exposing its entry names, not recursive file access. It denies network access and fork. Kernel enforcement and dynamic-loader compatibility require actual native qualification. Windows requires null address space and retains Job committed-memory/user-CPU limits and descendant containment, but the trusted profile does NOT restrict ambient filesystem/network/import search and cannot qualify enforced pinned-load/input isolation. Selected memory metadata is not memory usage, RSS proof or proof of installation after a launch failure. Per-process CPU limits are not aggregate CPU. No clock/random determinism, semantic purity or whole-release qualification is inferred.";

pub struct ExecutableProvider<'a> {
    descriptor: &'a AdapterDescriptor<'a>,
    registration: Registration,
    manifest: &'a [u8],
    closure: Vec<u8>,
    package: crate::PackageIdentity,
    descriptor_bytes: &'a [u8],
    observation: RefCell<Option<ProcessObservation>>,
    transport_observation: RefCell<Option<TransportObservation>>,
}
impl std::fmt::Debug for ExecutableProvider<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExecutableProvider")
            .field("adapter", &self.descriptor.id)
            .finish_non_exhaustive()
    }
}
impl<'a> ExecutableProvider<'a> {
    pub fn new(
        descriptor: &'a AdapterDescriptor<'a>,
        registration_bytes: &'a [u8],
        descriptor_bytes: &'a [u8],
        limits: &Limits,
    ) -> Result<Self> {
        // The build's memory is not the child's memory. The transport checks
        // coverage against the selected operation's actual limits before launch.
        let registration = Registration::decode(registration_bytes, limits)?;
        let closure = registration.closure_bytes(limits)?;
        if !descriptor
            .targets
            .iter()
            .any(|t| t.0 == registration.target)
        {
            return Err(Error::new(
                Disposition::Unsupported,
                "adapter_target",
                "descriptor does not declare this registered native target",
            ));
        }
        let (files, _) = registration.open_members(limits)?;
        let index = registration
            .members
            .iter()
            .position(|m| m.path == registration.executable)
            .ok_or_else(|| Error::invalid("runtime_closure", "missing executable member"))?;
        let member = &registration.members[index];
        let mut file = &files[index];
        file.seek(SeekFrom::Start(0)).map_err(local_io)?;
        let package = crate::PackageIdentity::from_named_reader(
            &mut file,
            member.bytes,
            limits.stream_bytes,
            &regen_core::NeverCancel,
            Path::new(&member.path)
                .file_name()
                .and_then(|name| name.to_str())
                .filter(|name| !name.chars().any(char::is_control))
                .unwrap_or(&registration.adapter_id),
        )?;
        if package.len() != member.bytes || package.sha256() != member.sha256 {
            return Err(Error::invalid(
                "runtime_changed",
                "execution target changed before registration",
            ));
        }
        if registration.adapter_id != descriptor.id.0
            || registration.descriptor_sha256 != sha256(descriptor_bytes)
            || descriptor.package_sha256.0 != package.sha256()
            || crate::descriptor_json(descriptor, limits.control_bytes)? != descriptor_bytes
        {
            return Err(Error::invalid(
                "registration_binding",
                "registration, descriptor and package byte bindings differ",
            ));
        }
        Ok(Self {
            descriptor,
            registration,
            manifest: registration_bytes,
            closure,
            package,
            descriptor_bytes,
            observation: RefCell::new(None),
            transport_observation: RefCell::new(None),
        })
    }
    pub fn identity(&self) -> crate::ExecutionIdentity<'_> {
        crate::ExecutionIdentity {
            adapter_id: self.descriptor.id.0,
            version: self.descriptor.version.0,
            package: &self.package,
            descriptor: self.descriptor_bytes,
            runtime_closure: &self.closure,
        }
    }
    /// The exact decoded local authorization; reading it never launches a child.
    pub fn registration(&self) -> &Registration {
        &self.registration
    }
    /// Common contract declared by the registered executable, not the host.
    pub fn contract(&self) -> CommonContract {
        self.descriptor.contract_major.contract()
    }

    fn operation(&self, operation: Operation) -> Result<&OperationDescriptor<'_>> {
        self.descriptor
            .operations
            .iter()
            .copied()
            .find(|o| *o.operation == operation)
            .ok_or_else(|| {
                Error::new(
                    Disposition::Unsupported,
                    "operation",
                    "unregistered executable operation",
                )
            })
    }

    /// The count and byte envelope to use when partitioning work for this executable.
    ///
    /// # Errors
    /// Refuses unregistered operations and invalid effective limits.
    pub fn wire_limits(&self, operation: Operation, selected: &Limits) -> Result<Limits> {
        let limits = self.contract().clamp_limits(&crate::selected_limits(
            selected,
            self.operation(operation)?.limits,
        ));
        limits.validate()?;
        Ok(limits)
    }

    pub(crate) fn admit_count(
        &self,
        what: &str,
        observed: u64,
        allowed: u64,
        contract_maximum: u64,
    ) -> Result<()> {
        if observed <= allowed {
            return Ok(());
        }
        let contract = self.contract();
        let remedy = if contract == CommonContract::V1 && observed > contract_maximum {
            "reduce the invocation count or rebuild the executable against urn:regen:contract:common:2"
        } else {
            "reduce the invocation count to the admitted limit"
        };
        Err(Error::new(
            Disposition::LimitExceeded,
            "executable_wire_count",
            format!(
                "{} declares {}; {what}: observed {observed}, admitted {allowed}; {remedy}",
                self.descriptor.id.0,
                contract.id()
            ),
        ))
    }

    pub(crate) fn admit_invocation_counts(
        &self,
        inputs: usize,
        resources: usize,
        expected_outputs: &[&ExpectedOutput<'_>],
        limits: &Limits,
    ) -> Result<u64> {
        let maximum = self.contract().max_limits();
        self.admit_count(
            "invocation inputs",
            inputs as u64,
            limits.artifacts,
            maximum.artifacts,
        )?;
        self.admit_count(
            "invocation resources",
            resources as u64,
            limits.resources,
            maximum.resources,
        )?;
        self.admit_count(
            "expected output roles",
            expected_outputs.len() as u64,
            limits.outputs,
            maximum.outputs,
        )?;
        let mut required = 0u64;
        for expected in expected_outputs {
            self.admit_count(
                "maximum outputs declared for one role",
                expected.maximum,
                maximum.outputs,
                maximum.outputs,
            )?;
            required = required.saturating_add(expected.minimum);
        }
        self.admit_count(
            "required outputs",
            required,
            limits.outputs,
            maximum.outputs,
        )?;
        Ok(required)
    }

    pub(crate) fn wire_invocation(
        &self,
        invocation: &Invocation<'_>,
        limits: &Limits,
    ) -> Result<serde_json::Value> {
        let projected = Invocation {
            contract_major: InvocationContractMajor::new(self.contract()),
            limits,
            ..*invocation
        };
        crate::control::invocation_value(&projected)
    }

    /// Run one invocation, preserving the admission or transport error for the host.
    ///
    /// # Errors
    /// Refuses invalid admission metadata or failure to exchange or admit the provider frames.
    pub fn invoke_checked(
        &self,
        context: &InvocationContext<'_>,
        sink: &mut dyn OutputSink,
    ) -> Result<Disposition> {
        // An attempt refused before launch cannot expose prior native custody.
        self.clear_observations();
        #[cfg(any(
            all(
                target_os = "linux",
                any(target_arch = "x86_64", target_arch = "aarch64")
            ),
            all(target_os = "macos", target_arch = "aarch64"),
            all(target_os = "windows", target_arch = "x86_64")
        ))]
        {
            transport::invoke(self, context, sink)
        }
        #[cfg(not(any(
            all(
                target_os = "linux",
                any(target_arch = "x86_64", target_arch = "aarch64")
            ),
            all(target_os = "macos", target_arch = "aarch64"),
            all(target_os = "windows", target_arch = "x86_64")
        )))]
        {
            let _ = (context, sink);
            Ok(Disposition::Unsupported)
        }
    }
    pub fn observation(&self) -> std::cell::Ref<'_, Option<ProcessObservation>> {
        self.observation.borrow()
    }
    /// Same-attempt host-native frame admission evidence, including successful
    /// attempts with no rejection. No process/wire record is invented prelaunch.
    pub fn transport_observation(&self) -> std::cell::Ref<'_, Option<TransportObservation>> {
        self.transport_observation.borrow()
    }
    pub(crate) fn clear_observations(&self) {
        *self.observation.borrow_mut() = None;
        *self.transport_observation.borrow_mut() = None;
    }
}
impl OperationProvider for ExecutableProvider<'_> {
    fn descriptor(&self) -> &AdapterDescriptor<'_> {
        self.descriptor
    }
    fn invoke(&self, context: &InvocationContext<'_>, sink: &mut dyn OutputSink) -> Disposition {
        self.invoke_checked(context, sink)
            .unwrap_or_else(|error| error.disposition)
    }
}

/// Inert metadata only. An entry cannot create an ExecutableProvider or local
/// registration; even a publisher signature is not execution authorization.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogEntry {
    pub adapter_id: String,
    pub descriptor_sha256: String,
    pub package_sha256: String,
    pub publisher: String,
    pub signature: String,
    pub qualification: String,
}
impl std::fmt::Debug for CatalogEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CatalogEntry")
            .field("adapter_id", &self.adapter_id)
            .field("descriptor_sha256", &self.descriptor_sha256)
            .field("package_sha256", &self.package_sha256)
            .finish_non_exhaustive()
    }
}
pub fn catalog(bytes: &[u8], limits: &Limits) -> Result<Vec<CatalogEntry>> {
    let v = parse(bytes, limits)?;
    let entries: Vec<CatalogEntry> =
        serde_json::from_value(v).map_err(|e| Error::invalid("catalog", e.to_string()))?;
    if entries.len() as u64 > limits.resources {
        return Err(Error::limit("catalog entries"));
    }
    let mut ids = BTreeSet::new();
    for e in &entries {
        if !regen_core::valid_id(&e.adapter_id)
            || !ids.insert(&e.adapter_id)
            || !regen_core::valid_digest(&e.descriptor_sha256)
            || !regen_core::valid_digest(&e.package_sha256)
        {
            return Err(Error::invalid(
                "catalog",
                "invalid/duplicate catalog metadata",
            ));
        }
    }
    Ok(entries)
}
