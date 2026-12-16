// SPDX-License-Identifier: Apache-2.0
//! Authored macOS ARM64 backend; native qualification is separately required.
//! Seatbelt is installed before exec. No unsupported-policy downgrade.
use super::{RuntimeKind, RuntimeMember};
use regen_core::{
    Error, Result,
    contracts::{Disposition, Limits},
};
use std::{
    ffi::{CString, c_char},
    fs::File,
    io,
    os::{fd::AsRawFd, unix::process::CommandExt},
    process::{Child, Command, Stdio},
};
#[link(name = "sandbox")]
#[expect(
    unsafe_code,
    reason = "J-PLATFORM: declare Darwin sandbox and libc calls"
)]
// SAFETY: Signatures use the Darwin ABI and C-layout resource and poll records.
unsafe extern "C" {
    fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> i32;
    fn sandbox_free_error(error: *mut c_char);
    fn setrlimit(resource: i32, limit: *const Rlimit) -> i32;
    fn setpgid(pid: i32, group: i32) -> i32;
    fn kill(pid: i32, signal: i32) -> i32;
    fn fcntl(fd: i32, command: i32, ...) -> i32;
    fn poll(fds: *mut PollFd, count: u32, timeout: i32) -> i32;
    fn arc4random_buf(buffer: *mut u8, length: usize);
}
// XNU's ml_get_vm_reserved_regions installs two permanent, inaccessible
// mappings in every ARM64 process: GPU [64, 448) GiB and commpage nesting
// [63, 64) GiB. vm_map_set_size_limit counts both, even before exec.
// Do not credit the inherited host's footprint or the dyld shared region.
const KERNEL_RESERVED_BYTES: u64 = (384 + 1) << 30;
const RLIMIT_CPU: i32 = 0;
const RLIMIT_FSIZE: i32 = 1;
const RLIMIT_CORE: i32 = 4;
const RLIMIT_AS: i32 = 5;

