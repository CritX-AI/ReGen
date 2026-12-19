// SPDX-License-Identifier: Apache-2.0
//! Trusted Linux processes run in a dedicated group with an empty environment.
//! The transports bound elapsed time and bytes while draining nonblocking pipes.
use crate::control::protocol;
use regen_core::{
    Error, Result,
    contracts::{Disposition, Limits},
};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    process::{Pid, Resource, Rlimit, Signal, kill_process_group, setrlimit},
};
use std::{
    fs::File,
    os::{fd::AsFd, unix::process::CommandExt},
    process::{Child, Command, Stdio},
};

pub(super) fn nonblocking(file: &impl AsFd) -> Result<()> {
    use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
    fcntl_getfl(file)
        .and_then(|flags| fcntl_setfl(file, flags | OFlags::NONBLOCK))
        .map_err(|error| Error::new(Disposition::Unsupported, "linux_pipe", error.to_string()))
}
pub(super) fn wait(
    stdout: Option<&std::process::ChildStdout>,
    stderr: Option<&std::process::ChildStderr>,
    stdin: Option<&std::process::ChildStdin>,
) -> Result<()> {
    let ports = [
        stdout.map(|port| PollFd::new(port, PollFlags::IN)),
        stderr.map(|port| PollFd::new(port, PollFlags::IN)),
        stdin.map(|port| PollFd::new(port, PollFlags::OUT)),
    ];
    let mut fds: Vec<_> = ports.into_iter().flatten().collect();
    let timeout = Timespec {
        tv_sec: 0,
        tv_nsec: 10_000_000,
    };
    match poll(&mut fds, Some(&timeout)) {
        Ok(_) | Err(rustix::io::Errno::INTR) => Ok(()),
        Err(error) => Err(Error::new(
            Disposition::Unsupported,
            "linux_pipe",
            error.to_string(),
        )),
    }
}

pub(super) fn signal_group(child: &Child, signal: i32) -> bool {
    let signal = match signal {
        15 => Signal::TERM,
        9 => Signal::KILL,
        _ => return false,
    };
    kill_process_group(Pid::from_child(child), signal).is_ok()
}

pub(super) fn launch(
    executable: &str,
    argv: &[String],
    _files: &[File],
    limits: &Limits,
    address_space_bytes: Option<u64>,
) -> Result<Child> {
    supervised_command(executable, argv, limits, address_space_bytes)?
        .spawn()
        .map_err(|e| Error::new(Disposition::Unsupported, "supervised_launch", e.to_string()))
}

#[expect(
    unsafe_code,
    reason = "J-PLATFORM: set resource limits in the child before exec"
)]
fn supervised_command(
    executable: &str,
    argv: &[String],
    limits: &Limits,
    address_space_bytes: Option<u64>,
) -> Result<Command> {
    let address_space = address_space_bytes
        .filter(|bytes| *bytes > 0 && *bytes >= limits.memory_bytes && *bytes <= 8_589_934_592)
        .ok_or_else(|| {
            Error::invalid(
                "native_memory_envelope",
                "invalid Linux address-space bound",
            )
        })?;
    let cpu = limits.cpu_ms.div_ceil(1000);
    let private_data = limits.memory_bytes;
    let fsize = limits.spool_bytes;
    let mut command = Command::new(executable);
    command
        .args(argv)
        .process_group(0)
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // SAFETY: only stack values, setrlimit and errno are used after fork.
    unsafe {
        command.pre_exec(move || {
            for (resource, value) in [
                (Resource::Cpu, cpu),
                (Resource::As, address_space),
                (Resource::Data, private_data),
                (Resource::Fsize, fsize),
                (Resource::Core, 0),
            ] {
                setrlimit(
                    resource,
                    Rlimit {
                        current: Some(value),
                        maximum: Some(value),
                    },
                )?;
            }
            Ok(())
        });
    }
    Ok(command)
}

pub(super) fn random_nonce() -> Result<String> {
    use std::{fmt::Write, io::Read};
    let mut random = [0u8; 32];
    File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut random))
        .map_err(|_source| protocol("host nonce source unavailable"))?;
    let mut text = String::with_capacity(64);
    for byte in random {
        write!(text, "{byte:02x}").map_err(|_format| protocol("host nonce encoding"))?;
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

#[test]
fn trusted_process_has_its_own_group_and_an_empty_environment()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    let limits = Limits::bounded();
    let child = supervised_command("/usr/bin/env", &[], &limits, Some(1 << 30))?.spawn()?;
    // Signal 0 checks the group without interrupting the child.
    let grouped = rustix::process::test_kill_process_group(Pid::from_child(&child)).is_ok();
    let output = child.wait_with_output()?;
    assert!(grouped);
    assert!(output.status.success());
    assert!(output.stdout.is_empty() && output.stderr.is_empty());
    Ok(())
}
