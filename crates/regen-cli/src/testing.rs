// SPDX-License-Identifier: Apache-2.0
//! Integration test entry points. Keep the fixture root and output capture local
//! to one invocation. Tests of real stdio and process state use the binary.
use super::*;
use std::cell::RefCell;
use std::ffi::OsString;

#[derive(Default)]
struct Streams {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}
thread_local! {
    static CAPTURE: RefCell<Option<Streams>> = const { RefCell::new(None) };
}

pub(super) fn capture_notice(line: std::fmt::Arguments<'_>) -> bool {
    CAPTURE.with_borrow_mut(|capture| {
        capture
            .as_mut()
            .is_some_and(|streams| writeln!(streams.stderr, "{line}").is_ok())
    })
}

pub(super) fn with_stdout(write: impl FnOnce(&mut dyn Write) -> Result<()>) -> Result<()> {
    CAPTURE.with_borrow_mut(|capture| match capture {
        Some(streams) => write(&mut streams.stdout),
        None => write(&mut io::stdout().lock()),
    })
}

fn invoke(raw: Vec<OsString>, directory: Option<&Path>) -> (u8, Vec<u8>, Vec<u8>) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            CAPTURE.set(None);
        }
    }
    CAPTURE.set(Some(Streams::default()));
    let _reset = Reset;
    let code = execute(raw, directory);
    let streams = CAPTURE.take().unwrap_or_default();
    (code, streams.stdout, streams.stderr)
}

fn execute(raw: Vec<OsString>, directory: Option<&Path>) -> u8 {
    #[cfg(feature = "documentation")]
    if let [command, arguments @ ..] = raw.as_slice()
        && command == "documentation"
    {
        return documentation::run(arguments).map_or_else(|e| failure_code(e, false), |()| 0);
    }
    let json = raw.iter().any(|v| v == "--json");
    let parsed = (|| {
        let values = raw
            .into_iter()
            .map(|value| {
                value.into_string().map_err(|_argument| {
                    Error::invalid("usage", "CLI arguments must be valid UTF-8")
                })
            })
            .collect::<Result<_>>()?;
        let mut args = Args::parse(values)?;
        let reads_files = match args.command.as_str() {
            "capabilities" => false,
            "model" => args.values.contains_key("--check"),
            _ => true,
        };
        if let Some(directory) = directory
            && reads_files
        {
            let root = directory.join(args.root_path());
            let root = root
                .to_str()
                .ok_or_else(|| Error::invalid("usage", "non-UTF-8 test root"))?;
            args.values.insert("--root".into(), root.into());
        }
        Ok(args)
    })();
    deliver(parsed, json)
}

#[cfg(feature = "mcp")]
fn serve(root: Option<HostRoot>, input: io::PipeReader, output: io::PipeWriter) -> u8 {
    mcp_cli::serve(io::BufReader::new(input), output, root)
}

// Cargo supplies CARGO_BIN_EXE_regen only to integration targets. The mixed
// suites also exercise real stdio, environment changes and working directories.
// Cargo may keep the test executable in a separate build directory.
fn binary() -> &'static Path {
    static PROGRAM: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    PROGRAM.get_or_init(|| {
        let mut profile = std::env::current_exe().unwrap_or_default();
        while !profile.ends_with("deps") && !profile.ends_with("build") {
            assert!(profile.pop(), "missing Cargo test profile");
        }
        profile.pop();
        let name = format!("regen{}", std::env::consts::EXE_SUFFIX);
        let sibling = profile.join(&name);
        if sibling.is_file() {
            return sibling;
        }
        let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let prof_name = profile.file_name().unwrap_or_default();
        let triple = profile
            .parent()
            .and_then(Path::file_name)
            .filter(|t| *t != "target");
        let in_target = |base: &Path| {
            if let Some(triple) = triple {
                let program = base.join(triple).join(prof_name).join(&name);
                if program.is_file() {
                    return program;
                }
            }
            base.join(prof_name).join(&name)
        };
        if let Some(target) = std::env::var_os("CARGO_TARGET_DIR") {
            let program = in_target(&workspace.join(target));
            if program.is_file() {
                return program;
            }
        }

        // Cargo and nextest expose --target-dir through the test's library
        // search path even when CARGO_TARGET_DIR is unset.
        for key in ["LD_LIBRARY_PATH", "DYLD_FALLBACK_LIBRARY_PATH", "PATH"] {
            let Some(paths) = std::env::var_os(key) else {
                continue;
            };
            for dir in std::env::split_paths(&paths) {
                if dir.ends_with("deps") || dir.file_name() == Some(prof_name) {
                    for base in dir.ancestors().take(2) {
                        let program = base.join(&name);
                        if program.is_file() {
                            return program;
                        }
                    }
                }
            }
        }
        in_target(&workspace.join("target"))
    })
}

#[path = "../tests/in_process/compact_records.rs"]
mod compact_records;
#[path = "../tests/support/in_process.rs"]
mod in_process;
#[path = "../tests/in_process/incremental.rs"]
mod incremental;
#[path = "../tests/in_process/mcp.rs"]
mod mcp;
#[cfg(feature = "mcp")]
#[path = "../tests/support/mcp_connection.rs"]
mod mcp_connection;
#[path = "../tests/in_process/mcp_parity.rs"]
mod mcp_parity;
#[path = "../tests/in_process/measure_levels.rs"]
mod measure_levels;
#[cfg(feature = "mcp")]
#[path = "../tests/support/sets.rs"]
mod sets;
#[path = "../tests/in_process/site.rs"]
mod site;
#[path = "../tests/in_process/skills.rs"]
mod skills;
