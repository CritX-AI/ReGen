// SPDX-License-Identifier: Apache-2.0
//! Filesystem barriers shared by the native persistence hosts.

use std::{fs::File, io, path::Path};

/// Flush an existing file without changing its contents.
pub fn sync_file(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    let file = File::options().write(true).open(path)?;
    #[cfg(not(windows))]
    let file = File::open(path)?;
    file.sync_all()
}

/// Fill `buf` with 32 bytes from the operating system's cryptographic RNG.
///
/// # Errors
/// Returns an I/O error if the operating system cannot supply 32 random bytes.
pub fn os_entropy(buf: &mut [u8; 32]) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::{ffi::c_void, ptr::null_mut};
        #[link(name = "bcrypt")]
        #[expect(unsafe_code, reason = "J-PLATFORM: declare the Windows system RNG")]
        // SAFETY: the signature matches the Windows system ABI and takes a counted byte buffer.
        unsafe extern "system" {
            fn BCryptGenRandom(
                algorithm: *mut c_void,
                buffer: *mut u8,
                length: u32,
                flags: u32,
            ) -> i32;
        }
        #[expect(
            unsafe_code,
            reason = "J-PLATFORM: fill a 32-byte stack buffer from BCryptGenRandom"
        )]
        // SAFETY: flags = 2 (BCRYPT_USE_SYSTEM_PREFERRED_RNG) accepts a null algorithm handle and buf holds 32 writable bytes.
        let status = unsafe { BCryptGenRandom(null_mut(), buf.as_mut_ptr(), 32, 2) };
        if status < 0 {
            return Err(io::Error::other("BCryptGenRandom failed"));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        use std::io::Read;
        File::open("/dev/urandom")?.read_exact(buf)
    }
}

/// Request an OS flush of an existing directory's namespace changes.
///
/// On Windows this requires NTFS: other filesystems can acknowledge the
/// request without persisting those changes. Success is the OS's
/// acknowledgment, not an independent check of power-loss durability.
pub fn sync_directory(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    let directory = {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        // Opening a Windows directory needs backup semantics; flushing needs write access.
        File::options()
            .read(true)
            .write(true)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)?
    };
    #[cfg(not(windows))]
    let directory = File::open(path)?;
    if !directory.metadata()?.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotADirectory,
            "directory flush requires a directory",
        ));
    }
    #[cfg(windows)]
    require_ntfs(&directory)?;
    directory.sync_all()
}
#[cfg(windows)]
fn require_ntfs(directory: &File) -> io::Result<()> {
    use std::{
        os::windows::io::{AsRawHandle, RawHandle},
        ptr::null_mut,
    };

    #[expect(
        unsafe_code,
        reason = "J-PLATFORM: declare the Windows volume query for an open handle"
    )]
    // SAFETY: the signature matches the kernel32 system ABI (HANDLE, DWORDs, UTF-16 buffers and BOOL).
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetVolumeInformationByHandleW(
            file: RawHandle,
            volume_name: *mut u16,
            volume_name_size: u32,
            serial_number: *mut u32,
            maximum_component_length: *mut u32,
            flags: *mut u32,
            filesystem_name: *mut u16,
            filesystem_name_size: u32,
        ) -> i32;
    }

    let mut name = [0u16; 261]; // MAX_PATH + 1 UTF-16 code units.
    #[expect(
        unsafe_code,
        reason = "J-PLATFORM: check the filesystem of the same directory handle we flush"
    )]
    // SAFETY: the directory handle remains open, name is writable for the supplied length,
    // and all other outputs are optional.
    let ok = unsafe {
        GetVolumeInformationByHandleW(
            directory.as_raw_handle(),
            null_mut(),
            0,
            null_mut(),
            null_mut(),
            null_mut(),
            name.as_mut_ptr(),
            name.len() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    // MS-FSA §2.1.5.7 note 80: other filesystems can report success without persisting the directory.
    if !name.starts_with(&[b'N' as u16, b'T' as u16, b'F' as u16, b'S' as u16, 0]) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Windows directory flush requires NTFS",
        ));
    }
    Ok(())
}
