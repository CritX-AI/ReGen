// SPDX-License-Identifier: Apache-2.0
//! Authored Windows x86_64 trusted-process backend; not a filesystem/network
//! sandbox or pinned-load profile. Job limits/containment fail closed. The
//! caller must explicitly select windows-job-trusted/1, never a silent fallback.
use regen_core::{
    Error, Result,
    contracts::{Disposition, Limits},
};
use std::{
    collections::BTreeMap,
    ffi::c_void,
    io::{self, Read, Write},
    os::windows::{io::AsRawHandle, process::CommandExt},
    process::{Child, Command, Stdio},
    sync::{
        LazyLock, Mutex,
        mpsc::{self, Receiver, SyncSender, TryRecvError},
    },
    thread,
};
type Handle = *mut c_void;
#[link(name = "kernel32")]
#[expect(unsafe_code, reason = "J-PLATFORM: declare kernel32 supervision calls")]
// SAFETY: The declarations use the system ABI; the job and thread records below use C layout.
unsafe extern "system" {
    fn CreateJobObjectW(attributes: *const c_void, name: *const u16) -> Handle;
    fn SetInformationJobObject(
        job: Handle,
        class: u32,
        information: *const c_void,
        length: u32,
    ) -> i32;
    fn AssignProcessToJobObject(job: Handle, process: Handle) -> i32;
    fn TerminateJobObject(job: Handle, code: u32) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
    fn CreateToolhelp32Snapshot(flags: u32, process: u32) -> Handle;
    fn Thread32First(snapshot: Handle, entry: *mut ThreadEntry) -> i32;
    fn Thread32Next(snapshot: Handle, entry: *mut ThreadEntry) -> i32;
    fn OpenThread(access: u32, inherit: i32, id: u32) -> Handle;
    fn ResumeThread(thread: Handle) -> u32;
}
#[link(name = "bcrypt")]
#[expect(unsafe_code, reason = "J-PLATFORM: declare the system RNG")]
// SAFETY: The signature matches the system ABI and uses a counted byte buffer.
unsafe extern "system" {
    fn BCryptGenRandom(algorithm: Handle, buffer: *mut u8, length: u32, flags: u32) -> i32;
}
#[repr(C)]
struct Basic {
    process_time: i64,
    job_time: i64,
    flags: u32,
    min_working: usize,
    max_working: usize,
    active: u32,
    affinity: usize,
    priority: u32,
    scheduling: u32,
}
#[repr(C)]
struct IoCounters {
    read_ops: u64,
    write_ops: u64,
    other_ops: u64,
    read_bytes: u64,
    write_bytes: u64,
    other_bytes: u64,
}
#[repr(C)]
struct Extended {
    basic: Basic,
    io: IoCounters,
    process_memory: usize,
    job_memory: usize,
    peak_process: usize,
    peak_job: usize,
}
#[repr(C)]
struct ThreadEntry {
    size: u32,
    usage: u32,
    id: u32,
    owner: u32,
    base: i32,
    delta: i32,
    flags: u32,
}
struct Owned(usize);
impl Drop for Owned {
    fn drop(&mut self) {
        #[expect(unsafe_code, reason = "J-PLATFORM: release the owned handle")]
        // SAFETY: Owned is constructed only from successful handle returns and closes the handle once.
        unsafe {
            CloseHandle(self.0 as Handle);
        }
    }
}
fn jobs() -> &'static Mutex<BTreeMap<u32, Owned>> {
    static JOBS: LazyLock<Mutex<BTreeMap<u32, Owned>>> =
        LazyLock::new(|| Mutex::new(BTreeMap::new()));
    &JOBS
}
fn os_error() -> Error {
    Error::new(
        Disposition::Unsupported,
        "windows_job",
        io::Error::last_os_error().to_string(),
    )
}
pub(super) fn launch(
    executable: &str,
    argv: &[String],
    _files: &[std::fs::File],
    limits: &Limits,
    address_space_bytes: Option<u64>,
) -> Result<Child> {
    if address_space_bytes.is_some() {
        return Err(Error::invalid(
            "native_memory_envelope",
            "Windows Job profile requires null address-space bound",
        ));
    }
    if limits.queue_bytes < 262_144 {
        return Err(Error::limit("Windows bounded pipe worker storage"));
    }
    #[expect(unsafe_code, reason = "J-PLATFORM: create a job")]
    // SAFETY: Both optional input pointers are null: default security and no name.
    let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if raw.is_null() {
        return Err(os_error());
    }
    let job = Owned(raw as usize);
    let info = Extended {
        basic: Basic {
            process_time: 0,
            job_time: (limits.cpu_ms * 10_000) as i64,
            flags: 0x2000 | 0x200 | 0x4 | 0x8 | 0x400,
            min_working: 0,
            max_working: 0,
            active: 32,
            affinity: 0,
            priority: 0,
            scheduling: 0,
        },
        io: IoCounters {
            read_ops: 0,
            write_ops: 0,
            other_ops: 0,
            read_bytes: 0,
            write_bytes: 0,
            other_bytes: 0,
        },
        process_memory: 0,
        job_memory: limits.memory_bytes as usize,
        peak_process: 0,
        peak_job: 0,
    };
    #[expect(unsafe_code, reason = "J-PLATFORM: install job limits")]
    // SAFETY: The job remains owned and info is a live C-layout extended-limit record of the given size.
    if unsafe {
        SetInformationJobObject(
            raw,
            9,
            &info as *const Extended as *const c_void,
            std::mem::size_of::<Extended>() as u32,
        )
    } == 0
    {
        return Err(os_error());
    }
    let mut command = Command::new(executable);
    // Suspended until assigned to a non-breakaway kill-on-close job. No child
    // code runs in the gap between CreateProcess and job assignment.
    command
        .args(argv)
        .env_clear()
        .current_dir(
            std::path::Path::new(executable)
                .parent()
                .ok_or_else(|| Error::invalid("runtime_path", "execution parent"))?,
        )
        .creation_flags(0x4 | 0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|e| Error::new(Disposition::Unsupported, "windows_launch", e.to_string()))?;
    let start = (|| -> Result<()> {
        #[expect(unsafe_code, reason = "J-PLATFORM: confine the suspended child")]
        // SAFETY: Both handles are held by their owners across the call.
        if unsafe { AssignProcessToJobObject(raw, child.as_raw_handle()) } == 0 {
            return Err(os_error());
        }
        #[expect(unsafe_code, reason = "J-PLATFORM: enumerate threads")]
        // SAFETY: TH32CS_SNAPTHREAD takes scalar arguments; the result is checked before use.
        let snapshot = unsafe { CreateToolhelp32Snapshot(4, 0) };
        if snapshot as isize == -1 {
            return Err(os_error());
        }
        let _snapshot = Owned(snapshot as usize);
        let mut entry = ThreadEntry {
            size: std::mem::size_of::<ThreadEntry>() as u32,
            usage: 0,
            id: 0,
            owner: 0,
            base: 0,
            delta: 0,
            flags: 0,
        };
        #[expect(unsafe_code, reason = "J-PLATFORM: read the first thread")]
        // SAFETY: The live snapshot writes to a C-layout THREADENTRY32 with its size initialized.
        let mut found = unsafe { Thread32First(snapshot, &mut entry) } != 0;
        while found {
            if entry.owner == child.id() {
                #[expect(unsafe_code, reason = "J-PLATFORM: open the suspended thread")]
                // SAFETY: The thread ID came from the snapshot; access requests suspend/resume only.
                let thread = unsafe { OpenThread(2, 0, entry.id) };
                if thread.is_null() {
                    return Err(os_error());
                }
                let _thread = Owned(thread as usize);
                #[expect(unsafe_code, reason = "J-PLATFORM: resume the confined thread")]
                // SAFETY: The checked thread handle remains owned until the call returns.
                if unsafe { ResumeThread(thread) } == u32::MAX {
                    return Err(os_error());
                }
                return Ok(());
            }
            #[expect(unsafe_code, reason = "J-PLATFORM: read the next thread")]
            // SAFETY: The snapshot and writable THREADENTRY32 outlive the call.
            let next = unsafe { Thread32Next(snapshot, &mut entry) } != 0;
            found = next;
        }
        Err(Error::new(
            Disposition::Unsupported,
            "windows_primary_thread",
            "suspended primary thread unavailable",
        ))
    })();
    if let Err(e) = start {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e);
    }
    jobs()
        .lock()
        .map_err(|_| {
            Error::new(
                Disposition::ProviderError,
                "windows_job",
                "job custody lock poisoned",
            )
        })?
        .insert(child.id(), job);
    Ok(child)
}
pub(super) fn signal_group(child: &Child, signal: i32) -> bool {
    if signal == 9 || signal == 15 {
        if let Ok(jobs) = jobs().lock() {
            if let Some(job) = jobs.get(&child.id()) {
                #[expect(unsafe_code, reason = "J-PLATFORM: terminate the owned job")]
                // SAFETY: The job handle remains in the map under the held lock.
                return unsafe { TerminateJobObject(job.0 as Handle, 1) != 0 };
            }
        }
    }
    false
}
pub(super) fn finish(child: &Child) {
    if let Ok(mut jobs) = jobs().lock() {
        jobs.remove(&child.id());
    }
}
pub(super) fn random_nonce() -> Result<String> {
    let mut bytes = [0u8; 32];
    #[expect(unsafe_code, reason = "J-PLATFORM: fill nonce from the system RNG")]
    // SAFETY: System-preferred mode takes a null algorithm and the array holds 32 writable bytes.
    if unsafe { BCryptGenRandom(std::ptr::null_mut(), bytes.as_mut_ptr(), 32, 2) } < 0 {
        return Err(os_error());
    }
    const HEX: &[u8] = b"0123456789abcdef";
    let mut text = String::with_capacity(64);
    for b in bytes {
        text.push(HEX[(b >> 4) as usize] as char);
        text.push(HEX[(b & 15) as usize] as char);
    }
    Ok(text)
}
// Anonymous Windows pipes are blocking. Dedicated finite workers own them;
// protocol/cancellation remains on the host event loop. Fixed reusable buffers
// and bounded channels prevent queue growth when either pipe blocks.
pub(super) trait AsRawFd {
    fn as_raw_fd(&self) -> i32 {
        0
    }
}
pub(super) struct ReadPort {
    ready: Receiver<io::Result<Vec<u8>>>,
    pool: SyncSender<Vec<u8>>,
    current: Vec<u8>,
    position: usize,
    eof: bool,
}
impl AsRawFd for ReadPort {}
impl Read for ReadPort {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.position == self.current.len() {
            if !self.current.is_empty() {
                let mut used = std::mem::take(&mut self.current);
                used.clear();
                let _ = self.pool.try_send(used);
                self.position = 0;
            }
            if self.eof {
                return Ok(0);
            }
            match self.ready.try_recv() {
                Ok(Ok(bytes)) => {
                    if bytes.is_empty() {
                        self.eof = true;
                        return Ok(0);
                    }
                    self.current = bytes;
                }
                Ok(Err(e)) => return Err(e),
                Err(TryRecvError::Empty) => return Err(io::ErrorKind::WouldBlock.into()),
                Err(TryRecvError::Disconnected) => {
                    self.eof = true;
                    return Ok(0);
                }
            }
        }
        let count = out.len().min(self.current.len() - self.position);
        out[..count].copy_from_slice(&self.current[self.position..self.position + count]);
        self.position += count;
        Ok(count)
    }
}
fn reader(mut input: impl Read + Send + 'static, size: usize) -> ReadPort {
    let (ready_tx, ready) = mpsc::sync_channel(2);
    let (pool, pool_rx) = mpsc::sync_channel::<Vec<u8>>(2);
    pool.send(Vec::with_capacity(size))
        .expect("new bounded buffer pool");
    pool.send(Vec::with_capacity(size))
        .expect("new bounded buffer pool");
    thread::spawn(move || {
        while let Ok(mut bytes) = pool_rx.recv() {
            bytes.resize(size, 0);
            let read = loop {
                match input.read(&mut bytes) {
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    result => break result,
                }
            };
            match read {
                Ok(n) => {
                    bytes.truncate(n);
                    if ready_tx.send(Ok(bytes)).is_err() || n == 0 {
                        break;
                    }
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                    break;
                }
            }
        }
    });
    ReadPort {
        ready,
        pool,
        current: Vec::new(),
        position: 0,
        eof: false,
    }
}
pub(super) struct WritePort {
    send: SyncSender<Vec<u8>>,
    done: Receiver<(Vec<u8>, io::Result<()>)>,
    spare: Vec<u8>,
    in_flight: bool,
}
impl AsRawFd for WritePort {}
impl Write for WritePort {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.in_flight {
            let (mut buffer, result) = self.done.try_recv().map_err(|e| match e {
                TryRecvError::Empty => io::ErrorKind::WouldBlock,
                TryRecvError::Disconnected => io::ErrorKind::BrokenPipe,
            })?;
            let count = buffer.len();
            buffer.clear();
            self.spare = buffer;
            self.in_flight = false;
            result?;
            return Ok(count);
        }
        let n = bytes.len().min(65_536);
        self.spare.extend_from_slice(&bytes[..n]);
        self.send
            .try_send(std::mem::take(&mut self.spare))
            .map_err(|_| io::ErrorKind::BrokenPipe)?;
        self.in_flight = true;
        Err(io::ErrorKind::WouldBlock.into())
    }
    fn flush(&mut self) -> io::Result<()> {
        if self.in_flight {
            Err(io::ErrorKind::WouldBlock.into())
        } else {
            Ok(())
        }
    }
}
pub(super) fn writer(mut output: impl Write + Send + 'static) -> WritePort {
    let (send, receive) = mpsc::sync_channel::<Vec<u8>>(1);
    let (done_tx, done) = mpsc::sync_channel(1);
    thread::spawn(move || {
        while let Ok(bytes) = receive.recv() {
            let result = output.write_all(&bytes);
            let failed = result.is_err();
            if done_tx.send((bytes, result)).is_err() || failed {
                break;
            }
        }
    });
    WritePort {
        send,
        done,
        spare: Vec::with_capacity(65_536),
        in_flight: false,
    }
}
pub(super) fn pipes(child: &mut Child) -> Result<(WritePort, ReadPort, ReadPort)> {
    let input = child
        .stdin
        .take()
        .ok_or_else(|| Error::new(Disposition::ProviderError, "pipe", "stdin"))?;
    let output = child
        .stdout
        .take()
        .ok_or_else(|| Error::new(Disposition::ProviderError, "pipe", "stdout"))?;
    let error = child
        .stderr
        .take()
        .ok_or_else(|| Error::new(Disposition::ProviderError, "pipe", "stderr"))?;
    Ok((writer(input), reader(output, 65_536), reader(error, 4096)))
}
pub(super) fn drained(port: &mut WritePort) -> bool {
    if port.in_flight {
        match port.done.try_recv() {
            Ok((mut buffer, _)) => {
                buffer.clear();
                port.spare = buffer;
                port.in_flight = false;
            }
            Err(TryRecvError::Disconnected) => port.in_flight = false,
            Err(TryRecvError::Empty) => return false,
        }
    }
    true
}
pub(super) fn nonblocking(_: &impl AsRawFd) -> Result<()> {
    Ok(())
}
pub(super) struct PollFd {
    pub fd: i32,
    pub events: i16,
    pub revents: i16,
}
pub(super) const IN: i16 = 1;
pub(super) const OUT: i16 = 4;
pub(super) fn wait(fds: &mut [PollFd]) -> Result<()> {
    for f in fds {
        let _ = (f.fd, f.events, f.revents);
    }
    thread::sleep(std::time::Duration::from_millis(1));
    Ok(())
}

#[cfg(test)]
#[test]
fn system_nonce_is_a_hex_digest() -> Result<()> {
    let nonce = random_nonce()?;
    assert_eq!(nonce.len(), 64);
    assert!(nonce.bytes().all(|b| b.is_ascii_hexdigit()));
    Ok(())
}
