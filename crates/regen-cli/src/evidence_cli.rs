// SPDX-License-Identifier: Apache-2.0
//! `regen evidence list|read|unpack`: the three commands that read a run record
//! (`regen-evidence.zip`) through `regen_core::evidence::read`.
//!
//! Each command copies the record file once into a private spool while hashing it, and opens
//! that spool: the length and SHA-256 a command prints are those of the bytes that were opened.
//! What a successful command means is stated once, in the command reference
//! (`docs/agents/cli.md`, "What a successful list, read and unpack mean"), in the words of the
//! contract's section "What opening a record establishes"; no output calls a record, a stage or
//! a member verified, checked or complete.
use super::*;

/// The one JSON document of `regen evidence list --json`. ReGen's own name, registered nowhere.
pub(super) const LIST_FORMAT: &str = "regen.evidence-list/1";

/// Only `list --json` can return a failure document instead of a human diagnostic.
pub(super) fn main(args: &[String]) -> ExitCode {
    let json = args.first().is_some_and(|command| command == "list")
        && args.iter().skip(1).any(|arg| arg == "--json");
    match run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => failure_status(error, json),
    }
}

#[cfg(not(feature = "evidence-zip"))]
fn run(_: &[String]) -> Result<()> {
    Err(Error::new(
        Disposition::Unsupported,
        "evidence_zip_unavailable",
        "regen evidence list, read and unpack need the evidence-zip feature; rebuild regen-cli with --features evidence-zip (the default build has it)",
    ))
}

#[cfg(feature = "evidence-zip")]
fn run(args: &[String]) -> Result<()> {
    record::run(args)
}

#[cfg(feature = "evidence-zip")]
mod record {
    use super::*;
    use regen_core::{
        StreamHasher,
        capacity::RUN_BYTES,
        evidence::{
            Producer,
            read::{self, Archive, ListedMember},
        },
    };
    use std::{
        fs::File,
        io::{Read, Seek},
        sync::atomic::{AtomicU64, Ordering},
    };

    const USAGE: &str = "regen evidence list FILE [--json] | regen evidence read FILE PATH [--expand] | regen evidence unpack FILE --output NEW_DIR";

    /// The roles the contract defines an expansion for ("Limits and expansion").
    pub(super) const EXPANDED: [&str; 4] = [
        "source-unit-table",
        "output-unit-table",
        "dispositions",
        "provenance",
    ];

