// SPDX-License-Identifier: Apache-2.0
use super::{DescriptorStorage, Helper, PACKAGE, RECIPE_SCHEMA, RECORD_SCHEMA, encode};
use regen_build::{
    PackageIdentity, descriptor_json,
    executable::{ISOLATION, Registration, RuntimeKind, RuntimeMember, TARGET},
};
use regen_core::{Error, NeverCancel, Result, contracts::*, sha256};
use std::{
    fmt::Display,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

const DESCRIPTOR: &str = "regen-site-images.descriptor.json";
#[cfg(windows)]
const EXECUTABLE: &str = "regen-site-images.exe";
#[cfg(not(windows))]
const EXECUTABLE: &str = PACKAGE;
const JPEG_SHA: &str = "8a7930ddff784824341816760357bf509216c433461fd6dd291ee961d8654bf3";
const PNG_SHA: &str = "b8c2a778cbfc67711f83367b9dc3c7085cb5126b866f77ab81050e3651ae077b";

pub(super) fn unavailable(reason: impl Display) -> Error {
    Error::missing(format!(
        "The site images capability needs the matching {PACKAGE} helper package: {reason}. Install {PACKAGE} beside regen, or remove \"images\"."
    ))
    .with_code("site_images_helper")
}

fn path_text(path: &Path) -> Result<String> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| unavailable("the fixed helper path is not UTF-8"))
}

