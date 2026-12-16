// SPDX-License-Identifier: Apache-2.0
use regen_build::{PackageIdentity, host::HostRoot};
use regen_core::{
    Cancellation, NeverCancel,
    contracts::{Disposition, Limits},
};
use std::{
    cell::Cell,
    fs::{self, File, OpenOptions},
    io::{self, Cursor, Read, Write},
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

struct Check<F>(F);
impl<F: Fn() -> bool> Cancellation for Check<F> {
    fn is_cancelled(&self) -> bool {
        (self.0)()
    }
}

// A generated large stream, not a full-package allocation. Also force short reads.
struct Generated {
    remaining: u64,
    largest_request: usize,
    reads: u64,
}
impl Read for Generated {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.largest_request = self.largest_request.max(buffer.len());
        self.reads += 1;
        let count = self.remaining.min(buffer.len().min(997) as u64) as usize;
        buffer[..count].fill(0x81);
        self.remaining -= count as u64;
        Ok(count)
    }
}

#[test]
fn package_identity_streams_beyond_previous_memory_fraction_and_requires_eof() {
    let limits = Limits::bounded();
    let length = limits.memory_bytes / 4 + 1;
    assert!(length <= limits.stream_bytes);
    let mut reader = Generated {
        remaining: length,
        largest_request: 0,
        reads: 0,
    };
    let identity =
        PackageIdentity::from_reader(&mut reader, length, limits.stream_bytes, &NeverCancel)
            .unwrap();
    assert_eq!(identity.len(), length);
    assert_eq!(reader.remaining, 0);
    assert!(reader.largest_request <= 16_384);
    assert!(reader.reads > length / 997); // Includes a real EOF probe.
}

#[test]
fn package_identity_rejects_limit_before_read_and_short_or_growing_streams() {
    let mut reader = Generated {
        remaining: 8,
        largest_request: 0,
        reads: 0,
    };
    let error = PackageIdentity::from_reader(&mut reader, 8, 7, &NeverCancel).unwrap_err();
    assert_eq!(error.disposition, Disposition::LimitExceeded);
    assert_eq!(reader.reads, 0);
    for (bytes, length) in [(b"abc".as_slice(), 4), (b"abc".as_slice(), 2)] {
        let error = PackageIdentity::from_reader(&mut Cursor::new(bytes), length, 4, &NeverCancel)
            .unwrap_err();
        assert_eq!(error.code, "changed_source");
    }
    // Exact boundary, with non-UTF-8 bytes and short reads, has the same observation.
    let bytes = [0x81; 7];
    let direct = PackageIdentity::from_bytes(&bytes, 7, &NeverCancel).unwrap();
    let streamed = PackageIdentity::from_reader(
        &mut Generated {
            remaining: 7,
            largest_request: 0,
            reads: 0,
        },
        7,
        7,
        &NeverCancel,
    )
    .unwrap();
    assert_eq!(direct, streamed);
}

