// SPDX-License-Identifier: Apache-2.0
use std::{fs::File, io, path::Path};

#[cfg(unix)]
pub(in crate::host) fn available(path: &Path) -> io::Result<u64> {
    stream_available(path, None)
}

#[cfg(unix)]
pub(in crate::host) fn stream_available(path: &Path, file: Option<&File>) -> io::Result<u64> {
    let stat = if let Some(file) = file {
        rustix::fs::fstatvfs(file)?
    } else {
        #[cfg(test)]
        super::meter::SPACE_OPENS.set(super::meter::SPACE_OPENS.get() + 1);
        rustix::fs::fstatvfs(File::open(path)?)?
    };
    Ok(stat.f_bavail.saturating_mul(stat.f_frsize))
}

#[cfg(not(unix))]
pub(in crate::host) fn stream_available(path: &Path, _: Option<&File>) -> io::Result<u64> {
    available(path)
}

#[cfg(not(any(unix, windows)))]
pub(in crate::host) fn available(_: &Path) -> io::Result<u64> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "no native output filesystem capacity query",
    ))
}

#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "GetDiskFreeSpaceExW reports the bytes available to this caller"
)]
pub(in crate::host) fn available(path: &Path) -> io::Result<u64> {
    use std::{os::windows::ffi::OsStrExt, ptr::null_mut};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(
            path: *const u16,
            available: *mut u64,
            total: *mut u64,
            free: *mut u64,
        ) -> i32;
    }
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut bytes = 0;
    // SAFETY: path is terminated and bytes is a live writable ULARGE_INTEGER.
    if unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &raw mut bytes, null_mut(), null_mut()) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(bytes)
    }
}

/// Number of staged files (copies and generated products) that share one sync.
/// Each file sync commits the filesystem's log and flushes the device; one
/// filesystem sync does that once for all of them.
pub(in crate::host) const FILESYSTEM_SYNC_FILES: usize = 8;

/// A handle for `filesystem_sync`, where one sync of the whole filesystem is
/// sound: Linux 5.8 or later, where `syncfs` reports every writeback error on the
/// filesystem since this handle was opened, and a filesystem type on which
/// installation has been tested (Btrfs). Open it before any staged data is written.
#[cfg(target_os = "linux")]
pub(super) fn filesystem_sync_handle(directory: &Path) -> Option<File> {
    const TESTED: &[i128] = &[0x9123_683e]; // BTRFS_SUPER_MAGIC
    let release = std::fs::read_to_string("/proc/sys/kernel/osrelease").ok()?;
    let mut numbers = release
        .trim()
        .split(|c: char| !c.is_ascii_digit())
        .map(str::parse::<u32>);
    let version = (numbers.next()?.ok()?, numbers.next()?.ok()?);
    if version < (5, 8) {
        return None;
    }
    let file = File::open(directory).ok()?;
    rustix::fs::fstatfs(&file)
        .is_ok_and(|s| TESTED.contains(&i128::from(s.f_type)))
        .then_some(file)
}
#[cfg(not(target_os = "linux"))]
pub(super) fn filesystem_sync_handle(_: &Path) -> Option<File> {
    None
}

/// Sync the filesystem that holds `stage` with one call, if the handle allows
/// it and `stage` is on the handle's filesystem. False: sync file by file.
#[cfg(target_os = "linux")]
pub(super) fn filesystem_sync(handle: Option<&File>, stage: &Path) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    let Some(handle) = handle else {
        return Ok(false);
    };
    if handle.metadata()?.dev() != std::fs::symlink_metadata(stage)?.dev() {
        return Ok(false);
    }
    #[cfg(test)]
    if super::meter::SYNC_ERROR.get() {
        return Err(io::Error::other("filesystem sync failed"));
    }
    rustix::fs::syncfs(handle)?;
    #[cfg(test)]
    super::meter::filesystem_synced();
    Ok(true)
}
#[cfg(not(target_os = "linux"))]
pub(super) fn filesystem_sync(_: Option<&File>, _: &Path) -> io::Result<bool> {
    Ok(false)
}

