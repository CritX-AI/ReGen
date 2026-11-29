// SPDX-License-Identifier: Apache-2.0
//! Explicitly compiled process-lifecycle fixture, never a format/parser oracle.
use std::{
    io::{Read, Write},
    time::Duration,
};
unsafe extern "C" {
    fn fork() -> i32;
    fn getppid() -> i32;
    fn syscall(number: i64, ...) -> i64;
}
#[repr(C)]
#[derive(Default)]
struct Rlimit {
    current: u64,
    maximum: u64,
}
fn check_limit(resource: i32, expected: u64) {
    let mut limit = Rlimit::default();
    assert_eq!(unsafe { syscall(97, resource, &mut limit as *mut Rlimit) }, 0);
    assert_eq!(limit.current, expected);
    assert_eq!(limit.maximum, expected);
}
fn mapping(bytes: usize, writable: bool, succeeds: bool) {
    // Linux x86-64 mmap/munmap, private anonymous reservation. PROT_NONE
    // separates address reservation from private writable data admission.
    let address = unsafe {
        syscall(
            9,
            std::ptr::null::<u8>(),
            bytes,
            if writable { 3i32 } else { 0i32 },
            0x22i32,
            -1i32,
            0usize,
        )
    };
    if succeeds {
        assert_ne!(address, -1, "mapping refused: {}", std::io::Error::last_os_error());
        if writable {
            unsafe {
                (address as *mut u8).write_volatile(7);
                (address as *mut u8).add(bytes - 1).write_volatile(9);
            }
        }
        assert_eq!(unsafe { syscall(11, address as *mut u8, bytes) }, 0);
    } else {
        assert_eq!(address, -1, "mapping crossed selected kernel boundary");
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
            // Single-threaded fixture; fork inherits the already-confined
            // process group and pipes without the denied clone3 spawn path.
            let pid = unsafe { fork() };
            assert!(pid >= 0, "fork failed");
            if pid == 0 {
                std::thread::sleep(Duration::from_secs(30));
                return;
            }
            writeln!(std::io::stdout(), "{pid}").unwrap();
            std::io::stdout().flush().unwrap();
            // The root exits before the inherited pipe reaches EOF.
        }
        Some("introspection") => {
            assert_eq!(std::thread::spawn(|| 2 + 3).join().unwrap(), 5);
            let maps = std::fs::read_to_string("/proc/self/maps").unwrap();
            assert!(maps.contains(std::env::current_exe().unwrap().to_str().unwrap()));
            assert!(maps.contains("[stack]"));
            let parent = unsafe { getppid() };
            for path in [
                format!("/proc/{parent}/maps"),
                "/proc/self/mem".into(),
                "/proc/version".into(),
            ] {
                assert_eq!(
                    std::fs::File::open(path).unwrap_err().kind(),
                    std::io::ErrorKind::PermissionDenied
                );
            }
            assert_eq!(unsafe { syscall(435, std::ptr::null::<u8>(), 0usize) }, -1);
            assert_eq!(std::io::Error::last_os_error().raw_os_error(), Some(38));
            let child = unsafe { syscall(56, 0x10000000u64 | 17, 0usize, 0usize, 0usize, 0usize) };
            if child == 0 {
                std::process::exit(81);
            }
            assert_eq!(child, -1);
            assert_eq!(std::io::Error::last_os_error().raw_os_error(), Some(1));
            assert_eq!(
                std::fs::File::open("/etc/passwd").unwrap_err().kind(),
                std::io::ErrorKind::PermissionDenied
            );
            assert_eq!(
                std::net::TcpListener::bind("127.0.0.1:0").unwrap_err().kind(),
                std::io::ErrorKind::PermissionDenied
            );
            for number in [109i64, 112i64] {
                assert_eq!(unsafe { syscall(number, 0i32, 0i32) }, -1);
                assert_eq!(std::io::Error::last_os_error().raw_os_error(), Some(1));
            }
            std::io::stdout()
                .write_all(b"root-maps-only;threads;namespace-denied")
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
            std::io::stdout().write_all(b"effective-private-data-enforced").unwrap();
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