#[repr(C)]
struct Rlimit {
    current: u64,
    maximum: u64,
}
#[repr(C)]
pub(super) struct PollFd {
    pub fd: i32,
    pub events: i16,
    pub revents: i16,
}
pub(super) const IN: i16 = 1;
pub(super) const OUT: i16 = 4;
fn os_error() -> Error {
    Error::new(
        Disposition::Unsupported,
        "macos_isolation",
        io::Error::last_os_error().to_string(),
    )
}
pub(super) fn nonblocking(file: &impl AsRawFd) -> Result<()> {
    #[expect(unsafe_code, reason = "J-PLATFORM: read descriptor flags")]
    // SAFETY: F_GETFL takes no additional argument and the file keeps the descriptor live.
    let flags = unsafe { fcntl(file.as_raw_fd(), 3) };
    #[expect(unsafe_code, reason = "J-PLATFORM: set nonblocking mode")]
    // SAFETY: F_SETFL takes the integer flags read from the same live descriptor.
    if flags < 0 || unsafe { fcntl(file.as_raw_fd(), 4, flags | 4) } < 0 {
        return Err(os_error());
    }
    Ok(())
}
pub(super) fn wait(fds: &mut [PollFd]) -> Result<()> {
    #[expect(unsafe_code, reason = "J-PLATFORM: poll live descriptors")]
    // SAFETY: The slice provides writable C-layout records for the duration of the call.
    if unsafe { poll(fds.as_mut_ptr(), fds.len() as u32, 10) } < 0
        && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted
    {
        return Err(os_error());
    }
    Ok(())
}
pub(super) fn signal_group(child: &Child, signal: i32) -> bool {
    #[expect(unsafe_code, reason = "J-PLATFORM: signal the child group")]
    // SAFETY: The child was launched in its own process group; kill takes scalar arguments.
    unsafe {
        kill(-(child.id() as i32), signal) == 0
    }
}
fn quote(path: &str) -> Result<String> {
    if path.contains('\0') {
        return Err(Error::invalid("runtime_path", "NUL runtime path"));
    }
    Ok(format!(
        "\"{}\"",
        path.replace('\\', "\\\\").replace('"', "\\\"")
    ))
}
pub(super) fn launch(
    executable: &str,
    argv: &[String],
    files: &[File],
    members: &[RuntimeMember],
    limits: &Limits,
    address_space_bytes: Option<u64>,
) -> Result<Child> {
    let address_space = address_space_bytes
        .filter(|bytes| {
            *bytes > 0 && *bytes >= limits.memory_bytes && *bytes <= super::MACOS_MAX_ADDRESS_SPACE
        })
        .map(|bytes| KERNEL_RESERVED_BYTES + bytes)
        .ok_or_else(|| {
            Error::invalid(
                "native_memory_envelope",
                "invalid macOS address-space bound",
            )
        })?;
    // F_GETPATH returns the path of the actual opened file. File replacement
    // races remain disclosed; the profile does not prove immutable load bytes.
    let mut profile = String::from(
        "(version 1)(deny default)(allow file-read-metadata)(allow sysctl-read)(allow signal (target self))(allow process-info* (target self))",
    );
    // libignition opens / as the base for openat. A literal directory rule
    // exposes entry names but does not permit reading any child file.
    profile.push_str(r#"(allow file-read-data (literal "/"))"#);
    // The kernel loads dyld before the helper can speak the protocol. Grant
    // mapping rights separately from exec, never to the entire system volume.
    for root in [
        "",
        "/System/Volumes/Preboot/Cryptexes/OS",
        "/private/preboot/Cryptexes/OS",
        "/System/Cryptexes/OS",
    ] {
        profile.push_str(&format!(
            r#"(allow file-read-data file-map-executable
                (literal "{root}/usr/lib/dyld")
                (literal "{root}/usr/lib/libSystem.B.dylib")
                (subpath "{root}/System/Library/dyld"))"#
        ));
    }
    // open_runtime_members records one observation per held file, in order.
    for (file, member) in files.iter().zip(members) {
        let mut path = [0u8; 1024];
        #[expect(unsafe_code, reason = "J-PLATFORM: resolve an opened file")]
        // SAFETY: F_GETPATH writes at most MAXPATHLEN (1024) bytes to this live buffer.
        if unsafe { fcntl(file.as_raw_fd(), 50, path.as_mut_ptr()) } < 0 {
            return Err(os_error());
        }
        let end = path
            .iter()
            .position(|b| *b == 0)
            .ok_or_else(|| Error::invalid("runtime_path", "unterminated F_GETPATH"))?;
        let path = std::str::from_utf8(&path[..end])
            .map_err(|_| Error::invalid("runtime_path", "non-UTF8 runtime path"))?;
        let access = match member.kind {
            RuntimeKind::Executable | RuntimeKind::Interpreter => {
                "file-read-data file-map-executable process-exec"
            }
            RuntimeKind::Runtime => "file-read-data file-map-executable",
            RuntimeKind::Asset | RuntimeKind::Import | RuntimeKind::Script => "file-read-data",
        };
        profile.push_str(&format!("(allow {access} (literal {}))", quote(path)?));
        let parent = std::path::Path::new(path)
            .parent()
            .and_then(|p| p.to_str())
            .ok_or_else(|| Error::invalid("runtime_path", "runtime parent"))?;
        profile.push_str(&format!(
            "(allow file-read-data (literal {}))",
            quote(parent)?
        ));
    }
    // No process-fork, network, file-write or arbitrary file-read rule. Child
    // creation is refused rather than advertised as an unenforced job sandbox.
    let profile =
        CString::new(profile).map_err(|_| Error::invalid("sandbox_profile", "invalid path"))?;
    // RLIMIT_CPU counts process CPU seconds, not seconds per host core.
    let resources = [
        (RLIMIT_CPU, limits.cpu_ms.div_ceil(1000), "RLIMIT_CPU"),
        (RLIMIT_AS, address_space, "RLIMIT_AS"),
        (RLIMIT_FSIZE, limits.spool_bytes, "RLIMIT_FSIZE"),
        (RLIMIT_CORE, 0, "RLIMIT_CORE"),
    ];
    let mut command = Command::new(executable);
    command
        .args(argv)
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // SAFETY: profile construction/allocation happens before fork. The hook
    // uses native calls and preallocated borrowed profile bytes only.
    #[expect(unsafe_code, reason = "J-PLATFORM: confine the child before exec")]
    unsafe {
        command.pre_exec(move || {
            if setpgid(0, 0) != 0 {
                return Err(io::Error::last_os_error());
            }
            for (index, (resource, value, _)) in resources.into_iter().enumerate() {
                let limit = Rlimit {
                    current: value,
                    maximum: value,
                };
                if setrlimit(resource, &limit) != 0 {
                    // pre_exec transports only an OS error number. Darwin errno
                    // values are positive and fit in one byte. Use the negative
                    // space privately to carry the failing limit back with it.
                    let errno = io::Error::last_os_error()
                        .raw_os_error()
                        .unwrap_or_default();
                    return Err(io::Error::from_raw_os_error(
                        -((index as i32 + 1) * 256 + errno),
                    ));
                }
            }
            let mut error = std::ptr::null_mut();
            if sandbox_init(profile.as_ptr(), 0, &mut error) != 0 {
                if !error.is_null() {
                    sandbox_free_error(error);
                }
                return Err(io::Error::from_raw_os_error(-1));
            }
            Ok(())
        });
    }
    command.spawn().map_err(|e| {
        let detail = match e.raw_os_error() {
            Some(-1) => "Seatbelt rejected the runtime profile; check the registered paths".into(),
            Some(code) if code <= -256 => {
                let tag = code.unsigned_abs();
                let (resource, value, name) = resources[(tag / 256 - 1) as usize];
                let cause = io::Error::from_raw_os_error((tag % 256) as i32);
                if resource == RLIMIT_AS {
                    format!("setrlimit({name}, {value} bytes): {cause}; the inherited map must fit before exec. Include dyld and allocator reservations in address_space_bytes")
                } else {
                    format!("setrlimit({name}, {value}): {cause}; check the inherited hard limit")
                }
            }
            _ => format!("could not start the confined process: {e}; check the executable and its registered runtime files"),
        };
        Error::new(Disposition::Unsupported, "macos_confined_launch", detail)
    })
}
pub(super) fn random_nonce() -> Result<String> {
    let mut bytes = [0u8; 32];
    #[expect(unsafe_code, reason = "J-PLATFORM: fill nonce from Darwin RNG")]
    // SAFETY: The buffer is writable for exactly the byte count passed.
    unsafe {
        arc4random_buf(bytes.as_mut_ptr(), bytes.len());
    }
    let mut text = String::with_capacity(64);
    const HEX: &[u8] = b"0123456789abcdef";
    for b in bytes {
        text.push(HEX[(b >> 4) as usize] as char);
        text.push(HEX[(b & 15) as usize] as char);
    }
    Ok(text)
}

pub(super) fn pipes(
    child: &mut Child,
) -> Result<(
    std::process::ChildStdin,
    std::process::ChildStdout,
    std::process::ChildStderr,
)> {
    Ok((
        child
            .stdin
            .take()
            .ok_or_else(|| Error::new(Disposition::ProviderError, "pipe", "stdin"))?,
        child
            .stdout
            .take()
            .ok_or_else(|| Error::new(Disposition::ProviderError, "pipe", "stdout"))?,
        child
            .stderr
            .take()
            .ok_or_else(|| Error::new(Disposition::ProviderError, "pipe", "stderr"))?,
    ))
}
pub(super) fn drained(_: &mut std::process::ChildStdin) -> bool {
    true
}
pub(super) fn finish(_: &Child) {}
