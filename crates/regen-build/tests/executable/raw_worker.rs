// SPDX-License-Identifier: Apache-2.0
//! Explicitly compiled process-lifecycle fixture, never a format/parser oracle.
use std::{
    io::{Read, Write},
    time::Duration,
};
unsafe extern "C" {
    fn getrlimit(resource: i32, limit: *mut Rlimit) -> i32;
    fn mmap(
        address: *mut u8,
        size: usize,
        protection: i32,
        flags: i32,
        fd: i32,
        offset: i64,
    ) -> *mut u8;
    fn munmap(address: *mut u8, size: usize) -> i32;
}
#[repr(C)]
#[derive(Default)]
struct Rlimit {
    current: u64,
    maximum: u64,
}
fn check_limit(resource: i32, expected: u64) {
    let mut limit = Rlimit::default();
    // SAFETY: Rlimit has the Linux 64-bit C layout and lives through the call.
    assert_eq!(unsafe { getrlimit(resource, &mut limit) }, 0);
    assert_eq!(limit.current, expected);
    assert_eq!(limit.maximum, expected);
}
fn mapping(bytes: usize, writable: bool, succeeds: bool) {
    // SAFETY: request a fresh private anonymous mapping at a kernel-chosen address.
    // PROT_NONE separates address reservation from writable data admission.
    let address = unsafe {
        mmap(
            std::ptr::null_mut(),
            bytes,
            if writable { 3i32 } else { 0i32 },
            0x22i32,
            -1i32,
            0,
        )
    };
    if succeeds {
        assert_ne!(
            address as isize,
            -1,
            "mapping refused: {}",
            std::io::Error::last_os_error()
        );
        if writable {
            // SAFETY: both bytes lie inside the successful nonempty writable mapping.
            unsafe {
                address.write_volatile(7);
                address.add(bytes - 1).write_volatile(9);
            }
        }
        // SAFETY: release the original range exactly once after its last use.
        assert_eq!(unsafe { munmap(address, bytes) }, 0);
    } else {
        assert_eq!(
            address as isize, -1,
            "mapping crossed selected kernel boundary"
        );
        assert_eq!(std::io::Error::last_os_error().raw_os_error(), Some(12));
    }
}
fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("reverse") => {
            let mut bytes = Vec::new();
            std::io::stdin().read_to_end(&mut bytes).unwrap();
            bytes.reverse();
            std::io::stdout().write_all(&bytes).unwrap();
            std::io::stderr().write_all(b"untrusted\xffstderr").unwrap();
        }
        Some("reject") => {
            std::io::stdout()
                .write_all(b"{\"accepted\":false,\"prefix\":[1,2]}")
                .unwrap();
            std::io::stderr().write_all(b"rejected input").unwrap();
            std::process::exit(7);
        }
        Some("descendant") => {
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .arg("hold")
                .spawn()
                .unwrap();
            let pid = child.id();
            writeln!(std::io::stdout(), "{pid}").unwrap();
            std::io::stdout().flush().unwrap();
            // The root exits before the inherited pipe reaches EOF.
        }
        Some("introspection") => {
            assert_eq!(std::thread::spawn(|| 2 + 3).join().unwrap(), 5);
            assert_eq!(std::env::vars_os().count(), 0);
            std::io::stdout()
                .write_all(b"threads;empty-environment")
                .unwrap();
        }
        Some(mode @ ("memory-small-as" | "memory-large-as")) => {
            let large = mode == "memory-large-as";
            check_limit(9, if large { 2_147_483_648 } else { 268_435_456 });
            check_limit(2, 268_435_456);
            mapping(536_870_912, false, large);
            mapping(3_221_225_472, false, false);
            mapping(16_777_216, true, true);
            mapping(402_653_184, true, false);
            std::io::stdout()
                .write_all(b"reservation-and-private-data-enforced")
                .unwrap();
        }
        Some("memory-selected-data") => {
            let private_data = std::env::args().nth(2).unwrap().parse::<u64>().unwrap();
            assert!(matches!(private_data, 134_217_728 | 268_435_456));
            check_limit(9, 2_147_483_648);
            check_limit(2, private_data);
            mapping(201_326_592, true, private_data == 268_435_456);
            std::io::stdout()
                .write_all(b"effective-private-data-enforced")
                .unwrap();
        }
        Some("hold") => std::thread::sleep(Duration::from_secs(30)),
        Some("flood") => {
            let bytes = [b'x'; 65_536];
            loop {
                if std::io::stdout().write_all(&bytes).is_err() {
                    break;
                }
            }
        }
        _ => std::process::exit(2),
    }
}