#[test]
fn package_identity_preserves_read_errors_and_cancellation_without_acceptance() {
    struct Broken;
    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("deliberate package read failure"))
        }
    }
    for length in [0, 1] {
        let error = PackageIdentity::from_reader(&mut Broken, length, 1, &NeverCancel).unwrap_err();
        assert_eq!(error.code, "package_read");
        assert_eq!(error.disposition, Disposition::ProviderError);
    }
    let mut unread = Generated {
        remaining: 1,
        largest_request: 0,
        reads: 0,
    };
    let error = PackageIdentity::from_reader(&mut unread, 1, 1, &Check(|| true)).unwrap_err();
    assert_eq!(error.disposition, Disposition::Cancelled);
    assert_eq!(unread.reads, 0);
    struct CancelAfterRead<'a> {
        input: Cursor<&'a [u8]>,
        cancelled: &'a Cell<bool>,
    }
    impl Read for CancelAfterRead<'_> {
        fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
            let result = self.input.read(output);
            self.cancelled.set(true);
            result
        }
    }
    // The reader latches cancellation at actual byte/EOF observation, not at
    // an incidental number of calls to Cancellation::is_cancelled.
    for bytes in [b"package".as_slice(), b""] {
        let cancelled = Cell::new(false);
        let mut input = CancelAfterRead {
            input: Cursor::new(bytes),
            cancelled: &cancelled,
        };
        assert_eq!(
            PackageIdentity::from_reader(
                &mut input,
                bytes.len() as u64,
                7,
                &Check(|| cancelled.get())
            )
            .unwrap_err()
            .disposition,
            Disposition::Cancelled
        );
    }
}

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "regen-package-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn root_package_observation_preserves_capture_limits_and_regular_file_rules() {
    let directory = Directory::new();
    fs::write(directory.0.join("package"), b"actual package").unwrap();
    let root = HostRoot::authorize(&directory.0).unwrap();
    assert_eq!(
        root.observe_package("package", 14, &NeverCancel).unwrap(),
        PackageIdentity::from_bytes(&root.capture("package", 14).unwrap(), 14, &NeverCancel)
            .unwrap()
    );
    assert_eq!(
        root.observe_package("package", 13, &NeverCancel)
            .unwrap_err()
            .disposition,
        Disposition::LimitExceeded
    );
    assert_eq!(
        root.observe_package("package", 14, &Check(|| true))
            .unwrap_err()
            .disposition,
        Disposition::Cancelled
    );
    fs::create_dir(directory.0.join("not-file")).unwrap();
    assert_eq!(
        root.observe_package("not-file", 100, &NeverCancel)
            .unwrap_err()
            .code,
        "host_type"
    );
    assert!(
        root.observe_package("../package", 100, &NeverCancel)
            .is_err()
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("package", directory.0.join("link")).unwrap();
        assert_eq!(
            root.observe_package("link", 100, &NeverCancel)
                .unwrap_err()
                .code,
            "symlink"
        );
    }
}

#[test]
fn root_package_observation_rejects_growth_truncation_and_metadata_change() {
    let directory = Directory::new();
    let path = directory.0.join("package");
    let root = HostRoot::authorize(&directory.0).unwrap();
    for mode in ["grow", "truncate", "metadata"] {
        fs::write(&path, b"actual package").unwrap();
        let checks = Cell::new(0);
        let mutate = Check(|| {
            checks.set(checks.get() + 1);
            // Host's first check precedes open; the next is inside the held reader.
            if checks.get() == 2 {
                match mode {
                    "grow" => OpenOptions::new()
                        .append(true)
                        .open(&path)
                        .unwrap()
                        .write_all(b"extra")
                        .unwrap(),
                    "truncate" => File::options()
                        .write(true)
                        .open(&path)
                        .unwrap()
                        .set_len(1)
                        .unwrap(),
                    _ => File::options()
                        .write(true)
                        .open(&path)
                        .unwrap()
                        .set_modified(std::time::UNIX_EPOCH)
                        .unwrap(),
                }
            }
            false
        });
        let reason = match mode {
            "grow" => "grew",
            "truncate" => "ended before",
            _ => "was modified",
        };
        assert!(
            root.observe_package("package", 100, &mutate)
                .is_err_and(|e| {
                    e.code == "changed_source"
                        && e.message.contains(reason)
                        && e.message.contains("Run again")
                        && e.message.ends_with(": package")
                })
        );
    }
}

#[cfg(unix)]
#[test]
fn root_package_observation_rejects_same_length_timestamp_path_replacement() {
    let directory = Directory::new();
    let path = directory.0.join("package");
    fs::write(&path, b"original").unwrap();
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    let root = HostRoot::authorize(&directory.0).unwrap();
    let checks = Cell::new(0);
    let replace = Check(|| {
        checks.set(checks.get() + 1);
        if checks.get() == 2 {
            fs::rename(&path, directory.0.join("held-original")).unwrap();
            fs::write(&path, b"replaced").unwrap();
            File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(modified)
                .unwrap();
        }
        false
    });
    assert!(
        root.observe_package("package", 8, &replace)
            .is_err_and(|e| {
                e.code == "changed_source"
                    && e.message.contains("was replaced")
                    && e.message.ends_with(": package")
            })
    );
    assert_eq!(fs::read(&path).unwrap(), b"replaced");
    assert_eq!(
        fs::read(directory.0.join("held-original")).unwrap(),
        b"original"
    );
}