fn installed_pair() -> Result<(PathBuf, PathBuf)> {
    let running = std::env::current_exe().map_err(unavailable)?;
    let running = fs::canonicalize(running).map_err(unavailable)?;
    let directory = running
        .parent()
        .ok_or_else(|| unavailable("regen has no executable directory"))?;
    let beside = (directory.join(EXECUTABLE), directory.join(DESCRIPTOR));
    let mut present = false;
    // A partial adjacent package is an error, not permission to mix installations.
    for path in [&beside.0, &beside.1] {
        match fs::symlink_metadata(path) {
            Ok(_) => {
                present = true;
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(unavailable(error)),
        }
    }
    if present {
        return Ok(beside);
    }
    let packaged = directory.join("../lib/regen");
    Ok((packaged.join(EXECUTABLE), packaged.join(DESCRIPTOR)))
}

fn open_installed(path: &Path) -> Result<(String, File)> {
    if !fs::symlink_metadata(path).map_err(unavailable)?.is_file() {
        return Err(unavailable(format_args!(
            "{} is not a regular package file",
            path.display()
        )));
    }
    let path = fs::canonicalize(path).map_err(unavailable)?;
    let file = File::open(&path).map_err(unavailable)?;
    Ok((path_text(&path)?, file))
}

impl Helper {
    pub(in super::super) fn load() -> Result<Self> {
        let limits = Limits::bounded();
        let (executable_path, descriptor_path) = installed_pair()?;
        let (descriptor_path, file) = open_installed(&descriptor_path)?;
        let mut bytes = Vec::new();
        file.take(limits.control_bytes + 1)
            .read_to_end(&mut bytes)
            .map_err(unavailable)?;
        let descriptor = DescriptorStorage::from_json(&bytes, &limits).map_err(unavailable)?;
        let package_sha = descriptor.with_view(|view| {
            operation(view)?;
            if descriptor_json(view, limits.control_bytes).map_err(unavailable)? != bytes {
                return Err(unavailable("the descriptor is not in canonical form"));
            }
            Ok(view.package_sha256.0.to_owned())
        })?;
        let (path, mut file) = open_installed(&executable_path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if file.metadata().map_err(unavailable)?.permissions().mode() & 0o111 == 0 {
                return Err(unavailable("the helper file is not executable"));
            }
        }
        let executable = observe(
            path,
            &mut file,
            RuntimeKind::Executable,
            limits.stream_bytes,
        )?;
        if package_sha != executable.sha256 {
            return Err(unavailable(
                "the executable SHA-256 does not match the descriptor",
            ));
        }
        let descriptor_sha256 = sha256(&bytes);
        let descriptor_file = RuntimeMember {
            path: descriptor_path,
            kind: RuntimeKind::Asset,
            bytes: bytes.len() as u64,
            sha256: descriptor_sha256.clone(),
        };
        Ok(Self {
            descriptor_sha256,
            descriptor_bytes: bytes,
            descriptor,
            executable,
            descriptor_file,
        })
    }

    pub(super) fn registration(&self) -> Result<Vec<u8>> {
        let mut members = Vec::new();
        members.extend([self.executable.clone(), self.descriptor_file.clone()]);
        #[cfg(all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        ))]
        system_runtime(&mut members, Limits::bounded().stream_bytes)?;
        let registration = Registration {
            format: "regen.local-executable/2".into(),
            adapter_id: PACKAGE.into(),
            executable: self.executable.path.clone(),
            argv: vec![self.descriptor_file.path.clone()],
            descriptor_sha256: self.descriptor_sha256.clone(),
            target: TARGET.into(),
            isolation: ISOLATION.into(),
            // The inherited macOS map must fit before the helper can exec.
            address_space_bytes: match TARGET {
                "macos-arm64" => Some(84 << 30),
                "linux-x86_64" | "linux-aarch64" => Some(4 << 30),
                _ => None,
            },
            members,
        };
        encode(&registration)
    }
}

fn observe(
    path: String,
    file: &mut File,
    kind: RuntimeKind,
    maximum: u64,
) -> Result<RuntimeMember> {
    let length = file.metadata().map_err(unavailable)?.len();
    let identity =
        PackageIdentity::from_reader(file, length, maximum, &NeverCancel).map_err(unavailable)?;
    Ok(RuntimeMember {
        path,
        kind,
        bytes: identity.len(),
        sha256: identity.sha256().to_owned(),
    })
}

#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
fn system_runtime(members: &mut Vec<RuntimeMember>, maximum: u64) -> Result<()> {
    // The Rust helper shares the ordinary glibc runtime. Do not register files from
    // the current process's maps, LD_LIBRARY_PATH, or a program-supplied search path.
    #[cfg(target_arch = "aarch64")]
    const DIRS: [&str; 6] = [
        "/lib",
        "/usr/lib",
        "/lib64",
        "/usr/lib64",
        "/lib/aarch64-linux-gnu",
        "/usr/lib/aarch64-linux-gnu",
    ];
    #[cfg(target_arch = "x86_64")]
    const DIRS: [&str; 8] = [
        "/lib64",
        "/lib/x86_64-linux-gnu",
        "/lib",
        "/usr/lib64",
        "/usr/lib/x86_64-linux-gnu",
        "/usr/lib",
        "/lib64/x86_64-linux-gnu",
        "/usr/lib64/x86_64-linux-gnu",
    ];
    let candidates = [
        #[cfg(target_arch = "x86_64")]
        "ld-linux-x86-64.so.2",
        #[cfg(target_arch = "aarch64")]
        "ld-linux-aarch64.so.1",
        "libc.so.6",
        "libm.so.6",
        "libgcc_s.so.1",
        "libpthread.so.0",
        "libdl.so.2",
        "librt.so.1",
    ]
    .into_iter()
    .flat_map(|name| DIRS.map(|dir| Path::new(dir).join(name)))
    .chain([PathBuf::from("/etc/ld.so.cache")]);
    for candidate in candidates {
        let path = match fs::canonicalize(&candidate) {
            Ok(path) => path,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(unavailable(error)),
        };
        if path != Path::new("/etc/ld.so.cache")
            && !path
                .parent()
                .is_some_and(|parent| DIRS.iter().any(|dir| parent == Path::new(dir)))
        {
            return Err(unavailable(
                "a system runtime member resolves outside the system directories",
            ));
        }
        let path = path_text(&path)?;
        if members.iter().all(|member| member.path != path) {
            let mut file = File::open(&path).map_err(unavailable)?;
            if !file.metadata().map_err(unavailable)?.is_file() {
                return Err(unavailable("a system runtime member is not a regular file"));
            }
            members.push(observe(path, &mut file, RuntimeKind::Runtime, maximum)?);
        }
    }
    Ok(())
}

pub(super) fn operation<'a>(
    descriptor: &'a AdapterDescriptor<'a>,
) -> Result<&'a OperationDescriptor<'a>> {
    let [operation] = descriptor.operations else {
        return Err(unavailable(
            "the descriptor must register one streaming transform",
        ));
    };
    let profile = |binding: &Binding<'_>, id: &str, digest: &str| {
        binding.id.0 == id && binding.version.0 == "1.0.0" && binding.sha256.0 == digest
    };
    let media = |profiles: &[&MediaProfile<'_>], media: &str, id: &str, digest: &str| {
        profiles
            .iter()
            .any(|item| item.media_type == media && profile(item.profile, id, digest))
    };
    let recipe = sha256(RECIPE_SCHEMA);
    if descriptor.id.0 != PACKAGE
        || TARGET == "unavailable"
        || !descriptor.targets.iter().any(|target| target.0 == TARGET)
        || *operation.operation != Operation::Transform
        || !operation.streaming.0
        || !profile(
            operation.config_schema,
            "urn:regen:site-images:recipe:1",
            &recipe,
        )
        || !profile(
            operation.result_schema,
            "urn:regen:site-images:recipe:1",
            &recipe,
        )
        || !media(
            operation.outputs,
            "application/json",
            "urn:regen:site-images:record:1",
            &sha256(RECORD_SCHEMA),
        )
        || operation.inputs.len() != 2
        || operation.outputs.len() != 3
        || [operation.inputs, operation.outputs]
            .iter()
            .any(|profiles| {
                !media(profiles, "image/jpeg", "regen-site-images:jpeg", JPEG_SHA)
                    || !media(profiles, "image/png", "regen-site-images:png", PNG_SHA)
            })
    {
        return Err(unavailable(
            "the descriptor does not match the site image contracts or native target",
        ));
    }
    operation.limits.validate().map_err(unavailable)?;
    Ok(operation)
}