    /// One parsed command line.
    #[derive(Debug, PartialEq, Eq)]
    enum Command<'a> {
        List {
            file: &'a str,
            json: bool,
        },
        Read {
            file: &'a str,
            path: &'a str,
            expand: bool,
        },
        Unpack {
            file: &'a str,
            output: &'a str,
        },
    }
    fn usage(message: impl std::fmt::Display) -> Error {
        Error::invalid("usage", format!("{message}; use {USAGE}"))
    }
    fn parse(args: &[String]) -> Result<Command<'_>> {
        let (command, rest) = args
            .split_first()
            .ok_or_else(|| usage("missing evidence command"))?;
        let mut positional = Vec::new();
        let (mut json, mut expand, mut output) = (false, false, None);
        let mut words = rest.iter();
        while let Some(word) = words.next() {
            let once = |seen: bool| {
                if seen {
                    Err(usage(format!("duplicate {word}")))
                } else {
                    Ok(true)
                }
            };
            match (command.as_str(), word.as_str()) {
                ("list", "--json") => json = once(json)?,
                ("read", "--expand") => expand = once(expand)?,
                ("unpack", "--output") => {
                    once(output.is_some())?;
                    output = Some(
                        words
                            .next()
                            .filter(|value| !value.starts_with("--"))
                            .ok_or_else(|| usage("missing value for --output"))?
                            .as_str(),
                    );
                }
                (_, flag) if flag.starts_with("--") => {
                    return Err(usage(format!(
                        "{flag} is not an option of evidence {command}"
                    )));
                }
                _ => positional.push(word.as_str()),
            }
        }
        match (command.as_str(), positional.as_slice()) {
            ("list", [file]) => Ok(Command::List { file, json }),
            ("read", [file, path]) => Ok(Command::Read { file, path, expand }),
            ("unpack", [file]) => Ok(Command::Unpack {
                file,
                output: output.ok_or_else(|| usage("missing --output"))?,
            }),
            ("list" | "read" | "unpack", _) => Err(usage(format!(
                "evidence {command} takes {}",
                if command == "read" {
                    "the record FILE and a member PATH"
                } else {
                    "one record FILE"
                }
            ))),
            _ => Err(usage(format!("unknown evidence command {command}"))),
        }
    }

    pub(super) fn run(args: &[String]) -> Result<()> {
        match parse(args)? {
            Command::List { file, json } => list(file, json),
            Command::Read { file, path, expand } => read(file, path, expand),
            Command::Unpack { file, output } => unpack(file, output),
        }
    }

    /// A record opened from a private copy of its file, and that copy's length and SHA-256.
    struct Opened {
        archive: Archive,
        bytes: u64,
        sha256: String,
    }
    fn stdout_error(e: impl std::fmt::Display) -> Error {
        Error::new(Disposition::ProviderError, "stdout", e.to_string())
    }
    fn host_io(file: impl std::fmt::Display, e: impl std::fmt::Display) -> Error {
        Error::new(
            Disposition::ProviderError,
            "host_io",
            format!("{file}: {e}"),
        )
    }
    /// The command's own copy of the record: a file without a name where the platform has one
    /// (Linux and Android); elsewhere a file nobody else opens by name: on Unix its name is
    /// removed at once, and a failed removal is reported with its path; on Windows nobody else
    /// may open it and the system deletes it when the handle closes.
    fn private_file() -> Result<File> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir();
        // A filesystem that refuses a file without a name gets a named one.
        if let Some(Ok(file)) = read::anonymous_file(&dir) {
            return Ok(file);
        }
        let mut options = File::options();
        options.create_new(true).read(true).write(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // GENERIC_READ | GENERIC_WRITE | DELETE, FILE_FLAG_DELETE_ON_CLOSE.
            options
                .share_mode(0)
                .access_mode(0x8000_0000 | 0x4000_0000 | 0x0001_0000)
                .custom_flags(0x0400_0000);
        }
        loop {
            let path = dir.join(format!(
                ".regen-evidence-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match options.open(&path) {
                Ok(file) => {
                    #[cfg(not(windows))]
                    std::fs::remove_file(&path).map_err(|e| {
                        host_io(
                            path.display(),
                            format!(
                                "the empty temporary file could not be removed and remains: {e}"
                            ),
                        )
                    })?;
                    return Ok(file);
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(host_io(path.display(), e)),
            }
        }
    }
    /// Writes to the copy and hashes what it writes.
    struct Tee {
        file: io::BufWriter<File>,
        hash: StreamHasher,
        bytes: u64,
    }
    impl Write for Tee {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            let n = self.file.write(data)?;
            self.hash.update(data.get(..n).unwrap_or_default());
            self.bytes += n as u64;
            Ok(n)
        }
        fn flush(&mut self) -> io::Result<()> {
            self.file.flush()
        }
    }
    /// Copy at most `limit` bytes of `source` into `copy` while hashing them: the copy, its
    /// length and SHA-256. A source with a byte after the limit is refused as changed while it
    /// was read (it was measured at or below the limit), and nothing past the limit is written.
    fn copy_limited(
        file: &str,
        source: &mut impl Read,
        copy: File,
        limit: u64,
    ) -> Result<(File, u64, String)> {
        let mut tee = Tee {
            file: io::BufWriter::with_capacity(64 << 10, copy),
            hash: StreamHasher::new(),
            bytes: 0,
        };
        io::copy(&mut source.take(limit), &mut tee).map_err(|e| host_io(file, e))?;
        if source.read(&mut [0]).map_err(|e| host_io(file, e))? != 0 {
            return Err(Error::invalid(
                "changed_source",
                format!(
                    "{file} changed while it was read: it grew past the archive limit of {limit} bytes; nothing was opened"
                ),
            ));
        }
        let copy = tee
            .file
            .into_inner()
            .map_err(|e| host_io("temporary copy", e.error()))?;
        Ok((copy, tee.bytes, tee.hash.finish()))
    }
    /// Copy the record file once into the command's private copy while hashing it, and open the
    /// copy. A file measured above the archive limit is refused with its length before anything
    /// is copied.
    fn open(file: &str) -> Result<Opened> {
        let mut source = File::open(file).map_err(|e| host_io(file, e))?;
        let measured = source.metadata().map_err(|e| host_io(file, e))?.len();
        if measured > RUN_BYTES {
            return Err(Error::limit(format!(
                "{} is {measured} bytes; a run record is at most {RUN_BYTES} bytes (the archive limit); nothing was copied or opened",
                shown(file)
            )));
        }
        let (mut copy, bytes, sha256) =
            copy_limited(&shown(file), &mut source, private_file()?, RUN_BYTES)?;
        drop(source);
        copy.rewind().map_err(|e| host_io("temporary copy", e))?;
        let archive = Archive::open(io::BufReader::with_capacity(64 << 10, copy))?;
        Ok(Opened {
            archive,
            bytes,
            sha256,
        })
    }
    fn shown(value: &str) -> String {
        bounded_message(value)
    }
    fn record_line(file: &str, opened: &Opened) -> String {
        format!(
            "Record file {}: {} bytes, SHA-256 {}\n",
            shown(file),
            opened.bytes,
            opened.sha256
        )
    }
    /// The operation and producer as `manifest.json` states them.
    #[derive(serde::Deserialize)]
    struct Head {
        operation: String,
        producer: Producer,
    }
    /// The `--json` listing, borrowing the rows.
    #[derive(serde::Serialize)]
    struct Listing<'a> {
        format: &'static str,
        archive: Identity<'a>,
        operation: &'a str,
        producer: &'a Producer,
        members: &'a [ListedMember],
    }
    #[derive(serde::Serialize)]
    struct Identity<'a> {
        bytes: u64,
        sha256: &'a str,
    }
    /// One text row: each column but the last padded to a fixed width at most, a longer value
    /// written whole.
    fn row(
        out: &mut impl Write,
        stage: &str,
        role: &str,
        path: &str,
        bytes: &str,
        sha256: &str,
    ) -> io::Result<()> {
        writeln!(
            out,
            "{stage:<5}  {role:<18}  {path:<24}  {bytes:>6}  {sha256}"
        )
    }
    fn list(file: &str, json: bool) -> Result<()> {
        let mut opened = open(file)?;
        let mut manifest = Vec::new();
        opened.archive.read("manifest.json", &mut manifest)?;
        let head: Head = serde_json::from_slice(&manifest)
            .map_err(|e| Error::invalid("internal_result", e.to_string()))?;
        drop(manifest);
        // The manifest's rows: every listed member but the unlisted manifest, in manifest order.
        let rows = opened.archive.members().get(1..).unwrap_or_default();
        let mut stdout = io::BufWriter::new(io::stdout().lock());
        if json {
            let listing = Listing {
                format: LIST_FORMAT,
                archive: Identity {
                    bytes: opened.bytes,
                    sha256: &opened.sha256,
                },
                operation: &head.operation,
                producer: &head.producer,
                members: rows,
            };
            serde_json::to_writer(&mut stdout, &listing).map_err(stdout_error)?;
            stdout.write_all(b"\n").map_err(stdout_error)?;
        } else {
            let head_lines = format!(
                "{}Operation {}; producer as the manifest states it: version {}, SHA-256 {}\n{} manifest rows in manifest order (manifest.json has no row):\n",
                record_line(file, &opened),
                shown(&head.operation),
                shown(&head.producer.version),
                shown(&head.producer.sha256),
                rows.len()
            );
            stdout
                .write_all(head_lines.as_bytes())
                .map_err(stdout_error)?;
            row(&mut stdout, "stage", "role", "path", "bytes", "sha256").map_err(stdout_error)?;
            for m in rows {
                // The reader admits only bounded, portable ASCII paths. Keep the whole
                // member name so it can be used verbatim with `evidence read`.
                row(
                    &mut stdout,
                    &shown(&m.stage),
                    &shown(&m.role),
                    &m.path,
                    &m.bytes.to_string(),
                    &m.sha256,
                )
                .map_err(stdout_error)?;
            }
        }
        stdout.flush().map_err(stdout_error)
    }
    fn read(file: &str, path: &str, expand: bool) -> Result<()> {
        let mut opened = open(file)?;
        let member = opened
            .archive
            .members()
            .iter()
            .find(|m| m.path == path)
            .ok_or_else(|| {
                Error::invalid(
                    "evidence_path",
                    format!(
                        "{path:?} is not a member path of this record; regen evidence list {} lists the manifest's rows, and manifest.json is read by that name",
                        shown(file)
                    ),
                )
            })?;
        if expand && !EXPANDED.contains(&member.role.as_str()) {
            return Err(Error::invalid(
                "evidence_expand",
                format!(
                    "{path} (role {}) has no expanded form; read it without --expand (expanded forms exist for the roles {})",
                    shown(&member.role),
                    EXPANDED.join(", ")
                ),
            ));
        }
        let mut stdout = io::BufWriter::with_capacity(64 << 10, io::stdout().lock());
        if expand {
            opened.archive.expand(path, &mut stdout)?;
        } else {
            opened.archive.read(path, &mut stdout)?;
        }
        stdout.flush().map_err(stdout_error)
    }
    fn unpack(file: &str, output: &str) -> Result<()> {
        let mut opened = open(file)?;
        opened.archive.unpack(Path::new(output))?;
        let members = opened.archive.members();
        let bytes: u64 = members.iter().map(|m| m.bytes).sum();
        let mut text = format!(
            "Unpacked into {}: {} members (manifest.json included), {bytes} bytes\n",
            shown(output),
            members.len()
        );
        text.push_str(&record_line(file, &opened));
        // The directory exists from here on: a failure to say so names it.
        let published = |e: io::Error| {
            Error::new(
                Disposition::ProviderError,
                "stdout",
                format!(
                    "unpacked into {}, which now exists, but the result could not be written to standard output: {e}",
                    shown(output)
                ),
            )
        };
        let mut stdout = io::stdout().lock();
        stdout.write_all(text.as_bytes()).map_err(&published)?;
        stdout.flush().map_err(&published)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        fn words(line: &str) -> Vec<String> {
            line.split_whitespace().map(str::to_owned).collect()
        }
        /// A file measured at or below the limit that is longer when it is copied is refused as
        /// changed while it was read, and the copy holds no byte past the limit; a file that
        /// stays within it is copied whole with its length and SHA-256.
        #[test]
        fn a_file_that_grows_past_the_limit_while_copied_is_refused() -> Result<()> {
            let fail = |e: io::Error| Error::invalid("test_io", e.to_string());
            let dir =
                std::env::temp_dir().join(format!("regen-evidence-copy-{}", std::process::id()));
            std::fs::create_dir(&dir).map_err(fail)?;
            let path = dir.join("record.zip");
            std::fs::write(&path, b"0123456789").map_err(fail)?;
            let mut source = File::open(&path).map_err(fail)?;
            let measured = source.metadata().map_err(fail)?.len();
            // Extended through another handle after the measurement, before the copy ends.
            let mut writer = File::options().append(true).open(&path).map_err(fail)?;
            writer.write_all(b"abcdefghij").map_err(fail)?;
            let copy = File::create(dir.join("copy")).map_err(fail)?;
            let grown = copy_limited("record.zip", &mut source, copy, 16);
            let copied = std::fs::metadata(dir.join("copy")).map_err(fail)?.len();
            let mut whole = File::open(&path).map_err(fail)?;
            let kept = File::create(dir.join("kept")).map_err(fail)?;
            let (_, bytes, sha256) = copy_limited("record.zip", &mut whole, kept, 20)?;
            std::fs::remove_dir_all(&dir).map_err(fail)?;
            assert_eq!(measured, 10);
            let e = grown
                .err()
                .ok_or_else(|| Error::invalid("test", "accepted"))?;
            assert_eq!(e.code, "changed_source");
            assert!(
                e.message.contains("changed while it was read"),
                "{}",
                e.message
            );
            assert!(copied <= 16, "{copied}");
            assert_eq!(
                (bytes, sha256),
                (20, regen_core::sha256(b"0123456789abcdefghij"))
            );
            Ok(())
        }
        #[test]
        fn the_three_command_lines_and_their_usage_refusals() -> Result<()> {
            let list = words("list r.zip --json");
            assert_eq!(
                parse(&list)?,
                Command::List {
                    file: "r.zip",
                    json: true
                }
            );
            let read = words("read --expand r.zip format-dispositions.json");
            assert_eq!(
                parse(&read)?,
                Command::Read {
                    file: "r.zip",
                    path: "format-dispositions.json",
                    expand: true
                }
            );
            let unpack = words("unpack r.zip --output new");
            assert_eq!(
                parse(&unpack)?,
                Command::Unpack {
                    file: "r.zip",
                    output: "new"
                }
            );
            for refused in [
                "",
                "verify r.zip",
                "list",
                "list a.zip b.zip",
                "list r.zip --json --json",
                "list r.zip --expand",
                "read r.zip",
                "read r.zip run.json --json",
                "read r.zip run.json --expand --expand",
                "unpack r.zip",
                "unpack r.zip --output",
                "unpack r.zip --output --json",
                "unpack r.zip --output a --output b",
            ] {
                let args = words(refused);
                assert_eq!(
                    parse(&args).err().map(|e| e.code),
                    Some("usage"),
                    "{refused}"
                );
            }
            Ok(())
        }
    }
}