#[cfg(target_os = "linux")]
#[expect(
    unsafe_code,
    reason = "FICLONE isolates a new file without copying its extents"
)]
pub(super) fn try_clone(source: &File, path: &Path) -> io::Result<bool> {
    use std::{
        ffi::{c_int, c_ulong},
        os::fd::AsRawFd,
    };
    unsafe extern "C" {
        fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
    }
    let target = File::create_new(path)?;
    // SAFETY: FICLONE takes an integer source descriptor; both files are live for the call.
    if unsafe { ioctl(target.as_raw_fd(), 0x4004_9409, source.as_raw_fd()) } == 0 {
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    drop(target);
    std::fs::remove_file(path)?;
    // EXDEV, EINVAL, ENOTTY, ENOSYS, EOPNOTSUPP: this pair cannot be cloned.
    if matches!(error.raw_os_error(), Some(18 | 22 | 25 | 38 | 95)) {
        Ok(false)
    } else {
        Err(error)
    }
}

#[cfg(target_os = "macos")]
#[expect(
    unsafe_code,
    reason = "fclonefileat clones from the already checked descriptor"
)]
pub(super) fn try_clone(source: &File, path: &Path) -> io::Result<bool> {
    use std::{
        ffi::{CString, c_char, c_int},
        os::{fd::AsRawFd, unix::ffi::OsStrExt},
    };
    unsafe extern "C" {
        fn fclonefileat(src: c_int, dir: c_int, path: *const c_char, flags: u32) -> c_int;
    }
    let path = CString::new(path.as_os_str().as_bytes())?;
    // SAFETY: source is held, the destination is absolute and NUL-terminated (dir is ignored).
    if unsafe { fclonefileat(source.as_raw_fd(), -2, path.as_ptr(), 0) } == 0 {
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    if matches!(error.raw_os_error(), Some(18 | 22 | 45 | 102)) {
        Ok(false)
    } else {
        Err(error)
    }
}

// Windows streams until extent cloning has been exercised on a supporting volume.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(super) fn try_clone(_: &File, _: &Path) -> io::Result<bool> {
    Ok(false)
}

#[cfg(not(target_os = "linux"))]
pub(super) fn stream_writer(file: &File) -> impl io::Write + '_ {
    file
}

#[cfg(target_os = "linux")]
pub(super) fn stream_writer(file: &File) -> impl io::Write + '_ {
    struct Writer<'a> {
        file: &'a File,
        written: u64,
        submitted: u64,
        supported: bool,
    }
    impl io::Write for Writer<'_> {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            let n = self.file.write(buf)?;
            self.written += n as u64;
            let length = self.written - self.submitted;
            if self.supported && length >= 16 * 1024 * 1024 {
                self.supported = writeback(self.file, self.submitted, length)?;
                self.submitted = self.written;
            }
            Ok(n)
        }
        fn flush(&mut self) -> io::Result<()> {
            self.file.flush()
        }
    }
    Writer {
        file,
        written: 0,
        submitted: 0,
        supported: true,
    }
}

// Submit dirty data while later bytes are hashed. No wait and no durability
// claim here: installation still fsyncs the complete file before the swap.
#[cfg(target_os = "linux")]
#[expect(
    unsafe_code,
    reason = "Linux asynchronous range writeback on a live file descriptor"
)]
fn writeback(file: &File, offset: u64, length: u64) -> io::Result<bool> {
    use std::{
        ffi::{c_int, c_uint},
        os::fd::AsRawFd,
    };
    unsafe extern "C" {
        fn sync_file_range(fd: c_int, offset: i64, length: i64, flags: c_uint) -> c_int;
    }
    let (Ok(start), Ok(count)) = (i64::try_from(offset), i64::try_from(length)) else {
        return Ok(false);
    };
    // SAFETY: fd is borrowed for this call and both offsets fit off64_t. WRITE
    // submits the range without waiting for completion or flushing metadata.
    if unsafe { sync_file_range(file.as_raw_fd(), start, count, 2) } == 0 {
        #[cfg(test)]
        super::meter::WRITEBACK.set(super::meter::WRITEBACK.get() + length);
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    if matches!(
        error.kind(),
        io::ErrorKind::InvalidInput | io::ErrorKind::Unsupported | io::ErrorKind::PermissionDenied
    ) {
        Ok(false)
    } else {
        Err(error)
    }
}