#[cfg(feature = "json")]
#[test]
fn registry_checks_observed_package_against_descriptor_and_its_own_stream_ceiling() {
    use regen_build::{ExecutionIdentity, ProviderRegistry};
    use regen_core::{
        InvocationContext, OperationProvider, OutputSink, contracts::AdapterDescriptor,
    };
    struct Provider<'a>(&'a AdapterDescriptor<'a>);
    impl OperationProvider for Provider<'_> {
        fn descriptor(&self) -> &AdapterDescriptor<'_> {
            self.0
        }
        fn invoke(&self, _: &InvocationContext<'_>, _: &mut dyn OutputSink) -> Disposition {
            panic!("registration must not invoke a provider")
        }
    }
    let package = PackageIdentity::from_bytes(b"package", 7, &NeverCancel).unwrap();
    let wrong = PackageIdentity::from_bytes(b"changed", 7, &NeverCancel).unwrap();
    regen_build::json::with_descriptor(&package, |descriptor| {
        let mut limits = Limits::bounded();
        let descriptor_bytes =
            regen_build::descriptor_json(descriptor, limits.control_bytes).unwrap();
        let provider = Provider(descriptor);
        let identity = ExecutionIdentity {
            adapter_id: "regen-build",
            version: env!("CARGO_PKG_VERSION"),
            package: &package,
            descriptor: &descriptor_bytes,
            runtime_closure: b"trusted fixture",
        };
        let mut registry = ProviderRegistry::default();
        registry
            .register(None, &provider, &identity, &limits)
            .unwrap();
        let wrong_identity = ExecutionIdentity {
            package: &wrong,
            ..identity
        };
        let mut registry = ProviderRegistry::default();
        assert_eq!(
            registry
                .register(None, &provider, &wrong_identity, &limits)
                .unwrap_err()
                .code,
            "descriptor_binding"
        );
        limits.stream_bytes = 6;
        let mut registry = ProviderRegistry::default();
        assert_eq!(
            registry
                .register(None, &provider, &identity, &limits)
                .unwrap_err()
                .disposition,
            Disposition::LimitExceeded
        );
    });
}

#[cfg(all(
    feature = "json",
    feature = "executable",
    any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "windows", target_arch = "x86_64")
    )
))]
#[test]
fn native_registration_observes_large_root_without_launch() {
    use regen_build::executable::{DescriptorStorage, ExecutableProvider, ISOLATION, TARGET};
    use regen_core::sha256;
    let directory = Directory::new();
    let path = directory.0.join("large-root");
    let limits = Limits::bounded();
    let length = limits.memory_bytes / 8 + 1;
    // Construction must observe this regular member, but must never launch it.
    File::create(&path).unwrap().set_len(length).unwrap();
    let path = path.canonicalize().unwrap();
    let root = HostRoot::authorize(path.parent().unwrap()).unwrap();
    let package = root
        .observe_package("large-root", limits.stream_bytes, &NeverCancel)
        .unwrap();
    let descriptor_bytes = regen_build::json::with_descriptor(&package, |descriptor| {
        let mut value = serde_json::to_value(descriptor).unwrap();
        value["targets"] = serde_json::json!([TARGET]);
        serde_json::to_vec(&value).unwrap()
    });
    let storage = DescriptorStorage::from_json(&descriptor_bytes, &limits).unwrap();
    let descriptor_bytes = storage.with_view(|descriptor| {
        regen_build::descriptor_json(descriptor, limits.control_bytes).unwrap()
    });
    let registration = serde_json::to_vec(&serde_json::json!({
        "format":"regen.local-executable/2",
        "adapter_id":"regen-build", "executable":path, "argv":[],
        "descriptor_sha256":sha256(&descriptor_bytes), "target":TARGET,
        "isolation":ISOLATION,
        "address_space_bytes":if TARGET == "windows-x86_64" { None } else { Some(8_589_934_592u64) },
        "members":[{"path":path,"kind":"executable","bytes":length,"sha256":package.sha256()}]
    })).unwrap();
    storage.with_view(|descriptor| {
        let provider =
            ExecutableProvider::new(descriptor, &registration, &descriptor_bytes, &limits).unwrap();
        let identity = provider.identity();
        assert_eq!(identity.package, &package);
        assert!(provider.observation().is_none());
    });
}
