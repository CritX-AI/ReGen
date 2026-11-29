// SPDX-License-Identifier: Apache-2.0
//! Linux x86_64 only. Every OS control is installed before exec or launch fails.
use crate::control::protocol;
use regen_core::{
    Error, Result,
    contracts::{Disposition, Limits},
};
use std::{
    fs::File,
    io,
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::process::CommandExt,
    },
    process::{Child, Command, Stdio},
};

#[expect(
    unsafe_code,
    reason = "J-PLATFORM: Linux x86_64 syscall and libc signatures"
)]
unsafe extern "C" {
    fn syscall(number: i64, ...) -> i64;
    fn prctl(option: i32, ...) -> i32;
    fn setrlimit(resource: u32, limit: *const Rlimit) -> i32;
    fn setpgid(pid: i32, pgid: i32) -> i32;
    fn kill(pid: i32, signal: i32) -> i32;
    fn fcntl(fd: i32, command: i32, ...) -> i32;
    fn poll(fds: *mut PollFd, count: usize, timeout: i32) -> i32;
}
#[repr(C)]
struct Rlimit {
    current: u64,
    maximum: u64,
}
#[repr(C)]
struct Ruleset {
    access_fs: u64,
}
#[repr(C, packed)]
struct PathRule {
    allowed: u64,
    parent: i32,
}
#[repr(C)]
struct Filter {
    code: u16,
    jt: u8,
    jf: u8,
    k: u32,
}
#[repr(C)]
struct Program {
    len: u16,
    filter: *const Filter,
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
        "linux_isolation",
        io::Error::last_os_error().to_string(),
    )
}
#[expect(
    unsafe_code,
    reason = "J-PLATFORM: set descriptor flags on the borrowed live file"
)]
pub(super) fn nonblocking(file: &impl AsRawFd) -> Result<()> {
    // SAFETY: F_GETFL / F_SETFL, Linux O_NONBLOCK. Preserve all other descriptor flags.
    let flags = unsafe { fcntl(file.as_raw_fd(), 3) };
    // SAFETY: F_SETFL receives the live descriptor and a flags word.
    if flags < 0 || unsafe { fcntl(file.as_raw_fd(), 4, flags | 2048) } < 0 {
        return Err(os_error());
    }
    Ok(())
}
#[expect(
    unsafe_code,
    reason = "J-PLATFORM: poll the initialized caller-owned descriptor slice"
)]
pub(super) fn wait(fds: &mut [PollFd]) -> Result<()> {
    // SAFETY: repr(C) PollFd slice is writable for exactly fds.len() entries.
    if unsafe { poll(fds.as_mut_ptr(), fds.len(), 10) } < 0
        && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted
    {
        return Err(os_error());
    }
    Ok(())
}
#[expect(
    unsafe_code,
    reason = "J-PLATFORM: signal the owned child process group"
)]
pub(super) fn signal_group(child: &Child, signal: i32) -> bool {
    // SAFETY: a dedicated process group is established before exec; seccomp prohibits
    // provider/descendants changing groups or sessions. PID is unreaped here.
    unsafe { kill(-(child.id() as i32), signal) == 0 }
}
#[expect(
    unsafe_code,
    reason = "J-PLATFORM: establish kernel confinement on the child before exec"
)]
pub(super) fn launch(
    executable: &str,
    argv: &[String],
    files: &[File],
    limits: &Limits,
    address_space_bytes: Option<u64>,
) -> Result<Child> {
    let address_space = address_space_bytes
        .filter(|bytes| *bytes > 0 && *bytes >= limits.memory_bytes && *bytes <= 8_589_934_592)
        .ok_or_else(|| {
            Error::invalid(
                "native_memory_envelope",
                "invalid Linux address-space bound",
            )
        })?;
    // Require Landlock ABI >=3 (TRUNCATE). No unenforced fallback.
    // SAFETY: the version query takes no attribute buffer.
    let abi = unsafe { syscall(444, std::ptr::null::<Ruleset>(), 0usize, 1u32) };
    if abi < 3 {
        return Err(Error::new(
            Disposition::Unsupported,
            "landlock_unavailable",
            "Landlock ABI 3 or newer is required",
        ));
    }
    let access = if abi >= 5 {
        (1u64 << 16) - 1
    } else {
        (1u64 << 15) - 1
    };
    let attributes = Ruleset { access_fs: access };
    // SAFETY: attributes lives through this call; its C layout and size match the ABI.
    let raw = unsafe {
        syscall(
            444,
            &attributes as *const Ruleset,
            std::mem::size_of::<Ruleset>(),
            0u32,
        )
    };
    if raw < 0 {
        return Err(os_error());
    }
    // SAFETY: successful creation returns a newly owned descriptor.
    let ruleset = unsafe { File::from_raw_fd(raw as i32) };
    for file in files {
        let rule = PathRule {
            allowed: 1 | 4,
            parent: file.as_raw_fd(),
        };
        // SAFETY: the ruleset, parent descriptor and C rule remain live throughout the call.
        if unsafe {
            syscall(
                445,
                ruleset.as_raw_fd(),
                1u32,
                &rule as *const PathRule,
                0u32,
            )
        } < 0
        {
            return Err(os_error());
        }
        // Import machinery may enumerate a runtime member's directory. This
        // grants names/stat traversal only. Root-process maps are admitted
        // separately below as kernel-generated runtime metadata, not data files.
        let path = std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()))
            .map_err(|_| os_error())?;
        let parent = File::open(path.parent().ok_or_else(|| protocol("runtime parent"))?)
            .map_err(|_| os_error())?;
        let directory_rule = PathRule {
            allowed: 8,
            parent: parent.as_raw_fd(),
        };
        // SAFETY: the ruleset, parent descriptor and C rule remain live throughout the call.
        if unsafe {
            syscall(
                445,
                ruleset.as_raw_fd(),
                1u32,
                &directory_rule as *const PathRule,
                0u32,
            )
        } < 0
        {
            return Err(os_error());
        }
    }
    let mut filter = vec![
        Filter {
            code: 0x20,
            jt: 0,
            jf: 0,
            k: 4,
        }, // architecture
        Filter {
            code: 0x15,
            jt: 1,
            jf: 0,
            k: 0xc000003e,
        },
        Filter {
            code: 0x06,
            jt: 0,
            jf: 0,
            k: 0x80000000,
        },
        Filter {
            code: 0x20,
            jt: 0,
            jf: 0,
            k: 0,
        }, // syscall
        Filter {
            code: 0x45,
            jt: 0,
            jf: 1,
            k: 0x40000000,
        }, // no x32 ABI
        Filter {
            code: 0x06,
            jt: 0,
            jf: 0,
            k: 0x80000000,
        },
    ];
    // clone3's pointer arguments cannot be inspected by classic seccomp.
    // Return ENOSYS (still denied) so libc uses inspectable legacy clone for
    // ordinary native threads/processes. For that route, reject every legacy
    // CLONE_NEW* namespace bit before allowing the inherited confined group.
    filter.extend([
        Filter {
            code: 0x15,
            jt: 0,
            jf: 3,
            k: 56,
        },
        Filter {
            code: 0x20,
            jt: 0,
            jf: 0,
            k: 16,
        },
        Filter {
            code: 0x45,
            jt: 0,
            jf: 1,
            k: 0x7e020000,
        },
        Filter {
            code: 0x06,
            jt: 0,
            jf: 0,
            k: 0x00050001,
        },
        Filter {
            code: 0x20,
            jt: 0,
            jf: 0,
            k: 0,
        },
    ]);
    // Network, group/session escape, namespace/privilege/ptrace escape and
    // io_uring (which can perform otherwise-filtered operations) are denied.
    for nr in [
        41, 42, 43, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55, 101, 109, 112, 155, 161, 165,
        166, 250, 272, 298, 303, 304, 308, 310, 311, 321, 322, 323, 425, 426, 427, 435,
    ] {
        filter.push(Filter {
            code: 0x15,
            jt: 0,
            jf: 1,
            k: nr,
        });
        filter.push(Filter {
            code: 0x06,
            jt: 0,
            jf: 0,
            k: if nr == 435 { 0x00050026 } else { 0x00050001 },
        }); // clone3: ENOSYS; other denied calls: EPERM
    }
    filter.push(Filter {
        code: 0x06,
        jt: 0,
        jf: 0,
        k: 0x7fff0000,
    });
    let cpu = limits.cpu_ms.div_ceil(1000);
    let private_data = limits.memory_bytes;
    let fsize = limits.spool_bytes;
    let mut command = Command::new(executable);
    command
        .args(argv)
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // SAFETY: only async-signal-safe syscalls, stack locals and borrowed data are
    // used below. Allocations/filter assembly happen above; the root-maps
    // descriptor is opened, admitted and closed using direct syscalls after fork.
    unsafe {
        command.pre_exec(move || {
            // Linux close_range(CLOSE_RANGE_CLOEXEC) leaves the launch error pipe
            // and Landlock ruleset usable until exec, then closes every unrelated
            // ambient descriptor. Stdio has already been installed by Command.
            // Fail closed on kernels without this async-signal-safe control.
            if syscall(436, 3u32, u32::MAX, 4u32) < 0 {
                return Err(io::Error::last_os_error());
            }
            if setpgid(0, 0) != 0 || prctl(38, 1u64, 0u64, 0u64, 0u64) != 0 {
                return Err(io::Error::last_os_error());
            }
            for (resource, value) in [
                (0, cpu),
                (9, address_space), // RLIMIT_AS: exact authorized reservation.
                (2, private_data),  // RLIMIT_DATA: private writable data, not RSS.
                (1, fsize),
                (4, 0),
            ] {
                let limit = Rlimit {
                    current: value,
                    maximum: value,
                };
                if setrlimit(resource, &limit) != 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            // libc discovers the main thread's stack using this kernel-generated
            // metadata. Pin ONLY this launched process's maps inode after fork;
            // opening it in the parent would grant the wrong process's metadata.
            // No /proc directory, process memory, other process or source file
            // access is granted. The descriptor is never inherited across exec.
            let maps = syscall(257, -100i32, c"/proc/self/maps".as_ptr(), 0x280000i32);
            if maps < 0 {
                return Err(io::Error::last_os_error());
            }
            let metadata_rule = PathRule {
                allowed: 4,
                parent: maps as i32,
            };
            let admitted = syscall(
                445,
                ruleset.as_raw_fd(),
                1u32,
                &metadata_rule as *const PathRule,
                0u32,
            );
            let failure = (admitted < 0).then(io::Error::last_os_error);
            syscall(3, maps);
            if let Some(error) = failure {
                return Err(error);
            }
            if syscall(446, ruleset.as_raw_fd(), 0u32) < 0 {
                return Err(io::Error::last_os_error());
            }
            let program = Program {
                len: filter.len() as u16,
                filter: filter.as_ptr(),
            };
            if prctl(22, 2u64, &program as *const Program, 0u64, 0u64) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    command
        .spawn()
        .map_err(|e| Error::new(Disposition::Unsupported, "isolated_launch", e.to_string()))
}
pub(super) fn random_nonce() -> Result<String> {
    use std::io::Read;
    let mut random = [0u8; 32];
    File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut random))
        .map_err(|_| protocol("host nonce source unavailable"))?;
    const HEX: &[u8] = b"0123456789abcdef";
    let mut text = String::with_capacity(64);
    for b in random {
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
            .ok_or_else(|| protocol("stdin unavailable"))?,
        child
            .stdout
            .take()
            .ok_or_else(|| protocol("stdout unavailable"))?,
        child
            .stderr
            .take()
            .ok_or_else(|| protocol("stderr unavailable"))?,
    ))
}
pub(super) fn drained(_: &mut std::process::ChildStdin) -> bool {
    true
}
pub(super) fn finish(_: &Child) {}
